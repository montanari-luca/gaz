use ardia_state::TabId;
use ardia_state::model::Orientation;
use ardia_state::settings::SettingsPatch;
use gpui::{Hsla, TestAppContext};

use super::support::{Browser, SteppedClock, tab_selector};

fn split(browser: &Browser, cx: &mut TestAppContext, orientation: Orientation) -> [TabId; 2] {
    let first = browser.new_tab(cx, "https://first.example/");
    let second = browser.new_tab(cx, "https://second.example/");
    browser.split_tabs(cx, vec![first.clone(), second.clone()], orientation);
    browser.settle_split_motion(cx);
    [first, second]
}

#[derive(Debug, PartialEq)]
struct Surface {
    fill: Hsla,
    edge: Hsla,
    edge_dots: f32,
}

fn surface(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> Surface {
    let card = browser.drawn(cx, tab_selector("pane-card", tab));
    let edge = browser.drawn(cx, tab_selector("pane-edge", tab));
    let (quads, device) = browser.update(cx, |_, window, _| {
        (window.painted_quads(), window.scale_factor())
    });
    let painted = |bounds: gpui::Bounds<gpui::Pixels>, edged: bool| {
        let bounds = bounds.scale(device);
        quads
            .iter()
            .find(|quad| {
                (quad.border_widths.left.0 > 0.0) == edged
                    && (quad.bounds.origin.x.0 - bounds.origin.x.0).abs() < 0.6
                    && (quad.bounds.origin.y.0 - bounds.origin.y.0).abs() < 0.6
                    && (quad.bounds.size.width.0 - bounds.size.width.0).abs() < 0.6
                    && (quad.bounds.size.height.0 - bounds.size.height.0).abs() < 0.6
            })
            .unwrap_or_else(|| panic!("nothing painted at {bounds:?}, edged {edged}"))
            .clone()
    };
    let border = painted(edge, true);
    Surface {
        fill: painted(card, false)
            .background
            .as_solid()
            .expect("a pane has one solid fill"),
        edge: border.border_color,
        edge_dots: border.border_widths.left.0,
    }
}

#[gpui::test]
fn every_pane_shares_one_fill_and_one_hairline_whichever_has_focus(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    for appearance in ["dark", "light"] {
        for orientation in [Orientation::Horizontal, Orientation::Vertical] {
            browser.patch(cx, SettingsPatch::new().set("appearance", appearance));
            let tabs = split(&browser, cx, orientation);
            let palette = browser.view(cx, |view| view.look().p);
            for focused in &tabs {
                browser.activate_tab(cx, focused);
                browser.redraw(cx);
                for tab in &tabs {
                    assert_eq!(
                        surface(&browser, cx, tab),
                        Surface {
                            fill: palette.pane,
                            edge: palette.pane_edge,
                            edge_dots: 1.0,
                        },
                        "{appearance} {orientation:?}"
                    );
                }
            }
        }
    }
}

#[gpui::test]
fn a_single_page_and_a_split_without_a_frame_have_no_pane_edge(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let alone = browser.new_tab(cx, "https://alone.example/");
    browser.redraw(cx);
    assert!(
        browser
            .bounds(cx, tab_selector("pane-edge", &alone))
            .is_none()
    );
    let tabs = split(&browser, cx, Orientation::Horizontal);
    browser.patch(cx, SettingsPatch::new().set("pageFrame", 0));
    browser.redraw(cx);
    for tab in &tabs {
        assert!(browser.bounds(cx, tab_selector("pane-edge", tab)).is_none());
    }
    assert!(browser.bounds(cx, "split-separator-0").is_some());
}
