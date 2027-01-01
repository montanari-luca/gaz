use super::*;
use ardia_state::ProfilePatch;

const SIZE: (f32, f32) = (1_360., 900.);
const NARROW: (f32, f32) = (620., 760.);

fn new_tab_with(background: Option<&str>, appearance: &str, glass: bool, size: (f32, f32)) -> Shot {
    let mut shot = Shot::open_unsettled(|host, window| {
        titled_tabs(host, window, 3);
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("appearance", appearance),
            from_sync: false,
        });
        let profile = host.store().snapshot().windows[window].profile_id.clone();
        host.dispatch(Action::UpdateProfile {
            profile,
            patch: ProfilePatch {
                new_tab_background: Some(background.map(str::to_owned)),
                ..ProfilePatch::default()
            },
        });
        host.dispatch(Action::NewTab {
            window: window.clone(),
            tab: NewTab::default(),
        });
    });
    shot.cx
        .set_window_composites_liquid_glass(shot.handle, glass);
    shot.cx
        .simulate_window_resize(shot.handle, gpui::size(gpui::px(size.0), gpui::px(size.1)));
    shot.cx.simulate_window_scale_factor_change(shot.handle, 2.);
    for _ in 0..90 {
        shot.cx.advance_clock(FRAME);
        ardia_ui::sidebar::motion_clock::advance(FRAME);
        shot.redraw();
    }
    shot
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
        ("lagoon", "light"),
        ("cobalt-dunes", "light"),
    ] {
        for (glass, surface) in [(true, "glass"), (false, "classic")] {
            new_tab_with(Some(background), appearance, glass, SIZE).save(
                &format!("new-tab-background-{background}-{appearance}-{surface}"),
                0,
                2_000,
            );
        }
    }
    for (size, width) in [(SIZE, "wide"), (NARROW, "narrow")] {
        for appearance in ["dark", "light"] {
            let mut shot = new_tab_with(None, appearance, false, size);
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
    let mut shot = new_tab_with(Some("polar-night"), "dark", false, SIZE);
    let window = shot.window.clone();
    shot.act(Action::OpenSplitPane {
        window,
        side: ardia_state::splits::SplitSide::Right,
        url: None,
    });
    shot.save("new-tab-background-split", 0, 2_000);
}
