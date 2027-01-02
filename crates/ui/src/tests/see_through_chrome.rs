use gpui::{Bounds, ScaledPixels, TestAppContext, VisualEffectBlending, VisualEffectMaterial};
use state::settings::SettingsPatch;

use super::stationary_dock::peek_out;
use super::support::{Browser, InWindow, MacGlass, SteppedClock, settle};
use crate::look::DisplayOptions;
use crate::primitives::controls::{COMMAND_BAR_FROST_DARK, COMMAND_BAR_FROST_LIGHT};
use crate::primitives::effect_layers::{DARK_TINT_OVER_BLUR, LIGHT_TINT_OVER_BLUR};
use crate::primitives::glass::GlassRole;

fn reduce_transparency(cx: &mut TestAppContext, reduce: bool) {
    cx.update(|cx| {
        DisplayOptions {
            increase_contrast: false,
            reduce_transparency: reduce,
        }
        .apply(cx)
    });
}

fn open_bar(cx: &mut TestAppContext, blurs: bool, style: &str, dark: bool) -> Browser {
    let browser = Browser::open(cx);
    if blurs {
        browser.visual(cx).composite_mac_glass(true);
        crate::look::note_liquid_glass_available(true);
    }
    browser.new_tab(cx, "https://news.example/story");
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("interfaceStyle", style)
            .set("appearance", if dark { "dark" } else { "light" }),
    );
    browser.keys(cx, "cmd-l");
    settle(&browser, cx);
    browser
}

#[derive(Debug, PartialEq)]
struct BarSurface {
    frost: Option<f32>,
    glass: Option<f32>,
}

fn bar_surface(browser: &Browser, cx: &mut TestAppContext) -> BarSurface {
    surface_of(browser, cx, "command-panel")
}

fn surface_of(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) -> BarSurface {
    let bar = browser.drawn(cx, selector);
    cx.in_window(browser.handle.into(), |_, window, _| {
        let bar = bar.scale(window.scale_factor());
        let covers = |bounds: Bounds<ScaledPixels>| {
            (bounds.size.width - bar.size.width).0.abs() <= 4.0
                && (bounds.size.height - bar.size.height).0.abs() <= 4.0
                && bounds.intersects(&bar)
        };
        let scene = window.rendered_scene();
        BarSurface {
            frost: scene
                .visual_effect_regions
                .iter()
                .find(|region| covers(region.bounds))
                .map(|region| {
                    assert_eq!(region.material, VisualEffectMaterial::HudWindow);
                    assert_eq!(region.blending, VisualEffectBlending::WithinWindow);
                    region.layers.as_ref().unwrap().tint.unwrap().a
                }),
            glass: scene
                .liquid_glass_regions
                .iter()
                .find(|region| covers(region.bounds))
                .map(|region| region.tint.unwrap().a),
        }
    })
}

fn close(a: Option<f32>, b: f32) -> bool {
    a.is_some_and(|a| (a - b).abs() < 0.01)
}

#[gpui::test]
fn the_command_bar_lets_the_page_show_through_in_both_interface_styles(cx: &mut TestAppContext) {
    for (dark, frost) in [
        (true, COMMAND_BAR_FROST_DARK),
        (false, COMMAND_BAR_FROST_LIGHT),
    ] {
        let browser = open_bar(cx, true, "classic", dark);
        let shown = bar_surface(&browser, cx);
        assert!(
            close(shown.frost, frost) && shown.glass.is_none(),
            "classic, dark {dark}: {shown:?}"
        );
        let browser = open_bar(cx, true, "glass", dark);
        let shown = bar_surface(&browser, cx);
        assert!(
            close(shown.glass, GlassRole::CommandBar.opacity(dark)) && shown.frost.is_none(),
            "glass, dark {dark}: {shown:?}"
        );
    }
}

#[gpui::test]
fn the_command_bar_is_solid_without_blur_or_with_reduce_transparency(cx: &mut TestAppContext) {
    let solid = BarSurface {
        frost: None,
        glass: None,
    };
    let browser = open_bar(cx, false, "classic", true);
    assert_eq!(bar_surface(&browser, cx), solid, "a window that can't blur");
    reduce_transparency(cx, true);
    for style in ["classic", "glass"] {
        let browser = open_bar(cx, true, style, true);
        assert_eq!(bar_surface(&browser, cx), solid, "{style}");
    }
    reduce_transparency(cx, false);
}

#[gpui::test]
fn the_window_is_see_through_only_where_it_can_blur_what_is_behind_it(cx: &mut TestAppContext) {
    let ground = |browser: &Browser, cx: &mut TestAppContext| {
        browser.view(cx, |view| {
            (view.look().treatment.clone(), view.look().ground.clone())
        })
    };
    let browser = open_bar(cx, false, "glass", true);
    let (treatment, shown) = ground(&browser, cx);
    assert_eq!(shown, treatment, "Linux and Windows keep their look");
    let browser = open_bar(cx, true, "classic", true);
    let (treatment, shown) = ground(&browser, cx);
    assert_eq!(shown, treatment.see_through());
    reduce_transparency(cx, true);
    browser.redraw(cx);
    assert_eq!(ground(&browser, cx), (treatment.clone(), treatment.solid()));
    reduce_transparency(cx, false);
    browser.redraw(cx);
    assert_eq!(ground(&browser, cx).1, treatment.see_through());
}

#[gpui::test]
fn the_floating_sidebar_frosts_the_page_under_it_and_is_solid_with_reduce_transparency(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    for (style, reduce) in [
        ("glass", false),
        ("classic", false),
        ("glass", true),
        ("classic", true),
    ] {
        reduce_transparency(cx, reduce);
        let browser = Browser::open(cx);
        browser.visual(cx).composite_mac_glass(true);
        crate::look::note_liquid_glass_available(true);
        browser.new_tab(cx, "https://news.example/story");
        browser.patch(cx, SettingsPatch::new().set("interfaceStyle", style));
        peek_out(&browser, cx);
        let panel = browser.drawn(cx, "peek-sidebar");
        cx.in_window(browser.handle.into(), |_, window, _| {
            let panel = panel.scale(window.scale_factor());
            let scene = window.rendered_scene();
            let region = scene
                .visual_effect_regions
                .iter()
                .find(|region| {
                    (region.bounds.size.width - panel.size.width).0.abs() <= 1.0
                        && (region.bounds.size.height - panel.size.height).0.abs() <= 1.0
                })
                .expect("the floating sidebar's material");
            let tint = region.layers.as_ref().unwrap().tint.unwrap().a;
            if reduce {
                assert_eq!(region.blending, VisualEffectBlending::BehindWindow);
            } else {
                assert_eq!(region.blending, VisualEffectBlending::WithinWindow);
                assert_eq!(region.state, gpui::VisualEffectState::Active);
                assert!(
                    (GlassRole::FLOATING_SIDEBAR_TINT..1.0).contains(&tint),
                    "{style} {tint}"
                );
            }
        });
    }
    reduce_transparency(cx, false);
}

fn largest_glass(browser: &Browser, cx: &mut TestAppContext) -> Option<f32> {
    cx.in_window(browser.handle.into(), |_, window, _| {
        window
            .rendered_scene()
            .liquid_glass_regions
            .iter()
            .max_by(|a, b| {
                let area = |region: &gpui::LiquidGlassRegion| {
                    region.bounds.size.width.0 * region.bounds.size.height.0
                };
                area(a).total_cmp(&area(b))
            })
            .map(|region| region.tint.unwrap().a)
    })
}

#[gpui::test]
fn floating_panels_let_the_page_show_through_as_the_command_bar_does(cx: &mut TestAppContext) {
    for dark in [true, false] {
        for (name, keys) in [
            ("command bar", "cmd-l"),
            ("find bar", "cmd-f"),
            ("tab search", "cmd-shift-a"),
            ("downloads", "alt-cmd-l"),
        ] {
            let browser = open_bar(cx, true, "glass", dark);
            browser.keys(cx, "escape");
            settle(&browser, cx);
            browser.keys(cx, keys);
            settle(&browser, cx);
            let shown = largest_glass(&browser, cx);
            assert!(
                close(shown, GlassRole::CommandBar.opacity(dark)),
                "{name}, dark {dark}: {shown:?}"
            );
        }
    }
}

#[gpui::test]
fn floating_panels_have_no_glass_with_reduce_transparency_or_the_classic_style(
    cx: &mut TestAppContext,
) {
    for (style, reduce) in [("glass", true), ("classic", false), ("classic", true)] {
        reduce_transparency(cx, reduce);
        for keys in ["cmd-f", "cmd-shift-a", "alt-cmd-l"] {
            let browser = open_bar(cx, true, style, true);
            browser.keys(cx, "escape");
            settle(&browser, cx);
            browser.keys(cx, keys);
            settle(&browser, cx);
            assert_eq!(
                largest_glass(&browser, cx),
                None,
                "{style}, reduce {reduce}, {keys}"
            );
        }
    }
    reduce_transparency(cx, false);
}

fn largest_frost(
    browser: &Browser,
    cx: &mut TestAppContext,
) -> Option<(VisualEffectMaterial, f32)> {
    cx.in_window(browser.handle.into(), |_, window, _| {
        window
            .rendered_scene()
            .visual_effect_regions
            .iter()
            .filter(|region| region.blending == VisualEffectBlending::WithinWindow)
            .max_by(|a, b| {
                let area = |region: &gpui::VisualEffectRegion| {
                    region.bounds.size.width.0 * region.bounds.size.height.0
                };
                area(a).total_cmp(&area(b))
            })
            .map(|region| {
                (
                    region.material,
                    region.layers.as_ref().unwrap().tint.unwrap().a,
                )
            })
    })
}

#[gpui::test]
fn classic_panels_let_the_page_show_through_as_the_window_does_the_desktop(
    cx: &mut TestAppContext,
) {
    for dark in [true, false] {
        for (name, keys) in [
            ("find bar", "cmd-f"),
            ("tab search", "cmd-shift-a"),
            ("downloads", "alt-cmd-l"),
        ] {
            let browser = open_bar(cx, true, "classic", dark);
            browser.keys(cx, "escape");
            settle(&browser, cx);
            browser.keys(cx, keys);
            settle(&browser, cx);
            let panel = browser.view(cx, |view| view.look().panel_treatment());
            assert!(panel.see_through);
            let (material, tint) = largest_frost(&browser, cx).expect(name);
            assert_eq!(
                material,
                VisualEffectMaterial::Raw(crate::sidebar::peek_backdrop::LIGHT_BACKDROP_MATERIAL),
                "{name}, dark {dark}: the material that lets the page through"
            );
            assert!(
                close(Some(tint), panel.base_tint.a),
                "{name}, dark {dark}: {tint}"
            );
        }
    }
}

#[gpui::test]
fn the_extension_side_panel_shows_the_window_through_in_both_interface_styles(
    cx: &mut TestAppContext,
) {
    for style in ["glass", "classic"] {
        let browser = open_bar(cx, true, style, true);
        browser.keys(cx, "escape");
        browser.host.set_side_panel(
            browser.window.clone(),
            Some(crate::popovers::side_panel::SidePanelView {
                extension_id: "a".into(),
                title: "Alpha".into(),
                icon: None,
                view: None,
                opened: 0,
            }),
        );
        settle(&browser, cx);
        let panel = browser.drawn(cx, "extension-side-panel");
        let shows = cx.in_window(browser.handle.into(), |_, window, _| {
            let panel = panel.scale(window.scale_factor());
            let scene = window.rendered_scene();
            let covers = |bounds: Bounds<ScaledPixels>| {
                (bounds.size.width - panel.size.width).0.abs() <= 4.0 && bounds.intersects(&panel)
            };
            (
                scene
                    .liquid_glass_regions
                    .iter()
                    .any(|region| covers(region.bounds)),
                scene
                    .visual_effect_regions
                    .iter()
                    .any(|region| covers(region.bounds)),
            )
        });
        assert_eq!(shows, (style == "glass", style == "classic"), "{style}");
    }
}

#[gpui::test]
fn the_new_tab_search_box_is_glass_before_and_after_it_opens(cx: &mut TestAppContext) {
    for dark in [true, false] {
        let browser = open_bar(cx, true, "glass", dark);
        browser.keys(cx, "escape");
        browser.keys(cx, "cmd-t");
        settle(&browser, cx);
        let glass = BarSurface {
            frost: None,
            glass: Some(GlassRole::CommandBar.opacity(dark)),
        };
        assert_eq!(bar_surface(&browser, cx), glass, "open, dark {dark}");
        browser.open_peek(cx, "https://over-the-new-tab.test/", None);
        settle(&browser, cx);
        assert!(!browser.view(cx, |view| view.panel.is_hero()));
        assert_eq!(
            surface_of(&browser, cx, "ntp-bar"),
            glass,
            "at rest, dark {dark}"
        );
    }
}

#[derive(Debug, PartialEq)]
struct SettingsGround {
    blurs_the_desktop: bool,
    card: f32,
    navigation: f32,
}

fn settings_ground(cx: &mut TestAppContext, blurs: bool, style: &str) -> SettingsGround {
    use crate::UiHost;
    use crate::mock::MockUiHost;
    cx.update(crate::bind_global_keybindings);
    let host = MockUiHost::fresh();
    host.open_window(
        state::windows::WindowKind::Main,
        Some("https://news.example/story"),
    )
    .expect("a main window");
    host.dispatch(state::Action::UpdateSettings {
        patch: SettingsPatch::new().set("interfaceStyle", style),
        from_sync: false,
    });
    let handle = super::support::settings_window(cx, host);
    let mut visual = gpui::VisualTestContext::from_window(handle.into(), cx);
    if blurs {
        crate::look::note_liquid_glass_available(true);
        visual.composite_mac_glass(true);
    }
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    let card = visual.debug_bounds("settings-card").expect("the pane");
    let fill_under = |quads: &[gpui::Quad], at: gpui::Point<ScaledPixels>, width: f32| {
        quads
            .iter()
            .filter(|quad| {
                quad.bounds.contains(&at) && (quad.bounds.size.width.0 - width).abs() <= 2.0
            })
            .find_map(|quad| quad.background.as_solid())
            .map_or(0.0, |fill| fill.a)
    };
    let (quads, scale) = visual.update(|window, _| (window.painted_quads(), window.scale_factor()));
    let card = card.scale(scale);
    let card_fill = fill_under(
        &quads,
        gpui::point(
            card.right() - ScaledPixels(4.0),
            card.bottom() - ScaledPixels(4.0),
        ),
        card.size.width.0,
    );
    let navigation = fill_under(
        &quads,
        gpui::point(ScaledPixels(2.0), card.bottom() - ScaledPixels(4.0)),
        crate::settings::NAV_WIDTH * scale,
    );
    let blurs_the_desktop = handle
        .read_with(cx, |view, _| {
            view.backdrop.shown().is_some_and(|spec| spec.see_through)
        })
        .expect("settings are open");
    SettingsGround {
        blurs_the_desktop,
        card: card_fill,
        navigation,
    }
}

#[gpui::test]
fn settings_show_the_desktop_in_both_interface_styles_unless_transparency_is_reduced(
    cx: &mut TestAppContext,
) {
    let solid = SettingsGround {
        blurs_the_desktop: false,
        card: 1.0,
        navigation: 1.0,
    };
    for style in ["glass", "classic"] {
        let shown = settings_ground(cx, true, style);
        assert!(shown.blurs_the_desktop, "{style}: {shown:?}");
        for wash in [shown.card, shown.navigation] {
            assert!((0.4..0.8).contains(&wash), "{style}: {shown:?}");
        }
    }
    reduce_transparency(cx, true);
    for style in ["glass", "classic"] {
        assert_eq!(settings_ground(cx, true, style), solid, "{style} reduced");
    }
    reduce_transparency(cx, false);
}

#[gpui::test]
fn settings_stay_solid_where_the_window_cannot_blur(cx: &mut TestAppContext) {
    for style in ["glass", "classic"] {
        assert_eq!(
            settings_ground(cx, false, style),
            SettingsGround {
                blurs_the_desktop: false,
                card: 1.0,
                navigation: 1.0,
            },
            "{style}"
        );
    }
}

fn open_on_windows(cx: &mut TestAppContext, dark: bool) -> Browser {
    let browser = open_bar(cx, false, "classic", dark);
    browser.visual(cx).blur_only_behind_the_window();
    browser.redraw(cx);
    settle(&browser, cx);
    browser
}

#[derive(Debug)]
struct Painted {
    asks_to_blur: bool,
    solid: bool,
    weakest: f32,
    images: usize,
}

fn painted_over(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) -> Painted {
    let panel = browser.drawn(cx, selector);
    cx.in_window(browser.handle.into(), |_, window, _| {
        let panel = panel.scale(window.scale_factor());
        let covers = |bounds: Bounds<ScaledPixels>| {
            (bounds.size.width - panel.size.width).0.abs() <= 4.0
                && (bounds.size.height - panel.size.height).0.abs() <= 4.0
                && bounds.intersects(&panel)
        };
        let scene = window.rendered_scene().flatten_groups();
        let region = scene
            .visual_effect_regions
            .iter()
            .find(|region| covers(region.bounds));
        let above = region.map_or(0, |region| region.order);
        let fills: Vec<f32> = scene
            .quads
            .iter()
            .filter(|quad| quad.order >= above && covers(quad.bounds))
            .filter_map(|quad| quad.background.as_solid())
            .map(|fill| fill.a)
            .filter(|alpha| *alpha > 0.0)
            .collect();
        Painted {
            asks_to_blur: region.is_some(),
            solid: fills.iter().any(|alpha| *alpha > 0.99),
            weakest: fills.iter().copied().fold(1.0, f32::min),
            images: scene
                .polychrome_sprites
                .iter()
                .filter(|sprite| sprite.order >= above && covers(sprite.bounds))
                .count(),
        }
    })
}

#[gpui::test]
fn windows_paints_the_command_bar_see_through_over_its_blur(cx: &mut TestAppContext) {
    for (dark, frost) in [(true, DARK_TINT_OVER_BLUR), (false, LIGHT_TINT_OVER_BLUR)] {
        let browser = open_on_windows(cx, dark);
        let shown = painted_over(&browser, cx, "command-panel");
        assert!(
            shown.asks_to_blur && !shown.solid && close(Some(shown.weakest), frost),
            "dark {dark}: {shown:?}"
        );
    }
}

#[gpui::test]
fn windows_paints_its_floating_panels_see_through(cx: &mut TestAppContext) {
    for dark in [true, false] {
        for (name, keys) in [
            ("find bar", "cmd-f"),
            ("tab search", "cmd-shift-a"),
            ("downloads", "alt-cmd-l"),
        ] {
            let browser = open_on_windows(cx, dark);
            browser.keys(cx, "escape");
            settle(&browser, cx);
            browser.keys(cx, keys);
            settle(&browser, cx);
            let panel = browser.view(cx, |view| view.look().panel_treatment());
            assert!(panel.see_through, "{name}, dark {dark}");
            let (_, tint) = largest_frost(&browser, cx).expect(name);
            assert!(
                close(Some(tint), panel.base_tint.a),
                "{name}, dark {dark}: {tint}"
            );
            cx.in_window(browser.handle.into(), |_, window, _| {
                let scene = window.rendered_scene().flatten_groups();
                assert!(
                    scene
                        .quads
                        .iter()
                        .any(|quad| quad.background.is_panel_blur()),
                    "{name}, dark {dark}: nothing blurs what the panel covers"
                );
                let region = scene
                    .visual_effect_regions
                    .iter()
                    .max_by(|a, b| {
                        let area = |region: &gpui::VisualEffectRegion| {
                            region.bounds.size.width.0 * region.bounds.size.height.0
                        };
                        area(a).total_cmp(&area(b))
                    })
                    .expect(name);
                let same = |bounds: Bounds<ScaledPixels>| {
                    (bounds.size.width - region.bounds.size.width).0.abs() <= 1.0
                        && (bounds.size.height - region.bounds.size.height).0.abs() <= 1.0
                        && bounds.intersects(&region.bounds)
                };
                let colours = scene
                    .quads
                    .iter()
                    .filter(|quad| quad.order >= region.order && same(quad.bounds))
                    .filter_map(|quad| quad.background.as_solid())
                    .map(|fill| fill.a)
                    .collect::<Vec<_>>();
                let image = scene
                    .polychrome_sprites
                    .iter()
                    .any(|sprite| sprite.order >= region.order && same(sprite.bounds));
                assert!(
                    image || colours.iter().any(|alpha| (0.01..0.99).contains(alpha)),
                    "{name}, dark {dark}: its colours are painted over the blur"
                );
                assert!(
                    colours.iter().all(|alpha| *alpha <= 0.99),
                    "{name}, dark {dark}: nothing solid hides the blur, {colours:?}"
                );
            });
        }
    }
}

#[gpui::test]
fn windows_is_solid_with_reduce_transparency(cx: &mut TestAppContext) {
    let browser = open_on_windows(cx, true);
    let ground = |browser: &Browser, cx: &mut TestAppContext| {
        browser.view(cx, |view| {
            (view.look().treatment.clone(), view.look().ground.clone())
        })
    };
    let (treatment, shown) = ground(&browser, cx);
    assert_eq!(shown, treatment.see_through());
    reduce_transparency(cx, true);
    browser.redraw(cx);
    settle(&browser, cx);
    assert_eq!(ground(&browser, cx), (treatment.clone(), treatment.solid()));
    assert!(!painted_over(&browser, cx, "command-panel").asks_to_blur);
    reduce_transparency(cx, false);
}

#[gpui::test]
fn windows_paints_the_floating_sidebar_see_through(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.visual(cx).blur_only_behind_the_window();
    browser.new_tab(cx, "https://news.example/story");
    browser.patch(cx, SettingsPatch::new().set("interfaceStyle", "classic"));
    peek_out(&browser, cx);
    let shown = painted_over(&browser, cx, "peek-sidebar");
    assert!(
        shown.asks_to_blur && !shown.solid && shown.images == 1,
        "its own colours over the blur, without the solid panel: {shown:?}"
    );
}
