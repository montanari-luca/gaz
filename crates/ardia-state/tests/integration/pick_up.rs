use ardia_state::actions::{Action, NewTab};
use ardia_state::pick_up::{OFFERED_FOR_MS, pick_up};
use ardia_state::settings::SettingsPatch;
use ardia_state::sync_api::{DeviceKind, RemoteTab, RemoteTabs};
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, BrowserStore, IdGen, ProfileId, WindowId};

const STORY: &str = "https://story.example/";
const OTHER: &str = "https://other.example/";
const MINUTE: i64 = 60_000;

struct Here {
    store: BrowserStore,
    window: WindowId,
}

impl Here {
    fn new(kind: WindowKind) -> Self {
        let store = BrowserStore::in_memory(BrowserState::default(), IdGen::with_launch("pick"));
        let window = store
            .dispatch(Action::OpenWindow {
                kind,
                profile: (kind == WindowKind::Main).then(ProfileId::default_profile),
                url: Some(OTHER.into()),
                frame: None,
            })
            .expect("a window")
            .window
            .expect("its id");
        Here { store, window }
    }

    fn offered(&self, devices: &[RemoteTabs], now: i64) -> Option<String> {
        let offer = pick_up(&self.store.snapshot(), &self.window, devices, now)?;
        Some(format!("{} {}", offer.device, offer.url))
    }
}

fn device(name: &str, used_at: Option<i64>, pages: &[&str]) -> RemoteTabs {
    let page = |url: &&str| RemoteTab {
        url: (*url).to_owned(),
        title: "A page".into(),
    };
    RemoteTabs {
        device_id: name.to_uppercase(),
        name: name.into(),
        kind: DeviceKind::Mac,
        tabs: pages.iter().map(page).collect(),
        used_at,
        ..RemoteTabs::default()
    }
}

#[test]
fn only_the_device_used_last_and_only_a_few_minutes_ago_is_offered() {
    let here = Here::new(WindowKind::Main);
    let now = ardia_state::store::now_ms() + 60 * MINUTE;
    for ago in -10..=40 {
        let used = now - ago * MINUTE;
        let offered = here.offered(&[device("Studio", Some(used), &[STORY, OTHER])], now);
        let expected = (-2..=OFFERED_FOR_MS / MINUTE).contains(&ago);
        assert_eq!(offered.is_some(), expected, "{ago} minutes ago");
    }
    let (sooner, later) = (now - 9 * MINUTE, now - 3 * MINUTE);
    let laptop = device("Laptop", Some(sooner), &[OTHER]);
    let studio = device("Studio", Some(later), &[STORY, OTHER]);
    let unknown = device("Phone", None, &[OTHER]);
    let all = [laptop, studio, unknown.clone()];
    assert_eq!(here.offered(&all, now), Some(format!("Studio {STORY}")));
    assert_eq!(here.offered(&[unknown], now), None);
    let local = device("Studio", Some(later), &["file:///etc/hosts", STORY]);
    assert_eq!(here.offered(&[local], now), None);
}

#[test]
fn a_private_window_and_the_switch_turned_off_offer_nothing() {
    let now = ardia_state::store::now_ms();
    let studio = [device("Studio", Some(now), &[STORY])];
    assert_eq!(Here::new(WindowKind::Incognito).offered(&studio, now), None);
    let here = Here::new(WindowKind::Main);
    assert!(here.offered(&studio, now).is_some());
    here.store
        .dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("continueFromDevices", false),
            from_sync: false,
        })
        .expect("the switch");
    assert_eq!(here.offered(&studio, now), None);
}

#[test]
fn a_page_used_here_since_is_not_offered_and_an_older_copy_here_is() {
    let here = Here::new(WindowKind::Main);
    let window = here.window.clone();
    let tab = NewTab {
        url: Some(STORY.into()),
        ..NewTab::default()
    };
    here.store
        .dispatch(Action::NewTab { window, tab })
        .expect("a tab");
    let now = ardia_state::store::now_ms();
    let before = device("Studio", Some(now - 5 * MINUTE), &[STORY]);
    let after = device("Studio", Some(now + MINUTE), &[STORY]);
    let older = device("Laptop", Some(now - 9 * MINUTE), &[OTHER]);
    assert_eq!(here.offered(std::slice::from_ref(&before), now), None);
    assert_eq!(here.offered(&[before, older], now), None, "no older device");
    assert!(here.offered(&[after], now).is_some());
}
