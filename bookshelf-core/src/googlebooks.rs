//! Google Books, the second place to find a book (#43): its public
//! volumes API, asked anonymously (no key, no account).
//!
//! Privacy: Google is sent the search text, or an ISBN, title and author,
//! and nothing else: never the profile's email (that goes to Open Library
//! alone), no cookies, no referer. Its answers are untrusted like Open
//! Library's: every field is clipped, and cover images are only taken over
//! https from Google's book image hosts.

use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder};
use reqwest::{redirect, StatusCode, Url};
use serde_json::Value;

use crate::edits::{plain_isbn, MAX_PAGES};
use crate::models::{Book, BookUpdate, NewBook, Provider};
use crate::openlibrary::{
    clip, image_body, join_strs, read_json, str_field, APP_AGENT, MAX_DESCRIPTION_CHARS,
    MAX_FIELD_CHARS, MAX_REDIRECTS,
};
use crate::{Error, Result};

/// Its name, for errors.
const SOURCE: &str = "Google Books";
const VOLUMES: &str = "https://www.googleapis.com/books/v1/volumes";

/// The parts of a volume we use. Asking for only these keeps answers small.
const VOLUME_INFO: &str = "volumeInfo(title,subtitle,authors,publisher,publishedDate,\
description,industryIdentifiers,pageCount,imageLinks)";

/// Where Google serves book covers from. Cover URLs on any other host are
/// ignored.
const IMAGE_HOSTS: [&str; 2] = ["books.google.com", "books.googleusercontent.com"];

/// Results per search, as many as Open Library gives.
const MAX_RESULTS: &str = "12";

/// Blocking client: call from a worker thread. Cheap to clone.
#[derive(Clone)]
pub struct GoogleBooks {
    client: Client,
}

impl GoogleBooks {
    pub fn new() -> Result<Self> {
        let policy = redirect::Policy::custom(|attempt| {
            let google = attempt.url().scheme() == "https"
                && attempt.url().host_str().is_some_and(is_google_host);
            if !google {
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

    /// Lightweight list search, like `OpenLibrary::search`. Google
    /// answering with an error (it limits anonymous use) is an error.
    pub fn search(&self, query: &str) -> Result<Vec<NewBook>> {
        if query.trim().is_empty() {
            return Ok(vec![]);
        }
        self.volumes(query, MAX_RESULTS)
    }

    /// The best match for an ISBN (10 or 13 digits, any spacing).
    pub fn find_by_isbn(&self, isbn: &str) -> Result<Option<NewBook>> {
        let Some(isbn) = plain_isbn(isbn) else {
            return Ok(None);
        };
        Ok(self
            .volumes(&format!("isbn:{isbn}"), "1")?
            .into_iter()
            .next())
    }

    /// The best match for a title and, if known, an author.
    pub fn find_by_title(&self, title: &str, author: Option<&str>) -> Result<Option<NewBook>> {
        // Quotes would end the phrase early; they're not worth keeping.
        let phrase = |s: &str| s.replace('"', " ").trim().to_owned();
        let title = phrase(title);
        if title.is_empty() {
            return Ok(None);
        }
        let mut q = format!("intitle:\"{title}\"");
        if let Some(author) = author.map(phrase).filter(|a| !a.is_empty()) {
            q.push_str(&format!(" inauthor:\"{author}\""));
        }
        Ok(self.volumes(&q, "1")?.into_iter().next())
    }

    /// One volume, by its id: the full description and the larger covers,
    /// which search results don't have. None if Google has no such volume.
    pub fn volume(&self, id: &str) -> Result<Option<NewBook>> {
        if !is_volume_id(id) {
            return Ok(None);
        }
        let fields = format!("id,{VOLUME_INFO}");
        let request = self
            .client
            .get(format!("{VOLUMES}/{id}"))
            .query(&[("fields", fields.as_str())]);
        let Some(json) = self.json(request)? else {
            return Ok(None);
        };
        Ok(parse_item(&json))
    }

    /// Refetches details for a saved Google Books book, as
    /// `OpenLibrary::refresh_work` does for Open Library's: only what the
    /// volume has, never the title or subtitle, and a cover only if the
    /// book has none.
    pub fn refresh_volume(&self, book: &Book) -> Result<Option<BookUpdate>> {
        let Some(found) = self.volume(&book.external_id)? else {
            return Ok(None);
        };
        Ok(Some(BookUpdate {
            title: None,
            subtitle: None,
            description: found.description,
            published_date: found.published_date,
            page_count: found.page_count,
            publisher: found.publisher,
            cover_url: found.cover_url.filter(|_| book.cover_url.is_none()),
        }))
    }

    /// Raw image bytes plus content type, as `OpenLibrary::fetch_image`,
    /// but only from Google's book image hosts.
    pub(crate) fn fetch_image_capped(
        &self,
        url: &str,
        max: u64,
    ) -> Result<Option<(Vec<u8>, String)>> {
        if !is_image_url(url) {
            return Err(Error::Invalid(format!("not a Google Books image: {url}")));
        }
        image_body(self.client.get(url).send()?, url, max)
    }

    fn volumes(&self, q: &str, max_results: &str) -> Result<Vec<NewBook>> {
        let fields = format!("items(id,{VOLUME_INFO})");
        let request = self.client.get(VOLUMES).query(&[
            ("q", q),
            ("maxResults", max_results),
            ("printType", "books"),
            ("fields", fields.as_str()),
        ]);
        let json = self.json(request)?.unwrap_or_default();
        Ok(parse_volumes(&json))
    }

    /// The answer's JSON; None for a 404. Any other error status is an error.
    fn json(&self, request: RequestBuilder) -> Result<Option<Value>> {
        let resp = request.send()?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(read_json(resp.error_for_status()?, SOURCE)?))
    }
}

/// The books in a volumes answer. Items without an id or title are left out.
pub(crate) fn parse_volumes(json: &Value) -> Vec<NewBook> {
    json["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(parse_item)
        .collect()
}

/// One volume. Every text field is clipped: the answer is untrusted, and
/// these go into the database and onto the page.
pub(crate) fn parse_item(item: &Value) -> Option<NewBook> {
    let id = item["id"].as_str().filter(|id| is_volume_id(id))?;
    let v = &item["volumeInfo"];
    let links = &v["imageLinks"];
    let image = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| links[name].as_str().and_then(image_url))
    };
    Some(NewBook {
        provider: Provider::GoogleBooks,
        external_id: id.to_owned(),
        title: str_field(v, "title")?,
        subtitle: str_field(v, "subtitle"),
        author: join_strs(v, "authors"),
        isbn: isbn_of(v, "ISBN_13").or_else(|| isbn_of(v, "ISBN_10")),
        publisher: str_field(v, "publisher"),
        description: v["description"]
            .as_str()
            .map(|s| clip(&plain_text(s), MAX_DESCRIPTION_CHARS))
            .filter(|s| !s.is_empty()),
        published_date: v["publishedDate"].as_str().and_then(year_of),
        page_count: v["pageCount"]
            .as_i64()
            .filter(|n| (1..=MAX_PAGES).contains(n)),
        // About 575 pixels wide, enough for the book page, before the
        // larger and smaller ones. Only a volume's own page has these.
        cover_url: image(&[
            "medium",
            "small",
            "large",
            "thumbnail",
            "smallThumbnail",
            "extraLarge",
        ]),
        thumbnail_url: image(&["thumbnail", "smallThumbnail"]),
        cover_id: None,
        edition_key: None,
    })
}

/// Google's volume ids look like `zyTCAlFPjgYC`. Anything else is refused,
/// so an id can never point a request at another path.
pub(crate) fn is_volume_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_google_host(host: &str) -> bool {
    host == "google.com"
        || host.ends_with(".google.com")
        || host.ends_with(".googleusercontent.com")
        || host.ends_with(".googleapis.com")
}

/// A cover URL as Google gives it (often `http://`), made https, on one
/// of its book image hosts, without the page-curl effect it adds
/// (`edge=curl`). None for anything else.
pub(crate) fn image_url(raw: &str) -> Option<String> {
    if raw.len() > 2000 {
        return None;
    }
    let mut url = Url::parse(raw).ok()?;
    match url.scheme() {
        "https" => {}
        "http" => url.set_scheme("https").ok()?,
        _ => return None,
    }
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| k != "edge")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(kept);
    }
    url.set_fragment(None);
    let url = String::from(url);
    is_image_url(&url).then_some(url)
}

/// An https URL on one of Google's book image hosts: no other port, and
/// no user name or password in it.
pub(crate) fn is_image_url(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && u.host_str().is_some_and(|h| IMAGE_HOSTS.contains(&h))
    })
}

/// The volume's ISBN of this type (`ISBN_13`, `ISBN_10`), if it is one.
fn isbn_of(v: &Value, kind: &str) -> Option<String> {
    v["industryIdentifiers"]
        .as_array()?
        .iter()
        .filter(|id| id["type"].as_str() == Some(kind))
        .find_map(|id| id["identifier"].as_str().and_then(plain_isbn))
}

/// The year of `2015-01-27` (or `2015`), as Open Library gives it.
/// Anything else is kept as it came, clipped.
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

/// A description as plain text. A volume's own page gives it as HTML
/// (`<p>`, `<br>`, `<b>`…): tags go, paragraphs and line breaks stay, and
/// the common entities are decoded. Search results give plain text, which
/// is only tidied ("5 < 6" stays). Nothing here is ever shown as HTML.
fn plain_text(given: &str) -> String {
    let lower = given.to_ascii_lowercase();
    let is_html = ["</", "<br", "<p>", "<p "]
        .iter()
        .any(|t| lower.contains(t));
    let text = if is_html {
        decode_entities(&without_tags(given))
    } else {
        given.to_owned()
    };
    // Lines trimmed, and at most one blank line in a row.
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
    out
}

/// HTML's text: tags dropped, with a line break for `<br>` and a blank
/// line around paragraphs and lists.
fn without_tags(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            rest = ""; // an unclosed tag: what follows is part of it
            break;
        };
        let tag = rest[open + 1..open + close].trim_start_matches('/');
        let name: String = tag
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        match name.as_str() {
            "br" => text.push('\n'),
            "p" | "div" | "li" | "ul" | "ol" => text.push_str("\n\n"),
            _ => {}
        }
        rest = &rest[open + close + 1..];
    }
    text.push_str(rest);
    text
}

/// `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&nbsp;` and numeric
/// ones (`&#39;`, `&#x2019;`). Anything else is left as it is.
fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        // An entity's name is short: look for its `;` close by only.
        let decoded = Some(&rest[1..]).and_then(|after| {
            let end = after.bytes().take(11).position(|b| b == b';')?;
            let name = &after[..end];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => {
                    let n = match name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => name.strip_prefix('#')?.parse().ok()?,
                    };
                    char::from_u32(n).filter(|c| !c.is_control() || *c == '\n')?
                }
            };
            Some((c, end + 2))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// `google-search.json` is a search for "halo new blood", in the shape
    /// the volumes API answers with `fields=items(id,volumeInfo(…))`. It's
    /// written by hand from Google's reference, with a few broken items
    /// added: when this was written, the anonymous API turned every request
    /// away (429), so there was no live answer to trim.
    #[test]
    fn a_search_answer_is_read() {
        let books = parse_volumes(&fixture("google-search.json"));
        // The item without a title, and the one with a bad id, are left out.
        assert_eq!(books.len(), 4);

        let halo = &books[0];
        assert_eq!(halo.provider, Provider::GoogleBooks);
        assert_eq!(halo.external_id, "4yS1DAAAQBAJ");
        assert_eq!(halo.title, "Halo");
        assert_eq!(halo.subtitle.as_deref(), Some("New Blood"));
        assert_eq!(halo.author.as_deref(), Some("Matt Forbeck"));
        assert_eq!(halo.publisher.as_deref(), Some("Simon and Schuster"));
        assert_eq!(halo.published_date.as_deref(), Some("2015"), "the year");
        assert_eq!(halo.page_count, Some(288));
        assert_eq!(halo.isbn.as_deref(), Some("9781476796703"), "ISBN-13 first");
        assert!(halo
            .description
            .as_deref()
            .unwrap()
            .starts_with("Spartan Buck"));
        // http made https, and no page curl.
        let thumb = "https://books.google.com/books/content?id=4yS1DAAAQBAJ\
                     &printsec=frontcover&img=1&zoom=1&source=gbs_api";
        assert_eq!(halo.thumbnail_url.as_deref(), Some(thumb));
        assert_eq!(
            halo.cover_url.as_deref(),
            Some(thumb),
            "search has no larger"
        );
        assert_eq!((halo.cover_id, halo.edition_key.as_ref()), (None, None));

        // Only an ISBN-10; a page count of 0 is none; no images.
        let second = &books[1];
        assert_eq!(second.isbn.as_deref(), Some("1785650637"));
        assert_eq!(second.page_count, None);
        assert_eq!(
            (second.cover_url.as_ref(), second.thumbnail_url.as_ref()),
            (None, None)
        );
        assert_eq!(second.published_date.as_deref(), Some("2016"));

        // A cover on another host is never taken; a non-ISBN isn't one.
        let third = &books[2];
        assert_eq!(third.cover_url, None);
        assert_eq!(third.thumbnail_url, None);
        assert_eq!(third.isbn, None);
        assert_eq!(
            third.author.as_deref(),
            Some("Tobias S. Buckell, Matt Forbeck")
        );

        // A date that isn't one is kept as it came.
        assert_eq!(books[3].published_date.as_deref(), Some("circa 1990s"));
    }

    /// `google-volume.json` is one volume's own page: an HTML description
    /// and larger covers.
    #[test]
    fn a_volume_answer_is_read() {
        let halo = parse_item(&fixture("google-volume.json")).unwrap();
        assert_eq!(halo.external_id, "4yS1DAAAQBAJ");
        assert_eq!(
            halo.description.as_deref(),
            Some(
                "Spartan Buck has survived more battles than he can count.\n\n\
                 New Blood is the story of the ODSTs who became Spartans—\
                 “Alpha” & “Beta”.\nThe end."
            )
        );
        assert_eq!(
            halo.cover_url.as_deref(),
            Some(
                "https://books.google.com/books/publisher/content?id=4yS1DAAAQBAJ\
                 &printsec=frontcover&img=1&zoom=3&imgtk=AFLRE7&source=gbs_api"
            ),
            "the medium cover"
        );
        assert!(halo.thumbnail_url.unwrap().contains("zoom=1"));
    }

    #[test]
    fn every_field_is_clipped() {
        let authors: Vec<Value> = (0..300).map(|i| format!("Author {i}").into()).collect();
        let item = serde_json::json!({
            "id": "abc",
            "volumeInfo": {
                "title": "x".repeat(2000),
                "subtitle": "y".repeat(2000),
                "authors": authors,
                "publisher": "p".repeat(100_000),
                "publishedDate": "z".repeat(10_000),
                "description": "d".repeat(100_000),
                "industryIdentifiers": [{"type": "ISBN_13", "identifier": "9".repeat(100_000)}],
                "pageCount": 1_000_000_000,
            }
        });
        let book = parse_item(&item).unwrap();
        let len = |s: &Option<String>| s.as_deref().map_or(0, |s| s.chars().count());
        assert_eq!(book.title.chars().count(), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.subtitle), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.author), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.publisher), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.published_date), MAX_FIELD_CHARS + 1);
        assert_eq!(len(&book.description), MAX_DESCRIPTION_CHARS + 1);
        assert_eq!(book.isbn, None, "not an ISBN");
        assert_eq!(book.page_count, None);
    }

    #[test]
    fn only_real_volume_ids_are_used() {
        assert!(is_volume_id("4yS1DAAAQBAJ"));
        assert!(is_volume_id("a-b_C9"));
        for bad in ["", "../x", "a/b", "a?b", "@evil.example", &"a".repeat(65)] {
            assert!(!is_volume_id(bad), "{bad:?}");
            assert!(
                parse_item(&serde_json::json!({"id": bad, "volumeInfo": {"title": "x"}})).is_none()
            );
        }
        // Refused before any request.
        let google = GoogleBooks::new().unwrap();
        assert_eq!(google.volume("../../x").unwrap(), None);
        assert_eq!(google.find_by_isbn("not an isbn").unwrap(), None);
        assert_eq!(google.find_by_title(" \" ", None).unwrap(), None);
        assert_eq!(google.search("  ").unwrap(), vec![]);
    }

    #[test]
    fn covers_come_only_from_googles_image_hosts() {
        let ok = "http://books.google.com/books/content?id=X&img=1&zoom=1&edge=curl&source=gbs_api";
        assert_eq!(
            image_url(ok).as_deref(),
            Some("https://books.google.com/books/content?id=X&img=1&zoom=1&source=gbs_api")
        );
        assert_eq!(
            image_url("https://books.googleusercontent.com/c?edge=curl").as_deref(),
            Some("https://books.googleusercontent.com/c")
        );
        for bad in [
            "https://evil.example/books/content?id=X",
            "https://books.google.com.evil.example/x",
            "https://books.google.com:8443/x",
            "https://user@books.google.com/x",
            "ftp://books.google.com/x",
            "javascript:alert(1)",
            "/books/content?id=X",
        ] {
            assert_eq!(image_url(bad), None, "{bad}");
        }
        // And a fetch from anywhere else is refused before any request.
        let google = GoogleBooks::new().unwrap();
        assert!(google
            .fetch_image_capped("https://covers.openlibrary.org/b/id/1-M.jpg", 10)
            .is_err());
        assert!(google
            .fetch_image_capped("http://books.google.com/x", 10)
            .is_err());
    }

    #[test]
    fn html_descriptions_become_text() {
        // Plain text is only tidied.
        assert_eq!(
            plain_text(" Plain.\r\n\n\n  5 < 6 & 7 > 3 "),
            "Plain.\n\n5 < 6 & 7 > 3"
        );
        // HTML loses its tags and entities.
        assert_eq!(
            plain_text("<p>One &amp; two.</p><p>Three<br>four</p>"),
            "One & two.\n\nThree\nfour"
        );
        assert_eq!(
            plain_text("<b>bold</b> &lt;i&gt; &#39;q&#x27; &bogus; &amp;"),
            "bold <i> 'q' &bogus; &"
        );
        assert_eq!(plain_text("a <script>alert(1)</script> b"), "a alert(1) b");
        assert_eq!(plain_text("<p>cut</p> <unclosed"), "cut");
        assert_eq!(
            plain_text("<p>&#0; &#xFFFFFFFF; &#1114112; &</p>"),
            "&#0; &#xFFFFFFFF; &#1114112; &"
        );
        assert_eq!(plain_text("é<br/>ü"), "é\nü");
    }

    #[test]
    fn years_from_dates() {
        assert_eq!(year_of("2015-01-27").as_deref(), Some("2015"));
        assert_eq!(year_of("2015").as_deref(), Some("2015"));
        assert_eq!(year_of(" "), None);
        assert_eq!(year_of("19").as_deref(), Some("19"));
        assert_eq!(year_of("Éte").as_deref(), Some("Éte"));
    }
}
