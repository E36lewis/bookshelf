use std::path::Path;

use rusqlite::Connection;

use crate::{Error, Result};

const MIGRATIONS: &[&str] = &[
    r#"
    CREATE TABLE users (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL UNIQUE,
        color TEXT NOT NULL DEFAULT '#4f46e5',
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );

    CREATE TABLE user_settings (
        id TEXT PRIMARY KEY,
        user_id TEXT NOT NULL UNIQUE REFERENCES users(id) ON DELETE CASCADE,
        date_format TEXT NOT NULL DEFAULT 'mm_dd_yyyy',
        language TEXT NOT NULL DEFAULT 'en',
        time_format TEXT NOT NULL DEFAULT '12h',
        timezone_name TEXT
    );

    CREATE TABLE books (
        id TEXT PRIMARY KEY,
        title TEXT NOT NULL,
        subtitle TEXT,
        author TEXT,
        isbn TEXT,
        publisher TEXT,
        description TEXT,
        published_date TEXT,          -- free text: Open Library gives a year
        page_count INTEGER,
        cover_url TEXT,
        cover_path TEXT,              -- filename inside covers_dir
        provider INTEGER NOT NULL DEFAULT 0,
        external_id TEXT NOT NULL,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        UNIQUE (provider, external_id)
    );
    CREATE INDEX idx_books_title ON books(title);
    CREATE INDEX idx_books_author ON books(author);

    CREATE TABLE summaries (
        id TEXT PRIMARY KEY,
        user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
        body TEXT NOT NULL DEFAULT '',   -- replaces Action Text
        started_on TEXT,
        finished_on TEXT,
        days_to_complete INTEGER,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );
    CREATE INDEX idx_summaries_user ON summaries(user_id);
    CREATE INDEX idx_summaries_book ON summaries(book_id);
    "#,
    r#"
    ALTER TABLE user_settings ADD COLUMN theme TEXT NOT NULL DEFAULT 'system';
    ALTER TABLE user_settings ADD COLUMN accent TEXT NOT NULL DEFAULT '#b4532a';
    ALTER TABLE user_settings ADD COLUMN heading_font TEXT NOT NULL DEFAULT 'serif';
    ALTER TABLE user_settings ADD COLUMN writing_font TEXT NOT NULL DEFAULT 'ia_duo';
    ALTER TABLE user_settings ADD COLUMN writing_size INTEGER NOT NULL DEFAULT 14;
    ALTER TABLE user_settings ADD COLUMN line_spacing TEXT NOT NULL DEFAULT 'normal';
    ALTER TABLE user_settings ADD COLUMN page_width TEXT NOT NULL DEFAULT 'medium';
    ALTER TABLE user_settings ADD COLUMN focus_default INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE user_settings ADD COLUMN start_tab TEXT NOT NULL DEFAULT 'reading';
    ALTER TABLE user_settings ADD COLUMN week_start TEXT NOT NULL DEFAULT 'sunday';
    -- The untouched Rails default becomes the journal-style "Sep 20, 2026".
    UPDATE user_settings SET date_format = 'long' WHERE date_format = 'mm_dd_yyyy';
    "#,
    r#"
    UPDATE user_settings SET accent = '#2d71e5' WHERE accent = '#b4532a';
    "#,
    r#"
    ALTER TABLE users ADD COLUMN email TEXT;
    "#,
    r#"
    CREATE TABLE app_settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    "#,
    r#"
    ALTER TABLE books ADD COLUMN edited_fields TEXT NOT NULL DEFAULT '';
    ALTER TABLE books ADD COLUMN edited_at TEXT;
    "#,
    r#"
    ALTER TABLE user_settings ADD COLUMN search_sources TEXT NOT NULL DEFAULT '';
    "#,
    r#"
    ALTER TABLE books ADD COLUMN edited_by TEXT;
    "#,
    r#"
    ALTER TABLE books ADD COLUMN description_from INTEGER;
    "#,
    r#"
    CREATE TABLE book_changes (
        id INTEGER PRIMARY KEY,
        book_id TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
        user_id TEXT,
        kind INTEGER NOT NULL,
        provider INTEGER,
        fields TEXT NOT NULL DEFAULT '',
        at TEXT NOT NULL
    );
    CREATE INDEX idx_book_changes_book ON book_changes(book_id);
    INSERT INTO book_changes (book_id, user_id, kind, fields, at)
        SELECT id, edited_by, 0, edited_fields, COALESCE(edited_at, updated_at)
        FROM books WHERE edited_fields != '';
    ALTER TABLE books DROP COLUMN edited_by;
    "#,
];

pub fn open(path: &Path) -> Result<Connection> {
    let mut conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    migrate(&mut conn)?;
    Ok(conn)
}

pub fn open_in_memory() -> Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(&mut conn)?;
    Ok(conn)
}

pub fn checkpoint(conn: &Connection) -> Result<()> {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let current = usize::try_from(version)
        .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, version))?;
    if current > MIGRATIONS.len() {
        return Err(Error::NewerJournal {
            found: current,
            supported: MIGRATIONS.len(),
        });
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journal_from_a_newer_version_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("j.sqlite3");
        drop(open(&path).unwrap());
        let raw = Connection::open(&path).unwrap();
        raw.pragma_update(None, "user_version", (MIGRATIONS.len() + 1) as i64)
            .unwrap();
        drop(raw);
        let err = open(&path).unwrap_err();
        assert!(
            matches!(
                err,
                Error::NewerJournal { found, supported }
                    if found == MIGRATIONS.len() + 1 && supported == MIGRATIONS.len()
            ),
            "{err}"
        );
        assert!(err.to_string().contains("newer version"), "{err}");
    }

    #[test]
    fn an_edit_from_before_the_history_moves_into_it() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        for sql in &MIGRATIONS[..9] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 9).unwrap();
        conn.execute_batch(
            "INSERT INTO books (id, title, external_id, created_at, updated_at,
                                edited_fields, edited_at, edited_by)
             VALUES ('b1', 'Dune', 'OL1W', '2026-12-01 10:00:00+00:00',
                     '2026-12-02 10:00:00+00:00', 'title,cover',
                     '2026-12-02 09:00:00+00:00', 'u1'),
                    ('b2', 'Emma', 'OL2W', '2026-12-01 10:00:00+00:00',
                     '2026-12-01 10:00:00+00:00', '', NULL, NULL);",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let b1 = crate::history::changes(&conn, "b1").unwrap();
        assert_eq!(b1.len(), 1);
        assert_eq!(b1[0].user_id.as_deref(), Some("u1"));
        assert_eq!(b1[0].kind, crate::history::ChangeKind::Edited);
        assert_eq!(
            b1[0].fields.fields(),
            [
                crate::edits::BookField::Title,
                crate::edits::BookField::Cover
            ]
        );
        assert_eq!(b1[0].at.to_rfc3339(), "2026-12-02T09:00:00+00:00");
        assert!(crate::history::changes(&conn, "b2").unwrap().is_empty());
        let book = crate::models::get_book(&conn, "b1").unwrap();
        assert_eq!(book.edited.fields().len(), 2);
    }

    #[test]
    fn checkpoint_empties_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("j.sqlite3");
        let conn = open(&path).unwrap();
        crate::models::create_user(&conn, "Reader", None).unwrap();
        let wal = dir.path().join("j.sqlite3-wal");
        assert!(std::fs::metadata(&wal).unwrap().len() > 0);
        checkpoint(&conn).unwrap();
        assert_eq!(std::fs::metadata(&wal).unwrap().len(), 0);
    }
}
