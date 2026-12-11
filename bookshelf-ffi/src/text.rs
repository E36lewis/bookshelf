use bookshelf_core::render;
use bookshelf_core::text::{edit, highlight, lists};

use crate::types::count;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum StyleKind {
    Heading,
    Bold,
    Italic,
    Quote,
    Code,
    Strike,
    Syntax,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Record)]
pub struct StyleSpan {
    pub kind: StyleKind,
    pub start: u32,
    pub end: u32,
}

#[uniffi::export]
pub fn markdown_spans(text: String) -> Vec<StyleSpan> {
    use highlight::StyleKind as K;
    highlight::spans_utf16(&text)
        .into_iter()
        .map(|s| StyleSpan {
            kind: match s.kind {
                K::Heading => StyleKind::Heading,
                K::Bold => StyleKind::Bold,
                K::Italic => StyleKind::Italic,
                K::Quote => StyleKind::Quote,
                K::Code => StyleKind::Code,
                K::Strike => StyleKind::Strike,
                K::Syntax => StyleKind::Syntax,
            },
            start: count(s.start),
            end: count(s.end),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FormatAction {
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    Heading { level: u8 },
    Quote,
    Bullets,
    Numbered,
}

impl From<FormatAction> for edit::FormatAction {
    fn from(a: FormatAction) -> Self {
        match a {
            FormatAction::Bold => Self::Bold,
            FormatAction::Italic => Self::Italic,
            FormatAction::Strike => Self::Strike,
            FormatAction::Code => Self::Code,
            FormatAction::Link => Self::Link,
            FormatAction::Heading { level } => Self::Heading(level.clamp(1, 6)),
            FormatAction::Quote => Self::Quote,
            FormatAction::Bullets => Self::Bullets,
            FormatAction::Numbered => Self::Numbered,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct TextEdit {
    pub start: u32,
    pub end: u32,
    pub replacement: String,
    pub new_sel_start: u32,
    pub new_sel_end: u32,
}

#[uniffi::export]
pub fn format_edit(
    text: String,
    sel_start: u32,
    sel_end: u32,
    action: FormatAction,
) -> Option<TextEdit> {
    edit::format_edit_utf16(&text, sel_start as usize, sel_end as usize, action.into())
        .map(TextEdit::from)
}

impl From<edit::TextEdit> for TextEdit {
    fn from(e: edit::TextEdit) -> Self {
        Self {
            start: count(e.start),
            end: count(e.end),
            replacement: e.replacement,
            new_sel_start: count(e.new_sel_start),
            new_sel_end: count(e.new_sel_end),
        }
    }
}

#[uniffi::export]
pub fn format_expands_to_word(action: FormatAction) -> bool {
    edit::FormatAction::from(action).expands_to_word()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ListKey {
    Enter,
    Indent,
    Outdent,
}

#[uniffi::export]
pub fn list_key_edit(text: String, sel_start: u32, sel_end: u32, key: ListKey) -> Option<TextEdit> {
    let key = match key {
        ListKey::Enter => lists::ListKey::Enter,
        ListKey::Indent => lists::ListKey::Indent,
        ListKey::Outdent => lists::ListKey::Outdent,
    };
    lists::list_edit_utf16(&text, sel_start as usize, sel_end as usize, key).map(TextEdit::from)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Block {
    Heading {
        level: u8,
        runs: Vec<Run>,
    },
    Paragraph {
        runs: Vec<Run>,
    },
    ListItem {
        depth: u32,
        marker: ListMarker,
        runs: Vec<Run>,
        loose: bool,
    },
    ItemText {
        runs: Vec<Run>,
    },
    ListEnd {
        depth: u32,
    },
    CodeBlock {
        text: String,
    },
    Html {
        text: String,
    },
    Rule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ListMarker {
    Bullet,
    Number { value: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Run {
    pub text: String,
    pub styles: Vec<RunStyle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum RunStyle {
    Bold,
    Italic,
    Strike,
    Code,
}

impl From<render::Block> for Block {
    fn from(b: render::Block) -> Self {
        use render::Block as B;
        let runs = |runs: Vec<render::Run>| runs.into_iter().map(Run::from).collect();
        match b {
            B::Heading { level, runs: r } => Block::Heading {
                level,
                runs: runs(r),
            },
            B::Paragraph { runs: r } => Block::Paragraph { runs: runs(r) },
            B::ListItem {
                depth,
                marker,
                runs: r,
                loose,
            } => Block::ListItem {
                depth: count(depth),
                marker: match marker {
                    render::Marker::Bullet => ListMarker::Bullet,
                    render::Marker::Number(value) => ListMarker::Number { value },
                },
                runs: runs(r),
                loose,
            },
            B::ItemText { runs: r } => Block::ItemText { runs: runs(r) },
            B::ListEnd { depth } => Block::ListEnd {
                depth: count(depth),
            },
            B::CodeBlock { text } => Block::CodeBlock { text },
            B::Html { text } => Block::Html { text },
            B::Rule => Block::Rule,
        }
    }
}

impl From<render::Run> for Run {
    fn from(r: render::Run) -> Self {
        Self {
            text: r.text,
            styles: r
                .styles
                .into_iter()
                .map(|s| match s {
                    render::Style::Bold => RunStyle::Bold,
                    render::Style::Italic => RunStyle::Italic,
                    render::Style::Strike => RunStyle::Strike,
                    render::Style::Code => RunStyle::Code,
                })
                .collect(),
        }
    }
}

#[uniffi::export]
pub fn render_markdown(text: String) -> Vec<Block> {
    render::blocks(&text).into_iter().map(Block::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_cross_in_utf16() {
        let s = markdown_spans("📚 **b**".into());
        assert_eq!(
            s[0],
            StyleSpan {
                kind: StyleKind::Bold,
                start: 5,
                end: 6
            }
        );
        assert!(s.iter().any(|s| s.kind == StyleKind::Syntax));
    }

    #[test]
    fn format_edits_count_utf16() {
        let e = format_edit("📚 word".into(), 3, 7, FormatAction::Bold).unwrap();
        assert_eq!(
            e,
            TextEdit {
                start: 3,
                end: 7,
                replacement: "**word**".into(),
                new_sel_start: 5,
                new_sel_end: 9,
            }
        );
        let h = format_edit("Title".into(), 0, 0, FormatAction::Heading { level: 2 }).unwrap();
        assert_eq!(h.replacement, "## Title");
        let h = format_edit("T".into(), 9, 99, FormatAction::Heading { level: 0 }).unwrap();
        assert_eq!(h.replacement, "# T");
        let h = format_edit("T".into(), 0, 0, FormatAction::Heading { level: 200 }).unwrap();
        assert_eq!(h.replacement, "###### T");
        assert_eq!(
            format_edit("a   b".into(), 1, 4, FormatAction::Italic),
            None
        );
    }

    #[test]
    fn list_keys_count_utf16() {
        let e = list_key_edit("- 📚".into(), 4, 4, ListKey::Enter).unwrap();
        assert_eq!(
            e,
            TextEdit {
                start: 4,
                end: 4,
                replacement: "\n- ".into(),
                new_sel_start: 7,
                new_sel_end: 7,
            }
        );
        let e = list_key_edit("- a\n- b".into(), 7, 7, ListKey::Indent).unwrap();
        assert_eq!((e.start, e.end, e.replacement.as_str()), (4, 4, "  "));
        let e = list_key_edit("- a\n  - b".into(), 99, 99, ListKey::Outdent).unwrap();
        assert_eq!((e.start, e.end, e.replacement.as_str()), (4, 6, ""));
        assert_eq!(list_key_edit("plain".into(), 5, 5, ListKey::Enter), None);
        let e = list_key_edit("- a".into(), 3, 3, ListKey::Outdent).unwrap();
        assert_eq!((e.start, e.end, e.replacement.as_str()), (3, 3, ""));
    }

    #[test]
    fn which_actions_take_the_word() {
        assert!(format_expands_to_word(FormatAction::Bold));
        assert!(format_expands_to_word(FormatAction::Link));
        assert!(!format_expands_to_word(FormatAction::Quote));
        assert!(!format_expands_to_word(FormatAction::Heading { level: 1 }));
    }

    #[test]
    fn markdown_as_blocks() {
        let blocks = render_markdown(
            "# Hi\n\nSome **bold** `code`\n\n3. three\n4. four\n\n---\n\n<div>x</div>\n".into(),
        );
        let run = |text: &str, styles: &[RunStyle]| Run {
            text: text.into(),
            styles: styles.to_vec(),
        };
        assert_eq!(
            blocks[0],
            Block::Heading {
                level: 1,
                runs: vec![run("Hi", &[])]
            }
        );
        assert_eq!(
            blocks[1],
            Block::Paragraph {
                runs: vec![
                    run("Some ", &[]),
                    run("bold", &[RunStyle::Bold]),
                    run(" ", &[]),
                    run("code", &[RunStyle::Code]),
                ]
            }
        );
        assert_eq!(
            blocks[2],
            Block::ListItem {
                depth: 0,
                marker: ListMarker::Number { value: 3 },
                runs: vec![run("three", &[])],
                loose: false,
            }
        );
        assert!(matches!(
            blocks[3],
            Block::ListItem {
                marker: ListMarker::Number { value: 4 },
                ..
            }
        ));
        assert_eq!(blocks[4], Block::ListEnd { depth: 0 });
        assert_eq!(blocks[5], Block::Rule);
        assert_eq!(
            blocks[6],
            Block::Html {
                text: "<div>x</div>\n".into()
            }
        );
    }

    #[test]
    fn bullets_and_italics() {
        let blocks = render_markdown("- *a*\n  - b\n".into());
        assert_eq!(
            blocks[0],
            Block::ListItem {
                depth: 0,
                marker: ListMarker::Bullet,
                runs: vec![Run {
                    text: "a".into(),
                    styles: vec![RunStyle::Italic]
                }],
                loose: false,
            }
        );
        assert!(matches!(blocks[1], Block::ListItem { depth: 1, .. }));
        assert_eq!(render_markdown(String::new()), vec![]);
        let code = render_markdown("```\nx ~~y~~\n```\n".into());
        assert_eq!(
            code,
            vec![Block::CodeBlock {
                text: "x ~~y~~\n".into()
            }]
        );
        let struck = render_markdown("~~gone~~".into());
        assert_eq!(
            struck,
            vec![Block::Paragraph {
                runs: vec![Run {
                    text: "gone".into(),
                    styles: vec![RunStyle::Strike]
                }]
            }]
        );
    }
}
