use std::collections::HashMap;

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};

use crate::edits::BookField;
use crate::history::ChangeKind;
use crate::models::{format_date, Editor, Editors, Milestone, SummaryWithBook};

pub const NOTHING_WRITTEN: &str = "Nothing written yet.";

#[derive(Debug, Clone)]
pub struct ShelfView<'a> {
    pub rows: Vec<ShelfRow<'a>>,
    pub total: usize,
    pub this_year: usize,
    pub count_line: String,
}

#[derive(Debug, Clone)]
pub enum ShelfRow<'a> {
    Year(YearHeading),
    Entry(ShelfEntry<'a>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearHeading {
    pub year: i32,
    pub count: usize,
    pub count_label: String,
}

#[derive(Debug, Clone)]
pub struct ShelfEntry<'a> {
    pub item: &'a SummaryWithBook,
    pub meta: String,
    pub excerpt: String,
    pub empty_note: Option<&'static str>,
    pub haystack: String,
}

pub fn shelf_view<'a, Tz: TimeZone>(
    entries: &'a [SummaryWithBook],
    milestone: Milestone,
    date_format: &str,
    today: NaiveDate,
    tz: &Tz,
) -> ShelfView<'a> {
    let by_year = milestone == Milestone::Finished;
    let year_of = |item: &SummaryWithBook| item.summary.finished_on.map(|d| d.year());
    let mut per_year: HashMap<i32, usize> = HashMap::new();
    if by_year {
        for year in entries.iter().filter_map(year_of) {
            *per_year.entry(year).or_default() += 1;
        }
    }

    let mut rows = Vec::with_capacity(entries.len() + per_year.len());
    let mut current = None;
    for item in entries {
        if by_year && year_of(item) != current {
            current = year_of(item);
            if let Some(year) = current {
                let count = per_year[&year];
                rows.push(ShelfRow::Year(YearHeading {
                    year,
                    count,
                    count_label: books(count),
                }));
            }
        }
        let excerpt = excerpt(&item.summary.body);
        let empty_note =
            (excerpt.is_empty() && milestone != Milestone::Eventually).then_some(NOTHING_WRITTEN);
        rows.push(ShelfRow::Entry(ShelfEntry {
            item,
            meta: meta_line(item, milestone, date_format, today, tz),
            excerpt,
            empty_note,
            haystack: haystack(item),
        }));
    }

    let total = entries.len();
    let this_year = per_year.get(&today.year()).copied().unwrap_or(0);
    ShelfView {
        rows,
        total,
        this_year,
        count_line: count_line(total, this_year),
    }
}

pub fn books(n: usize) -> String {
    if n == 1 {
        "1 book".to_string()
    } else {
        format!("{n} books")
    }
}

pub fn count_line(total: usize, this_year: usize) -> String {
    if this_year > 0 {
        format!("{} · {this_year} this year", books(total))
    } else {
        books(total)
    }
}

pub fn meta_line<Tz: TimeZone>(
    item: &SummaryWithBook,
    milestone: Milestone,
    date_format: &str,
    today: NaiveDate,
    tz: &Tz,
) -> String {
    let s = &item.summary;
    let mut parts: Vec<String> = vec![];
    match milestone {
        Milestone::Finished => {
            if let Some(d) = s.finished_on {
                parts.push(format!("Finished {}", format_date(date_format, d)));
            }
            if let Some(n) = s.days_to_complete {
                parts.push(if n == 1 {
                    "1 day".into()
                } else {
                    format!("{n} days")
                });
            }
        }
        Milestone::Reading => {
            if let Some(d) = s.started_on {
                parts.push(format!("Started {}", format_date(date_format, d)));
                let day = (today - d).num_days() + 1;
                if day >= 1 {
                    parts.push(format!("day {day}"));
                }
            }
        }
        Milestone::Eventually => {
            let added = local_date(s.created_at, tz);
            parts.push(format!("Added {}", format_date(date_format, added)));
        }
    }
    parts.join(" · ")
}

fn local_date<Tz: TimeZone>(at: DateTime<Utc>, tz: &Tz) -> NaiveDate {
    at.with_timezone(tz).date_naive()
}

pub fn edited_line<Tz: TimeZone>(
    who: &Editors,
    fields: &[BookField],
    edited_at: DateTime<Utc>,
    date_format: &str,
    tz: &Tz,
) -> String {
    if fields.is_empty() {
        return String::new();
    }
    let names: Vec<&str> = fields.iter().map(|f| f.label()).collect();
    let day = format_date(date_format, local_date(edited_at, tz));
    let who = match who {
        Editors::One(Editor::Someone) => "Changed".to_owned(),
        Editors::One(one) => format!("{} changed", capitalized(&person(one))),
        Editors::Many(many) => format!("{} changed", capitalized(&people(many))),
    };
    format!("{who}: {} · {day}", names.join(", "))
}

pub fn change_line(who: &Editor, kind: ChangeKind, fields: &[BookField]) -> String {
    let who = capitalized(&person(who));
    let names: Vec<&str> = fields.iter().map(|f| f.label()).collect();
    match kind {
        ChangeKind::Edited => format!("{who} changed {}", names.join(", ")),
        ChangeKind::Updated(source) => {
            format!("{who} took {} from {}", names.join(", "), source.name())
        }
        ChangeKind::AddedByHand => format!("{who} added this book by hand"),
    }
}

pub fn change_day<Tz: TimeZone>(at: DateTime<Utc>, date_format: &str, tz: &Tz) -> String {
    format_date(date_format, local_date(at, tz))
}

fn person(who: &Editor) -> String {
    match who {
        Editor::You => "you".to_owned(),
        Editor::Named(name) => name.clone(),
        Editor::Someone => "someone".to_owned(),
    }
}

fn people(who: &[Editor]) -> String {
    let names: Vec<String> = distinct(who).into_iter().map(person).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn distinct(who: &[Editor]) -> Vec<&Editor> {
    let mut out: Vec<&Editor> = Vec::new();
    for one in who {
        if !out.contains(&one) {
            out.push(one);
        }
    }
    out
}

fn only_one(who: &[Editor]) -> Option<&Editor> {
    match distinct(who).as_slice() {
        [one] => Some(one),
        _ => None,
    }
}

pub fn edit_mark(who: &Editor) -> String {
    match who {
        Editor::You => "✎ Your edit".to_owned(),
        Editor::Named(name) => format!("✎ {name}’s edit"),
        Editor::Someone => "✎ Edited".to_owned(),
    }
}

pub fn replace_warning(edits: &[(String, Editor)]) -> Option<String> {
    let n = edits.len();
    let list = edits
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let who: Vec<Editor> = edits.iter().map(|(_, who)| who.clone()).collect();
    Some(match (only_one(&who), n) {
        (_, 0) => return None,
        (Some(Editor::You), 1) => format!("This replaces your edit: {list}."),
        (Some(Editor::You), _) => format!("This replaces {n} of your edits: {list}."),
        (Some(Editor::Named(name)), 1) => format!("This replaces {name}’s edit: {list}."),
        (Some(Editor::Named(name)), _) => {
            format!("This replaces {n} of {name}’s edits: {list}.")
        }
        (Some(Editor::Someone), 1) => format!("This replaces an edit: {list}."),
        (Some(Editor::Someone), _) => format!("This replaces {n} edits: {list}."),
        (None, _) => format!("This replaces {n} edits by {}: {list}.", people(&who)),
    })
}

pub fn replace_button(who: &[Editor], ticked: usize) -> String {
    let replaced = who.len();
    let whose = match only_one(who) {
        Some(Editor::You) => "my ".to_owned(),
        Some(Editor::Named(name)) => format!("{name}’s "),
        Some(Editor::Someone) => "the ".to_owned(),
        None => format!("{replaced} "),
    };
    match (ticked, replaced) {
        (0, _) => "Nothing ticked".to_owned(),
        (n, 0) => format!("Use {n} ticked"),
        (n, 1) => format!("Replace {whose}edit and use {n}"),
        (n, _) => format!("Replace {whose}edits and use {n}"),
    }
}

pub fn replace_tail(who: &[Editor]) -> String {
    let what = match only_one(who) {
        Some(Editor::You) => "What you wrote".to_owned(),
        Some(Editor::Named(name)) => format!("What {name} wrote"),
        _ => "What was written".to_owned(),
    };
    format!("{what} there will be gone, though you can always edit it again.")
}

pub fn excerpt(body: &str) -> String {
    let mut text = String::new();
    let mut headings = String::new();
    for line in body.lines() {
        let line = line.trim();
        if let Some(title) = heading_text(line) {
            headings.push_str(title);
            headings.push(' ');
        } else if !is_rule(line) {
            text.push_str(without_block_marks(line));
            text.push(' ');
        }
    }
    let source = if text.trim().is_empty() {
        &headings
    } else {
        &text
    };
    let cleaned: String = source
        .chars()
        .filter(|c| !matches!(c, '*' | '#' | '>' | '`' | '\\'))
        .collect();
    let flat = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 160 {
        let cut: String = flat.chars().take(160).collect();
        format!("{}…", cut.trim_end())
    } else {
        flat
    }
}

fn heading_text(line: &str) -> Option<&str> {
    let level = line.bytes().take_while(|&b| b == b'#').count();
    let rest = &line[level..];
    ((1..=6).contains(&level) && (rest.is_empty() || rest.starts_with([' ', '\t'])))
        .then(|| rest.trim())
}

fn is_rule(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| !c.is_whitespace());
    let Some(first) = marks.next() else {
        return false;
    };
    matches!(first, '-' | '*' | '_' | '=')
        && marks.clone().all(|c| c == first)
        && marks.count() >= 2
}

fn without_block_marks(mut line: &str) -> &str {
    loop {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        let rest = if let Some(rest) = line.strip_prefix('>') {
            rest
        } else if let Some(rest) = line
            .strip_prefix(['-', '*', '+'])
            .filter(|r| r.starts_with([' ', '\t']))
        {
            rest
        } else if let Some(rest) = line[digits..]
            .strip_prefix(['.', ')'])
            .filter(|r| (1..=9).contains(&digits) && r.starts_with([' ', '\t']))
        {
            rest
        } else {
            return line;
        };
        line = rest.trim_start();
    }
}

pub fn haystack(item: &SummaryWithBook) -> String {
    let text = format!(
        "{} {} {}",
        item.book.title,
        item.book.author.as_deref().unwrap_or(""),
        item.summary.body
    );
    text.to_lowercase()
}

pub fn query_terms(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

pub fn matches(haystack: &str, terms: &[String]) -> bool {
    terms.iter().all(|word| haystack.contains(word.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Book, Summary};
    use chrono::FixedOffset;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn utc(y: i32, m: u32, day: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, day, h, min, 0).unwrap()
    }

    fn entry(id: &str, started: Option<NaiveDate>, finished: Option<NaiveDate>) -> SummaryWithBook {
        let t = utc(2026, 3, 4, 12, 0);
        SummaryWithBook {
            summary: Summary {
                id: id.into(),
                user_id: "u".into(),
                book_id: "b".into(),
                body: String::new(),
                started_on: started,
                finished_on: finished,
                days_to_complete: None,
                created_at: t,
                updated_at: t,
            },
            book: Book {
                id: "b".into(),
                title: "Dune".into(),
                subtitle: None,
                author: None,
                isbn: None,
                publisher: None,
                description: None,
                published_date: None,
                page_count: None,
                cover_url: None,
                cover_path: None,
                provider: 0,
                external_id: "/works/OL1W".into(),
                created_at: t,
                updated_at: t,
                edited: Default::default(),
                edited_at: None,
                description_from: None,
            },
        }
    }

    fn finished(id: &str, on: Option<NaiveDate>, days: Option<i64>) -> SummaryWithBook {
        let mut e = entry(id, None, on);
        e.summary.days_to_complete = days;
        e
    }

    fn today() -> NaiveDate {
        d(2026, 10, 1)
    }

    fn meta(item: &SummaryWithBook, milestone: Milestone, format: &str) -> String {
        meta_line(item, milestone, format, today(), &Utc)
    }

    #[test]
    fn finished_line() {
        let f = Milestone::Finished;
        let on = Some(d(2026, 9, 5));
        assert_eq!(
            meta(&finished("a", on, Some(10)), f, "long"),
            "Finished Sep 5, 2026 · 10 days"
        );
        assert_eq!(
            meta(&finished("a", on, Some(1)), f, "long"),
            "Finished Sep 5, 2026 · 1 day"
        );
        assert_eq!(
            meta(&finished("a", on, Some(0)), f, "yyyy_mm_dd"),
            "Finished 2026-09-05 · 0 days"
        );
        assert_eq!(
            meta(&finished("a", on, None), f, "dd_mm_yyyy"),
            "Finished 05/09/2026"
        );
        assert_eq!(
            meta(&finished("a", on, None), f, "mm_dd_yyyy"),
            "Finished 09/05/2026"
        );
        assert_eq!(meta(&finished("a", None, Some(3)), f, "long"), "3 days");
        assert_eq!(meta(&finished("a", None, None), f, "long"), "");
    }

    #[test]
    fn reading_line_counts_days_from_one() {
        let r = Milestone::Reading;
        let line = |started| meta(&entry("a", Some(started), None), r, "long");
        assert_eq!(line(d(2026, 9, 20)), "Started Sep 20, 2026 · day 12");
        assert_eq!(line(d(2026, 9, 30)), "Started Sep 30, 2026 · day 2");
        assert_eq!(line(today()), "Started Oct 1, 2026 · day 1");
        assert_eq!(line(d(2025, 12, 31)), "Started Dec 31, 2025 · day 275");
        assert_eq!(line(d(2026, 10, 2)), "Started Oct 2, 2026");
        assert_eq!(meta(&entry("a", None, None), r, "long"), "");
    }

    #[test]
    fn added_line_uses_the_local_date() {
        let added = |created_at, hours: i32| {
            let mut item = entry("a", None, None);
            item.summary.created_at = created_at;
            let tz = FixedOffset::east_opt(hours * 3600).unwrap();
            meta_line(&item, Milestone::Eventually, "long", today(), &tz)
        };
        let late = utc(2026, 3, 4, 23, 30);
        assert_eq!(added(late, 0), "Added Mar 4, 2026");
        assert_eq!(added(late, 1), "Added Mar 5, 2026");
        assert_eq!(added(late, -5), "Added Mar 4, 2026");
        let early = utc(2026, 3, 5, 2, 0);
        assert_eq!(added(early, 0), "Added Mar 5, 2026");
        assert_eq!(added(early, -5), "Added Mar 4, 2026");
    }

    #[test]
    fn edited_line_names_the_fields_and_the_local_day() {
        let at = utc(2026, 12, 10, 23, 30);
        let utc0 = FixedOffset::east_opt(0).unwrap();
        let fields = [BookField::Title, BookField::PublishedDate, BookField::Cover];
        let you = Editors::One(Editor::You);
        assert_eq!(
            edited_line(&you, &fields, at, "long", &utc0),
            "You changed: title, year, cover · Dec 10, 2026"
        );
        let east = FixedOffset::east_opt(3600).unwrap();
        assert_eq!(
            edited_line(&you, &fields[..1], at, "yyyy_mm_dd", &east),
            "You changed: title · 2026-12-11"
        );
        assert_eq!(edited_line(&you, &[], at, "long", &utc0), "");
        let sam = Editors::One(Editor::Named("Sam".into()));
        assert_eq!(
            edited_line(&sam, &fields[..1], at, "long", &utc0),
            "Sam changed: title · Dec 10, 2026"
        );
        assert_eq!(
            edited_line(
                &Editors::One(Editor::Someone),
                &fields[..1],
                at,
                "long",
                &utc0
            ),
            "Changed: title · Dec 10, 2026"
        );
        let two = Editors::Many(vec![Editor::Named("Sam".into()), Editor::You]);
        assert_eq!(two.pill(), "Multiple editors");
        assert_eq!(
            edited_line(&two, &fields[..2], at, "long", &utc0),
            "Sam and you changed: title, year · Dec 10, 2026"
        );
        let three = Editors::Many(vec![
            Editor::You,
            Editor::Named("Ann".into()),
            Editor::Someone,
        ]);
        assert_eq!(
            edited_line(&three, &fields[..1], at, "long", &utc0),
            "You, Ann and someone changed: title · Dec 10, 2026"
        );
    }

    #[test]
    fn history_lines_say_who_did_what() {
        let sam = Editor::Named("Sam".into());
        let fields = [BookField::Author, BookField::Cover];
        assert_eq!(
            change_line(&sam, ChangeKind::Edited, &fields),
            "Sam changed author, cover"
        );
        assert_eq!(
            change_line(
                &Editor::You,
                ChangeKind::Updated(crate::models::Provider::Inventaire),
                &fields[1..]
            ),
            "You took cover from Inventaire"
        );
        assert_eq!(
            change_line(&Editor::Someone, ChangeKind::AddedByHand, &fields),
            "Someone added this book by hand"
        );
        let utc0 = FixedOffset::east_opt(0).unwrap();
        assert_eq!(
            change_day(utc(2026, 12, 10, 23, 30), "long", &utc0),
            "Dec 10, 2026"
        );
    }

    #[test]
    fn update_words_name_whose_edit_it_is() {
        let sam = Editor::Named("Sam".into());
        let one = |who: &Editor| vec![("Cover".to_owned(), who.clone())];
        let two = |who: &Editor| {
            vec![
                ("Cover".to_owned(), who.clone()),
                ("Title".to_owned(), who.clone()),
            ]
        };

        assert_eq!(edit_mark(&Editor::You), "✎ Your edit");
        assert_eq!(edit_mark(&sam), "✎ Sam’s edit");
        assert_eq!(edit_mark(&Editor::Someone), "✎ Edited");

        assert_eq!(replace_warning(&[]), None);
        assert_eq!(
            replace_warning(&one(&Editor::You)).as_deref(),
            Some("This replaces your edit: Cover.")
        );
        assert_eq!(
            replace_warning(&two(&Editor::You)).as_deref(),
            Some("This replaces 2 of your edits: Cover, Title.")
        );
        assert_eq!(
            replace_warning(&one(&sam)).as_deref(),
            Some("This replaces Sam’s edit: Cover.")
        );
        assert_eq!(
            replace_warning(&two(&sam)).as_deref(),
            Some("This replaces 2 of Sam’s edits: Cover, Title.")
        );
        assert_eq!(
            replace_warning(&two(&Editor::Someone)).as_deref(),
            Some("This replaces 2 edits: Cover, Title.")
        );
        let mixed = vec![
            ("Title".to_owned(), Editor::Named("Ann".into())),
            ("Author".to_owned(), sam.clone()),
        ];
        assert_eq!(
            replace_warning(&mixed).as_deref(),
            Some("This replaces 2 edits by Ann and Sam: Title, Author.")
        );

        assert_eq!(
            replace_button(std::slice::from_ref(&sam), 0),
            "Nothing ticked"
        );
        assert_eq!(replace_button(&[], 3), "Use 3 ticked");
        assert_eq!(
            replace_button(&[Editor::You], 2),
            "Replace my edit and use 2"
        );
        assert_eq!(
            replace_button(&[Editor::You, Editor::You], 3),
            "Replace my edits and use 3"
        );
        assert_eq!(
            replace_button(std::slice::from_ref(&sam), 2),
            "Replace Sam’s edit and use 2"
        );
        assert_eq!(
            replace_button(&[Editor::Someone, Editor::Someone], 3),
            "Replace the edits and use 3"
        );
        assert_eq!(
            replace_button(&[Editor::You, sam.clone()], 3),
            "Replace 2 edits and use 3"
        );

        assert!(replace_tail(&[Editor::You]).starts_with("What you wrote there will be gone"));
        assert!(replace_tail(std::slice::from_ref(&sam))
            .starts_with("What Sam wrote there will be gone"));
        assert!(replace_tail(&[Editor::Someone]).starts_with("What was written there"));
        assert!(replace_tail(&[Editor::You, sam]).starts_with("What was written there"));
    }

    #[test]
    fn line_follows_the_shelf_not_the_dates() {
        let item = finished("a", Some(d(2026, 9, 5)), Some(4));
        assert_eq!(meta(&item, Milestone::Reading, "long"), "");
        assert_eq!(
            meta(&item, Milestone::Eventually, "long"),
            "Added Mar 4, 2026"
        );
    }

    #[test]
    fn excerpt_strips_marks_and_flattens() {
        assert_eq!(excerpt(""), "");
        assert_eq!(excerpt("  \n\t "), "");
        assert_eq!(
            excerpt("**Bold** and `code` > quote\\"),
            "Bold and code quote"
        );
        assert_eq!(
            excerpt("_under_ [link](url) C# a>b"),
            "_under_ [link](url) C ab"
        );
    }

    #[test]
    fn excerpt_skips_headings() {
        assert_eq!(
            excerpt("# What stayed with me\n\nThe desert is the real main character."),
            "The desert is the real main character."
        );
        assert_eq!(
            excerpt("Before\n## Middle\n  ###### Deep\nAfter"),
            "Before After"
        );
        assert_eq!(excerpt("#hashtag"), "hashtag");
        assert_eq!(excerpt("####### seven"), "seven");
        assert_eq!(excerpt("# Dune\n\n## Notes\n"), "Dune Notes");
        assert_eq!(excerpt("#\n##   \n"), "");
    }

    #[test]
    fn excerpt_drops_list_quote_and_rule_marks() {
        assert_eq!(
            excerpt("- one\n* two\n+ three\n1. four\n12) five\n> - six\n>> seven"),
            "one two three four five six seven"
        );
        assert_eq!(
            excerpt("Title\n=====\nText\n\n---\n* * *\nMore"),
            "Title Text More"
        );
        assert_eq!(
            excerpt("-5 degrees\n2.5 stars\n1984 - a classic\n**bold** start"),
            "-5 degrees 2.5 stars 1984 - a classic bold start"
        );
    }

    #[test]
    fn excerpt_cuts_at_160_characters() {
        let a = |n| "a".repeat(n);
        assert_eq!(excerpt(&a(160)), a(160));
        assert_eq!(excerpt(&a(161)), format!("{}…", a(160)));
        assert_eq!(excerpt(&format!("{} bcd", a(159))), format!("{}…", a(159)));
        assert_eq!(excerpt(&format!("**{}**", a(160))), a(160));
        assert_eq!(excerpt(&"é".repeat(160)), "é".repeat(160));
        assert_eq!(excerpt(&"é".repeat(161)), format!("{}…", "é".repeat(160)));
        assert_eq!(excerpt(&"📚".repeat(200)), format!("{}…", "📚".repeat(160)));
    }

    #[test]
    fn counts() {
        assert_eq!(books(0), "0 books");
        assert_eq!(books(1), "1 book");
        assert_eq!(books(2), "2 books");
        assert_eq!(count_line(0, 0), "0 books");
        assert_eq!(count_line(1, 0), "1 book");
        assert_eq!(count_line(12, 3), "12 books · 3 this year");
        assert_eq!(count_line(1, 1), "1 book · 1 this year");
    }

    fn headings(view: &ShelfView) -> Vec<String> {
        view.rows
            .iter()
            .map(|row| match row {
                ShelfRow::Year(y) => format!("{} {}", y.year, y.count_label),
                ShelfRow::Entry(e) => e.item.summary.id.clone(),
            })
            .collect()
    }

    #[test]
    fn finished_shelf_is_grouped_by_year() {
        let rows = vec![
            finished("a", Some(d(2026, 9, 5)), None),
            finished("b", Some(d(2026, 1, 2)), None),
            finished("c", Some(d(2025, 12, 31)), None),
            finished("d", Some(d(2023, 6, 1)), None),
        ];
        let view = shelf_view(&rows, Milestone::Finished, "long", today(), &Utc);
        assert_eq!(
            headings(&view),
            [
                "2026 2 books",
                "a",
                "b",
                "2025 1 book",
                "c",
                "2023 1 book",
                "d"
            ]
        );
        assert_eq!(view.total, 4);
        assert_eq!(view.this_year, 2);
        assert_eq!(view.count_line, "4 books · 2 this year");
    }

    #[test]
    fn nothing_finished_this_year() {
        let rows = vec![finished("a", Some(d(2025, 9, 5)), None)];
        let view = shelf_view(&rows, Milestone::Finished, "long", today(), &Utc);
        assert_eq!(view.this_year, 0);
        assert_eq!(view.count_line, "1 book");
        let view = shelf_view(&[], Milestone::Finished, "long", today(), &Utc);
        assert!(view.rows.is_empty());
        assert_eq!(view.count_line, "0 books");
    }

    #[test]
    fn missing_finished_date_gets_no_heading() {
        let rows = vec![
            finished("a", Some(d(2026, 9, 5)), None),
            finished("b", None, None),
            finished("c", Some(d(2026, 1, 2)), None),
        ];
        let view = shelf_view(&rows, Milestone::Finished, "long", today(), &Utc);
        assert_eq!(
            headings(&view),
            ["2026 2 books", "a", "b", "2026 2 books", "c"]
        );
        assert_eq!(view.count_line, "3 books · 2 this year");
    }

    #[test]
    fn other_shelves_have_no_headings() {
        let rows = vec![
            finished("a", Some(d(2026, 9, 5)), None),
            entry("b", Some(d(2026, 9, 1)), None),
        ];
        for milestone in [Milestone::Reading, Milestone::Eventually] {
            let view = shelf_view(&rows, milestone, "long", today(), &Utc);
            assert_eq!(headings(&view), ["a", "b"]);
            assert_eq!(view.this_year, 0);
            assert_eq!(view.count_line, "2 books");
        }
    }

    #[test]
    fn entries_carry_their_text() {
        let mut item = entry("a", Some(d(2026, 9, 30)), None);
        item.summary.body = "**Spice** must flow.".into();
        item.book.author = Some("Frank Herbert".into());
        let blank = entry("b", Some(d(2026, 9, 30)), None);
        let rows = vec![item, blank];

        let view = shelf_view(&rows, Milestone::Reading, "long", today(), &Utc);
        let ShelfRow::Entry(e) = &view.rows[0] else {
            panic!("expected an entry")
        };
        assert_eq!(e.meta, "Started Sep 30, 2026 · day 2");
        assert_eq!(e.excerpt, "Spice must flow.");
        assert_eq!(e.empty_note, None);
        assert_eq!(e.haystack, "dune frank herbert **spice** must flow.");
        let ShelfRow::Entry(e) = &view.rows[1] else {
            panic!("expected an entry")
        };
        assert_eq!(e.excerpt, "");
        assert_eq!(e.empty_note, Some("Nothing written yet."));

        let view = shelf_view(&rows, Milestone::Eventually, "long", today(), &Utc);
        let ShelfRow::Entry(e) = &view.rows[1] else {
            panic!("expected an entry")
        };
        assert_eq!(e.empty_note, None);
    }

    #[test]
    fn haystack_without_author() {
        let mut item = entry("a", None, None);
        item.book.title = "The Left Hand of Darkness".into();
        item.summary.body = "Genly Ai".into();
        assert_eq!(haystack(&item), "the left hand of darkness  genly ai");
    }

    #[test]
    fn search_words() {
        assert_eq!(query_terms(""), Vec::<String>::new());
        assert_eq!(query_terms("   "), Vec::<String>::new());
        assert_eq!(query_terms("  Frank\tHERBERT \n"), ["frank", "herbert"]);
        assert_eq!(query_terms("Élan"), ["élan"]);
    }

    #[test]
    fn search_matches_every_word_anywhere() {
        let hay = "dune frank herbert spice must flow.";
        let m = |q: &str| matches(hay, &query_terms(q));
        assert!(m(""));
        assert!(m("dune"));
        assert!(m("DUNE"));
        assert!(m("herbert dune"));
        assert!(m("spi"));
        assert!(m("flow."));
        assert!(!m("dune asimov"));
        assert!(!m("dune frank herbert spice must flow. extra"));
        assert!(m("must spice"));
    }
}
