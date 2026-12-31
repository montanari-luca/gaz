use std::ops::Range;

use gpui::SharedString;

use crate::plugins::markdown::{Block, Span};
use crate::primitives::text_editing::word_range_at;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Place {
    pub piece: usize,
    pub at: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct SpanLook {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Piece {
    pub text: SharedString,
    pub lead: String,
    pub looks: Vec<(Range<usize>, SpanLook)>,
    pub links: Vec<(Range<usize>, String)>,
}

impl Piece {
    fn plain(text: &str, lead: String) -> Self {
        Self {
            text: SharedString::from(text.to_owned()),
            lead,
            ..Self::default()
        }
    }

    fn styled(spans: &[Span], lead: String) -> Self {
        let mut text = String::new();
        let mut looks = Vec::new();
        let mut links = Vec::new();
        for span in spans {
            let from = text.len();
            text.push_str(&span.text);
            let range = from..text.len();
            let look = SpanLook {
                bold: span.bold,
                italic: span.italic,
                code: span.code,
            };
            if range.is_empty() {
                continue;
            }
            if look != SpanLook::default() {
                looks.push((range.clone(), look));
            }
            if let Some(url) = &span.url {
                links.push((range, url.clone()));
            }
        }
        Self {
            text: text.into(),
            lead,
            looks,
            links,
        }
    }
}

pub(super) fn pieces_of(blocks: &[Block]) -> Vec<Piece> {
    let mut pieces = Vec::new();
    collect(blocks, 0, &mut pieces);
    pieces
}

fn collect(blocks: &[Block], depth: usize, pieces: &mut Vec<Piece>) {
    for block in blocks {
        let lead = || "\n\n".to_owned();
        match block {
            Block::Heading { spans, .. } | Block::Paragraph(spans) => {
                pieces.push(Piece::styled(spans, lead()));
            }
            Block::Code { text, .. } => pieces.push(Piece::plain(text, lead())),
            Block::List { items, .. } => {
                for (index, item) in items.iter().enumerate() {
                    let gap = if index == 0 { "\n\n" } else { "\n" };
                    let lead = format!("{gap}{}{} ", "  ".repeat(item.depth), item.marker);
                    pieces.push(Piece::styled(&item.spans, lead));
                }
            }
            Block::Quote(inner) if depth < super::markdown::MAX_QUOTES => {
                collect(inner, depth + 1, pieces);
            }
            Block::Quote(_) | Block::Rule | Block::Picture(_) => {}
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Grain {
    #[default]
    Character,
    Word,
    Piece,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct TextSelection {
    picked: Option<Range<Place>>,
    reach: Range<Place>,
    grain: Grain,
    dragging: bool,
}

fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn grown(pieces: &[Piece], place: Place, grain: Grain) -> Range<Place> {
    let last = pieces.len().saturating_sub(1);
    let piece = place.piece.min(last);
    let Some(text) = pieces.get(piece).map(|found| found.text.as_ref()) else {
        return Place::default()..Place::default();
    };
    let at = floor(text, place.at);
    let range = match grain {
        Grain::Character => at..at,
        Grain::Word => word_range_at(text, at),
        Grain::Piece => 0..text.len(),
    };
    Place {
        piece,
        at: range.start,
    }..Place {
        piece,
        at: range.end,
    }
}

impl TextSelection {
    pub(super) fn press(&mut self, pieces: &[Piece], at: Place, clicks: usize, extend: bool) {
        self.dragging = true;
        if extend && self.picked.is_some() {
            self.reach = grown(pieces, at, self.grain);
            return;
        }
        self.grain = match clicks {
            0 | 1 => Grain::Character,
            2 => Grain::Word,
            _ => Grain::Piece,
        };
        let range = grown(pieces, at, self.grain);
        self.reach = range.clone();
        self.picked = Some(range);
    }

    pub(super) fn drag(&mut self, pieces: &[Piece], at: Place) -> bool {
        if !self.dragging {
            return false;
        }
        let reach = grown(pieces, at, self.grain);
        let moved = reach != self.reach;
        self.reach = reach;
        moved
    }

    pub(super) fn release(&mut self) -> bool {
        std::mem::take(&mut self.dragging)
    }

    pub(super) fn dragging(&self) -> bool {
        self.dragging
    }

    pub(super) fn all(&mut self, pieces: &[Piece]) {
        let Some(last) = pieces.len().checked_sub(1) else {
            return;
        };
        self.grain = Grain::Character;
        self.dragging = false;
        self.picked = Some(Place::default()..Place::default());
        let end = Place {
            piece: last,
            at: pieces[last].text.len(),
        };
        self.reach = end..end;
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn range(&self) -> Option<Range<Place>> {
        let picked = self.picked.as_ref()?;
        let range = picked.start.min(self.reach.start)..picked.end.max(self.reach.end);
        (range.start < range.end).then_some(range)
    }

    pub(super) fn within(&self, piece: usize, len: usize) -> Option<Range<usize>> {
        let range = self.range()?;
        if piece < range.start.piece || piece > range.end.piece {
            return None;
        }
        let from = if piece == range.start.piece {
            range.start.at
        } else {
            0
        };
        let to = if piece == range.end.piece {
            range.end.at
        } else {
            len
        };
        (from < to).then_some(from..to)
    }

    pub(super) fn text(&self, pieces: &[Piece]) -> String {
        let Some(range) = self.range() else {
            return String::new();
        };
        let mut out = String::new();
        for index in range.start.piece..=range.end.piece {
            let Some(piece) = pieces.get(index) else {
                break;
            };
            if index > range.start.piece {
                out.push_str(&piece.lead);
            }
            if let Some(inside) = self.within(index, piece.text.len()) {
                out.push_str(piece.text.get(inside).unwrap_or_default());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::markdown::parse_article;

    fn passage() -> Vec<Piece> {
        vec![
            Piece::plain("é a", "\n\n".into()),
            Piece::plain("", "\n\n".into()),
            Piece::plain("b-c", "\n".into()),
        ]
    }

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Press(Place, usize, bool),
        Drag(Place),
        Release,
        All,
        Clear,
    }

    fn steps() -> Vec<Step> {
        let places: Vec<Place> = [(0, 0), (0, 1), (0, 3), (1, 0), (2, 1), (2, 9), (7, 0)]
            .into_iter()
            .map(|(piece, at)| Place { piece, at })
            .collect();
        let mut steps = vec![Step::Release, Step::All, Step::Clear];
        for place in places {
            steps.extend([1, 2, 3].map(|clicks| Step::Press(place, clicks, false)));
            steps.push(Step::Press(place, 1, true));
            steps.push(Step::Drag(place));
        }
        steps
    }

    fn take(selection: &mut TextSelection, pieces: &[Piece], step: Step) {
        let before = selection.clone();
        match step {
            Step::Press(at, clicks, extend) => {
                selection.press(pieces, at, clicks, extend);
                assert!(selection.dragging());
                if extend && before.picked.is_some() {
                    assert_eq!(selection.picked, before.picked);
                    assert_eq!(selection.grain, before.grain);
                } else if clicks == 1 {
                    assert_eq!(selection.range(), None);
                }
            }
            Step::Drag(at) => {
                let moved = selection.drag(pieces, at);
                assert_eq!(moved, *selection != before);
                assert!(before.dragging || !moved);
                assert_eq!(selection.picked, before.picked);
            }
            Step::Release => {
                assert_eq!(selection.release(), before.dragging);
                assert!(!selection.dragging());
                assert_eq!(selection.range(), before.range());
            }
            Step::All => {
                selection.all(pieces);
                assert_eq!(selection.text(pieces), "é a\n\n\nb-c");
                assert!(!selection.dragging());
            }
            Step::Clear => {
                selection.clear();
                assert_eq!(*selection, TextSelection::default());
            }
        }
    }

    fn holds(selection: &TextSelection, pieces: &[Piece]) {
        let Some(range) = selection.range() else {
            assert_eq!(selection.text(pieces), "");
            for (index, piece) in pieces.iter().enumerate() {
                assert_eq!(selection.within(index, piece.text.len()), None);
            }
            return;
        };
        assert!(range.start < range.end && range.end.piece < pieces.len());
        let picked = selection.picked.clone().unwrap();
        assert!(range.start <= picked.start && picked.end <= range.end);
        assert!(range.start <= selection.reach.start && selection.reach.end <= range.end);
        let mut said = String::new();
        for (index, piece) in pieces.iter().enumerate() {
            if index > range.start.piece && index <= range.end.piece {
                said.push_str(&piece.lead);
            }
            if let Some(inside) = selection.within(index, piece.text.len()) {
                assert!(piece.text.is_char_boundary(inside.start));
                assert!(piece.text.is_char_boundary(inside.end));
                said.push_str(&piece.text[inside]);
            }
        }
        assert_eq!(selection.text(pieces), said);
    }

    #[test]
    fn every_order_of_presses_drags_and_keys_keeps_a_whole_selection() {
        let pieces = passage();
        let steps = steps();
        let mut seen = std::collections::HashSet::new();
        let mut open = vec![TextSelection::default()];
        while let Some(selection) = open.pop() {
            if !seen.insert(format!("{selection:?}")) {
                continue;
            }
            holds(&selection, &pieces);
            for step in &steps {
                let mut next = selection.clone();
                take(&mut next, &pieces, *step);
                open.push(next);
            }
        }
        assert!(seen.len() > 100, "{}", seen.len());
    }

    #[test]
    fn no_text_can_be_pressed_without_a_selection_appearing() {
        let mut selection = TextSelection::default();
        selection.all(&[]);
        selection.press(&[], Place { piece: 3, at: 2 }, 2, false);
        selection.drag(&[], Place { piece: 9, at: 9 });
        assert_eq!(
            (selection.range(), selection.text(&[])),
            (None, String::new())
        );
    }

    #[test]
    fn two_clicks_take_a_word_three_a_paragraph_and_a_drag_keeps_the_grain() {
        let pieces = pieces_of(&parse_article("One two three\n\nFour five"));
        let place = |piece, at| Place { piece, at };
        let mut selection = TextSelection::default();
        selection.press(&pieces, place(0, 5), 2, false);
        assert_eq!(selection.text(&pieces), "two");
        selection.drag(&pieces, place(1, 6));
        assert_eq!(selection.text(&pieces), "two three\n\nFour five");
        selection.drag(&pieces, place(0, 1));
        assert_eq!(selection.text(&pieces), "One two");
        selection.release();
        selection.press(&pieces, place(1, 0), 3, false);
        assert_eq!(selection.text(&pieces), "Four five");
    }

    #[test]
    fn copied_text_keeps_list_marks_and_leaves_pictures_out() {
        let pieces = pieces_of(&parse_article(
            "Intro [link](https://a.b)\n\n1. one\n  - two\n\n![p](https://i.example/p.jpg)\n\n> quote\n\n```\ncode\n```",
        ));
        let mut selection = TextSelection::default();
        selection.all(&pieces);
        assert_eq!(
            selection.text(&pieces),
            "Intro link\n\n1. one\n  • two\n\nquote\n\ncode"
        );
        assert_eq!(pieces[0].links, [(6..10, "https://a.b".to_owned())]);
    }
}
