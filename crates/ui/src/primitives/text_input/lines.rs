use std::rc::Rc;

use gpui::{
    App, AvailableSpace, Bounds, LayoutId, Pixels, Size, Style, Window, fill, point, relative, size,
};

use super::live::Backdrop;
use super::{
    InputLine, InputPaint, InputShape, MULTILINE_INSET_X, TextInput, WrappedText, clamp_scroll,
    reveal_scroll,
};
use crate::primitives::tokens::line_height;
use crate::scale::px as scaled;

const ROW_PER_POINT: f32 = 1.4;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Lines {
    #[default]
    One,
    Fill,
    Grow {
        most: f32,
    },
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum ReturnKey {
    #[default]
    BreaksLine,
    Submits,
}

impl TextInput {
    pub(super) fn row_height(&self) -> f32 {
        line_height::PROSE_BODY.max((self.style.font_size * ROW_PER_POINT).round())
    }

    pub fn set_grows(&mut self, most: f32) {
        self.options.lines = Lines::Grow { most };
    }

    pub fn set_return_submits(&mut self, submits: bool) {
        self.options.return_key = if submits {
            ReturnKey::Submits
        } else {
            ReturnKey::BreaksLine
        };
    }
}

impl InputLine {
    pub(super) fn layout(&self, window: &mut Window, cx: &mut App) -> LayoutId {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = match self.lines {
            Lines::One => self.line_height.into(),
            Lines::Fill | Lines::Grow { .. } => relative(1.).into(),
        };
        let Lines::Grow { most } = self.lines else {
            return window.request_layout(style, [], cx);
        };
        let line = InputLine {
            displayed: self.displayed.clone(),
            input: self.input.clone(),
            line_height: self.line_height,
            lines: self.lines,
        };
        window.request_measured_layout(style, move |known, space, window, cx| {
            line.grown(most, known, space, window, cx)
        })
    }

    fn grown(
        &self,
        most: f32,
        known: Size<Option<Pixels>>,
        space: Size<AvailableSpace>,
        window: &Window,
        cx: &App,
    ) -> Size<Pixels> {
        let width = known.width.or(match space.width {
            AvailableSpace::Definite(width) => Some(width),
            AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
        });
        let height = known.height.unwrap_or_else(|| {
            let text = width.map_or(self.line_height, |width| {
                let bounds = Bounds::new(
                    point(gpui::px(0.), gpui::px(0.)),
                    size(width, self.line_height),
                );
                self.shape(self.input.read(cx), bounds, window)
                    .wrapped
                    .as_ref()
                    .map_or(self.line_height, |wrapped| wrapped.height())
            });
            text.min(gpui::px(most)).max(self.line_height)
        });
        size(width.unwrap_or(gpui::px(0.)), height)
    }

    pub(super) fn prepaint_wrapped(
        &self,
        bounds: Bounds<Pixels>,
        shape: Rc<InputShape>,
        wrapped: &WrappedText,
        window: &mut Window,
        cx: &mut App,
    ) -> InputPaint {
        let input = self.input.read(cx);
        let style = input.style;
        let focused = input.focus.is_focused(window);
        let inset = scaled(MULTILINE_INSET_X);
        let has_text = !input.text.is_empty();
        let caret_at = if has_text {
            wrapped.position_for_index(input.cursor())
        } else {
            point(scaled(0.), scaled(0.))
        };
        let viewport = bounds.size.height;
        let content = if has_text {
            wrapped.height()
        } else {
            self.line_height
        };
        let height_at = |index: usize| {
            if has_text {
                wrapped.row_height_at(index)
            } else {
                self.line_height
            }
        };
        let scroll_y = if input.viewport.reveal_caret {
            reveal_scroll(
                input.viewport.y,
                caret_at.y,
                height_at(input.cursor()),
                viewport,
                content,
            )
        } else {
            clamp_scroll(input.viewport.y, viewport, content)
        };
        let origin = point(bounds.left() + inset, bounds.top() - scroll_y);
        let right_edge = bounds.right() - inset;
        let selection = if has_text {
            wrapped
                .selection_spans(&input.selection)
                .into_iter()
                .map(|(row, left, right)| {
                    let row = &wrapped.rows()[row];
                    let top = origin.y + row.top;
                    fill(
                        Bounds::from_corners(
                            point(origin.x + left, top),
                            point(
                                right.map_or(right_edge, |right| origin.x + right),
                                top + row.height,
                            ),
                        ),
                        style.selection,
                    )
                })
                .collect()
        } else {
            smallvec::SmallVec::new()
        };
        let caret_at = match input.pointer.drag.drop_caret().filter(|_| has_text) {
            Some(index) => Some((wrapped.position_for_index(index), height_at(index))),
            None => (focused && input.selection.is_empty())
                .then(|| (caret_at, height_at(input.cursor()))),
        };
        let caret = caret_at.map(|(caret_at, height)| {
            fill(
                Bounds::new(
                    point(origin.x + caret_at.x, origin.y + caret_at.y + scaled(1.)),
                    size(scaled(1.5), height - scaled(2.)),
                ),
                style.caret,
            )
        });
        let backdrop = shape.live.map(|live| {
            let visible = bounds.top()..bounds.bottom();
            Backdrop::of(wrapped, &live.ink, origin, right_edge, visible)
        });
        InputPaint {
            shape,
            selection,
            caret,
            backdrop,
            scroll: scaled(0.),
            scroll_y,
        }
    }
}
