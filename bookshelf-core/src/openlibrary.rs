use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{HeaderValue, USER_AGENT};
use reqwest::redirect;
use serde_json::Value;

use crate::edits::plain_isbn;
use crate::models::{Book, BookUpdate, NewBook, Provider};
use crate::sources::{Query, SearchBy, Source};
use crate::thumbnails::Thumbnails;
use crate::{covers, Error, Result};

const SOURCE: &str = "Open Library";
const SEARCH_ENDPOINT: &str = "https://openlibrary.org/search.json";
const BASE_URL: &str = "https://openlibrary.org";
pub(crate) const APP_AGENT: &str = concat!("Bookshelf/", env!("CARGO_PKG_VERSION"));

const SEARCH_FIELDS: &str = "key,title,subtitle,author_name,first_publish_year,isbn,cover_i,\
cover_edition_key,publisher,number_of_pages_median,editions,editions.key,editions.title,\
editions.subtitle,editions.cover_i,editions.isbn,editions.publisher";

const MAX_EDITIONS: &str = "50";

pub(crate) const MAX_BODY_BYTES: u64 = 5 * 1024 * 1024;
pub(crate) const MAX_REDIRECTS: usize = 10;

pub(crate) const MAX_THUMBNAIL_BYTES: u64 = 512 * 1024;
const MAX_THUMBNAIL_PIXELS: u64 = 2_000_000;

#[derive(Clone)]
pub struct OpenLibrary {
    client: Client,
    user_agent: HeaderValue,
    pub(crate) thumbnails: Arc<Thumbnails>,
}

impl OpenLibrary {
    pub fn new() -> Result<Self> {
        let policy = redirect::Policy::custom(|attempt| {
            if attempt.url().scheme() != "https" {
                attempt.stop()
            } else if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error("too many redirects")
            } else {
                attempt.follow()
            }
        });
        let client = Client::builder()
            .redirect(policy)
            .https_only(true)
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            client,
            user_agent: HeaderValue::from_static(APP_AGENT),
            thumbnails: Arc::default(),
        })
    }

    pub fn with_contact(&self, contact: Option<&str>) -> Self {
        let user_agent = contact
            .and_then(|c| HeaderValue::from_str(&format!("{APP_AGENT} (contact: {c})")).ok())
            .unwrap_or_else(|| HeaderValue::from_static(APP_AGENT));
        Self {
            client: self.client.clone(),
            user_agent,
            thumbnails: self.thumbnails.clone(),
        }
    }

    fn get(&self, url: &str) -> RequestBuilder {
        let agent = if is_open_library_url(url) {
            self.user_agent.clone()
        } else {
            HeaderValue::from_static(APP_AGENT)
        };
        self.client.get(url).header(USER_AGENT, agent)
    }

    pub fn search(&self, query: &str) -> Result<Vec<NewBook>> {
        if query.trim().is_empty() {
            return Ok(vec![]);
        }
        self.search_with(&[("q", query)], 12)
    }

    pub fn find_by_key(&self, work_key: &str, isbn: Option<&str>) -> Result<Option<NewBook>> {
        if !is_work_key(work_key) {
            return Ok(None);
        }
        let key = format!("key:\"{work_key}\"");
        let same = |found: Vec<NewBook>| found.into_iter().find(|b| b.external_id == work_key);
        if let Some(isbn) = isbn.and_then(plain_isbn) {
            let q = format!("{key} isbn:{isbn}");
            if let Some(found) = same(self.search_with(&[("q", &q)], 1)?) {
                return Ok(Some(found));
            }
        }
        Ok(same(self.search_with(&[("q", &key)], 1)?))
    }

    pub fn search_query(&self, query: &Query, limit: usize) -> Result<Vec<NewBook>> {
        let text = query.text.as_str();
        if text.is_empty() {
            return Ok(vec![]);
        }
        let isbn;
        let mut params = vec![];
        match query.by {
            SearchBy::Anything => params.push(("q", text)),
            SearchBy::Title => params.push(("title", text)),
            SearchBy::Author => params.push(("author", text)),
            SearchBy::Isbn => {
                let Some(plain) = plain_isbn(text) else {
                    return Ok(vec![]);
                };
                isbn = format!("isbn:{plain}");
                params.push(("q", &isbn));
            }
        }
        if let Some(author) = query.author.as_deref() {
            params.push(("author", author));
        }
        self.search_with(&params, limit)
    }

    fn search_with(&self, params: &[(&str, &str)], limit: usize) -> Result<Vec<NewBook>> {
        let limit = limit.to_string();
        let resp = self
            .get(SEARCH_ENDPOINT)
            .query(params)
            .query(&[("limit", limit.as_str()), ("fields", SEARCH_FIELDS)])
            .send()?
            .error_for_status()?;
        Ok(parse_search(&read_json(resp, SOURCE)?))
    }

    pub fn description_for(&self, work_key: &str) -> Result<Option<String>> {
        Ok(self.work_json(work_key)?.and_then(|j| description_of(&j)))
    }

    pub fn edition_cover(
        &self,
        work_key: &str,
        title: &str,
        subtitle: Option<&str>,
    ) -> Result<Option<i64>> {
        let Some(j) = self.editions_json(work_key)? else {
            return Ok(None);
        };
        let found = same_book(&j, title, subtitle).find_map(edition_cover_id);
        Ok(found)
    }

    pub fn refresh_work(&self, book: &Book) -> Result<Option<BookUpdate>> {
        let Some(work) = self.work_json(&book.external_id)? else {
            return Ok(None);
        };
        let editions = self.editions_json(&book.external_id)?;
        Ok(Some(refreshed(book, &work, editions.as_ref())))
    }

    pub fn search_thumbnail(&self, cover_id: i64) -> Result<Option<Vec<u8>>> {
        if cover_id <= 0 {
            return Err(Error::Invalid(format!("not a cover id: {cover_id}")));
        }
        let url = cover_url(cover_id);
        self.thumbnails.get_or_fetch(&url, || {
            thumbnail_of(self.fetch_image_capped(&url, MAX_THUMBNAIL_BYTES)?)
        })
    }

    pub fn fetch_image(&self, url: &str) -> Result<Option<(Vec<u8>, String)>> {
        self.fetch_image_capped(url, MAX_BODY_BYTES)
    }

    pub(crate) fn fetch_image_capped(
        &self,
        url: &str,
        max: u64,
    ) -> Result<Option<(Vec<u8>, String)>> {
        if !url.starts_with("https://") {
            return Err(Error::Invalid(format!("not an https url: {url}")));
        }
        image_body(self.get(url).send()?, url, max)
    }

    fn work_json(&self, key: &str) -> Result<Option<Value>> {
        if !is_work_key(key) {
            return Ok(None);
        }
        self.json(self.get(&format!("{BASE_URL}{key}.json")))
    }

    fn editions_json(&self, work_key: &str) -> Result<Option<Value>> {
        if !work_key.starts_with("/works/") || !is_work_key(work_key) {
            return Ok(None);
        }
        let url = format!("{BASE_URL}{work_key}/editions.json");
        self.json(self.get(&url).query(&[("limit", MAX_EDITIONS)]))
    }

    fn json(&self, request: RequestBuilder) -> Result<Option<Value>> {
        let resp = request.send()?;
        if !resp.status().is_success() {
            return Ok(None);
        }
        Ok(Some(read_json(resp, SOURCE)?))
    }
}

impl Source for OpenLibrary {
    fn search(&self, query: &Query) -> Result<Vec<NewBook>> {
        self.search_query(query, 12)
    }

    fn first(&self, query: &Query) -> Result<Option<NewBook>> {
        Ok(self.search_query(query, 1)?.into_iter().next())
    }

    fn find_by_id(&self, book: &Book) -> Result<Option<NewBook>> {
        self.find_by_key(&book.external_id, book.isbn.as_deref())
    }

    fn details(&self, mut picked: NewBook) -> NewBook {
        if picked.description.is_none() {
            picked.description = self
                .description_for(&picked.external_id)
                .unwrap_or_else(|e| {
                    log::warn!("description fetch failed: {e}");
                    None
                });
        }
        if picked.cover_url.is_none() && picked.edition_key.is_some() {
            let found = self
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
                picked.cover_url = Some(cover_url(id));
                picked.thumbnail_url = picked.cover_url.clone();
            }
        }
        picked
    }

    fn refresh(&self, book: &Book) -> Result<Option<BookUpdate>> {
        self.refresh_work(book)
    }

    fn owns_image(&self, url: &str) -> bool {
        reqwest::Url::parse(url).is_ok_and(|u| {
            u.scheme() == "https"
                && u.port().is_none()
                && u.username().is_empty()
                && u.password().is_none()
                && u.host_str() == Some("covers.openlibrary.org")
        })
    }

    fn fetch_image_capped(&self, url: &str, max: u64) -> Result<Option<(Vec<u8>, String)>> {
        OpenLibrary::fetch_image_capped(self, url, max)
    }
}

pub(crate) fn image_body(resp: Response, url: &str, max: u64) -> Result<Option<(Vec<u8>, String)>> {
    if !resp.status().is_success() {
        return Ok(None);
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let mime = content_type.split(';').next().unwrap_or("").trim();
    if !matches!(
        mime,
        "image/jpeg" | "image/png" | "image/gif" | "image/webp"
    ) {
        return Err(Error::Invalid(format!(
            "not an image ({content_type:?}): {url}"
        )));
    }
    Ok(Some((read_capped(resp, max)?, content_type)))
}

pub(crate) fn thumbnail_of(found: Option<(Vec<u8>, String)>) -> Result<Option<Vec<u8>>> {
    match found {
        Some((bytes, _)) => {
            covers::check_size(&bytes, MAX_THUMBNAIL_PIXELS)?;
            Ok(Some(bytes))
        }
        None => Ok(None),
    }
}

fn is_open_library_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.host_str()
            .is_some_and(|h| h == "openlibrary.org" || h.ends_with(".openlibrary.org"))
    })
}

fn is_work_key(key: &str) -> bool {
    let id = key
        .strip_prefix("/works/")
        .or_else(|| key.strip_prefix("/books/"));
    id.is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn is_edition_key(key: &str) -> bool {
    key.len() <= 64 && key.starts_with("/books/") && is_work_key(key)
}

pub(crate) fn read_capped(resp: Response, max: u64) -> Result<Vec<u8>> {
    if resp.content_length().is_some_and(|n| n > max) {
        return Err(Error::Invalid("response too large".into()));
    }
    let mut body = Vec::new();
    resp.take(max + 1).read_to_end(&mut body)?;
    if body.len() as u64 > max {
        return Err(Error::Invalid("response too large".into()));
    }
    Ok(body)
}

pub(crate) fn read_json(resp: Response, source: &str) -> Result<Value> {
    serde_json::from_slice(&read_capped(resp, MAX_BODY_BYTES)?)
        .map_err(|e| Error::Invalid(format!("bad response from {source}: {e}")))
}

pub(crate) fn str_field(j: &Value, key: &str) -> Option<String> {
    j[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| clip(s, MAX_FIELD_CHARS))
}

pub(crate) const MAX_FIELD_CHARS: usize = crate::edits::MAX_FIELD_CHARS;
pub(crate) const MAX_DESCRIPTION_CHARS: usize = crate::edits::MAX_DESCRIPTION_CHARS;

pub(crate) fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", &s[..cut]),
        None => s.to_owned(),
    }
}

pub(crate) fn parse_search(json: &Value) -> Vec<NewBook> {
    let docs = json["docs"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    docs.iter()
        .filter(|d| d["key"].as_str().is_some_and(is_work_key))
        .map(parse_doc)
        .collect()
}

fn description_of(j: &Value) -> Option<String> {
    match &j["description"] {
        Value::String(s) => Some(clip(s, MAX_DESCRIPTION_CHARS)),
        Value::Object(o) => o
            .get("value")
            .and_then(|v| v.as_str())
            .map(|s| clip(s, MAX_DESCRIPTION_CHARS)),
        _ => None,
    }
    .filter(|s| !s.trim().is_empty())
}

fn parse_doc(doc: &Value) -> NewBook {
    let edition = doc["editions"]["docs"].get(0).filter(|e| e.is_object());
    let either = |field: fn(&Value, &str) -> Option<String>, key: &str| {
        edition
            .and_then(|e| field(e, key))
            .or_else(|| field(doc, key))
    };
    let cover_id = cover_of(doc, edition);

    NewBook {
        provider: Provider::OpenLibrary,
        external_id: doc["key"].as_str().unwrap_or_default().to_owned(),
        title: either(str_field, "title").unwrap_or_else(|| "Untitled".into()),
        subtitle: either(str_field, "subtitle"),
        author: join_strs(doc, "author_name"),
        isbn: either(first_str, "isbn"),
        publisher: either(first_str, "publisher"),
        description: None,
        published_date: doc["first_publish_year"].as_i64().map(|y| y.to_string()),
        page_count: doc["number_of_pages_median"].as_i64(),
        cover_url: cover_id.map(cover_url),
        thumbnail_url: cover_id.map(cover_url),
        cover_id,
        edition_key: edition
            .and_then(|e| e["key"].as_str())
            .filter(|k| is_edition_key(k))
            .map(str::to_owned),
        open_library_ids: vec![],
        description_from: None,
    }
}

fn refreshed(book: &Book, work: &Value, editions: Option<&Value>) -> BookUpdate {
    let mut update = BookUpdate {
        description: description_of(work),
        published_date: str_field(work, "first_publish_date"),
        ..BookUpdate::default()
    };
    let Some(editions) = editions else {
        return update;
    };
    let same = || same_book(editions, &book.title, book.subtitle.as_deref());
    if let Some(isbn) = book.isbn.as_deref() {
        if let Some(ed) = same().find(|ed| has_isbn(ed, isbn)) {
            update.page_count = ed["number_of_pages"].as_i64().filter(|&n| n > 0);
            update.publisher = first_str(ed, "publishers");
        }
    }
    if book.cover_url.is_none() {
        update.cover_url = same().find_map(edition_cover_id).map(cover_url);
    }
    update
}

fn cover_of(doc: &Value, edition: Option<&Value>) -> Option<i64> {
    let work_cover = positive(&doc["cover_i"]);
    let Some(edition) = edition else {
        return work_cover;
    };
    let bare = |key: &str| key.strip_prefix("/books/").unwrap_or(key).to_owned();
    let is_cover_edition = match (edition["key"].as_str(), doc["cover_edition_key"].as_str()) {
        (Some(matched), Some(cover)) => bare(matched) == bare(cover),
        _ => false,
    };
    positive(&edition["cover_i"]).or(work_cover.filter(|_| is_cover_edition))
}

pub fn cover_url(id: i64) -> String {
    format!("https://covers.openlibrary.org/b/id/{id}-M.jpg?default=false")
}

fn positive(v: &Value) -> Option<i64> {
    v.as_i64().filter(|&id| id > 0)
}

fn same_book<'a>(
    editions: &'a Value,
    title: &str,
    subtitle: Option<&str>,
) -> impl Iterator<Item = &'a Value> {
    let fold = |s: Option<&str>| -> String {
        clip(s.unwrap_or_default(), MAX_FIELD_CHARS)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let wanted = (fold(Some(title)), fold(subtitle));
    editions["entries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(move |ed| (fold(ed["title"].as_str()), fold(ed["subtitle"].as_str())) == wanted)
}

fn edition_cover_id(edition: &Value) -> Option<i64> {
    edition["covers"].as_array()?.iter().find_map(positive)
}

fn has_isbn(edition: &Value, isbn: &str) -> bool {
    ["isbn_13", "isbn_10"].iter().any(|key| {
        edition[key]
            .as_array()
            .is_some_and(|all| all.iter().any(|v| v.as_str() == Some(isbn)))
    })
}

pub(crate) fn join_strs(j: &Value, key: &str) -> Option<String> {
    let parts: Vec<&str> = j[key]
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    (!parts.is_empty()).then(|| clip(&parts.join(", "), MAX_FIELD_CHARS))
}

fn first_str(j: &Value, key: &str) -> Option<String> {
    j[key]
        .as_array()?
        .first()?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| clip(s, MAX_FIELD_CHARS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_keys_are_fetched() {
        assert!(is_work_key("/works/OL45804W"));
        assert!(is_work_key("/books/OL7353617M"));
        assert!(!is_work_key(""));
        assert!(!is_work_key("/works/"));
        assert!(!is_work_key("@evil.example/x"));
        assert!(!is_work_key("/works/OL1W/../../x"));
        assert!(!is_work_key("/works/OL1W?x=1"));
        assert!(!is_work_key("/authors/OL1A"));
    }

    #[test]
    fn long_text_is_clipped_on_a_character_boundary() {
        assert_eq!(clip("Dune", 10), "Dune");
        assert_eq!(clip("Éowyn's tale", 5), "Éowyn…");
    }

    #[test]
    fn every_field_of_a_search_result_is_clipped() {
        let authors: Vec<Value> = (0..300).map(|i| format!("Author {i}").into()).collect();
        let doc = serde_json::json!({
            "key": "/works/OL1W",
            "title": "x".repeat(2000),
            "subtitle": "y".repeat(2000),
            "author_name": authors,
            "isbn": ["9".repeat(100_000)],
            "publisher": ["p".repeat(100_000), "second"],
        });
        let book = parse_doc(&doc);
        let len = |s: &Option<String>| s.as_deref().map_or(0, |s| s.chars().count());
        assert_eq!(book.title.chars().count(), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.subtitle), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.author), MAX_FIELD_CHARS + 1);
        assert!(book
            .author
            .as_deref()
            .unwrap()
            .starts_with("Author 0, Author 1, "));
        assert_eq!(len(&book.isbn), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.publisher), MAX_FIELD_CHARS + 1);
        let doc = serde_json::json!({
            "key": "/works/OL1W",
            "title": "Dune",
            "author_name": ["Frank Herbert"],
            "isbn": ["9780441013593"],
            "publisher": ["Chilton Books"],
        });
        let book = parse_doc(&doc);
        assert_eq!(book.author.as_deref(), Some("Frank Herbert"));
        assert_eq!(book.isbn.as_deref(), Some("9780441013593"));
        assert_eq!(book.publisher.as_deref(), Some("Chilton Books"));
    }

    #[test]
    fn every_field_of_a_matched_edition_is_clipped() {
        let doc = serde_json::json!({
            "key": "/works/OL1W",
            "title": "Dune",
            "editions": { "docs": [{
                "key": format!("/books/OL{}M", "1".repeat(5000)),
                "title": "x".repeat(2000),
                "subtitle": "y".repeat(2000),
                "isbn": ["9".repeat(100_000)],
                "publisher": ["p".repeat(100_000)],
            }]},
        });
        let book = parse_doc(&doc);
        let len = |s: &Option<String>| s.as_deref().map_or(0, |s| s.chars().count());
        assert_eq!(book.title.chars().count(), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.subtitle), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.isbn), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.publisher), MAX_FIELD_CHARS + 1);
        assert_eq!(book.edition_key, None);
    }

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn a_search_result_is_the_edition_that_matched() {
        let json = fixture("halo-search.json");
        let docs = json["docs"].as_array().unwrap();
        let halo = parse_doc(&docs[0]);
        assert_eq!(
            halo.external_id, "/works/OL21163022W",
            "the work stays the key"
        );
        assert_eq!(halo.edition_key.as_deref(), Some("/books/OL48159580M"));
        assert_eq!(halo.title, "Halo");
        assert_eq!(halo.subtitle.as_deref(), Some("New Blood"));
        assert_eq!(halo.isbn.as_deref(), Some("9781785650635"));
        assert_eq!(halo.publisher.as_deref(), Some("Titan Books Limited"));
        assert_eq!(halo.author.as_deref(), Some("Matt Forbeck"));
        assert_eq!(halo.published_date.as_deref(), Some("2015"));
        assert_eq!(
            halo.page_count,
            Some(352),
            "editions have no pages in search"
        );
        assert_eq!(halo.cover_id, None);
        assert_eq!(halo.cover_url, None);

        let machines = parse_doc(&docs[2]);
        assert_eq!(machines.cover_id, Some(14532481));
        assert_eq!(
            machines.cover_url.as_deref(),
            Some("https://covers.openlibrary.org/b/id/14532481-M.jpg?default=false")
        );
        assert!(machines.subtitle.unwrap().starts_with("how to get ahead"));
        assert_eq!(parse_doc(&docs[1]).cover_id, None);
    }

    #[test]
    fn the_works_cover_is_used_only_when_nothing_contradicts_it() {
        let doc = |editions: Value| {
            let mut doc = serde_json::json!({
                "key": "/works/OL1W",
                "title": "Halo",
                "cover_i": 10329162,
                "cover_edition_key": "OL28650849M",
            });
            if !editions.is_null() {
                doc["editions"] = serde_json::json!({ "docs": [editions] });
            }
            parse_doc(&doc).cover_id
        };
        assert_eq!(doc(Value::Null), Some(10329162));
        assert_eq!(
            doc(serde_json::json!({"key": "/books/OL28650849M"})),
            Some(10329162)
        );
        assert_eq!(doc(serde_json::json!({"key": "/books/OL48159580M"})), None);
        assert_eq!(doc(serde_json::json!({"title": "Halo"})), None);
        let own = serde_json::json!({"key": "/books/OL32049972M", "cover_i": 10716003});
        assert_eq!(doc(own), Some(10716003));
        let removed = serde_json::json!({"key": "/books/OL28650849M", "cover_i": -1});
        assert_eq!(doc(removed), Some(10329162));
        let doc = serde_json::json!({"key": "/works/OL1W", "title": "x", "cover_i": -1});
        assert_eq!(parse_doc(&doc).cover_id, None);
    }

    #[test]
    fn a_missing_cover_comes_from_an_edition_with_the_same_title() {
        let editions = fixture("halo-editions.json");
        let cover = |title: &str, subtitle: Option<&str>| {
            same_book(&editions, title, subtitle).find_map(edition_cover_id)
        };
        assert_eq!(cover("Halo", Some("New Blood")), Some(10716003));
        assert_eq!(cover("HALO ", Some(" new  blood")), Some(10716003));
        assert_eq!(cover("Halo", Some("Bad Blood")), Some(10329162));
        assert_eq!(cover("Halo", Some("Legacy of Onyx")), None, "none has one");
        assert_eq!(cover("Halo", None), None, "every Halo here has a subtitle");
        assert_eq!(cover("Halo", Some("New")), None);
        assert_eq!(same_book(&Value::Null, "Halo", None).count(), 0);
    }

    fn saved(title: &str, subtitle: Option<&str>, isbn: Option<&str>) -> Book {
        Book {
            id: "b".into(),
            title: title.into(),
            subtitle: subtitle.map(str::to_owned),
            author: None,
            isbn: isbn.map(str::to_owned),
            publisher: None,
            description: None,
            published_date: None,
            page_count: None,
            cover_url: None,
            cover_path: None,
            provider: 0,
            external_id: "/works/OL21163022W".into(),
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            edited: Default::default(),
            edited_at: None,
            edited_by: None,
            description_from: None,
        }
    }

    #[test]
    fn a_refresh_keeps_to_the_saved_edition() {
        let work = serde_json::json!({
            "title": "Halo",
            "subtitle": "Bad Blood",
            "first_publish_date": "2015",
            "description": {"type": "/type/text", "value": "Spartans."},
        });
        let editions = fixture("halo-editions.json");
        let book = saved("Halo", Some("New Blood"), Some("9781476796703"));
        let update = refreshed(&book, &work, Some(&editions));
        assert_eq!(update.title, None);
        assert_eq!(update.subtitle, None);
        assert_eq!(update.description.as_deref(), Some("Spartans."));
        assert_eq!(update.published_date.as_deref(), Some("2015"));
        assert_eq!(update.page_count, Some(200));
        assert_eq!(
            update.publisher.as_deref(),
            Some("Simon & Schuster, Limited")
        );
        assert_eq!(update.cover_url, Some(cover_url(10716003)));

        let old = Book {
            cover_url: Some(cover_url(10329162)),
            ..saved("Halo", None, Some("1501132628"))
        };
        let update = refreshed(&old, &work, Some(&editions));
        assert_eq!(
            (update.page_count, update.publisher, update.cover_url),
            (None, None, None)
        );
        assert!(update.description.is_some());
        assert!(refreshed(&book, &work, None).cover_url.is_none());
    }

    #[test]
    fn edition_lookups_need_a_work_key() {
        let ol = OpenLibrary::new().unwrap();
        for key in ["/books/OL1M", "", "/works/OL1W/../x", "@evil.example/x"] {
            assert_eq!(ol.edition_cover(key, "Dune", None).unwrap(), None, "{key}");
        }
    }

    #[test]
    fn thumbnails_are_kept_for_every_clone() {
        let ol = OpenLibrary::new().unwrap();
        assert!(ol.search_thumbnail(0).is_err());
        assert!(ol.search_thumbnail(-1).is_err());
        ol.thumbnails.keep(&cover_url(7), Some(vec![1, 2, 3]));
        ol.thumbnails.keep(&cover_url(8), None);
        let other = ol.with_contact(Some("me@example.com"));
        assert_eq!(other.search_thumbnail(7).unwrap(), Some(vec![1, 2, 3]));
        assert_eq!(other.search_thumbnail(8).unwrap(), None);
    }

    #[test]
    fn contact_goes_in_the_user_agent() {
        let ol = OpenLibrary::new().unwrap();
        assert_eq!(ol.user_agent, APP_AGENT);
        let with = ol.with_contact(Some("me@example.com"));
        assert_eq!(
            with.user_agent,
            format!("{APP_AGENT} (contact: me@example.com)").as_str()
        );
        assert_eq!(ol.with_contact(Some("a@b.c\r\nX: y")).user_agent, APP_AGENT);
    }

    #[test]
    fn the_contact_goes_to_open_library_alone() {
        let ol = OpenLibrary::new()
            .unwrap()
            .with_contact(Some("me@example.com"));
        let agent = |url: &str| {
            let request = ol.get(url).build().unwrap();
            request.headers()[USER_AGENT].to_str().unwrap().to_owned()
        };
        let with = format!("{APP_AGENT} (contact: me@example.com)");
        assert_eq!(agent("https://openlibrary.org/search.json"), with);
        assert_eq!(agent("https://covers.openlibrary.org/b/id/1-M.jpg"), with);
        for elsewhere in [
            "https://inventaire.io/api/search",
            "https://www.loc.gov/books/",
            "https://openlibrary.org.evil.example/x",
            "https://archive.org/x.jpg",
        ] {
            assert_eq!(agent(elsewhere), APP_AGENT, "{elsewhere}");
        }
    }
}
