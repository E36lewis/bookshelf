//! The German National Library (Deutsche Nationalbibliothek), a backup
//! source (#43): its SRU catalogue search, answered as MARC 21 records
//! (see `marc`). No key, no account; no covers.
//!
//! Privacy: it's sent the search (as a CQL query) and nothing else.

use std::time::Duration;

use reqwest::blocking::Client;

use crate::models::{NewBook, Provider};
use crate::sources::{Query, SearchBy, Source};
use crate::{fetch, marc, Result};

/// Its name, for errors.
const SOURCE: &str = "the German National Library";
const SRU: &str = "https://services.dnb.de/sru/dnb";
const MAX_RECORDS: &str = "10";

/// Blocking client: call from a worker thread. Cheap to clone.
#[derive(Clone)]
pub struct GermanNationalLibrary {
    client: Client,
}

impl GermanNationalLibrary {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: fetch::client("dnb.de", Duration::from_secs(20))?,
        })
    }
}

/// The CQL query for a search, in the catalogue's own indexes: `woe`
/// (all words), `tit` (title), `per` (person), `num` (ISBN). None for an
/// ISBN search that isn't one.
pub(crate) fn cql(query: &Query) -> Option<String> {
    if let Some(isbn) = query.isbn() {
        return Some(format!("num={isbn}"));
    }
    let text = fetch::cql_term(&query.text);
    let mut cql = match query.by {
        SearchBy::Anything => format!("woe={text}"),
        SearchBy::Title => format!("tit={text}"),
        SearchBy::Author => format!("per={text}"),
        SearchBy::Isbn => return None,
    };
    if let Some(author) = &query.author {
        cql.push_str(&format!(" and per={}", fetch::cql_term(author)));
    }
    Some(cql)
}

/// The books in an SRU answer.
pub(crate) fn parse(xml: &str) -> Result<Vec<NewBook>> {
    let doc = marc::parse_xml(xml, SOURCE)?;
    Ok(marc::records(&doc)
        .iter()
        .filter_map(|r| marc::book(r, Provider::GermanNationalLibrary))
        .collect())
}

impl Source for GermanNationalLibrary {
    fn search(&self, query: &Query) -> Result<Vec<NewBook>> {
        let Some(cql) = cql(query) else {
            return Ok(vec![]);
        };
        let request = self.client.get(SRU).query(&[
            ("version", "1.1"),
            ("operation", "searchRetrieve"),
            ("query", cql.as_str()),
            ("recordSchema", "MARC21-xml"),
            ("maximumRecords", MAX_RECORDS),
        ]);
        match fetch::text(request, SOURCE)? {
            Some(xml) => parse(&xml),
            None => Ok(vec![]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn each_kind_of_search_uses_its_index() {
        let q = |by, text: &str| cql(&Query::new(by, text));
        assert_eq!(
            q(SearchBy::Anything, "der process").as_deref(),
            Some("woe=\"der process\"")
        );
        assert_eq!(q(SearchBy::Title, "Dune").as_deref(), Some("tit=\"Dune\""));
        assert_eq!(
            q(SearchBy::Author, "Herbert").as_deref(),
            Some("per=\"Herbert\"")
        );
        assert_eq!(
            q(SearchBy::Isbn, "978-3-453-31717-8").as_deref(),
            Some("num=9783453317178")
        );
        assert_eq!(
            q(SearchBy::Anything, "3453317173").as_deref(),
            Some("num=3453317173")
        );
        assert_eq!(q(SearchBy::Isbn, "dune"), None);
        let both = cql(&Query::title_and_author("Dune", Some("Herbert")));
        assert_eq!(both.as_deref(), Some("tit=\"Dune\" and per=\"Herbert\""));
        // Search text can't add to the query.
        assert_eq!(
            q(SearchBy::Title, "x\" or per=\"y").as_deref(),
            Some("tit=\"x or per= y\"")
        );
    }

    /// The fixtures are the catalogue's real answers (December 2026): a
    /// search for `tit=dune and per=herbert`, an ISBN, and nothing found.
    #[test]
    fn answers_are_books() {
        let found = parse(&fixture("dnb-search-dune.xml")).unwrap();
        assert_eq!(found.len(), 3);
        let first = &found[0];
        assert_eq!(first.provider, Provider::GermanNationalLibrary);
        assert_eq!(first.external_id, "1395285136");
        assert_eq!(first.title, "Dune – Der Herr des Wüstenplaneten");
        assert_eq!(first.subtitle.as_deref(), Some("Roman"));
        assert_eq!(first.author.as_deref(), Some("Frank Herbert"));
        assert_eq!(first.isbn.as_deref(), Some("9783453324473"));
        assert_eq!(first.publisher.as_deref(), Some("Heyne"));
        assert_eq!(first.published_date.as_deref(), Some("2026"));
        assert_eq!(first.page_count, Some(336));
        assert_eq!(first.cover_url, None, "no covers");
        assert_eq!(parse(&fixture("dnb-isbn.xml")).unwrap().len(), 1);
        assert!(parse(&fixture("dnb-none.xml")).unwrap().is_empty());
    }
}
