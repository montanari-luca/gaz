use std::sync::Arc;

use ardia_state::model::TabLayout;
use ardia_state::settings::InterfaceStyle;
use ardia_state::splits::SplitSide;
use ardia_state::{Action, ProfilePatch};
use ardia_theme::RgbaColor;
use ardia_theme::new_tab_background::{ALL, Tone, Veil};
use gpui::{Bounds, Hsla, Pixels, TestAppContext, WindowAppearance};

use super::stationary_dock::peek_out;
use super::support::{Browser, SteppedClock};
use crate::look::{DisplayOptions, Look};
use crate::primitives::theme_bridge::theme_color;

const SHOWN: &str = "new-tab-background";
const CARD: &str = "content-card";
const GROUND: &str = "new-tab-ground";

fn open(cx: &mut TestAppContext, background: &str) -> Browser {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://news.example/story");
    browser.keys(cx, "cmd-t");
    choose(&browser, cx, background);
    browser
}

fn choose(browser: &Browser, cx: &mut TestAppContext, background: &str) {
    browser.act(
        cx,
        Action::UpdateProfile {
            profile: browser.profile(),
            patch: ProfilePatch {
                new_tab_background: Some(Some(background.to_owned())),
                ..ProfilePatch::default()
            },
        },
    );
    browser.redraw(cx);
}

fn window_bounds(browser: &Browser, cx: &mut TestAppContext) -> Bounds<Pixels> {
    let size = browser.update(cx, |_, window, _| window.viewport_size());
    Bounds::new(gpui::Point::default(), size)
}

fn ask_for(cx: &mut TestAppContext, increase_contrast: bool, reduce_transparency: bool) {
    cx.update(|cx| {
        DisplayOptions {
            increase_contrast,
            reduce_transparency,
        }
        .apply(cx)
    });
}

fn picture(browser: &Browser, cx: &mut TestAppContext) -> Option<&'static str> {
    browser.view(cx, |view| view.look.picture().map(|picture| picture.id))
}

#[gpui::test]
fn the_picture_stops_at_the_page_and_only_tints_the_rest_of_the_window(cx: &mut TestAppContext) {
    for layout in [TabLayout::Sidebar, TabLayout::Top] {
        let browser = open(cx, "polar-night");
        browser.set_tab_layout(cx, layout);
        browser.redraw(cx);
        let whole = window_bounds(&browser, cx);
        let card = browser.drawn(cx, CARD);
        assert_eq!(browser.bounds(cx, SHOWN), Some(card), "{layout:?}");
        assert_eq!(browser.bounds(cx, GROUND), Some(whole), "{layout:?}");
        let (wide, tall) = (
            whole.size.width - card.size.width,
            whole.size.height - card.size.height,
        );
        let beside = match layout {
            TabLayout::Sidebar => wide,
            TabLayout::Top => tall,
        };
        assert!(beside > gpui::px(30.0), "{layout:?} keeps its own surface");
        let page = browser.drawn(cx, "new-tab-page");

        let blank = browser.active();
        browser.new_tab(cx, "https://news.example/other");
        browser.settle_rows(cx);
        assert_eq!(picture(&browser, cx), None, "a page has the plain window");
        assert_eq!(browser.bounds(cx, GROUND), None);

        browser.activate_tab(cx, &blank);
        browser.redraw(cx);
        assert_eq!(browser.bounds(cx, SHOWN), Some(card));
        assert_eq!(
            browser.drawn(cx, "new-tab-page"),
            page,
            "the page keeps its place"
        );
        browser.remove_window(cx);
    }
}

#[gpui::test]
fn a_split_keeps_the_background_inside_its_pane(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = open(cx, "polar-night");
    browser.act(
        cx,
        Action::OpenSplitPane {
            window: browser.window.clone(),
            side: SplitSide::Right,
            url: None,
        },
    );
    browser.settle_split_motion(cx);
    assert_eq!(picture(&browser, cx), None);
    assert_eq!(browser.bounds(cx, GROUND), None);
    let whole = window_bounds(&browser, cx);
    let shown = browser.drawn(cx, SHOWN);
    assert!(shown.size.width < whole.size.width * 0.6, "{shown:?}");
}

#[gpui::test]
fn a_reader_who_asked_for_solid_surfaces_keeps_the_solid_window(cx: &mut TestAppContext) {
    let browser = open(cx, "polar-night");
    for (increase_contrast, reduce_transparency) in [(true, false), (false, true)] {
        ask_for(cx, increase_contrast, reduce_transparency);
        browser.redraw(cx);
        assert_eq!(picture(&browser, cx), None);
        assert_eq!(browser.bounds(cx, GROUND), None);
        assert_eq!(
            browser.bounds(cx, SHOWN),
            browser.bounds(cx, "new-tab-page"),
            "the background stays on the page"
        );
    }
    ask_for(cx, false, false);
    browser.redraw(cx);
    assert_eq!(picture(&browser, cx), Some("polar-night"));
}

#[gpui::test]
fn a_hidden_sidebar_still_peeks_over_the_background(cx: &mut TestAppContext) {
    let browser = open(cx, "orchard");
    peek_out(&browser, cx);
    assert_eq!(picture(&browser, cx), Some("orchard"));
    assert_eq!(
        browser.bounds(cx, SHOWN),
        browser.bounds(cx, CARD),
        "the picture reaches under the floating sidebar"
    );
}

fn contrast(ink: Hsla, ground: RgbaColor) -> f32 {
    theme_color(ink).over(ground).contrast_ratio(ground)
}

fn panel(veils: &[Veil], look: &Look) -> Vec<RgbaColor> {
    let tint = theme_color(look.p.ntp_bar).opaque();
    colors(veils, |veil| veil.frost(Tone::of(look.dark), tint))
}

fn sidebar_ground(veils: &[Veil], look: &Look) -> Vec<RgbaColor> {
    let tint = look.theme.window_tint.map(RgbaColor::opaque);
    colors(veils, |veil| veil.ground(Tone::of(look.ink().dark), tint))
}

fn colors(veils: &[Veil], pixels: impl Fn(&Veil) -> Vec<u8>) -> Vec<RgbaColor> {
    veils
        .iter()
        .flat_map(pixels)
        .collect::<Vec<u8>>()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[b, g, r, _]| RgbaColor::rgb8(*r, *g, *b))
        .collect()
}

#[gpui::test]
fn the_search_bar_and_the_sidebar_stay_readable_over_every_background(cx: &mut TestAppContext) {
    let browser = open(cx, "polar-night");
    for background in &ALL {
        let veils = [0.0, 61.0].map(|seconds| background.veil(1.6, seconds));
        choose(&browser, cx, background.id);
        for (style, appearance, system) in [
            ("classic", "dark", WindowAppearance::Dark),
            ("classic", "light", WindowAppearance::Light),
            ("glass", "dark", WindowAppearance::Dark),
            ("glass", "light", WindowAppearance::Light),
        ] {
            let mut state = (*browser.state()).clone();
            let settings = Arc::make_mut(&mut state.settings);
            settings.interface_style = match style {
                "glass" => InterfaceStyle::Glass,
                _ => InterfaceStyle::Classic,
            };
            let look = Look::new(&state, browser.window.as_str(), system);
            assert_eq!(look.picture().map(|shown| shown.id), Some(background.id));
            assert_eq!(look.dark, appearance == "dark");
            assert_eq!(
                look.ink().dark,
                look.theme.sidebar_ink().dark(),
                "the sidebar stays as light or dark as the theme makes it"
            );
            assert_eq!(look.on_picture().dark, background.chrome.dark());
            let (p, ink) = (&look.p, &look.ink().p);
            let bar = [
                ("text", p.text, 4.5),
                ("typed text", p.command_text, 4.5),
                ("quiet text", p.text_secondary, 4.5),
                ("placeholder", p.command_placeholder, 4.5),
                ("supporting text", p.panel_text.supporting, 4.5),
                ("link", p.bar_link, 4.5),
                ("icon", p.icon, 3.0),
            ];
            let sidebar = [
                ("tab", ink.text_tab, 4.5),
                ("quiet tab text", ink.text_secondary, 4.5),
                ("sidebar icon", ink.icon, 3.0),
            ];
            let open_tab = [("open tab", ink.text_selected, 4.5)];
            let picked = [
                ("picked text", p.text, 4.5),
                ("picked quiet text", p.text_secondary, 4.5),
            ];
            let over = |fill: Hsla, grounds: Vec<RgbaColor>| {
                let fill = theme_color(fill);
                grounds
                    .into_iter()
                    .map(move |ground| fill.over(ground))
                    .collect()
            };
            for (inks, grounds) in [
                (&bar[..], panel(&veils, &look)),
                (&picked[..], over(p.row_selected, panel(&veils, &look))),
                (&picked[..], over(p.command_hover, panel(&veils, &look))),
                (&sidebar[..], sidebar_ground(&veils, &look)),
                (
                    &open_tab[..],
                    over(ink.tab_selected, sidebar_ground(&veils, &look)),
                ),
            ] {
                for (name, ink, least) in inks {
                    let worst = grounds
                        .iter()
                        .map(|ground| contrast(*ink, *ground))
                        .fold(f32::INFINITY, f32::min);
                    assert!(
                        worst >= *least,
                        "{name} on {} in {appearance} {style}: {worst:.2}",
                        background.id
                    );
                }
            }
        }
    }
}
