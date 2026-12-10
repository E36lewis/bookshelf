//! Books from many sources, and the user's own (#43): the records and
//! enums for searching the sources (the usual two, Open Library and
//! Inventaire, and the backups), adding a book by hand, editing a book,
//! and "Update from a source…". The calls are on `Journal`; see
//! docs/api-issue-43.md for the whole flow.

use std::sync::{Condvar, Mutex, MutexGuard};

use bookshelf_core::edits::{self, CoverEdit};
use bookshelf_core::models::{Marker, NewBook, Provider};
use bookshelf_core::paths::AppPaths;
use bookshelf_core::sources::{self, Answer, Query, Search};
use bookshelf_core::{covers, present};

use crate::types::{cover_file, invalid, DateFormat, SearchResult};
use crate::{validate, Result};

/// Where a book's details came from: a source, or the user ("Added by
/// hand").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum BookSource {
    /// openlibrary.org. Usual.
    OpenLibrary,
    /// inventaire.io: open data from Wikidata. Usual.
    Inventaire,
    /// No source: the user entered the book's details. Never searched.
    AddedByHand,
    /// loc.gov. A backup: slow, no covers, no ISBN searches.
    LibraryOfCongress,
    /// The Deutsche Nationalbibliothek's catalogue. A backup.
    GermanNationalLibrary,
    /// The Bibliothèque nationale de France's catalogue. A backup.
    FrenchNationalLibrary,
    /// Crossref: academic and research books. A backup.
    Crossref,
    /// HathiTrust: ISBN searches only. A backup.
    HathiTrust,
}

impl From<Provider> for BookSource {
    fn from(p: Provider) -> Self {
        match p {
            Provider::OpenLibrary => BookSource::OpenLibrary,
            Provider::Inventaire => BookSource::Inventaire,
            Provider::ByHand => BookSource::AddedByHand,
            Provider::LibraryOfCongress => BookSource::LibraryOfCongress,
            Provider::GermanNationalLibrary => BookSource::GermanNationalLibrary,
            Provider::FrenchNationalLibrary => BookSource::FrenchNationalLibrary,
            Provider::Crossref => BookSource::Crossref,
            Provider::HathiTrust => BookSource::HathiTrust,
        }
    }
}

impl From<BookSource> for Provider {
    fn from(s: BookSource) -> Self {
        match s {
            BookSource::OpenLibrary => Provider::OpenLibrary,
            BookSource::Inventaire => Provider::Inventaire,
            BookSource::AddedByHand => Provider::ByHand,
            BookSource::LibraryOfCongress => Provider::LibraryOfCongress,
            BookSource::GermanNationalLibrary => Provider::GermanNationalLibrary,
            BookSource::FrenchNationalLibrary => Provider::FrenchNationalLibrary,
            BookSource::Crossref => Provider::Crossref,
            BookSource::HathiTrust => Provider::HathiTrust,
        }
    }
}

/// A source's name for people: "Open Library", "Inventaire", "Added by
/// hand". For the pill, use `book_source_pill`.
#[uniffi::export]
pub fn book_source_name(source: BookSource) -> String {
    Provider::from(source).name().to_string()
}

/// The source pill's words: "From Open Library", or "Added by hand".
#[uniffi::export]
pub fn book_source_pill(source: BookSource) -> String {
    Provider::from(source).pill()
}

/// How a source's results are marked beside the pill, so the two usual
/// sources' results can be told apart without relying on color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SourceMarker {
    /// A filled round dot: Open Library.
    Dot,
    /// A filled square: Inventaire.
    Square,
    /// An outline only (a ring): the backup sources.
    Outline,
    /// No marker: a book added by hand.
    Hidden,
}

impl From<Marker> for SourceMarker {
    fn from(m: Marker) -> Self {
        match m {
            Marker::Dot => SourceMarker::Dot,
            Marker::Square => SourceMarker::Square,
            Marker::Outline => SourceMarker::Outline,
            Marker::Hidden => SourceMarker::Hidden,
        }
    }
}

/// How a source's results are marked (see `SourceMarker`).
#[uniffi::export]
pub fn book_source_marker(source: BookSource) -> SourceMarker {
    Provider::from(source).marker().into()
}

/// One source to search, for the list of sources ("Advanced search",
/// "Search these every time").
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SourceInfo {
    /// Which one.
    pub source: BookSource,
    /// Its name: "Library of Congress".
    pub name: String,
    /// One line about it: "US library catalogue · slow, up to 30 s · no
    /// covers".
    pub note: String,
    /// One of the usual sources (Open Library, Inventaire), searched
    /// every time unless the profile picked others. The rest are the
    /// backups.
    pub usual: bool,
    /// How its results are marked.
    pub marker: SourceMarker,
}

/// Every source to search, usual ones first, in the order results are
/// merged. (Not "Added by hand", which is no source.) The backups are the
/// ones that aren't `usual`.
#[uniffi::export]
pub fn book_sources() -> Vec<SourceInfo> {
    Provider::ALL
        .into_iter()
        .map(|p| SourceInfo {
            source: p.into(),
            name: p.name().to_owned(),
            note: p.note().to_owned(),
            usual: p.is_usual(),
            marker: p.marker().into(),
        })
        .collect()
}

/// A book detail the user can change by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum BookField {
    /// The title.
    Title,
    /// The subtitle.
    Subtitle,
    /// The author(s).
    Author,
    /// The publisher.
    Publisher,
    /// The year (`published_date`; free text, usually a year).
    PublishedDate,
    /// The page count.
    PageCount,
    /// The ISBN.
    Isbn,
    /// The description ("About this book").
    Description,
    /// The cover image.
    Cover,
}

impl From<edits::BookField> for BookField {
    fn from(f: edits::BookField) -> Self {
        use edits::BookField as F;
        match f {
            F::Title => BookField::Title,
            F::Subtitle => BookField::Subtitle,
            F::Author => BookField::Author,
            F::Publisher => BookField::Publisher,
            F::PublishedDate => BookField::PublishedDate,
            F::PageCount => BookField::PageCount,
            F::Isbn => BookField::Isbn,
            F::Description => BookField::Description,
            F::Cover => BookField::Cover,
        }
    }
}

impl From<BookField> for edits::BookField {
    fn from(f: BookField) -> Self {
        use edits::BookField as F;
        match f {
            BookField::Title => F::Title,
            BookField::Subtitle => F::Subtitle,
            BookField::Author => F::Author,
            BookField::Publisher => F::Publisher,
            BookField::PublishedDate => F::PublishedDate,
            BookField::PageCount => F::PageCount,
            BookField::Isbn => F::Isbn,
            BookField::Description => F::Description,
            BookField::Cover => F::Cover,
        }
    }
}

/// A field's name in a sentence, lowercase except "ISBN": "title",
/// "year", "pages", "cover".
#[uniffi::export]
pub fn book_field_label(field: BookField) -> String {
    edits::BookField::from(field).label().to_string()
}

/// The book page's note on the user's changes, from a `BookInfo`'s
/// `edited_fields` and `edited_at_ms`: "You changed: title, cover · Dec
/// 10, 2026", the date as the profile writes dates, on the local day
/// (`utc_offset_minutes` east of UTC, as for `Journal::shelf`). Empty when
/// `fields` is.
#[uniffi::export]
pub fn edited_line(
    fields: Vec<BookField>,
    edited_at_ms: i64,
    date_format: DateFormat,
    utc_offset_minutes: i32,
) -> Result<String> {
    let tz = validate::utc_offset(utc_offset_minutes)?;
    let at = chrono::DateTime::from_timestamp_millis(edited_at_ms)
        .ok_or_else(|| invalid("that time isn't valid"))?;
    let fields: Vec<edits::BookField> = fields.into_iter().map(Into::into).collect();
    Ok(present::edited_line(
        &fields,
        at,
        date_format.as_stored(),
        &tz,
    ))
}

// ---------------------------------------------------------------- search

/// What a search looks in. Each source maps it to its own search; one
/// that can't says so in its status (`SourceState::Skipped`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, uniffi::Enum)]
pub enum SearchBy {
    /// Anything: title, author, words, or an ISBN on its own.
    #[default]
    Anything,
    /// The title.
    Title,
    /// The author.
    Author,
    /// An ISBN (10 or 13 digits; spaces and dashes are fine).
    Isbn,
}

impl From<SearchBy> for sources::SearchBy {
    fn from(by: SearchBy) -> Self {
        match by {
            SearchBy::Anything => sources::SearchBy::Anything,
            SearchBy::Title => sources::SearchBy::Title,
            SearchBy::Author => sources::SearchBy::Author,
            SearchBy::Isbn => sources::SearchBy::Isbn,
        }
    }
}

/// How one source's part of a search stands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SourceState {
    /// Still waiting for its answer ("Searching…"). The Library of
    /// Congress often takes half a minute.
    Searching,
    /// It found this many (some may be listed once with another source's
    /// copy of the same book).
    Found {
        /// How many.
        count: u32,
    },
    /// It answered, and found nothing.
    NothingFound,
    /// It wasn't asked: it can't do this kind of search.
    Skipped {
        /// Why, to show as its status: "Needs an ISBN", "Can't search by
        /// ISBN".
        reason: String,
    },
    /// It couldn't be searched (offline, too slow, an error); its results
    /// are missing.
    Unavailable {
        /// Why, as a sentence ("Crossref is turning requests away for
        /// now…").
        message: String,
    },
}

/// One asked source's state.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SourceStatus {
    /// Which one.
    pub source: BookSource,
    /// How it stands.
    pub state: SourceState,
}

/// A search of several sources, as it stands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BookSearch {
    /// The results so far, merged: best match first, the sources taking
    /// turns, a book two sources found listed once (the fuller copy, its
    /// gaps filled from the other).
    pub results: Vec<SearchResult>,
    /// Every asked source and its state, in `book_sources` order.
    pub sources: Vec<SourceStatus>,
    /// Whether every source has answered (or was skipped).
    pub finished: bool,
}

impl From<&Search> for BookSearch {
    fn from(search: &Search) -> Self {
        BookSearch {
            results: search
                .results()
                .into_iter()
                .map(SearchResult::from)
                .collect(),
            sources: search
                .states()
                .into_iter()
                .map(|(p, state)| SourceStatus {
                    source: p.into(),
                    state: match state {
                        sources::SourceState::Searching => SourceState::Searching,
                        sources::SourceState::Found(n) => SourceState::Found {
                            count: u32::try_from(n).unwrap_or(u32::MAX),
                        },
                        sources::SourceState::NothingFound => SourceState::NothingFound,
                        sources::SourceState::Skipped(why) => SourceState::Skipped {
                            reason: why.sentence().to_owned(),
                        },
                        sources::SourceState::Unavailable(e) => SourceState::Unavailable {
                            message: e.user_message(),
                        },
                    },
                })
                .collect(),
            finished: search.is_finished(),
        }
    }
}

/// A search running in the background, one thread per source, from
/// `Journal::start_search`. Ask how it stands as often as you like
/// (`latest`), or wait for each change on a worker thread (`next_update`)
/// and show results as each source answers. `cancel` (or dropping it)
/// stops listening; a source still being asked finishes on its own, and
/// its answer is dropped.
#[derive(uniffi::Object)]
pub struct SearchHandle {
    state: Mutex<HandleState>,
    changed: Condvar,
}

struct HandleState {
    search: Search,
    /// Bumped on every answer.
    version: u64,
    /// The version `next_update` last gave.
    given: Option<u64>,
    cancelled: bool,
}

impl SearchHandle {
    pub(crate) fn new(search: Search) -> Self {
        Self {
            state: Mutex::new(HandleState {
                search,
                version: 0,
                given: None,
                cancelled: false,
            }),
            changed: Condvar::new(),
        }
    }

    /// Records a source's answer (from its thread) and wakes the waiters.
    pub(crate) fn record(&self, provider: Provider, answer: Answer) {
        let mut state = self.lock();
        if state.cancelled {
            return;
        }
        state.search.record(provider, answer);
        state.version += 1;
        self.changed.notify_all();
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.lock().cancelled
    }

    fn lock(&self) -> MutexGuard<'_, HandleState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[uniffi::export]
impl SearchHandle {
    /// How the search stands now. Never waits.
    pub fn latest(&self) -> BookSearch {
        BookSearch::from(&self.lock().search)
    }

    /// Waits for the search to change, then says how it stands: the first
    /// call answers at once, each later one when another source has
    /// answered. `None` once the finished state has been given, or after
    /// `cancel`. Blocks: call it in a loop on a worker thread. Every
    /// source has a timeout (45 s at most), so it ends.
    pub fn next_update(&self) -> Option<BookSearch> {
        let mut state = self.lock();
        loop {
            if state.cancelled {
                return None;
            }
            if state.given != Some(state.version) {
                state.given = Some(state.version);
                return Some(BookSearch::from(&state.search));
            }
            if state.search.is_finished() {
                return None;
            }
            state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Whether every source has answered (or was skipped).
    pub fn is_finished(&self) -> bool {
        self.lock().search.is_finished()
    }

    /// Stops listening: a waiting `next_update` returns `None`, and later
    /// answers are dropped.
    pub fn cancel(&self) {
        self.lock().cancelled = true;
        self.changed.notify_all();
    }
}

/// A search's query, checked: not too long.
pub(crate) fn query(text: &str, by: SearchBy, max_chars: usize) -> Result<Query> {
    if text.trim().chars().nth(max_chars).is_some() {
        return Err(invalid("that search is too long"));
    }
    Ok(Query::new(by.into(), text))
}

// ---------------------------------------------------------------- edits

/// The edit form, saved: every field as the form shows it. Fill it from
/// the `BookInfo`, change what the user changed, and pass it whole to
/// `Journal::edit_book`. Only fields that differ from the book count as
/// the user's edits. Blank text is none.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BookEdit {
    /// The title. Required.
    pub title: String,
    /// The subtitle.
    pub subtitle: Option<String>,
    /// The author(s).
    pub author: Option<String>,
    /// The publisher.
    pub publisher: Option<String>,
    /// The year (free text).
    pub published_date: Option<String>,
    /// The page count, 1 to 100,000.
    pub page_count: Option<i64>,
    /// The ISBN: 10 or 13 digits; spaces and dashes are fine, and are
    /// dropped.
    pub isbn: Option<String>,
    /// The description. Line breaks are kept.
    pub description: Option<String>,
    /// What to do with the cover.
    pub cover: CoverChange,
}

/// What `Journal::edit_book` does with the cover.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoverChange {
    /// Leave it as it is.
    Keep,
    /// No cover, and none is filled in later.
    Remove,
    /// The image file at `path` (absolute), as the user picked it. JPEG,
    /// PNG, GIF or WebP, at most 20 MB and 40 megapixels; the type is read
    /// from the file, not its name. A copy is kept; the file is left alone.
    FromFile {
        /// The file's absolute path.
        path: String,
    },
    /// An image's bytes (pasted, or dropped from another app). The same
    /// rules as `FromFile`.
    FromBytes {
        /// The image file's bytes.
        bytes: Vec<u8>,
    },
}

impl BookEdit {
    /// The core's edit. Reads a picked file (outside the journal's lock).
    pub(crate) fn into_core(self) -> Result<edits::BookEdit> {
        let cover = match self.cover {
            CoverChange::Keep => CoverEdit::Keep,
            CoverChange::Remove => CoverEdit::Remove,
            CoverChange::FromFile { path } => {
                let path = validate::absolute_file(&path)?;
                CoverEdit::Image(covers::read_image_file(&path)?)
            }
            CoverChange::FromBytes { bytes } => CoverEdit::Image(bytes),
        };
        Ok(edits::BookEdit {
            title: self.title,
            subtitle: self.subtitle,
            author: self.author,
            publisher: self.publisher,
            published_date: self.published_date,
            page_count: self.page_count,
            isbn: self.isbn,
            description: self.description,
            cover,
        })
    }
}

// ------------------------------------------------- update from a source

/// One detail of the book next to the source's.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct FieldComparison {
    /// Which detail.
    pub field: BookField,
    /// What the book has now. For the cover: its image's absolute path.
    pub current: Option<String>,
    /// What the source has. For the cover: the image's https URL (show
    /// `BookComparison::incoming_cover_thumbnail_url` instead).
    pub incoming: Option<String>,
    /// Both say the same (spacing aside, and an ISBN in either form).
    pub same: bool,
    /// Worth a row with a tick box: the source has a value and it
    /// differs. Show only these.
    pub offered: bool,
    /// The book's value is the user's own edit: ticking this replaces
    /// it, so warn.
    pub edited_by_you: bool,
    /// Whether its box starts ticked: the book has nothing there and it
    /// isn't the user's edit. An edit never starts ticked.
    pub ticked: bool,
}

/// A book next to a source's best match, for "Update from a source…".
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BookComparison {
    /// The book being updated.
    pub book_id: String,
    /// The source the match is from.
    pub source: BookSource,
    /// The match's title and subtitle, "Halo: New Blood", to say which
    /// book was found.
    pub found_title: String,
    /// Every field, in form order, compared.
    pub fields: Vec<FieldComparison>,
    /// Whether any field is `offered`. If not, the book already says
    /// everything the source does.
    pub has_changes: bool,
    /// A small version of the source's cover, for the cover row: pass it
    /// to `Journal::search_thumbnail`.
    pub incoming_cover_thumbnail_url: Option<String>,
}

/// A source's best match for a saved book, kept whole inside the core
/// between showing the comparison and applying it, so what's applied is
/// exactly what was shown. Get one from `Journal::find_source_match`.
#[derive(uniffi::Object)]
pub struct SourceMatch {
    pub(crate) book_id: String,
    pub(crate) candidate: NewBook,
    pub(crate) comparison: BookComparison,
}

#[uniffi::export]
impl SourceMatch {
    /// The comparison to show.
    pub fn comparison(&self) -> BookComparison {
        self.comparison.clone()
    }

    /// Of `fields` (those ticked), the ones that would replace the user's
    /// own edits: warn about these before applying. In form order.
    pub fn edits_among(&self, fields: Vec<BookField>) -> Vec<BookField> {
        self.comparison
            .fields
            .iter()
            .filter(|f| f.edited_by_you && fields.contains(&f.field))
            .map(|f| f.field)
            .collect()
    }
}

impl SourceMatch {
    pub(crate) fn new(
        book_id: String,
        candidate: NewBook,
        fields: Vec<edits::FieldComparison>,
        paths: &AppPaths,
    ) -> Self {
        let fields: Vec<FieldComparison> = fields
            .into_iter()
            .map(|f| FieldComparison {
                current: if f.field == edits::BookField::Cover {
                    cover_file(paths, f.current.as_deref())
                } else {
                    f.current
                },
                field: f.field.into(),
                incoming: f.incoming,
                same: f.same,
                offered: f.offered,
                edited_by_you: f.edited,
                ticked: f.ticked,
            })
            .collect();
        let found_title = match &candidate.subtitle {
            Some(sub) => format!("{}: {sub}", candidate.title),
            None => candidate.title.clone(),
        };
        let comparison = BookComparison {
            book_id: book_id.clone(),
            source: candidate.provider.into(),
            found_title,
            has_changes: fields.iter().any(|f| f.offered),
            fields,
            incoming_cover_thumbnail_url: candidate
                .thumbnail_url
                .clone()
                .or_else(|| candidate.cover_url.clone()),
        };
        Self {
            book_id,
            candidate,
            comparison,
        }
    }
}
