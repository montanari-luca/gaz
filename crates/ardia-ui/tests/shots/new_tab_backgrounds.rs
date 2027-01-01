use super::*;
use ardia_state::ProfilePatch;

const SIZE: (f32, f32) = (1_360., 900.);
const NARROW: (f32, f32) = (620., 760.);

#[derive(Clone, Copy)]
struct Scene {
    background: Option<&'static str>,
    appearance: &'static str,
    glass: bool,
    tabs: &'static str,
    size: (f32, f32),
}

impl Scene {
    fn new(background: Option<&'static str>, appearance: &'static str) -> Self {
        Scene {
            background,
            appearance,
            glass: false,
            tabs: "sidebar",
            size: SIZE,
        }
    }

    fn open(self) -> Shot {
        let mut shot = Shot::open_unsettled(|host, window| {
            titled_tabs(host, window, 3);
            host.dispatch(Action::UpdateSettings {
                patch: SettingsPatch::new()
                    .set("appearance", self.appearance)
                    .set("tabLayout", self.tabs)
                    .set(
                        "interfaceStyle",
                        if self.glass { "glass" } else { "classic" },
                    ),
                from_sync: false,
            });
            let profile = host.store().snapshot().windows[window].profile_id.clone();
            host.dispatch(Action::UpdateProfile {
                profile,
                patch: ProfilePatch {
                    new_tab_background: Some(self.background.map(str::to_owned)),
                    ..ProfilePatch::default()
                },
            });
            host.dispatch(Action::NewTab {
                window: window.clone(),
                tab: NewTab::default(),
            });
        });
        let (width, height) = self.size;
        shot.cx
            .set_window_composites_liquid_glass(shot.handle, self.glass);
        shot.cx
            .simulate_window_resize(shot.handle, gpui::size(gpui::px(width), gpui::px(height)));
        shot.cx.simulate_window_scale_factor_change(shot.handle, 2.);
        for _ in 0..90 {
            shot.cx.advance_clock(FRAME);
            ardia_ui::sidebar::motion_clock::advance(FRAME);
            shot.redraw();
        }
        shot
    }
}

fn press(shot: &mut Shot, selector: &str) {
    let at = bounds_of(shot, selector).center();
    click(shot, at, 1);
    shot.settle();
}

pub(super) fn shoot_backgrounds_and_their_picker() {
    for (background, appearance) in [
        ("polar-night", "dark"),
        ("opal", "dark"),
        ("polar-night", "light"),
        ("orchard", "light"),
        ("coral-reef", "light"),
    ] {
        for (glass, surface) in [(true, "glass"), (false, "classic")] {
            for tabs in ["sidebar", "top"] {
                let name = format!("new-tab-background-{background}-{appearance}-{surface}-{tabs}");
                let mut shot = Scene {
                    glass,
                    tabs,
                    ..Scene::new(Some(background), appearance)
                }
                .open();
                shot.save(&name, 0, 2_000);
                press(&mut shot, "ntp-bar");
                super::sync::type_text(&mut shot, "ex");
                shot.save(&format!("{name}-typing"), 0, 2_000);
            }
        }
    }
    for (size, width) in [(SIZE, "wide"), (NARROW, "narrow")] {
        for appearance in ["dark", "light"] {
            let mut shot = Scene {
                size,
                ..Scene::new(None, appearance)
            }
            .open();
            press(&mut shot, "ntp-customize");
            shot.save(
                &format!("background-picker-{width}-{appearance}-plain"),
                0,
                2_000,
            );
            press(&mut shot, "personalize-background:ember-sky");
            shot.save(
                &format!("background-picker-{width}-{appearance}-offer"),
                0,
                2_000,
            );
            press(&mut shot, "personalize-match-theme");
            shot.save(
                &format!("background-picker-{width}-{appearance}-matched"),
                0,
                2_000,
            );
        }
    }
    let mut shot = Scene::new(Some("polar-night"), "dark").open();
    let window = shot.window.clone();
    shot.act(Action::OpenSplitPane {
        window,
        side: ardia_state::splits::SplitSide::Right,
        url: None,
    });
    shot.save("new-tab-background-split", 0, 2_000);
}
