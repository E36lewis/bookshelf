//! HathiTrust, a backup source that looks up ISBNs only (#43): its
//! Bibliographic API, which gives a book's catalogue records as MARC 21
//! (see `marc`). No key, no account; no covers. Any other search is
//! skipped ("Needs an ISBN").
//!
//! Privacy: it's sent the ISBN, in the URL's path, and nothing else.

use std::time::Duration;

use reqwest::blocking::Client;
use serde_json::Value;

use crate::models::{NewBook, Provider};
use crate::sources::{CantSearch, Query, Source};
use crate::{fetch, marc, Result};

/// Its name, for errors.
const SOURCE: &str = "HathiTrust";
const BY_ISBN: &str = "https://catalog.hathitrust.org/api/volumes/full/isbn/";
/// Records read per answer (an ISBN has one or two).
const MAX_RECORDS: usize = 5;

/// Blocking client: call from a worker thread. Cheap to clone.
#[derive(Clone)]
pub struct HathiTrust {
    client: Client,
}

impl HathiTrust {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: fetch::client("hathitrust.org", Duration::from_secs(20))?,
        })
    }
}

/// The books in an answer: each record's MARC, under the record's own
/// number. Records whose MARC can't be read are left out.
pub(crate) fn parse(json: &Value) -> Vec<NewBook> {
    let Some(records) = json["records"].as_object() else {
        return vec![];
    };
    records
        .iter()
        .filter(|(id, _)| marc::is_record_id(id))
        .take(MAX_RECORDS)
        .filter_map(|(id, record)| {
            let xml = record["marc-xml"].as_str()?;
            let doc = marc::parse_xml(xml, SOURCE).ok()?;
            let rec = marc::records(&doc).into_iter().next()?;
            let mut book = marc::book(&rec, Provider::HathiTrust)?;
            book.external_id = id.clone();
            Some(book)
        })
        .collect()
}

impl Source for HathiTrust {
    fn cant_search(&self, query: &Query) -> Option<CantSearch> {
        query.isbn().is_none().then_some(CantSearch::NeedsIsbn)
    }

    fn search(&self, query: &Query) -> Result<Vec<NewBook>> {
        // The ISBN is digits (and maybe an X): safe in the path.
        let Some(isbn) = query.isbn() else {
            return Ok(vec![]);
        };
        let request = self.client.get(format!("{BY_ISBN}{isbn}.json"));
        Ok(fetch::json(request, SOURCE)?
            .map(|json| parse(&json))
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::SearchBy;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn only_an_isbn_is_looked_up() {
        let hathi = HathiTrust::new().unwrap();
        for text in ["dune", "Frank Herbert", ""] {
            assert_eq!(
                hathi.cant_search(&Query::anything(text)),
                Some(CantSearch::NeedsIsbn)
            );
        }
        assert_eq!(
            hathi.cant_search(&Query::new(SearchBy::Title, "0030110408")),
            Some(CantSearch::NeedsIsbn),
            "a title search, even of digits"
        );
        assert_eq!(hathi.cant_search(&Query::anything("0-03-011040-8")), None);
        assert_eq!(
            hathi.cant_search(&Query::new(SearchBy::Isbn, "9780030110405")),
            None
        );
    }

    /// The fixtures are HathiTrust's real answers (December 2026): a
    /// 1962 maths book, and an ISBN it doesn't have.
    #[test]
    fn answers_are_books() {
        let found = parse(&fixture("hathitrust-isbn.json"));
        assert_eq!(found.len(), 1);
        let book = &found[0];
        assert_eq!(book.provider, Provider::HathiTrust);
        assert_eq!(book.external_id, "000578050");
        assert_eq!(book.title, "Infinite series");
        assert_eq!(book.author.as_deref(), Some("I. I. Hirschman"));
        assert_eq!(book.isbn.as_deref(), Some("0030110408"));
        assert_eq!(book.published_date.as_deref(), Some("1962"));
        assert!(parse(&fixture("hathitrust-none.json")).is_empty());
        assert!(parse(&serde_json::json!({"records": {"../x": {"marc-xml": "<x/>"}}})).is_empty());
    }
}
