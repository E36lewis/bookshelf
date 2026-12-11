use std::collections::{HashMap, HashSet};
use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder};
use reqwest::{redirect, StatusCode, Url};
use serde_json::Value;

use crate::edits::{plain_isbn, MAX_PAGES};
use crate::models::{Book, NewBook, Provider};
use crate::openlibrary::{
    clip, image_body, read_json, APP_AGENT, MAX_DESCRIPTION_CHARS, MAX_FIELD_CHARS, MAX_REDIRECTS,
};
use crate::sources::{Query, SearchBy, Source};
use crate::{Error, Result};

const SOURCE: &str = "Inventaire";
const HOST: &str = "inventaire.io";
const SEARCH: &str = "https://inventaire.io/api/search";
const ENTITIES: &str = "https://inventaire.io/api/entities/by-uris";
const EXTRACT: &str = "https://inventaire.io/api/data/wp-extract";
const IMAGES: &str = "https://inventaire.io/img/entities/";

const ATTRIBUTES: &str = "info|labels|descriptions|claims|image|sitelinks";
const LANG: &str = "en";
const SEARCH_LIMIT: &str = "10";
const MAX_URIS: usize = 50;
const MAX_AUTHORS: usize = 5;
const MAX_OL_IDS: usize = 10;
const COVER_SIZE: &str = "600x900";
const THUMBNAIL_SIZE: &str = "128x192";

const TITLE: &str = "wdt:P1476";
const SUBTITLE: &str = "wdt:P1680";
const AUTHOR: &str = "wdt:P50";
const PUBLISHER: &str = "wdt:P123";
const DATE: &str = "wdt:P577";
const PAGES: &str = "wdt:P1104";
const ISBN_13: &str = "wdt:P212";
const ISBN_10: &str = "wdt:P957";
const WORK: &str = "wdt:P629";
const OPEN_LIBRARY_ID: &str = "wdt:P648";

#[derive(Clone)]
pub struct Inventaire {
    client: Client,
}

impl Inventaire {
    pub fn new() -> Result<Self> {
        let policy = redirect::Policy::custom(|attempt| {
            let ours = attempt.url().scheme() == "https" && attempt.url().host_str() == Some(HOST);
            if !ours {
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
            .referer(false)
            .user_agent(APP_AGENT)
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self { client })
    }

    pub fn search(&self, query: &str) -> Result<Vec<NewBook>> {
        self.search_query(&Query::anything(query))
    }

    pub fn search_query(&self, query: &Query) -> Result<Vec<NewBook>> {
        if let Some(isbn) = query.isbn() {
            return Ok(self.find_by_isbn(&isbn)?.into_iter().collect());
        }
        if query.by == SearchBy::Isbn {
            return Ok(vec![]);
        }
        let words = query.words();
        if words.is_empty() {
            return Ok(vec![]);
        }
        let mut text = query.text.clone();
        if let Some(author) = &query.author {
            text.push(' ');
            text.push_str(author);
        }
        let request = self.client.get(SEARCH).query(&[
            ("types", "work"),
            ("search", text.as_str()),
            ("limit", SEARCH_LIMIT),
            ("lang", LANG),
        ]);
        let json = self.json(request)?.unwrap_or_default();
        let hits = search_hits(&json, &words);
        let (books, _) = self.lookup(&hits)?;
        Ok(books
            .into_iter()
            .filter(|b| is_relevant(&words, b))
            .collect())
    }

    pub fn find_by_isbn(&self, isbn: &str) -> Result<Option<NewBook>> {
        let Some(isbn) = plain_isbn(isbn) else {
            return Ok(None);
        };
        let (books, _) = self.lookup(&[format!("isbn:{isbn}")])?;
        Ok(books.into_iter().next())
    }

    pub fn find_by_id(&self, uri: &str) -> Result<Option<NewBook>> {
        if !is_entity_uri(uri) {
            return Ok(None);
        }
        let (books, found) = self.lookup(&[uri.to_owned()])?;
        let Some(mut book) = books.into_iter().next() else {
            return Ok(None);
        };
        book.description = self.extract(&found, uri)?;
        Ok(Some(book))
    }

    pub fn description_for(&self, uri: &str) -> Result<Option<String>> {
        if !is_entity_uri(uri) {
            return Ok(None);
        }
        let mut found = Entities::default();
        self.entities(&[uri.to_owned()], ATTRIBUTES, &mut found)?;
        let work = found.get(uri).and_then(|e| first_uri(e, WORK));
        if let Some(work) = work {
            self.entities(&[work.to_owned()], ATTRIBUTES, &mut found)?;
        }
        self.extract(&found, uri)
    }

    pub(crate) fn fetch_image_capped(
        &self,
        url: &str,
        max: u64,
    ) -> Result<Option<(Vec<u8>, String)>> {
        if !is_image_url(url) {
            return Err(Error::Invalid(format!("not an Inventaire image: {url}")));
        }
        image_body(self.client.get(url).send()?, url, max)
    }

    fn lookup(&self, uris: &[String]) -> Result<(Vec<NewBook>, Entities)> {
        let mut found = Entities::default();
        self.entities(uris, ATTRIBUTES, &mut found)?;
        let given = || uris.iter().filter_map(|u| found.get(u));
        let linked: Vec<String> = given()
            .flat_map(|e| [first_uri(e, WORK), first_uri(e, PUBLISHER)])
            .flatten()
            .map(str::to_owned)
            .collect();
        self.entities(&linked, ATTRIBUTES, &mut found)?;
        let authors: Vec<String> = uris.iter().flat_map(|u| author_uris(&found, u)).collect();
        self.entities(&authors, "labels", &mut found)?;
        let books = uris.iter().filter_map(|u| book_of(&found, u)).collect();
        Ok((books, found))
    }

    fn entities(&self, uris: &[String], attributes: &str, found: &mut Entities) -> Result<()> {
        let mut wanted: Vec<&str> = vec![];
        for uri in uris {
            if is_entity_uri(uri) && found.get(uri).is_none() && !wanted.contains(&uri.as_str()) {
                wanted.push(uri);
            }
        }
        wanted.truncate(MAX_URIS);
        if wanted.is_empty() {
            return Ok(());
        }
        let request = self.client.get(ENTITIES).query(&[
            ("uris", wanted.join("|").as_str()),
            ("attributes", attributes),
            ("lang", LANG),
        ]);
        if let Some(json) = self.json(request)? {
            found.add(&json);
        }
        Ok(())
    }

    fn extract(&self, found: &Entities, uri: &str) -> Result<Option<String>> {
        let Some(title) = wikipedia_title(found, uri) else {
            return Ok(None);
        };
        let request = self
            .client
            .get(EXTRACT)
            .query(&[("lang", LANG), ("title", title.as_str())]);
        Ok(self.json(request)?.as_ref().and_then(parse_extract))
    }

    fn json(&self, request: RequestBuilder) -> Result<Option<Value>> {
        let resp = request.send()?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(read_json(resp.error_for_status()?, SOURCE)?))
    }
}

impl Source for Inventaire {
    fn search(&self, query: &Query) -> Result<Vec<NewBook>> {
        self.search_query(query)
    }

    fn find_by_id(&self, book: &Book) -> Result<Option<NewBook>> {
        self.find_by_id(&book.external_id)
    }

    fn details(&self, mut picked: NewBook) -> NewBook {
        if picked.description.is_none() {
            picked.description = self
                .description_for(&picked.external_id)
                .unwrap_or_else(|e| {
                    log::warn!("Inventaire description fetch failed: {e}");
                    None
                });
        }
        picked
    }

    fn owns_image(&self, url: &str) -> bool {
        is_image_url(url)
    }

    fn fetch_image_capped(&self, url: &str, max: u64) -> Result<Option<(Vec<u8>, String)>> {
        Inventaire::fetch_image_capped(self, url, max)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Entities {
    by_uri: HashMap<String, Value>,
    redirects: HashMap<String, String>,
}

impl Entities {
    pub(crate) fn add(&mut self, json: &Value) {
        if let Some(entities) = json["entities"].as_object() {
            for (uri, e) in entities {
                if is_entity_uri(uri) && e.is_object() {
                    self.by_uri.insert(uri.clone(), e.clone());
                }
            }
        }
        if let Some(redirects) = json["redirects"].as_object() {
            for (from, to) in redirects {
                if let Some(to) = to.as_str().filter(|to| is_entity_uri(to)) {
                    self.redirects.insert(from.clone(), to.to_owned());
                }
            }
        }
    }

    fn resolve<'a>(&'a self, uri: &'a str) -> &'a str {
        self.redirects.get(uri).map_or(uri, String::as_str)
    }

    fn get(&self, uri: &str) -> Option<&Value> {
        self.by_uri.get(self.resolve(uri))
    }
}

pub(crate) fn search_hits(json: &Value, words: &[String]) -> Vec<String> {
    let results = json["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    results
        .iter()
        .filter(|r| r["type"].as_str().is_none_or(|t| t == "work"))
        .filter(|r| {
            let text = format!(
                "{} {}",
                r["label"].as_str().unwrap_or_default(),
                r["description"].as_str().unwrap_or_default()
            );
            let have = words_of(&text);
            words.iter().any(|w| have.contains(w))
        })
        .filter_map(|r| r["uri"].as_str().filter(|u| is_entity_uri(u)))
        .map(str::to_owned)
        .collect()
}

pub(crate) fn book_of(found: &Entities, uri: &str) -> Option<NewBook> {
    let e = found.get(uri)?;
    let id = found.resolve(uri).to_owned();
    let edition = match e["type"].as_str()? {
        "edition" => true,
        "work" => false,
        _ => return None,
    };
    let work = if edition {
        first_uri(e, WORK).and_then(|w| found.get(w))
    } else {
        None
    };
    let title = if edition {
        first_str(e, TITLE).or_else(|| label_of(e))
    } else {
        label_of(e).or_else(|| first_str(e, TITLE))
    }?;
    let authors: Vec<String> = author_uris(found, uri)
        .iter()
        .filter_map(|a| found.get(a).and_then(label_of))
        .collect();
    let image = image_hash(e).or_else(|| work.and_then(image_hash));
    let mut open_library_ids: Vec<String> = vec![];
    for id in [Some(e), work]
        .into_iter()
        .flatten()
        .flat_map(|e| strs(e, OPEN_LIBRARY_ID))
    {
        if is_open_library_id(id) && !open_library_ids.iter().any(|k| k == id) {
            open_library_ids.push(id.to_owned());
        }
    }
    open_library_ids.truncate(MAX_OL_IDS);
    Some(NewBook {
        provider: Provider::Inventaire,
        external_id: id,
        title,
        subtitle: first_str(e, SUBTITLE),
        author: (!authors.is_empty()).then(|| clip(&authors.join(", "), MAX_FIELD_CHARS)),
        isbn: strs(e, ISBN_13)
            .chain(strs(e, ISBN_10))
            .find_map(plain_isbn),
        publisher: first_uri(e, PUBLISHER)
            .and_then(|p| found.get(p))
            .and_then(label_of),
        description: None,
        published_date: strs(e, DATE).next().and_then(year_of),
        page_count: e["claims"][PAGES]
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_i64)
            .filter(|n| (1..=MAX_PAGES).contains(n)),
        cover_url: image.map(|h| format!("{IMAGES}{COVER_SIZE}/{h}")),
        thumbnail_url: image.map(|h| format!("{IMAGES}{THUMBNAIL_SIZE}/{h}")),
        cover_id: None,
        edition_key: None,
        open_library_ids,
        description_from: None,
    })
}

fn author_uris(found: &Entities, uri: &str) -> Vec<String> {
    let Some(e) = found.get(uri) else {
        return vec![];
    };
    let own = |e: &Value| -> Vec<String> {
        strs(e, AUTHOR)
            .filter(|a| is_entity_uri(a))
            .take(MAX_AUTHORS)
            .map(str::to_owned)
            .collect()
    };
    let authors = own(e);
    if !authors.is_empty() {
        return authors;
    }
    first_uri(e, WORK)
        .and_then(|w| found.get(w))
        .map(own)
        .unwrap_or_default()
}

fn wikipedia_title(found: &Entities, uri: &str) -> Option<String> {
    let e = found.get(uri)?;
    let work = first_uri(e, WORK).and_then(|w| found.get(w)).unwrap_or(e);
    work["sitelinks"]["enwiki"]["title"]
        .as_str()
        .filter(|t| !t.is_empty() && t.chars().count() <= 250)
        .filter(|t| !t.chars().any(char::is_control))
        .map(str::to_owned)
}

pub(crate) fn parse_extract(json: &Value) -> Option<String> {
    let text = json["extract"].as_str()?;
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        out.push_str(line);
        blank = 0;
    }
    (!out.is_empty()).then(|| clip(&out, MAX_DESCRIPTION_CHARS))
}

fn label_of(e: &Value) -> Option<String> {
    let labels = e["labels"].as_object()?;
    let original = e["originalLang"].as_str().unwrap_or_default();
    [LANG, "fromclaims", original]
        .iter()
        .find_map(|l| labels.get(*l).and_then(Value::as_str))
        .or_else(|| labels.values().find_map(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| clip(s, MAX_FIELD_CHARS))
}

fn strs<'a>(e: &'a Value, property: &str) -> impl Iterator<Item = &'a str> {
    e["claims"][property]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str)
}

fn first_str(e: &Value, property: &str) -> Option<String> {
    strs(e, property)
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(|s| clip(s, MAX_FIELD_CHARS))
}

fn first_uri<'a>(e: &'a Value, property: &str) -> Option<&'a str> {
    strs(e, property).next().filter(|u| is_entity_uri(u))
}

fn image_hash(e: &Value) -> Option<&str> {
    e["image"]["url"]
        .as_str()?
        .strip_prefix("/img/entities/")
        .filter(|h| is_image_hash(h))
}

fn is_image_hash(h: &str) -> bool {
    h.len() == 40 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn is_entity_uri(uri: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some(n) = uri.strip_prefix("wd:Q") {
        digits(n) && n.len() <= 12
    } else if let Some(id) = uri.strip_prefix("inv:") {
        id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    } else if let Some(isbn) = uri.strip_prefix("isbn:") {
        plain_isbn(isbn).as_deref() == Some(isbn)
    } else {
        false
    }
}

fn is_open_library_id(id: &str) -> bool {
    id.strip_prefix("OL")
        .and_then(|rest| rest.strip_suffix(['W', 'M']))
        .is_some_and(|n| !n.is_empty() && n.len() <= 12 && n.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn is_image_url(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else {
        return false;
    };
    let plain = u.scheme() == "https"
        && u.host_str() == Some(HOST)
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && u.query().is_none()
        && u.fragment().is_none();
    let path: Vec<&str> = u.path().split('/').collect();
    let path_ok = match path.as_slice() {
        ["", "img", "entities", hash] => is_image_hash(hash),
        ["", "img", "entities", size, hash] => is_size(size) && is_image_hash(hash),
        _ => false,
    };
    plain && path_ok
}

fn is_size(s: &str) -> bool {
    let number = |n: &str| (1..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit());
    s.split_once('x')
        .is_some_and(|(w, h)| number(w) && number(h))
}

fn year_of(date: &str) -> Option<String> {
    let date = date.trim();
    let year = date
        .get(..4)
        .filter(|y| y.bytes().all(|b| b.is_ascii_digit()));
    match year {
        Some(y) => Some(y.to_owned()),
        None => (!date.is_empty()).then(|| clip(date, MAX_FIELD_CHARS)),
    }
}

const LITTLE_WORDS: [&str; 10] = ["a", "an", "and", "the", "of", "by", "to", "in", "on", "for"];

pub(crate) fn search_words(query: &str) -> Vec<String> {
    let mut words: Vec<String> = vec![];
    for word in words_in(query) {
        let initial = word.chars().count() == 1 && !word.bytes().all(|b| b.is_ascii_digit());
        if !initial && !LITTLE_WORDS.contains(&word.as_str()) && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

fn words_of(text: &str) -> HashSet<String> {
    words_in(text).collect()
}

fn words_in(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            w.chars()
                .flat_map(char::to_lowercase)
                .map(unaccented)
                .collect()
        })
}

fn unaccented(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
        'ł' | 'ľ' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'š' | 'ş' => 's',
        'ť' | 'ţ' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        _ => c,
    }
}

pub(crate) fn is_relevant(words: &[String], book: &NewBook) -> bool {
    let Some(author) = book.author.as_deref() else {
        return false;
    };
    let text = format!(
        "{} {} {author}",
        book.title,
        book.subtitle.as_deref().unwrap_or_default()
    );
    let have = words_of(&text);
    words.iter().enumerate().all(|(i, w)| {
        have.contains(w)
            || (i + 1 == words.len()
                && w.chars().count() >= 3
                && have.iter().any(|h| h.starts_with(w.as_str())))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn entities(names: &[&str]) -> Entities {
        let mut found = Entities::default();
        for name in names {
            found.add(&fixture(name));
        }
        found
    }

    #[test]
    fn a_loose_search_finds_nothing_unrelated() {
        let words = search_words("Halo: New Blood");
        assert_eq!(words, ["halo", "new", "blood"]);
        let json = fixture("inventaire-search-halo.json");
        let hits = search_hits(&json, &words);
        assert!(hits.contains(&"wd:Q191949".to_owned()), "Brave New World");
        let harry = NewBook {
            title: "Harry Potter and the Half-Blood Prince".into(),
            author: Some("J. K. Rowling".into()),
            ..NewBook::default()
        };
        let brave = NewBook {
            title: "Brave New World".into(),
            author: Some("Aldous Huxley".into()),
            ..NewBook::default()
        };
        assert!(!is_relevant(&words, &harry));
        assert!(!is_relevant(&words, &brave));
    }

    #[test]
    fn a_search_keeps_what_holds_every_word() {
        let found = entities(&["inventaire-works-dune.json", "inventaire-labels.json"]);
        let kept = |query: &str| -> Vec<NewBook> {
            let words = search_words(query);
            search_hits(&fixture("inventaire-search-dune.json"), &words)
                .iter()
                .filter_map(|u| book_of(&found, u))
                .filter(|b| is_relevant(&words, b))
                .collect()
        };
        let books = kept("dune frank herbert");
        let titles: Vec<&str> = books.iter().map(|b| b.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Dune",
                "Dune Messiah",
                "Children of Dune",
                "Chapterhouse: Dune",
                "Heretics of Dune",
                "God Emperor of Dune",
                "The Road to Dune",
                "Dreamer of Dune",
                "Dune",
                "Dune : Frank Herbert",
            ]
        );
        let messiah = kept("Dune Messiah");
        assert_eq!(messiah.len(), 1);
        assert_eq!(messiah[0].external_id, "wd:Q437383");
        assert!(kept("dune frank herbert dragons").is_empty());
        let dune = &books[0];
        assert_eq!(dune.provider, Provider::Inventaire);
        assert_eq!(dune.external_id, "wd:Q190192");
        assert_eq!(dune.author.as_deref(), Some("Frank Herbert"));
        assert_eq!(dune.published_date.as_deref(), Some("1965"));
        assert_eq!(dune.isbn, None, "a work has no ISBN");
        assert_eq!(
            dune.cover_url.as_deref(),
            Some("https://inventaire.io/img/entities/600x900/a936e0978d400fb13e0c0a2527d345a56b799e54")
        );
        assert!(is_image_url(dune.thumbnail_url.as_deref().unwrap()));
        assert_eq!(
            dune.open_library_ids,
            ["OL893527W", "OL893415W", "OL893461W"]
        );
        assert_eq!(
            books[6].author.as_deref(),
            Some("Frank Herbert, Brian Herbert, Kevin J. Anderson")
        );
        assert_eq!(books[8].cover_url, None);
        assert_eq!(books[8].author.as_deref(), Some("Frank Herbert"));
        assert!(is_relevant(&search_words("dune frank herb"), dune));
        assert!(!is_relevant(&search_words("dune frank he"), dune));
        assert!(!is_relevant(&search_words("frank herb dune"), dune));
    }

    #[test]
    fn an_isbn_finds_its_edition() {
        let found = entities(&[
            "inventaire-isbn-piranesi.json",
            "inventaire-work-piranesi.json",
            "inventaire-labels.json",
        ]);
        let book = book_of(&found, "isbn:9781635575637").unwrap();
        assert_eq!(book.external_id, "wd:Q126022208", "the edition's own URI");
        assert_eq!(book.title, "Piranesi");
        assert_eq!(book.author.as_deref(), Some("Susanna Clarke"));
        assert_eq!(book.isbn.as_deref(), Some("9781635575637"));
        assert_eq!(book.publisher.as_deref(), Some("Bloomsbury Publishing"));
        assert_eq!(book.published_date.as_deref(), Some("2020"));
        assert_eq!(book.page_count, Some(272));
        assert!(book.cover_url.as_deref().is_some_and(is_image_url));
        assert_eq!(book.open_library_ids, ["OL28439584M", "OL20893680W"]);
        assert_eq!(
            wikipedia_title(&found, "isbn:9781635575637").as_deref(),
            Some("Piranesi (novel)")
        );
        assert!(book_of(&found, "wd:Q568642").is_none());
    }

    #[test]
    fn an_edition_only_inventaire_has() {
        let found = entities(&[
            "inventaire-isbn-halo.json",
            "inventaire-work-halo.json",
            "inventaire-labels.json",
        ]);
        let book = book_of(&found, "isbn:9781476796703").unwrap();
        assert_eq!(book.external_id, "inv:487ab70e45468fde3d8580a218f35a7d");
        assert_eq!(
            (book.title.as_str(), book.subtitle.as_deref()),
            ("Halo", Some("New Blood"))
        );
        assert_eq!(book.author.as_deref(), Some("Matt Forbeck"));
        assert_eq!(book.page_count, Some(200));
        assert_eq!(book.open_library_ids, ["OL33532221M", "OL21163022W"]);
        assert_eq!(wikipedia_title(&found, "isbn:9781476796703"), None);

        let missing = entities(&["inventaire-isbn-missing.json"]);
        assert!(book_of(&missing, "isbn:9781785650635").is_none());
    }

    #[test]
    fn a_wikipedia_extract_is_tidied_plain_text() {
        let text = parse_extract(&fixture("inventaire-extract-piranesi.json")).unwrap();
        assert!(text.starts_with("Piranesi is a speculative fiction novel"));
        let messy = serde_json::json!({"extract": "  One. \n\n\n\n Two.  "});
        assert_eq!(parse_extract(&messy).as_deref(), Some("One.\n\nTwo."));
        assert_eq!(parse_extract(&serde_json::json!({"extract": " "})), None);
        assert_eq!(parse_extract(&serde_json::json!({})), None);
    }

    #[test]
    fn only_well_formed_ids_go_into_a_request() {
        for good in [
            "wd:Q190192",
            "inv:487ab70e45468fde3d8580a218f35a7d",
            "isbn:9781476796703",
            "isbn:147679670X",
        ] {
            assert!(is_entity_uri(good), "{good}");
        }
        for bad in [
            "",
            "wd:Q",
            "wd:Q1|wd:Q2",
            "wd:Q1&attributes=x",
            "wd:P50",
            "inv:487AB70E45468FDE3D8580A218F35A7D",
            "inv:487ab70e",
            "isbn:978-1-4767-9670-3",
            "isbn:12345",
            "wd:Q1234567890123",
            "../wd:Q1",
        ] {
            assert!(!is_entity_uri(bad), "{bad}");
        }
        let mut found = Entities::default();
        found.add(&serde_json::json!({
            "entities": {"wd:Q1|x": {"type": "work", "labels": {"en": "Bad"}}},
            "redirects": {"isbn:9781476796703": "http://evil"},
        }));
        assert!(found.by_uri.is_empty() && found.redirects.is_empty());
        assert!(is_open_library_id("OL893527W") && is_open_library_id("OL7502060M"));
        assert!(!is_open_library_id("OL893527A") && !is_open_library_id("OLW"));
    }

    #[test]
    fn images_come_only_from_its_own_image_path() {
        let hash = "a936e0978d400fb13e0c0a2527d345a56b799e54";
        for good in [
            format!("https://inventaire.io/img/entities/{hash}"),
            format!("https://inventaire.io/img/entities/128x192/{hash}"),
        ] {
            assert!(is_image_url(&good), "{good}");
        }
        for bad in [
            format!("http://inventaire.io/img/entities/{hash}"),
            format!("https://inventaire.io:444/img/entities/{hash}"),
            format!("https://evil.example/img/entities/{hash}"),
            format!("https://inventaire.io.evil.example/img/entities/{hash}"),
            format!("https://me@inventaire.io/img/entities/{hash}"),
            format!("https://inventaire.io/img/entities/{hash}?x=1"),
            format!("https://inventaire.io/img/entities/99999x1/{hash}"),
            "https://inventaire.io/img/entities/abc".to_owned(),
            "https://inventaire.io/api/entities/by-uris".to_owned(),
            "https://commons.wikimedia.org/wiki/Special:FilePath/Dune.jpg".to_owned(),
        ] {
            assert!(!is_image_url(&bad), "{bad}");
        }
        let commons = serde_json::json!({"image": {"url": "https://commons.wikimedia.org/x.jpg"}});
        assert_eq!(image_hash(&commons), None);
    }

    #[test]
    fn search_words_skip_little_words_and_accents() {
        assert_eq!(
            search_words("The Lord of the Rings by J. R. R. Tolkien"),
            ["lord", "rings", "tolkien"]
        );
        assert_eq!(
            search_words("Bodas de sangre García"),
            ["bodas", "de", "sangre", "garcia"]
        );
        assert_eq!(search_words("1984"), ["1984"]);
        assert!(search_words("the  a").is_empty());
        let book = NewBook {
            title: "Blood Wedding".into(),
            author: Some("Federico García Lorca".into()),
            ..NewBook::default()
        };
        assert!(is_relevant(&search_words("blood wedding garcia"), &book));
        let no_author = NewBook {
            author: None,
            ..book
        };
        assert!(!is_relevant(&search_words("blood wedding"), &no_author));
    }

    #[test]
    fn sizes_and_years() {
        assert!(is_size("128x192") && is_size("1x1"));
        assert!(!is_size("x1") && !is_size("12345x1") && !is_size("1x") && !is_size("1y1"));
        assert_eq!(year_of("2020-09-15").as_deref(), Some("2020"));
        assert_eq!(year_of("-0800").as_deref(), Some("-0800"));
        assert_eq!(year_of(" "), None);
    }
}
