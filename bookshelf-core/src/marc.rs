//! MARC 21 catalogue records, as XML (MARCXML), the way the German
//! National Library and HathiTrust give them (#43): parsed with roxmltree,
//! which refuses DTDs (so no outside files or entity expansion) and here
//! stops at a node limit, and read into a book. Only the fields below are
//! read; everything is clipped.
//!
//! - the leader's type: only text (books) is read
//! - 001: the record's id
//! - 020 $a: ISBN
//! - 100 / 700 $a: authors (700 only with the relator `aut`)
//! - 245 $a, $b: title, subtitle
//! - 264 $b, $c (or 260): publisher, year
//! - 300 $a: extent ("336 Seiten", "xiii, 281 p.")
//! - 520 $a: summary

use roxmltree::{Document, Node, ParsingOptions};

use crate::edits::{plain_isbn, MAX_PAGES};
use crate::models::{NewBook, Provider};
use crate::openlibrary::{clip, MAX_DESCRIPTION_CHARS, MAX_FIELD_CHARS};
use crate::{Error, Result};

/// Most XML nodes read from one answer: a page of records is a few
/// thousand.
const MAX_NODES: u32 = 200_000;
/// Authors kept per book.
const MAX_AUTHORS: usize = 5;

/// One record's fields: control fields' values, and data fields' subfields.
#[derive(Debug, Default)]
pub(crate) struct Record {
    leader: String,
    controls: Vec<(String, String)>,
    fields: Vec<Field>,
}

#[derive(Debug)]
struct Field {
    tag: String,
    subfields: Vec<(String, String)>,
}

impl Record {
    fn control(&self, tag: &str) -> Option<&str> {
        self.controls
            .iter()
            .find(|(t, _)| t == tag)
            .map(|(_, v)| v.trim())
    }

    fn fields(&self, tag: &str) -> Vec<&Field> {
        self.fields.iter().filter(|f| f.tag == tag).collect()
    }

    /// The first subfield `code` of the first field `tag` that has one.
    fn first(&self, tag: &str, code: &str) -> Option<&str> {
        self.fields
            .iter()
            .filter(|f| f.tag == tag)
            .find_map(|f| f.get(code))
    }
}

impl Field {
    fn get(&self, code: &str) -> Option<&str> {
        self.all(code).into_iter().next()
    }

    fn all(&self, code: &str) -> Vec<&str> {
        self.subfields
            .iter()
            .filter(|(c, _)| c == code)
            .map(|(_, v)| v.trim())
            .filter(|v| !v.is_empty())
            .collect()
    }
}

/// Parses XML as a source's answer: no DTDs, at most `MAX_NODES` nodes.
pub(crate) fn parse_xml<'a>(xml: &'a str, source: &str) -> Result<Document<'a>> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_NODES,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(xml, options)
        .map_err(|e| Error::Invalid(format!("bad response from {source}: {e}")))
}

/// Every MARC record in an XML document (an SRU answer, a MARCXML
/// collection), in order.
pub(crate) fn records(doc: &Document) -> Vec<Record> {
    doc.descendants()
        .filter(|n| n.tag_name().name() == "record" && has_child(n, "controlfield"))
        .map(record)
        .collect()
}

fn has_child(n: &Node, name: &str) -> bool {
    n.children().any(|c| c.tag_name().name() == name)
}

fn record(n: Node) -> Record {
    let mut rec = Record::default();
    for child in n.children().filter(Node::is_element) {
        let tag = child.attribute("tag").unwrap_or_default().to_owned();
        match child.tag_name().name() {
            "leader" => rec.leader = text_of(&child),
            "controlfield" => rec.controls.push((tag, text_of(&child))),
            "datafield" => rec.fields.push(Field {
                tag,
                subfields: child
                    .children()
                    .filter(|s| s.tag_name().name() == "subfield")
                    .map(|s| {
                        (
                            s.attribute("code").unwrap_or_default().to_owned(),
                            text_of(&s),
                        )
                    })
                    .collect(),
            }),
            _ => {}
        }
    }
    rec
}

fn text_of(n: &Node) -> String {
    nfc(n.text().unwrap_or_default())
}

/// Text with its accented letters composed ("u" and a combining "¨" as
/// "ü"), as people type them and the apps search them, and without
/// control characters (MARC marks a leading article to skip in sorting
/// with two: "\u{98}Der\u{9c} Wüstenplanet").
pub(crate) fn nfc(s: &str) -> String {
    let plain: String = s.chars().filter(|c| !c.is_control()).collect();
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(&plain)
        .into_owned()
}

/// The book a record describes. None without an id or a title, or for a
/// record of something else: a film, a recording, a map (the leader's
/// seventh character says which; `a` and `t` are text).
pub(crate) fn book(rec: &Record, provider: Provider) -> Option<NewBook> {
    let kind = rec.leader.chars().nth(6);
    if kind.is_some_and(|k| k != 'a' && k != 't') {
        return None;
    }
    let id = rec.control("001").filter(|id| is_record_id(id))?;
    let title = rec.first("245", "a").map(tidy).filter(|t| !t.is_empty())?;
    let mut authors: Vec<String> = rec
        .fields("100")
        .into_iter()
        .chain(
            rec.fields("700")
                .into_iter()
                .filter(|f| f.all("4").contains(&"aut")),
        )
        .filter_map(|f| f.get("a"))
        .map(person)
        .filter(|a| !a.is_empty())
        .collect();
    authors.dedup();
    authors.truncate(MAX_AUTHORS);
    // RDA records say who published in 264 (second indicator 1); older
    // ones in 260.
    let publication = |code| rec.first("264", code).or_else(|| rec.first("260", code));
    Some(NewBook {
        provider,
        external_id: id.to_owned(),
        title: clip(&title, MAX_FIELD_CHARS),
        subtitle: rec
            .first("245", "b")
            .map(tidy)
            .filter(|s| !s.is_empty())
            .map(|s| clip(&s, MAX_FIELD_CHARS)),
        author: (!authors.is_empty()).then(|| clip(&authors.join(", "), MAX_FIELD_CHARS)),
        isbn: rec
            .fields("020")
            .into_iter()
            .flat_map(|f| f.all("a"))
            .find_map(isbn_in),
        publisher: publication("b")
            .map(tidy)
            .filter(|p| !p.is_empty())
            .map(|p| clip(&p, MAX_FIELD_CHARS)),
        description: rec
            .first("520", "a")
            .map(|d| clip(d, MAX_DESCRIPTION_CHARS)),
        published_date: publication("c").and_then(year_in),
        page_count: rec.first("300", "a").and_then(pages_in),
        ..NewBook::default()
    })
}

/// A record id: letters, digits, `-` (`1395285136`, `000578050`).
pub(crate) fn is_record_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// An ISBN as catalogues write it: `0030110408 (pbk.)`, `978-3-453-31717-8`.
pub(crate) fn isbn_in(s: &str) -> Option<String> {
    s.split_whitespace().next().and_then(plain_isbn)
}

/// Catalogue punctuation trimmed off the ends: "Dune /" is "Dune".
pub(crate) fn tidy(s: &str) -> String {
    s.trim()
        .trim_end_matches([' ', '/', ':', ';', ',', '=', '.'])
        .trim_start_matches(['[', ' '])
        .trim_end_matches([']', ' '])
        .to_owned()
}

/// A name as catalogues write it, as people do: "Herbert, Frank" is
/// "Frank Herbert"; "Lister, T. H. (Thomas Henry), 1800-1842." is
/// "T. H. Lister". A name without a comma stays as it is.
pub(crate) fn person(s: &str) -> String {
    // Dates and roles follow a comma with a digit or a parenthesis.
    let mut parts: Vec<&str> = vec![];
    for part in s.split(',').map(str::trim) {
        let extra = part.starts_with(|c: char| c.is_ascii_digit() || c == '(' || c == '[')
            || part.starts_with("d.")
            || part.starts_with("b.");
        if extra && !parts.is_empty() {
            break;
        }
        parts.push(part);
    }
    let without_brackets = |p: &str| -> String {
        let cut = p.find(['(', '[']).unwrap_or(p.len());
        p[..cut].trim().to_owned()
    };
    let name = match parts.as_slice() {
        [family, given] => format!("{} {}", without_brackets(given), without_brackets(family)),
        _ => parts.join(", "),
    };
    tidy(&name)
}

/// The year in a date as catalogues write it: "2026", "c1917", "[1907]",
/// "2015-01-27". None without four digits in a row.
pub(crate) fn year_in(s: &str) -> Option<String> {
    let b = s.as_bytes();
    (0..b.len().saturating_sub(3))
        .find(|&i| {
            b[i..i + 4].iter().all(u8::is_ascii_digit)
                && (i == 0 || !b[i - 1].is_ascii_digit())
                && b.get(i + 4).is_none_or(|c| !c.is_ascii_digit())
        })
        .map(|i| s[i..i + 4].to_owned())
}

/// The page count in an extent: the largest number before the last word
/// for pages ("p", "pages", "S", "Seiten"). "vi, 596, [4] p." is 596;
/// "1 vol. (687 p.)" is 687; "1 online resource" has none.
pub(crate) fn pages_in(extent: &str) -> Option<i64> {
    const PAGES: [&str; 6] = ["p", "pp", "pages", "page", "s", "seiten"];
    let words: Vec<String> = extent
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let last = words.iter().rposition(|w| PAGES.contains(&w.as_str()))?;
    words[..last]
        .iter()
        .filter_map(|w| w.parse::<i64>().ok())
        .filter(|n| (1..=MAX_PAGES).contains(n))
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn a_marc_record_is_a_book() {
        let xml = fixture("dnb-isbn.xml");
        let doc = parse_xml(&xml, "test").unwrap();
        let recs = records(&doc);
        assert_eq!(recs.len(), 1);
        let book = book(&recs[0], Provider::GermanNationalLibrary).unwrap();
        assert_eq!(book.external_id, "1070335703");
        assert_eq!(book.isbn.as_deref(), Some("9783453317178"));
        assert_eq!(book.author.as_deref(), Some("Frank Herbert"));
        assert_eq!(book.title, "Der Wüstenplanet", "composed, not u and a mark");
        assert!(book.page_count.is_some());
        assert_eq!(book.published_date.as_deref(), Some("2016"));
        assert!(book.publisher.is_some());
    }

    #[test]
    fn only_text_records_are_books() {
        let record = |leader: &str| {
            format!(
                r#"<collection xmlns="http://www.loc.gov/MARC21/slim"><record>
                <leader>{leader}</leader><controlfield tag="001">123</controlfield>
                <datafield tag="245" ind1="1" ind2="0"><subfield code="a">Dune /</subfield></datafield>
                </record></collection>"#
            )
        };
        let book_of = |leader: &str| {
            let xml = record(leader);
            let doc = parse_xml(&xml, "test").unwrap();
            let recs = records(&doc);
            book(&recs[0], Provider::GermanNationalLibrary)
        };
        assert_eq!(book_of("00000nam a2200000 c 4500").unwrap().title, "Dune");
        assert!(book_of("00000njm a2200000 c 4500").is_none(), "a recording");
        assert!(book_of("00000ngm a2200000 c 4500").is_none(), "a film");
    }

    #[test]
    fn no_dtd_and_no_endless_answers() {
        let evil = r#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY a "aaaa">]><x>&a;</x>"#;
        assert!(parse_xml(evil, "test").is_err());
        let outside = r#"<?xml version="1.0"?><!DOCTYPE x SYSTEM "file:///etc/passwd"><x/>"#;
        assert!(parse_xml(outside, "test").is_err());
        let many = format!("<x>{}</x>", "<y/>".repeat(MAX_NODES as usize + 1));
        assert!(parse_xml(&many, "test").is_err());
        assert!(parse_xml("<x>", "test").is_err());
    }

    #[test]
    fn catalogue_text_as_people_write_it() {
        assert_eq!(person("Herbert, Frank"), "Frank Herbert");
        assert_eq!(
            person("Lister, T. H. (Thomas Henry), 1800-1842."),
            "T. H. Lister"
        );
        assert_eq!(
            person("Herbert, Frank (1920-1986). Auteur du texte"),
            "Frank Herbert"
        );
        assert_eq!(person("Homer"), "Homer");
        assert_eq!(person("Myers & Rogers"), "Myers & Rogers");
        assert_eq!(tidy("Dune /"), "Dune");
        assert_eq!(tidy("Heyne,"), "Heyne");
        assert_eq!(tidy("[Paris]"), "Paris");
        assert_eq!(year_in("c1917").as_deref(), Some("1917"));
        assert_eq!(year_in("[1907]").as_deref(), Some("1907"));
        assert_eq!(year_in("2015-01-27").as_deref(), Some("2015"));
        assert_eq!(year_in("12345"), None);
        assert_eq!(year_in("s.d."), None);
        assert_eq!(pages_in("336 Seiten"), Some(336));
        assert_eq!(pages_in("vi, 596, [4] p. front."), Some(596));
        assert_eq!(pages_in("2 p.l., iii-ix 119 p."), Some(119));
        assert_eq!(pages_in("1 vol. (687 p.) : 1 portrait ; 21 cm"), Some(687));
        assert_eq!(pages_in("1 online resource"), None);
        assert_eq!(pages_in("999999 p."), None);
        assert_eq!(isbn_in("0030110408 (pbk.)").as_deref(), Some("0030110408"));
        assert!(is_record_id("000578050") && !is_record_id("../x") && !is_record_id(""));
    }
}
