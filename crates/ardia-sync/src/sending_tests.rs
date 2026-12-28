use ardia_state::ProfileId;
use ardia_state::sync_api::SendTo;

use super::adapters::SEND;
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
    let mut queued = a
        .engine
        .send_tab_if(&tab, &SendTo::AllDevices, None, || true);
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
    let queued = a
        .engine
        .send_tab_if(&tab, &SendTo::AllDevices, None, || true);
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
        let queued = a
            .engine
            .send_tab_if(&tab, &SendTo::AllDevices, None, || true);
        assert!(queued.is_empty(), "{url}");
    }
    let targets = &a.engine.published().view.send_targets;
    assert_eq!(targets[&ProfileId::default_profile()].len(), 2);
}
