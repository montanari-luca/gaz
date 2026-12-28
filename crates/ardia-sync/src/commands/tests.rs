use ardia_state::ProfileId;
use ardia_state::actions::{Action, ProfilePatch};
use ardia_state::tab_commands::{
    AnsweredPage, COMMAND, CommandAnswer, PageAnswer, TabCommand, Verb,
};
use serde_json::{Value, json};

use super::new_key;
use crate::adapters::DEVICE;
use crate::tests::{Mac, add_tab, cycle, mac, paired};

const PAGE: &str = "https://page.example/";

fn home() -> ProfileId {
    ProfileId::default_profile()
}

fn to_do(mac: &Mac) -> Vec<TabCommand> {
    let commands = mac.engine.published().view.commands;
    commands.get(&home()).cloned().unwrap_or_default()
}

fn records(mac: &Mac) -> Vec<(String, Value)> {
    let inner = mac.engine.inner.lock();
    let scopes = inner.scopes.values();
    scopes.flat_map(|scope| scope.visible(COMMAND)).collect()
}

fn waits(mac: &Mac) -> bool {
    mac.engine.doc.lock().extra.contains_key("commands")
}

fn ask(from: &Mac, to: &Mac, verb: Verb, pages: &[&str]) -> bool {
    let pages: Vec<String> = pages.iter().map(|page| (*page).to_owned()).collect();
    from.engine
        .send_command(&home(), &to.dev_id(), verb, &pages, new_key())
}

#[test]
fn a_command_reaches_one_device_is_answered_and_leaves_nothing_behind() {
    let (_folder, a, b) = paired();
    let tab = add_tab(&b, PAGE);
    cycle(&[&b, &a]);
    assert!(ask(&a, &b, Verb::Close, &[PAGE]));
    assert!(waits(&a) && to_do(&a).is_empty());
    assert!(
        !ask(&a, &b, Verb::Close, &[PAGE]),
        "asked only once at a time"
    );
    cycle(&[&a, &b]);
    let [TabCommand { key, command }] = to_do(&b).try_into().expect("one command");
    assert_eq!((&command.from, &command.to), (&a.dev_id(), &b.dev_id()));
    let answer = CommandAnswer {
        key,
        profile: home(),
        command,
        pages: vec![AnsweredPage {
            tab: Some(tab.clone()),
            answer: PageAnswer::default(),
        }],
        now: crate::now_ms(),
    };
    b.store
        .dispatch(Action::AnswerCommand(answer))
        .expect("answered");
    assert!(!b.store.snapshot().tabs.contains_key(&tab));
    cycle(&[&b]);
    assert_eq!(records(&b)[0].1["a"], json!([{}]));
    assert!(to_do(&b).is_empty());
    cycle(&[&a, &a, &b]);
    assert!(records(&a).is_empty() && records(&b).is_empty() && !waits(&a));
}

#[test]
fn a_command_goes_only_to_a_device_that_takes_it_and_only_for_pages_that_can_be_sent() {
    let (_folder, a, b) = paired();
    let takes = |mac: &Mac| {
        let inner = mac.engine.inner.lock();
        let app = &inner.scopes[crate::APP_SCOPE];
        app.visible(DEVICE)[&format!("{DEVICE}{}", b.dev_id())]["f"].clone()
    };
    assert_eq!(takes(&a), json!(["send", "sched", "drop", "cmd"]));
    for pages in [
        &[][..],
        &["file:///etc/hosts"],
        &["ardia://settings"],
        &[PAGE, "about:blank"],
    ] {
        assert!(!ask(&a, &b, Verb::Close, pages), "{pages:?}");
    }
    assert!(!ask(&a, &b, Verb::Place, &[PAGE, PAGE]));
    assert!(!ask(&a, &a, Verb::Close, &[PAGE]), "never to itself");
    let page = [PAGE.to_owned()];
    let send = |device: &str, profile: &ProfileId| {
        a.engine
            .send_command(profile, device, Verb::Close, &page, new_key())
    };
    assert!(!send("gone", &home()));
    assert!(!send(&b.dev_id(), &ProfileId::new("incognito:default")));
    {
        let mut inner = a.engine.inner.lock();
        let key = format!("{DEVICE}{}", b.dev_id());
        let app = inner
            .scopes
            .get_mut(crate::APP_SCOPE)
            .expect("the app scope");
        let mut record = app.records[&key].clone();
        record.v["f"] = json!(["send", "sched", "drop"]);
        app.put_record(&key, record);
    }
    assert!(!send(&b.dev_id(), &home()), "an older version isn't asked");
    assert!(!ask(&mac("Alone"), &b, Verb::Close, &[PAGE]));
    assert!(!waits(&a));
}

#[test]
fn the_list_of_a_device_says_whether_it_takes_commands() {
    let (_folder, a, b) = paired();
    add_tab(&b, PAGE);
    let patch = ProfilePatch::default();
    let profile = home();
    b.store
        .dispatch(Action::UpdateProfile { profile, patch })
        .expect("updated");
    cycle(&[&b, &a]);
    let lists = a.engine.published().view.remote_tabs;
    let [list] = lists[&home()].as_slice() else {
        panic!("one device: {lists:?}");
    };
    assert!(list.takes_commands);
}
