#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKind {
    Heading,
    Bold,
    Italic,
    Quote,
    Code,
    Strike,
    Syntax,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyleSpan {
    pub kind: StyleKind,
    pub start: usize,
    pub end: usize,
}

pub fn spans(text: &str) -> Vec<StyleSpan> {
    let chars: Vec<char> = text.chars().collect();
    spans_of_chars(&chars)
}

pub fn spans_of_chars(chars: &[char]) -> Vec<StyleSpan> {
    let mut out = Spans(Vec::new());
    let mut line_start = 0;
    while line_start <= chars.len() {
        let mut line_end = line_start;
        while line_end < chars.len() && chars[line_end] != '\n' {
            line_end += 1;
        }
        style_line(&mut out, &chars[line_start..line_end], line_start);
        line_start = line_end + 1;
    }
    out.0
}

pub fn spans_utf16(text: &str) -> Vec<StyleSpan> {
    let mut utf16_at = Vec::with_capacity(text.len() + 1);
    let mut at = 0;
    for c in text.chars() {
        utf16_at.push(at);
        at += c.len_utf16();
    }
    utf16_at.push(at);
    spans(text)
        .into_iter()
        .map(|s| StyleSpan {
            start: utf16_at[s.start],
            end: utf16_at[s.end],
            ..s
        })
        .collect()
}

struct Spans(Vec<StyleSpan>);

impl Spans {
    fn mark(&mut self, kind: StyleKind, off: usize, a: usize, b: usize) {
        if a < b {
            self.0.push(StyleSpan {
                kind,
                start: off + a,
                end: off + b,
            });
        }
    }
}

fn style_line(out: &mut Spans, line: &[char], off: usize) {
    if line.is_empty() {
        return;
    }

    let hashes = line.iter().take_while(|c| **c == '#').count();
    if (1..=6).contains(&hashes) && line.get(hashes) == Some(&' ') {
        out.mark(StyleKind::Heading, off, 0, line.len());
        out.mark(StyleKind::Syntax, off, 0, hashes + 1);
        style_inline(out, line, off, hashes + 1);
        return;
    }

    if line[0] == '>' {
        let from = if line.get(1) == Some(&' ') { 2 } else { 1 };
        out.mark(StyleKind::Quote, off, 0, line.len());
        out.mark(StyleKind::Syntax, off, 0, from);
        style_inline(out, line, off, from);
        return;
    }

    let indent = line.iter().take_while(|c| matches!(c, ' ' | '\t')).count();
    let mut from = 0;
    if matches!(line.get(indent), Some('-' | '*' | '+')) && line.get(indent + 1) == Some(&' ') {
        out.mark(StyleKind::Syntax, off, indent, indent + 1);
        from = indent + 2;
    } else {
        let digits = line[indent..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if digits > 0
            && matches!(line.get(indent + digits), Some('.' | ')'))
            && line.get(indent + digits + 1) == Some(&' ')
        {
            out.mark(StyleKind::Syntax, off, indent, indent + digits + 1);
            from = indent + digits + 2;
        }
    }
    if from > 0
        && matches!(line.get(from..from + 3), Some(['[', ' ' | 'x' | 'X', ']']))
        && matches!(line.get(from + 3), None | Some(' '))
    {
        out.mark(StyleKind::Syntax, off, from, from + 3);
        from += 3;
    }
    style_inline(out, line, off, from);
}

fn style_inline(out: &mut Spans, line: &[char], off: usize, from: usize) {
    let n = line.len();
    let mut i = from;
    while i < n {
        let c = line[i];
        match c {
            '\\' => {
                out.mark(StyleKind::Syntax, off, i, i + 1);
                i += 2;
            }
            '`' => {
                if let Some(j) = (i + 1..n).find(|&j| line[j] == '`') {
                    out.mark(StyleKind::Code, off, i, j + 1);
                    out.mark(StyleKind::Syntax, off, i, i + 1);
                    out.mark(StyleKind::Syntax, off, j, j + 1);
                    i = j + 1;
                } else {
                    i += 1;
                }
            }
            '~' => {
                if line.get(i + 1) == Some(&'~') {
                    let close =
                        (i + 2..n).find(|&j| line[j] == '~' && line.get(j + 1) == Some(&'~'));
                    match close {
                        Some(j) if j > i + 2 => {
                            out.mark(StyleKind::Strike, off, i + 2, j);
                            out.mark(StyleKind::Syntax, off, i, i + 2);
                            out.mark(StyleKind::Syntax, off, j, j + 2);
                            i = j + 2;
                        }
                        _ => i += 2,
                    }
                } else {
                    i += 1;
                }
            }
            '*' | '_' => {
                if line.get(i + 1) == Some(&c) {
                    let close = (i + 2..n).find(|&j| {
                        line[j] == c && line.get(j + 1) == Some(&c) && line[j - 1] != '\\'
                    });
                    match close {
                        Some(j) if j > i + 2 => {
                            out.mark(StyleKind::Bold, off, i + 2, j);
                            out.mark(StyleKind::Syntax, off, i, i + 2);
                            out.mark(StyleKind::Syntax, off, j, j + 2);
                            i = j + 2;
                        }
                        _ => i += 2,
                    }
                } else {
                    let opens = line.get(i + 1).is_some_and(|x| !x.is_whitespace())
                        && (c == '*' || i == 0 || !line[i - 1].is_alphanumeric());
                    let close = if opens {
                        (i + 2..n).find(|&j| {
                            line[j] == c
                                && line[j - 1] != '\\'
                                && !line[j - 1].is_whitespace()
                                && line.get(j + 1) != Some(&c)
                                && (c == '*'
                                    || !line.get(j + 1).is_some_and(|x| x.is_alphanumeric()))
                        })
                    } else {
                        None
                    };
                    match close {
                        Some(j) => {
                            out.mark(StyleKind::Italic, off, i + 1, j);
                            out.mark(StyleKind::Syntax, off, i, i + 1);
                            out.mark(StyleKind::Syntax, off, j, j + 1);
                            i = j + 1;
                        }
                        None => i += 1,
                    }
                }
            }
            _ => i += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::StyleKind::*;
    use super::*;

    fn marked(text: &str) -> Vec<(StyleKind, String)> {
        let chars: Vec<char> = text.chars().collect();
        spans(text)
            .into_iter()
            .map(|s| (s.kind, chars[s.start..s.end].iter().collect()))
            .collect()
    }

    fn m(list: &[(StyleKind, &str)]) -> Vec<(StyleKind, String)> {
        list.iter().map(|(k, s)| (*k, s.to_string())).collect()
    }

    #[test]
    fn headings_and_quotes_cover_the_line() {
        assert_eq!(
            marked("## Two **b**"),
            m(&[
                (Heading, "## Two **b**"),
                (Syntax, "## "),
                (Bold, "b"),
                (Syntax, "**"),
                (Syntax, "**")
            ])
        );
        assert_eq!(marked("> said"), m(&[(Quote, "> said"), (Syntax, "> ")]));
        assert_eq!(marked(">said"), m(&[(Quote, ">said"), (Syntax, ">")]));
        assert_eq!(
            marked("####### seven"),
            m(&[]),
            "only 1-6 hashes make a heading"
        );
        assert_eq!(marked("#nospace"), m(&[]));
    }

    #[test]
    fn lists() {
        assert_eq!(marked("- item"), m(&[(Syntax, "-")]));
        assert_eq!(marked("  * item"), m(&[(Syntax, "*")]));
        assert_eq!(marked("12. item"), m(&[(Syntax, "12.")]));
        assert_eq!(marked("12) item"), m(&[(Syntax, "12)")]));
        assert_eq!(marked("12.item"), m(&[]));
        assert_eq!(marked("- [ ] task"), m(&[(Syntax, "-"), (Syntax, "[ ]")]));
        assert_eq!(marked("1. [x] done"), m(&[(Syntax, "1."), (Syntax, "[x]")]));
        assert_eq!(marked("- [x]not"), m(&[(Syntax, "-")]), "not a box");
        assert_eq!(marked("[ ] no marker"), m(&[]));
    }

    #[test]
    fn nested_items_at_any_indent() {
        assert_eq!(marked("  - b"), m(&[(Syntax, "-")]));
        assert_eq!(
            marked("   2. b *i*"),
            m(&[(Syntax, "2."), (Italic, "i"), (Syntax, "*"), (Syntax, "*")])
        );
        assert_eq!(marked("      - deep"), m(&[(Syntax, "-")]));
        assert_eq!(marked("\t- tabbed"), m(&[(Syntax, "-")]));
        assert_eq!(
            marked("  - [ ] nested task"),
            m(&[(Syntax, "-"), (Syntax, "[ ]")])
        );
        let s = spans("1. a\n   - b\n     - c");
        let at: Vec<(usize, usize)> = s.iter().map(|s| (s.start, s.end)).collect();
        assert_eq!(at, vec![(0, 2), (8, 9), (17, 18)]);
    }

    #[test]
    fn inline_styles() {
        assert_eq!(
            marked("a **b** c"),
            m(&[(Bold, "b"), (Syntax, "**"), (Syntax, "**")])
        );
        assert_eq!(
            marked("a *i* c"),
            m(&[(Italic, "i"), (Syntax, "*"), (Syntax, "*")])
        );
        assert_eq!(
            marked("a _i_ c"),
            m(&[(Italic, "i"), (Syntax, "_"), (Syntax, "_")])
        );
        assert_eq!(
            marked("snake_case_name"),
            m(&[]),
            "underscores inside words aren't italic"
        );
        assert_eq!(
            marked("`x`"),
            m(&[(Code, "`x`"), (Syntax, "`"), (Syntax, "`")])
        );
        assert_eq!(
            marked("~~s~~"),
            m(&[(Strike, "s"), (Syntax, "~~"), (Syntax, "~~")])
        );
        assert_eq!(marked(r"\*not\*"), m(&[(Syntax, "\\"), (Syntax, "\\")]));
        assert_eq!(
            marked("**"),
            m(&[]),
            "an unclosed or empty pair marks nothing"
        );
    }

    #[test]
    fn offsets_count_across_lines() {
        let s = spans("plain\n**b**");
        assert_eq!(
            s[0],
            StyleSpan {
                kind: Bold,
                start: 8,
                end: 9
            }
        );
    }

    #[test]
    fn utf16_offsets_count_emoji_as_two() {
        let text = "📚 **b**";
        assert_eq!(
            spans(text)[0],
            StyleSpan {
                kind: Bold,
                start: 4,
                end: 5
            }
        );
        assert_eq!(
            spans_utf16(text)[0],
            StyleSpan {
                kind: Bold,
                start: 5,
                end: 6
            }
        );
        assert_eq!(
            spans_utf16("é **b**")[0].start,
            4,
            "accents are one unit in both"
        );
    }
}
