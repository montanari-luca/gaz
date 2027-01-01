mod picture;
mod sheet;

use ardia_state::tabs::Tab;
use ardia_state::windows::WindowKind;
use ardia_theme::new_tab_background::{Background, Category, STAR, find};
use gpui::{
    AnyElement, App, Bounds, Corners, IntoElement, ParentElement, Pixels, RenderOnce, Styled,
    Window, canvas, div, fill, point, prelude::*, size,
};

use crate::primitives::ambient;
use crate::scale::px;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;
use picture::Picture;

const LAYER: &str = "new-tab-background";

pub fn chosen(c: &Chrome) -> Option<&'static Background> {
    if c.window.kind == WindowKind::Incognito {
        return None;
    }
    c.state
        .profile(c.window.profile_id.as_str())
        .and_then(|profile| profile.new_tab_background.as_deref())
        .and_then(find)
}

pub fn layer(c: &Chrome, tab: &Tab, page: Rect) -> Option<AnyElement> {
    let background = chosen(c)?;
    if page.w <= 0.0 || page.h <= 0.0 {
        return None;
    }
    let radius = c.layout.page_corner_radius();
    let top = if c.layout.toolbar > 0.0 { 0.0 } else { radius };
    Some(
        Layer {
            tab: tab.id.as_str().to_owned().into(),
            background: background.id,
            page: [page.w, page.h],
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

#[derive(IntoElement)]
struct Layer {
    tab: gpui::SharedString,
    background: &'static str,
    page: [f32; 2],
    corners: Corners<f32>,
}

#[derive(Clone, Debug, PartialEq)]
struct Scene {
    background: &'static str,
    page: [f32; 2],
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
        let [width, height] = self.page;
        let scene = Scene {
            background: self.background,
            page: self.page,
            moves: find(self.background)
                .is_some_and(|shown| Surroundings::of(window, cx).lets_move(shown)),
        };
        let style = gpui::StyleRefinement::default()
            .absolute()
            .left_0()
            .top_0()
            .w(px(width))
            .h(px(height));
        div()
            .id(gpui::ElementId::Name(
                format!("{LAYER}:{}", self.tab).into(),
            ))
            .debug_selector(|| LAYER.into())
            .absolute()
            .left_0()
            .top_0()
            .w(px(width))
            .h(px(height))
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
    let [width, height] = scene.page;
    let scale = crate::scale::current();
    let raster = background.raster(width * scale, height * scale, window.scale_factor());
    let picture = window.use_keyed_state("picture", cx, |_, _| Picture::default());
    let moving = scene.moves && Surroundings::of(window, cx).lets_move(background);
    let held = ambient::gesturing(window);
    let sheet = picture.update(cx, |picture, cx| {
        picture.show(background, raster, moving && !held, window, cx)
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
        move |bounds, (), window, _| {
            if let Some(sheet) = sheet {
                sheet.paint(bounds, window);
                stars(background, bounds, window);
            }
        },
    )
    .size_full()
    .into_any_element()
}

fn stars(background: &Background, page: Bounds<Pixels>, window: &mut Window) {
    for star in background.stars() {
        let side = px(star.size);
        let at = page.origin + point(page.size.width * star.across, page.size.height * star.down);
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
