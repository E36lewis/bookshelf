//! Crossref, a backup source for academic and research books (#43): its
//! public works API, books only. No key, no account; no covers.
//!
//! Crossref asks clients for a `mailto` (its "polite pool"). It's never
//! sent the profile's email: requests go anonymously, which Crossref
//! allows (more slowly, and it turns some away when busy).
//!
//! Its search ranks loosely, so only results whose title and authors (or
//! editors) hold every word searched for are kept, as with Inventaire.

use std::time::Duration;

use reqwest::blocking::Client;
use serde_json::Value;

use crate::edits::plain_isbn;
use crate::inventaire::is_relevant;
use crate::models::{NewBook, Provider};
use crate::openlibrary::{clip, MAX_FIELD_CHARS};
use crate::sources::{Query, SearchBy, Source};
use crate::{fetch, Result};

/// Its name, for errors.
const SOURCE: &str = "Crossref";
const WORKS: &str = "https://api.crossref.org/works";
/// The parts of a work we read. Asking for only these keeps answers small.
const SELECT: &str = "DOI,type,title,subtitle,author,editor,publisher,ISBN,issued";
const ROWS: &str = "10";
/// Authors kept per book.
const MAX_AUTHORS: usize = 5;

/// Blocking client: call from a worker thread. Cheap to clone.
#[derive(Clone)]
pub struct Crossref {
    client: Client,
}

impl Crossref {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: fetch::client("crossref.org", Duration::from_secs(20))?,
        })
    }
}

/// A search's parameters: `query.bibliographic` (titles and the like),
/// `query.author`, or an `isbn:` filter; always books only. None for an
/// ISBN search that isn't one.
pub(crate) fn params(query: &Query) -> Option<Vec<(&'static str, String)>> {
    let mut params = vec![];
    let mut filter = "type:book".to_owned();
    if let Some(isbn) = query.isbn() {
        filter.push_str(&format!(",isbn:{isbn}"));
    } else {
        match query.by {
            SearchBy::Anything | SearchBy::Title => {
                params.push(("query.bibliographic", query.text.clone()))
            }
            SearchBy::Author => params.push(("query.author", query.text.clone())),
            SearchBy::Isbn => return None,
        }
    }
    if let Some(author) = &query.author {
        params.push(("query.author", author.clone()));
    }
    params.push(("filter", filter));
    params.push(("select", SELECT.to_owned()));
    params.push(("rows", ROWS.to_owned()));
    Some(params)
}

/// The books in a works answer, keeping only what holds every word of a
/// text search.
pub(crate) fn parse(json: &Value, query: &Query) -> Vec<NewBook> {
    let words = if query.isbn().is_some() {
        vec![]
    } else {
        query.words()
    };
    json["message"]["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(book)
        .filter(|b| words.is_empty() || is_relevant(&words, b))
        .collect()
}

fn book(item: &Value) -> Option<NewBook> {
    let id = item["DOI"].as_str().filter(|d| is_doi(d))?;
    let first = |key: &str| {
        item[key]
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| clip(s, MAX_FIELD_CHARS))
    };
    let people = |key: &str| -> Vec<String> {
        item[key]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|p| {
                let name = match (p["given"].as_str(), p["family"].as_str()) {
                    (Some(g), Some(f)) => format!("{} {}", g.trim(), f.trim()),
                    (None, Some(f)) => f.trim().to_owned(),
                    _ => p["name"].as_str()?.trim().to_owned(),
                };
                (!name.is_empty()).then_some(name)
            })
            .take(MAX_AUTHORS)
            .collect()
    };
    let mut authors = people("author");
    if authors.is_empty() {
        authors = people("editor");
    }
    Some(NewBook {
        provider: Provider::Crossref,
        external_id: id.to_owned(),
        title: first("title")?,
        subtitle: first("subtitle"),
        author: (!authors.is_empty()).then(|| clip(&authors.join(", "), MAX_FIELD_CHARS)),
        isbn: item["ISBN"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(Value::as_str)
            .find_map(plain_isbn),
        publisher: item["publisher"]
            .as_str()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| clip(p, MAX_FIELD_CHARS)),
        published_date: item["issued"]["date-parts"][0][0]
            .as_i64()
            .filter(|y| (1..=9999).contains(y))
            .map(|y| y.to_string()),
        ..NewBook::default()
    })
}

/// A DOI as Crossref gives it: `10.` and a registrant, a `/`, and a
/// suffix, without spaces or control characters, of a sane length.
pub(crate) fn is_doi(doi: &str) -> bool {
    doi.starts_with("10.")
        && doi.contains('/')
        && doi.len() <= 200
        && !doi.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Source for Crossref {
    fn search(&self, query: &Query) -> Result<Vec<NewBook>> {
        let Some(params) = params(query) else {
            return Ok(vec![]);
        };
        let request = self.client.get(WORKS).query(&params);
        Ok(fetch::json(request, SOURCE)?
            .map(|json| parse(&json, query))
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn param<'a>(params: &'a [(&str, String)], name: &str) -> Option<&'a str> {
        params
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn each_kind_of_search_uses_its_parameter() {
        let p = params(&Query::anything("cities and development")).unwrap();
        assert_eq!(
            param(&p, "query.bibliographic"),
            Some("cities and development")
        );
        assert_eq!(param(&p, "filter"), Some("type:book"));
        let p = params(&Query::new(SearchBy::Author, "Goodfellow")).unwrap();
        assert_eq!(param(&p, "query.author"), Some("Goodfellow"));
        assert_eq!(param(&p, "query.bibliographic"), None);
        let p = params(&Query::new(SearchBy::Isbn, "978-1-349-11046-9")).unwrap();
        assert_eq!(param(&p, "filter"), Some("type:book,isbn:9781349110469"));
        assert_eq!(params(&Query::new(SearchBy::Isbn, "dune")), None);
        let p = params(&Query::title_and_author(
            "Molecular Dynamics",
            Some("Goodfellow"),
        ))
        .unwrap();
        assert_eq!(param(&p, "query.bibliographic"), Some("Molecular Dynamics"));
        assert_eq!(param(&p, "query.author"), Some("Goodfellow"));
    }

    /// The fixtures are Crossref's real answers (December 2026). Its
    /// search for "deep learning goodfellow" found three books by other
    /// Goodfellows, none about deep learning: all dropped.
    #[test]
    fn answers_are_books_that_hold_every_word() {
        let loose = Query::anything("deep learning goodfellow");
        assert!(parse(&fixture("crossref-search-loose.json"), &loose).is_empty());
        // Unfiltered, they are books: the first has editors, no authors.
        let all = parse(&fixture("crossref-search-loose.json"), &Query::anything(""));
        assert_eq!(all.len(), 3);
        assert_eq!(
            all[0].author.as_deref(),
            Some("Robin Goodfellow, Mary R. Lea")
        );

        let query = Query::title_and_author("Cities and Development", Some("Goodfellow"));
        let found = parse(&fixture("crossref-search.json"), &query);
        assert_eq!(found.len(), 1);
        let book = &found[0];
        assert_eq!(book.provider, Provider::Crossref);
        assert_eq!(book.external_id, "10.4324/9781315815527");
        assert_eq!(book.author.as_deref(), Some("Sean Fox, Tom Goodfellow"));
        assert_eq!(book.publisher.as_deref(), Some("Routledge"));
        assert_eq!(book.published_date.as_deref(), Some("2016"));
        assert_eq!(book.isbn.as_deref(), Some("9781315815527"));

        let isbn = parse(
            &fixture("crossref-isbn.json"),
            &Query::new(SearchBy::Isbn, "9781349110469"),
        );
        assert_eq!(isbn.len(), 1);
        assert_eq!(isbn[0].title, "Molecular Dynamics");
        assert!(is_doi("10.1007/978-1-349-11044-5"));
        assert!(!is_doi("10.1/a b") && !is_doi("11.1/x") && !is_doi("10.1x"));
    }
}
