use ardia_state::ProfileId;
use ardia_state::schedule::{PageToOpen, SCHEDULE, ScheduledPage, WallTime};
use serde_json::{Value, json};

use super::adapters::DEVICE;
use super::tests::{Mac, cycle, mac, paired, pstr};

const URL: &str = "https://example.com/morning";

fn wall(text: &str) -> WallTime {
    WallTime::parse(text).unwrap()
}

fn page(opens: &str, to: Option<Vec<String>>) -> PageToOpen {
    PageToOpen {
        url: URL.into(),
        title: "Morning".into(),
        opens: wall(opens),
        to,
    }
}

fn home() -> ProfileId {
    ProfileId::default_profile()
}

fn listed(mac: &Mac) -> Vec<ScheduledPage> {
    let scheduled = mac.engine.published().view.scheduled;
    scheduled.get(&home()).cloned().unwrap_or_default()
}

fn records(mac: &Mac) -> Vec<(String, Value)> {
    let inner = mac.engine.inner.lock();
    let scopes = inner.scopes.values();
    scopes
        .flat_map(|scope| scope.visible(SCHEDULE))
        .collect::<Vec<_>>()
}

fn waiting(mac: &Mac) -> bool {
    mac.engine.doc.lock().extra.contains_key("schedules")
}

#[test]
fn a_scheduled_page_is_listed_at_once_and_on_every_device_until_one_cancels_it() {
    let (_folder, a, b) = paired();
    assert!(
        a.engine
            .schedule_page(&home(), None, page("2099-01-02T06:00", None))
    );
    let [only] = listed(&a).try_into().expect("one page");
    assert_eq!(
        (only.page.opens, only.page.to),
        (wall("2099-01-02T06:00"), None)
    );
    assert!(waiting(&a));
    cycle(&[&a, &b, &a]);
    assert!(!waiting(&a), "a published page isn't kept waiting");
    let [(key, record)] = records(&b).try_into().expect("one record");
    let made_at = record["at"].clone();
    assert_eq!(
        record,
        json!({
            "u": URL, "t": "Morning", "w": "2099-01-02T06:00", "from": a.dev_id(), "at": made_at
        })
    );
    assert_eq!(listed(&b), listed(&a));

    let later = page("2099-01-02T08:30", Some(vec![b.dev_id()]));
    assert!(b.engine.schedule_page(&home(), Some(&key), later));
    assert_eq!(listed(&b).len(), 1, "an edit keeps the same page");
    cycle(&[&b, &a, &b]);
    let [edited] = listed(&a).try_into().expect("one page");
    assert_eq!(edited.key, key);
    assert_eq!(edited.page.opens, wall("2099-01-02T08:30"));
    assert!(edited.page.is_for(&b.dev_id()) && !edited.page.is_for(&a.dev_id()));

    assert!(a.engine.cancel_schedule(&home(), &key));
    assert!(listed(&a).is_empty());
    cycle(&[&a, &b, &a]);
    assert!(listed(&b).is_empty() && records(&a).is_empty() && !waiting(&a));
    let again = page("2099-01-02T09:00", None);
    assert!(!b.engine.schedule_page(&home(), Some(&key), again));
    assert!(!b.engine.cancel_schedule(&home(), &key));
}

#[test]
fn a_page_canceled_before_it_was_published_leaves_nothing_behind() {
    let (_folder, a, b) = paired();
    assert!(
        a.engine
            .schedule_page(&home(), None, page("2099-01-02T06:00", None))
    );
    let key = listed(&a)[0].key.clone();
    assert!(a.engine.cancel_schedule(&home(), &key));
    cycle(&[&a, &b, &a]);
    assert!(records(&a).is_empty() && records(&b).is_empty() && !waiting(&a));
}

#[test]
fn a_page_that_cannot_open_or_has_nowhere_to_open_is_not_scheduled() {
    let (_folder, a, _b) = paired();
    for url in ["file:///etc/hosts", "ardia://settings", "javascript:1"] {
        let page = PageToOpen {
            url: url.into(),
            ..page("2099-01-02T06:00", None)
        };
        assert!(!a.engine.schedule_page(&home(), None, page), "{url}");
    }
    let nowhere = page("2099-01-02T06:00", Some(Vec::new()));
    assert!(!a.engine.schedule_page(&home(), None, nowhere));
    let private = ProfileId::new("incognito:default");
    assert!(
        !a.engine
            .schedule_page(&private, None, page("2099-01-02T06:00", None))
    );
    let alone = mac("Alone");
    assert!(
        !alone
            .engine
            .schedule_page(&home(), None, page("2099-01-02T06:00", None))
    );
}

#[test]
fn a_page_long_past_is_deleted_and_one_this_version_cannot_read_is_left_alone() {
    let (_folder, a, b) = paired();
    let now = WallTime::at(super::now_ms(), 0);
    let ago = |days: i64| WallTime::on(now.day() - days, 0).to_string();
    let from = |device: &str, opens: String| json!({ "u": URL, "t": "", "w": opens, "from": device, "at": 1 });
    let written = [
        ("sched:own-week", from(&a.dev_id(), ago(7))),
        ("sched:own-old", from(&a.dev_id(), ago(10))),
        ("sched:gone-month", from("gone", ago(29))),
        ("sched:gone-old", from("gone", ago(32))),
        (
            "sched:newer",
            json!({ "u": URL, "w": { "every": "monday" } }),
        ),
    ];
    {
        let mut doc = a.engine.doc.lock();
        let scope = super::adapters::schedules::linked_scope(&doc, &home()).unwrap();
        let edits: serde_json::Map<String, Value> = written
            .into_iter()
            .map(|(key, record)| (key.to_owned(), record))
            .collect();
        doc.extra
            .insert("schedules".into(), json!({ scope: edits }));
    }
    cycle(&[&a, &b, &a, &b, &a]);
    let kept = ["sched:gone-month", "sched:newer", "sched:own-week"];
    for mac in [&a, &b] {
        let mut keys: Vec<String> = records(mac).into_iter().map(|(key, _)| key).collect();
        keys.sort();
        assert_eq!(keys, kept);
        assert_eq!(listed(mac).len(), 2, "an unreadable one isn't listed");
    }
}

#[test]
fn a_device_says_what_it_takes_and_the_others_see_it() {
    let (_folder, a, b) = paired();
    let targets = &a.engine.published().view.send_targets[&home()];
    assert!(targets.len() == 1 && targets[0].opens_schedules && targets[0].takes_drops);
    let inner = b.engine.inner.lock();
    let devices = inner.scopes[super::APP_SCOPE].visible(DEVICE);
    assert_eq!(devices.len(), 2);
    for record in devices.values() {
        assert_eq!(record["f"], json!(["send", "sched", "drop", "cmd"]));
    }
}

#[test]
fn a_new_device_gets_the_pages_still_to_come() {
    let (folder, a, b) = paired();
    assert!(
        a.engine
            .schedule_page(&home(), None, page("2099-01-02T06:00", None))
    );
    cycle(&[&a, &b]);
    let c = mac("ThinkPad");
    c.engine
        .enter_phrase(&pstr(folder.path()), &a.words())
        .unwrap();
    cycle(&[&c, &a, &c]);
    assert_eq!(listed(&c), listed(&a));
    assert_eq!(listed(&c).len(), 1);
}
