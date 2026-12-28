use gpui::{
    App, AvailableSpace, Bounds, LayoutId, Pixels, Size, Style, Window, point, px, relative, size,
};

use super::{InputLine, TextInput};
use crate::primitives::tokens::line_height;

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
                let bounds = Bounds::new(point(px(0.), px(0.)), size(width, self.line_height));
                self.shape(self.input.read(cx), bounds, window)
                    .wrapped
                    .as_ref()
                    .map_or(self.line_height, |wrapped| wrapped.height())
            });
            text.min(px(most)).max(self.line_height)
        });
        size(width.unwrap_or(px(0.)), height)
    }
}
