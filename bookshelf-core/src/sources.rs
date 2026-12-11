use std::collections::HashMap;

use crate::bnf::FrenchNationalLibrary;
use crate::crossref::Crossref;
use crate::dnb::GermanNationalLibrary;
use crate::edits::{isbn_key, plain_isbn};
use crate::hathitrust::HathiTrust;
use crate::inventaire::{self, Inventaire};
use crate::loc::LibraryOfCongress;
use crate::models::{Book, BookUpdate, NewBook, Provider};
use crate::openlibrary::{self, OpenLibrary, MAX_BODY_BYTES, MAX_THUMBNAIL_BYTES};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SearchBy {
    #[default]
    Anything,
    Title,
    Author,
    Isbn,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub by: SearchBy,
    pub text: String,
    pub author: Option<String>,
}

impl Query {
    pub fn new(by: SearchBy, text: &str) -> Self {
        Self {
            by,
            text: text.trim().to_owned(),
            author: None,
        }
    }

    pub fn anything(text: &str) -> Self {
        Self::new(SearchBy::Anything, text)
    }

    pub fn title_and_author(title: &str, author: Option<&str>) -> Self {
        Self {
            author: author
                .map(str::trim)
                .filter(|a| !a.is_empty())
                .map(str::to_owned),
            ..Self::new(SearchBy::Title, title)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn isbn(&self) -> Option<String> {
        match self.by {
            SearchBy::Isbn | SearchBy::Anything => plain_isbn(&self.text),
            SearchBy::Title | SearchBy::Author => None,
        }
    }

    pub(crate) fn words(&self) -> Vec<String> {
        let mut text = self.text.clone();
        if let Some(author) = &self.author {
            text.push(' ');
            text.push_str(author);
        }
        inventaire::search_words(&text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CantSearch {
    NeedsIsbn,
    By(SearchBy),
}

impl CantSearch {
    pub fn sentence(self) -> &'static str {
        match self {
            CantSearch::NeedsIsbn => "Needs an ISBN",
            CantSearch::By(SearchBy::Title) => "Can't search by title",
            CantSearch::By(SearchBy::Author) => "Can't search by author",
            CantSearch::By(SearchBy::Isbn) => "Can't search by ISBN",
            CantSearch::By(SearchBy::Anything) => "Can't search for that",
        }
    }
}

pub(crate) trait Source: Send + Sync {
    fn cant_search(&self, _query: &Query) -> Option<CantSearch> {
        None
    }

    fn search(&self, query: &Query) -> Result<Vec<NewBook>>;

    fn first(&self, query: &Query) -> Result<Option<NewBook>> {
        Ok(self.search(query)?.into_iter().next())
    }

    fn find_by_id(&self, _book: &Book) -> Result<Option<NewBook>> {
        Ok(None)
    }

    fn details(&self, picked: NewBook) -> NewBook {
        picked
    }

    fn refresh(&self, book: &Book) -> Result<Option<BookUpdate>> {
        let Some(found) = best_in(self, book)? else {
            return Ok(None);
        };
        let found = self.details(found);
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

    fn owns_image(&self, _url: &str) -> bool {
        false
    }

    fn fetch_image_capped(&self, url: &str, _max: u64) -> Result<Option<(Vec<u8>, String)>> {
        Err(Error::Invalid(format!(
            "not a cover from a book source: {url}"
        )))
    }
}

fn best_in<S: Source + ?Sized>(source: &S, book: &Book) -> Result<Option<NewBook>> {
    let mut found = source.find_by_id(book)?;
    if found.is_none() {
        if let Some(isbn) = book.isbn.as_deref() {
            let query = Query::new(SearchBy::Isbn, isbn);
            if !query.is_empty() && source.cant_search(&query).is_none() {
                found = source.first(&query)?;
            }
        }
    }
    if found.is_none() {
        let query = Query::title_and_author(&book.title, book.author.as_deref());
        if !query.is_empty() && source.cant_search(&query).is_none() {
            found = source.first(&query)?;
        }
    }
    Ok(found)
}

#[derive(Clone)]
pub struct Sources {
    ol: OpenLibrary,
    inventaire: Inventaire,
    loc: LibraryOfCongress,
    dnb: GermanNationalLibrary,
    bnf: FrenchNationalLibrary,
    crossref: Crossref,
    hathitrust: HathiTrust,
}

impl Sources {
    pub fn new() -> Result<Self> {
        Ok(Self {
            ol: OpenLibrary::new()?,
            inventaire: Inventaire::new()?,
            loc: LibraryOfCongress::new()?,
            dnb: GermanNationalLibrary::new()?,
            bnf: FrenchNationalLibrary::new()?,
            crossref: Crossref::new()?,
            hathitrust: HathiTrust::new()?,
        })
    }

    pub fn with_contact(&self, contact: Option<&str>) -> Self {
        Self {
            ol: self.ol.with_contact(contact),
            ..self.clone()
        }
    }

    pub fn open_library(&self) -> &OpenLibrary {
        &self.ol
    }

    pub fn inventaire(&self) -> &Inventaire {
        &self.inventaire
    }

    pub(crate) fn client(&self, provider: Provider) -> Option<&dyn Source> {
        match provider {
            Provider::OpenLibrary => Some(&self.ol),
            Provider::Inventaire => Some(&self.inventaire),
            Provider::LibraryOfCongress => Some(&self.loc),
            Provider::GermanNationalLibrary => Some(&self.dnb),
            Provider::FrenchNationalLibrary => Some(&self.bnf),
            Provider::Crossref => Some(&self.crossref),
            Provider::HathiTrust => Some(&self.hathitrust),
            Provider::ByHand => None,
        }
    }

    pub fn ask(&self, provider: Provider, query: &Query) -> Answer {
        let Some(client) = self.client(provider) else {
            return Answer::Failed(Error::Invalid(format!(
                "{} isn't a source to search",
                provider.name()
            )));
        };
        if query.is_empty() {
            return Answer::Found(vec![]);
        }
        if let Some(why) = client.cant_search(query) {
            return Answer::Skipped(why);
        }
        match client.search(query) {
            Ok(found) => Answer::Found(found),
            Err(e) => {
                log::warn!("{} search failed: {e}", provider.name());
                Answer::Failed(e)
            }
        }
    }

    pub fn search(&self, query: &Query, providers: &[Provider]) -> Search {
        let mut search = Search::new(providers);
        let answers: Vec<(Provider, Answer)> = std::thread::scope(|s| {
            let asked: Vec<_> = search
                .asked()
                .iter()
                .map(|&p| (p, s.spawn(move || self.ask(p, query))))
                .collect();
            asked
                .into_iter()
                .map(|(p, handle)| {
                    let answer = handle.join().unwrap_or_else(|_| {
                        Answer::Failed(Error::Invalid(format!("the {} search stopped", p.name())))
                    });
                    (p, answer)
                })
                .collect()
        });
        for (p, answer) in answers {
            search.record(p, answer);
        }
        search
    }

    pub fn thumbnail(&self, url: &str) -> Result<Option<Vec<u8>>> {
        let Some(client) = self.image_owner(url) else {
            return Err(Error::Invalid("that isn't a search result's cover".into()));
        };
        self.ol.thumbnails.get_or_fetch(url, || {
            openlibrary::thumbnail_of(client.fetch_image_capped(url, MAX_THUMBNAIL_BYTES)?)
        })
    }

    pub fn fetch_image(&self, url: &str) -> Result<Option<(Vec<u8>, String)>> {
        match self.image_owner(url) {
            Some(client) => client.fetch_image_capped(url, MAX_BODY_BYTES),
            None => self.ol.fetch_image(url),
        }
    }

    fn image_owner(&self, url: &str) -> Option<&dyn Source> {
        Provider::ALL
            .into_iter()
            .filter_map(|p| self.client(p))
            .find(|c| c.owns_image(url))
    }

    pub fn details(&self, picked: NewBook) -> NewBook {
        let provider = picked.provider;
        let isbn = picked.isbn.as_deref().and_then(plain_isbn);
        let fillers: Vec<Provider> = [Provider::Inventaire, Provider::OpenLibrary]
            .into_iter()
            .filter(|&p| p != provider && (p == Provider::Inventaire || !provider.is_usual()))
            .collect();
        let gaps =
            |b: &NewBook| b.page_count.is_none() || b.publisher.is_none() || b.cover_url.is_none();
        let (mut picked, found) = std::thread::scope(|s| {
            let others = isbn.filter(|_| gaps(&picked)).map(|isbn| {
                s.spawn(move || {
                    let query = Query::new(SearchBy::Isbn, &isbn);
                    fillers
                        .iter()
                        .filter_map(|&p| self.client(p))
                        .filter_map(|c| {
                            c.first(&query).unwrap_or_else(|e| {
                                log::warn!("ISBN lookup failed: {e}");
                                None
                            })
                        })
                        .collect::<Vec<_>>()
                })
            });
            let picked = match self.client(provider) {
                Some(client) => client.details(picked),
                None => picked,
            };
            let found = others
                .map(|h| h.join().unwrap_or_default())
                .unwrap_or_default();
            (picked, found)
        });
        for other in &found {
            fill_edition_gaps(&mut picked, other);
        }
        picked
    }

    pub fn refresh(&self, book: &Book) -> Result<Option<BookUpdate>> {
        match self.client(book.source()) {
            Some(client) => client.refresh(book),
            None => Ok(None),
        }
    }

    pub fn best_match(&self, provider: Provider, book: &Book) -> Result<Option<NewBook>> {
        let Some(client) = self.client(provider) else {
            return Err(Error::Invalid(format!(
                "{} isn't a source to update from",
                provider.name()
            )));
        };
        let found = if book.source() == provider {
            best_in(client, book)?
        } else {
            let mut other = book.clone();
            other.external_id.clear();
            best_in(client, &other)?
        };
        Ok(found.map(|b| client.details(b)))
    }
}

#[derive(Debug)]
pub enum Answer {
    Found(Vec<NewBook>),
    Skipped(CantSearch),
    Failed(Error),
}

#[derive(Debug)]
pub enum SourceState<'a> {
    Searching,
    Found(usize),
    NothingFound,
    Skipped(CantSearch),
    Unavailable(&'a Error),
}

impl PartialEq for SourceState<'_> {
    fn eq(&self, other: &Self) -> bool {
        use SourceState::*;
        match (self, other) {
            (Searching, Searching) | (NothingFound, NothingFound) => true,
            (Found(a), Found(b)) => a == b,
            (Skipped(a), Skipped(b)) => a == b,
            (Unavailable(a), Unavailable(b)) => a.to_string() == b.to_string(),
            _ => false,
        }
    }
}

#[derive(Debug)]
pub struct Search {
    asked: Vec<Provider>,
    answers: Vec<Option<Answer>>,
}

impl Search {
    pub fn new(providers: &[Provider]) -> Self {
        let mut asked: Vec<Provider> = Provider::ALL
            .into_iter()
            .filter(|p| providers.contains(p))
            .collect();
        if asked.is_empty() {
            asked = Provider::usual();
        }
        let answers = asked.iter().map(|_| None).collect();
        Self { asked, answers }
    }

    pub fn asked(&self) -> &[Provider] {
        &self.asked
    }

    pub fn record(&mut self, provider: Provider, answer: Answer) {
        if let Some(i) = self.asked.iter().position(|&p| p == provider) {
            self.answers[i] = Some(answer);
        }
    }

    pub fn state(&self, provider: Provider) -> Option<SourceState<'_>> {
        let i = self.asked.iter().position(|&p| p == provider)?;
        Some(match &self.answers[i] {
            None => SourceState::Searching,
            Some(Answer::Found(books)) if books.is_empty() => SourceState::NothingFound,
            Some(Answer::Found(books)) => SourceState::Found(books.len()),
            Some(Answer::Skipped(why)) => SourceState::Skipped(*why),
            Some(Answer::Failed(e)) => SourceState::Unavailable(e),
        })
    }

    pub fn states(&self) -> Vec<(Provider, SourceState<'_>)> {
        self.asked
            .iter()
            .filter_map(|&p| self.state(p).map(|s| (p, s)))
            .collect()
    }

    pub fn is_finished(&self) -> bool {
        self.answers.iter().all(Option::is_some)
    }

    pub fn failures(&self) -> Vec<(Provider, &Error)> {
        self.states()
            .into_iter()
            .filter_map(|(p, s)| match s {
                SourceState::Unavailable(e) => Some((p, e)),
                _ => None,
            })
            .collect()
    }

    pub fn results(&self) -> Vec<NewBook> {
        let lists: Vec<Vec<NewBook>> = self
            .answers
            .iter()
            .map(|a| match a {
                Some(Answer::Found(books)) => books.clone(),
                _ => vec![],
            })
            .collect();
        merge(lists)
    }

    pub fn into_result(mut self) -> Result<Self> {
        let all_failed = !self.answers.is_empty()
            && self
                .answers
                .iter()
                .all(|a| matches!(a, Some(Answer::Failed(_))));
        if all_failed {
            if let Some(Answer::Failed(e)) = self.answers.swap_remove(0) {
                return Err(e);
            }
        }
        Ok(self)
    }
}

pub fn merge(lists: Vec<Vec<NewBook>>) -> Vec<NewBook> {
    let mut out: Vec<NewBook> = vec![];
    let mut from: Vec<Vec<Provider>> = vec![];
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut lists: Vec<std::vec::IntoIter<NewBook>> =
        lists.into_iter().map(Vec::into_iter).collect();
    loop {
        let row: Vec<NewBook> = lists.iter_mut().filter_map(Iterator::next).collect();
        if row.is_empty() {
            return out;
        }
        for book in row {
            let keys = merge_keys(&book);
            let at = keys
                .iter()
                .filter_map(|k| seen.get(k).copied())
                .find(|&at| !from[at].contains(&book.provider));
            match at {
                Some(at) => {
                    from[at].push(book.provider);
                    let kept = &mut out[at];
                    if book.filled() > kept.filled() {
                        let earlier = std::mem::replace(kept, book);
                        fill_gaps(kept, &earlier);
                    } else {
                        fill_gaps(kept, &book);
                    }
                    for k in merge_keys(&out[at]) {
                        seen.entry(k).or_insert(at);
                    }
                }
                None => {
                    for k in keys {
                        seen.entry(k).or_insert(out.len());
                    }
                    from.push(vec![book.provider]);
                    out.push(book);
                }
            }
        }
    }
}

fn merge_keys(book: &NewBook) -> Vec<String> {
    let mut keys = vec![];
    if let Some(isbn) = book.isbn.as_deref().and_then(isbn_key) {
        keys.push(format!("isbn:{isbn}"));
    }
    if book.provider == Provider::OpenLibrary {
        let own = [
            book.external_id.strip_prefix("/works/"),
            book.edition_key
                .as_deref()
                .and_then(|k| k.strip_prefix("/books/")),
        ];
        keys.extend(own.into_iter().flatten().map(|id| format!("ol:{id}")));
    }
    keys.extend(book.open_library_ids.iter().map(|id| format!("ol:{id}")));
    keys
}

fn fill_gaps(book: &mut NewBook, other: &NewBook) {
    fn take<T: Clone>(mine: &mut Option<T>, theirs: &Option<T>) {
        if mine.is_none() {
            mine.clone_from(theirs);
        }
    }
    take(&mut book.subtitle, &other.subtitle);
    take(&mut book.author, &other.author);
    take(&mut book.isbn, &other.isbn);
    if book.description.is_none() && other.description.is_some() {
        book.description = other.description.clone();
        book.description_from = Some(other.description_source());
    }
    take(&mut book.published_date, &other.published_date);
    fill_edition_gaps(book, other);
    for id in &other.open_library_ids {
        if !book.open_library_ids.contains(id) {
            book.open_library_ids.push(id.clone());
        }
    }
}

fn fill_edition_gaps(book: &mut NewBook, other: &NewBook) {
    if book.page_count.is_none() {
        book.page_count = other.page_count;
    }
    if book.publisher.is_none() {
        book.publisher.clone_from(&other.publisher);
    }
    if book.cover_url.is_none() && other.cover_url.is_some() {
        book.cover_url.clone_from(&other.cover_url);
        book.thumbnail_url.clone_from(&other.thumbnail_url);
        book.cover_id = other.cover_id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_filled_from_another_source_keeps_its_origin() {
        let mut found = book(Provider::Inventaire, "wd:Q1", Some("9780441013593"));
        let mut other = book(
            Provider::GermanNationalLibrary,
            "dnb:1",
            Some("9780441013593"),
        );
        other.description = Some("A library's abstract.".into());
        fill_gaps(&mut found, &other);
        assert_eq!(found.description.as_deref(), Some("A library's abstract."));
        assert_eq!(found.description_source(), Provider::GermanNationalLibrary);

        let mut own = book(Provider::Inventaire, "wd:Q2", None);
        own.description = Some("Its own text.".into());
        fill_gaps(&mut own, &other);
        assert_eq!(own.description_source(), Provider::Inventaire);
    }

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

    fn fixture(name: &str) -> serde_json::Value {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn results_take_turns_best_first() {
        let ol = vec![
            book(Provider::OpenLibrary, "o1", None),
            book(Provider::OpenLibrary, "o2", None),
            book(Provider::OpenLibrary, "o3", None),
        ];
        let inv = vec![book(Provider::Inventaire, "i1", None)];
        let loc = vec![
            book(Provider::LibraryOfCongress, "l1", None),
            book(Provider::LibraryOfCongress, "l2", None),
        ];
        assert_eq!(
            ids(&merge(vec![ol.clone(), inv.clone(), loc])),
            ["o1", "i1", "l1", "o2", "l2", "o3"]
        );
        assert_eq!(ids(&merge(vec![vec![], inv])), ["i1"]);
        assert_eq!(ids(&merge(vec![ol, vec![]])), ["o1", "o2", "o3"]);
    }

    #[test]
    fn a_book_two_sources_found_is_listed_once_with_both_details() {
        let mut fuller = book(Provider::Inventaire, "i1", Some("0441013597"));
        fuller.publisher = Some("Ace".into());
        fuller.page_count = Some(896);
        let mut dune = book(Provider::OpenLibrary, "o1", Some("978-0-441-01359-3"));
        dune.cover_url = Some("https://covers.openlibrary.org/b/id/1-M.jpg".into());
        let ol = vec![
            dune,
            book(Provider::OpenLibrary, "o2", Some("9780441172697")),
            book(Provider::OpenLibrary, "o3", Some("9780441172697")),
        ];
        let inv = vec![
            fuller,
            book(Provider::Inventaire, "i2", Some("9780441172697")),
            book(Provider::Inventaire, "i3", Some("not an isbn")),
            book(Provider::Inventaire, "i4", None),
        ];
        let merged = merge(vec![ol, inv]);
        assert_eq!(ids(&merged), ["i1", "o2", "o3", "i3", "i4"]);
        assert_eq!(merged[0].provider, Provider::Inventaire);
        assert!(merged[0].cover_url.is_some(), "filled from Open Library's");
        assert_eq!(merged[1].provider, Provider::OpenLibrary);
    }

    #[test]
    fn fixtures_merge_by_open_library_work() {
        let ol = openlibrary::parse_search(&fixture("halo-search.json"));
        let mut found = inventaire::Entities::default();
        for name in [
            "inventaire-isbn-halo.json",
            "inventaire-work-halo.json",
            "inventaire-labels.json",
        ] {
            found.add(&fixture(name));
        }
        let inv = inventaire::book_of(&found, "isbn:9781476796703").unwrap();
        assert_eq!(ol[0].external_id, "/works/OL21163022W");
        let n_ol = ol.len();
        let merged = merge(vec![ol, vec![inv]]);
        assert_eq!(merged.len(), n_ol, "one book both found");
        let halo = &merged[0];
        assert_eq!(halo.external_id, "/works/OL21163022W");
        assert!(halo.page_count.is_some());
        assert!(halo.open_library_ids.contains(&"OL33532221M".to_owned()));
    }

    #[test]
    fn the_halo_search_lists_only_halo() {
        let query = Query::anything("halo new blood");
        let words = query.words();
        let hits = inventaire::search_hits(&fixture("inventaire-search-halo.json"), &words);
        assert!(!hits.is_empty(), "titles with \"new\" or \"blood\"");
        let unrelated = NewBook {
            title: "Blood of Elves".into(),
            author: Some("Andrzej Sapkowski".into()),
            ..NewBook::default()
        };
        assert!(!inventaire::is_relevant(&words, &unrelated));
        let ol = openlibrary::parse_search(&fixture("halo-search.json"));
        let merged = merge(vec![ol.clone(), vec![]]);
        assert_eq!(ids(&merged), ids(&ol));
    }

    #[test]
    fn each_source_has_its_own_state() {
        let mut search = Search::new(&[
            Provider::HathiTrust,
            Provider::OpenLibrary,
            Provider::Inventaire,
        ]);
        assert_eq!(
            search.asked(),
            [
                Provider::OpenLibrary,
                Provider::Inventaire,
                Provider::HathiTrust
            ],
            "in the usual order"
        );
        assert!(!search.is_finished());
        assert_eq!(
            search.state(Provider::OpenLibrary),
            Some(SourceState::Searching)
        );
        search.record(
            Provider::Inventaire,
            Answer::Found(vec![book(Provider::Inventaire, "i1", None)]),
        );
        assert_eq!(ids(&search.results()), ["i1"], "results as they come");
        search.record(Provider::HathiTrust, Answer::Skipped(CantSearch::NeedsIsbn));
        search.record(
            Provider::OpenLibrary,
            Answer::Failed(Error::Invalid("offline".into())),
        );
        search.record(Provider::Crossref, Answer::Found(vec![]));
        assert!(search.is_finished());
        assert_eq!(
            search.state(Provider::Inventaire),
            Some(SourceState::Found(1))
        );
        assert_eq!(
            search.state(Provider::HathiTrust),
            Some(SourceState::Skipped(CantSearch::NeedsIsbn))
        );
        assert_eq!(search.state(Provider::Crossref), None, "not asked");
        assert_eq!(search.failures().len(), 1);
        assert!(search.into_result().is_ok(), "one source answered");

        let mut offline = Search::new(&[]);
        assert_eq!(offline.asked(), Provider::usual());
        for p in Provider::usual() {
            offline.record(p, Answer::Failed(Error::Invalid(format!("{p:?}"))));
        }
        let e = offline.into_result().unwrap_err();
        assert_eq!(e.user_message(), "OpenLibrary.", "the first one's error");

        let mut nothing = Search::new(&[Provider::Crossref]);
        nothing.record(Provider::Crossref, Answer::Found(vec![]));
        assert_eq!(
            nothing.state(Provider::Crossref),
            Some(SourceState::NothingFound)
        );
    }

    #[test]
    fn a_query_knows_its_isbn() {
        assert_eq!(
            Query::anything(" 978-0-441-01359-3 ").isbn().as_deref(),
            Some("9780441013593")
        );
        assert_eq!(
            Query::new(SearchBy::Isbn, "0441013597").isbn().as_deref(),
            Some("0441013597")
        );
        assert_eq!(Query::new(SearchBy::Title, "9780441013593").isbn(), None);
        assert_eq!(Query::anything("dune").isbn(), None);
        let q = Query::title_and_author("Dune", Some(" Frank Herbert "));
        assert_eq!(q.author.as_deref(), Some("Frank Herbert"));
        assert_eq!(q.words(), ["dune", "frank", "herbert"]);
        assert_eq!(Query::title_and_author("Dune", Some("  ")).author, None);
    }

    #[test]
    fn thumbnails_come_only_from_cover_hosts() {
        let sources = Sources::new().unwrap();
        for bad in [
            "https://evil.example/x.jpg",
            "http://covers.openlibrary.org/b/id/1-M.jpg",
            "https://openlibrary.org/b/id/1-M.jpg",
            "https://covers.openlibrary.org:444/b/id/1-M.jpg",
            "https://commons.wikimedia.org/wiki/Special:FilePath/Dune.jpg",
            "file:///etc/passwd",
            "",
        ] {
            assert!(sources.thumbnail(bad).is_err(), "{bad}");
        }
        let ol = openlibrary::cover_url(7);
        let inv =
            "https://inventaire.io/img/entities/128x192/a936e0978d400fb13e0c0a2527d345a56b799e54";
        sources.ol.thumbnails.keep(&ol, Some(vec![1, 2, 3]));
        sources.ol.thumbnails.keep(inv, None);
        let other = sources.with_contact(Some("me@example.com"));
        assert_eq!(other.thumbnail(&ol).unwrap(), Some(vec![1, 2, 3]));
        assert_eq!(other.thumbnail(inv).unwrap(), None);
        assert_eq!(
            other.open_library().search_thumbnail(7).unwrap(),
            Some(vec![1, 2, 3])
        );
    }

    #[test]
    fn a_search_of_nothing_asks_nobody() {
        let search = Sources::new()
            .unwrap()
            .search(&Query::anything("  "), &Provider::ALL);
        assert!(search.is_finished());
        assert!(search.results().is_empty() && search.failures().is_empty());
        assert_eq!(search.asked().len(), Provider::ALL.len());
    }

    #[test]
    fn by_hand_is_no_source() {
        let sources = Sources::new().unwrap();
        assert!(sources.client(Provider::ByHand).is_none());
        assert!(matches!(
            sources.ask(Provider::ByHand, &Query::anything("dune")),
            Answer::Failed(_)
        ));
        assert!(Search::new(&[Provider::ByHand]).asked() == Provider::usual());
    }
}
