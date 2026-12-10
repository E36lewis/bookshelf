//! Both places to find a book, together (#43): Open Library and Google
//! Books. A search asks both at once and merges what they find; the other
//! network steps (thumbnails, covers, a picked result's details, a saved
//! book's best match) go to whichever source they're about.
//!
//! Privacy: the profile's contact email goes to Open Library alone
//! (`with_contact`). Google Books is only ever sent search text, an ISBN,
//! a title and an author, and image requests go to the host the image is
//! on, with that source's client.

use std::collections::HashMap;

use crate::edits::isbn_key;
use crate::googlebooks::{self, GoogleBooks};
use crate::models::{Book, BookUpdate, NewBook, Provider};
use crate::openlibrary::{self, OpenLibrary, MAX_BODY_BYTES, MAX_THUMBNAIL_BYTES};
use crate::{Error, Result};

/// Blocking clients for both sources: call from a worker thread. Cheap to
/// clone; clones share connections and the session's thumbnails.
#[derive(Clone)]
pub struct Sources {
    ol: OpenLibrary,
    google: GoogleBooks,
}

/// What a search of both sources found.
#[derive(Debug, Default)]
pub struct SearchOutcome {
    /// Best match first, each book once (see [`merge`]).
    pub results: Vec<NewBook>,
    /// The sources that couldn't be searched, and why. Their results are
    /// missing, so the apps can say so ("Google Books didn't answer").
    pub failures: Vec<(Provider, Error)>,
}

impl Sources {
    pub fn new() -> Result<Self> {
        Ok(Self {
            ol: OpenLibrary::new()?,
            google: GoogleBooks::new()?,
        })
    }

    /// Same clients, with the profile's contact email sent to Open Library
    /// (see `OpenLibrary::with_contact`). Never to Google.
    pub fn with_contact(&self, contact: Option<&str>) -> Self {
        Self {
            ol: self.ol.with_contact(contact),
            google: self.google.clone(),
        }
    }

    pub fn open_library(&self) -> &OpenLibrary {
        &self.ol
    }

    pub fn google_books(&self) -> &GoogleBooks {
        &self.google
    }

    /// Searches both sources at once and merges their results. If one
    /// fails, the other's results come back with the failure noted; only
    /// when both fail is it an error (Open Library's: it's the main one).
    pub fn search(&self, query: &str) -> Result<SearchOutcome> {
        if query.trim().is_empty() {
            return Ok(SearchOutcome::default());
        }
        let (ol, google) = std::thread::scope(|s| {
            let google = s.spawn(|| self.google.search(query));
            let ol = self.ol.search(query);
            let google = google
                .join()
                .unwrap_or_else(|_| Err(Error::Invalid("the Google Books search stopped".into())));
            (ol, google)
        });
        combine(ol, google)
    }

    /// A search result's small cover (its `thumbnail_url`), for the result
    /// list: the image bytes, or None if the source has no image. Kept for
    /// the session, so searching again asks for nothing; at most a few are
    /// fetched at once, and more wait their turn. Only Open Library's and
    /// Google's cover hosts are asked.
    pub fn thumbnail(&self, url: &str) -> Result<Option<Vec<u8>>> {
        let google = googlebooks::is_image_url(url);
        if !google && !is_open_library_cover(url) {
            return Err(Error::Invalid("that isn't a search result's cover".into()));
        }
        self.ol.thumbnails.get_or_fetch(url, || {
            let found = if google {
                self.google.fetch_image_capped(url, MAX_THUMBNAIL_BYTES)?
            } else {
                self.ol.fetch_image_capped(url, MAX_THUMBNAIL_BYTES)?
            };
            openlibrary::thumbnail_of(found)
        })
    }

    /// A cover image (see `OpenLibrary::fetch_image`), from the source
    /// whose host it's on: Google's book image hosts through the Google
    /// client (so it never carries the contact email), anything else
    /// through Open Library's.
    pub fn fetch_image(&self, url: &str) -> Result<Option<(Vec<u8>, String)>> {
        if googlebooks::is_image_url(url) {
            self.google.fetch_image_capped(url, MAX_BODY_BYTES)
        } else {
            self.ol.fetch_image(url)
        }
    }

    /// Network step, when a search result is picked: what search doesn't
    /// give. From Open Library, the long description, and a cover when
    /// the edition it matched has none (from another edition of the same
    /// title and subtitle). From Google Books, the volume's own page: its
    /// full description and a larger cover. A failure is logged and the
    /// book is saved without.
    pub fn details(&self, picked: NewBook) -> NewBook {
        match picked.provider {
            Provider::OpenLibrary => open_library_details(&self.ol, picked),
            Provider::GoogleBooks => google_details(&self.google, picked),
        }
    }

    /// Network step: re-fetches a saved book's details from where it came
    /// from (`OpenLibrary::refresh_work`, `GoogleBooks::refresh_volume`).
    pub fn refresh(&self, book: &Book) -> Result<Option<BookUpdate>> {
        match book.source() {
            Provider::OpenLibrary => self.ol.refresh_work(book),
            Provider::GoogleBooks => self.google.refresh_volume(book),
        }
    }

    /// Network step for "Update from a source…": `provider`'s best match
    /// for a saved book, with its details (as `details`), or None. From the
    /// book's own source it's looked up by its id; otherwise, or if that
    /// finds nothing, by its ISBN, then by its title and author.
    pub fn best_match(&self, provider: Provider, book: &Book) -> Result<Option<NewBook>> {
        let same = book.source() == provider;
        let isbn = book.isbn.as_deref();
        let author = book.author.as_deref();
        let found = match provider {
            Provider::OpenLibrary => {
                let ol = &self.ol;
                let mut found = None;
                if same {
                    found = ol.find_by_key(&book.external_id, isbn)?;
                }
                if found.is_none() {
                    if let Some(isbn) = isbn {
                        found = ol.find_by_isbn(isbn)?;
                    }
                }
                if found.is_none() {
                    found = ol.find_by_title(&book.title, author)?;
                }
                found.map(|b| open_library_details(ol, b))
            }
            Provider::GoogleBooks => {
                let google = &self.google;
                // A volume's own page is already all there is.
                if same {
                    if let Some(found) = google.volume(&book.external_id)? {
                        return Ok(Some(found));
                    }
                }
                let mut found = None;
                if let Some(isbn) = isbn {
                    found = google.find_by_isbn(isbn)?;
                }
                if found.is_none() {
                    found = google.find_by_title(&book.title, author)?;
                }
                found.map(|b| google_details(google, b))
            }
        };
        Ok(found)
    }
}

/// Both searches' outcomes as one.
fn combine(ol: Result<Vec<NewBook>>, google: Result<Vec<NewBook>>) -> Result<SearchOutcome> {
    let mut failures = vec![];
    let mut found = |provider: Provider, outcome: Result<Vec<NewBook>>| match outcome {
        Ok(books) => books,
        Err(e) => {
            log::warn!("{} search failed: {e}", provider.name());
            failures.push((provider, e));
            vec![]
        }
    };
    let ol = found(Provider::OpenLibrary, ol);
    let google = found(Provider::GoogleBooks, google);
    if failures.len() == 2 {
        let (_, first) = failures.swap_remove(0);
        return Err(first);
    }
    Ok(SearchOutcome {
        results: merge(ol, google),
        failures,
    })
}

/// Two sources' results as one list, best match first: each source's
/// first, then each one's second, and so on (Open Library's before
/// Google's), so neither crowds the other out. A book both found (the
/// same ISBN, in either form) is listed once, where it first appears,
/// as whichever copy has more details filled in (the earlier one on a
/// tie).
pub fn merge(first: Vec<NewBook>, second: Vec<NewBook>) -> Vec<NewBook> {
    let mut out: Vec<NewBook> = Vec::with_capacity(first.len() + second.len());
    let mut seen: HashMap<String, usize> = HashMap::new();
    let (mut a, mut b) = (first.into_iter(), second.into_iter());
    loop {
        let (x, y) = (a.next(), b.next());
        if x.is_none() && y.is_none() {
            return out;
        }
        for book in [x, y].into_iter().flatten() {
            let Some(key) = book.isbn.as_deref().and_then(isbn_key) else {
                out.push(book);
                continue;
            };
            match seen.get(&key) {
                Some(&at) => {
                    if book.filled() > out[at].filled() {
                        out[at] = book;
                    }
                }
                None => {
                    seen.insert(key, out.len());
                    out.push(book);
                }
            }
        }
    }
}

/// An Open Library cover image, as search results give them.
fn is_open_library_cover(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.username().is_empty()
            && u.host_str() == Some("covers.openlibrary.org")
    })
}

fn open_library_details(ol: &OpenLibrary, mut picked: NewBook) -> NewBook {
    if picked.description.is_none() {
        picked.description = ol.description_for(&picked.external_id).unwrap_or_else(|e| {
            log::warn!("description fetch failed: {e}");
            None
        });
    }
    if picked.cover_url.is_none() && picked.edition_key.is_some() {
        let found = ol
            .edition_cover(
                &picked.external_id,
                &picked.title,
                picked.subtitle.as_deref(),
            )
            .unwrap_or_else(|e| {
                log::warn!("edition cover lookup failed: {e}");
                None
            });
        if let Some(id) = found {
            picked.cover_id = Some(id);
            picked.cover_url = Some(openlibrary::cover_url(id));
            picked.thumbnail_url = picked.cover_url.clone();
        }
    }
    picked
}

fn google_details(google: &GoogleBooks, mut picked: NewBook) -> NewBook {
    // The volume's page adds a description and a cover larger than the
    // thumbnail. A result with a description and no thumbnail, or a cover
    // already larger than it, has nothing more to get.
    let small_cover = picked.thumbnail_url.is_some() && picked.cover_url == picked.thumbnail_url;
    if picked.description.is_some() && !small_cover {
        return picked;
    }
    match google.volume(&picked.external_id) {
        Ok(Some(full)) => {
            if picked.description.is_none() {
                picked.description = full.description;
            }
            if full.cover_url.is_some() {
                picked.cover_url = full.cover_url;
            }
        }
        Ok(None) => {}
        Err(e) => log::warn!("volume fetch failed: {e}"),
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(provider: Provider, id: &str, isbn: Option<&str>) -> NewBook {
        NewBook {
            provider,
            external_id: id.into(),
            title: id.into(),
            isbn: isbn.map(str::to_owned),
            ..NewBook::default()
        }
    }

    fn ids(books: &[NewBook]) -> Vec<&str> {
        books.iter().map(|b| b.external_id.as_str()).collect()
    }

    #[test]
    fn results_take_turns_best_first() {
        let ol = vec![
            book(Provider::OpenLibrary, "o1", None),
            book(Provider::OpenLibrary, "o2", None),
            book(Provider::OpenLibrary, "o3", None),
        ];
        let google = vec![book(Provider::GoogleBooks, "g1", None)];
        assert_eq!(
            ids(&merge(ol.clone(), google.clone())),
            ["o1", "g1", "o2", "o3"]
        );
        assert_eq!(ids(&merge(vec![], google)), ["g1"]);
        assert_eq!(ids(&merge(ol, vec![])), ["o1", "o2", "o3"]);
    }

    #[test]
    fn a_book_both_found_is_listed_once_with_more_details() {
        let mut fuller = book(Provider::GoogleBooks, "g1", Some("0441013597"));
        fuller.publisher = Some("Ace".into());
        fuller.page_count = Some(896);
        let ol = vec![
            book(Provider::OpenLibrary, "o1", Some("978-0-441-01359-3")),
            book(Provider::OpenLibrary, "o2", Some("9780441172697")),
        ];
        let google = vec![
            fuller,
            book(Provider::GoogleBooks, "g2", Some("9780441172697")),
            book(Provider::GoogleBooks, "g3", Some("not an isbn")),
            book(Provider::GoogleBooks, "g4", None),
        ];
        let merged = merge(ol, google);
        // Dune is where Open Library's copy was, as Google's fuller one;
        // Dune Messiah is a tie, so the first copy stays. Results without
        // an ISBN are never merged.
        assert_eq!(ids(&merged), ["g1", "o2", "g3", "g4"]);
        assert_eq!(merged[0].provider, Provider::GoogleBooks);
        assert_eq!(merged[1].provider, Provider::OpenLibrary);
    }

    /// The fixtures: Open Library's Halo results, and Google's. Google's
    /// second result is the Titan edition Open Library's first matched, by
    /// its ISBN-10.
    #[test]
    fn fixtures_merge_by_isbn() {
        let read = |name: &str| -> serde_json::Value {
            let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
        };
        let ol = openlibrary::parse_search(&read("halo-search.json"));
        let google = googlebooks::parse_volumes(&read("google-search.json"));
        let (n_ol, n_google) = (ol.len(), google.len());
        let merged = merge(ol, google);
        assert_eq!(merged.len(), n_ol + n_google - 1, "one book both found");
        let titan: Vec<_> = merged
            .iter()
            .filter(|b| b.isbn.as_deref().and_then(isbn_key).as_deref() == Some("9781785650635"))
            .collect();
        assert_eq!(titan.len(), 1);
        assert_eq!(
            titan[0].provider,
            Provider::OpenLibrary,
            "it has more details"
        );
        assert_eq!(merged[0].provider, Provider::OpenLibrary);
        assert_eq!(merged[1].provider, Provider::GoogleBooks);
    }

    #[test]
    fn one_failed_source_still_gives_the_others_results() {
        let offline = || Error::Invalid("offline".into());
        let found = vec![book(Provider::GoogleBooks, "g1", None)];
        let outcome = combine(Err(offline()), Ok(found.clone())).unwrap();
        assert_eq!(ids(&outcome.results), ["g1"]);
        assert_eq!(outcome.failures.len(), 1);
        assert_eq!(outcome.failures[0].0, Provider::OpenLibrary);

        let outcome = combine(Ok(vec![]), Err(offline())).unwrap();
        assert!(outcome.results.is_empty());
        assert_eq!(outcome.failures[0].0, Provider::GoogleBooks);

        let both = combine(Err(Error::Invalid("ol".into())), Err(offline())).unwrap_err();
        assert_eq!(both.user_message(), "Ol.", "Open Library's error");

        let fine = combine(Ok(found), Ok(vec![])).unwrap();
        assert!(fine.failures.is_empty());
    }

    #[test]
    fn thumbnails_come_only_from_cover_hosts() {
        let sources = Sources::new().unwrap();
        for bad in [
            "https://evil.example/x.jpg",
            "http://covers.openlibrary.org/b/id/1-M.jpg",
            "https://openlibrary.org/b/id/1-M.jpg",
            "https://covers.openlibrary.org:444/b/id/1-M.jpg",
            "file:///etc/passwd",
            "",
        ] {
            assert!(sources.thumbnail(bad).is_err(), "{bad}");
        }
        // Kept answers are given without a request, from either source,
        // and every clone shares them.
        let ol = openlibrary::cover_url(7);
        let google = "https://books.google.com/books/content?id=X&img=1";
        sources.ol.thumbnails.keep(&ol, Some(vec![1, 2, 3]));
        sources.ol.thumbnails.keep(google, None);
        let other = sources.with_contact(Some("me@example.com"));
        assert_eq!(other.thumbnail(&ol).unwrap(), Some(vec![1, 2, 3]));
        assert_eq!(other.thumbnail(google).unwrap(), None);
        assert_eq!(
            other.open_library().search_thumbnail(7).unwrap(),
            Some(vec![1, 2, 3])
        );
    }

    #[test]
    fn a_search_of_nothing_asks_nobody() {
        let outcome = Sources::new().unwrap().search("  ").unwrap();
        assert!(outcome.results.is_empty() && outcome.failures.is_empty());
    }
}
