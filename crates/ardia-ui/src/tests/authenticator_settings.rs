use std::sync::Arc;

use gpui::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, WindowHandle};

use super::authenticator_panel::shown;
use super::support::{leak, open_settings};
use crate::authenticator::{
    AuthenticatorAnswer, AuthenticatorCall, AuthenticatorProblem, AuthenticatorView, DeviceUnlock,
    DeviceUnlockState, ExportKind, Found, LockAfter, OtherAuthenticator, Phase, Preview, Secret,
    SheetKind,
};
use crate::mock::MockUiHost;
use crate::msg::Msg;
use crate::settings::destination::request;
use crate::settings::rows::Pane;
use crate::settings::{SettingsDestination, SettingsWindowView};

pub(super) struct Page<'a> {
    pub(super) host: Arc<MockUiHost>,
    handle: WindowHandle<SettingsWindowView>,
    pub(super) cx: &'a mut TestAppContext,
}

impl<'a> Page<'a> {
    pub(super) fn open(cx: &'a mut TestAppContext, phase: Phase) -> Self {
        let (host, handle) = open_settings(cx);
        host.set_authenticator(shown(phase, 2));
        let mut page = Page { host, handle, cx };
        page.go();
        page
    }

    pub(super) fn go(&mut self) {
        self.go_to(SettingsDestination::authenticator());
    }

    fn go_to(&mut self, place: SettingsDestination) {
        self.cx.update(|cx| request(place, cx));
        self.cx.run_until_parked();
    }

    fn visual(&mut self) -> VisualTestContext {
        let mut v = VisualTestContext::from_window(self.handle.into(), self.cx);
        v.update(|window, _| window.refresh());
        v.run_until_parked();
        v
    }

    pub(super) fn bounds(&mut self, selector: &str) -> Option<Bounds<Pixels>> {
        self.visual().debug_bounds(leak(selector.to_owned()))
    }

    pub(super) fn click(&mut self, selector: &str) {
        let at = self
            .bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        let mut v = self.visual();
        v.simulate_click(at, Modifiers::none());
        v.run_until_parked();
    }

    pub(super) fn typed(&mut self, text: &str) {
        self.cx.simulate_input(self.handle.into(), text);
        self.cx.run_until_parked();
    }

    pub(super) fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.handle.into(), keys);
        self.cx.run_until_parked();
    }

    pub(super) fn sheet_open(&mut self) -> bool {
        self.bounds("authenticator-sheet").is_some()
    }

    pub(super) fn last(&self) -> Option<AuthenticatorCall> {
        self.host.authenticator_calls().last().cloned()
    }
}

#[gpui::test]
fn setting_up_saves_the_recovery_key_before_going_on(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Missing);
    let mut view = shown(Phase::Missing, 0);
    view.device = Some(DeviceUnlock {
        name: "Touch ID",
        state: DeviceUnlockState::Off,
    });
    page.host.set_authenticator(view.clone());
    page.click("authenticator-set-up");
    page.typed("a long password");
    page.keys("tab");
    page.typed("another password");
    page.click("authenticator-go");
    assert!(page.bounds("authenticator-problem").is_some());
    assert!(page.host.authenticator_calls().is_empty());

    page.keys("cmd-a");
    page.typed("a long password");
    page.host
        .queue_authenticator(Ok(AuthenticatorAnswer::RecoveryKey(Secret::new(
            "AAAA-BBBB",
        ))));
    page.click("authenticator-go");
    assert!(page.bounds("authenticator-recovery-key").is_some());
    view.phase = Phase::Open;
    page.host.set_authenticator(view);

    page.click("authenticator-go");
    page.keys("escape");
    assert!(page.bounds("authenticator-recovery-key").is_some());
    page.click("authenticator-copy-key");
    assert_eq!(
        page.host.authenticator_secrets_copied(),
        [Secret::new("AAAA-BBBB")]
    );
    page.click("authenticator-kept");
    page.click("authenticator-go");
    assert!(page.bounds("authenticator-later").is_some());
    page.click("authenticator-go");
    assert_eq!(page.last(), Some(AuthenticatorCall::UseDevice(true)));
    page.click("authenticator-ready-done");
    assert!(!page.sheet_open());
}

#[gpui::test]
fn a_search_result_leads_to_setting_up_until_there_is_an_authenticator(cx: &mut TestAppContext) {
    for (phase, asked, lit) in [
        (
            Phase::Missing,
            "authenticator.export",
            "authenticator.codes",
        ),
        (
            Phase::Locked,
            "authenticator.export",
            "authenticator.export",
        ),
        (
            Phase::Locked,
            "authenticator.deviceUnlock",
            "authenticator.lockAfter",
        ),
    ] {
        let page = Page::open(cx, phase);
        let shown = page
            .handle
            .update(page.cx, |view, _, _| {
                crate::settings::authenticator::stand_in(view, asked).to_owned()
            })
            .expect("open");
        assert_eq!(shown, lit, "{phase:?}");
    }
}

#[gpui::test]
fn a_locked_authenticator_is_unlocked_before_exporting(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Locked);
    assert!(page.bounds("authenticator-edit:e0").is_none());
    page.click("export");
    page.typed("the password");
    page.keys("enter");
    assert_eq!(
        page.last(),
        Some(AuthenticatorCall::Unlock {
            password: Secret::new("the password")
        })
    );
    assert!(page.sheet_open());
    page.typed("the password");
    page.keys("tab");
    page.typed("backup password");
    page.keys("tab");
    page.typed("backup password");
    page.host.queue_authenticator(Ok(AuthenticatorAnswer::Saved(
        "/tmp/Gaz Authenticator.gazbackup".into(),
    )));
    page.keys("enter");
    assert_eq!(
        page.last(),
        Some(AuthenticatorCall::Export {
            kind: ExportKind::Backup,
            password: Secret::new("the password"),
            backup_password: Secret::new("backup password"),
        })
    );
}

#[gpui::test]
fn importing_leaves_out_what_gaz_already_has(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Open);
    page.click("import");
    let found = |title: &str, already| Found {
        title: title.to_owned(),
        name: String::new(),
        already,
    };
    page.host
        .queue_authenticator(Ok(AuthenticatorAnswer::Preview(Preview {
            source: "Aegis",
            found: vec![
                found("GitHub", false),
                found("Vercel", true),
                found("Mail", false),
            ],
            readable_file: Some("aegis.json".to_owned()),
            ..Preview::default()
        })));
    page.click("authenticator-go");
    assert!(page.bounds("authenticator-found").is_some());
    page.host
        .queue_authenticator(Ok(AuthenticatorAnswer::Added {
            ids: vec!["x".to_owned(), "y".to_owned()],
            already: 1,
            file_left: false,
        }));
    page.click("authenticator-go");
    assert_eq!(
        page.last(),
        Some(AuthenticatorCall::Import {
            chosen: vec![0, 2],
            trash_file: true
        })
    );
}

#[gpui::test]
fn locking_closes_a_sheet_that_shows_codes_and_unlocking_brings_it_back(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Open);
    page.click("export");
    assert!(page.sheet_open());
    page.host.set_authenticator(shown(Phase::Locked, 0));
    page.cx.run_until_parked();
    page.typed("the password");
    page.keys("enter");
    assert!(matches!(
        page.last(),
        Some(AuthenticatorCall::Unlock { .. })
    ));
    assert!(page.sheet_open());
}

#[gpui::test]
fn the_sheet_the_panel_asked_for_opens_once(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Open);
    page.cx
        .update(|cx| crate::authenticator::sheets::want(Some(SheetKind::Import), cx));
    page.go();
    assert!(page.sheet_open());
    page.keys("escape");
    assert!(!page.sheet_open());
    page.go();
    assert!(!page.sheet_open());
}

#[gpui::test]
fn leaving_the_section_closes_the_sheet(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Open);
    page.click("import");
    assert!(page.sheet_open());
    page.go_to(SettingsDestination::pane(Pane::General));
    assert!(!page.sheet_open());
}

#[gpui::test]
fn a_setting_that_could_not_be_saved_says_so(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Open);
    page.host
        .queue_authenticator(Err(AuthenticatorProblem::CouldNotSave));
    let after = format!("authenticator:lockAfter:{}", LockAfter::OneHour.seconds());
    page.handle
        .update(page.cx, |view, window, cx| {
            view.handle(Msg::Command(after.into()), window, cx)
        })
        .expect("open");
    page.cx.run_until_parked();
    assert_eq!(
        page.last(),
        Some(AuthenticatorCall::LockAfter(LockAfter::OneHour))
    );
    assert!(page.bounds("authenticator-problem").is_some());
    page.keys("escape");
    assert!(!page.sheet_open());
}

#[gpui::test]
fn another_devices_codes_can_be_combined_or_left_out(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Open);
    assert_eq!(page.bounds("authenticator-combine"), None);
    page.host.set_authenticator(AuthenticatorView {
        other: Some(OtherAuthenticator {
            accounts: 3,
            its_password_stays: true,
        }),
        ..shown(Phase::Open, 2)
    });
    page.click("authenticator-combine");
    page.typed("their password");
    page.host
        .queue_authenticator(Err(AuthenticatorProblem::WrongPassword));
    page.keys("enter");
    assert!(page.sheet_open());
    page.host
        .queue_authenticator(Ok(AuthenticatorAnswer::Added {
            ids: vec!["new".into()],
            already: 2,
            file_left: false,
        }));
    page.keys("enter");
    let combine = AuthenticatorCall::Combine {
        password: Secret::new("their password"),
    };
    assert_eq!(page.host.authenticator_calls(), [combine.clone(), combine]);
    assert!(page.sheet_open());
    page.click("authenticator-go");
    assert!(!page.sheet_open());

    page.host.set_confirm_answer(false);
    page.click("authenticator-leave-out");
    assert_eq!(page.host.authenticator_calls().len(), 2);
    page.host.set_confirm_answer(true);
    page.click("authenticator-leave-out");
    assert_eq!(page.last(), Some(AuthenticatorCall::LeaveOtherOut));
}

#[gpui::test]
fn combining_while_locked_asks_to_unlock_first(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Locked);
    page.host.set_authenticator(AuthenticatorView {
        other: Some(OtherAuthenticator {
            accounts: 1,
            its_password_stays: false,
        }),
        ..shown(Phase::Locked, 0)
    });
    page.click("authenticator-combine");
    page.typed("our password");
    page.keys("enter");
    page.typed("their password");
    page.keys("enter");
    assert_eq!(
        page.host.authenticator_calls(),
        [
            AuthenticatorCall::Unlock {
                password: Secret::new("our password"),
            },
            AuthenticatorCall::Combine {
                password: Secret::new("their password"),
            },
        ]
    );
}
