mod dress;
mod picture;
mod sheet;

use ardia_state::BrowserState;
use ardia_state::tabs::Tab;
use ardia_state::windows::{BrowserWindow, WindowKind};
use ardia_theme::new_tab_background::{Background, Category, STAR, find};
use gpui::{
    AnyElement, App, Bounds, Corners, IntoElement, ParentElement, Pixels, RenderOnce, Styled,
    Window, canvas, div, fill, point, prelude::*, size,
};

use crate::chrome_slots::{SlotId, replaced};
use crate::primitives::ambient;
use crate::scale::px;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;
use dress::Dress;
pub use dress::{Surface, frost};
use picture::Picture;

const LAYER: &str = "new-tab-background";

fn of_window(state: &BrowserState, window: &BrowserWindow) -> Option<&'static Background> {
    if window.kind == WindowKind::Incognito || window.profile_id.is_incognito() {
        return None;
    }
    state
        .profile(window.profile_id.as_str())
        .and_then(|profile| profile.new_tab_background.as_deref())
        .and_then(find)
}

pub fn chosen(c: &Chrome) -> Option<&'static Background> {
    of_window(c.state, c.window)
}

pub fn spread(state: &BrowserState, window: &str) -> Option<&'static Background> {
    let background = of_window(state, state.window(window)?)?;
    let tab = state.active_tab(window)?;
    let fills = tab.shows_new_tab()
        && state.split_of(tab.id.as_str()).is_none()
        && !crate::window::page_overlays::shows_empty_card(state, tab)
        && !replaced(SlotId::NewTabRoot)
        && !replaced(SlotId::WindowRoot);
    (fills && crate::look::glass_permitted()).then_some(background)
}

pub fn shows_through(state: &BrowserState, window: &str) -> bool {
    let chosen = state
        .window(window)
        .and_then(|window| of_window(state, window));
    let Some(active) = state.active_tab(window).filter(|_| chosen.is_some()) else {
        return false;
    };
    let empty = |id: &str| state.tab(id).is_some_and(|tab| tab.shows_new_tab());
    let shown = active.shows_new_tab()
        || state
            .split_of(active.id.as_str())
            .is_some_and(|split| split.tab_ids().iter().any(|id| empty(id.as_str())));
    shown && crate::look::glass_permitted()
}

pub fn frosts(c: &Chrome) -> bool {
    chosen(c).is_some() && crate::look::glass_permitted()
}

pub fn through_window(c: &Chrome) -> Option<AnyElement> {
    c.look.picture()?;
    Some(
        div()
            .debug_selector(|| "new-tab-ground".into())
            .absolute()
            .inset_0()
            .child(frost(Surface::Window, c.look, 0.0))
            .into_any_element(),
    )
}

pub fn on_card(c: &Chrome) -> Option<AnyElement> {
    let background = c.look.picture()?;
    let radius = c.layout.page_corner_radius();
    let page = c.layout.page();
    let toolbar = if c.layout.toolbar > 0.0 { page.y } else { 0.0 };
    let edge = div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .continuous_corners()
        .border(px(crate::primitives::tokens::HAIRLINE))
        .border_color(c.p.pane_edge);
    let picture = Layer {
        of: "card".into(),
        background: background.id,
        dress: Dress::window(c.look, toolbar),
        corners: Corners::all(radius),
    };
    Some(
        div()
            .absolute()
            .inset_0()
            .child(picture)
            .child(edge)
            .into_any_element(),
    )
}

pub fn layer(c: &Chrome, tab: &Tab, page: Rect) -> Option<AnyElement> {
    let background = chosen(c)?;
    let behind = c.look.picture().is_some() && c.is_active(&tab.id);
    if behind || page.w <= 0.0 || page.h <= 0.0 {
        return None;
    }
    let radius = c.layout.page_corner_radius();
    let top = if c.layout.toolbar > 0.0 { 0.0 } else { radius };
    Some(
        Layer {
            of: tab.id.as_str().to_owned().into(),
            background: background.id,
            dress: Dress::pane(c.look),
            corners: Corners {
                top_left: top,
                top_right: top,
                bottom_left: radius,
                bottom_right: radius,
            },
        }
        .into_any_element(),
    )
}

fn whole(window: &Window) -> Bounds<Pixels> {
    Bounds::new(point(px(0.0), px(0.0)), window.viewport_size())
}

#[derive(IntoElement)]
struct Layer {
    of: gpui::SharedString,
    background: &'static str,
    dress: Dress,
    corners: Corners<f32>,
}

#[derive(Clone, Debug, PartialEq)]
struct Scene {
    background: &'static str,
    window: [f32; 2],
    dress: Dress,
    moves: bool,
}

#[derive(Clone, Copy)]
struct Surroundings {
    visible: bool,
    active: bool,
    reduce_motion: bool,
    power: gpui::PowerMode,
}

impl Surroundings {
    fn of(window: &Window, cx: &App) -> Self {
        Surroundings {
            visible: window.is_visible(),
            active: window.is_window_active() || gpui::frame_tap::films_hidden_windows(),
            reduce_motion: cx.reduce_motion(),
            power: cx.power_mode(),
        }
    }

    fn lets_move(self, background: &Background) -> bool {
        background.category == Category::Animated
            && self.visible
            && self.active
            && !self.reduce_motion
            && self.power != gpui::PowerMode::LowPower
    }
}

impl RenderOnce for Layer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let viewport = window.viewport_size();
        let scene = Scene {
            background: self.background,
            window: [viewport.width, viewport.height].map(crate::scale::points),
            dress: self.dress,
            moves: find(self.background)
                .is_some_and(|shown| Surroundings::of(window, cx).lets_move(shown)),
        };
        let style = gpui::StyleRefinement::default().absolute().inset_0();
        div()
            .id(gpui::ElementId::Name(format!("{LAYER}:{}", self.of).into()))
            .debug_selector(|| LAYER.into())
            .absolute()
            .inset_0()
            .child(crate::primitives::plugin_surface::rounded_clip_frame(
                self.corners,
                ambient::isolated(LAYER, style, scene, draw).into_any_element(),
            ))
    }
}

fn draw(scene: &Scene, window: &mut Window, cx: &mut App) -> AnyElement {
    let Some(background) = find(scene.background) else {
        return div().into_any_element();
    };
    let [width, height] = scene.window;
    let scale = crate::scale::current();
    let raster = background.raster(width * scale, height * scale, window.scale_factor());
    let picture = window.use_keyed_state("picture", cx, |_, _| Picture::default());
    let moving = scene.moves && Surroundings::of(window, cx).lets_move(background);
    let held = ambient::gesturing(window);
    let (sheet, shade) = picture.update(cx, |picture, cx| {
        let sheet = picture.show(background, raster, moving && !held, window, cx);
        (sheet, picture.dressed(scene.dress, scene.window, window))
    });
    if moving {
        let after = if held {
            std::time::Duration::from_millis(ambient::RECHECK_MS)
        } else {
            picture::STEP_TICK
        };
        ambient::recheck(window.current_view(), after, window, cx);
    }
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let Some(sheet) = sheet else {
                return;
            };
            let whole = whole(window);
            sheet.paint(whole, window);
            stars(background, whole, window);
            if let Some(shade) = shade {
                shade.paint(whole, window);
            }
        },
    )
    .size_full()
    .into_any_element()
}

fn stars(background: &Background, sky: Bounds<Pixels>, window: &mut Window) {
    for star in background.stars() {
        let side = px(star.size);
        let at = sky.origin + point(sky.size.width * star.across, sky.size.height * star.down);
        window.paint_quad(
            fill(
                Bounds::new(at, size(side, side)),
                crate::primitives::theme_bridge::hsla(STAR.with_alpha(star.glow)),
            )
            .corner_radii(side / 2.0),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_theme::new_tab_background::ALL;
    use gpui::PowerMode;

    #[test]
    fn only_an_animated_background_in_a_window_in_use_moves() {
        let in_use = Surroundings {
            visible: true,
            active: true,
            reduce_motion: false,
            power: PowerMode::Balanced,
        };
        for background in &ALL {
            let animated = background.category == Category::Animated;
            assert_eq!(in_use.lets_move(background), animated);
            for resting in [
                Surroundings {
                    visible: false,
                    ..in_use
                },
                Surroundings {
                    active: false,
                    ..in_use
                },
                Surroundings {
                    reduce_motion: true,
                    ..in_use
                },
                Surroundings {
                    power: PowerMode::LowPower,
                    ..in_use
                },
            ] {
                assert!(!resting.lets_move(background), "{}", background.id);
            }
        }
    }
}
