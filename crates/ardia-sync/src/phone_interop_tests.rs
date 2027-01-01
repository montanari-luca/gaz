mod asked;
mod codes;
mod continued;

use std::path::Path;
use std::sync::Arc;

use ardia_mobile_sync::companion::{LocalTime, PageToSchedule, View};
use ardia_mobile_sync::keys::SyncKeys;
use ardia_mobile_sync::{
    ChainStatus, CycleOutcome, EngineOptions, FsFolder, LocalBrowsing, LocalStore, LocalTabRecord,
    LocalVisitRecord, MemoryStore, RelayFolder, SyncEngine as PhoneEngine, SyncFolder,
};
use ardia_state::actions::Action;
use ardia_state::drops::{DROP, DropProblem};
use ardia_state::history::{History, HistoryEntry};
use ardia_state::schedule::PageToOpen;
use ardia_state::sync_api::SendTo;
use ardia_state::tab_commands::{COMMAND, Command, Verb};
use ardia_state::windows::WindowKind;
use ardia_state::{ProfileId, TabId};
use ardia_sync_protocol::items::shelf::Items;
use serde_json::json;

use super::adapters::tabs::{Place, SentPage};
use super::commands;
use super::drops::ledger::{InDoc as _, Ledger, Texts as _};
use super::growth_invariants::{Node, bookmark_tree, enable_all_types, install_fake, node};
use super::relay::phone_tests::Wire;
use super::relay::tests::Host;
use super::{now_ms, profile_scope};

const PHONE: &str = "iphoneaaaaaaaaaaaaaaaaaaaa";
const OTHER_PHONE: &str = "iphonebbbbbbbbbbbbbbbbbbbb";
const THIRD_PHONE: &str = "iphonecccccccccccccccccccc";
const FOURTH_PHONE: &str = "iphonedddddddddddddddddddd";
const FIFTH_PHONE: &str = "iphoneeeeeeeeeeeeeeeeeeeee";
const SIXTH_PHONE: &str = "iphonegggggggggggggggggggg";
const COMMANDED_PHONE: &str = "iphoneiiiiiiiiiiiiiiiiiiii";
const SEVENTH_PHONE: &str = "iphonehhhhhhhhhhhhhhhhhhhh";
const EIGHTH_PHONE: &str = "iphonejjjjjjjjjjjjjjjjjjjj";
const NINTH_PHONE: &str = "iphonekkkkkkkkkkkkkkkkkkkk";
const MAC_TAB: &str = "https://mac-tab.example/";
const MAC_SENT: &str = "https://mac-sent.example/";
const MAC_HISTORY: &str = "https://mac-history.example/";
const MAC_BOOKMARK: &str = "https://mac-bookmark.example/";
const MAC_LOGIN: (&str, &str, &str) = ("https://mac-login.example", "ann", "mac secret");
const PHONE_TAB: &str = "https://phone-tab.example/";
const PHONE_SENT: &str = "https://phone-sent.example/";
const PHONE_HISTORY: &str = "https://phone-history.example/";
const PHONE_BOOKMARK: &str = "https://phone-bookmark.example/";
const PHONE_LOGIN: (&str, &str, &str) = ("https://phone-login.example", "bea", "phone secret");

fn open_tab(mac: &Node, url: &str) -> TabId {
    let window = mac
        .store
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(ProfileId::default_profile()),
            url: Some(url.to_owned()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap();
    mac.store.snapshot().windows[&window].tab_ids[0].clone()
}

fn seed_mac(mac: &Node) {
    let now = ardia_state::store::now_ms();
    let mut next = (*mac.store.snapshot()).clone();
    let engine = next.engine_profile(&ProfileId::default_profile());
    let entry = HistoryEntry {
        url: MAC_HISTORY.into(),
        title: "Mac history".into(),
        favicon: None,
        visits: 2,
        last_visit: now - 1_000,
        visit_times: vec![now - 5_000, now - 1_000],
        earlier_visit: None,
    };
    Arc::make_mut(&mut next.history)
        .insert(engine.clone(), Arc::new(History::from_entries(vec![entry])));
    let tree = bookmark_tree(vec![(
        "0000000a-1111-4111-8111-00000000000a",
        "bar@default",
        Some(MAC_BOOKMARK),
        "Mac bookmark",
    )]);
    Arc::make_mut(&mut next.bookmarks).insert(engine, Arc::new(tree));
    mac.store.replace(next);
    let (origin, user, password) = MAC_LOGIN;
    mac.data
        .lock()
        .logins
        .push((origin.into(), user.into(), password.into()));
}

fn mac_cycles(mac: &Node, n: usize) {
    for _ in 0..n {
        install_fake(&mac.engine, mac.fake.clone());
        mac.engine.run_cycle_now(false, true);
    }
}

pub(crate) fn phone_browsing() -> LocalBrowsing {
    let now = ardia_state::store::now_ms();
    LocalBrowsing {
        device_name: "Bea's iPhone".into(),
        tabs: Some(vec![LocalTabRecord {
            url: PHONE_TAB.into(),
            title: "Phone tab".into(),
            last_active_ms: now - 2_000,
            profile_sync_id: None,
            used_at_ms: None,
        }]),
        visits: Some(vec![LocalVisitRecord {
            url: PHONE_HISTORY.into(),
            title: "Phone history".into(),
            visited_at_ms: vec![now - 9_000, now - 3_000],
            profile_sync_id: None,
        }]),
        fetched_due: Vec::new(),
        ..LocalBrowsing::default()
    }
}

fn able_browsing() -> LocalBrowsing {
    LocalBrowsing {
        can: ardia_mobile_sync::companion::Abilities {
            opens_schedules: true,
            ..Default::default()
        },
        ..phone_browsing()
    }
}

struct Phone {
    id: String,
    engine: PhoneEngine,
    entropy: Vec<u8>,
    browsing: fn() -> LocalBrowsing,
    answers: Arc<asked::Answers>,
}

impl Phone {
    fn pair(mac: &Node, folder: &Path, device: &str) -> Phone {
        Self::on(mac, |_| Arc::new(FsFolder::new(folder)), device)
    }

    fn on(mac: &Node, folder: impl Fn(&[u8]) -> Arc<dyn SyncFolder>, device: &str) -> Phone {
        let words = mac.engine.recovery_words().unwrap().join(" ");
        let entropy = ardia_mobile_sync::keys::entropy_of(&words).unwrap();
        let store: Arc<dyn LocalStore> = Arc::new(MemoryStore::new());
        PhoneEngine::prepare_fresh(store.as_ref(), device, &[]).unwrap();
        let folder = folder(entropy.as_slice());
        let answers: Arc<asked::Answers> = Arc::default();
        let options = EngineOptions {
            answers: Some(Arc::clone(&answers) as _),
            ..EngineOptions::default()
        };
        let engine = PhoneEngine::new(
            device,
            entropy.as_slice(),
            folder,
            "file:///sync/",
            store,
            options,
        )
        .unwrap();
        Phone {
            id: device.to_owned(),
            engine,
            entropy: entropy.to_vec(),
            browsing: phone_browsing,
            answers,
        }
    }

    fn able(self) -> Phone {
        Phone {
            browsing: able_browsing,
            ..self
        }
    }

    fn cycle(&mut self) -> CycleOutcome {
        let outcome = self.engine.cycle(&(self.browsing)(), false, None).unwrap();
        assert_eq!(outcome.status, ChainStatus::Ok);
        outcome
    }

    fn view(&mut self) -> View {
        self.engine.forget_view();
        self.cycle().snapshot.unwrap().view
    }
}

fn ready_mac() -> Node {
    let mac = node("Ann's MacBook Pro");
    enable_all_types(&mac.engine);
    seed_mac(&mac);
    open_tab(&mac, MAC_TAB);
    mac
}

fn mac_on_a_relay() -> (Host, Node) {
    let mac = ready_mac();
    let mut host = None;
    mac.engine
        .turn_on_relay(|hash| {
            let started = host.insert(Host::accepting(hash));
            Ok(started.address.clone())
        })
        .unwrap();
    mac_cycles(&mac, 2);
    (host.unwrap(), mac)
}

fn relay_at<'a>(host: &'a Host) -> impl Fn(&[u8]) -> Arc<dyn SyncFolder> + 'a {
    |entropy| {
        let keys = SyncKeys::from_secret(entropy).unwrap();
        Arc::new(RelayFolder::new(&host.address, &keys, Arc::new(Wire)).unwrap())
    }
}

fn paired_mac() -> (tempfile::TempDir, Node) {
    let folder = tempfile::tempdir().unwrap();
    let mac = ready_mac();
    mac.engine
        .turn_on(&folder.path().to_string_lossy())
        .unwrap();
    mac_cycles(&mac, 2);
    (folder, mac)
}

fn sync_id_of(mac: &Node) -> String {
    mac.engine.doc.lock().profiles["default"].sync_id.clone()
}

#[test]
fn the_phone_reads_what_the_macs_rust_sync_wrote() {
    let (folder, mac) = paired_mac();
    reads_all(&mac, Phone::pair(&mac, folder.path(), PHONE));
}

#[test]
fn the_phone_reads_what_the_mac_wrote_through_a_relay() {
    let (host, mac) = mac_on_a_relay();
    reads_all(&mac, Phone::on(&mac, relay_at(&host), SIXTH_PHONE));
}

fn reads_all(mac: &Node, mut phone: Phone) {
    phone.cycle();
    mac_cycles(mac, 1);
    let sent = open_tab(mac, MAC_SENT);
    assert!(
        mac.engine.send_tab(&sent, &phone.id),
        "the Mac offers the phone as a send target"
    );
    mac_cycles(mac, 1);
    let outcome = phone.cycle();
    assert!(
        outcome
            .received
            .iter()
            .any(|r| r.url == MAC_SENT
                && r.from_device_id == mac.engine.published().device_id.unwrap()),
        "send: {:?}",
        outcome.received
    );
    let view = phone.view();
    let me = mac.engine.published().device_id.unwrap();
    let device = view
        .devices
        .iter()
        .find(|d| d.id == me)
        .expect("dev: from the Mac");
    assert_eq!(device.name, "Ann's MacBook Pro");
    assert!(device.can_receive_tabs);
    let profile = view
        .profiles
        .iter()
        .find(|p| p.sync_id == sync_id_of(mac))
        .expect("prof: from the Mac");
    assert!(
        profile
            .device_tabs
            .iter()
            .any(|d| d.device_id == me && d.tabs.iter().any(|t| t.url == MAC_TAB)),
        "tabs: {:?}",
        profile.device_tabs
    );
    assert!(
        profile
            .history
            .iter()
            .any(|h| h.url == MAC_HISTORY && h.visits >= 2.0),
        "h: {:?}",
        profile.history
    );
    let mut stack = profile.bookmarks.clone();
    let mut found = false;
    while let Some(b) = stack.pop() {
        found |= b.url.as_deref() == Some(MAC_BOOKMARK);
        stack.extend(b.children.unwrap_or_default());
    }
    assert!(found, "bm: {:?}", profile.bookmarks);
    let (origin, user, password) = MAC_LOGIN;
    let login = view
        .logins
        .iter()
        .find(|o| o.owner == profile.logins_owner)
        .and_then(|o| {
            o.logins
                .iter()
                .find(|l| l.origin == origin && l.username == user)
        })
        .expect("pws: from the Mac");
    assert_eq!(
        phone
            .engine
            .open_password(&login.sealed, origin, user, &phone.entropy)
            .unwrap()
            .as_str(),
        password
    );
}

#[test]
fn the_macs_rust_sync_applies_what_the_phone_wrote() {
    let (folder, mac) = paired_mac();
    applies_all(&mac, Phone::pair(&mac, folder.path(), OTHER_PHONE));
}

#[test]
fn the_mac_applies_what_the_phone_wrote_through_a_relay() {
    let (host, mac) = mac_on_a_relay();
    applies_all(&mac, Phone::on(&mac, relay_at(&host), SEVENTH_PHONE));
}

fn applies_all(mac: &Node, mut phone: Phone) {
    phone.cycle();
    mac_cycles(mac, 1);
    let view = phone.view();
    let me = mac.engine.published().device_id.unwrap();
    let profile = view
        .profiles
        .iter()
        .find(|p| p.sync_id == sync_id_of(mac))
        .unwrap()
        .clone();
    phone
        .engine
        .send(
            PHONE_SENT,
            "Phone sent",
            &me,
            &profile.sync_id,
            "phonesendaaaaaaaaaaaaaaaaa",
            None,
        )
        .unwrap();
    assert!(
        phone
            .engine
            .add_bookmark(PHONE_BOOKMARK, "Phone bookmark", &profile.sync_id)
            .unwrap()
    );
    let (origin, user, password) = PHONE_LOGIN;
    let sealed = phone
        .engine
        .seal_password(password, origin, user, &phone.entropy)
        .unwrap();
    phone
        .engine
        .save_login(
            &profile.logins_owner,
            origin,
            user,
            &sealed,
            &profile.sync_id,
        )
        .unwrap();
    phone.cycle();
    phone.cycle();
    mac_cycles(mac, 3);

    let published = mac.engine.published();
    assert!(
        published.view.devices.iter().any(|d| d.id == phone.id),
        "dev: {:?}",
        published.view.devices
    );
    let remote = &published.view.remote_tabs[&ProfileId::default_profile()];
    assert!(
        remote
            .iter()
            .any(|d| d.device_id == phone.id && d.tabs.iter().any(|t| t.url == PHONE_TAB)),
        "tabs: {remote:?}"
    );
    let state = mac.store.snapshot();
    assert!(
        state.tabs.values().any(|t| t.url == PHONE_SENT),
        "send: the Mac opened the sent tab"
    );
    let calls = mac.fake.calls.lock().clone();
    assert!(
        calls.iter().any(
            |(name, args)| name == "ac_history_add" && args.to_string().contains(PHONE_HISTORY)
        ),
        "h: {:?}",
        calls.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    let engine = state.engine_profile(&ProfileId::default_profile());
    assert!(
        state.bookmarks[&engine].find_url(PHONE_BOOKMARK).is_some(),
        "bm: the Mac applied the phone's bookmark"
    );
    let logins = mac.data.lock().logins.clone();
    assert!(
        logins
            .iter()
            .any(|(o, u, p)| o == origin && u == user && p == password),
        "pws: {:?}",
        logins.iter().map(|(o, u, _)| (o, u)).collect::<Vec<_>>()
    );
}

#[test]
fn a_phone_that_knows_nothing_of_places_still_takes_the_page() {
    let (folder, mac) = paired_mac();
    let mut phone = Phone::pair(&mac, folder.path(), THIRD_PHONE);
    phone.cycle();
    mac_cycles(&mac, 1);
    let tab = open_tab(&mac, MAC_SENT);
    let page = SentPage {
        place: Some(Place {
            scrolled: 900,
            room: 4_000,
            line: "Call me Ishmael. Some years ago".into(),
            seconds: 61,
        }),
        ..SentPage::of(&mac.store.snapshot(), &tab).unwrap()
    };
    let to = SendTo::Device(THIRD_PHONE.into());
    let queued = mac.engine.send_page_if(&page, &to, None, || true);
    assert_eq!(queued, vec![THIRD_PHONE.to_owned()]);
    mac_cycles(&mac, 1);
    let outcome = phone.cycle();
    let received: Vec<&str> = outcome.received.iter().map(|r| r.url.as_str()).collect();
    assert_eq!(received, [MAC_SENT]);
}

#[test]
fn a_phone_that_knows_nothing_of_notes_leaves_them_for_the_next_computer() {
    let (folder, mac) = paired_mac();
    let notes = tempfile::tempdir().unwrap();
    let share = |name: &str, node: &Node| {
        let items = Arc::new(Items::new(&notes.path().join(name), name));
        node.engine.share_items(items.clone());
        items.open("notes-chat", |_| {}).unwrap()
    };
    let here = share("mac", &mac);
    here.put("one", json!("Milk"), None, now_ms()).unwrap();
    mac_cycles(&mac, 2);
    let mut phone = Phone::pair(&mac, folder.path(), NINTH_PHONE);
    for _ in 0..3 {
        phone.cycle();
        mac_cycles(&mac, 1);
    }
    let next = node("Office Mac mini");
    let there = share("next", &next);
    let words = mac.engine.recovery_words().unwrap().join(" ");
    let path = folder.path().to_string_lossy();
    next.engine.enter_phrase(&path, &words).unwrap();
    mac_cycles(&next, 2);
    assert_eq!(there.get("one").unwrap().value, json!("Milk"));
    assert_eq!(here.list().len(), 1);
}

#[test]
fn a_phone_that_knows_nothing_of_scheduled_pages_keeps_them_and_opens_none() {
    let (folder, mac) = paired_mac();
    let home = ProfileId::default_profile();
    let opens = ardia_state::schedule::WallTime::parse("2099-01-02T06:00").unwrap();
    let page = PageToOpen {
        url: MAC_SENT.into(),
        title: "Morning".into(),
        opens,
        to: None,
    };
    assert!(mac.engine.schedule_page(&home, None, page));
    mac_cycles(&mac, 2);
    let mut phone = Phone::pair(&mac, folder.path(), FOURTH_PHONE);
    for _ in 0..3 {
        let outcome = phone.cycle();
        assert!(outcome.received.is_empty(), "{:?}", outcome.received);
        mac_cycles(&mac, 1);
    }
    let view = mac.engine.published().view;
    assert_eq!(view.scheduled[&home].len(), 1, "the phone deleted nothing");
    let target = view.send_targets[&home]
        .iter()
        .find(|d| d.id == FOURTH_PHONE);
    assert!(!target.unwrap().opens_schedules);
}

#[test]
fn a_page_scheduled_on_a_phone_or_a_mac_is_listed_moved_and_canceled_on_both() {
    let (folder, mac) = paired_mac();
    let home = ProfileId::default_profile();
    let mut phone = Phone::pair(&mac, folder.path(), EIGHTH_PHONE).able();
    phone.cycle();
    mac_cycles(&mac, 1);
    let (profile, now) = (
        sync_id_of(&mac),
        LocalTime {
            ms: now_ms(),
            utc_offset_seconds: 0,
        },
    );
    let page = |url: &str, to: Option<Vec<String>>| PageToOpen {
        url: url.into(),
        title: "Morning".into(),
        opens: ardia_state::schedule::WallTime::parse("2099-01-02T06:00").unwrap(),
        to,
    };
    assert!(
        mac.engine
            .schedule_page(&home, None, page(MAC_SENT, Some(vec![phone.id.clone()])))
    );
    mac_cycles(&mac, 2);
    phone.cycle();
    let [from_mac] = phone.engine.scheduled(now).unwrap().try_into().unwrap();
    assert_eq!(
        (from_mac.url.as_str(), from_mac.opens.as_str()),
        (MAC_SENT, "2099-01-02T06:00")
    );
    assert!(from_mac.is_for_here && !from_mac.is_due);
    let target = mac.engine.published().view.send_targets[&home].clone();
    assert!(
        target
            .iter()
            .any(|d| d.id == EIGHTH_PHONE && d.opens_schedules)
    );

    let moved = PageToSchedule {
        key: from_mac.key.clone(),
        is_new: false,
        profile_sync_id: profile.clone(),
        url: from_mac.url,
        title: from_mac.title,
        opens: "2099-01-02T08:30".into(),
        to: from_mac.to,
    };
    phone.engine.schedule(&moved).unwrap();
    phone.cycle();
    mac_cycles(&mac, 2);
    let on_the_mac = mac.engine.published().view.scheduled[&home].clone();
    assert_eq!(on_the_mac.len(), 1);
    assert_eq!(on_the_mac[0].key, from_mac.key);
    assert_eq!(on_the_mac[0].page.opens.to_string(), "2099-01-02T08:30");
    assert!(mac.engine.cancel_schedule(&home, &from_mac.key));
    mac_cycles(&mac, 2);
    phone.cycle();
    assert!(phone.engine.scheduled(now).unwrap().is_empty());

    let own = PageToSchedule {
        key: "0b0e7a52-1111-4111-8111-000000000001".into(),
        is_new: true,
        profile_sync_id: profile.clone(),
        url: PHONE_SENT.into(),
        title: "Evening".into(),
        opens: "2099-01-02T18:00".into(),
        to: None,
    };
    phone.engine.schedule(&own).unwrap();
    phone.cycle();
    mac_cycles(&mac, 2);
    let on_the_mac = mac.engine.published().view.scheduled[&home].clone();
    let [on_the_mac] = on_the_mac.try_into().unwrap();
    assert_eq!(on_the_mac.page.url, PHONE_SENT);
    assert_eq!(
        (on_the_mac.page.from.as_str(), &on_the_mac.page.to),
        (EIGHTH_PHONE, &None)
    );
    phone
        .engine
        .cancel_schedule(&on_the_mac.key, &profile)
        .unwrap();
    phone.cycle();
    mac_cycles(&mac, 2);
    let left = mac.engine.published().view.scheduled;
    assert!(left.get(&home).is_none_or(Vec::is_empty), "{left:?}");
}

#[test]
fn a_phone_is_never_asked_to_close_a_tab_and_keeps_requests_between_computers() {
    let (folder, mac) = paired_mac();
    let home = ProfileId::default_profile();
    let mut phone = Phone::pair(&mac, folder.path(), COMMANDED_PHONE);
    phone.cycle();
    mac_cycles(&mac, 2);
    let pages = [MAC_SENT.to_owned()];
    let key = crate::commands::new_key();
    let is_asked = mac
        .engine
        .send_command(&home, COMMANDED_PHONE, Verb::Close, &pages, key);
    assert!(!is_asked);
    let key = crate::commands::new_key();
    {
        let mut doc = mac.engine.doc.lock();
        let scope = profile_scope(&doc.profiles[home.as_str()].sync_id);
        let command = Command {
            to: "ELSEWHERE".into(),
            from: doc.device_id.clone().unwrap(),
            at: now_ms(),
            verb: Verb::Close,
            pages: pages.to_vec(),
            answer: None,
        };
        let mut waiting = commands::waiting(&doc, &scope);
        waiting.ask(key.clone(), command);
        commands::keep(&waiting, &mut doc, &scope);
    }
    mac_cycles(&mac, 1);
    for _ in 0..3 {
        assert!(phone.cycle().received.is_empty());
        mac_cycles(&mac, 1);
    }
    let inner = mac.engine.inner.lock();
    let kept = inner.scopes.values();
    let mut kept = kept.flat_map(|scope| scope.visible(COMMAND));
    assert_eq!(kept.next().map(|(at, _)| at), Some(key));
    assert_eq!(kept.count(), 0, "the phone deleted and added nothing");
}

#[test]
fn a_phone_that_knows_nothing_of_sent_texts_keeps_them_and_is_not_offered() {
    let (folder, mac) = paired_mac();
    let home = ProfileId::default_profile();
    let mut phone = Phone::pair(&mac, folder.path(), FIFTH_PHONE);
    phone.cycle();
    mac_cycles(&mac, 2);
    let only_phone = SendTo::Device(FIFTH_PHONE.into());
    assert_eq!(
        mac.engine.send_text(&home, "Bring milk", &only_phone),
        Err(DropProblem::NoDevice)
    );
    {
        let mut doc = mac.engine.doc.lock();
        let scope = profile_scope(&doc.profiles[home.as_str()].sync_id);
        let keys = mac.engine.keys.keys().unwrap();
        assert!(
            mac.engine
                .drops
                .shelf
                .texts(&keys)
                .keep("milk", "Bring milk")
        );
        let mut ledger = Ledger::of_doc(&doc, &scope);
        ledger.queue_text("milk", &["ELSEWHERE".into()], now_ms());
        ledger.store_in(&mut doc, &scope);
    }
    mac_cycles(&mac, 1);
    for _ in 0..3 {
        assert!(phone.cycle().received.is_empty());
        mac_cycles(&mac, 1);
    }
    let inner = mac.engine.inner.lock();
    let kept = inner.scopes.values().flat_map(|scope| scope.visible(DROP));
    assert_eq!(kept.count(), 1, "the phone deleted nothing");
}
