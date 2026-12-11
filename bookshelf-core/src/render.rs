use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        runs: Vec<Run>,
    },
    Paragraph {
        runs: Vec<Run>,
    },
    ListItem {
        depth: usize,
        marker: Marker,
        runs: Vec<Run>,
        loose: bool,
    },
    ItemText {
        runs: Vec<Run>,
    },
    ListEnd {
        depth: usize,
    },
    CodeBlock {
        text: String,
    },
    Html {
        text: String,
    },
    Rule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    Bullet,
    Number(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub styles: Vec<Style>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Strike,
    Code,
}

impl Run {
    pub fn has(&self, style: Style) -> bool {
        self.styles.contains(&style)
    }
}

pub fn blocks(md: &str) -> Vec<Block> {
    let mut b = Builder::default();
    for event in Parser::new_ext(md, Options::ENABLE_STRIKETHROUGH) {
        b.event(event);
    }
    b.flush_bare();
    b.blocks
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    runs: Vec<Run>,
    styles: Vec<Style>,
    opened: Vec<usize>,
    kept: usize,
    lists: Vec<Option<u64>>,
    item_open: bool,
    para_in_item: bool,
    raw: Option<String>,
}

impl Builder {
    fn event(&mut self, event: Event) {
        match event {
            Event::Start(Tag::Strong) => self.open(Style::Bold),
            Event::Start(Tag::Emphasis) => self.open(Style::Italic),
            Event::Start(Tag::Strikethrough) => self.open(Style::Strike),
            Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough) => self.close(),
            Event::Start(Tag::Paragraph) => {
                self.flush_bare();
                self.para_in_item = self.item_open;
                self.item_open = false;
            }
            Event::End(TagEnd::Paragraph) => {
                let runs = std::mem::take(&mut self.runs);
                if std::mem::take(&mut self.para_in_item) {
                    if let Some(Block::ListItem {
                        runs: item, loose, ..
                    }) = self.blocks.last_mut()
                    {
                        append(item, runs);
                        *loose = true;
                    }
                } else {
                    self.blocks.push(Block::Paragraph { runs });
                }
            }
            Event::Start(Tag::Heading { .. }) => self.start_block(),
            Event::End(TagEnd::Heading(level)) => {
                let runs = std::mem::take(&mut self.runs);
                self.blocks.push(Block::Heading {
                    level: heading_level(level),
                    runs,
                });
            }
            Event::Start(Tag::List(start)) => {
                self.start_block();
                self.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                self.flush_bare();
                self.item_open = false;
                self.lists.pop();
                self.blocks.push(Block::ListEnd {
                    depth: self.lists.len(),
                });
            }
            Event::Start(Tag::Item) => {
                self.flush_bare();
                let depth = self.lists.len().saturating_sub(1);
                let marker = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        Marker::Number(*n - 1)
                    }
                    _ => Marker::Bullet,
                };
                self.blocks.push(Block::ListItem {
                    depth,
                    marker,
                    runs: vec![],
                    loose: false,
                });
                self.item_open = true;
            }
            Event::End(TagEnd::Item) => {
                self.flush_bare();
                self.item_open = false;
            }
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) => {
                self.start_block();
                self.raw = Some(String::new());
            }
            Event::End(TagEnd::CodeBlock) => {
                let text = self.raw.take().unwrap_or_default();
                self.blocks.push(Block::CodeBlock { text });
            }
            Event::End(TagEnd::HtmlBlock) => {
                let text = self.raw.take().unwrap_or_default();
                self.blocks.push(Block::Html { text });
            }
            Event::Rule => {
                self.start_block();
                self.blocks.push(Block::Rule);
            }
            Event::Text(text) | Event::Html(text) => match &mut self.raw {
                Some(raw) => raw.push_str(&text),
                None => self.text(&text, false),
            },
            Event::Code(text) => self.text(&text, true),
            Event::InlineHtml(text) => self.text(&text, false),
            Event::SoftBreak | Event::HardBreak => self.text("\n", false),
            _ => {}
        }
    }

    fn open(&mut self, style: Style) {
        self.styles.push(style);
        self.opened.push(self.runs.len());
    }

    fn close(&mut self) {
        if self.opened.pop() == Some(self.runs.len()) {
            self.push("", self.styles.clone(), false);
        }
        self.styles.pop();
        self.kept = self.kept.min(self.styles.len());
    }

    fn text(&mut self, text: &str, code: bool) {
        let mut styles = self.styles.clone();
        if code {
            styles.push(Style::Code);
        }
        self.push(text, styles, !code);
    }

    fn push(&mut self, text: &str, styles: Vec<Style>, merge: bool) {
        if let Some(last) = self.runs.last_mut() {
            if merge && last.styles == styles && self.kept == styles.len() {
                last.text.push_str(text);
                return;
            }
            if self.kept < shared(&last.styles, &styles) {
                self.runs.push(Run {
                    text: String::new(),
                    styles: styles[..self.kept].to_vec(),
                });
            }
        }
        self.runs.push(Run {
            text: text.to_string(),
            styles,
        });
        self.kept = self.styles.len();
    }

    fn start_block(&mut self) {
        self.flush_bare();
        self.item_open = false;
    }

    fn flush_bare(&mut self) {
        if self.runs.is_empty() {
            return;
        }
        let runs = std::mem::take(&mut self.runs);
        match self.blocks.last_mut() {
            Some(Block::ListItem { runs: item, .. }) if self.item_open => append(item, runs),
            Some(Block::ItemText { runs: more }) => append(more, runs),
            _ => self.blocks.push(Block::ItemText { runs }),
        }
    }
}

fn shared(a: &[Style], b: &[Style]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

fn append(runs: &mut Vec<Run>, more: Vec<Run>) {
    if let (Some(last), Some(first)) = (runs.last(), more.first()) {
        if shared(&last.styles, &first.styles) > 0 {
            runs.push(Run {
                text: String::new(),
                styles: vec![],
            });
        }
    }
    runs.extend(more);
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, styles: &[Style]) -> Run {
        Run {
            text: text.to_string(),
            styles: styles.to_vec(),
        }
    }

    fn plain(text: &str) -> Vec<Run> {
        vec![run(text, &[])]
    }

    #[test]
    fn paragraphs_keep_their_line_breaks() {
        assert_eq!(
            blocks("one\ntwo  \nthree\n\nfour"),
            vec![
                Block::Paragraph {
                    runs: plain("one\ntwo\nthree")
                },
                Block::Paragraph {
                    runs: plain("four")
                },
            ]
        );
    }

    #[test]
    fn styles_nest_in_the_order_written() {
        assert_eq!(
            blocks("***a*** **_b_** ~~`c`~~"),
            vec![Block::Paragraph {
                runs: vec![
                    run("a", &[Style::Italic, Style::Bold]),
                    run(" ", &[]),
                    run("b", &[Style::Bold, Style::Italic]),
                    run(" ", &[]),
                    run("c", &[Style::Strike, Style::Code]),
                ]
            }]
        );
        let r = run("x", &[Style::Bold, Style::Code]);
        assert!(r.has(Style::Bold) && r.has(Style::Code) && !r.has(Style::Italic));
    }

    #[test]
    fn headings_rules_and_code() {
        assert_eq!(
            blocks("# One\n\n### Three\n\n---\n\n```\nlet x = 1;\n```\n"),
            vec![
                Block::Heading {
                    level: 1,
                    runs: plain("One")
                },
                Block::Heading {
                    level: 3,
                    runs: plain("Three")
                },
                Block::Rule,
                Block::CodeBlock {
                    text: "let x = 1;\n".into()
                },
            ]
        );
    }

    #[test]
    fn lists_are_flat_with_depth() {
        assert_eq!(
            blocks("3. a\n4. b\n   - c\n"),
            vec![
                Block::ListItem {
                    depth: 0,
                    marker: Marker::Number(3),
                    runs: plain("a"),
                    loose: false
                },
                Block::ListItem {
                    depth: 0,
                    marker: Marker::Number(4),
                    runs: plain("b"),
                    loose: false
                },
                Block::ListItem {
                    depth: 1,
                    marker: Marker::Bullet,
                    runs: plain("c"),
                    loose: false
                },
                Block::ListEnd { depth: 1 },
                Block::ListEnd { depth: 0 },
            ]
        );
    }

    fn items(md: &str) -> Vec<(usize, Marker, String)> {
        blocks(md)
            .into_iter()
            .filter_map(|b| match b {
                Block::ListItem {
                    depth,
                    marker,
                    runs,
                    ..
                } => Some((
                    depth,
                    marker,
                    runs.iter().map(|r| r.text.as_str()).collect(),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn items_nested_by_the_list_keys_read_as_nested() {
        let b = Marker::Bullet;
        let n = Marker::Number;
        assert_eq!(
            items("- a\n  - b\n    - c\n- d\n"),
            vec![
                (0, b, "a".into()),
                (1, b, "b".into()),
                (2, b, "c".into()),
                (0, b, "d".into())
            ]
        );
        assert_eq!(
            items("1. a\n   1. b\n   2. c\n2. d\n"),
            vec![
                (0, n(1), "a".into()),
                (1, n(1), "b".into()),
                (1, n(2), "c".into()),
                (0, n(2), "d".into())
            ]
        );
        assert_eq!(
            items("10. a\n    - b\n"),
            vec![(0, n(10), "a".into()), (1, b, "b".into())]
        );
        assert_eq!(
            items("1) a\n2) b\n   - c\n"),
            vec![
                (0, n(1), "a".into()),
                (0, n(2), "b".into()),
                (1, b, "c".into())
            ],
            "numbers with a parenthesis"
        );
        assert_eq!(
            items("- a\n\t- b\n"),
            vec![(0, b, "a".into()), (1, b, "b".into())],
            "a tab nests too"
        );
        assert_eq!(items("  - a\n  - b\n").len(), 2);
        assert_eq!(
            items("- [ ] a\n  - [x] b\n"),
            vec![(0, b, "[ ] a".into()), (1, b, "[x] b".into())]
        );
        assert_eq!(
            blocks("- a\n\nafter\n").last(),
            Some(&Block::Paragraph {
                runs: plain("after")
            })
        );
    }

    #[test]
    fn a_loose_items_first_paragraph_is_its_text() {
        assert_eq!(
            blocks("- a\n\n  more\n- b\n"),
            vec![
                Block::ListItem {
                    depth: 0,
                    marker: Marker::Bullet,
                    runs: plain("a"),
                    loose: true
                },
                Block::Paragraph {
                    runs: plain("more")
                },
                Block::ListItem {
                    depth: 0,
                    marker: Marker::Bullet,
                    runs: plain("b"),
                    loose: true
                },
                Block::ListEnd { depth: 0 },
            ]
        );
    }

    #[test]
    fn html_is_kept_as_text() {
        assert_eq!(
            blocks("I <3 <b>this</b>\n\n<div>\nhi\n</div>\n"),
            vec![
                Block::Paragraph {
                    runs: plain("I <3 <b>this</b>")
                },
                Block::Html {
                    text: "<div>\nhi\n</div>\n".into()
                },
            ]
        );
    }

    #[test]
    fn an_empty_span_keeps_a_run() {
        assert_eq!(
            blocks("*![](x.png)*"),
            vec![Block::Paragraph {
                runs: vec![run("", &[Style::Italic])]
            }]
        );
    }

    #[test]
    fn spans_side_by_side_stay_apart() {
        assert_eq!(
            blocks("**a**__b__ *x **c**__d__*"),
            vec![Block::Paragraph {
                runs: vec![
                    run("a", &[Style::Bold]),
                    run("", &[]),
                    run("b", &[Style::Bold]),
                    run(" ", &[]),
                    run("x ", &[Style::Italic]),
                    run("c", &[Style::Italic, Style::Bold]),
                    run("", &[Style::Italic]),
                    run("d", &[Style::Italic, Style::Bold]),
                ]
            }]
        );
    }
}
