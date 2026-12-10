//! Books from two sources, and the user's own changes to them (#43): the
//! records and enums for searching both sources, editing a book by hand
//! and "Update from a source…". The calls are on `Journal`; see
//! docs/api-issue-43.md for the whole flow.

use bookshelf_core::edits::{self, CoverEdit};
use bookshelf_core::models::{NewBook, Provider};
use bookshelf_core::paths::AppPaths;
use bookshelf_core::{covers, present};

use crate::types::{cover_file, invalid, DateFormat, SearchResult};
use crate::{validate, Result};

/// Where a book's details came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum BookSource {
    /// openlibrary.org.
    OpenLibrary,
    /// Google Books.
    GoogleBooks,
}

impl From<Provider> for BookSource {
    fn from(p: Provider) -> Self {
        match p {
            Provider::OpenLibrary => BookSource::OpenLibrary,
            Provider::GoogleBooks => BookSource::GoogleBooks,
        }
    }
}

impl From<BookSource> for Provider {
    fn from(s: BookSource) -> Self {
        match s {
            BookSource::OpenLibrary => Provider::OpenLibrary,
            BookSource::GoogleBooks => Provider::GoogleBooks,
        }
    }
}

/// A source's name for people: "Open Library", "Google Books". For the
/// pill, "From {name}".
#[uniffi::export]
pub fn book_source_name(source: BookSource) -> String {
    Provider::from(source).name().to_string()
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

/// What a search of both sources found.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BookSearch {
    /// Both sources' results, best match first, each book once.
    pub results: Vec<SearchResult>,
    /// Sources that couldn't be searched: their results are missing.
    /// Empty when both answered. (When neither did, the search is an error
    /// instead.)
    pub unavailable: Vec<SourceProblem>,
}

/// A source that couldn't be searched, and why.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SourceProblem {
    /// Which one.
    pub source: BookSource,
    /// Why, as a sentence ("Google Books is turning requests away for
    /// now…").
    pub message: String,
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
