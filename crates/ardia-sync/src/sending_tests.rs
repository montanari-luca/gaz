use ardia_state::sync_api::SendTo;
use ardia_state::{ProfileId, TabId};
use serde_json::Value;

use super::adapters::SEND;
use super::adapters::tabs::{Place, SentPage, send_record};
use super::tests::{Mac, add_tab, cycle, mac, paired, pstr};

fn three() -> (tempfile::TempDir, Mac, Mac, Mac) {
    let (folder, a, b) = paired();
    let c = mac("ThinkPad");
    let path = pstr(folder.path());
    c.engine.enter_phrase(&path, &a.words()).unwrap();
    cycle(&[&c, &a, &b, &c, &a, &b]);
    (folder, a, b, c)
}

fn showing(mac: &Mac, url: &str) -> usize {
    let state = mac.store.snapshot();
    state.tabs.values().filter(|t| t.url == url).count()
}

fn send_everywhere(mac: &Mac, tab: &TabId) -> Vec<String> {
    let page = SentPage::of(&mac.store.snapshot(), tab).unwrap();
    let to = SendTo::AllDevices;
    mac.engine.send_page_if(&page, &to, None, || true)
}

fn live_sends(mac: &Mac) -> usize {
    let inner = mac.engine.inner.lock();
    let scopes = inner.scopes.values();
    scopes.map(|scope| scope.visible(SEND).len()).sum()
}

#[test]
fn a_tab_sent_to_all_devices_opens_once_on_each_and_never_on_its_own() {
    let (_folder, a, b, c) = three();
    let url = "https://example.com/everywhere";
    let tab = add_tab(&a, url);
    let mut queued = send_everywhere(&a, &tab);
    queued.sort();
    let mut others = vec![b.dev_id(), c.dev_id()];
    others.sort();
    assert_eq!(queued, others, "every other device, and not this one");
    cycle(&[&a, &b, &c, &a, &b, &c, &a, &b, &c]);
    assert_eq!(
        (showing(&a, url), showing(&b, url), showing(&c, url)),
        (1, 1, 1)
    );
    assert_eq!(
        (live_sends(&a), live_sends(&b), live_sends(&c)),
        (0, 0, 0),
        "each device removed its own record"
    );
}

#[test]
fn one_device_that_is_away_keeps_only_its_own_copy_waiting() {
    let (_folder, a, b, c) = three();
    let url = "https://example.com/away";
    let tab = add_tab(&a, url);
    let queued = send_everywhere(&a, &tab);
    assert_eq!(queued.len(), 2);
    cycle(&[&a, &b, &a, &b, &a]);
    assert_eq!((showing(&b, url), live_sends(&a)), (1, 1));
    cycle(&[&c, &a, &c, &a, &b]);
    assert_eq!(
        (showing(&b, url), showing(&c, url), live_sends(&a)),
        (1, 1, 0)
    );
}

#[test]
fn a_page_that_cannot_be_sent_goes_to_no_device() {
    let (_folder, a, _b, _c) = three();
    for url in ["file:///etc/hosts", "ardia://settings"] {
        let tab = add_tab(&a, url);
        let queued = send_everywhere(&a, &tab);
        assert!(queued.is_empty(), "{url}");
    }
    let targets = &a.engine.published().view.send_targets;
    assert_eq!(targets[&ProfileId::default_profile()].len(), 2);
}

fn a_place() -> Place {
    Place {
        scrolled: 1_200,
        room: 6_000,
        line: "It was the best of times, it was the worst of times".into(),
        seconds: 95,
    }
}

#[test]
fn a_place_travels_with_the_tab_and_a_tab_without_one_writes_the_old_record() {
    let (_folder, a, b) = paired();
    let to = SendTo::Device(b.dev_id());
    let tab = add_tab(&a, "https://example.com/story");
    let plain = SentPage::of(&a.store.snapshot(), &tab).unwrap();
    assert_eq!(plain.place, None, "only a reading of the page adds one");
    let kept = SentPage {
        url: "https://example.com/kept".into(),
        place: Some(a_place()),
        ..plain.clone()
    };
    for page in [&plain, &kept] {
        assert_eq!(a.engine.send_page_if(page, &to, None, || true).len(), 1);
    }
    cycle(&[&a]);
    let mut records = a.engine.sends_seen().unwrap();
    records.sort_by_key(|r| r["u"] != plain.url.as_str());
    let keys =
        |record: &Value| -> Vec<String> { record.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(keys(&records[0]), ["u", "t", "to", "from", "at"]);
    assert_eq!(keys(&records[1]), ["u", "t", "to", "from", "at", "pl"]);
    assert_eq!(
        send_record(Some(&records[1])).unwrap().place,
        Some(a_place())
    );
    cycle(&[&b]);
    assert_eq!((showing(&b, &plain.url), showing(&b, &kept.url)), (1, 1));
}
