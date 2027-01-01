pub mod background;
pub mod extras;
pub(crate) mod incognito_eyes;
pub mod motion;
pub mod personalize;
mod pick_up_card;
pub mod power_up;
pub mod suggested;

use crate::primitives::tokens::typography::TextRole;
use std::sync::{Arc, OnceLock};

use crate::omnibox::CommandPanel;
use crate::primitives::a11y::Accessible;
use crate::scale::px;
use crate::sidebar::motion_clock;
use gpui::{
    AnyElement, Image, ImageFormat, IntoElement, ParentElement, RenderOnce, Styled, div, img,
    prelude::*,
};
use state::TabId;
use state::tabs::Tab;
use state::windows::WindowKind;
use theme::layout::command_bar;
use theme::motion::{Spring, SpringCurve};
use theme::winter_icon::LOGO_PNG;

use crate::primitives::icons::{Icon, icon};
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;

pub const MARK_SIZE: f32 = 100.0;
pub const LOGO_SIZE: f32 = 72.0;
pub const MARK_ABOVE_BAR: f32 = 84.1;
pub const BAR_OFFSET: f32 = 1.0;
pub const CENTRE_LIFT: f32 = 158.0;
pub const MIN_CENTRED_TOP: f32 = 100.0;
pub const BAR_DROP: f32 = 38.0;
pub const HEADING_GAP_ABOVE_MARK: f32 = theme::tokens::space::L;
pub const HEADING_EDGE: f32 = theme::tokens::space::XL;
pub const HEADING_HEIGHT: f32 = 74.0;
pub const HEADING_GAP: f32 = theme::tokens::space::S;
pub const HEADING_ROW_GAP: f32 = theme::tokens::space::ML;
pub const HEADING_ICON_HEIGHT: f32 = 28.0;
pub const HEADING_BLURB_WIDTH: f32 = 460.0;
pub const INCOGNITO_BLURB: &str = "Pages you visit here aren't saved to your history. Cookies and site data are deleted when you close all Incognito windows.";

pub fn mark_image() -> Arc<Image> {
    static MARK: OnceLock<Arc<Image>> = OnceLock::new();
    Arc::clone(
        MARK.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, LOGO_PNG.to_vec()))),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NtpGeometry {
    pub bar: Rect,
    pub mark: Rect,
}

pub fn bar_width(view_width: f32) -> f32 {
    crate::omnibox::frame::bar_width(view_width)
}

pub fn bar_top(height: f32, under: f32, heading_height: f32) -> f32 {
    let centred =
        ((height - under) / 2.0 - CENTRE_LIFT).max(MIN_CENTRED_TOP) + BAR_DROP + BAR_OFFSET + under;
    let reserve = if heading_height > 0.0 {
        HEADING_EDGE + heading_height + HEADING_GAP_ABOVE_MARK + MARK_ABOVE_BAR
    } else {
        0.0
    };
    centred.max(under + reserve)
}

pub fn missing_toolbar(layout: &crate::window::layout::ChromeLayout) -> f32 {
    if layout.toolbar > 0.0 {
        0.0
    } else {
        theme::layout::toolbar::row(false).height
    }
}

pub fn heading_top(bar_top: f32, heading_height: f32) -> f32 {
    bar_top - MARK_ABOVE_BAR - HEADING_GAP_ABOVE_MARK - heading_height
}

pub fn geometry(page: Rect) -> NtpGeometry {
    geometry_with_heading(page, false, 0.0)
}

fn rock_bar_top(c: &Chrome, page: Rect) -> Option<f32> {
    use crate::omnibox::Variant::Hero;
    use crate::omnibox::view::{list_height, panel_height};

    if c.window.kind != WindowKind::Incognito {
        return None;
    }
    let panel = panel_height(c, Hero, 0.0);
    let room = c.layout.height - page.y - panel - list_height(c, Hero, 1);
    let top = ((page.h - panel) / 2.0).min(room);
    incognito_eyes::fit(top).then_some(top)
}

pub fn hero_geometry(c: &Chrome, page: Rect, has_results: bool) -> NtpGeometry {
    use crate::omnibox::Variant::Hero;
    use crate::omnibox::view::{list_height, panel_height};

    if let Some(top) = rock_bar_top(c, page) {
        let mut geometry = geometry(page);
        geometry.bar.y = page.y + top;
        geometry.mark.y = geometry.bar.y - MARK_ABOVE_BAR;
        return geometry;
    }
    let incognito = c.window.kind == WindowKind::Incognito;
    let mut geometry = geometry_with_heading(page, incognito, missing_toolbar(c.layout));
    let room = if incognito {
        c.layout.height - c.layout.page().y
    } else {
        page.h
    };
    let available = room - panel_height(c, Hero, 0.0);
    let mut top = available - list_height(c, Hero, 1);
    if incognito && top < HEADING_ICON_HEIGHT {
        let fits_title = !has_results && available >= HEADING_ICON_HEIGHT;
        top = if fits_title { HEADING_ICON_HEIGHT } else { 0.0 };
    }
    geometry.bar.y = geometry.bar.y.min(page.y + top.max(0.0));
    geometry.mark.y = geometry.bar.y - MARK_ABOVE_BAR;
    geometry
}

pub fn geometry_with_heading(page: Rect, heading: bool, under: f32) -> NtpGeometry {
    let width = bar_width(page.w).max(0.0);
    let x = page.x + (page.w / 2.0 - width / 2.0).max(command_bar::NTP_MIN_X) + BAR_OFFSET;
    let top = page.y + bar_top(page.h, under, if heading { HEADING_HEIGHT } else { 0.0 });
    NtpGeometry {
        bar: Rect::new(x, top, width, command_bar::NTP_HEIGHT),
        mark: Rect::new(
            page.x + page.w / 2.0 + BAR_OFFSET - MARK_SIZE / 2.0,
            top - MARK_ABOVE_BAR,
            MARK_SIZE,
            MARK_ABOVE_BAR,
        ),
    }
}

pub const INTRO_SPRING: Spring = Spring::SMOOTH;
const INTRO_AT_REST: f64 = 0.004;
const INTRO_RISE: f32 = 80.0;
const INTRO_DELAY: f64 = 0.08;

fn intro_length(spring: SpringCurve) -> f64 {
    INTRO_DELAY + spring.settling_time(INTRO_AT_REST / f64::from(INTRO_RISE))
}

fn intro_offset(spring: SpringCurve, seconds: f64) -> f32 {
    INTRO_RISE * (1.0 - spring.value(seconds - INTRO_DELAY, 0.0) as f32)
}

const MAX_INTRO_STARTS: usize = 256;

thread_local! {
    static INTRO_STARTS: std::cell::RefCell<
        crate::primitives::favicon::BoundedLru<TabId, Option<std::time::Instant>>,
    > = std::cell::RefCell::new(crate::primitives::favicon::BoundedLru::new(MAX_INTRO_STARTS));
}

pub const FRESH_TAB_MS: i64 = 2_000;

pub fn opened_just_now(created_at: i64, now: i64) -> bool {
    (0..FRESH_TAB_MS).contains(&now.saturating_sub(created_at))
}

fn intro_seconds(tab: &TabId, fresh: bool) -> f64 {
    INTRO_STARTS.with(|starts| {
        let mut starts = starts.borrow_mut();
        if let Some(found) = starts.get(tab).copied() {
            return found.map_or(f64::INFINITY, |start| {
                motion_clock::since(start).as_secs_f64()
            });
        }
        let start = fresh.then(motion_clock::now);
        starts.insert(tab.clone(), start);
        start.map_or(f64::INFINITY, |start| {
            motion_clock::since(start).as_secs_f64()
        })
    })
}

fn fresh(tab: &Tab) -> bool {
    opened_just_now(tab.created_at, state::store::now_ms())
}

#[derive(IntoElement)]
struct Mark {
    tab: TabId,
    fresh: bool,
    at: Rect,
}

impl RenderOnce for Mark {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let spring = INTRO_SPRING.snapshot();
        let seconds = if cx.reduce_motion() {
            f64::INFINITY
        } else {
            intro_seconds(&self.tab, self.fresh)
        };
        let moving = seconds < intro_length(spring);
        if moving {
            window.request_animation_frame();
        }
        div()
            .id("ntp-mark")
            .debug_selector(|| "ntp-mark".into())
            .absolute()
            .left(px(self.at.x))
            .top(px(self.at.y))
            .w(px(self.at.w))
            .h(px(self.at.h))
            .overflow_hidden()
            .child(
                img(mark_image())
                    .absolute()
                    .left(px((self.at.w - LOGO_SIZE) / 2.0))
                    .top(px(if moving {
                        intro_offset(spring, seconds)
                    } else {
                        0.0
                    }))
                    .size(px(LOGO_SIZE)),
            )
    }
}

#[derive(Clone, Copy, Debug, Default)]
enum GlowPassState {
    #[default]
    Inactive,
    Active(Option<f64>),
}

thread_local! {
    static GLOWS_BUILT: std::cell::Cell<GlowPassState> =
        const { std::cell::Cell::new(GlowPassState::Inactive) };
}

pub struct GlowPass {
    outer: GlowPassState,
}

impl GlowPass {
    pub fn begin() -> Self {
        GlowPass {
            outer: GLOWS_BUILT.replace(GlowPassState::Active(None)),
        }
    }

    pub fn end(self) -> Option<std::time::Duration> {
        let built = match GLOWS_BUILT.replace(self.outer) {
            GlowPassState::Active(seconds) => seconds,
            GlowPassState::Inactive => None,
        };
        built.map(|seconds_left| std::time::Duration::from_secs_f64(seconds_left.max(0.0)))
    }
}

fn note_glow_built(seconds_left: f64) {
    GLOWS_BUILT.with(|built| {
        if let GlowPassState::Active(longest) = built.get() {
            built.set(GlowPassState::Active(Some(
                longest.map_or(seconds_left, |longest| longest.max(seconds_left)),
            )));
        }
    });
}

fn power_up(c: &Chrome, tab: &Tab, page: Rect, bar: Rect) -> Option<AnyElement> {
    let palette = &c.look.theme.power_up_palette;
    let seconds = intro_seconds(&tab.id, fresh(tab));
    if palette.is_empty() || seconds >= f64::from(power_up::PAGE_SECONDS) {
        return None;
    }
    note_glow_built(f64::from(power_up::PAGE_SECONDS) - seconds);
    let request = power_up::PowerUpRequest {
        key: tab.id.as_str().to_owned(),
        page: [page.w, page.h],
        halo: [bar.x, bar.y, bar.w, bar.h],
        palette: palette.iter().map(|c| [c.r, c.g, c.b, c.a]).collect(),
        dark: c.look.dark,
        corner_radius: command_bar::NTP_RADIUS + power_up::HALO_CORNER_EXTRA,
        speed: power_up::SPEED,
        origin: power_up::ORIGIN,
    };
    Some(power_up::PowerUpLayer::new(&tab.id, request, Arc::clone(c.host)).into_any_element())
}

fn mark(tab: &Tab, at: Rect, page: Rect) -> AnyElement {
    Mark {
        tab: tab.id.clone(),
        fresh: fresh(tab),
        at: Rect::new(at.x - page.x, at.y - page.y, at.w, at.h),
    }
    .into_any_element()
}

pub(crate) fn pane_mark(tab: &Tab, width: f32, bar_top: f32) -> AnyElement {
    let at = Rect::new(
        (width - MARK_SIZE) / 2.0,
        bar_top - MARK_ABOVE_BAR,
        MARK_SIZE,
        MARK_ABOVE_BAR,
    );
    mark(tab, at, Rect::default())
}

fn eyes(c: &Chrome, tab: &Tab, at: Rect, page: Rect) -> AnyElement {
    incognito_eyes::IncognitoEyes {
        tab: tab.id.clone(),
        fresh: fresh(tab),
        color: c.p.text,
        at: Rect::new(at.x - page.x, at.y - page.y, at.w, at.h),
    }
    .into_any_element()
}

fn incognito_heading(c: &Chrome, bar: Rect) -> AnyElement {
    let height = bar.y.min(HEADING_HEIGHT);
    let compact = height < theme::tokens::DISPLAY_LINE_HEIGHT;
    let title_size = if compact {
        crate::primitives::tokens::type_size::large()
    } else {
        crate::primitives::tokens::type_size::hero()
    };
    div()
        .id("ntp-incognito-heading")
        .debug_selector(|| "ntp-incognito-heading".into())
        .absolute()
        .left(px(bar.x))
        .top(px(heading_top(bar.y, height).max(0.0)))
        .w(px(bar.w))
        .h(px(height))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(HEADING_GAP))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(HEADING_ROW_GAP))
                .child(
                    div()
                        .debug_selector(|| "ntp-incognito-icon".into())
                        .h(px(HEADING_ICON_HEIGHT))
                        .flex()
                        .items_center()
                        .child(icon(
                            Icon::Incognito,
                            Icon::Incognito.beside(title_size),
                            c.p.text,
                        )),
                )
                .child(
                    TextRole::Hero
                        .apply(div())
                        .id("ntp-incognito-title")
                        .debug_selector(|| "ntp-incognito-title".into())
                        .a11y(crate::primitives::a11y::Role::Heading, "Incognito")
                        .when(compact, |this| {
                            this.text_size(px(title_size))
                                .line_height(px(HEADING_ICON_HEIGHT))
                        })
                        .text_color(c.p.text)
                        .child(crate::i18n::t("Incognito")),
                ),
        )
        .child(
            TextRole::Body
                .apply(div())
                .debug_selector(|| "ntp-incognito-blurb".into())
                .flex_none()
                .w_full()
                .max_w(px(HEADING_BLURB_WIDTH))
                .text_center()
                .line_height(px(crate::primitives::tokens::line_height::PROSE_BODY))
                .text_color(c.p.text_secondary)
                .child(INCOGNITO_BLURB),
        )
        .into_any_element()
}

pub fn new_tab_page(c: &Chrome, page: Rect, tab: &Tab, panel: Option<&CommandPanel>) -> AnyElement {
    crate::chrome_slots::compose(
        crate::chrome_slots::SlotId::NewTabRoot,
        c.window.id.as_str(),
        Some(tab.id.as_str()),
        || {
            if crate::window::page_overlays::shows_empty_card(c.state, tab) {
                div().size_full().into_any_element()
            } else {
                stock_new_tab_page(c, page, tab, panel)
            }
        },
    )
}

fn stock_new_tab_page(
    c: &Chrome,
    page: Rect,
    tab: &Tab,
    panel: Option<&CommandPanel>,
) -> AnyElement {
    let incognito = c.window.kind == WindowKind::Incognito;
    let hero = panel.filter(|p| p.is_hero() && p.hero_tab.as_ref() == Some(&tab.id));
    let geometry = hero_geometry(c, page, hero.is_some_and(CommandPanel::list_shown));
    let bar = geometry.bar;
    let local = Rect::new(bar.x - page.x, bar.y - page.y, bar.w, bar.h);
    let rocks = rock_bar_top(c, page).is_some();
    let headed = incognito && !rocks;
    let show_heading = headed && local.y >= HEADING_ICON_HEIGHT;
    let mark_room = if headed {
        local.y - HEADING_HEIGHT - HEADING_GAP_ABOVE_MARK
    } else {
        local.y
    };
    div()
        .id("new-tab-page")
        .debug_selector(|| "new-tab-page".into())
        .absolute()
        .left(px(page.x))
        .top(px(page.y))
        .w(px(page.w))
        .h(px(page.h))
        .children(background::layer(c, tab, page))
        .child(crate::onboarding::tour::probe(
            c.window.id.clone(),
            crate::onboarding::tour::Anchor::Page,
        ))
        .when_some(power_up(c, tab, page, local), |this, layer| {
            this.child(layer)
        })
        .when(show_heading, |this| this.child(incognito_heading(c, local)))
        .when(mark_room > 0.0, |this| {
            this.child(
                div()
                    .absolute()
                    .w_full()
                    .h(px(2.0 * local.y))
                    .when(mark_room < MARK_ABOVE_BAR, |this| {
                        this.scale(mark_room / MARK_ABOVE_BAR)
                    })
                    .child(if rocks {
                        eyes(c, tab, geometry.mark, page)
                    } else {
                        mark(tab, geometry.mark, page)
                    }),
            )
        })
        .child(crate::omnibox::view::hero_bar(c, local, hero.is_some()))
        .child(extras::NtpExtrasLayer::new(
            c,
            page,
            if incognito {
                div().into_any_element()
            } else {
                personalize::PersonalizeCorner::new(c, page.w).into_any_element()
            },
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_and_mark_follow_the_legacy_new_tab_layout() {
        let page = Rect::new(190.0, 50.0, 1315.0, 895.0);
        let geometry = geometry(page);
        assert_eq!(geometry.bar.w, 652.0);
        assert_eq!(geometry.bar.h, 112.0);
        assert_eq!(geometry.bar.x, 190.0 + 331.5 + 1.0);
        assert_eq!(geometry.bar.y, 50.0 + 327.5 + 1.0);
        assert_eq!(geometry.mark.w, MARK_SIZE);
        assert!((geometry.mark.h - MARK_ABOVE_BAR).abs() < 1e-4);
        assert!((geometry.mark.bottom() - geometry.bar.y).abs() < 1e-4);
        assert_eq!(
            geometry.mark.x + MARK_SIZE / 2.0,
            190.0 + 1315.0 / 2.0 + 1.0
        );
    }

    #[test]
    fn only_a_tab_opened_just_now_plays_the_intro() {
        assert!(opened_just_now(10_000, 10_000));
        assert!(opened_just_now(10_000, 11_999));
        assert!(!opened_just_now(10_000, 12_000));
        assert!(!opened_just_now(10_000, 9_000));
        let restored = TabId::new("ntp-restored-or-swiped-to");
        assert!(intro_seconds(&restored, false) >= f64::from(power_up::PAGE_SECONDS));
        assert!(intro_seconds(&restored, true) >= intro_length(INTRO_SPRING.snapshot()));
        let opened = TabId::new("ntp-opened-now");
        assert!(intro_seconds(&opened, true) < intro_length(INTRO_SPRING.snapshot()));
        assert!(intro_seconds(&opened, false) < intro_length(INTRO_SPRING.snapshot()));
    }

    #[test]
    fn narrow_pages_keep_room_beside_the_bar() {
        assert_eq!(bar_width(600.0), 572.0);
        assert_eq!(bar_width(700.0), 616.0);
        assert_eq!(bar_width(1800.0), 774.0);
    }

    #[test]
    fn the_mark_is_the_logo_and_fits_above_the_bar() {
        assert_eq!(mark_image().format(), ImageFormat::Png);
        assert!(mark_image().bytes().starts_with(b"\x89PNG"));
        const { assert!(LOGO_SIZE < MARK_ABOVE_BAR && LOGO_SIZE < MARK_SIZE) };
    }

    #[test]
    fn the_mark_rises_and_settles() {
        let spring = INTRO_SPRING.snapshot();
        assert_eq!(intro_offset(spring, 0.0), INTRO_RISE);
        assert!(intro_offset(spring, 0.3) < INTRO_RISE);
        assert!(intro_offset(spring, intro_length(spring)).abs() < 0.5);
    }

    #[test]
    fn the_mark_stops_asking_for_frames_as_soon_as_it_is_at_rest_at_every_motion_scale() {
        const INVISIBLE: f32 = 0.01;
        for response in [0.5, 1.0, 1.5, 2.0] {
            for damping in [0.75, 1.0, 1.25, 1.5] {
                let spring = Spring::new(
                    INTRO_SPRING.response * response,
                    (INTRO_SPRING.damping_ratio * damping).max(INTRO_SPRING.damping_ratio),
                )
                .snapshot();
                let farthest = |from: f64| {
                    (0..4_000)
                        .map(|step| from + f64::from(step) / 1_000.0)
                        .map(|seconds| intro_offset(spring, seconds).abs())
                        .fold(0.0_f32, f32::max)
                };
                let length = intro_length(spring);
                assert!(
                    farthest(length) < INVISIBLE,
                    "response x{response}, damping x{damping}: the mark still moves {} pt after its last frame at {length} s",
                    farthest(length)
                );
                assert!(
                    farthest(length * 0.7) > INVISIBLE,
                    "response x{response}, damping x{damping}: the window redraws a mark at rest until {length} s"
                );
            }
        }
    }

    #[test]
    fn intro_starts_cache_is_bounded() {
        INTRO_STARTS.with(|starts| starts.borrow_mut().clear());
        for i in 0..(MAX_INTRO_STARTS + 64) {
            let id = TabId::from(format!("ntp-tab-{i}"));
            let _ = intro_seconds(&id, i % 2 == 0);
        }
        INTRO_STARTS.with(|starts| {
            assert!(starts.borrow().len() <= MAX_INTRO_STARTS);
        });
    }
}
