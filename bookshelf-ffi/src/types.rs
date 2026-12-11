use std::path::Path;

use bookshelf_core::models::{self, Milestone, UserSettings};
use bookshelf_core::paths::{self, AppPaths};
use bookshelf_core::{history, theme};

use crate::books::{BookField, BookSource};
use crate::{CoreError, Result};

pub(crate) fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

pub(crate) fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub(crate) fn cover_file(paths: &AppPaths, cover_path: Option<&str>) -> Option<String> {
    cover_path.map(|name| path_string(&paths.cover_file(name)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Channel {
    Stable,
    Preview,
}

impl From<Channel> for paths::Channel {
    fn from(c: Channel) -> Self {
        match c {
            Channel::Stable => paths::Channel::Stable,
            Channel::Preview => paths::Channel::Preview,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub email: Option<String>,
}

impl From<models::User> for Profile {
    fn from(u: models::User) -> Self {
        Self {
            id: u.id,
            name: u.name,
            email: u.email,
        }
    }
}

macro_rules! stored_enum {
    (
        $(#[$meta:meta])*
        $name:ident (default $default:ident) {
            $( $(#[$vmeta:meta])* $variant:ident = $stored:literal, )+
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )+
        }

        impl $name {
            pub(crate) fn as_stored(self) -> &'static str {
                match self {
                    $( Self::$variant => $stored, )+
                }
            }

            pub(crate) fn from_stored(s: &str) -> Self {
                match s {
                    $( $stored => Self::$variant, )+
                    _ => Self::$default,
                }
            }
        }
    };
}

stored_enum! {
    Shelf (default Reading) {
        Reading = "reading",
        Finished = "finished",
        Eventually = "eventually",
    }
}

impl From<Shelf> for Milestone {
    fn from(s: Shelf) -> Self {
        match s {
            Shelf::Reading => Milestone::Reading,
            Shelf::Finished => Milestone::Finished,
            Shelf::Eventually => Milestone::Eventually,
        }
    }
}

impl From<Milestone> for Shelf {
    fn from(m: Milestone) -> Self {
        match m {
            Milestone::Reading => Shelf::Reading,
            Milestone::Finished => Shelf::Finished,
            Milestone::Eventually => Shelf::Eventually,
        }
    }
}

stored_enum! {
    Theme (default System) {
        System = "system",
        Light = "light",
        Dark = "dark",
    }
}

stored_enum! {
    HeadingFont (default Serif) {
        Serif = "serif",
        Sans = "sans",
    }
}

stored_enum! {
    WritingFont (default IaDuo) {
        IaDuo = "ia_duo",
        Serif = "serif",
        Sans = "sans",
        Mono = "mono",
    }
}

stored_enum! {
    LineSpacing (default Normal) {
        Tight = "tight",
        Normal = "normal",
        Airy = "airy",
    }
}

stored_enum! {
    PageWidth (default Medium) {
        Narrow = "narrow",
        Medium = "medium",
        Wide = "wide",
    }
}

stored_enum! {
    DateFormat (default Long) {
        Long = "long",
        MonthDayYear = "mm_dd_yyyy",
        DayMonthYear = "dd_mm_yyyy",
        YearMonthDay = "yyyy_mm_dd",
    }
}

stored_enum! {
    WeekStart (default Sunday) {
        Sunday = "sunday",
        Monday = "monday",
    }
}

const WRITING_SIZES: std::ops::RangeInclusive<u32> = 10..=28;

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ProfileSettings {
    pub user_id: String,
    pub theme: Theme,
    pub accent: String,
    pub heading_font: HeadingFont,
    pub writing_font: WritingFont,
    pub writing_size: u32,
    pub line_spacing: LineSpacing,
    pub page_width: PageWidth,
    pub focus_default: bool,
    pub date_format: DateFormat,
    pub week_start: WeekStart,
    pub start_shelf: Shelf,
}

impl ProfileSettings {
    pub(crate) fn from_stored(s: &UserSettings) -> Self {
        let accent = match theme::parse_hex(&s.accent) {
            Some(rgb) => theme::to_hex(rgb),
            None => models::DEFAULT_ACCENT.to_string(),
        };
        let size = s.writing_size.clamp(
            i64::from(*WRITING_SIZES.start()),
            i64::from(*WRITING_SIZES.end()),
        );
        Self {
            user_id: s.user_id.clone(),
            theme: Theme::from_stored(&s.theme),
            accent,
            heading_font: HeadingFont::from_stored(&s.heading_font),
            writing_font: WritingFont::from_stored(&s.writing_font),
            writing_size: u32::try_from(size).unwrap_or(*WRITING_SIZES.start()),
            line_spacing: LineSpacing::from_stored(&s.line_spacing),
            page_width: PageWidth::from_stored(&s.page_width),
            focus_default: s.focus_default,
            date_format: DateFormat::from_stored(&s.date_format),
            week_start: WeekStart::from_stored(&s.week_start),
            start_shelf: Shelf::from_stored(&s.start_tab),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if !WRITING_SIZES.contains(&self.writing_size) {
            return Err(invalid("the text size must be between 10 and 28 points"));
        }
        if theme::parse_hex(&self.accent).is_none() {
            return Err(invalid("the accent must be a color like #2d71e5"));
        }
        Ok(())
    }

    pub(crate) fn apply_to(&self, stored: &mut UserSettings) {
        stored.theme = self.theme.as_stored().into();
        stored.accent = self.accent.to_ascii_lowercase();
        stored.heading_font = self.heading_font.as_stored().into();
        stored.writing_font = self.writing_font.as_stored().into();
        stored.writing_size = i64::from(self.writing_size);
        stored.line_spacing = self.line_spacing.as_stored().into();
        stored.page_width = self.page_width.as_stored().into();
        stored.focus_default = self.focus_default;
        stored.date_format = self.date_format.as_stored().into();
        stored.week_start = self.week_start.as_stored().into();
        stored.start_tab = self.start_shelf.as_stored().into();
    }

    pub(crate) fn to_stored(&self) -> UserSettings {
        let mut s = UserSettings::defaults();
        s.user_id.clone_from(&self.user_id);
        self.apply_to(&mut s);
        s
    }
}

pub(crate) fn invalid(message: &str) -> CoreError {
    bookshelf_core::Error::Invalid(message.into()).into()
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SearchResult {
    pub source: BookSource,
    pub external_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub author: Option<String>,
    pub isbn: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub published_date: Option<String>,
    pub page_count: Option<i64>,
    pub cover_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub cover_id: Option<i64>,
    pub edition_key: Option<String>,
    #[uniffi(default = None)]
    pub description_from: Option<BookSource>,
}

const MAX_FIELD_CHARS: usize = 2000;

impl SearchResult {
    pub(crate) fn validate(&self) -> Result<()> {
        let blank_or_long =
            |s: &str| s.trim().is_empty() || s.chars().nth(MAX_FIELD_CHARS).is_some();
        if blank_or_long(&self.external_id) {
            return Err(invalid(match self.source {
                BookSource::OpenLibrary => "that book has no Open Library key",
                _ => "that book has no id from its source",
            }));
        }
        if self.source == BookSource::AddedByHand {
            return Err(invalid("that isn't a search result"));
        }
        if blank_or_long(&self.title) {
            return Err(invalid("that book has no title"));
        }
        if self.cover_id.is_some_and(|id| id <= 0) {
            return Err(invalid("that isn't a cover"));
        }
        if self.edition_key.as_deref().is_some_and(blank_or_long) {
            return Err(invalid("that book's edition has no Open Library key"));
        }
        let long = |s: &Option<String>| s.as_deref().is_some_and(|s| s.len() > MAX_FIELD_CHARS);
        if long(&self.cover_url) || long(&self.thumbnail_url) {
            return Err(invalid("that isn't a cover"));
        }
        Ok(())
    }
}

impl From<models::NewBook> for SearchResult {
    fn from(b: models::NewBook) -> Self {
        Self {
            source: b.provider.into(),
            external_id: b.external_id,
            title: b.title,
            subtitle: b.subtitle,
            author: b.author,
            isbn: b.isbn,
            publisher: b.publisher,
            description: b.description,
            published_date: b.published_date,
            page_count: b.page_count,
            cover_url: b.cover_url,
            thumbnail_url: b.thumbnail_url,
            cover_id: b.cover_id,
            edition_key: b.edition_key,
            description_from: b.description_from.map(Into::into),
        }
    }
}

impl From<SearchResult> for models::NewBook {
    fn from(b: SearchResult) -> Self {
        Self {
            provider: b.source.into(),
            external_id: b.external_id,
            title: b.title,
            subtitle: b.subtitle,
            author: b.author,
            isbn: b.isbn,
            publisher: b.publisher,
            description: b.description,
            published_date: b.published_date,
            page_count: b.page_count,
            cover_url: b.cover_url,
            cover_id: b.cover_id,
            edition_key: b.edition_key,
            open_library_ids: vec![],
            thumbnail_url: b.thumbnail_url,
            description_from: b.description_from.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BookInfo {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub author: Option<String>,
    pub isbn: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    pub published_date: Option<String>,
    pub page_count: Option<i64>,
    pub cover_path: Option<String>,
    pub source: BookSource,
    pub is_edited: bool,
    pub has_history: bool,
    pub edited_fields: Vec<BookField>,
    pub edited_at_ms: Option<i64>,
    pub editors: Vec<BookEditor>,
    pub description_credit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BookEditor {
    pub user_id: Option<String>,
    pub name: Option<String>,
}

impl BookInfo {
    pub(crate) fn load(
        conn: &bookshelf_core::rusqlite::Connection,
        b: models::Book,
        paths: &AppPaths,
    ) -> Result<Self> {
        let mut editors = Vec::new();
        if !b.edited.is_empty() {
            let changes = history::changes(conn, &b.id)?;
            for user_id in history::current_editor_ids(&b, &changes) {
                let name = match user_id.as_deref() {
                    Some(id) => match models::get_user(conn, id) {
                        Ok(user) => Some(user.name),
                        Err(bookshelf_core::Error::NotFound) => None,
                        Err(e) => return Err(e.into()),
                    },
                    None => None,
                };
                editors.push(BookEditor { user_id, name });
            }
        }
        let has_history = history::has_changes(conn, &b.id)?;
        Ok(Self::new(b, paths, editors, has_history))
    }

    fn new(b: models::Book, paths: &AppPaths, editors: Vec<BookEditor>, has_history: bool) -> Self {
        Self {
            editors,
            has_history,
            description_credit: b.description_credit().map(str::to_owned),
            cover_path: cover_file(paths, b.cover_path.as_deref()),
            source: b.source().into(),
            is_edited: !b.edited.is_empty(),
            edited_fields: b.edited.fields().into_iter().map(BookField::from).collect(),
            edited_at_ms: b
                .edited_at
                .filter(|_| !b.edited.is_empty())
                .map(|t| t.timestamp_millis()),
            id: b.id,
            title: b.title,
            subtitle: b.subtitle,
            author: b.author,
            isbn: b.isbn,
            publisher: b.publisher,
            description: b.description,
            published_date: b.published_date,
            page_count: b.page_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct EntryDetail {
    pub summary_id: String,
    pub user_id: String,
    pub book: BookInfo,
    pub started: Option<String>,
    pub finished: Option<String>,
    pub days: Option<i64>,
    pub body: String,
    pub shelf: Shelf,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl EntryDetail {
    pub(crate) fn new(s: models::Summary, book: BookInfo) -> Self {
        Self {
            shelf: s.milestone().into(),
            summary_id: s.id,
            user_id: s.user_id,
            book,
            started: s.started_on.map(|d| d.to_string()),
            finished: s.finished_on.map(|d| d.to_string()),
            days: s.days_to_complete,
            body: s.body,
            created_at_ms: s.created_at.timestamp_millis(),
            updated_at_ms: s.updated_at.timestamp_millis(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ShelfView {
    pub rows: Vec<ShelfRow>,
    pub total: u32,
    pub this_year: u32,
    pub count_line: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
#[allow(clippy::large_enum_variant)]
pub enum ShelfRow {
    YearHeading {
        year: i32,
        count: u32,
        label: String,
    },
    Entry {
        item: ShelfEntry,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ShelfEntry {
    pub summary_id: String,
    pub book_id: String,
    pub title: String,
    pub author: Option<String>,
    pub cover_path: Option<String>,
    pub meta: String,
    pub excerpt: String,
    pub empty_note: Option<String>,
    pub haystack: String,
    pub is_edited: bool,
    pub edited_words: Option<String>,
}

impl ShelfView {
    pub(crate) fn new(
        view: bookshelf_core::present::ShelfView<'_>,
        paths: &AppPaths,
        edited_words: &std::collections::HashMap<String, String>,
    ) -> Self {
        use bookshelf_core::present::ShelfRow as Row;
        let rows = view
            .rows
            .into_iter()
            .map(|row| match row {
                Row::Year(y) => ShelfRow::YearHeading {
                    year: y.year,
                    count: count(y.count),
                    label: y.count_label,
                },
                Row::Entry(e) => {
                    let (book, summary) = (&e.item.book, &e.item.summary);
                    ShelfRow::Entry {
                        item: ShelfEntry {
                            summary_id: summary.id.clone(),
                            book_id: book.id.clone(),
                            title: book.title.clone(),
                            author: book.author.clone(),
                            cover_path: cover_file(paths, book.cover_path.as_deref()),
                            meta: e.meta,
                            excerpt: e.excerpt,
                            empty_note: e.empty_note.map(str::to_owned),
                            haystack: e.haystack,
                            is_edited: !book.edited.is_empty(),
                            edited_words: edited_words.get(&book.id).cloned(),
                        },
                    }
                }
            })
            .collect();
        Self {
            rows,
            total: count(view.total),
            this_year: count(view.this_year),
            count_line: view.count_line,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SaveResult {
    pub words: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BackupStatus {
    pub folder: String,
    pub is_custom: bool,
    pub available: bool,
    pub latest: Option<String>,
    pub keep: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ExportResult {
    pub count: u32,
    pub folder: String,
}
