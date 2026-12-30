use ardia_engine::PermissionResult;
use ardia_state::actions::{Action, NewTab};
use ardia_state::windows::WindowKind;
use ardia_ui::authenticator::{AuthenticatorHost, Secret};
use ardia_ui::host::{HostCommand, UiHost};
use ardia_ui::settings::SettingsDestination;
use serde_json::{Value, json};

use super::app::App;
use crate::authenticator::ask_in_gaz;
use crate::coordinator::ShellEffect;

const LINK: &str = "otpauth://totp/GitHub:sam?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
const EXPORT: &str = "otpauth-migration://offline?data=CjEKCkhlbGxvId6tvu8";

fn openings(app: &App) -> Vec<bool> {
    app.app
        .take_effects()
        .into_iter()
        .filter_map(|effect| match effect {
            ShellEffect::OpenSettings {
                destination: Some(destination),
                activate,
            } if destination == SettingsDestination::authenticator() => Some(activate),
            _ => None,
        })
        .collect()
}

fn waiting(app: &App) -> Option<Secret> {
    AuthenticatorHost::take_setup_link(app.app.as_ref())
}

fn tabs(app: &App) -> usize {
    app.app.store().snapshot().tabs.len()
}

fn open_window(app: &App) -> (ardia_state::WindowId, ardia_state::TabId) {
    let opened = app
        .app
        .dispatch_action(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: Some("https://github.com/settings".to_owned()),
            frame: None,
        })
        .unwrap();
    let window = opened.window.unwrap();
    let state = app.app.store().snapshot();
    let tab = state.window(window.as_str()).unwrap().tab_ids[0].clone();
    app.app.take_effects();
    (window, tab)
}

#[test]
fn a_setup_link_from_another_app_waits_for_the_authenticator_and_opens_no_tab() {
    let app = App::start();
    open_window(&app);
    let before = tabs(&app);
    for link in [LINK, EXPORT] {
        assert!(app.app.open_url(link));
        assert_eq!(openings(&app), [true]);
        assert_eq!(waiting(&app), Some(Secret::new(link)));
        assert_eq!(waiting(&app), None);
    }
    assert_eq!(tabs(&app), before);
}

#[test]
fn links_that_arrive_together_are_read_together_and_the_rest_still_open() {
    let app = App::start();
    open_window(&app);
    let before = tabs(&app);
    let urls = json!({ "urls": [LINK, "https://example.test/", EXPORT] });
    app.app
        .open_launch_urls(&urls, ardia_engine::LinkActivation::Background)
        .unwrap();
    app.until("the page", |_| (tabs(&app) == before + 1).then_some(()));
    assert_eq!(openings(&app), [false, false]);
    assert_eq!(
        waiting(&app),
        Some(Secret::new(format!("{LINK}\n{EXPORT}")))
    );
}

#[test]
fn a_launch_with_only_a_setup_link_opens_no_window() {
    let app = App::start();
    open_window(&app);
    let windows = || app.app.store().snapshot().windows.len();
    let before = windows();
    for private in [false, true] {
        let answer = app
            .app
            .open_launch_window(&json!({ "private": private, "urls": [LINK] }))
            .unwrap();
        assert_eq!(answer, json!({ "opened": true, "links": 1 }));
        assert_eq!(openings(&app), [true]);
        assert!(waiting(&app).is_some());
    }
    app.app
        .take_launch(&["--new-window".to_owned()], vec![LINK.to_owned()]);
    app.until("the link", |_| waiting(&app));
    assert_eq!(windows(), before);
}

#[test]
fn a_setup_link_typed_as_an_address_never_becomes_a_page() {
    let app = App::start();
    let (window, tab) = open_window(&app);
    let before = tabs(&app);
    let typed = [
        Action::Navigate {
            tab: tab.clone(),
            input: format!("  {LINK} "),
        },
        Action::NewTab {
            window,
            tab: NewTab {
                url: Some(LINK.to_owned()),
                ..NewTab::default()
            },
        },
        Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: Some(LINK.to_owned()),
            frame: None,
        },
    ];
    for action in typed {
        app.app.dispatch_action(action).unwrap();
        assert_eq!(openings(&app), [true]);
        assert_eq!(waiting(&app), Some(Secret::new(LINK)));
    }
    assert_eq!(tabs(&app), before);
    let state = app.app.store().snapshot();
    assert_eq!(
        state.tab(tab.as_str()).unwrap().url,
        "https://github.com/settings"
    );
}

fn asked(app: Option<&str>) -> Value {
    json!({
        "id": "x1",
        "url": LINK,
        "scheme": "otpauth",
        "origin": "https://github.com",
        "app": app,
        "appPath": Value::Null,
        "title": "Open?",
    })
}

#[test]
fn a_page_must_ask_before_its_setup_link_reaches_the_authenticator() {
    let app = App::start();
    let (_, tab) = open_window(&app);
    let page = app.until("the page", |me| me.engine_tab(&tab));
    for accept in [false, true] {
        app.mock
            .emit(ardia_engine::EngineEvent::ExternalAppRequest {
                tab: page,
                request: asked(None),
            });
        let id = app.until("the question", |me| {
            let ask = UiHost::site_page(me, &tab)?.external_app?;
            assert_eq!(ask.title, "Open Authenticator?");
            Some(ask.id)
        });
        assert!(openings(&app).is_empty());
        UiHost::send(
            app.app.as_ref(),
            HostCommand::ResolvePermission {
                request: id,
                result: if accept {
                    PermissionResult::Accept
                } else {
                    PermissionResult::Deny
                },
                remember: false,
            },
        );
        app.until("the answer", |me| {
            UiHost::site_page(me, &tab)?
                .external_app
                .is_none()
                .then_some(())
        });
        assert_eq!(openings(&app).len(), usize::from(accept));
        assert_eq!(waiting(&app).is_some(), accept);
    }
}

#[test]
fn another_app_chosen_for_setup_links_is_still_offered() {
    assert!(ask_in_gaz(&asked(Some("Passwords"))).is_none());
    assert!(ask_in_gaz(&asked(None)).is_some());
    let mut mine = asked(Some("Gaz"));
    mine["appPath"] = json!(std::env::current_exe().unwrap().parent());
    assert!(ask_in_gaz(&mine).is_some());
    let mut other_link = asked(None);
    other_link["url"] = json!("zoommtg://zoom.us/join");
    assert!(ask_in_gaz(&other_link).is_none());
}

#[test]
fn a_link_kept_on_disk_for_a_starting_gaz_is_never_a_setup_link() {
    let links = [LINK, "https://example.test/", EXPORT].map(str::to_owned);
    assert_eq!(crate::instance::queueable(&links), [&links[1]]);
}

#[test]
fn the_address_bar_and_the_authenticator_agree_on_what_a_setup_link_is() {
    let texts = [
        LINK,
        EXPORT,
        " OTPAUTH://TOTP/A?SECRET=B ",
        "Otpauth-Migration://offline?data=A",
        "otpauth:totp/A",
        "otpauth",
        "https://example.test/otpauth://totp/A",
        "secret otpauth://totp/A",
        "",
    ];
    for text in texts {
        assert_eq!(
            ardia_state::omnibox::url::is_setup_link(text),
            ardia_otp::uri::is_setup_link(text) || ardia_otp::google::is_export_link(text),
            "{text:?}"
        );
    }
}
