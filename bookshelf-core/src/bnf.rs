//! The French National Library (Bibliothèque nationale de France), a
//! backup source (#43): its SRU catalogue search, answered as Dublin Core
//! records (simple: a title, creators, a publisher, a date, identifiers).
//! No key, no account; no covers.
//!
//! Privacy: it's sent the search (as a CQL query) and nothing else.

use std::time::Duration;

use reqwest::blocking::Client;
use roxmltree::Node;

use crate::marc::{isbn_in, nfc, pages_in, parse_xml, person, tidy, year_in};
use crate::models::{NewBook, Provider};
use crate::openlibrary::{clip, MAX_FIELD_CHARS};
use crate::sources::{Query, SearchBy, Source};
use crate::{fetch, Error, Result};

/// Its name, for errors.
const SOURCE: &str = "the French National Library";
const SRU: &str = "https://catalogue.bnf.fr/api/SRU";
const MAX_RECORDS: &str = "10";
/// Its records' ids: an ARK under the library's own number.
const ARK: &str = "ark:/12148/";
/// Authors kept per book.
const MAX_AUTHORS: usize = 5;

/// Blocking client: call from a worker thread. Cheap to clone.
#[derive(Clone)]
pub struct FrenchNationalLibrary {
    client: Client,
}

impl FrenchNationalLibrary {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: fetch::client("bnf.fr", Duration::from_secs(20))?,
        })
    }
}

/// The CQL query for a search, in the catalogue's own indexes, for
/// printed books only (`bib.doctype any "a"`). None for an ISBN search
/// that isn't one.
pub(crate) fn cql(query: &Query) -> Option<String> {
    let mut cql = if let Some(isbn) = query.isbn() {
        format!("bib.isbn adj \"{isbn}\"")
    } else {
        let text = fetch::cql_term(&query.text);
        match query.by {
            SearchBy::Anything => format!("bib.anywhere all {text}"),
            SearchBy::Title => format!("bib.title all {text}"),
            SearchBy::Author => format!("bib.author all {text}"),
            SearchBy::Isbn => return None,
        }
    };
    if let Some(author) = &query.author {
        cql.push_str(&format!(" and bib.author all {}", fetch::cql_term(author)));
    }
    cql.push_str(" and bib.doctype any \"a\"");
    Some(cql)
}

/// The books in an SRU answer. An answer with a diagnostic (the search
/// couldn't be read) is an error.
pub(crate) fn parse(xml: &str) -> Result<Vec<NewBook>> {
    let doc = parse_xml(xml, SOURCE)?;
    if doc
        .descendants()
        .any(|n| n.tag_name().name() == "diagnostic")
    {
        return Err(Error::Invalid(format!(
            "{SOURCE} couldn't read that search"
        )));
    }
    Ok(doc
        .descendants()
        .filter(|n| n.tag_name().name() == "record" && n.tag_name().namespace() == Some(SRW))
        .filter_map(|n| book(&n))
        .collect())
}

const SRW: &str = "http://www.loc.gov/zing/srw/";

fn book(record: &Node) -> Option<NewBook> {
    let id = child_text(record, "recordIdentifier").filter(|id| is_ark(id))?;
    let dc = |name: &str| -> Vec<String> {
        record
            .descendants()
            .filter(|n| n.tag_name().name() == name && n.tag_name().namespace() == Some(DC))
            .filter_map(|n| n.text())
            .map(|t| nfc(t.trim()))
            .filter(|t| !t.is_empty())
            .collect()
    };
    // "Dune / Frank Herbert": the title, then who's responsible; a
    // subtitle after " : ".
    let full = dc("title").into_iter().next()?;
    let title_part = full.split(" / ").next().unwrap_or_default();
    let (title, subtitle) = match title_part.split_once(" : ") {
        Some((t, s)) => (tidy(t), Some(tidy(s)).filter(|s| !s.is_empty())),
        None => (tidy(title_part), None),
    };
    if title.is_empty() {
        return None;
    }
    let mut authors: Vec<String> = dc("creator").iter().map(|c| person(c)).collect();
    authors.retain(|a| !a.is_empty());
    authors.dedup();
    authors.truncate(MAX_AUTHORS);
    // "Ace (New York)": the publisher, then where.
    let publisher = dc("publisher").into_iter().next().map(|p| {
        let cut = p.find(" (").unwrap_or(p.len());
        tidy(&p[..cut])
    });
    Some(NewBook {
        provider: Provider::FrenchNationalLibrary,
        external_id: id.to_owned(),
        title: clip(&title, MAX_FIELD_CHARS),
        subtitle: subtitle.map(|s| clip(&s, MAX_FIELD_CHARS)),
        author: (!authors.is_empty()).then(|| clip(&authors.join(", "), MAX_FIELD_CHARS)),
        isbn: dc("identifier")
            .iter()
            .find_map(|i| i.strip_prefix("ISBN ").and_then(isbn_in)),
        publisher: publisher
            .filter(|p| !p.is_empty())
            .map(|p| clip(&p, MAX_FIELD_CHARS)),
        published_date: dc("date").iter().find_map(|d| year_in(d)),
        page_count: dc("format").iter().find_map(|f| pages_in(f)),
        ..NewBook::default()
    })
}

const DC: &str = "http://purl.org/dc/elements/1.1/";

fn child_text<'a>(n: &Node<'a, 'a>, name: &str) -> Option<&'a str> {
    n.children()
        .find(|c| c.tag_name().name() == name)
        .and_then(|c| c.text())
        .map(str::trim)
}

/// `ark:/12148/cb46866978s`: the library's ARK, letters and digits.
pub(crate) fn is_ark(id: &str) -> bool {
    id.strip_prefix(ARK).is_some_and(|rest| {
        !rest.is_empty() && rest.len() <= 40 && rest.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

impl Source for FrenchNationalLibrary {
    fn search(&self, query: &Query) -> Result<Vec<NewBook>> {
        let Some(cql) = cql(query) else {
            return Ok(vec![]);
        };
        let request = self.client.get(SRU).query(&[
            ("version", "1.2"),
            ("operation", "searchRetrieve"),
            ("query", cql.as_str()),
            ("recordSchema", "dublincore"),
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
        let q = |by, text: &str| cql(&Query::new(by, text)).unwrap();
        assert_eq!(
            q(SearchBy::Anything, "l'étranger camus"),
            "bib.anywhere all \"l'étranger camus\" and bib.doctype any \"a\""
        );
        assert_eq!(
            q(SearchBy::Title, "Dune"),
            "bib.title all \"Dune\" and bib.doctype any \"a\""
        );
        assert_eq!(
            q(SearchBy::Author, "Herbert"),
            "bib.author all \"Herbert\" and bib.doctype any \"a\""
        );
        assert_eq!(
            q(SearchBy::Isbn, "978-2-266-32048-1"),
            "bib.isbn adj \"9782266320481\" and bib.doctype any \"a\""
        );
        assert_eq!(cql(&Query::new(SearchBy::Isbn, "dune")), None);
        assert_eq!(
            cql(&Query::title_and_author("Dune", Some("Herbert"))).unwrap(),
            "bib.title all \"Dune\" and bib.author all \"Herbert\" and bib.doctype any \"a\""
        );
    }

    /// The fixtures are the catalogue's real answers (December 2026): a
    /// title and author search, an ISBN, and a query it couldn't read.
    #[test]
    fn answers_are_books() {
        let found = parse(&fixture("bnf-search-dune.xml")).unwrap();
        assert!(!found.is_empty());
        let dune = &found[0];
        assert_eq!(dune.provider, Provider::FrenchNationalLibrary);
        assert_eq!(dune.external_id, "ark:/12148/cb46866978s");
        assert_eq!(dune.title, "Dune");
        assert_eq!(dune.author.as_deref(), Some("Frank Herbert"));
        assert_eq!(dune.publisher.as_deref(), Some("Ace"));
        assert_eq!(dune.published_date.as_deref(), Some("2005"));
        assert_eq!(dune.isbn.as_deref(), Some("9780441013593"));
        assert_eq!(dune.page_count, Some(687));
        assert_eq!(found[1].title, "Dune messiah");

        let isbn = parse(&fixture("bnf-isbn.xml")).unwrap();
        assert_eq!(isbn.len(), 1);
        assert_eq!(isbn[0].page_count, Some(917));
        assert_eq!(isbn[0].publisher.as_deref(), Some("Pocket"));

        assert!(parse(&fixture("bnf-diagnostic.xml")).is_err());
        assert!(is_ark("ark:/12148/cb47180638m"));
        assert!(!is_ark("ark:/12148/../x") && !is_ark("ark:/99999/cb1") && !is_ark("ark:/12148/"));
    }
}
