use std::path::{Path, PathBuf};
use std::sync::Arc;

use ardia_mobile_store::{OpenRequest, TabAction, TabOrigin, now_ms};
use ardia_mobile_sync::LocalBrowsing;
use ardia_mobile_sync::companion::Abilities;
use ardia_mobile_sync::engine::{Enclosure, ParcelToSend};
use ardia_sync_protocol::drops::DropProblem;
use serde_json::{Value, json};

use super::*;
use crate::tests::{config, mac_folder, path_text, phone_browsing, sync_entropy};

const PROFILE: &str = "personalaaaaaaaaaaaaaaaa";
const DAY_MS: i64 = 86_400_000;

struct Phone {
    dir: tempfile::TempDir,
    core: Arc<Core>,
    device_id: String,
    session: Arc<SyncSession>,
}

fn able() -> LocalBrowsing {
    LocalBrowsing {
        can: Abilities {
            takes_drops: true,
            takes_commands: true,
            ..Abilities::default()
        },
        ..phone_browsing()
    }
}

impl Phone {
    async fn new(shared: &Path, entropy: &[u8]) -> Phone {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| path_text(&dir.path().join(name));
        for name in ["Local", "Group"] {
            std::fs::create_dir_all(at(name)).unwrap();
        }
        let store = sync_store_at(at("Local")).unwrap();
        let device_id = sync_new_device_id().unwrap();
        sync_prepare_fresh(Arc::clone(&store), device_id.clone(), Vec::new()).unwrap();
        let group = dir.path().join("Group");
        let core = Core::open(config(dir.path(), Some(&group))).await.unwrap();
        let start = SyncStart {
            device_id: device_id.clone(),
            secret: entropy.to_vec(),
            folder_identity: "file:///shared/".to_owned(),
            chain_seen: false,
            parcels: Some(ParcelPlaces {
                shelf: at("Local"),
                downloads: at("Downloads"),
            }),
        };
        let folder = sync_folder_at(path_text(shared)).unwrap();
        let session = core.start_sync(start, folder, store).await.unwrap().session;
        Phone {
            dir,
            core,
            device_id,
            session,
        }
    }

    async fn cycle(&self) -> SyncCycle {
        self.session.cycle(able(), false, None).await.unwrap()
    }

    fn handed(&self) -> PathBuf {
        self.dir.path().join("Group").join("Parcels")
    }

    fn hand_over(&self, id: &str, letter: &Value, content: &[u8]) {
        let folder = self.handed().join(id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("parcel.json"), letter.to_string()).unwrap();
        std::fs::write(folder.join("content"), content).unwrap();
    }

    fn left(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.handed()).into_iter().flatten();
        let names = entries.map(|entry| entry.unwrap().file_name());
        let mut names: Vec<_> = names.map(|name| name.into_string().unwrap()).collect();
        names.sort();
        names
    }
}

fn letter(is_text: bool) -> Value {
    json!({ "v": 1, "isText": is_text, "name": "Photo.heic", "createdMs": now_ms() })
}

struct Pair {
    _shared: tempfile::TempDir,
    one: Phone,
    two: Phone,
}

impl Pair {
    async fn new(seed: u8) -> Pair {
        let shared = tempfile::tempdir().unwrap();
        let entropy = sync_entropy(seed);
        mac_folder(shared.path(), &entropy);
        let one = Phone::new(shared.path(), &entropy).await;
        let two = Phone::new(shared.path(), &entropy).await;
        Pair {
            _shared: shared,
            one,
            two,
        }
    }

    async fn meet(&self) {
        for phone in [&self.one, &self.two, &self.one] {
            phone.cycle().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_share_sheet_leaves_is_sent_once_and_cleared_away() {
    let pair = Pair::new(21).await;
    let phone = &pair.one;
    phone.hand_over("0001-text", &letter(true), "Bring milk".as_bytes());
    let waiting = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!((waiting.sent, waiting.waiting), (0, 1));
    assert_eq!(phone.left(), ["0001-text"]);
    pair.meet().await;

    let sent = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!((sent.sent, sent.waiting), (1, 0));
    assert_eq!((phone.left(), sent.problems), (Vec::new(), Vec::new()));
    phone.hand_over("0001-text", &letter(true), "Bring milk".as_bytes());
    phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!(phone.left(), Vec::<String>::new());
    phone.cycle().await;
    let arrived = pair.two.cycle().await.texts;
    let [text] = arrived.as_slice() else {
        panic!("{arrived:?}");
    };
    assert_eq!(text.text, "Bring milk");
    let [profile] = pair
        .two
        .session
        .parcels()
        .await
        .unwrap()
        .try_into()
        .unwrap();
    assert!(!profile.takes_files);
    let [item] = profile.items.try_into().unwrap();
    assert_eq!(
        (&item.id, item.text.as_deref(), item.stage),
        (&text.key, Some("Bring milk"), ParcelStage::Here)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_damaged_old_or_forged_hand_over_sends_nothing() {
    let pair = Pair::new(22).await;
    pair.meet().await;
    let phone = &pair.one;
    let changed = |key: &str, value: Value| {
        let mut letter = letter(true);
        letter[key] = value;
        letter
    };
    phone.hand_over("a", &json!("nothing"), b"x");
    phone.hand_over("b", &changed("v", json!(2)), b"x");
    phone.hand_over("c", &changed("to", json!(["mac\n"])), b"x");
    phone.hand_over("d", &changed("spaceId", json!("a\nb")), b"x");
    phone.hand_over("e", &letter(true), &[0xff, 0xfe]);
    let old = now_ms() - 8 * DAY_MS;
    phone.hand_over("f", &changed("createdMs", json!(old)), b"x");
    phone.hand_over("g", &letter(true), b"");
    phone.hand_over("h", &letter(false), b"a photo");
    phone.hand_over(".half-made", &letter(true), b"x");
    #[cfg(unix)]
    {
        let secret = phone.dir.path().join("secret");
        std::fs::write(&secret, "secret").unwrap();
        phone.hand_over("i", &letter(true), b"x");
        let content = phone.handed().join("i").join("content");
        std::fs::remove_file(&content).unwrap();
        std::os::unix::fs::symlink(&secret, content).unwrap();
    }
    let report = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!((report.sent, report.waiting), (0, 0));
    assert_eq!(
        report.problems,
        [DropProblem::Unreadable, DropProblem::NeedsRelay]
    );
    assert_eq!(phone.left(), [".half-made"]);
    phone.cycle().await;
    assert_eq!(pair.two.cycle().await.texts, Vec::new());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_text_goes_out_and_can_be_forgotten_where_it_arrived() {
    let pair = Pair::new(23).await;
    pair.meet().await;
    let parcel = ParcelToSend {
        profile_sync_id: PROFILE.to_owned(),
        to: None,
        what: Enclosure::Text {
            text: "Bring milk".to_owned(),
        },
        handed_over: None,
    };
    let session = &pair.one.session;
    assert_eq!(session.send_parcel(parcel).await.unwrap(), None);
    pair.one.cycle().await;
    assert_eq!(pair.two.cycle().await.texts.len(), 1);
    let session = &pair.two.session;
    let profile = PROFILE.to_owned();
    assert!(session.forget_parcel(profile.clone(), None).await.unwrap());
    assert!(!session.forget_parcel(profile, None).await.unwrap());
    let [profile] = session.parcels().await.unwrap().try_into().unwrap();
    assert_eq!(profile.items, Vec::new());
    assert!(!session.has_parcels_to_carry().await.unwrap());
    session.forget().await.unwrap();
    assert!(!pair.two.dir.path().join("Local").join("Drops").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_folder_leaves_nothing_to_carry_running_or_paused() {
    let pair = Pair::new(24).await;
    pair.meet().await;
    let session = &pair.one.session;
    let parcel = ParcelToSend {
        profile_sync_id: PROFILE.to_owned(),
        to: None,
        what: Enclosure::File {
            path: path_text(&pair.one.dir.path().join("Group")),
            name: "Plan.pdf".to_owned(),
        },
        handed_over: None,
    };
    let refused = session.send_parcel(parcel).await.unwrap();
    assert_eq!(refused, Some(DropProblem::NotAFile));
    session.pause_parcels();
    assert_eq!(session.carry_parcels_out().await.unwrap(), Vec::new());
    session.resume_parcels();
    assert_eq!(session.carry_parcels_in().await.unwrap(), Vec::new());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tab_asked_for_closes_once_and_the_asker_hears() {
    let pair = Pair::new(25).await;
    let (one, two) = (&pair.one, &pair.two);
    pair.meet().await;
    let page = phone_browsing().tabs.unwrap().remove(0).url;
    let request = OpenRequest {
        space_id: Some(PROFILE.to_owned()),
        ..OpenRequest::new(page.clone(), TabOrigin::Sync)
    };
    let tabs = two.core.tabs();
    let opened = tabs.apply(TabAction::Open { request }, 1).unwrap();
    let tab = opened.opened.unwrap().id;
    let ask = |url: &str| {
        let (url, to) = (url.to_owned(), two.device_id.clone());
        one.session.close_tab_there(url, to, PROFILE.to_owned())
    };
    assert!(ask("https://unlisted.example/").await.is_err());
    let key = ask(&page).await.unwrap();
    one.cycle().await;
    two.cycle().await;
    let [asked] = two
        .session
        .commands_to_do()
        .await
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!((&asked.key, &asked.tab_ids), (&key, &vec![tab.clone()]));
    let found = || {
        vec![FoundTab {
            id: tab.clone(),
            stay: None,
        }]
    };
    let done = tabs.answer_command(asked.clone(), found(), now_ms());
    assert_eq!(done.unwrap().unwrap().closed, 1);
    let again = tabs.answer_command(asked, found(), now_ms());
    assert_eq!(again.unwrap(), None);
    assert_eq!(two.session.commands_to_do().await.unwrap(), Vec::new());
    two.cycle().await;
    let [heard] = one.cycle().await.heard.try_into().unwrap();
    assert!(heard.key == key && heard.answered && heard.stays.is_empty());
    assert_eq!(one.cycle().await.heard, Vec::new());
}
