use ardia_state::pick_up::pick_up;
use ardia_state::settings::SettingsPatch;
use ardia_state::sync_api::{DeviceKind, RemoteTabs};

use super::*;

const USED_PHONE: &str = "iphonemmmmmmmmmmmmmmmmmmmm";
const USED_PHONE_ON_A_RELAY: &str = "iphonennnnnnnnnnnnnnnnnnnn";
const BEHIND: &str = "https://opened-behind.example/";

fn used_browsing() -> LocalBrowsing {
    let mut browsing = phone_browsing();
    let tabs = browsing.tabs.as_mut().unwrap();
    let behind = LocalTabRecord {
        url: BEHIND.into(),
        last_active_ms: now_ms() + 1_000,
        ..tabs[0].clone()
    };
    tabs[0].used_at_ms = Some(now_ms());
    tabs.push(behind);
    LocalBrowsing {
        tells_use: true,
        ..browsing
    }
}

fn listed(mac: &Node, phone: &Phone) -> Vec<RemoteTabs> {
    let lists = mac.engine.published().view.remote_tabs;
    let lists = lists[&ProfileId::default_profile()].iter();
    lists
        .filter(|list| list.device_id == phone.id)
        .cloned()
        .collect()
}

fn offered(mac: &Node, phone: &Phone) -> Option<(DeviceKind, String)> {
    let state = mac.store.snapshot();
    let window = state.main_window_for(Some(&ProfileId::default_profile()))?;
    let offer = pick_up(&state, window, &listed(mac, phone), now_ms())?;
    Some((offer.kind, offer.url))
}

fn a_page_is_offered_both_ways(mac: &Node, mut phone: Phone) {
    phone.cycle();
    mac_cycles(mac, 2);
    assert_eq!(
        listed(mac, &phone)[0].used_at,
        None,
        "an older phone tells nothing"
    );
    assert_eq!(offered(mac, &phone), None);

    phone.browsing = used_browsing;
    phone.cycle();
    mac_cycles(mac, 1);
    let list = listed(mac, &phone).remove(0);
    let used = list.used_at.expect("a time");
    assert!((0..=61_000).contains(&(now_ms() - used)), "{used}");
    let pages: Vec<&str> = list.tabs.iter().map(|tab| tab.url.as_str()).collect();
    assert_eq!(pages, [PHONE_TAB, BEHIND]);
    assert_eq!(
        offered(mac, &phone),
        Some((DeviceKind::Phone, PHONE_TAB.into()))
    );

    let mac_id = mac.engine.doc.lock().device_id.clone().unwrap();
    let there = |view: &View| {
        let lists = view
            .profiles
            .iter()
            .flat_map(|profile| &profile.device_tabs);
        let mut lists = lists.filter(|list| list.device_id == mac_id);
        lists
            .next()
            .map(|list| (list.tabs[0].url.clone(), list.used_at))
    };
    let view = phone.view();
    assert_eq!(view.continues, None, "nobody changed the setting");
    let (page, used) = there(&view).expect("the Mac's tabs");
    assert_eq!(page, MAC_TAB);
    assert!((0..=600_000).contains(&(now_ms() - used.expect("a time"))));

    mac.store
        .dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("continueFromDevices", false),
            from_sync: false,
        })
        .unwrap();
    mac_cycles(mac, 2);
    let view = phone.view();
    assert_eq!(view.continues, Some(false));
    assert_eq!(there(&view), Some((MAC_TAB.into(), None)));

    phone.browsing = phone_browsing;
    phone.cycle();
    mac_cycles(mac, 1);
    assert_eq!(listed(mac, &phone)[0].used_at, None);
}

#[test]
fn a_mac_and_a_phone_offer_each_other_the_page_used_last() {
    let (folder, mac) = paired_mac();
    let phone = Phone::pair(&mac, folder.path(), USED_PHONE);
    a_page_is_offered_both_ways(&mac, phone);
}

#[test]
fn a_mac_and_a_phone_offer_each_other_the_page_used_last_through_a_relay() {
    let (host, mac) = mac_on_a_relay();
    let phone = Phone::on(&mac, relay_at(&host), USED_PHONE_ON_A_RELAY);
    a_page_is_offered_both_ways(&mac, phone);
}
