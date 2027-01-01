use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use gpui::{Pixels, Point, SharedString, WrappedLine, point, px};
use unicode_segmentation::UnicodeSegmentation;

use super::text_input::live::Dress;

pub(super) fn backspace_boundary(text: &str, cursor: usize) -> usize {
    use unicode_normalization::char::is_combining_mark;

    if let Some((at, last)) = text[..cursor].char_indices().next_back() {
        let variation_selector = matches!(
            last,
            '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}'
        );
        let sara_am = matches!(last, '\u{e33}' | '\u{eb3}');
        if sara_am || (is_combining_mark(last) && !variation_selector && last != '\u{20e3}') {
            return at;
        }
    }
    previous_boundary(text, cursor)
}

pub(super) fn previous_boundary(text: &str, offset: usize) -> usize {
    if offset == 0 {
        return 0;
    }
    if text.is_ascii() {
        let bytes = text.as_bytes();
        let clamped = offset.min(bytes.len());
        if clamped >= 2 && bytes[clamped - 1] == b'\n' && bytes[clamped - 2] == b'\r' {
            return clamped - 2;
        }
        return clamped - 1;
    }
    text.grapheme_indices(true)
        .rev()
        .find_map(|(index, _)| (index < offset).then_some(index))
        .unwrap_or(0)
}

pub(super) fn next_boundary(text: &str, offset: usize) -> usize {
    if offset >= text.len() {
        return text.len();
    }
    if text.is_ascii() {
        let bytes = text.as_bytes();
        if bytes[offset] == b'\r' && offset + 1 < bytes.len() && bytes[offset + 1] == b'\n' {
            return offset + 2;
        }
        return offset + 1;
    }
    text.grapheme_indices(true)
        .find_map(|(index, _)| (index > offset).then_some(index))
        .unwrap_or(text.len())
}

pub(super) fn normalize_newlines<'a>(text: &'a str) -> Cow<'a, str> {
    if !text.as_bytes().contains(&b'\r') {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextRow {
    pub start: usize,
    pub end: usize,
    pub ends_paragraph: bool,
    pub(super) top: Pixels,
    pub(super) height: Pixels,
    paragraph: usize,
    start_x: Pixels,
}

pub(super) struct Paragraph {
    pub(super) base: usize,
    pub(super) first_row: usize,
    pub(super) line: Rc<WrappedLine>,
    pub(super) dress: Option<Rc<Dress>>,
}

impl Paragraph {
    fn shown(&self, local: usize) -> usize {
        self.dress
            .as_ref()
            .map_or(local, |dress| dress.shown.at(local))
    }

    fn source(&self, shown: usize) -> usize {
        self.dress
            .as_ref()
            .map_or(shown, |dress| dress.shown.source(shown))
    }

    fn lead(&self) -> usize {
        self.dress.as_ref().map_or(0, |dress| dress.shown.lead)
    }

    pub(super) fn indent(&self) -> Pixels {
        self.dress.as_ref().map_or(px(0.), |dress| dress.indent)
    }

    pub(super) fn len(&self) -> usize {
        self.dress
            .as_ref()
            .map_or(self.line.len(), |dress| dress.shown.len)
    }
}

pub struct WrappedText {
    text: SharedString,
    pub(super) paragraphs: Vec<Paragraph>,
    rows: Vec<TextRow>,
    line_height: Pixels,
}

impl WrappedText {
    pub fn new(
        text: SharedString,
        lines: impl IntoIterator<Item = WrappedLine>,
        line_height: Pixels,
    ) -> Self {
        Self::from_rc_lines(text, lines.into_iter().map(Rc::new), line_height)
    }

    pub(super) fn from_rc_lines(
        text: SharedString,
        lines: impl IntoIterator<Item = Rc<WrappedLine>>,
        line_height: Pixels,
    ) -> Self {
        Self::dressed(
            text,
            lines.into_iter().map(|line| (line, None)),
            line_height,
        )
    }

    pub(super) fn dressed(
        text: SharedString,
        lines: impl IntoIterator<Item = (Rc<WrappedLine>, Option<Rc<Dress>>)>,
        line_height: Pixels,
    ) -> Self {
        let iter = lines.into_iter();
        let hint = iter.size_hint().0;
        let mut paragraphs = Vec::with_capacity(hint);
        let mut rows: Vec<TextRow> = Vec::with_capacity(hint);
        let mut base = 0;
        let mut dressed_top = px(0.);
        for (line, dress) in iter {
            let paragraph = paragraphs.len();
            let first_row = rows.len();
            let len = line.len();
            let entry = Paragraph {
                base,
                first_row,
                line,
                dress,
            };
            let height = entry
                .dress
                .as_ref()
                .map_or(line_height, |dress| dress.row_height);
            dressed_top += entry.dress.as_ref().map_or(px(0.), |dress| dress.above);
            let top = |row: usize| match entry.dress {
                Some(_) => dressed_top + height * (row - first_row) as f32,
                None => line_height * row as f32,
            };
            let from = |shown: usize| base + if shown == 0 { 0 } else { entry.source(shown) };
            let layout = &entry.line.unwrapped_layout;
            let mut start = 0;
            let mut start_x = layout.x_for_index(0);
            for boundary in entry.line.wrap_boundaries() {
                if let Some(glyph) = layout
                    .runs
                    .get(boundary.run_ix)
                    .and_then(|run| run.glyphs.get(boundary.glyph_ix))
                {
                    let end = glyph.index.clamp(start, len);
                    rows.push(TextRow {
                        start: from(start),
                        end: from(end),
                        ends_paragraph: false,
                        top: top(rows.len()),
                        height,
                        paragraph,
                        start_x,
                    });
                    start_x = if end == glyph.index {
                        glyph.position.x
                    } else {
                        layout.x_for_index(end)
                    };
                    start = end;
                }
            }
            rows.push(TextRow {
                start: from(start),
                end: base + entry.len(),
                ends_paragraph: true,
                top: top(rows.len()),
                height,
                paragraph,
                start_x,
            });
            dressed_top += height * (rows.len() - first_row) as f32;
            base += entry.len() + 1;
            paragraphs.push(entry);
        }
        WrappedText {
            text,
            paragraphs,
            rows,
            line_height,
        }
    }

    pub fn rows(&self) -> &[TextRow] {
        &self.rows
    }

    pub fn line_height(&self) -> Pixels {
        self.line_height
    }

    pub fn height(&self) -> Pixels {
        self.rows
            .last()
            .map_or(self.line_height, |row| row.top + row.height)
    }

    pub(super) fn row_height_at(&self, index: usize) -> Pixels {
        self.rows
            .get(self.row_for_index(index))
            .map_or(self.line_height, |row| row.height)
    }

    pub(super) fn font_size_at(&self, index: usize) -> Option<f32> {
        let row = self.rows.get(self.row_for_index(index))?;
        let dress = self.paragraphs.get(row.paragraph)?.dress.as_ref()?;
        Some(dress.font_size)
    }

    pub fn row_for_index(&self, index: usize) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let pos = self
            .rows
            .partition_point(|row| row.end < index || (row.end == index && !row.ends_paragraph));
        if let Some(row) = self.rows.get(pos)
            && index >= row.start
            && (index < row.end || (index == row.end && row.ends_paragraph))
        {
            return pos;
        }
        self.rows.len() - 1
    }

    fn x_in_row(&self, row: &TextRow, index: usize) -> Pixels {
        let Some(paragraph) = self.paragraphs.get(row.paragraph) else {
            return px(0.);
        };
        let local = index
            .clamp(row.start, row.end)
            .saturating_sub(paragraph.base);
        if local < paragraph.lead() {
            return paragraph
                .dress
                .as_ref()
                .map_or(px(0.), |dress| dress.x_in_lead(local));
        }
        let shown = paragraph.shown(local);
        paragraph.indent() + paragraph.line.unwrapped_layout.x_for_index(shown) - row.start_x
    }

    pub fn position_for_index(&self, index: usize) -> Point<Pixels> {
        let row_ix = self.row_for_index(index);
        match self.rows.get(row_ix) {
            Some(row) => point(self.x_in_row(row, index), row.top),
            None => point(px(0.), px(0.)),
        }
    }

    pub fn row_caret_range(&self, row_ix: usize) -> Range<usize> {
        let Some(row) = self.rows.get(row_ix) else {
            return 0..0;
        };
        let paragraph = self.paragraphs.get(row.paragraph);
        let dressed = paragraph.and_then(|line| Some((line, line.dress.as_ref()?)));
        let start = match dressed {
            Some((line, _)) if row.start == line.base => row.start + line.lead(),
            _ => row.start,
        };
        let last = if row.ends_paragraph || row.end == row.start {
            row.end
        } else if let Some((line, dress)) = dressed {
            let end = previous_boundary(&dress.shown.text, line.shown(row.end - line.base));
            line.base + line.source(end)
        } else {
            previous_boundary(&self.text, row.end)
        };
        start..last.max(start)
    }

    pub fn index_in_row(&self, row_ix: usize, x: Pixels) -> usize {
        let Some(row) = self.rows.get(row_ix) else {
            return self.text.len();
        };
        let Some(paragraph) = self.paragraphs.get(row.paragraph) else {
            return row.start;
        };
        let local = paragraph
            .line
            .unwrapped_layout
            .closest_index_for_x((x - paragraph.indent()).max(px(0.)) + row.start_x);
        let range = self.row_caret_range(row_ix);
        (paragraph.base + paragraph.source(local)).clamp(range.start, range.end)
    }

    pub fn index_for_position(&self, position: Point<Pixels>) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let row_ix = self
            .rows
            .partition_point(|row| row.top + row.height <= position.y)
            .min(self.rows.len() - 1);
        self.index_in_row(row_ix, position.x)
    }

    pub fn vertical_target(&self, from: usize, goal_x: Pixels, rows: isize) -> usize {
        let target = self.row_for_index(from) as isize + rows;
        if target < 0 {
            self.row_caret_range(0).start
        } else if target as usize >= self.rows.len() {
            self.text.len()
        } else {
            self.index_in_row(target as usize, goal_x)
        }
    }

    pub(super) fn source_of(&self, paragraph: &Paragraph) -> Option<&str> {
        self.text
            .get(paragraph.base..paragraph.base + paragraph.len())
    }

    pub(super) fn boxes(
        &self,
        paragraph: &Paragraph,
        range: Range<usize>,
    ) -> Vec<(Pixels, Pixels, Pixels)> {
        let last = paragraph.first_row + paragraph.line.wrap_boundaries().len();
        let rows = self.rows.get(paragraph.first_row..=last).unwrap_or(&[]);
        rows.iter()
            .filter(|row| range.start < row.end && range.end > row.start)
            .map(|row| {
                let left = self.x_in_row(row, range.start.max(row.start));
                let right = self.x_in_row(row, range.end.min(row.end));
                (row.top, left, right)
            })
            .collect()
    }

    pub fn selection_spans(
        &self,
        selection: &Range<usize>,
    ) -> Vec<(usize, Pixels, Option<Pixels>)> {
        if selection.is_empty() {
            return Vec::new();
        }
        let last_row = self.rows.len().saturating_sub(1);
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(ix, row)| {
                let extent = if row.ends_paragraph && ix < last_row {
                    row.end + 1
                } else {
                    row.end
                };
                if selection.start >= extent || selection.end <= row.start {
                    return None;
                }
                let left = self.x_in_row(row, selection.start.max(row.start));
                let right = (selection.end <= row.end).then(|| self.x_in_row(row, selection.end));
                Some((ix, left, right))
            })
            .collect()
    }
}

pub fn clamp_scroll(scroll: Pixels, viewport: Pixels, content: Pixels) -> Pixels {
    scroll.min((content - viewport).max(px(0.))).max(px(0.))
}

pub fn reveal_scroll(
    scroll: Pixels,
    caret_top: Pixels,
    line_height: Pixels,
    viewport: Pixels,
    content: Pixels,
) -> Pixels {
    let mut scroll = scroll;
    if caret_top + line_height > scroll + viewport {
        scroll = caret_top + line_height - viewport;
    }
    if caret_top < scroll {
        scroll = caret_top;
    }
    clamp_scroll(scroll, viewport, content)
}

pub fn visual_target(
    leftward: bool,
    [backward, forward]: [usize; 2],
    points: [Option<(Pixels, Pixels)>; 3],
) -> usize {
    let logical = if leftward { backward } else { forward };
    let [Some(here), Some(back), Some(ahead)] = points else {
        return logical;
    };
    let lies_toward = |there: (Pixels, Pixels)| {
        there.1 == here.1
            && if leftward {
                there.0 < here.0
            } else {
                there.0 > here.0
            }
    };
    match (lies_toward(back), lies_toward(ahead)) {
        (true, false) => backward,
        (false, true) => forward,
        _ => logical,
    }
}

pub fn decomposed_without_last_scalar(grapheme: &str) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;
    let mut decomposed: Vec<char> = grapheme.nfd().collect();
    decomposed.pop()?;
    (!decomposed.is_empty()).then(|| decomposed.into_iter().collect())
}

pub(super) fn clamp_to_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}
