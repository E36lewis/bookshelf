use std::time::Duration;

use reqwest::blocking::Client;
use serde_json::Value;

use crate::inventaire::is_relevant;
use crate::marc::{isbn_in, pages_in, person, tidy, year_in};
use crate::models::{NewBook, Provider};
use crate::openlibrary::{clip, MAX_FIELD_CHARS};
use crate::sources::{CantSearch, Query, SearchBy, Source};
use crate::{fetch, Result};

const SOURCE: &str = "the Library of Congress";
const BOOKS: &str = "https://www.loc.gov/books/";
const COUNT: &str = "10";
const TIMEOUT: Duration = Duration::from_secs(45);
const MAX_AUTHORS: usize = 5;

#[derive(Clone)]
pub struct LibraryOfCongress {
    client: Client,
}

impl LibraryOfCongress {
    pub fn new() -> Result<Self> {
        Ok(Self {
            client: fetch::client("loc.gov", TIMEOUT)?,
        })
    }
}

pub(crate) fn parse(json: &Value, query: &Query) -> Vec<NewBook> {
    let words = query.words();
    json["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(book)
        .filter(|b| is_relevant(&words, b))
        .collect()
}

fn book(item: &Value) -> Option<NewBook> {
    let strs = |v: &Value| -> Vec<String> {
        v.as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    };
    let id = strs(&item["number_lccn"])
        .into_iter()
        .find(|id| is_lccn(id))?;
    let details = &item["item"];
    let title = tidy(item["title"].as_str()?);
    if title.is_empty() {
        return None;
    }
    let (title, subtitle) = match title.split_once(" : ") {
        Some((t, s)) => (tidy(t), Some(tidy(s)).filter(|s| !s.is_empty())),
        None => (title, None),
    };
    let mut authors: Vec<String> = strs(&details["contributors"])
        .iter()
        .map(|c| person(c))
        .filter(|a| !a.is_empty())
        .collect();
    authors.dedup();
    authors.truncate(MAX_AUTHORS);
    Some(NewBook {
        provider: Provider::LibraryOfCongress,
        external_id: id,
        title: clip(&title, MAX_FIELD_CHARS),
        subtitle: subtitle.map(|s| clip(&s, MAX_FIELD_CHARS)),
        author: (!authors.is_empty()).then(|| clip(&authors.join(", "), MAX_FIELD_CHARS)),
        isbn: strs(&item["number_isbn"]).iter().find_map(|i| isbn_in(i)),
        publisher: strs(&details["created_published"])
            .first()
            .and_then(|p| publisher_in(p)),
        published_date: item["date"].as_str().and_then(year_in),
        page_count: strs(&details["medium"]).first().and_then(|m| pages_in(m)),
        ..NewBook::default()
    })
}

fn publisher_in(imprint: &str) -> Option<String> {
    let (_, rest) = imprint.split_once(" : ")?;
    let publisher = match rest.rfind(", ") {
        Some(cut) => &rest[..cut],
        None => rest,
    };
    let publisher = tidy(publisher);
    (!publisher.is_empty()).then(|| clip(&publisher, MAX_FIELD_CHARS))
}

fn is_lccn(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl Source for LibraryOfCongress {
    fn cant_search(&self, query: &Query) -> Option<CantSearch> {
        let isbn = query.by == SearchBy::Isbn || query.isbn().is_some();
        isbn.then_some(CantSearch::By(SearchBy::Isbn))
    }

    fn search(&self, query: &Query) -> Result<Vec<NewBook>> {
        let mut text = query.text.clone();
        if let Some(author) = &query.author {
            text.push(' ');
            text.push_str(author);
        }
        let request = self.client.get(BOOKS).query(&[
            ("q", text.as_str()),
            ("fo", "json"),
            ("c", COUNT),
            ("at", "results"),
        ]);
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

    #[test]
    fn only_what_holds_every_word_is_kept() {
        let json = fixture("loc-search-dune.json");
        assert!(parse(&json, &Query::anything("dune frank herbert")).is_empty());
        let found = parse(&json, &Query::anything("Herbert Lacy"));
        assert_eq!(found.len(), 1);
        let book = &found[0];
        assert_eq!(book.provider, Provider::LibraryOfCongress);
        assert_eq!(book.external_id, "07016034");
        assert_eq!(book.title, "Herbert Lacy");
        assert_eq!(book.author.as_deref(), Some("T. H. Lister"));
        assert_eq!(book.published_date.as_deref(), Some("1828"));
        assert_eq!(book.publisher, None, "an old imprint");
        let by_title = parse(
            &json,
            &Query::title_and_author("Herbert Lacy", Some("Lister")),
        );
        assert_eq!(by_title.len(), 1);
    }

    #[test]
    fn it_cant_look_up_an_isbn() {
        let loc = LibraryOfCongress::new().unwrap();
        let isbn = Some(CantSearch::By(SearchBy::Isbn));
        assert_eq!(
            loc.cant_search(&Query::new(SearchBy::Isbn, "9780441013593")),
            isbn
        );
        assert_eq!(loc.cant_search(&Query::anything("9780441013593")), isbn);
        assert_eq!(loc.cant_search(&Query::anything("dune")), None);
        assert_eq!(
            publisher_in("New York : Ace Books, 1990.").as_deref(),
            Some("Ace Books")
        );
        assert_eq!(publisher_in("London, Myers & Rogers, 1903."), None);
        assert!(is_lccn("unk82087999") && !is_lccn("07/016") && !is_lccn(""));
    }
}
