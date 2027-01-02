use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, DispatchPhase, IntoElement, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Styled, canvas, div, prelude::*,
};
use state::WindowId;
use state::shortcuts::Platform;

use crate::scale::px;
use crate::sidebar::tab_strip::PeekReveal;
use crate::window::caption_buttons::{
    CaptionInk, TITLE_METRICS, captions, closes_the_browser_window, title_captions_in, title_width,
};
use crate::window::chrome::Chrome;
use crate::window::layout::{ChromeLayout, Rect};
use crate::window::motion::Curve;
use crate::window::place_at::PlaceAt;

pub const HEIGHT: f32 = 34.0;
pub const WAIT: Duration = Duration::from_millis(200);
pub const MOVE: (Duration, Curve) = (Duration::from_millis(150), Curve::DockSlide);
pub const LEFT_FOR: Duration = Duration::from_millis(30);
pub const OVERSHOOT: f32 = 100.0;
const LOWEST_EDGE: f32 = 8.0;

crate::window::forget::window_state! {
    static BANDS: HashMap<WindowId, Band>;
}

fn with_band<R>(window: &WindowId, f: impl FnOnce(&mut Band) -> R) -> R {
    BANDS.with(|bands| f(bands.borrow_mut().entry(window.clone()).or_default()))
}

fn reset(window: &WindowId) {
    BANDS.with(|bands| bands.borrow_mut().remove(window));
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Band {
    inside: bool,
    changed_at: Option<Instant>,
    left_at: Option<Instant>,
    out: bool,
    from: f32,
    moved_at: Option<Instant>,
    drop: f32,
}

impl Band {
    pub fn point(&mut self, inside: bool, now: Instant) -> bool {
        self.left_at = None;
        let changed = self.inside != inside;
        if changed {
            self.inside = inside;
            self.changed_at = Some(now);
        }
        changed
    }

    pub fn exit(&mut self, now: Instant) -> bool {
        let leaves = self.inside && self.left_at.is_none();
        if leaves {
            self.left_at = Some(now);
        }
        leaves
    }

    pub fn tick(&mut self, just_above: bool, now: Instant) -> bool {
        if let Some(at) = self.left_at
            && !just_above
            && now.saturating_duration_since(at) >= LEFT_FOR
        {
            self.left_at = None;
            self.inside = false;
            self.changed_at = Some(at);
        }
        let waited = self
            .changed_at
            .is_none_or(|at| now.saturating_duration_since(at) >= WAIT);
        if self.inside == self.out || !waited {
            return false;
        }
        self.from = self.value(now);
        self.out = self.inside;
        self.moved_at = Some(now);
        true
    }

    pub fn target(&self) -> f32 {
        if self.out { 1.0 } else { 0.0 }
    }

    pub fn value(&self, now: Instant) -> f32 {
        let Some(at) = self.moved_at else {
            return self.target();
        };
        let (length, curve) = MOVE;
        let t = now.saturating_duration_since(at).as_secs_f32() / length.as_secs_f32();
        self.from + (self.target() - self.from) * curve.apply(t)
    }

    pub fn sliding(&self, now: Instant) -> bool {
        self.moved_at
            .is_some_and(|at| now.saturating_duration_since(at) < MOVE.0)
    }

    pub fn running(&self, now: Instant) -> bool {
        self.left_at.is_some() || self.inside != self.out || self.sliding(now)
    }
}

pub fn wanted(platform: Platform, layout: &ChromeLayout) -> bool {
    platform == Platform::Windows
        && !layout.window_frame.full_screen
        && !layout.page_full_screen
        && layout.strip.is_none()
        && layout.caption_corner.is_none()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandPlace {
    pub left: f32,
    pub right: f32,
    pub edge: f32,
}

impl BandPlace {
    pub fn of(layout: &ChromeLayout) -> BandPlace {
        let card = layout.card;
        let reaches_the_window = card.right() + layout.frame.inset >= layout.width - 0.5;
        BandPlace {
            left: card.x,
            right: if reaches_the_window {
                layout.width
            } else {
                card.right()
            },
            edge: card.y.clamp(LOWEST_EDGE, HEIGHT),
        }
    }

    pub fn height(self, slide: f32) -> f32 {
        self.edge + (HEIGHT - self.edge) * slide.clamp(0.0, 1.0)
    }

    pub fn holds(self, x: f32, y: f32, slide: f32) -> bool {
        (self.left..=self.right).contains(&x) && (0.0..self.height(slide)).contains(&y)
    }

    pub fn just_above(self, x: f32, y: f32) -> bool {
        (self.left..=self.right).contains(&x) && (-OVERSHOOT..0.0).contains(&y)
    }
}

pub fn reveal(
    id: &WindowId,
    layout: &ChromeLayout,
    still: bool,
    now: Instant,
    window: &gpui::Window,
) -> PeekReveal {
    let platform = crate::window::caption_buttons::platform();
    if !wanted(platform, layout) {
        reset(id);
        return PeekReveal::default();
    }
    let place = BandPlace::of(layout);
    let (starts, reveal) = with_band(id, |band| {
        let just_above = band.left_at.is_some() && {
            let (x, y) = crate::scale::logical_point(window.live_mouse_position());
            if place.holds(x, y, band.value(now)) {
                band.point(true, now);
            }
            place.just_above(x, y)
        };
        let starts = band.tick(just_above, now);
        let slide = if still {
            band.target()
        } else {
            band.value(now)
        };
        let scale = crate::scale::current() * window.scale_factor();
        band.drop = drop_at(layout, slide, scale);
        let reveal = PeekReveal {
            slide,
            running: band.running(now),
            sliding: !still && band.sliding(now),
        };
        (starts, reveal)
    });
    if starts {
        crate::window::motion::begin_chrome_motion(window);
        if reveal.slide < 1.0 {
            telemetry::counts::count("title_band_reveals");
        }
    }
    reveal
}

pub fn drop_at(layout: &ChromeLayout, slide: f32, scale: f32) -> f32 {
    let travel = (HEIGHT - layout.card.y).max(0.0) * slide.clamp(0.0, 1.0);
    (travel * scale).round() / scale
}

pub fn lowered(window: &WindowId) -> f32 {
    BANDS.with(|bands| bands.borrow().get(window).map_or(0.0, |band| band.drop))
}

pub fn lowered_page(page: AnyElement, drop: f32, corners: gpui::Corners<f32>) -> AnyElement {
    if drop <= 0.0 {
        return page;
    }
    let held = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .top(px(-drop))
        .child(page);
    let clip = div().size_full().relative().child(held).into_any_element();
    div()
        .relative()
        .size_full()
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .top(px(drop))
                .child(crate::primitives::plugin_surface::rounded_clip_frame(
                    corners, clip,
                )),
        )
        .into_any_element()
}

fn watch(window_id: WindowId, place: BandPlace) -> AnyElement {
    let exited = window_id.clone();
    let released = window_id.clone();
    let point = move |id: &WindowId, position: gpui::Point<gpui::Pixels>, pressed: bool| {
        let (x, y) = crate::scale::logical_point(position);
        let now = crate::sidebar::motion_clock::now();
        with_band(id, |band| {
            let inside = place.holds(x, y, band.value(now));
            let opens_by_a_press = inside && pressed && !band.inside;
            !opens_by_a_press && band.point(inside, now)
        })
    };
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |_: &MouseExitEvent, phase, window, _| {
                let now = crate::sidebar::motion_clock::now();
                if phase == DispatchPhase::Capture && with_band(&exited, |band| band.exit(now)) {
                    window.refresh();
                }
            });
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                let pressed = event.pressed_button.is_some() || cx.has_active_drag();
                if phase == DispatchPhase::Capture && point(&window_id, event.position, pressed) {
                    window.refresh();
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
                if phase == DispatchPhase::Capture && point(&released, event.position, false) {
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}

pub fn title_band(c: &Chrome, maximized: bool, reveal: PeekReveal) -> AnyElement {
    let place = BandPlace::of(c.layout);
    let root = div()
        .absolute()
        .inset_0()
        .child(crate::sidebar::strip_motion::frame_driver(
            reveal.running && !reveal.sliding,
        ))
        .child(crate::sidebar::strip_motion::interactive_frame_driver(
            reveal.sliding,
        ))
        .child(watch(c.window.id.clone(), place));
    if reveal.slide <= 0.0 {
        return root.into_any_element();
    }
    let shown = captions(Platform::Windows, maximized, c.layout.window_frame);
    let width = place.right - place.left;
    let buttons = title_width(shown.len());
    let metrics = crate::window::caption_buttons::Metrics {
        height: HEIGHT,
        ..TITLE_METRICS
    };
    root.child(
        crate::sidebar::header::window_drag(div())
            .id("title-band")
            .debug_selector(|| "title-band".into())
            .place_at(Rect::new(
                place.left,
                0.0,
                width,
                place.height(reveal.slide),
            ))
            .overflow_hidden()
            .occlude()
            .child(
                div()
                    .absolute()
                    .left(px(width - buttons))
                    .top_0()
                    .w(px(buttons))
                    .h(px(HEIGHT))
                    .opacity(reveal.slide.clamp(0.0, 1.0))
                    .children(title_captions_in(
                        metrics,
                        &shown,
                        buttons,
                        CaptionInk::of_palette(&c.look.ink().p),
                        &closes_the_browser_window(c),
                    )),
            ),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests;
