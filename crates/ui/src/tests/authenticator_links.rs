use gpui::TestAppContext;

use super::authenticator_panel::shown;
use super::authenticator_settings::Page;
use crate::authenticator::{
    AuthenticatorAnswer, AuthenticatorCall, AuthenticatorProblem, Found, Phase, Preview, Secret,
};

const LINK: &str = "otpauth://totp/GitHub:sam?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";

fn read(link: &str) -> Option<AuthenticatorCall> {
    Some(AuthenticatorCall::ReadText(Secret::new(link)))
}

fn found_github(page: &Page<'_>) {
    page.host
        .queue_authenticator(Ok(AuthenticatorAnswer::Preview(Preview {
            source: "a setup link",
            found: vec![Found {
                title: "GitHub".to_owned(),
                name: "sam".to_owned(),
                already: false,
            }],
            ..Preview::default()
        })));
}

fn asked_to_add(page: &mut Page<'_>) -> bool {
    page.bounds("authenticator-found").is_some()
}

fn saved(page: &Page<'_>) -> bool {
    page.host
        .authenticator_calls()
        .iter()
        .any(|call| matches!(call, AuthenticatorCall::Import { .. }))
}

#[gpui::test]
fn an_open_authenticator_shows_what_a_setup_link_holds_and_saves_nothing(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Open);
    page.host.set_setup_link(LINK);
    found_github(&page);
    page.go();
    assert_eq!(page.last(), read(LINK));
    assert!(asked_to_add(&mut page));
    assert!(!saved(&page));
    page.keys("escape");
    assert!(!page.sheet_open());
    page.go();
    assert!(!page.sheet_open());
    assert!(!saved(&page));
}

#[gpui::test]
fn a_locked_authenticator_is_unlocked_before_it_reads_a_setup_link(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Locked);
    page.host.set_setup_link(LINK);
    page.go();
    assert!(page.sheet_open());
    assert!(page.host.authenticator_calls().is_empty());
    page.typed("the password");
    page.host.queue_authenticator(Ok(AuthenticatorAnswer::Done));
    found_github(&page);
    page.keys("enter");
    assert_eq!(page.last(), read(LINK));
    assert!(asked_to_add(&mut page));
}

#[gpui::test]
fn turning_down_the_unlock_forgets_the_setup_link(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Locked);
    page.host.set_setup_link(LINK);
    page.go();
    page.keys("escape");
    assert!(!page.sheet_open());
    page.host.set_authenticator(shown(Phase::Open, 2));
    page.cx.run_until_parked();
    assert!(!page.sheet_open());
    assert!(page.host.authenticator_calls().is_empty());
}

#[gpui::test]
fn a_first_setup_link_starts_the_authenticator_and_is_read_at_the_end(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Missing);
    page.host.set_authenticator(shown(Phase::Missing, 0));
    page.host.set_setup_link(LINK);
    page.go();
    page.typed("a long password");
    page.keys("tab");
    page.typed("a long password");
    page.host
        .queue_authenticator(Ok(AuthenticatorAnswer::RecoveryKey(Secret::new(
            "AAAA-BBBB",
        ))));
    page.click("authenticator-go");
    page.host.set_authenticator(shown(Phase::Open, 0));
    page.host
        .set_setup_link("otpauth://totp/Second?secret=JBSWY3DPEHPK3PXP");
    page.go();
    assert!(page.bounds("authenticator-recovery-key").is_some());
    found_github(&page);
    page.click("authenticator-kept");
    page.click("authenticator-go");
    let both = format!("{LINK}\notpauth://totp/Second?secret=JBSWY3DPEHPK3PXP");
    assert_eq!(page.last(), read(&both));
    assert!(asked_to_add(&mut page));
}

#[gpui::test]
fn a_setup_link_that_arrives_while_gaz_starts_waits_for_the_codes_to_load(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Loading);
    page.host.set_setup_link(LINK);
    page.go();
    assert!(!page.sheet_open());
    page.host.set_authenticator(shown(Phase::Locked, 0));
    page.cx.run_until_parked();
    assert!(page.sheet_open());
    page.typed("the password");
    page.keys("enter");
    assert_eq!(page.last(), read(LINK));
}

#[gpui::test]
fn a_setup_link_gaz_cannot_read_says_so_and_can_be_pasted_again(cx: &mut TestAppContext) {
    let mut page = Page::open(cx, Phase::Open);
    page.host.set_setup_link("otpauth://totp/broken");
    page.host
        .queue_authenticator(Err(AuthenticatorProblem::BadKey));
    page.go();
    assert!(page.bounds("authenticator-problem").is_some());
    page.typed(LINK);
    page.click("authenticator-go");
    assert_eq!(page.last(), read(LINK));
}
