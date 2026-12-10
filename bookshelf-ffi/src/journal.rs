//! The journal object the apps hold: one database connection behind a lock,
//! the journal's folders, and the book sources' clients.
//!
//! Every call is synchronous; the apps make them off their UI thread, one
//! at a time (Swift's `JournalWorker` actor, C#'s `JournalService` queue).
//! The lock is only ever held for database steps. Network calls happen
//! before or after it, and the slow file work (backups, export) uses a
//! short-lived connection of its own, so a slow network or an unplugged
//! drive never holds up an autosave.

use std::sync::{Arc, Mutex, MutexGuard};

use bookshelf_core::models::Provider;
use bookshelf_core::models::{self, SummaryInput};
use bookshelf_core::paths::{self, AppPaths};
use bookshelf_core::rusqlite::Connection;
use bookshelf_core::sources::{Search, Sources};
use bookshelf_core::{backup, covers, db, edits, export, present, service, writer};
use chrono::NaiveDate;

use crate::books::{
    self, BookEdit, BookField, BookSearch, BookSource, SearchBy, SearchHandle, SourceMatch,
};
use crate::types::{
    count, invalid, path_string, BackupStatus, BookInfo, Channel, EntryDetail, ExportResult,
    Profile, ProfileSettings, SaveResult, SearchResult, Shelf, ShelfView,
};
use crate::{validate, Result};

/// The folder an export makes inside the one the user picked, as in the GTK
/// app, so the files don't spill into (say) Documents.
pub const EXPORT_FOLDER: &str = "Bookshelf summaries";

/// Longest profile name. The name is a label, not a place for prose.
const MAX_NAME_CHARS: usize = 100;

/// Longest search. Open Library has nothing to say about anything longer.
const MAX_QUERY_CHARS: usize = 300;

/// One open journal: the database, its folder and the book sources.
#[derive(uniffi::Object)]
pub struct Journal {
    conn: Mutex<Connection>,
    pub(crate) paths: AppPaths,
    sources: Sources,
}

/// An entry that was just removed, kept whole (same id, dates and text) so
/// `Journal::restore_entry` can put it back: the "Undo" on the removal
/// notice. Opaque, so what was written stays inside the core. (No `Debug`,
/// so the text can't end up in a log by accident.)
#[derive(uniffi::Object)]
pub struct RemovedEntry {
    summary: models::Summary,
    title: String,
}

#[uniffi::export]
impl RemovedEntry {
    /// The removed entry's id.
    pub fn summary_id(&self) -> String {
        self.summary.id.clone()
    }

    /// The book's title, for "Removed “Dune”".
    pub fn title(&self) -> String {
        self.title.clone()
    }
}

#[uniffi::export]
impl Journal {
    /// Opens (or creates) this platform's journal: Application Support on
    /// macOS, `%LOCALAPPDATA%` on Windows. A preview build has its own.
    #[uniffi::constructor]
    pub fn open_default(channel: Channel) -> Result<Arc<Self>> {
        Self::open(paths::platform_default_for(channel.into())?)
    }

    /// Opens (or creates) the journal in `dir`, an absolute path. Tests
    /// and previews use this with a folder of their own.
    #[uniffi::constructor]
    pub fn open_at(dir: String) -> Result<Arc<Self>> {
        let dir = validate::absolute(&dir)?;
        Self::open(AppPaths::in_dir(&dir)?)
    }

    /// Call when the app quits: folds the write-ahead log back into the
    /// journal file. Safe to call twice, and the journal stays usable, so
    /// a last autosave after it still lands.
    pub fn close(&self) -> Result<()> {
        db::checkpoint(&self.conn())?;
        Ok(())
    }

    /// The folder the journal lives in.
    pub fn data_dir(&self) -> String {
        path_string(&self.paths.data_dir)
    }

    /// A number that changes whenever the journal does: writes through
    /// this object and writes by anything else (a backup, another
    /// process). A home page can skip rebuilding when it's the same as
    /// last time. Today's date is up to the app (a Reading entry's "day
    /// 12" changes at midnight).
    pub fn change_token(&self) -> Result<u64> {
        let conn = self.conn();
        // Both only ever grow, so their sum changes whenever either does.
        let others: i64 = conn.query_row("PRAGMA data_version", [], |r| r.get(0))?;
        Ok(conn.total_changes().wrapping_add(others as u64))
    }

    // ------------------------------------------------------------ profiles

    /// Every profile, by name.
    pub fn profiles(&self) -> Result<Vec<Profile>> {
        Ok(models::list_users(&self.conn())?
            .into_iter()
            .map(Profile::from)
            .collect())
    }

    /// Makes a profile. `email` is optional (blank means none). A bad email
    /// is refused before anything is made.
    pub fn create_profile(&self, name: String, email: Option<String>) -> Result<Profile> {
        check_name(&name)?;
        let email = match email {
            Some(e) => models::validate_email(&e)?,
            None => None,
        };
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let user = models::create_user(&tx, &name, None)?;
        if let Some(email) = &email {
            models::set_user_email(&tx, &user.id, email)?;
        }
        let user = models::get_user(&tx, &user.id)?;
        tx.commit()?;
        Ok(user.into())
    }

    /// Renames a profile. Names are unique.
    pub fn rename_profile(&self, user_id: String, name: String) -> Result<Profile> {
        validate::id(&user_id)?;
        check_name(&name)?;
        let conn = self.conn();
        models::rename_user(&conn, &user_id, &name)?;
        Ok(models::get_user(&conn, &user_id)?.into())
    }

    /// Sets or clears (`None` or blank) a profile's contact email.
    pub fn set_profile_email(&self, user_id: String, email: Option<String>) -> Result<Profile> {
        validate::id(&user_id)?;
        let conn = self.conn();
        models::set_user_email(&conn, &user_id, email.as_deref().unwrap_or(""))?;
        Ok(models::get_user(&conn, &user_id)?.into())
    }

    /// Deletes a profile with its settings and entries. Books stay, since
    /// other profiles may have them. There's no undo: apps ask first.
    pub fn delete_profile(&self, user_id: String) -> Result<()> {
        validate::id(&user_id)?;
        models::delete_user(&self.conn(), &user_id)?;
        Ok(())
    }

    // ------------------------------------------------------------ settings

    /// A profile's settings.
    pub fn settings(&self, user_id: String) -> Result<ProfileSettings> {
        validate::id(&user_id)?;
        let stored = models::get_settings(&self.conn(), &user_id)?;
        Ok(ProfileSettings::from_stored(&stored))
    }

    /// Saves a profile's settings (the profile is `settings.user_id`).
    pub fn update_settings(&self, settings: ProfileSettings) -> Result<()> {
        validate::id(&settings.user_id)?;
        settings.validate()?;
        let conn = self.conn();
        // Read and write under one lock, so the fields the apps don't see
        // keep their values.
        let mut stored = models::get_settings(&conn, &settings.user_id)?;
        settings.apply_to(&mut stored);
        models::update_settings(&conn, &stored)?;
        Ok(())
    }

    // ------------------------------------------------------------ shelves

    /// One shelf of the home page, laid out. `today` is the local date
    /// (`YYYY-MM-DD`) and `utc_offset_minutes` the local offset from UTC
    /// right now (UTC+2 is 120): the "day 12" of a Reading entry counts
    /// from `today`, and an Eventually entry's "Added" date is the day it
    /// was added at that offset. Passing them in keeps the core off the
    /// system clock, so a shelf drawn just before midnight and its refresh
    /// agree, and tests can pick the day.
    pub fn shelf(
        &self,
        user_id: String,
        shelf: Shelf,
        today: String,
        utc_offset_minutes: i32,
    ) -> Result<ShelfView> {
        validate::id(&user_id)?;
        let today = validate::date(&today)?;
        let tz = validate::utc_offset(utc_offset_minutes)?;
        let (entries, date_format) = {
            let conn = self.conn();
            let date_format = models::get_settings(&conn, &user_id)?.date_format;
            let entries = models::list_summaries(&conn, &user_id, shelf.into())?;
            (entries, date_format)
        };
        // Laid out after the lock is let go.
        let view = present::shelf_view(&entries, shelf.into(), &date_format, today, &tz);
        Ok(ShelfView::new(view, &self.paths))
    }

    /// One entry, with its book: the book page and the writing page.
    pub fn entry(&self, summary_id: String) -> Result<EntryDetail> {
        validate::id(&summary_id)?;
        let (summary, book) = {
            let conn = self.conn();
            let summary = models::get_summary(&conn, &summary_id)?;
            let book = models::get_book(&conn, &summary.book_id)?;
            (summary, book)
        };
        Ok(EntryDetail::new(summary, book, &self.paths))
    }

    /// The profile's latest entry for a book, if it has one: after picking
    /// a search result, "open my entry" or "read it again".
    pub fn existing_entry(&self, user_id: String, book_id: String) -> Result<Option<String>> {
        validate::id(&user_id)?;
        validate::id(&book_id)?;
        let found = models::find_user_summary_for_book(&self.conn(), &user_id, &book_id)?;
        Ok(found.map(|s| s.id))
    }

    /// Puts a saved book on one of the profile's shelves, dated today
    /// (local): Reading starts today, Finished finishes today, Eventually
    /// has no dates. Returns the new entry's id.
    pub fn add_to_shelf(&self, user_id: String, book_id: String, shelf: Shelf) -> Result<String> {
        validate::id(&user_id)?;
        validate::id(&book_id)?;
        let today = local_today();
        let input = match shelf {
            Shelf::Eventually => SummaryInput::default(),
            Shelf::Reading => SummaryInput {
                started_on: Some(today),
                ..SummaryInput::default()
            },
            Shelf::Finished => SummaryInput {
                finished_on: Some(today),
                ..SummaryInput::default()
            },
        };
        let conn = self.conn();
        // Not found, rather than a foreign key error.
        models::get_user(&conn, &user_id)?;
        models::get_book(&conn, &book_id)?;
        Ok(models::create_summary(&conn, &user_id, &book_id, &input)?.id)
    }

    /// Sets (or clears, with `None`) when reading started and finished,
    /// as `YYYY-MM-DD`. Finishing before starting is refused. The entry
    /// moves shelf to match; the result says where it is now.
    pub fn set_dates(
        &self,
        summary_id: String,
        started: Option<String>,
        finished: Option<String>,
    ) -> Result<EntryDetail> {
        validate::id(&summary_id)?;
        let started_on = validate::optional_date(started.as_deref())?;
        let finished_on = validate::optional_date(finished.as_deref())?;
        let (saved, book) = {
            let conn = self.conn();
            let current = models::get_summary(&conn, &summary_id)?;
            let input = SummaryInput {
                body: current.body,
                started_on,
                finished_on,
            };
            let saved = models::update_summary(&conn, &summary_id, &input)?;
            let book = models::get_book(&conn, &saved.book_id)?;
            (saved, book)
        };
        Ok(EntryDetail::new(saved, book, &self.paths))
    }

    /// Saves the writing page's text (autosave, and Save now). Line ends
    /// are stored as `\n`, whatever the text view uses (`\r` in WinUI's
    /// RichEditBox, `\r\n` from a paste).
    pub fn save_body(&self, summary_id: String, body: String) -> Result<SaveResult> {
        validate::id(&summary_id)?;
        let body = unix_newlines(body);
        models::update_summary_body(&self.conn(), &summary_id, &body)?;
        Ok(SaveResult {
            words: count(writer::word_count(&body)),
        })
    }

    /// The last resort when `save_body` fails: writes the text to
    /// `<data dir>/recovery/<title>-<time>.md` so it isn't lost, and
    /// returns that file's path to tell the user.
    pub fn rescue_body(&self, title: String, body: String) -> Result<String> {
        let saved = export::save_recovery_copy(&self.paths, &title, &unix_newlines(body))?;
        Ok(path_string(&saved))
    }

    /// Logs another reading of the entry's book: a new entry on the
    /// Reading shelf, started today (local). Returns its id.
    pub fn read_again(&self, summary_id: String) -> Result<String> {
        validate::id(&summary_id)?;
        let input = SummaryInput {
            started_on: Some(local_today()),
            ..SummaryInput::default()
        };
        let conn = self.conn();
        let current = models::get_summary(&conn, &summary_id)?;
        Ok(models::create_summary(&conn, &current.user_id, &current.book_id, &input)?.id)
    }

    /// Removes an entry right away. Keep the result to offer "Undo" with
    /// `restore_entry`.
    pub fn remove_entry(&self, summary_id: String) -> Result<Arc<RemovedEntry>> {
        validate::id(&summary_id)?;
        let conn = self.conn();
        let summary = models::get_summary(&conn, &summary_id)?;
        let title = models::get_book(&conn, &summary.book_id)?.title;
        models::delete_summary(&conn, &summary_id)?;
        Ok(Arc::new(RemovedEntry { summary, title }))
    }

    /// Puts a removed entry back exactly as it was. Restoring one that's
    /// already back does nothing, so a double-clicked Undo is harmless.
    pub fn restore_entry(&self, removed: Arc<RemovedEntry>) -> Result<()> {
        let conn = self.conn();
        match models::get_summary(&conn, &removed.summary.id) {
            Ok(_) => Ok(()),
            Err(bookshelf_core::Error::NotFound) => {
                models::restore_summary(&conn, &removed.summary)?;
                Ok(())
            }
            Err(e) => Err(e.into()),
        }
    }

    // ------------------------------------------------------ book sources

    /// Searches the sources (network calls; nothing is saved) and waits
    /// for every one, then merges what they found: best match first, a
    /// book two sources found listed once. `sources` empty: the profile's
    /// "search these every time" (`search_sources`). `by` says what to
    /// look in; a source that can't do that kind of search is skipped, and
    /// says so in its status. If some sources fail, the others' results
    /// come back and each one's status says why; only if every asked
    /// source fails is it an error (a `Network` one, the first one's).
    /// The Library of Congress can take half a minute: to show results as
    /// each source answers, use `start_search`. Open Library is sent the
    /// profile's contact email, if it set one; every other source is sent
    /// nothing but the search.
    pub fn search_books(
        &self,
        user_id: String,
        query: String,
        by: SearchBy,
        sources: Vec<BookSource>,
    ) -> Result<BookSearch> {
        validate::id(&user_id)?;
        let query = books::query(&query, by, MAX_QUERY_CHARS)?;
        let (clients, providers) = self.search_setup(&user_id, &sources)?;
        let search = clients.search(&query, &providers).into_result()?;
        Ok(BookSearch::from(&search))
    }

    /// The same search, in the background: one thread per source, and a
    /// handle to follow it by (`SearchHandle::next_update`, `latest`), so
    /// results show as each source answers and each source's status ("Searching…",
    /// "Found 12", "Needs an ISBN", "Couldn't connect…") can be shown as
    /// it changes. Returns at once. Every source failing isn't an error
    /// here: each one's status says why.
    pub fn start_search(
        &self,
        user_id: String,
        query: String,
        by: SearchBy,
        sources: Vec<BookSource>,
    ) -> Result<Arc<SearchHandle>> {
        validate::id(&user_id)?;
        let query = books::query(&query, by, MAX_QUERY_CHARS)?;
        let (clients, providers) = self.search_setup(&user_id, &sources)?;
        let search = Search::new(&providers);
        let asked = search.asked().to_vec();
        let handle = Arc::new(SearchHandle::new(search));
        for provider in asked {
            let (clients, query, handle) = (clients.clone(), query.clone(), handle.clone());
            std::thread::Builder::new()
                .name(format!("search {}", provider.key()))
                .spawn(move || {
                    if !handle.is_cancelled() {
                        let answer = clients.ask(provider, &query);
                        handle.record(provider, answer);
                    }
                })
                .map_err(bookshelf_core::Error::from)?;
        }
        Ok(handle)
    }

    /// The sources this profile searches every time ("Search these every
    /// time"): the usual two (Open Library, Inventaire) unless it picked
    /// others. In `book_sources` order.
    pub fn search_sources(&self, user_id: String) -> Result<Vec<BookSource>> {
        validate::id(&user_id)?;
        let picked = models::search_sources(&self.conn(), &user_id)?;
        Ok(picked.into_iter().map(Into::into).collect())
    }

    /// Saves the sources this profile searches every time. At least one;
    /// "Added by hand" is ignored. The usual two are saved as no choice,
    /// so the profile follows them if they ever change.
    pub fn set_search_sources(&self, user_id: String, sources: Vec<BookSource>) -> Result<()> {
        validate::id(&user_id)?;
        let sources: Vec<Provider> = sources.into_iter().map(Into::into).collect();
        Ok(models::set_search_sources(
            &self.conn(),
            &user_id,
            &sources,
        )?)
    }

    /// A search result's small cover (its `thumbnail_url`, or a
    /// comparison's `incoming_cover_thumbnail_url`), for the result list:
    /// the image file's bytes (about 130 to 180 pixels wide, checked to be
    /// a picture of a sensible size: a JPEG or PNG from Open Library, a
    /// WebP from Inventaire), or `None` if the source has no cover. Only
    /// the sources' own image hosts (Open Library's, Inventaire's) are
    /// asked; any other URL is refused. A network call, made without the
    /// journal's lock: call it off the UI thread, a few at a time (more
    /// wait their turn). Answers are kept in memory while the journal is
    /// open.
    pub fn search_thumbnail(&self, user_id: String, url: String) -> Result<Option<Vec<u8>>> {
        validate::id(&user_id)?;
        let sources = self.client_for(&user_id)?;
        Ok(sources.thumbnail(&url)?)
    }

    /// An Open Library result's cover by its `cover_id`, as
    /// `search_thumbnail` gives it. Kept for the apps that use it; new code
    /// should use `search_thumbnail`, which also shows Inventaire's covers.
    pub fn search_cover_thumbnail(
        &self,
        user_id: String,
        cover_id: i64,
    ) -> Result<Option<Vec<u8>>> {
        validate::id(&user_id)?;
        let sources = self.client_for(&user_id)?;
        Ok(sources.open_library().search_thumbnail(cover_id)?)
    }

    /// Saves a picked search result (from any source) as a book (the
    /// same book again if it was saved before), fetching its description
    /// and downloading its cover. Neither of those failing fails the save.
    /// Add it to a shelf with `add_to_shelf`, after `existing_entry`.
    pub fn save_search_result(&self, user_id: String, result: SearchResult) -> Result<BookInfo> {
        validate::id(&user_id)?;
        result.validate()?;
        let sources = self.client_for(&user_id)?;
        // Network, without the lock. A result that already has its
        // description (a fixture, or a re-save) asks for nothing.
        let picked = service::fetch_book_details(&sources, result.into());
        let mut book = models::find_or_create_book(&self.conn(), &picked)?;
        // Network again, without the lock. No cover URL, no request.
        let cover = service::missing_cover_url(&book)
            .and_then(|url| service::download_cover(&sources, &self.paths, &book.id, url));
        if let Some(file) = cover {
            if service::record_cover(&self.conn(), &self.paths, &book.id, &file)? {
                book.cover_path = Some(file);
            }
        }
        Ok(BookInfo::new(book, &self.paths))
    }

    // ------------------------------------------------ editing a book

    /// One saved book, as it is now.
    pub fn book(&self, book_id: String) -> Result<BookInfo> {
        validate::id(&book_id)?;
        let book = models::get_book(&self.conn(), &book_id)?;
        Ok(BookInfo::new(book, &self.paths))
    }

    /// Saves the edit form. Each field that differs from the book becomes
    /// the user's edit (`BookInfo::edited_fields`), dated now; nothing
    /// fetched later replaces it on its own. Saving the form unchanged
    /// changes nothing. Refused whole (`Invalid`, with a sentence to show)
    /// for a blank title, a field that's too long, a page count outside 1
    /// to 100,000, an ISBN without 10 or 13 digits, or a cover that isn't
    /// a JPEG, PNG, GIF or WebP of at most 20 MB and 40 megapixels. A new
    /// cover gets a new `cover_path`. Books are shared, so the edit shows
    /// for every profile.
    pub fn edit_book(&self, book_id: String, edit: BookEdit) -> Result<BookInfo> {
        validate::id(&book_id)?;
        // The picked file is read, checked and copied in without the lock.
        let edit = edit.into_core()?;
        let new_cover = edits::prepare_edit(&self.paths, &book_id, &edit)?;
        let book = edits::save_edit(&self.conn(), &self.paths, &book_id, &edit, new_cover)?;
        Ok(BookInfo::new(book, &self.paths))
    }

    /// Adds a book by hand, from the details the user entered: the edit
    /// form's fields, with the same checks and cover rules as `edit_book`
    /// (a title is required). Its source is `AddedByHand` (the pill reads
    /// "Added by hand", with no marker), with an id of its own. Every
    /// field is the user's own, so it isn't shown as edited
    /// (`edited_fields` is empty); "Update from a source…" works for it,
    /// by its ISBN or its title and author, and never ticks what the user
    /// entered. Add it to a shelf with `add_to_shelf`.
    pub fn add_book(&self, edit: BookEdit) -> Result<BookInfo> {
        // The picked file is read, checked and copied in without the lock.
        let edit = edit.into_core()?;
        let (book_id, cover) = edits::prepare_new_book(&self.paths, &edit)?;
        let book = edits::save_new_book(&self.conn(), &self.paths, &book_id, &edit, cover)?;
        Ok(BookInfo::new(book, &self.paths))
    }

    /// "Update from a source…", step one: `source`'s best match for a
    /// saved book (one added by hand too), compared with it field by field.
    /// From the book's own source the match is looked up by its id;
    /// otherwise, or if that finds nothing, by its ISBN, then its title and
    /// author (all any source but Open Library is ever sent). `None` if the
    /// source has no match. `AddedByHand` is no source: `Invalid`. Network
    /// calls, made without the journal's lock: call off the UI thread.
    pub fn find_source_match(
        &self,
        user_id: String,
        book_id: String,
        source: BookSource,
    ) -> Result<Option<Arc<SourceMatch>>> {
        validate::id(&user_id)?;
        validate::id(&book_id)?;
        let sources = self.client_for(&user_id)?;
        let book = models::get_book(&self.conn(), &book_id)?;
        let Some(candidate) = sources.best_match(source.into(), &book)? else {
            return Ok(None);
        };
        let fields = edits::compare(&book, &candidate);
        Ok(Some(Arc::new(SourceMatch::new(
            book_id,
            candidate,
            fields,
            &self.paths,
        ))))
    }

    /// Step two: takes the `fields` the user ticked from the match, exactly
    /// those, and returns the book as saved. A field taken stops being the
    /// user's edit (warn first: `SourceMatch::edits_among`). The book's
    /// source and id stay as they were. A ticked cover is downloaded first,
    /// without the lock; if it can't be had, nothing is applied and the
    /// error says why.
    pub fn apply_source_match(
        &self,
        user_id: String,
        matched: Arc<SourceMatch>,
        fields: Vec<BookField>,
    ) -> Result<BookInfo> {
        validate::id(&user_id)?;
        let fields: Vec<edits::BookField> = fields.into_iter().map(Into::into).collect();
        let sources = self.client_for(&user_id)?;
        let (book_id, candidate) = (&matched.book_id, &matched.candidate);
        let cover =
            service::download_new_cover(&sources, &self.paths, book_id, candidate, &fields)?;
        let applied = edits::apply_match(
            &self.conn(),
            &self.paths,
            book_id,
            candidate,
            &fields,
            cover.as_deref(),
        );
        if let (Err(_), Some(file)) = (&applied, &cover) {
            covers::remove(&self.paths, file);
        }
        Ok(BookInfo::new(applied?, &self.paths))
    }

    // ------------------------------------------------------------- data

    /// Where backups go and the newest one's date. Looks at the backup
    /// folder without taking the journal's lock: it may be a slow drive.
    pub fn backup_status(&self) -> Result<BackupStatus> {
        let conn = self.own_connection()?;
        let (folder, is_custom) = backup::folder(&conn, &self.paths)?;
        let available = folder.is_dir();
        let latest = if available {
            backup::latest(&conn, &self.paths)?.map(|d| d.to_string())
        } else {
            None
        };
        Ok(BackupStatus {
            folder: path_string(&folder),
            is_custom,
            available,
            latest,
            keep: count(backup::KEEP),
        })
    }

    /// Keeps backups in `folder` (an absolute path to an existing folder)
    /// from now on, or in the default folder again with `None`. Follow it
    /// with `back_up_now` so the new place has a copy right away.
    pub fn set_backup_folder(&self, folder: Option<String>) -> Result<()> {
        let chosen = folder.as_deref().map(validate::existing_dir).transpose()?;
        let conn = self.own_connection()?;
        backup::set_folder(&conn, chosen.as_deref())?;
        Ok(())
    }

    /// Makes today's backup if there isn't one yet, and drops all but the
    /// newest few. Returns the new file, or `None` if today's was already
    /// made. Uses a connection of its own, never the journal's lock, so
    /// call it at startup without holding anything up.
    pub fn back_up_now(&self) -> Result<Option<String>> {
        let conn = self.own_connection()?;
        let made = backup::daily(&conn, &self.paths, backup::KEEP)?;
        Ok(made.as_deref().map(path_string))
    }

    /// Writes each of the profile's entries as a Markdown file into a
    /// "Bookshelf summaries" folder inside `parent_dir` (an absolute path
    /// to an existing folder). Files already there are never overwritten.
    pub fn export_markdown(&self, user_id: String, parent_dir: String) -> Result<ExportResult> {
        validate::id(&user_id)?;
        let folder = validate::existing_dir(&parent_dir)?.join(EXPORT_FOLDER);
        // Its own connection: writing files to a chosen folder (a USB
        // stick, say) shouldn't hold up the journal.
        let conn = self.own_connection()?;
        models::get_user(&conn, &user_id)?;
        let written = export::export_markdown(&conn, &user_id, &folder)?;
        Ok(ExportResult {
            count: count(written),
            folder: path_string(&folder),
        })
    }
}

impl Journal {
    fn open(paths: AppPaths) -> Result<Arc<Self>> {
        let conn = db::open(&paths.db_path)?;
        let sources = Sources::new()?;
        Ok(Arc::new(Self {
            conn: Mutex::new(conn),
            paths,
            sources,
        }))
    }

    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock leaves the connection itself fine.
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A short-lived connection for work that waits on slow files. WAL
    /// mode lets it run next to the shared one.
    fn own_connection(&self) -> Result<Connection> {
        Ok(db::open(&self.paths.db_path)?)
    }

    /// The sources' clients, with the profile's contact email for Open
    /// Library (never any other source). The lock is held just long
    /// enough to read it.
    fn client_for(&self, user_id: &str) -> Result<Sources> {
        let email = models::get_user(&self.conn(), user_id)?.email;
        Ok(self.sources.with_contact(email.as_deref()))
    }

    /// A search's clients and sources: those asked for, or the profile's
    /// own. One lock, for both reads.
    fn search_setup(
        &self,
        user_id: &str,
        sources: &[BookSource],
    ) -> Result<(Sources, Vec<Provider>)> {
        let conn = self.conn();
        let email = models::get_user(&conn, user_id)?.email;
        let providers = if sources.is_empty() {
            models::search_sources(&conn, user_id)?
        } else {
            sources.iter().map(|&s| Provider::from(s)).collect()
        };
        Ok((self.sources.with_contact(email.as_deref()), providers))
    }
}

/// Today's date where the user is. chrono asks the system for the time zone
/// on macOS and Windows.
fn local_today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

fn check_name(name: &str) -> Result<()> {
    if name.trim().chars().nth(MAX_NAME_CHARS).is_some() {
        return Err(invalid("that name is too long"));
    }
    Ok(())
}

/// `\r\n` and lone `\r` as `\n`. Text without a `\r` is passed through
/// untouched, without a copy.
pub(crate) fn unix_newlines(text: String) -> String {
    if !text.contains('\r') {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            chars.next_if_eq(&'\n');
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}
