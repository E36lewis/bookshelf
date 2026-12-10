//! The "jobs" from the Rails app, as plain functions. The UI runs these on a
//! worker thread and sends the result back to the main thread.
//!
//! Each job is built from network steps, which never see the database, and
//! database steps, which never wait on the network. The macOS and Windows
//! apps share one connection behind a lock and take it only for the
//! database steps, so a slow Open Library or Google Books never holds up
//! the journal:
//!
//! - save a search result: [`fetch_book_details`], then
//!   `models::find_or_create_book`, then the cover (below).
//! - refresh: `models::get_book`, `Sources::refresh`, then
//!   `models::update_book_details` (which skips the user's edits), then
//!   the cover.
//! - a cover: [`missing_cover_url`], [`download_cover`], then
//!   [`record_cover`].
//! - update from a source: `models::get_book`, `Sources::best_match`,
//!   `edits::compare`; then, with the fields the user picked,
//!   [`download_new_cover`] (if the cover is one) and `edits::apply_match`.
//!
//! GTK and the CLI give each worker thread its own connection, so they use
//! the combined functions here, which run the same steps in order.

use rusqlite::Connection;

use crate::edits::{self, BookField};
use crate::models::{self, Book, NewBook};
use crate::paths::AppPaths;
use crate::sources::Sources;
use crate::{covers, Error, Result};

/// Network step: what a picked search result needs that search doesn't
/// give (`Sources::details`). A failure is logged and the book is saved
/// without.
pub fn fetch_book_details(sources: &Sources, picked: NewBook) -> NewBook {
    sources.details(picked)
}

/// The cover a saved book still needs: its URL, if it has one but no file.
pub fn missing_cover_url(book: &Book) -> Option<&str> {
    match book.cover_path {
        Some(_) => None,
        None => book.cover_url.as_deref(),
    }
}

/// Network step: downloads a cover into covers_dir. Returns the filename for
/// [`record_cover`], or None if there's no image. A failed download
/// is logged, never an error: a book is worth keeping without its cover.
pub fn download_cover(
    sources: &Sources,
    paths: &AppPaths,
    book_id: &str,
    url: &str,
) -> Option<String> {
    covers::download(sources, paths, book_id, url).unwrap_or_else(|e| {
        log::warn!("cover download failed: {e}");
        None
    })
}

/// Database step: records a downloaded cover, unless the user set or
/// removed the cover by hand meanwhile, when the file is deleted instead.
/// Returns whether it was recorded.
pub fn record_cover(
    conn: &Connection,
    paths: &AppPaths,
    book_id: &str,
    file: &str,
) -> Result<bool> {
    let recorded = models::set_cover_path(conn, book_id, file)?;
    if !recorded {
        covers::remove(paths, file);
    }
    Ok(recorded)
}

/// Network step for applying a source's match: when the user picked its
/// cover, downloads it under a new name (`covers::download_new`). None
/// when the cover isn't picked; an error when it is but can't be had, so
/// nothing is applied and the user can try again.
pub fn download_new_cover(
    sources: &Sources,
    paths: &AppPaths,
    book_id: &str,
    candidate: &NewBook,
    fields: &[BookField],
) -> Result<Option<String>> {
    if !fields.contains(&BookField::Cover) {
        return Ok(None);
    }
    let Some(url) = candidate.cover_url.as_deref() else {
        return Ok(None);
    };
    match covers::download_new(sources, paths, book_id, url)? {
        Some(file) => Ok(Some(file)),
        None => Err(Error::Invalid(format!(
            "{} has no cover image for that book after all",
            candidate.provider.name()
        ))),
    }
}

/// Rails `books#from_book_search`: user picked a search result. Saves the
/// book (deduplicated), fetches its description, downloads its cover.
/// Network hiccups on description/cover never fail the save.
pub fn save_book_from_search(
    conn: &Connection,
    sources: &Sources,
    paths: &AppPaths,
    picked: NewBook,
) -> Result<Book> {
    let picked = fetch_book_details(sources, picked);
    let book = models::find_or_create_book(conn, &picked)?;
    attach_cover_if_missing(conn, sources, paths, &book)?;
    models::get_book(conn, &book.id)
}

/// Rails refresh job: re-pull details (and a missing cover) for one book,
/// from where it came from. The user's edits are left as they are.
pub fn refresh_book(
    conn: &Connection,
    sources: &Sources,
    paths: &AppPaths,
    book_id: &str,
) -> Result<Book> {
    let mut book = models::get_book(conn, book_id)?;
    if let Some(update) = sources.refresh(&book)? {
        models::update_book_details(conn, book_id, &update)?;
        book = models::get_book(conn, book_id)?; // it may have a cover to get now
    }
    attach_cover_if_missing(conn, sources, paths, &book)?;
    models::get_book(conn, book_id)
}

/// "Update from a source…", the first half: `provider`'s best match for a
/// book, compared with it field by field. None if the source has no match.
pub fn find_update(
    conn: &Connection,
    sources: &Sources,
    book_id: &str,
    provider: models::Provider,
) -> Result<Option<(NewBook, Vec<edits::FieldComparison>)>> {
    let book = models::get_book(conn, book_id)?;
    let Some(candidate) = sources.best_match(provider, &book)? else {
        return Ok(None);
    };
    let fields = edits::compare(&book, &candidate);
    Ok(Some((candidate, fields)))
}

/// The second half: takes the `fields` the user picked from `candidate`.
pub fn apply_update(
    conn: &Connection,
    sources: &Sources,
    paths: &AppPaths,
    book_id: &str,
    candidate: &NewBook,
    fields: &[BookField],
) -> Result<Book> {
    let cover = download_new_cover(sources, paths, book_id, candidate, fields)?;
    let applied = edits::apply_match(conn, paths, book_id, candidate, fields, cover.as_deref());
    if let (Err(_), Some(file)) = (&applied, &cover) {
        covers::remove(paths, file);
    }
    applied
}

fn attach_cover_if_missing(
    conn: &Connection,
    sources: &Sources,
    paths: &AppPaths,
    book: &Book,
) -> Result<()> {
    if let Some(url) = missing_cover_url(book) {
        if let Some(file) = download_cover(sources, paths, &book.id, url) {
            record_cover(conn, paths, &book.id, &file)?;
        }
    }
    Ok(())
}

/// The URL to try in a bulk download. Open Library gives a 404 for a
/// missing cover with `?default=false`, instead of a 1x1 placeholder.
pub fn bulk_cover_url(url: &str) -> String {
    if url.contains("covers.openlibrary.org") && !url.contains('?') {
        format!("{url}?default=false")
    } else {
        url.to_owned()
    }
}

/// Downloads covers for every book that has a cover_url but no local file.
/// Safe to re-run: books that already have a cover are skipped, and so are
/// books whose cover the user set or removed by hand. Used after the data
/// import. `progress` is called once per book with (book, got_cover).
/// Returns (downloaded, missing). The steps: `models::books_missing_covers`,
/// then per book [`bulk_cover_url`], [`download_cover`] and
/// [`record_cover`].
pub fn fetch_missing_covers(
    conn: &Connection,
    sources: &Sources,
    paths: &AppPaths,
    mut progress: impl FnMut(&Book, bool),
) -> Result<(usize, usize)> {
    let (mut downloaded, mut missing) = (0, 0);
    for book in models::books_missing_covers(conn)? {
        let url = bulk_cover_url(book.cover_url.as_deref().unwrap_or_default());
        let got = match download_cover(sources, paths, &book.id, &url) {
            Some(file) => record_cover(conn, paths, &book.id, &file)?,
            None => false,
        };
        if got {
            downloaded += 1;
        } else {
            missing += 1;
        }
        progress(&book, got);
        std::thread::sleep(std::time::Duration::from_millis(150)); // be polite
    }
    Ok((downloaded, missing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    // None of these reach the network: each input is one Open Library
    // would refuse before sending a request (or never needs to ask about).

    fn new_book(key: &str, cover_url: Option<&str>) -> NewBook {
        NewBook {
            external_id: key.into(),
            title: "Dune".into(),
            description: Some("Sand.".into()),
            cover_url: cover_url.map(str::to_owned),
            ..NewBook::default()
        }
    }

    fn setup() -> (tempfile::TempDir, AppPaths, Connection, Sources) {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::in_dir(dir.path()).unwrap();
        let conn = db::open(&paths.db_path).unwrap();
        (dir, paths, conn, Sources::new().unwrap())
    }

    #[test]
    fn a_known_description_is_kept() {
        let ol = Sources::new().unwrap();
        let picked = fetch_book_details(&ol, new_book("/works/OL1W", None));
        assert_eq!(picked.description.as_deref(), Some("Sand."));
    }

    #[test]
    fn only_an_edition_without_a_cover_looks_for_one() {
        let ol = Sources::new().unwrap();
        // Has a cover: nothing to look for.
        let mut picked = new_book("/works/OL1W", Some("https://c/1.jpg"));
        picked.edition_key = Some("/books/OL1M".into());
        let picked = fetch_book_details(&ol, picked);
        assert_eq!(picked.cover_url.as_deref(), Some("https://c/1.jpg"));
        // No matched edition: the work had no cover, so there's none.
        let picked = fetch_book_details(&ol, new_book("/works/OL1W", None));
        assert_eq!((picked.cover_url, picked.cover_id), (None, None));
        // Not a work key: refused before any request.
        let mut picked = new_book("x", None);
        picked.edition_key = Some("/books/OL1M".into());
        assert_eq!(fetch_book_details(&ol, picked).cover_url, None);
    }

    #[test]
    fn saving_twice_gives_the_same_book() {
        let (_dir, paths, conn, ol) = setup();
        let a = save_book_from_search(&conn, &ol, &paths, new_book("/works/OL1W", None)).unwrap();
        let b = save_book_from_search(&conn, &ol, &paths, new_book("/works/OL1W", None)).unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(a.description.as_deref(), Some("Sand."));
    }

    #[test]
    fn a_failed_cover_never_fails_the_job() {
        let (_dir, paths, conn, ol) = setup();
        // Not https, so the download is refused before any request.
        let cover = Some("http://example.invalid/c.jpg");
        let book = save_book_from_search(&conn, &ol, &paths, new_book("x", cover)).unwrap();
        assert_eq!(book.cover_path, None);
        assert_eq!(missing_cover_url(&book), cover);

        // Not a work key, so there's nothing to ask Open Library either.
        let again = refresh_book(&conn, &ol, &paths, &book.id).unwrap();
        assert_eq!(again.title, "Dune");

        let mut seen = vec![];
        let counts = fetch_missing_covers(&conn, &ol, &paths, |b, got| {
            seen.push((b.id.clone(), got));
        })
        .unwrap();
        assert_eq!(counts, (0, 1));
        assert_eq!(seen, [(book.id.clone(), false)]);
        assert_eq!(download_cover(&ol, &paths, "../x", "https://a.b/c"), None);
    }

    #[test]
    fn a_cover_the_user_chose_is_never_replaced_by_a_download() {
        let (_dir, paths, conn, _sources) = setup();
        let book =
            models::find_or_create_book(&conn, &new_book("x", Some("https://c/1.jpg"))).unwrap();
        let edit = edits::BookEdit {
            title: "Dune".into(),
            description: Some("Sand.".into()),
            cover: edits::CoverEdit::Remove,
            ..Default::default()
        };
        edits::edit_book(&conn, &paths, &book.id, &edit).unwrap();
        // A download that finished after the edit: dropped, file and all.
        let file = format!("{}.jpg", book.id);
        std::fs::write(paths.cover_file(&file), b"late").unwrap();
        assert!(!record_cover(&conn, &paths, &book.id, &file).unwrap());
        assert!(!paths.cover_file(&file).exists());
        assert_eq!(models::get_book(&conn, &book.id).unwrap().cover_path, None);
    }

    #[test]
    fn books_with_a_cover_are_left_alone() {
        let (_dir, _paths, conn, _ol) = setup();
        let book =
            models::find_or_create_book(&conn, &new_book("x", Some("https://c/1.jpg"))).unwrap();
        assert_eq!(models::books_missing_covers(&conn).unwrap().len(), 1);
        models::set_cover_path(&conn, &book.id, "x.jpg").unwrap();
        let book = models::get_book(&conn, &book.id).unwrap();
        assert_eq!(missing_cover_url(&book), None);
        assert!(models::books_missing_covers(&conn).unwrap().is_empty());
    }

    #[test]
    fn bulk_downloads_ask_for_a_404_over_a_placeholder() {
        let ol = "https://covers.openlibrary.org/b/id/1-M.jpg";
        assert_eq!(bulk_cover_url(ol), format!("{ol}?default=false"));
        let asked = format!("{ol}?default=false");
        assert_eq!(bulk_cover_url(&asked), asked);
        assert_eq!(bulk_cover_url("https://x/c.jpg"), "https://x/c.jpg");
    }
}
