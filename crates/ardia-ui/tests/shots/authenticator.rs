use super::*;
use ardia_state::windows::Popover;
use ardia_ui::authenticator::{
    AUTHENTICATOR_POPOVER, AuthenticatorAnswer, AuthenticatorView, DeviceUnlock, DeviceUnlockState,
    Entry, Found, Phase, Preview,
};

fn entry(id: &str, title: &str, name: &str, site: &str) -> Entry {
    Entry {
        id: id.to_owned(),
        title: title.to_owned(),
        issuer: title.to_owned(),
        name: name.to_owned(),
        sites: vec![site.to_owned()],
    }
}

fn view(phase: Phase) -> AuthenticatorView {
    let entries = match phase {
        Phase::Open => vec![
            entry("a", "GitHub", "ada@example.com", "github.example"),
            entry("b", "Vercel", "ada", "vercel.example"),
            entry(
                "c",
                "Hostinger",
                "a.very.long.address.for.this.row@example.com",
                "hostinger.example",
            ),
            entry("d", "Google", "ada@example.com", "google.example"),
            entry("e", "Cloudflare", "ops", "cloudflare.example"),
            entry("f", "npm", "ada", "npm.example"),
            entry("g", "Discord", "ada", "discord.example"),
        ],
        _ => Vec::new(),
    };
    AuthenticatorView {
        phase,
        entries: Arc::new(entries),
        device: Some(DeviceUnlock {
            name: "Touch ID",
            state: DeviceUnlockState::Off,
        }),
        ..AuthenticatorView::default()
    }
}

fn on_a_page(look: &str, shown: AuthenticatorView, popover: Popover) -> Shot {
    let mut tab = None;
    let mut shot = Shot::open(|host, window| {
        host.dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("appearance", look),
            from_sync: false,
        });
        host.set_authenticator(shown);
        host.set_authenticator_here(&["a"]);
        tab = host
            .store()
            .dispatch(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some("https://github.example/login".into()),
                    ..NewTab::default()
                },
            })
            .expect("a new tab")
            .tab;
    });
    shot.host
        .set_site_panel(tab.expect("a tab"), ardia_ui::site::SitePanel::default());
    shot.act(Action::SetPopover {
        window: shot.window.clone(),
        popover: Some(popover),
    });
    shot
}

pub(super) fn shoot_the_panel() {
    for look in ["light", "dark"] {
        let mut shot = on_a_page(look, view(Phase::Open), Popover::SiteControls);
        save_around(
            &mut shot,
            &format!("authenticator-row-{look}"),
            &["site-controls"],
        );
        for (name, phase) in [
            ("codes", Phase::Open),
            ("locked", Phase::Locked),
            ("missing", Phase::Missing),
        ] {
            let panel = Popover::Custom(AUTHENTICATOR_POPOVER.to_owned());
            let mut shot = on_a_page(look, view(phase), panel);
            save_around(
                &mut shot,
                &format!("authenticator-{name}-{look}"),
                &["authenticator-panel"],
            );
        }
    }
}

fn in_settings(look: &str, shown: AuthenticatorView) -> Shot {
    Shot::settings(
        Pane::Authenticator,
        SettingsPatch::new().set("appearance", look),
        |host| host.set_authenticator(shown),
    )
}

fn scroll_down(shot: &mut Shot) {
    let position = bounds_of(shot, "settings-content").center();
    shot.cx
        .update_window(shot.handle, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::Scroll(gpui::ScrollEvent {
                    position,
                    delta: gpui::ScrollDelta::Pixels(Point {
                        x: gpui::px(0.),
                        y: gpui::px(-5_000.),
                    }),
                    ..Default::default()
                }),
                cx,
            );
        })
        .expect("the window is open");
    for _ in 0..10 {
        shot.settle();
    }
}

fn press_on(shot: &mut Shot, selector: &str) {
    let at = bounds_of(shot, selector).center();
    press(shot, at);
    shot.settle();
}

pub(super) fn shoot_settings() {
    for look in ["light", "dark"] {
        for (name, phase) in [
            ("open", Phase::Open),
            ("locked", Phase::Locked),
            ("missing", Phase::Missing),
        ] {
            let mut shot = in_settings(look, view(phase));
            shot.save(&format!("authenticator-settings-{name}-{look}"), 0, 1200);
        }
    }
    let found = |title: &str, already| Found {
        title: title.to_owned(),
        name: "ada@example.com".to_owned(),
        already,
    };
    let preview = Preview {
        source: "Apple Passwords",
        found: vec![
            found("GitHub", true),
            found("Vercel", false),
            found("Hostinger", false),
        ],
        skipped: vec![(
            "Old bank".to_owned(),
            "It uses a counter instead of the time.",
        )],
        parts_missing: 0,
        readable_file: Some("Passwords.csv".to_owned()),
    };
    for (row, answer) in [
        ("import", Some(AuthenticatorAnswer::Preview(preview))),
        ("export", None),
        ("changePassword", None),
        ("newRecoveryKey", None),
        ("erase", None),
    ] {
        let mut shot = in_settings("light", view(Phase::Open));
        scroll_down(&mut shot);
        if row == "import" {
            shot.save("authenticator-settings-end", 0, 1200);
        }
        press_on(&mut shot, row);
        shot.save(&format!("authenticator-sheet-{row}"), 0, 1200);
        if let (Some(answer), "import") = (answer, row) {
            shot.host.queue_authenticator(Ok(answer));
            press_on(&mut shot, "authenticator-go");
            shot.save("authenticator-sheet-import-preview", 0, 1200);
        }
    }
}
