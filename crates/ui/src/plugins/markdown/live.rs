use std::ops::Range;

use super::{MAX_INLINE_DEPTH, Scanner, closes_fence, fence, heading, is_rule, lead_spaces};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look(u8);

impl Look {
    pub const BOLD: Self = Look(1);
    pub const ITALIC: Self = Look(2);
    pub const CODE: Self = Look(4);
    pub const LINK: Self = Look(8);
    pub const MARK: Self = Look(16);

    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    fn with(self, other: Self, on: bool) -> Self {
        Look(self.0 | if on { other.0 } else { 0 })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub from: usize,
    pub shown: usize,
    pub len: usize,
    pub look: Look,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Heading {
        level: u8,
        content: Range<usize>,
    },
    Quote {
        content: usize,
    },
    Item {
        bullet: Option<usize>,
        content: usize,
    },
    Fence {
        opens: bool,
    },
    Code,
    Rule,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub range: Range<usize>,
    pub kind: Kind,
    pub touched: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    pub pieces: Vec<Piece>,
    pub lead: usize,
    pub len: usize,
}

fn item(line: &str) -> Option<Kind> {
    let body = line.trim_start();
    let lead = line.len() - body.len();
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let bullet = body.starts_with(['-', '*', '+']);
    let mark = match digits {
        0 if bullet => 1,
        1..=9 if body[digits..].starts_with(['.', ')']) => digits + 1,
        _ => return None,
    };
    let after = &body[mark..];
    let text = after.trim_start();
    (text.len() < after.len()).then(|| Kind::Item {
        bullet: bullet.then_some(lead),
        content: line.len() - text.len(),
    })
}

fn titled(line: &str) -> Option<Kind> {
    let (_, text) = heading(line)?;
    let rest = lead_spaces(line)?;
    let hashes = rest.bytes().take_while(|b| *b == b'#').count();
    let after = &rest[hashes..];
    if after.is_empty() {
        return None;
    }
    let start = line.len() - after.trim_start().len();
    Some(Kind::Heading {
        level: hashes as u8,
        content: start..start + text.len(),
    })
}

fn quoted(line: &str) -> Option<Kind> {
    let rest = lead_spaces(line)?.strip_prefix('>')?;
    let rest = rest.strip_prefix(char::is_whitespace).unwrap_or(rest);
    Some(Kind::Quote {
        content: line.len() - rest.len(),
    })
}

fn kind_of(line: &str) -> Kind {
    titled(line)
        .or_else(|| is_rule(line).then_some(Kind::Rule))
        .or_else(|| quoted(line))
        .or_else(|| item(line))
        .unwrap_or(Kind::Text)
}

pub fn outline(text: &str, caret: Option<usize>) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut open: Option<(char, usize, usize)> = None;
    let mut start = 0;
    let touch = |rows: &mut [Row]| {
        let span = rows.first().map(|row| row.range.start)..rows.last().map(|row| row.range.end);
        let touched = caret.is_some_and(|at| Some(at) >= span.start && Some(at) <= span.end);
        rows.iter_mut().for_each(|row| row.touched = touched);
    };
    for line in text.split('\n') {
        let range = start..start + line.len();
        start = range.end + 1;
        let touched = caret.is_some_and(|at| range.start <= at && at <= range.end);
        let (kind, closed) = match open {
            Some((mark, run, first)) if closes_fence(line, mark, run) => {
                (Kind::Fence { opens: false }, Some(first))
            }
            Some(_) => (Kind::Code, None),
            None => match fence(line) {
                Some((mark, run, _)) => {
                    open = Some((mark, run, rows.len()));
                    (Kind::Fence { opens: true }, None)
                }
                None => (kind_of(line), None),
            },
        };
        rows.push(Row {
            range,
            kind,
            touched,
        });
        if let Some(first) = closed {
            touch(&mut rows[first..]);
            open = None;
        }
    }
    if let Some((_, _, first)) = open {
        touch(&mut rows[first..]);
    }
    rows
}

impl Shown {
    fn push(&mut self, line: &str, range: Range<usize>, look: Look) {
        if range.is_empty() {
            return;
        }
        let shown = self.text.len();
        self.text.push_str(&line[range.clone()]);
        if let Some(last) = self.pieces.last_mut()
            && last.from + last.len == range.start
            && last.look == look
        {
            last.len += range.len();
            return;
        }
        self.pieces.push(Piece {
            from: range.start,
            shown,
            len: range.len(),
            look,
        });
    }

    fn mark(&mut self, line: &str, range: Range<usize>, look: Look) {
        self.push(line, range, look.with(Look::MARK, true));
    }

    fn inline(
        &mut self,
        line: &str,
        content: Range<usize>,
        look: Look,
        depth: usize,
        caret: Option<usize>,
    ) {
        let source = &line[content.clone()];
        let base = content.start;
        let bytes = source.as_bytes();
        let mut scanner = Scanner::new(source);
        let (mut from, mut at) = (0, 0);
        while at < bytes.len() {
            let token = matches!(bytes[at], b'\\' | b'`' | b'[' | b'*' | b'_')
                .then(|| scanner.token_at(at))
                .flatten();
            let Some(token) = token else {
                at += 1;
                continue;
            };
            self.push(line, base + from..base + at, look);
            let whole = base + at..base + token.end;
            let width = if token.extra.bold == Some(true) { 2 } else { 1 };
            let inner = whole.start + width..whole.start + width + token.text.len();
            let links = |href: &str| super::markdown_link(href).is_some();
            let look = look
                .with(Look::BOLD, token.extra.bold == Some(true))
                .with(Look::ITALIC, token.extra.italic == Some(true))
                .with(Look::CODE, token.extra.code == Some(true))
                .with(Look::LINK, token.href.as_deref().is_some_and(links));
            let open = caret.is_some_and(|caret| whole.start < caret && caret < whole.end);
            if open {
                self.mark(line, whole.start..inner.start, look);
            }
            if token.nested && depth < MAX_INLINE_DEPTH {
                self.inline(line, inner.clone(), look, depth + 1, caret);
            } else {
                self.push(line, inner.clone(), look);
            }
            if open {
                self.mark(line, inner.end..whole.end, look);
            }
            from = token.end;
            at = token.end;
        }
        self.push(line, base + from..content.end, look);
    }

    pub fn of(line: &str, kind: &Kind, touched: bool, caret: Option<usize>) -> Self {
        let mut shown = Shown {
            len: line.len(),
            ..Shown::default()
        };
        let plain = Look::default();
        let whole = 0..line.len();
        let before = |at: usize| caret.is_some_and(|caret| caret < at);
        match kind {
            Kind::Text => shown.inline(line, whole, plain, 0, caret),
            Kind::Heading { content, .. } => {
                if before(content.start) {
                    shown.mark(line, 0..content.start, plain);
                } else {
                    shown.lead = content.start;
                }
                shown.inline(line, content.clone(), plain, 0, caret);
                if caret.is_some_and(|caret| caret > content.end) {
                    shown.mark(line, content.end..line.len(), plain);
                }
            }
            Kind::Quote { content } => {
                if before(*content) {
                    shown.mark(line, 0..*content, plain);
                } else {
                    shown.lead = *content;
                }
                shown.inline(line, *content..line.len(), plain, 0, caret);
            }
            Kind::Item { content, .. } => {
                shown.lead = *content;
                shown.inline(line, *content..line.len(), plain, 0, caret);
            }
            Kind::Fence { .. } if touched => shown.mark(line, whole, Look::CODE),
            Kind::Rule if touched => shown.mark(line, whole, plain),
            Kind::Fence { .. } | Kind::Rule => {}
            Kind::Code => shown.push(line, whole, Look::CODE),
        }
        shown
    }

    pub fn at(&self, source: usize) -> usize {
        let next = self
            .pieces
            .partition_point(|piece| piece.from + piece.len < source);
        self.pieces.get(next).map_or(self.text.len(), |piece| {
            piece.shown + source.saturating_sub(piece.from)
        })
    }

    pub fn source(&self, shown: usize) -> usize {
        let next = self
            .pieces
            .partition_point(|piece| piece.shown + piece.len <= shown);
        self.pieces
            .get(next)
            .map_or(self.len, |piece| piece.from + (shown - piece.shown))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Block, Span, parse_inline, parse_markdown};
    use super::*;

    fn whole(text: &str, caret: Option<usize>) -> Vec<(Kind, Shown)> {
        outline(text, caret)
            .into_iter()
            .map(|row| {
                let local = caret
                    .filter(|at| row.range.start <= *at && *at <= row.range.end)
                    .map(|at| at - row.range.start);
                let shown = Shown::of(&text[row.range.clone()], &row.kind, row.touched, local);
                (row.kind, shown)
            })
            .collect()
    }

    fn texts(text: &str, caret: Option<usize>) -> Vec<String> {
        whole(text, caret)
            .into_iter()
            .map(|(_, shown)| shown.text)
            .collect()
    }

    fn as_spans(shown: &Shown) -> Vec<Span> {
        let mut spans: Vec<Span> = Vec::new();
        for piece in &shown.pieces {
            let next = Span {
                text: shown.text[piece.shown..piece.shown + piece.len].to_owned(),
                bold: piece.look.has(Look::BOLD),
                italic: piece.look.has(Look::ITALIC),
                code: piece.look.has(Look::CODE),
                url: None,
            };
            match spans.last_mut() {
                Some(last)
                    if (last.bold, last.italic, last.code)
                        == (next.bold, next.italic, next.code) =>
                {
                    last.text.push_str(&next.text)
                }
                _ => spans.push(next),
            }
        }
        spans
    }

    fn without_links(spans: Vec<Span>) -> Vec<Span> {
        let mut out: Vec<Span> = Vec::new();
        for mut span in spans {
            span.url = None;
            match out.last_mut() {
                Some(last)
                    if (last.bold, last.italic, last.code)
                        == (span.bold, span.italic, span.code) =>
                {
                    last.text.push_str(&span.text)
                }
                _ => out.push(span),
            }
        }
        out
    }

    #[test]
    fn marks_show_only_while_the_caret_is_inside_them() {
        let text = "a **bold** [t](https://x.y) `c`";
        assert_eq!(texts(text, None), ["a bold t c"]);
        assert_eq!(texts(text, Some(2)), ["a bold t c"]);
        assert_eq!(texts(text, Some(3)), ["a **bold** t c"]);
        assert_eq!(texts(text, Some(6)), ["a **bold** t c"]);
        assert_eq!(texts(text, Some(10)), ["a bold t c"]);
        assert_eq!(texts(text, Some(12)), ["a bold [t](https://x.y) c"]);
        assert_eq!(texts(text, Some(text.len())), ["a bold t c"]);
    }

    #[test]
    fn a_line_takes_its_look_as_soon_as_its_mark_is_typed() {
        assert_eq!(whole("#", Some(1))[0].0, Kind::Text);
        let heading = &whole("# ", Some(2))[0];
        assert!(matches!(heading.0, Kind::Heading { level: 1, .. }));
        assert_eq!((heading.1.text.as_str(), heading.1.lead), ("", 2));
        assert_eq!(texts("## Tea ##", Some(4)), ["Tea"]);
        assert_eq!(texts("## Tea ##", Some(1)), ["## Tea"]);
        assert_eq!(texts("## Tea ##", Some(8)), ["Tea ##"]);
        assert_eq!(texts("> said", Some(3)), ["said"]);
        assert_eq!(texts("> said", Some(1)), ["> said"]);
        for (line, bullet, content) in [
            ("- ", Some(0), 2),
            ("  * two", Some(2), 4),
            ("12. x", None, 4),
        ] {
            assert_eq!(whole(line, None)[0].0, Kind::Item { bullet, content });
        }
        assert_eq!(whole("-", None)[0].0, Kind::Text);
        assert_eq!(whole("---", None)[0].0, Kind::Rule);
        assert_eq!(texts("---", None), [""]);
        assert_eq!(texts("---", Some(2)), ["---"]);
    }

    #[test]
    fn a_fence_shows_its_marks_while_the_caret_is_in_its_block() {
        let text = "a\n```rs\n**x**\n```\nb";
        assert_eq!(texts(text, None), ["a", "", "**x**", "", "b"]);
        assert_eq!(texts(text, Some(9)), ["a", "```rs", "**x**", "```", "b"]);
        assert_eq!(texts(text, Some(1)), ["a", "", "**x**", "", "b"]);
        assert_eq!(
            texts("```\n# a", Some(5)),
            ["```", "# a"],
            "an open fence runs to the end"
        );
    }

    fn every(alphabet: &[&str], most: usize, check: &mut impl FnMut(&str)) {
        let mut layer = vec![String::new()];
        for _ in 0..most {
            layer = layer
                .iter()
                .flat_map(|head| alphabet.iter().map(move |tail| format!("{head}{tail}")))
                .collect();
            layer.iter().for_each(|text| check(text));
        }
    }

    #[test]
    fn every_caret_maps_into_the_shown_text_and_back() {
        let alphabet = [
            "é",
            " ",
            "*",
            "**",
            "`",
            "# ",
            "- ",
            "> ",
            "\n",
            "[a](https://b.c)",
            "\\",
            "```",
        ];
        let mut seen = 0;
        every(&alphabet, 4, &mut |text| {
            let carets = (0..=text.len()).filter(|at| text.is_char_boundary(*at));
            for caret in carets.map(Some).chain([None]) {
                let mut next = 0;
                for (row, (_, shown)) in outline(text, caret).iter().zip(whole(text, caret)) {
                    assert_eq!(row.range.start, next, "{text:?}");
                    next = row.range.end + 1;
                    let line = &text[row.range.clone()];
                    assert_eq!(shown.len, line.len());
                    let mut last = 0;
                    for at in (0..=line.len()).filter(|at| line.is_char_boundary(*at)) {
                        let there = shown.at(at);
                        assert!(
                            shown.text.is_char_boundary(there),
                            "{text:?} {caret:?} {at}"
                        );
                        assert!(there >= last, "{text:?} {caret:?} {at}");
                        last = there;
                    }
                    let mut last = 0;
                    for at in (0..=shown.text.len()).filter(|at| shown.text.is_char_boundary(*at)) {
                        let back = shown.source(at);
                        assert!(line.is_char_boundary(back), "{text:?} {caret:?} {at}");
                        assert!(back >= last && back <= line.len(), "{text:?} {caret:?}");
                        assert_eq!(shown.at(back), at, "{text:?} {caret:?}");
                        last = back;
                    }
                    if let Some(at) = caret.filter(|at| row.range.contains(at)) {
                        let local = at - row.range.start;
                        let seen = shown.source(shown.at(local));
                        assert!(
                            seen == local || local < shown.lead || !shown.text.contains(line),
                            "{text:?} {caret:?}: the caret is drawn where it types"
                        );
                    }
                    seen += 1;
                }
            }
        });
        assert!(seen > 100_000, "{seen}");
    }

    #[test]
    fn a_line_away_from_the_caret_reads_as_the_reading_view() {
        let alphabet = [
            "a",
            " ",
            "*",
            "**",
            "__",
            "`",
            "\\",
            "[a](https://b.c)",
            "[a](js:b)",
        ];
        every(&alphabet, 5, &mut |text| {
            let mut shown = Shown {
                len: text.len(),
                ..Shown::default()
            };
            shown.inline(text, 0..text.len(), Look::default(), 0, None);
            assert_eq!(
                as_spans(&shown),
                without_links(parse_inline(text)),
                "{text:?}"
            );
        });
    }

    #[test]
    fn a_line_is_the_kind_of_block_the_reading_view_draws() {
        let alphabet = ["a", " ", "#", "-", "*", ">", "1", ".", "```"];
        every(&alphabet, 5, &mut |line| {
            let kind = outline(line, None).remove(0).kind;
            let block = parse_markdown(line).into_iter().next();
            let agrees = match (&kind, &block) {
                (Kind::Heading { level, .. }, Some(Block::Heading { level: read, .. })) => {
                    (*level).min(3) == *read
                }
                (Kind::Text, Some(Block::Heading { spans, .. })) => spans.is_empty(),
                (Kind::Rule, Some(Block::Rule))
                | (Kind::Quote { .. }, Some(Block::Quote(_)))
                | (Kind::Fence { opens: true }, Some(Block::Code { .. }))
                | (Kind::Item { .. }, Some(Block::List { .. }))
                | (Kind::Text, Some(Block::Paragraph(_)) | None) => true,
                (Kind::Item { content, .. }, Some(Block::Paragraph(_))) => *content == line.len(),
                _ => false,
            };
            assert!(agrees, "{line:?}: {kind:?} and {block:?}");
        });
    }
}
