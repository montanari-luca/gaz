use crate::common::World;
use ardia_state::BrowserState;
use ardia_state::actions::{Action, ProfilePatch};
use ardia_state::ids::ProfileId;
use ardia_state::persistence::session::{LoadOptions, session_from_doc};

fn choose(w: &mut World, profile: &ProfileId, background: Option<&str>) {
    w.act(Action::UpdateProfile {
        profile: profile.clone(),
        patch: ProfilePatch {
            new_tab_background: Some(background.map(str::to_owned)),
            ..ProfilePatch::default()
        },
    });
}

fn restarted(w: &World) -> BrowserState {
    let saved = w.state.to_session_value();
    let fields = saved.as_object().cloned().unwrap_or_default();
    BrowserState::from_session(session_from_doc(fields, LoadOptions::default()).0, 1)
}

fn shown(state: &BrowserState, profile: &ProfileId) -> Option<String> {
    state.profiles[profile].new_tab_background.clone()
}

#[test]
fn each_profile_keeps_its_own_background_through_a_restart() {
    let mut w = World::new();
    let home = w.default_profile();
    let work = w.create_profile("Work");
    assert_eq!(shown(&w.state, &home), None);
    choose(&mut w, &work, Some("polar-night"));
    assert_eq!(shown(&w.state, &home), None);
    let back = restarted(&w);
    assert_eq!(shown(&back, &work).as_deref(), Some("polar-night"));
    assert_eq!(shown(&back, &home), None);
    choose(&mut w, &work, None);
    assert_eq!(shown(&restarted(&w), &work), None);
    let saved = w.state.to_session_value();
    assert!(
        saved["profiles"][work.as_str()]
            .get("newTabBackground")
            .is_none()
    );
}

#[test]
fn a_background_this_build_does_not_know_is_kept() {
    let mut w = World::new();
    let home = w.default_profile();
    choose(&mut w, &home, Some("from-a-newer-build"));
    assert_eq!(
        shown(&restarted(&w), &home).as_deref(),
        Some("from-a-newer-build")
    );
}

#[test]
fn choosing_a_background_leaves_the_theme_alone() {
    let mut w = World::new();
    let home = w.default_profile();
    let before = w.state.profiles[&home].as_ref().clone();
    choose(&mut w, &home, Some("ember-sky"));
    let mut after = w.state.profiles[&home].as_ref().clone();
    after.new_tab_background = None;
    assert_eq!(after, before);
}
