use std::collections::BTreeMap;

use ardia_mobile_sync::companion::{CommandAnswers, PagesToAsk};
use ardia_state::tab_commands::{AnsweredPage, CommandAnswer, PageAnswer, Stay, TabCommand};
use parking_lot::Mutex;
use serde_json::Value;

use super::*;

const TAB_PHONE: &str = "iphonekkkkkkkkkkkkkkkkkkkk";
const TAB_PHONE_ON_A_RELAY: &str = "iphonellllllllllllllllllll";

#[derive(Default)]
pub(super) struct Answers(Mutex<BTreeMap<String, Vec<PageAnswer>>>);

impl CommandAnswers for Answers {
    fn command_answer(&self, key: &str) -> Option<Vec<PageAnswer>> {
        self.0.lock().get(key).cloned()
    }
}

fn asked_browsing() -> LocalBrowsing {
    LocalBrowsing {
        can: ardia_mobile_sync::companion::Abilities {
            takes_commands: true,
            ..Default::default()
        },
        ..phone_browsing()
    }
}

fn records(mac: &Node) -> Vec<(String, Value)> {
    let inner = mac.engine.inner.lock();
    let scopes = inner.scopes.values();
    scopes.flat_map(|scope| scope.visible(COMMAND)).collect()
}

fn waits(mac: &Node) -> bool {
    mac.engine.doc.lock().extra.contains_key("commands")
}

fn a_tab_is_asked_for_both_ways(mac: &Node, phone: Phone) {
    let home = ProfileId::default_profile();
    let profile = sync_id_of(mac);
    let mut phone = Phone {
        browsing: asked_browsing,
        ..phone
    };
    phone.cycle();
    mac_cycles(mac, 2);
    phone.cycle();

    let lists = mac.engine.published().view.remote_tabs;
    let list = lists[&home].iter().find(|list| list.device_id == phone.id);
    assert!(list.is_some_and(|list| list.takes_commands));
    let pages = [PHONE_TAB.to_owned()];
    let key = commands::new_key();
    assert!(
        mac.engine
            .send_command(&home, &phone.id, Verb::Bring, &pages, key.clone())
    );
    mac_cycles(mac, 1);
    phone.cycle();
    let [to_do] = phone.engine.commands_to_do().unwrap().try_into().unwrap();
    assert_eq!((&to_do.profile, &to_do.asked.key), (&profile, &key));
    assert_eq!(
        (to_do.asked.command.verb, &to_do.asked.command.pages[..]),
        (Verb::Bring, &pages[..])
    );
    assert!(records(mac)[0].1.get("a").is_none());
    let pinned = vec![PageAnswer::stays(Stay::Pinned)];
    phone.answers.0.lock().insert(key, pinned);
    assert!(phone.engine.commands_to_do().unwrap().is_empty());
    phone.cycle();
    assert!(waits(mac));
    mac_cycles(mac, 2);
    assert!(!waits(mac), "the Mac heard the answer");
    phone.cycle();
    mac_cycles(mac, 1);
    assert_eq!(records(mac), []);

    let mac_id = mac.engine.doc.lock().device_id.clone().unwrap();
    let there = phone.engine.listed(&profile, &mac_id).unwrap();
    assert!(there.iter().any(|tab| tab.url == MAC_TAB), "{there:?}");
    phone
        .engine
        .ask_device(&PagesToAsk {
            key: commands::new_key(),
            profile_sync_id: profile.clone(),
            to: mac_id,
            verb: Verb::Close,
            pages: vec![MAC_TAB.into()],
        })
        .unwrap();
    phone.cycle();
    mac_cycles(mac, 1);
    let to_do = mac.engine.published().view.commands[&home].clone();
    let [TabCommand { key, command }] = to_do.try_into().unwrap();
    assert_eq!(
        (command.from.as_str(), command.verb),
        (&*phone.id, Verb::Close)
    );
    let state = mac.store.snapshot();
    let tab = state.tabs.values().find(|tab| tab.url == MAC_TAB).unwrap();
    let answer = CommandAnswer {
        key,
        profile: home.clone(),
        command,
        pages: vec![AnsweredPage {
            tab: Some(tab.id.clone()),
            answer: PageAnswer::default(),
        }],
        now: now_ms(),
    };
    mac.store.dispatch(Action::AnswerCommand(answer)).unwrap();
    assert!(!mac.store.snapshot().tabs.contains_key(&tab.id));
    mac_cycles(mac, 1);
    let [told] = phone.cycle().told.try_into().unwrap();
    let answered = told.asked.command.answer;
    assert_eq!(answered, Some(vec![PageAnswer::default()]));
    assert!(phone.cycle().told.is_empty());
    mac_cycles(mac, 1);
    assert_eq!(records(mac), []);
}

#[test]
fn a_mac_and_a_phone_ask_each_other_for_tabs() {
    let (folder, mac) = paired_mac();
    let phone = Phone::pair(&mac, folder.path(), TAB_PHONE);
    a_tab_is_asked_for_both_ways(&mac, phone);
}

#[test]
fn a_mac_and_a_phone_ask_each_other_for_tabs_through_a_relay() {
    let (host, mac) = mac_on_a_relay();
    let phone = Phone::on(&mac, relay_at(&host), TAB_PHONE_ON_A_RELAY);
    a_tab_is_asked_for_both_ways(&mac, phone);
}
