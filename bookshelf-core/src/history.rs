use std::collections::HashMap;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, Row};

use crate::edits::{BookField, EditedFields};
use crate::models::{self, Book, Editor, Editors, Provider};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Edited,
    Updated(Provider),
    AddedByHand,
}

impl ChangeKind {
    fn to_stored(self) -> (i32, Option<i32>) {
        match self {
            ChangeKind::Edited => (0, None),
            ChangeKind::Updated(p) => (1, Some(p.as_stored())),
            ChangeKind::AddedByHand => (2, None),
        }
    }

    fn from_stored(kind: i32, provider: Option<i32>) -> Self {
        match (kind, provider) {
            (1, Some(p)) => ChangeKind::Updated(Provider::from_stored(p)),
            (2, _) => ChangeKind::AddedByHand,
            _ => ChangeKind::Edited,
        }
    }

    fn by_a_person(self) -> bool {
        !matches!(self, ChangeKind::Updated(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookChange {
    pub user_id: Option<String>,
    pub kind: ChangeKind,
    pub fields: EditedFields,
    pub at: DateTime<Utc>,
}

impl BookChange {
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            user_id: r.get("user_id")?,
            kind: ChangeKind::from_stored(r.get("kind")?, r.get("provider")?),
            fields: EditedFields::from_stored(&r.get::<_, String>("fields")?),
            at: r.get("at")?,
        })
    }
}

pub fn record(
    conn: &Connection,
    book_id: &str,
    user_id: &str,
    kind: ChangeKind,
    fields: EditedFields,
    at: DateTime<Utc>,
) -> Result<()> {
    let (kind, provider) = kind.to_stored();
    conn.execute(
        "INSERT INTO book_changes (book_id, user_id, kind, provider, fields, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![book_id, user_id, kind, provider, fields.to_stored(), at],
    )?;
    Ok(())
}

pub fn changes(conn: &Connection, book_id: &str) -> Result<Vec<BookChange>> {
    let mut stmt = conn.prepare(
        "SELECT user_id, kind, provider, fields, at FROM book_changes
         WHERE book_id = ?1 ORDER BY id DESC",
    )?;
    let rows = stmt.query_map([book_id], BookChange::from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn latest_for(changes: &[BookChange], field: BookField) -> Option<&BookChange> {
    changes.iter().find(|c| c.fields.contains(field))
}

pub fn by_hand_edit(changes: &[BookChange], field: BookField) -> bool {
    latest_for(changes, field).is_none_or(|c| c.kind.by_a_person())
}

pub struct Names {
    viewer: String,
    known: HashMap<String, Editor>,
}

impl Names {
    pub fn load(conn: &Connection, viewer: &str, changes: &[BookChange]) -> Result<Self> {
        Self::load_ids(
            conn,
            viewer,
            changes.iter().filter_map(|c| c.user_id.as_deref()),
        )
    }

    fn load_ids<'a>(
        conn: &Connection,
        viewer: &str,
        ids: impl Iterator<Item = &'a str>,
    ) -> Result<Self> {
        let mut known = HashMap::new();
        for id in ids {
            if id == viewer || known.contains_key(id) {
                continue;
            }
            let who = match models::get_user(conn, id) {
                Ok(user) => Editor::Named(user.name),
                Err(Error::NotFound) => Editor::Someone,
                Err(e) => return Err(e),
            };
            known.insert(id.to_owned(), who);
        }
        Ok(Self {
            viewer: viewer.to_owned(),
            known,
        })
    }

    pub fn editor(&self, user_id: Option<&str>) -> Editor {
        match user_id {
            Some(id) if id == self.viewer => Editor::You,
            Some(id) => self.known.get(id).cloned().unwrap_or(Editor::Someone),
            None => Editor::Someone,
        }
    }
}

pub fn current_editor_ids(book: &Book, changes: &[BookChange]) -> Vec<Option<String>> {
    let mut ids: Vec<(usize, Option<String>)> = Vec::new();
    for field in book.edited.fields() {
        let found = changes
            .iter()
            .enumerate()
            .find(|(_, c)| c.fields.contains(field));
        let (at, id) = match found {
            Some((i, c)) => (i, c.user_id.clone()),
            None => (changes.len(), None),
        };
        match ids.iter_mut().find(|(_, known)| *known == id) {
            Some(seen) => seen.0 = seen.0.min(at),
            None => ids.push((at, id)),
        }
    }
    ids.sort_by_key(|(at, _)| *at);
    ids.into_iter().map(|(_, id)| id).collect()
}

pub fn editors_from(ids: &[Option<String>], names: &Names) -> Option<Editors> {
    let mut who: Vec<Editor> = Vec::new();
    for id in ids {
        let editor = names.editor(id.as_deref());
        if !who.contains(&editor) {
            who.push(editor);
        }
    }
    match who.len() {
        0 => None,
        1 => who.pop().map(Editors::One),
        _ => Some(Editors::Many(who)),
    }
}

pub fn book_editors(conn: &Connection, book: &Book, viewer: &str) -> Result<Option<Editors>> {
    if book.edited.is_empty() {
        return Ok(None);
    }
    let changes = changes(conn, &book.id)?;
    let names = Names::load(conn, viewer, &changes)?;
    Ok(editors_from(&current_editor_ids(book, &changes), &names))
}

pub fn shelf_editors<'a>(
    conn: &Connection,
    books: impl IntoIterator<Item = &'a Book>,
    viewer: &str,
) -> Result<HashMap<String, Editors>> {
    let edited: Vec<&Book> = books.into_iter().filter(|b| !b.edited.is_empty()).collect();
    if edited.is_empty() {
        return Ok(HashMap::new());
    }
    let mut stmt = conn.prepare(
        "SELECT c.book_id, c.user_id, c.kind, c.provider, c.fields, c.at
         FROM book_changes c JOIN books b ON b.id = c.book_id
         WHERE b.edited_fields != '' ORDER BY c.id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>("book_id")?, BookChange::from_row(r)?))
    })?;
    let mut by_book: HashMap<String, Vec<BookChange>> = HashMap::new();
    for row in rows {
        let (book_id, change) = row?;
        by_book.entry(book_id).or_default().push(change);
    }
    let ids = edited
        .iter()
        .filter_map(|b| by_book.get(&b.id))
        .flatten()
        .filter_map(|c| c.user_id.as_deref());
    let names = Names::load_ids(conn, viewer, ids)?;
    let mut out = HashMap::new();
    for book in edited {
        let changes = by_book.get(&book.id).map(Vec::as_slice).unwrap_or_default();
        if let Some(who) = editors_from(&current_editor_ids(book, changes), &names) {
            out.insert(book.id.clone(), who);
        }
    }
    Ok(out)
}

pub fn has_changes(conn: &Connection, book_id: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM book_changes WHERE book_id = ?1)",
        [book_id],
        |r| r.get(0),
    )?)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub who: Editor,
    pub change: BookChange,
}

pub fn book_history(conn: &Connection, book_id: &str, viewer: &str) -> Result<Vec<HistoryEntry>> {
    models::get_book(conn, book_id)?;
    let changes = changes(conn, book_id)?;
    let names = Names::load(conn, viewer, &changes)?;
    Ok(changes
        .into_iter()
        .map(|change| HistoryEntry {
            who: names.editor(change.user_id.as_deref()),
            change,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::edits::{self, BookEdit, CoverEdit};
    use crate::models::NewBook;
    use crate::paths::AppPaths;

    struct Fixture {
        conn: Connection,
        paths: AppPaths,
        _dir: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::in_dir(dir.path()).unwrap();
        Fixture {
            conn: db::open(&paths.db_path).unwrap(),
            paths,
            _dir: dir,
        }
    }

    fn book(f: &Fixture) -> Book {
        let found = NewBook {
            provider: Provider::OpenLibrary,
            external_id: "/works/OL1W".into(),
            title: "Dune".into(),
            author: Some("Frank Herbert".into()),
            ..Default::default()
        };
        models::find_or_create_book(&f.conn, &found).unwrap()
    }

    fn change(f: &Fixture, who: &str, id: &str, edit: BookEdit) -> Book {
        edits::edit_book(&f.conn, &f.paths, who, id, &edit).unwrap()
    }

    fn edit(b: &Book) -> BookEdit {
        BookEdit {
            title: b.title.clone(),
            subtitle: b.subtitle.clone(),
            author: b.author.clone(),
            publisher: b.publisher.clone(),
            published_date: b.published_date.clone(),
            page_count: b.page_count,
            isbn: b.isbn.clone(),
            description: b.description.clone(),
            cover: CoverEdit::Keep,
        }
    }

    #[test]
    fn one_editor_then_two() {
        let f = fixture();
        let ann = models::create_user(&f.conn, "Ann", None).unwrap();
        let sam = models::create_user(&f.conn, "Sam", None).unwrap();
        let b = book(&f);
        assert_eq!(book_editors(&f.conn, &b, &ann.id).unwrap(), None);

        let mut e = edit(&b);
        e.title = "Dune (1965)".into();
        let b = change(&f, &ann.id, &b.id, e);
        assert_eq!(
            book_editors(&f.conn, &b, &ann.id).unwrap(),
            Some(Editors::One(Editor::You))
        );
        assert_eq!(
            book_editors(&f.conn, &b, &sam.id).unwrap(),
            Some(Editors::One(Editor::Named("Ann".into())))
        );

        let mut e = edit(&b);
        e.author = Some("F. Herbert".into());
        let b = change(&f, &sam.id, &b.id, e);
        assert_eq!(
            book_editors(&f.conn, &b, &ann.id).unwrap(),
            Some(Editors::Many(vec![
                Editor::Named("Sam".into()),
                Editor::You
            ]))
        );
    }

    #[test]
    fn a_detail_belongs_to_whoever_changed_it_last() {
        let f = fixture();
        let ann = models::create_user(&f.conn, "Ann", None).unwrap();
        let sam = models::create_user(&f.conn, "Sam", None).unwrap();
        let b = book(&f);
        let mut e = edit(&b);
        e.title = "Dune (1965)".into();
        let b = change(&f, &ann.id, &b.id, e);
        let mut e = edit(&b);
        e.title = "Dune!".into();
        let b = change(&f, &sam.id, &b.id, e);
        assert_eq!(
            book_editors(&f.conn, &b, &ann.id).unwrap(),
            Some(Editors::One(Editor::Named("Sam".into())))
        );
        let history = changes(&f.conn, &b.id).unwrap();
        assert_eq!(
            latest_for(&history, BookField::Title).unwrap().user_id,
            Some(sam.id)
        );
    }

    #[test]
    fn a_removed_profile_is_someone_and_its_history_stays() {
        let f = fixture();
        let ann = models::create_user(&f.conn, "Ann", None).unwrap();
        let sam = models::create_user(&f.conn, "Sam", None).unwrap();
        let b = book(&f);
        let mut e = edit(&b);
        e.publisher = Some("Chilton".into());
        let b = change(&f, &sam.id, &b.id, e);
        models::delete_user(&f.conn, &sam.id).unwrap();
        assert_eq!(
            book_editors(&f.conn, &b, &ann.id).unwrap(),
            Some(Editors::One(Editor::Someone))
        );
        let history = book_history(&f.conn, &b.id, &ann.id).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].who, Editor::Someone);
        assert_eq!(history[0].change.kind, ChangeKind::Edited);
    }

    #[test]
    fn history_lists_adds_edits_and_updates_newest_first() {
        let f = fixture();
        let ann = models::create_user(&f.conn, "Ann", None).unwrap();
        let added = edits::add_book(
            &f.conn,
            &f.paths,
            &ann.id,
            &BookEdit {
                title: "Notes".into(),
                author: Some("Ann".into()),
                ..BookEdit::default()
            },
        )
        .unwrap();
        let candidate = NewBook {
            provider: Provider::Inventaire,
            external_id: "wd:Q1".into(),
            title: "Notes".into(),
            publisher: Some("Self".into()),
            ..Default::default()
        };
        edits::apply_match(
            &f.conn,
            &f.paths,
            &ann.id,
            &added.id,
            &candidate,
            &[BookField::Publisher],
            None,
        )
        .unwrap();
        let history = book_history(&f.conn, &added.id, &ann.id).unwrap();
        let kinds: Vec<ChangeKind> = history.iter().map(|h| h.change.kind).collect();
        assert_eq!(
            kinds,
            [
                ChangeKind::Updated(Provider::Inventaire),
                ChangeKind::AddedByHand
            ]
        );
        assert_eq!(
            history[1].change.fields.fields(),
            [BookField::Title, BookField::Author]
        );
        assert!(history.iter().all(|h| h.who == Editor::You));

        let changes = changes(&f.conn, &added.id).unwrap();
        assert!(by_hand_edit(&changes, BookField::Author));
        assert!(!by_hand_edit(&changes, BookField::Publisher));
    }

    #[test]
    fn the_shelf_finds_the_same_editors_in_one_query() {
        let f = fixture();
        let ann = models::create_user(&f.conn, "Ann", None).unwrap();
        let sam = models::create_user(&f.conn, "Sam", None).unwrap();
        let dune = book(&f);
        let mut e = edit(&dune);
        e.title = "Dune (1965)".into();
        let dune = change(&f, &ann.id, &dune.id, e);
        let mut e = edit(&dune);
        e.author = Some("F. Herbert".into());
        let dune = change(&f, &sam.id, &dune.id, e);
        let plain = models::find_or_create_book(
            &f.conn,
            &NewBook {
                provider: Provider::OpenLibrary,
                external_id: "/works/OL2W".into(),
                title: "Emma".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let added = edits::add_book(
            &f.conn,
            &f.paths,
            &sam.id,
            &BookEdit {
                title: "Notes".into(),
                ..BookEdit::default()
            },
        )
        .unwrap();

        let shelf = shelf_editors(&f.conn, [&dune, &plain, &added], &ann.id).unwrap();
        assert_eq!(shelf.len(), 1);
        assert_eq!(
            shelf.get(&dune.id),
            book_editors(&f.conn, &dune, &ann.id).unwrap().as_ref()
        );
        assert!(shelf_editors(&f.conn, [&plain], &ann.id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_book_has_history_once_anyone_changes_or_adds_it() {
        let f = fixture();
        let ann = models::create_user(&f.conn, "Ann", None).unwrap();
        let b = book(&f);
        assert!(!has_changes(&f.conn, &b.id).unwrap());
        let added = edits::add_book(
            &f.conn,
            &f.paths,
            &ann.id,
            &BookEdit {
                title: "Notes".into(),
                ..BookEdit::default()
            },
        )
        .unwrap();
        assert!(added.edited.is_empty());
        assert!(has_changes(&f.conn, &added.id).unwrap());
    }

    #[test]
    fn the_history_of_an_unknown_book_is_not_found() {
        let f = fixture();
        assert!(matches!(
            book_history(&f.conn, "no-such-book", "ann"),
            Err(Error::NotFound)
        ));
    }
}
