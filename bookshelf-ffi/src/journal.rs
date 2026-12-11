use std::sync::{Arc, Mutex, MutexGuard};

use bookshelf_core::models::Provider;
use bookshelf_core::models::{self, SummaryInput};
use bookshelf_core::paths::{self, AppPaths};
use bookshelf_core::rusqlite::Connection;
use bookshelf_core::sources::{Search, Sources};
use bookshelf_core::{backup, covers, db, edits, export, history, present, service, writer};
use chrono::NaiveDate;

use crate::books::{
    self, BookEdit, BookField, BookSearch, BookSource, HistoryLine, SearchBy, SearchHandle,
    SourceMatch,
};
use crate::types::{
    count, invalid, path_string, BackupStatus, BookInfo, Channel, DateFormat, EntryDetail,
    ExportResult, Profile, ProfileSettings, SaveResult, SearchResult, Shelf, ShelfView,
};
use crate::{validate, Result};

pub const EXPORT_FOLDER: &str = "Bookshelf summaries";

const MAX_NAME_CHARS: usize = 100;

const MAX_QUERY_CHARS: usize = 300;

#[derive(uniffi::Object)]
pub struct Journal {
    conn: Mutex<Connection>,
    pub(crate) paths: AppPaths,
    sources: Sources,
}

#[derive(uniffi::Object)]
pub struct RemovedEntry {
    summary: models::Summary,
    title: String,
}

#[uniffi::export]
impl RemovedEntry {
    pub fn summary_id(&self) -> String {
        self.summary.id.clone()
    }

    pub fn title(&self) -> String {
        self.title.clone()
    }
}

#[uniffi::export]
impl Journal {
    #[uniffi::constructor]
    pub fn open_default(channel: Channel) -> Result<Arc<Self>> {
        Self::open(paths::platform_default_for(channel.into())?)
    }

    #[uniffi::constructor]
    pub fn open_at(dir: String) -> Result<Arc<Self>> {
        let dir = validate::absolute(&dir)?;
        Self::open(AppPaths::in_dir(&dir)?)
    }

    pub fn close(&self) -> Result<()> {
        db::checkpoint(&self.conn())?;
        Ok(())
    }

    pub fn data_dir(&self) -> String {
        path_string(&self.paths.data_dir)
    }

    pub fn change_token(&self) -> Result<u64> {
        let conn = self.conn();
        let others: i64 = conn.query_row("PRAGMA data_version", [], |r| r.get(0))?;
        Ok(conn.total_changes().wrapping_add(others as u64))
    }

    pub fn profiles(&self) -> Result<Vec<Profile>> {
        Ok(models::list_users(&self.conn())?
            .into_iter()
            .map(Profile::from)
            .collect())
    }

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

    pub fn rename_profile(&self, user_id: String, name: String) -> Result<Profile> {
        validate::id(&user_id)?;
        check_name(&name)?;
        let conn = self.conn();
        models::rename_user(&conn, &user_id, &name)?;
        Ok(models::get_user(&conn, &user_id)?.into())
    }

    pub fn set_profile_email(&self, user_id: String, email: Option<String>) -> Result<Profile> {
        validate::id(&user_id)?;
        let conn = self.conn();
        models::set_user_email(&conn, &user_id, email.as_deref().unwrap_or(""))?;
        Ok(models::get_user(&conn, &user_id)?.into())
    }

    pub fn delete_profile(&self, user_id: String) -> Result<()> {
        validate::id(&user_id)?;
        models::delete_user(&self.conn(), &user_id)?;
        Ok(())
    }

    pub fn settings(&self, user_id: String) -> Result<ProfileSettings> {
        validate::id(&user_id)?;
        let stored = models::get_settings(&self.conn(), &user_id)?;
        Ok(ProfileSettings::from_stored(&stored))
    }

    pub fn update_settings(&self, settings: ProfileSettings) -> Result<()> {
        validate::id(&settings.user_id)?;
        settings.validate()?;
        let conn = self.conn();
        let mut stored = models::get_settings(&conn, &settings.user_id)?;
        settings.apply_to(&mut stored);
        models::update_settings(&conn, &stored)?;
        Ok(())
    }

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
        let (entries, date_format, edited_words) = {
            let conn = self.conn();
            let date_format = models::get_settings(&conn, &user_id)?.date_format;
            let entries = models::list_summaries(&conn, &user_id, shelf.into())?;
            let mut edited_words = std::collections::HashMap::new();
            for entry in &entries {
                if let Some(who) = history::book_editors(&conn, &entry.book, &user_id)? {
                    edited_words.insert(entry.book.id.clone(), who.pill());
                }
            }
            (entries, date_format, edited_words)
        };
        let view = present::shelf_view(&entries, shelf.into(), &date_format, today, &tz);
        Ok(ShelfView::new(view, &self.paths, &edited_words))
    }

    pub fn entry(&self, summary_id: String) -> Result<EntryDetail> {
        validate::id(&summary_id)?;
        let (summary, book) = {
            let conn = self.conn();
            let summary = models::get_summary(&conn, &summary_id)?;
            let book = models::get_book(&conn, &summary.book_id)?;
            (summary, BookInfo::load(&conn, book, &self.paths)?)
        };
        Ok(EntryDetail::new(summary, book))
    }

    pub fn existing_entry(&self, user_id: String, book_id: String) -> Result<Option<String>> {
        validate::id(&user_id)?;
        validate::id(&book_id)?;
        let found = models::find_user_summary_for_book(&self.conn(), &user_id, &book_id)?;
        Ok(found.map(|s| s.id))
    }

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
        models::get_user(&conn, &user_id)?;
        models::get_book(&conn, &book_id)?;
        Ok(models::create_summary(&conn, &user_id, &book_id, &input)?.id)
    }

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
            (saved, BookInfo::load(&conn, book, &self.paths)?)
        };
        Ok(EntryDetail::new(saved, book))
    }

    pub fn save_body(&self, summary_id: String, body: String) -> Result<SaveResult> {
        validate::id(&summary_id)?;
        let body = unix_newlines(body);
        models::update_summary_body(&self.conn(), &summary_id, &body)?;
        Ok(SaveResult {
            words: count(writer::word_count(&body)),
        })
    }

    pub fn rescue_body(&self, title: String, body: String) -> Result<String> {
        let saved = export::save_recovery_copy(&self.paths, &title, &unix_newlines(body))?;
        Ok(path_string(&saved))
    }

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

    pub fn remove_entry(&self, summary_id: String) -> Result<Arc<RemovedEntry>> {
        validate::id(&summary_id)?;
        let conn = self.conn();
        let summary = models::get_summary(&conn, &summary_id)?;
        let title = models::get_book(&conn, &summary.book_id)?.title;
        models::delete_summary(&conn, &summary_id)?;
        Ok(Arc::new(RemovedEntry { summary, title }))
    }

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

    pub fn search_sources(&self, user_id: String) -> Result<Vec<BookSource>> {
        validate::id(&user_id)?;
        let picked = models::search_sources(&self.conn(), &user_id)?;
        Ok(picked.into_iter().map(Into::into).collect())
    }

    pub fn set_search_sources(&self, user_id: String, sources: Vec<BookSource>) -> Result<()> {
        validate::id(&user_id)?;
        let sources: Vec<Provider> = sources.into_iter().map(Into::into).collect();
        Ok(models::set_search_sources(
            &self.conn(),
            &user_id,
            &sources,
        )?)
    }

    pub fn search_thumbnail(&self, user_id: String, url: String) -> Result<Option<Vec<u8>>> {
        validate::id(&user_id)?;
        let sources = self.client_for(&user_id)?;
        Ok(sources.thumbnail(&url)?)
    }

    pub fn search_cover_thumbnail(
        &self,
        user_id: String,
        cover_id: i64,
    ) -> Result<Option<Vec<u8>>> {
        validate::id(&user_id)?;
        let sources = self.client_for(&user_id)?;
        Ok(sources.open_library().search_thumbnail(cover_id)?)
    }

    pub fn save_search_result(&self, user_id: String, result: SearchResult) -> Result<BookInfo> {
        validate::id(&user_id)?;
        result.validate()?;
        let sources = self.client_for(&user_id)?;
        let picked = service::fetch_book_details(&sources, result.into());
        let mut book = models::find_or_create_book(&self.conn(), &picked)?;
        let cover = service::missing_cover_url(&book)
            .and_then(|url| service::download_cover(&sources, &self.paths, &book.id, url));
        if let Some(file) = cover {
            if service::record_cover(&self.conn(), &self.paths, &book.id, &file)? {
                book.cover_path = Some(file);
            }
        }
        BookInfo::load(&self.conn(), book, &self.paths)
    }

    pub fn book(&self, book_id: String) -> Result<BookInfo> {
        validate::id(&book_id)?;
        let book = models::get_book(&self.conn(), &book_id)?;
        BookInfo::load(&self.conn(), book, &self.paths)
    }

    pub fn edit_book(&self, user_id: String, book_id: String, edit: BookEdit) -> Result<BookInfo> {
        validate::id(&user_id)?;
        validate::id(&book_id)?;
        let edit = edit.into_core()?;
        let new_cover = edits::prepare_edit(&self.paths, &book_id, &edit)?;
        let book = edits::save_edit(
            &self.conn(),
            &self.paths,
            &user_id,
            &book_id,
            &edit,
            new_cover,
        )?;
        BookInfo::load(&self.conn(), book, &self.paths)
    }

    pub fn add_book(&self, user_id: String, edit: BookEdit) -> Result<BookInfo> {
        validate::id(&user_id)?;
        let edit = edit.into_core()?;
        let (book_id, cover) = edits::prepare_new_book(&self.paths, &edit)?;
        let book =
            edits::save_new_book(&self.conn(), &self.paths, &user_id, &book_id, &edit, cover)?;
        BookInfo::load(&self.conn(), book, &self.paths)
    }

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
        let fields = edits::compare_for(&self.conn(), &book, &candidate, &user_id)?;
        Ok(Some(Arc::new(SourceMatch::new(
            book_id,
            candidate,
            fields,
            &self.paths,
        ))))
    }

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
            &user_id,
            book_id,
            candidate,
            &fields,
            cover.as_deref(),
        );
        if let (Err(_), Some(file)) = (&applied, &cover) {
            covers::remove(&self.paths, file);
        }
        BookInfo::load(&self.conn(), applied?, &self.paths)
    }

    pub fn book_history(
        &self,
        user_id: String,
        book_id: String,
        date_format: DateFormat,
        utc_offset_minutes: i32,
    ) -> Result<Vec<HistoryLine>> {
        validate::id(&user_id)?;
        validate::id(&book_id)?;
        let tz = validate::utc_offset(utc_offset_minutes)?;
        let entries = history::book_history(&self.conn(), &book_id, &user_id)?;
        Ok(entries
            .into_iter()
            .map(|e| HistoryLine {
                text: present::change_line(&e.who, e.change.kind, &e.change.fields.fields()),
                day: present::change_day(e.change.at, date_format.as_stored(), &tz),
                at_ms: e.change.at.timestamp_millis(),
            })
            .collect())
    }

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

    pub fn set_backup_folder(&self, folder: Option<String>) -> Result<()> {
        let chosen = folder.as_deref().map(validate::existing_dir).transpose()?;
        let conn = self.own_connection()?;
        backup::set_folder(&conn, chosen.as_deref())?;
        Ok(())
    }

    pub fn back_up_now(&self) -> Result<Option<String>> {
        let conn = self.own_connection()?;
        let made = backup::daily(&conn, &self.paths, backup::KEEP)?;
        Ok(made.as_deref().map(path_string))
    }

    pub fn export_markdown(&self, user_id: String, parent_dir: String) -> Result<ExportResult> {
        validate::id(&user_id)?;
        let folder = validate::existing_dir(&parent_dir)?.join(EXPORT_FOLDER);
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
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn own_connection(&self) -> Result<Connection> {
        Ok(db::open(&self.paths.db_path)?)
    }

    fn client_for(&self, user_id: &str) -> Result<Sources> {
        let email = models::get_user(&self.conn(), user_id)?.email;
        Ok(self.sources.with_contact(email.as_deref()))
    }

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

fn local_today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

fn check_name(name: &str) -> Result<()> {
    if name.trim().chars().nth(MAX_NAME_CHARS).is_some() {
        return Err(invalid("that name is too long"));
    }
    Ok(())
}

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
