use ardia_shell::{NativeWidget, WidgetContext};
use gpui::{AnyElement, App, Bounds, Hsla, Pixels, Window, canvas, point, prelude::*, size};

use super::{color, finite, styled};
use crate::primitives::tokens::opacity;
use crate::scale::px;

const PITCH: f32 = 28.0;
const DOT: f32 = 2.0;
const FADE: f32 = 240.0;
const MOST: usize = 160;

pub struct DotGridWidget;

fn strength(y: f32, fade: f32) -> f32 {
    if fade <= 0.0 {
        1.0
    } else {
        (y / fade).clamp(0.0, 1.0)
    }
}

fn marks(length: f32, pitch: f32) -> impl Iterator<Item = f32> + Clone {
    (0..MOST)
        .map(move |index| (index as f32 + 0.5) * pitch)
        .take_while(move |at| *at < length)
}

fn paint(bounds: Bounds<Pixels>, pitch: f32, fade: f32, ink: Hsla, window: &mut Window) {
    let width = crate::scale::points(bounds.size.width);
    let height = crate::scale::points(bounds.size.height);
    let columns = marks(width, pitch);
    for y in marks(height, pitch) {
        let ink = ink.opacity(strength(y, fade));
        for x in columns.clone() {
            let corner = bounds.origin + point(px(x - DOT / 2.0), px(y - DOT / 2.0));
            let dot = Bounds::new(corner, size(px(DOT), px(DOT)));
            window.paint_quad(gpui::fill(dot, ink).corner_radii(px(DOT / 2.0)));
        }
    }
}

impl NativeWidget for DotGridWidget {
    fn props_type(&self) -> &str {
        "{ pitch?: number; fade?: number }"
    }

    fn doc(&self) -> Option<&str> {
        Some(
            "A quiet grid of dots for behind a page, pitch points apart, fading in from nothing at the top over fade points.",
        )
    }

    fn render(&self, cx: WidgetContext<'_>, _: &mut Window, _: &mut App) -> AnyElement {
        let pitch = finite(cx.prop_f64("pitch"), 8.0, 256.0, PITCH);
        let fade = finite(cx.prop_f64("fade"), 0.0, 4096.0, FADE);
        let ink = color(&cx, "foreground").opacity(opacity::WASH);
        let dots = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| paint(bounds, pitch, fade, ink, window),
        )
        .size_full();
        styled(
            gpui::div()
                .debug_selector(|| "shell-dot-grid".to_owned())
                .overflow_hidden()
                .child(dots),
            cx.style,
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_start_half_a_pitch_in_and_never_pass_the_edge_or_the_limit() {
        let across: Vec<f32> = marks(100.0, 28.0).collect();
        assert_eq!(across, [14.0, 42.0, 70.0, 98.0]);
        assert_eq!(marks(0.0, 28.0).count(), 0);
        assert_eq!(marks(1.0e9, 8.0).count(), MOST);
    }

    #[test]
    fn dots_fade_in_from_the_top() {
        assert_eq!(strength(0.0, 320.0), 0.0);
        assert_eq!(strength(160.0, 320.0), 0.5);
        assert_eq!(strength(900.0, 320.0), 1.0);
        assert_eq!(strength(0.0, 0.0), 1.0);
    }
}
