use std::ops::Range;
use std::rc::Rc;

use gpui::{
    Bounds, Corners, FontStyle, FontWeight, Hsla, PaintQuad, Pixels, Point, ShapedLine,
    SharedString, TextRun, UnderlineStyle, Window, WrappedLine, fill, point, px as raw_px, size,
};

use super::{MISSPELLING_UNDERLINE, PointerDrag, TextInput, WrappedText};
use crate::plugins::markdown::live::{Kind, Look, Row, Shown, outline};
use crate::primitives::tokens::space;
use crate::scale::px;

const FENCE_ROW: f32 = 8.0;
const CODE_INSET: f32 = space::ML;
const QUOTE_INDENT: f32 = 14.0;
const QUOTE_BAR: f32 = 3.0;
const LEAD_GAP: f32 = space::XS;
const BULLET: &str = "\u{2022}";
const HELD_WITHIN: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveInk {
    pub muted: Hsla,
    pub code: Hsla,
    pub link: Hsla,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct LiveKey {
    pub ink: LiveInk,
    pub caret: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Under {
    Composing,
    Misspelled,
}

type Unders = Vec<(Range<usize>, Under)>;

pub(in crate::primitives) struct Dress {
    pub shown: Shown,
    pub indent: Pixels,
    pub above: Pixels,
    pub row_height: Pixels,
    pub font_size: f32,
    kind: Kind,
    touched: bool,
    caret: Option<usize>,
    first: bool,
    unders: Unders,
    lead: Option<ShapedLine>,
}

pub(super) struct Page<'a> {
    pub text: &'a SharedString,
    pub key: LiveKey,
    pub run: &'a TextRun,
    pub font_size: f32,
    pub line_height: Pixels,
    pub width: Pixels,
    pub marked: Option<&'a Range<usize>>,
    pub misspelled: &'a [Range<usize>],
}

impl Dress {
    pub(in crate::primitives) fn x_in_lead(&self, local: usize) -> Pixels {
        let Some(lead) = &self.lead else {
            return raw_px(0.);
        };
        let grown = match self.kind {
            Kind::Item {
                bullet: Some(at), ..
            } if local > at => BULLET.len() - 1,
            _ => 0,
        };
        lead.x_for_index(local + grown)
    }

    fn in_block(&self) -> bool {
        matches!(self.kind, Kind::Fence { .. } | Kind::Code)
    }
}

struct Sizes {
    font: f32,
    row: Pixels,
    above: f32,
}

impl Page<'_> {
    fn sizes(&self, row: &Row) -> Sizes {
        let (grow, above) = match row.kind {
            Kind::Heading { level: 1, .. } => (1.45, 12.0),
            Kind::Heading { level: 2, .. } => (1.25, 10.0),
            Kind::Heading { .. } => (1.12, 6.0),
            Kind::Code | Kind::Fence { .. } => (0.9, 0.0),
            _ => (1.0, 0.0),
        };
        let font = self.font_size * grow;
        let height = match row.kind {
            Kind::Heading { .. } => px((font * 1.3).round()),
            Kind::Fence { .. } if !row.touched => px(FENCE_ROW),
            _ => self.line_height,
        };
        Sizes {
            font,
            row: height.max(raw_px(1.)),
            above,
        }
    }

    fn run_for(&self, look: Look, heading: bool, len: usize, under: Option<Under>) -> TextRun {
        let mut font = self.run.font.clone();
        if heading || look.has(Look::BOLD) {
            font.weight = if heading && look.has(Look::BOLD) {
                FontWeight::BOLD
            } else {
                FontWeight::SEMIBOLD
            };
        }
        if look.has(Look::ITALIC) {
            font.style = FontStyle::Italic;
        }
        if look.has(Look::CODE) {
            font.family = crate::look::mono_font();
        }
        let color = if look.has(Look::MARK) {
            self.key.ink.muted
        } else if look.has(Look::LINK) {
            self.key.ink.link
        } else {
            self.run.color
        };
        TextRun {
            len,
            font,
            color,
            underline: under.map(|under| UnderlineStyle {
                color: Some(match under {
                    Under::Composing => color,
                    Under::Misspelled => MISSPELLING_UNDERLINE,
                }),
                thickness: px(1.),
                wavy: under == Under::Misspelled,
            }),
            background_color: None,
            strikethrough: None,
        }
    }

    fn runs(&self, shown: &Shown, unders: &Unders, heading: bool) -> Vec<TextRun> {
        let placed: Vec<(Range<usize>, Under)> = unders
            .iter()
            .map(|(range, under)| (shown.at(range.start)..shown.at(range.end), *under))
            .filter(|(range, _)| !range.is_empty())
            .collect();
        let mut runs = Vec::with_capacity(shown.pieces.len());
        for piece in &shown.pieces {
            let end = piece.shown + piece.len;
            let mut cuts = vec![piece.shown, end];
            for (range, _) in &placed {
                cuts.extend([range.start, range.end].map(|at| at.clamp(piece.shown, end)));
            }
            cuts.sort_unstable();
            cuts.dedup();
            for pair in cuts.windows(2) {
                let under = placed
                    .iter()
                    .find(|(range, under)| {
                        range.start <= pair[0]
                            && pair[1] <= range.end
                            && (*under == Under::Composing || !piece.look.has(Look::CODE))
                    })
                    .map(|(_, under)| *under);
                runs.push(self.run_for(piece.look, heading, pair[1] - pair[0], under));
            }
        }
        runs
    }

    fn lead(&self, line: &str, row: &Row, window: &Window) -> Option<ShapedLine> {
        let Kind::Item { bullet, content } = row.kind else {
            return None;
        };
        let mut text = line.get(..content)?.to_owned();
        if let Some(at) = bullet {
            text.replace_range(at..at + 1, BULLET);
        }
        let run = self.run_for(Look::MARK, false, text.len(), None);
        Some(window.text_system().shape_line(
            SharedString::from(text),
            px(self.font_size),
            &[run],
            None,
        ))
    }

    fn unders(&self, rows: &[Row]) -> Vec<(usize, Range<usize>, Under)> {
        let marked = self.marked.map(|range| (range, Under::Composing));
        let misspelled = self.misspelled.iter().map(|r| (r, Under::Misspelled));
        let mut found = Vec::new();
        for (range, under) in marked.into_iter().chain(misspelled) {
            let first = rows.partition_point(|row| row.range.end < range.start);
            for (at, row) in rows.iter().enumerate().skip(first) {
                if row.range.start >= range.end {
                    break;
                }
                let local = range.start.max(row.range.start)..range.end.min(row.range.end);
                if local.start < local.end {
                    let base = row.range.start;
                    found.push((at, local.start - base..local.end - base, under));
                }
            }
        }
        found.sort_by_key(|(at, range, _)| (*at, range.start));
        found
    }

    fn draw(
        &self,
        row: &Row,
        first: bool,
        unders: Unders,
        window: &Window,
    ) -> Option<(Rc<WrappedLine>, Option<Rc<Dress>>)> {
        let line = self.text.get(row.range.clone())?;
        let caret = self.caret_in(row);
        let shown = Shown::of(line, &row.kind, row.touched, caret);
        let sizes = self.sizes(row);
        let lead = self.lead(line, row, window);
        let (indent, right) = match row.kind {
            Kind::Quote { .. } => (px(QUOTE_INDENT), raw_px(0.)),
            Kind::Fence { .. } | Kind::Code => (px(CODE_INSET), px(CODE_INSET)),
            _ => (
                lead.as_ref()
                    .map_or(raw_px(0.), |lead| lead.width + px(LEAD_GAP)),
                raw_px(0.),
            ),
        };
        let heading = matches!(row.kind, Kind::Heading { .. });
        let runs = self.runs(&shown, &unders, heading);
        let mut shaped = window
            .text_system()
            .shape_text(
                SharedString::from(shown.text.clone()),
                px(sizes.font),
                &runs,
                Some((self.width - indent - right).max(raw_px(1.))),
                None,
            )
            .ok()?;
        if shaped.len() != 1 {
            return None;
        }
        let dress = Dress {
            shown,
            indent,
            above: if first { raw_px(0.) } else { px(sizes.above) },
            row_height: sizes.row,
            font_size: sizes.font,
            kind: row.kind.clone(),
            touched: row.touched,
            caret,
            first,
            unders,
            lead,
        };
        Some((Rc::new(shaped.remove(0)), Some(Rc::new(dress))))
    }

    fn caret_in(&self, row: &Row) -> Option<usize> {
        self.key
            .caret
            .filter(|at| row.range.start <= *at && *at <= row.range.end)
            .map(|at| at - row.range.start)
    }

    fn same(&self, old: &WrappedText, at: usize, row: &Row, first: bool, unders: &Unders) -> bool {
        let Some(paragraph) = old.paragraphs.get(at) else {
            return false;
        };
        let Some(dress) = &paragraph.dress else {
            return false;
        };
        dress.kind == row.kind
            && dress.touched == row.touched
            && dress.first == first
            && dress.caret == self.caret_in(row)
            && dress.unders == *unders
            && old.source_of(paragraph) == self.text.get(row.range.clone())
    }

    pub(super) fn wrap(&self, old: Option<&WrappedText>, window: &Window) -> Option<WrappedText> {
        let rows = outline(self.text, self.key.caret);
        let mut unders: Vec<Unders> = Vec::new();
        unders.resize_with(rows.len(), Vec::new);
        for (at, range, under) in self.unders(&rows) {
            unders[at].push((range, under));
        }
        let olds = old.map_or(0, |old| old.paragraphs.len());
        let shift = |at: usize| (at + olds).checked_sub(rows.len());
        let reused = |at: usize| {
            let old = old?;
            let same = |there: usize| self.same(old, there, &rows[at], at == 0, &unders[at]);
            let there = Some(at)
                .filter(|there| same(*there))
                .or_else(|| shift(at).filter(|there| same(*there)))?;
            let paragraph = &old.paragraphs[there];
            Some((paragraph.line.clone(), paragraph.dress.clone()))
        };
        let lines: Option<Vec<_>> = (0..rows.len())
            .map(|at| {
                reused(at).or_else(|| self.draw(&rows[at], at == 0, unders[at].clone(), window))
            })
            .collect();
        Some(WrappedText::dressed(
            self.text.clone(),
            lines?,
            self.line_height,
        ))
    }
}

pub(super) struct Backdrop {
    quads: Vec<PaintQuad>,
    leads: Vec<(ShapedLine, Point<Pixels>, Pixels)>,
}

impl Backdrop {
    pub(super) fn of(
        wrapped: &WrappedText,
        ink: &LiveInk,
        origin: Point<Pixels>,
        right: Pixels,
        visible: Range<Pixels>,
    ) -> Self {
        let mut quads = Vec::new();
        let mut leads = Vec::new();
        let mut run: Option<(bool, Pixels, Pixels)> = None;
        let close = |run: &mut Option<(bool, Pixels, Pixels)>, quads: &mut Vec<PaintQuad>| {
            let Some((block, top, bottom)) = run.take() else {
                return;
            };
            if bottom < visible.start || top > visible.end {
                return;
            }
            let edge = if block {
                right
            } else {
                origin.x + px(QUOTE_BAR)
            };
            let bounds = Bounds::from_corners(point(origin.x, top), point(edge, bottom));
            let (color, radius) = if block {
                (ink.code, px(6.))
            } else {
                (ink.muted.opacity(0.5), px(QUOTE_BAR / 2.))
            };
            quads.push(fill(bounds, color).corner_radii(Corners::all(radius)));
        };
        for paragraph in &wrapped.paragraphs {
            let Some(dress) = &paragraph.dress else {
                continue;
            };
            let rows = paragraph.line.wrap_boundaries().len() + 1;
            let top = origin.y + wrapped.rows()[paragraph.first_row].top;
            let bottom = top + dress.row_height * rows as f32;
            let kind = match dress.kind {
                Kind::Fence { .. } | Kind::Code => Some(true),
                Kind::Quote { .. } => Some(false),
                _ => None,
            };
            let opens = dress.kind == Kind::Fence { opens: true };
            run = match (run, kind) {
                (Some((was, start, _)), Some(is)) if was == is && !opens => {
                    Some((was, start, bottom))
                }
                (mut last, next) => {
                    close(&mut last, &mut quads);
                    next.map(|is| (is, top, bottom))
                }
            };
            if bottom < visible.start || top > visible.end {
                continue;
            }
            if let Some(lead) = &dress.lead {
                leads.push((lead.clone(), point(origin.x, top), dress.row_height));
            }
            if dress.kind == Kind::Rule && !dress.touched {
                let middle = top + dress.row_height / 2.;
                quads.push(fill(
                    Bounds::new(point(origin.x, middle), size(right - origin.x, px(1.))),
                    ink.muted.opacity(0.5),
                ));
            }
            if dress.in_block() {
                continue;
            }
            for piece in dress
                .shown
                .pieces
                .iter()
                .filter(|piece| piece.look.has(Look::CODE))
            {
                let from = paragraph.base + piece.from;
                for (top, left, end) in wrapped.boxes(paragraph, from..from + piece.len) {
                    let bounds = Bounds::from_corners(
                        point(origin.x + left - px(2.), origin.y + top + px(2.)),
                        point(
                            origin.x + end + px(2.),
                            origin.y + top + dress.row_height - px(2.),
                        ),
                    );
                    quads.push(fill(bounds, ink.code).corner_radii(Corners::all(px(3.))));
                }
            }
        }
        close(&mut run, &mut quads);
        Backdrop { quads, leads }
    }

    pub(super) fn paint_quads(&mut self, window: &mut Window) {
        for quad in self.quads.drain(..) {
            window.paint_quad(quad);
        }
    }

    pub(super) fn paint_leads(&mut self, window: &mut Window, cx: &mut gpui::App) {
        for (lead, at, height) in self.leads.drain(..) {
            let painted = lead.paint(at, height, gpui::TextAlign::Left, None, window, cx);
            if let Err(error) = painted {
                log::debug!("a list mark failed to paint: {error}");
            }
        }
    }
}

impl TextInput {
    pub fn set_live_markdown(&mut self, ink: Option<LiveInk>) {
        self.options.live = ink;
    }

    pub(super) fn live_key(&self, window: &Window) -> Option<LiveKey> {
        let ink = self
            .options
            .live
            .filter(|_| self.wraps() && !self.text.is_empty())?;
        let caret = if self.pointer.drag == PointerDrag::Idle {
            self.focus.is_focused(window).then(|| self.cursor())
        } else {
            let shape = self.viewport.shape.as_ref();
            shape.and_then(|shape| shape.live).and_then(|key| key.caret)
        };
        Some(LiveKey { ink, caret })
    }

    pub(super) fn held_still(&self, position: Point<Pixels>) -> bool {
        self.options.live.is_some()
            && self.pointer.pressed.is_some_and(|pressed| {
                let moved = position - pressed;
                moved.x.abs() <= px(HELD_WITHIN) && moved.y.abs() <= px(HELD_WITHIN)
            })
    }
}
