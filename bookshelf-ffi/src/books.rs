use std::sync::{Condvar, Mutex, MutexGuard};

use bookshelf_core::edits::{self, CoverEdit};
use bookshelf_core::models::{Editor, Editors, Marker, NewBook, Provider};
use bookshelf_core::paths::AppPaths;
use bookshelf_core::sources::{self, Answer, Query, Search};
use bookshelf_core::{covers, present};

use crate::types::{cover_file, invalid, BookInfo, DateFormat, SearchResult};
use crate::{validate, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum BookSource {
    OpenLibrary,
    Inventaire,
    AddedByHand,
    LibraryOfCongress,
    GermanNationalLibrary,
    FrenchNationalLibrary,
    Crossref,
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

#[uniffi::export]
pub fn book_source_name(source: BookSource) -> String {
    Provider::from(source).name().to_string()
}

#[uniffi::export]
pub fn book_source_pill(source: BookSource) -> String {
    Provider::from(source).pill()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SourceMarker {
    Dot,
    Square,
    Outline,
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

#[uniffi::export]
pub fn book_source_marker(source: BookSource) -> SourceMarker {
    Provider::from(source).marker().into()
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SourceInfo {
    pub source: BookSource,
    pub name: String,
    pub note: String,
    pub usual: bool,
    pub marker: SourceMarker,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum BookField {
    Title,
    Subtitle,
    Author,
    Publisher,
    PublishedDate,
    PageCount,
    Isbn,
    Description,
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

#[uniffi::export]
pub fn book_field_label(field: BookField) -> String {
    edits::BookField::from(field).label().to_string()
}

fn editor(book: &BookInfo, viewer_user_id: &str) -> Option<Editors> {
    if !book.is_edited {
        return None;
    }
    let mut who: Vec<Editor> = Vec::new();
    for one in &book.editors {
        let editor = match (&one.user_id, &one.name) {
            (Some(id), _) if id == viewer_user_id => Editor::You,
            (Some(_), Some(name)) => Editor::Named(name.clone()),
            _ => Editor::Someone,
        };
        if !who.contains(&editor) {
            who.push(editor);
        }
    }
    Some(if book.editors.len() > 1 {
        Editors::Many(who)
    } else {
        Editors::One(who.pop().unwrap_or(Editor::Someone))
    })
}

#[uniffi::export]
pub fn edited_pill(book: BookInfo, viewer_user_id: String) -> Option<String> {
    editor(&book, &viewer_user_id).map(|who| who.pill())
}

#[uniffi::export]
pub fn edited_line(
    book: BookInfo,
    viewer_user_id: String,
    date_format: DateFormat,
    utc_offset_minutes: i32,
) -> Result<Option<String>> {
    let tz = validate::utc_offset(utc_offset_minutes)?;
    let (Some(who), Some(at_ms)) = (editor(&book, &viewer_user_id), book.edited_at_ms) else {
        return Ok(None);
    };
    let at = chrono::DateTime::from_timestamp_millis(at_ms)
        .ok_or_else(|| invalid("that time isn't valid"))?;
    let fields: Vec<edits::BookField> = book.edited_fields.into_iter().map(Into::into).collect();
    Ok(Some(present::edited_line(
        &who,
        &fields,
        at,
        date_format.as_stored(),
        &tz,
    )))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, uniffi::Enum)]
pub enum SearchBy {
    #[default]
    Anything,
    Title,
    Author,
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

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SourceState {
    Searching,
    Found { count: u32 },
    NothingFound,
    Skipped { reason: String },
    Unavailable { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SourceStatus {
    pub source: BookSource,
    pub state: SourceState,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BookSearch {
    pub results: Vec<SearchResult>,
    pub sources: Vec<SourceStatus>,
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

#[derive(uniffi::Object)]
pub struct SearchHandle {
    state: Mutex<HandleState>,
    changed: Condvar,
}

struct HandleState {
    search: Search,
    version: u64,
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
    pub fn latest(&self) -> BookSearch {
        BookSearch::from(&self.lock().search)
    }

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

    pub fn is_finished(&self) -> bool {
        self.lock().search.is_finished()
    }

    pub fn cancel(&self) {
        self.lock().cancelled = true;
        self.changed.notify_all();
    }
}

pub(crate) fn query(text: &str, by: SearchBy, max_chars: usize) -> Result<Query> {
    if text.trim().chars().nth(max_chars).is_some() {
        return Err(invalid("that search is too long"));
    }
    Ok(Query::new(by.into(), text))
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BookEdit {
    pub title: String,
    pub subtitle: Option<String>,
    pub author: Option<String>,
    pub publisher: Option<String>,
    pub published_date: Option<String>,
    pub page_count: Option<i64>,
    pub isbn: Option<String>,
    pub description: Option<String>,
    pub cover: CoverChange,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoverChange {
    Keep,
    Remove,
    FromFile { path: String },
    FromBytes { bytes: Vec<u8> },
}

impl BookEdit {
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

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct FieldComparison {
    pub field: BookField,
    pub current: Option<String>,
    pub incoming: Option<String>,
    pub same: bool,
    pub offered: bool,
    pub edited: bool,
    pub ticked: bool,
    #[uniffi(default = None)]
    pub editor: Option<EditedBy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ReplacedEdit {
    pub name: String,
    pub who: EditedBy,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct HistoryLine {
    pub text: String,
    pub day: String,
    pub at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EditedBy {
    You,
    Named { name: String },
    Someone,
}

impl From<Editor> for EditedBy {
    fn from(who: Editor) -> Self {
        match who {
            Editor::You => EditedBy::You,
            Editor::Named(name) => EditedBy::Named { name },
            Editor::Someone => EditedBy::Someone,
        }
    }
}

impl From<EditedBy> for Editor {
    fn from(who: EditedBy) -> Self {
        match who {
            EditedBy::You => Editor::You,
            EditedBy::Named { name } => Editor::Named(name),
            EditedBy::Someone => Editor::Someone,
        }
    }
}

#[uniffi::export]
pub fn edit_mark(who: EditedBy) -> String {
    present::edit_mark(&who.into())
}

#[uniffi::export]
pub fn replace_warning(edits: Vec<ReplacedEdit>) -> Option<String> {
    let edits: Vec<(String, Editor)> = edits.into_iter().map(|e| (e.name, e.who.into())).collect();
    present::replace_warning(&edits)
}

#[uniffi::export]
pub fn replace_button(who: Vec<EditedBy>, ticked: u32) -> String {
    let who: Vec<Editor> = who.into_iter().map(Into::into).collect();
    present::replace_button(&who, ticked as usize)
}

#[uniffi::export]
pub fn replace_tail(who: Vec<EditedBy>) -> String {
    let who: Vec<Editor> = who.into_iter().map(Into::into).collect();
    present::replace_tail(&who)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BookComparison {
    pub book_id: String,
    pub source: BookSource,
    pub found_title: String,
    pub fields: Vec<FieldComparison>,
    pub has_changes: bool,
    pub incoming_cover_thumbnail_url: Option<String>,
}

#[derive(uniffi::Object)]
pub struct SourceMatch {
    pub(crate) book_id: String,
    pub(crate) candidate: NewBook,
    pub(crate) comparison: BookComparison,
}

#[uniffi::export]
impl SourceMatch {
    pub fn comparison(&self) -> BookComparison {
        self.comparison.clone()
    }

    pub fn edits_among(&self, fields: Vec<BookField>) -> Vec<BookField> {
        self.comparison
            .fields
            .iter()
            .filter(|f| f.edited && fields.contains(&f.field))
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
                edited: f.edited,
                ticked: f.ticked,
                editor: f.editor.map(Into::into),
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
