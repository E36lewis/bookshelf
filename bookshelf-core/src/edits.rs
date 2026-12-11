use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};

use crate::history::{self, ChangeKind, Names};
use crate::models::{self, Book, Editor, NewBook, Provider};
use crate::paths::AppPaths;
use crate::{covers, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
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

impl BookField {
    pub const ALL: [BookField; 9] = [
        BookField::Title,
        BookField::Subtitle,
        BookField::Author,
        BookField::Publisher,
        BookField::PublishedDate,
        BookField::PageCount,
        BookField::Isbn,
        BookField::Description,
        BookField::Cover,
    ];

    pub fn as_stored(self) -> &'static str {
        match self {
            BookField::Title => "title",
            BookField::Subtitle => "subtitle",
            BookField::Author => "author",
            BookField::Publisher => "publisher",
            BookField::PublishedDate => "published_date",
            BookField::PageCount => "page_count",
            BookField::Isbn => "isbn",
            BookField::Description => "description",
            BookField::Cover => "cover",
        }
    }

    pub fn from_stored(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_stored() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            BookField::Title => "title",
            BookField::Subtitle => "subtitle",
            BookField::Author => "author",
            BookField::Publisher => "publisher",
            BookField::PublishedDate => "year",
            BookField::PageCount => "pages",
            BookField::Isbn => "ISBN",
            BookField::Description => "description",
            BookField::Cover => "cover",
        }
    }

    fn bit(self) -> u16 {
        1 << (self as u16)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct EditedFields(u16);

impl EditedFields {
    pub fn contains(self, field: BookField) -> bool {
        self.0 & field.bit() != 0
    }

    pub fn insert(&mut self, field: BookField) {
        self.0 |= field.bit();
    }

    pub fn remove(&mut self, field: BookField) {
        self.0 &= !field.bit();
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn fields(self) -> Vec<BookField> {
        BookField::ALL
            .into_iter()
            .filter(|&f| self.contains(f))
            .collect()
    }

    pub fn to_stored(self) -> String {
        let names: Vec<&str> = self
            .fields()
            .into_iter()
            .map(BookField::as_stored)
            .collect();
        names.join(",")
    }

    pub fn from_stored(s: &str) -> Self {
        let mut out = Self::default();
        for field in s
            .split(',')
            .filter_map(|n| BookField::from_stored(n.trim()))
        {
            out.insert(field);
        }
        out
    }
}

impl FromIterator<BookField> for EditedFields {
    fn from_iter<I: IntoIterator<Item = BookField>>(iter: I) -> Self {
        let mut out = Self::default();
        for f in iter {
            out.insert(f);
        }
        out
    }
}

#[derive(Debug, Clone, Default)]
pub struct BookEdit {
    pub title: String,
    pub subtitle: Option<String>,
    pub author: Option<String>,
    pub publisher: Option<String>,
    pub published_date: Option<String>,
    pub page_count: Option<i64>,
    pub isbn: Option<String>,
    pub description: Option<String>,
    pub cover: CoverEdit,
}

#[derive(Debug, Clone, Default)]
pub enum CoverEdit {
    #[default]
    Keep,
    Remove,
    Image(Vec<u8>),
}

pub const MAX_FIELD_CHARS: usize = 500;
pub const MAX_DESCRIPTION_CHARS: usize = 20_000;
pub const MAX_PAGES: i64 = 100_000;

fn checked(edit: &BookEdit) -> Result<Values> {
    let line = |s: Option<&str>, what: &str| -> Result<Option<String>> {
        let s = one_line(s);
        if s.as_ref()
            .is_some_and(|s| s.chars().nth(MAX_FIELD_CHARS).is_some())
        {
            return Err(Error::Invalid(format!("the {what} is too long")));
        }
        Ok(s)
    };
    let title = line(Some(&edit.title), "title")?
        .ok_or_else(|| Error::Invalid("a book needs a title".into()))?;
    let description = text_block(edit.description.as_deref());
    if description
        .as_ref()
        .is_some_and(|s| s.chars().nth(MAX_DESCRIPTION_CHARS).is_some())
    {
        return Err(Error::Invalid("the description is too long".into()));
    }
    if edit
        .page_count
        .is_some_and(|n| !(1..=MAX_PAGES).contains(&n))
    {
        return Err(Error::Invalid(format!(
            "the page count must be between 1 and {MAX_PAGES}"
        )));
    }
    let isbn = match one_line(edit.isbn.as_deref()) {
        Some(typed) => Some(
            plain_isbn(&typed)
                .ok_or_else(|| Error::Invalid("an ISBN has 10 or 13 digits".into()))?,
        ),
        None => None,
    };
    Ok(Values {
        title: Some(title),
        subtitle: line(edit.subtitle.as_deref(), "subtitle")?,
        author: line(edit.author.as_deref(), "author")?,
        publisher: line(edit.publisher.as_deref(), "publisher")?,
        published_date: line(edit.published_date.as_deref(), "year")?,
        page_count: edit.page_count,
        isbn,
        description,
        description_from: Some(Provider::ByHand),
    })
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Values {
    title: Option<String>,
    subtitle: Option<String>,
    author: Option<String>,
    publisher: Option<String>,
    published_date: Option<String>,
    page_count: Option<i64>,
    isbn: Option<String>,
    description: Option<String>,
    description_from: Option<Provider>,
}

impl Values {
    fn of_book(b: &Book) -> Self {
        Self {
            title: Some(b.title.clone()),
            subtitle: b.subtitle.clone(),
            author: b.author.clone(),
            publisher: b.publisher.clone(),
            published_date: b.published_date.clone(),
            page_count: b.page_count,
            isbn: b.isbn.clone(),
            description: b.description.clone(),
            description_from: Some(b.description_source()),
        }
    }

    fn of_candidate(b: &NewBook) -> Self {
        Self {
            title: Some(b.title.clone()),
            subtitle: b.subtitle.clone(),
            author: b.author.clone(),
            publisher: b.publisher.clone(),
            published_date: b.published_date.clone(),
            page_count: b.page_count,
            isbn: b.isbn.clone(),
            description: b.description.clone(),
            description_from: Some(b.description_source()),
        }
    }

    fn text(&self, field: BookField) -> Option<String> {
        match field {
            BookField::Title => self.title.clone(),
            BookField::Subtitle => self.subtitle.clone(),
            BookField::Author => self.author.clone(),
            BookField::Publisher => self.publisher.clone(),
            BookField::PublishedDate => self.published_date.clone(),
            BookField::PageCount => self.page_count.map(|n| n.to_string()),
            BookField::Isbn => self.isbn.clone(),
            BookField::Description => self.description.clone(),
            BookField::Cover => None,
        }
        .filter(|s| !s.trim().is_empty())
    }

    fn same(&self, other: &Values, field: BookField) -> bool {
        let (a, b) = (self.text(field), other.text(field));
        match field {
            BookField::Isbn => {
                let key = |s: Option<String>| s.map(|s| isbn_key(&s).unwrap_or(s));
                key(a) == key(b)
            }
            _ => a.map(|s| squash(&s)) == b.map(|s| squash(&s)),
        }
    }

    fn take(&mut self, from: &Values, field: BookField) {
        match field {
            BookField::Title => self.title.clone_from(&from.title),
            BookField::Subtitle => self.subtitle.clone_from(&from.subtitle),
            BookField::Author => self.author.clone_from(&from.author),
            BookField::Publisher => self.publisher.clone_from(&from.publisher),
            BookField::PublishedDate => self.published_date.clone_from(&from.published_date),
            BookField::PageCount => self.page_count = from.page_count,
            BookField::Isbn => self.isbn.clone_from(&from.isbn),
            BookField::Description => {
                self.description.clone_from(&from.description);
                self.description_from = from.description_from;
            }
            BookField::Cover => {}
        }
    }
}

pub fn edit_book(
    conn: &Connection,
    paths: &AppPaths,
    editor: &str,
    book_id: &str,
    edit: &BookEdit,
) -> Result<Book> {
    let new_cover = prepare_edit(paths, book_id, edit)?;
    save_edit(conn, paths, editor, book_id, edit, new_cover)
}

pub fn prepare_edit(paths: &AppPaths, book_id: &str, edit: &BookEdit) -> Result<Option<String>> {
    checked(edit)?;
    match &edit.cover {
        CoverEdit::Image(bytes) => Ok(Some(covers::store_new(paths, book_id, bytes)?)),
        _ => Ok(None),
    }
}

pub fn save_edit(
    conn: &Connection,
    paths: &AppPaths,
    editor: &str,
    book_id: &str,
    edit: &BookEdit,
    new_cover: Option<String>,
) -> Result<Book> {
    let saved = checked(edit).and_then(|wanted| {
        write_edit(
            conn,
            editor,
            book_id,
            &wanted,
            &edit.cover,
            new_cover.as_deref(),
        )
    });
    match saved {
        Ok((book, old_cover)) => {
            if let Some(old) = old_cover {
                covers::remove(paths, &old);
            }
            Ok(book)
        }
        Err(e) => {
            if let Some(file) = new_cover {
                covers::remove(paths, &file);
            }
            Err(e)
        }
    }
}

pub fn add_book(
    conn: &Connection,
    paths: &AppPaths,
    editor: &str,
    edit: &BookEdit,
) -> Result<Book> {
    let (book_id, cover) = prepare_new_book(paths, edit)?;
    save_new_book(conn, paths, editor, &book_id, edit, cover)
}

pub fn prepare_new_book(paths: &AppPaths, edit: &BookEdit) -> Result<(String, Option<String>)> {
    let book_id = models::new_id();
    let cover = prepare_edit(paths, &book_id, edit)?;
    Ok((book_id, cover))
}

pub fn save_new_book(
    conn: &Connection,
    paths: &AppPaths,
    editor: &str,
    book_id: &str,
    edit: &BookEdit,
    cover: Option<String>,
) -> Result<Book> {
    let saved = checked(edit).and_then(|v| {
        let mut filled = EditedFields::default();
        for field in BookField::ALL {
            if v.text(field).is_some() || (field == BookField::Cover && cover.is_some()) {
                filled.insert(field);
            }
        }
        let book = NewBook {
            provider: Provider::ByHand,
            external_id: book_id.to_owned(),
            title: v.title.unwrap_or_default(),
            subtitle: v.subtitle,
            author: v.author,
            isbn: v.isbn,
            publisher: v.publisher,
            description: v.description,
            published_date: v.published_date,
            page_count: v.page_count,
            ..NewBook::default()
        };
        let tx = conn.unchecked_transaction()?;
        let saved = models::insert_book(&tx, book_id, &book, cover.as_deref())?;
        history::record(
            &tx,
            book_id,
            editor,
            ChangeKind::AddedByHand,
            filled,
            Utc::now(),
        )?;
        tx.commit()?;
        Ok(saved)
    });
    if saved.is_err() {
        if let Some(file) = &cover {
            covers::remove(paths, file);
        }
    }
    saved
}

fn write_edit(
    conn: &Connection,
    editor: &str,
    book_id: &str,
    wanted: &Values,
    cover: &CoverEdit,
    new_cover: Option<&str>,
) -> Result<(Book, Option<String>)> {
    let tx = conn.unchecked_transaction()?;
    let book = models::get_book(&tx, book_id)?;
    let current = Values::of_book(&book);
    let mut changed = EditedFields::default();
    for field in BookField::ALL {
        if field != BookField::Cover && !wanted.same(&current, field) {
            changed.insert(field);
        }
    }
    let had_cover = book.cover_path.is_some() || book.cover_url.is_some();
    let (cover_path, cover_url) = match cover {
        CoverEdit::Keep => (book.cover_path.clone(), book.cover_url.clone()),
        CoverEdit::Remove => {
            if had_cover {
                changed.insert(BookField::Cover);
            }
            (None, None)
        }
        CoverEdit::Image(_) => {
            let file =
                new_cover.ok_or_else(|| Error::Invalid("the new cover wasn't saved".into()))?;
            changed.insert(BookField::Cover);
            (Some(file.to_owned()), None)
        }
    };
    if changed.is_empty() {
        return Ok((book, None));
    }
    let mut values = current;
    for field in changed.fields() {
        values.take(wanted, field);
    }
    let mut edited = book.edited;
    for field in changed.fields() {
        edited.insert(field);
    }
    let at = write(
        &tx,
        book_id,
        &values,
        cover_path.as_deref(),
        cover_url.as_deref(),
        edited,
        true,
    )?;
    history::record(&tx, book_id, editor, ChangeKind::Edited, changed, at)?;
    let saved = models::get_book(&tx, book_id)?;
    tx.commit()?;
    let old_cover = book
        .cover_path
        .filter(|old| saved.cover_path.as_ref() != Some(old));
    Ok((saved, old_cover))
}

fn write(
    conn: &Connection,
    book_id: &str,
    v: &Values,
    cover_path: Option<&str>,
    cover_url: Option<&str>,
    edited: EditedFields,
    stamp: bool,
) -> Result<DateTime<Utc>> {
    let now = Utc::now();
    let edited_at = if edited.is_empty() {
        "NULL"
    } else if stamp {
        "?13"
    } else {
        "edited_at"
    };
    let sql = format!(
        "UPDATE books SET title = ?2, subtitle = ?3, author = ?4, publisher = ?5,
            published_date = ?6, page_count = ?7, isbn = ?8, description = ?9,
            cover_path = ?10, cover_url = ?11, edited_fields = ?12,
            edited_at = {edited_at}, description_from = ?14, updated_at = ?13
         WHERE id = ?1"
    );
    let changed = conn.execute(
        &sql,
        params![
            book_id,
            v.title.as_deref().unwrap_or("Untitled"),
            v.subtitle,
            v.author,
            v.publisher,
            v.published_date,
            v.page_count,
            v.isbn,
            v.description,
            cover_path,
            cover_url,
            edited.to_stored(),
            now,
            v.description_from.map(Provider::as_stored),
        ],
    )?;
    if changed == 0 {
        return Err(Error::NotFound);
    }
    Ok(now)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldComparison {
    pub field: BookField,
    pub current: Option<String>,
    pub incoming: Option<String>,
    pub same: bool,
    pub offered: bool,
    pub edited: bool,
    pub editor: Option<Editor>,
    pub ticked: bool,
}

pub fn compare_for(
    conn: &Connection,
    book: &Book,
    candidate: &NewBook,
    viewer: &str,
) -> Result<Vec<FieldComparison>> {
    let changes = history::changes(conn, &book.id)?;
    let names = Names::load(conn, viewer, &changes)?;
    Ok(compare(book, candidate, &changes, &names))
}

pub fn compare(
    book: &Book,
    candidate: &NewBook,
    changes: &[history::BookChange],
    names: &Names,
) -> Vec<FieldComparison> {
    let current = Values::of_book(book);
    let incoming = Values::of_candidate(candidate);
    BookField::ALL
        .into_iter()
        .map(|field| {
            let (now, then, same) = if field == BookField::Cover {
                let then = candidate.cover_url.clone();
                let same = match (&then, &book.cover_url) {
                    (Some(a), Some(b)) => a == b,
                    (None, None) => book.cover_path.is_none(),
                    _ => false,
                };
                (book.cover_path.clone(), then, same)
            } else {
                (
                    current.text(field),
                    incoming.text(field),
                    current.same(&incoming, field),
                )
            };
            let offered = !same && then.is_some();
            let edited = book.edited.contains(field)
                || (book.source() == Provider::ByHand
                    && now.is_some()
                    && history::by_hand_edit(changes, field));
            let editor = edited.then(|| {
                names.editor(history::latest_for(changes, field).and_then(|c| c.user_id.as_deref()))
            });
            let empty = now.is_none();
            FieldComparison {
                field,
                ticked: offered && !edited && empty,
                current: now,
                incoming: then,
                same,
                offered,
                edited,
                editor,
            }
        })
        .collect()
}

pub fn apply_match(
    conn: &Connection,
    paths: &AppPaths,
    editor: &str,
    book_id: &str,
    candidate: &NewBook,
    fields: &[BookField],
    cover_file: Option<&str>,
) -> Result<Book> {
    let tx = conn.unchecked_transaction()?;
    let book = models::get_book(&tx, book_id)?;
    let incoming = Values::of_candidate(candidate);
    let mut values = Values::of_book(&book);
    let mut edited = book.edited;
    let (mut cover_path, mut cover_url) = (book.cover_path.clone(), book.cover_url.clone());
    let mut taken = EditedFields::default();
    for &field in fields {
        if field == BookField::Cover {
            let (Some(file), Some(url)) = (cover_file, candidate.cover_url.as_deref()) else {
                continue;
            };
            cover_path = Some(file.to_owned());
            cover_url = Some(url.to_owned());
        } else if incoming.text(field).is_some() {
            values.take(&incoming, field);
        } else {
            continue;
        }
        edited.remove(field);
        taken.insert(field);
    }
    let at = write(
        &tx,
        book_id,
        &values,
        cover_path.as_deref(),
        cover_url.as_deref(),
        edited,
        false,
    )?;
    if !taken.is_empty() {
        let kind = ChangeKind::Updated(candidate.provider);
        history::record(&tx, book_id, editor, kind, taken, at)?;
        let changes = history::changes(&tx, book_id)?;
        let newest = edited
            .fields()
            .into_iter()
            .filter_map(|field| history::latest_for(&changes, field))
            .map(|c| c.at)
            .max();
        if let Some(at) = newest {
            tx.execute(
                "UPDATE books SET edited_at = ?2 WHERE id = ?1",
                params![book_id, at],
            )?;
        }
    }
    let saved = models::get_book(&tx, book_id)?;
    tx.commit()?;
    if let Some(old) = book
        .cover_path
        .filter(|old| saved.cover_path.as_ref() != Some(old))
    {
        covers::remove(paths, &old);
    }
    Ok(saved)
}

fn one_line(s: Option<&str>) -> Option<String> {
    let s = s?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty()).then_some(s)
}

fn text_block(s: Option<&str>) -> Option<String> {
    let s = s?.replace("\r\n", "\n").replace('\r', "\n");
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn plain_isbn(s: &str) -> Option<String> {
    let kept: String = s
        .chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if !kept.is_ascii() {
        return None;
    }
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let ok = match kept.len() {
        13 => digits(&kept),
        10 => digits(&kept[..9]) && (digits(&kept[9..]) || &kept[9..] == "X"),
        _ => false,
    };
    ok.then_some(kept)
}

pub fn isbn_key(s: &str) -> Option<String> {
    let plain = plain_isbn(s)?;
    if plain.len() == 13 {
        return Some(plain);
    }
    let body = format!("978{}", &plain[..9]);
    let sum: u32 = body
        .bytes()
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    Some(format!("{body}{}", (10 - sum % 10) % 10))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn setup() -> (tempfile::TempDir, AppPaths, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::in_dir(dir.path()).unwrap();
        let conn = db::open(&paths.db_path).unwrap();
        (dir, paths, conn)
    }

    fn saved(conn: &Connection) -> Book {
        models::find_or_create_book(
            conn,
            &NewBook {
                external_id: "/works/OL1W".into(),
                title: "Dune".into(),
                author: Some("Frank Herbert".into()),
                published_date: Some("1965".into()),
                cover_url: Some("https://covers.openlibrary.org/b/id/1-M.jpg".into()),
                ..NewBook::default()
            },
        )
        .unwrap()
    }

    fn form(book: &Book) -> BookEdit {
        BookEdit {
            title: book.title.clone(),
            subtitle: book.subtitle.clone(),
            author: book.author.clone(),
            publisher: book.publisher.clone(),
            published_date: book.published_date.clone(),
            page_count: book.page_count,
            isbn: book.isbn.clone(),
            description: book.description.clone(),
            cover: CoverEdit::Keep,
        }
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        out.extend(width.to_be_bytes());
        out.extend(height.to_be_bytes());
        out.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        out
    }

    #[test]
    fn fields_are_stored_by_name() {
        let mut set = EditedFields::default();
        assert!(set.is_empty());
        assert_eq!(set.to_stored(), "");
        set.insert(BookField::Cover);
        set.insert(BookField::Title);
        assert_eq!(set.to_stored(), "title,cover");
        assert_eq!(EditedFields::from_stored("title,cover"), set);
        assert_eq!(EditedFields::from_stored(" cover , shoe_size,title"), set);
        set.remove(BookField::Title);
        assert_eq!(set.fields(), [BookField::Cover]);
        for f in BookField::ALL {
            assert_eq!(BookField::from_stored(f.as_stored()), Some(f));
        }
    }

    #[test]
    fn only_changed_fields_count_as_edits() {
        let (_dir, paths, conn) = setup();
        let book = saved(&conn);
        assert!(book.edited.is_empty());
        assert_eq!(book.edited_at, None);

        let same = edit_book(&conn, &paths, "reader", &book.id, &form(&book)).unwrap();
        assert!(same.edited.is_empty());
        assert_eq!(same.updated_at, book.updated_at);
        let mut edit = form(&book);
        edit.author = Some("  Frank   Herbert ".into());
        let same = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();
        assert!(same.edited.is_empty());

        let mut edit = form(&book);
        edit.title = " Dune  Messiah ".into();
        edit.page_count = Some(256);
        edit.isbn = Some("978-0-441-17269-7".into());
        edit.subtitle = Some("  ".into());
        let b = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();
        assert_eq!(b.title, "Dune Messiah");
        assert_eq!(b.page_count, Some(256));
        assert_eq!(b.isbn.as_deref(), Some("9780441172697"));
        assert_eq!(b.subtitle, None);
        assert_eq!(
            b.edited.fields(),
            [BookField::Title, BookField::PageCount, BookField::Isbn]
        );
        let first = b.edited_at.expect("an edit has a time");

        let mut edit = form(&b);
        edit.author = None;
        let b = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();
        assert_eq!(b.author, None);
        assert!(b.edited.contains(BookField::Author));
        assert!(b.edited.contains(BookField::Title), "earlier edits stay");
        assert!(b.edited_at.unwrap() >= first);
        let back = models::get_book(&conn, &book.id).unwrap();
        assert_eq!((back.edited, back.edited_at), (b.edited, b.edited_at));
    }

    #[test]
    fn bad_edits_are_refused_whole() {
        let (_dir, paths, conn) = setup();
        let book = saved(&conn);
        let refused = |change: fn(&mut BookEdit)| {
            let mut edit = form(&book);
            change(&mut edit);
            edit_book(&conn, &paths, "reader", &book.id, &edit)
                .unwrap_err()
                .user_message()
        };
        assert_eq!(refused(|e| e.title = " ".into()), "A book needs a title.");
        assert!(refused(|e| e.author = Some("a".repeat(501))).contains("too long"));
        assert!(refused(|e| e.page_count = Some(0)).contains("page count"));
        assert!(refused(|e| e.isbn = Some("12345".into())).contains("ISBN"));
        assert!(refused(|e| e.description = Some("d".repeat(20_001))).contains("too long"));
        assert!(refused(|e| e.cover = CoverEdit::Image(b"<svg/>".to_vec())).contains("image"));
        assert!(models::get_book(&conn, &book.id).unwrap().edited.is_empty());
        assert!(std::fs::read_dir(&paths.covers_dir)
            .unwrap()
            .next()
            .is_none());
        let missing = edit_book(&conn, &paths, "reader", "nope", &form(&book)).unwrap_err();
        assert!(matches!(missing, Error::NotFound));
    }

    #[test]
    fn a_new_cover_replaces_the_old_file() {
        let (_dir, paths, conn) = setup();
        let book = saved(&conn);
        std::fs::write(paths.cover_file(&format!("{}.jpg", book.id)), b"old").unwrap();
        models::set_cover_path(&conn, &book.id, &format!("{}.jpg", book.id)).unwrap();

        let mut edit = form(&book);
        edit.cover = CoverEdit::Image(png(180, 270));
        let b = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();
        let file = b.cover_path.clone().unwrap();
        assert!(
            file.starts_with(&book.id) && file.ends_with(".png"),
            "{file}"
        );
        assert_ne!(file, format!("{}.png", book.id), "a new name each time");
        assert_eq!(
            std::fs::read(paths.cover_file(&file)).unwrap(),
            png(180, 270)
        );
        assert_eq!(b.cover_url, None);
        assert_eq!(b.edited.fields(), [BookField::Cover]);
        let names: Vec<_> = std::fs::read_dir(&paths.covers_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, std::slice::from_ref(&file), "the old file is gone");

        let mut edit = form(&b);
        edit.cover = CoverEdit::Remove;
        let b = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();
        assert_eq!((b.cover_path, b.cover_url), (None, None));
        assert!(!paths.cover_file(&file).exists());
        let again = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();
        assert_eq!(again.updated_at, b.updated_at);
    }

    #[test]
    fn a_book_added_by_hand_is_all_the_users() {
        let (_dir, paths, conn) = setup();
        let edit = BookEdit {
            title: "  The Notebook  ".into(),
            author: Some("Ann Example".into()),
            isbn: Some("978-0-441-01359-3".into()),
            page_count: Some(120),
            cover: CoverEdit::Image(png(180, 270)),
            ..BookEdit::default()
        };
        let book = add_book(&conn, &paths, "reader", &edit).unwrap();
        assert_eq!(book.source(), Provider::ByHand);
        assert_eq!(book.external_id, book.id, "an id of its own");
        assert_eq!(book.title, "The Notebook");
        assert_eq!(book.isbn.as_deref(), Some("9780441013593"));
        assert!(book.edited.is_empty(), "not shown as edited");
        assert_eq!(book.edited_at, None);
        let file = book.cover_path.clone().unwrap();
        assert!(file.starts_with(&book.id), "{file}");
        assert!(paths.cover_file(&file).exists());
        let again = add_book(
            &conn,
            &paths,
            "reader",
            &BookEdit {
                cover: CoverEdit::Keep,
                ..edit.clone()
            },
        )
        .unwrap();
        assert_ne!(again.id, book.id);

        let rows = compare_for(&conn, &book, &candidate(), "reader").unwrap();
        let author = by_field(&rows, BookField::Author);
        assert!(author.offered && author.edited && !author.ticked);
        let publisher = by_field(&rows, BookField::Publisher);
        assert!(publisher.ticked && !publisher.edited);
        let b = apply_match(
            &conn,
            &paths,
            "reader",
            &book.id,
            &candidate(),
            &[BookField::Publisher],
            None,
        )
        .unwrap();
        assert_eq!(b.publisher.as_deref(), Some("Ace"));
        assert_eq!(b.source(), Provider::ByHand, "still added by hand");

        let before = std::fs::read_dir(&paths.covers_dir).unwrap().count();
        for bad in [
            BookEdit {
                title: " ".into(),
                cover: CoverEdit::Image(png(10, 10)),
                ..BookEdit::default()
            },
            BookEdit {
                isbn: Some("123".into()),
                ..edit.clone()
            },
        ] {
            assert!(add_book(&conn, &paths, "reader", &bad).is_err());
        }
        assert_eq!(
            std::fs::read_dir(&paths.covers_dir).unwrap().count(),
            before
        );
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM books", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn a_refresh_never_replaces_an_edit() {
        let (_dir, paths, conn) = setup();
        let book = saved(&conn);
        let mut edit = form(&book);
        edit.published_date = Some("1966".into());
        edit.cover = CoverEdit::Remove;
        edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();

        let update = models::BookUpdate {
            title: Some("Dune (work)".into()),
            published_date: Some("1965".into()),
            page_count: Some(412),
            cover_url: Some("https://covers.openlibrary.org/b/id/2-M.jpg".into()),
            ..Default::default()
        };
        models::update_book_details(&conn, &book.id, &update).unwrap();
        let b = models::get_book(&conn, &book.id).unwrap();
        assert_eq!(b.published_date.as_deref(), Some("1966"), "the user's");
        assert_eq!(b.cover_url, None, "removed by the user, so not filled in");
        assert_eq!(b.title, "Dune (work)", "not edited, so refreshed");
        assert_eq!(b.page_count, Some(412));
        assert!(models::books_missing_covers(&conn).unwrap().is_empty());
        assert!(!models::set_cover_path(&conn, &book.id, "x.jpg").unwrap());
        assert_eq!(models::get_book(&conn, &book.id).unwrap().cover_path, None);
    }

    fn candidate() -> NewBook {
        NewBook {
            provider: models::Provider::Inventaire,
            external_id: "wd:Q190192".into(),
            title: "Dune".into(),
            subtitle: Some("Deluxe Edition".into()),
            author: Some("Frank  Herbert".into()),
            publisher: Some("Ace".into()),
            published_date: Some("1990".into()),
            page_count: Some(896),
            isbn: Some("0441013597".into()),
            cover_url: Some("https://inventaire.io/img/entities/600x900/a936e0978d400fb13e0c0a2527d345a56b799e54".into()),
            ..NewBook::default()
        }
    }

    fn by_field(rows: &[FieldComparison], field: BookField) -> &FieldComparison {
        rows.iter().find(|r| r.field == field).unwrap()
    }

    #[test]
    fn a_comparison_ticks_gaps_and_never_edits() {
        let (_dir, paths, conn) = setup();
        let book = saved(&conn);
        let mut edit = form(&book);
        edit.published_date = Some("1966".into());
        edit.isbn = Some("9780441013593".into());
        let book = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();

        let rows = compare_for(&conn, &book, &candidate(), "reader").unwrap();
        assert_eq!(rows.len(), BookField::ALL.len());
        let row = |f| by_field(&rows, f);

        for f in [BookField::Title, BookField::Author, BookField::Isbn] {
            assert!(row(f).same && !row(f).offered && !row(f).ticked, "{f:?}");
        }
        for f in [
            BookField::Subtitle,
            BookField::Publisher,
            BookField::PageCount,
        ] {
            assert!(!row(f).same && row(f).offered && row(f).ticked, "{f:?}");
            assert_eq!(row(f).current, None);
        }
        assert_eq!(row(BookField::PageCount).incoming.as_deref(), Some("896"));
        let year = row(BookField::PublishedDate);
        assert!(year.offered && year.edited && !year.ticked);
        assert_eq!(
            (year.current.as_deref(), year.incoming.as_deref()),
            (Some("1966"), Some("1990"))
        );
        let about = row(BookField::Description);
        assert!(!about.offered && !about.ticked);
        let cover = row(BookField::Cover);
        assert!(cover.offered && cover.ticked);
        assert_eq!(cover.incoming, candidate().cover_url);

        let mut other = candidate();
        other.author = Some("F. Herbert".into());
        let rows = compare_for(&conn, &book, &other, "reader").unwrap();
        let author = by_field(&rows, BookField::Author);
        assert!(author.offered && !author.edited && !author.ticked);
    }

    #[test]
    fn the_wikipedia_credit_follows_the_description() {
        let (_dir, paths, conn) = setup();
        let book = saved(&conn);
        assert_eq!(book.description_credit(), None);

        let mut wiki = candidate();
        wiki.description = Some("From the encyclopedia.".into());
        let picked = [BookField::Description];
        let b = apply_match(&conn, &paths, "reader", &book.id, &wiki, &picked, None).unwrap();
        assert_eq!(b.description_credit(), Some(models::WIKIPEDIA_CREDIT));
        assert_eq!(b.source(), Provider::OpenLibrary);

        let mut edit = form(&b);
        edit.description = Some("My own words.".into());
        let b = edit_book(&conn, &paths, "reader", &b.id, &edit).unwrap();
        assert_eq!(b.description_credit(), None);

        let mut library = candidate();
        library.description = Some("A library's abstract.".into());
        library.description_from = Some(Provider::GermanNationalLibrary);
        let b = apply_match(&conn, &paths, "reader", &b.id, &library, &picked, None).unwrap();
        assert_eq!(b.description_source(), Provider::GermanNationalLibrary);
        assert_eq!(b.description_credit(), None);
    }

    #[test]
    fn the_edit_time_follows_the_edits_that_are_left() {
        let (_dir, paths, conn) = setup();
        let book = saved(&conn);
        let mut edit = form(&book);
        edit.published_date = Some("1966".into());
        let book = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();
        let year_at = book.edited_at;
        let mut edit = form(&book);
        edit.author = Some("Herbert".into());
        let book = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();
        assert!(book.edited_at >= year_at);

        let picked = [BookField::Author];
        let b = apply_match(
            &conn,
            &paths,
            "reader",
            &book.id,
            &candidate(),
            &picked,
            None,
        )
        .unwrap();
        assert_eq!(b.edited.fields(), [BookField::PublishedDate]);
        assert_eq!(
            b.edited_at, year_at,
            "the year's edit is the newest one left"
        );
    }

    #[test]
    fn applying_takes_exactly_the_picked_fields() {
        let (_dir, paths, conn) = setup();
        let book = saved(&conn);
        let mut edit = form(&book);
        edit.published_date = Some("1966".into());
        edit.author = Some("Herbert".into());
        let book = edit_book(&conn, &paths, "reader", &book.id, &edit).unwrap();
        let edited_at = book.edited_at;

        let picked = [
            BookField::PublishedDate,
            BookField::PageCount,
            BookField::Description,
        ];
        let b = apply_match(
            &conn,
            &paths,
            "reader",
            &book.id,
            &candidate(),
            &picked,
            None,
        )
        .unwrap();
        assert_eq!(b.published_date.as_deref(), Some("1990"), "replaced");
        assert_eq!(b.page_count, Some(896));
        assert_eq!(b.description, None, "the source had none: left alone");
        assert_eq!(b.subtitle, None, "not picked");
        assert_eq!(
            b.author.as_deref(),
            Some("Herbert"),
            "not picked: still theirs"
        );
        assert_eq!(
            b.edited.fields(),
            [BookField::Author],
            "the year is no longer theirs"
        );
        assert_eq!(
            b.edited_at, edited_at,
            "taking a source's value isn't an edit"
        );

        let b = apply_match(
            &conn,
            &paths,
            "reader",
            &book.id,
            &candidate(),
            &[BookField::Author],
            None,
        )
        .unwrap();
        assert_eq!(b.author.as_deref(), Some("Frank  Herbert"));
        assert!(b.edited.is_empty());
        assert_eq!(b.edited_at, None);

        let b = apply_match(
            &conn,
            &paths,
            "reader",
            &book.id,
            &candidate(),
            &[BookField::Cover],
            None,
        )
        .unwrap();
        assert_eq!(b.cover_path, None);
        std::fs::write(paths.cover_file("old.jpg"), b"x").unwrap();
        std::fs::write(paths.cover_file("new.jpg"), b"y").unwrap();
        models::set_cover_path(&conn, &book.id, "old.jpg").unwrap();
        let b = apply_match(
            &conn,
            &paths,
            "reader",
            &book.id,
            &candidate(),
            &[BookField::Cover],
            Some("new.jpg"),
        )
        .unwrap();
        assert_eq!(b.cover_path.as_deref(), Some("new.jpg"));
        assert_eq!(b.cover_url, candidate().cover_url);
        assert!(!paths.cover_file("old.jpg").exists());
    }

    #[test]
    fn isbns_in_either_form() {
        assert_eq!(
            plain_isbn("978-0-441-01359-3").as_deref(),
            Some("9780441013593")
        );
        assert_eq!(plain_isbn("0 8044 2957 x").as_deref(), Some("080442957X"));
        assert_eq!(plain_isbn("12345"), None);
        assert_eq!(plain_isbn("97804410135X3"), None);
        assert_eq!(plain_isbn("０４４１０１３５９７"), None);
        assert_eq!(isbn_key("0441013597").as_deref(), Some("9780441013593"));
        assert_eq!(isbn_key("080442957X").as_deref(), Some("9780804429573"));
        assert_eq!(isbn_key("9780441013593").as_deref(), Some("9780441013593"));
        assert_eq!(isbn_key("not one"), None);
    }
}
