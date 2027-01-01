use std::path::{Path, PathBuf};
use std::sync::Arc;

use mobile_store::{OpenRequest, TabAction, TabOrigin, now_ms};
use mobile_sync::LocalBrowsing;
use mobile_sync::companion::Abilities;
use mobile_sync::engine::{Enclosure, ParcelToSend};
use serde_json::{Value, json};
use sync_protocol::drops::{DropProblem, MAX_FILE_BYTES};

use super::*;
use crate::tests::{config, leave_log, mac_folder, path_text, phone_browsing, sync_entropy};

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
            takes_mac_engine: false,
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
    assert!(phone.session.has_parcels_to_send().await.unwrap());
    pair.meet().await;

    let sent = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!((sent.sent, sent.waiting), (1, 0));
    assert_eq!((phone.left(), sent.problems), (Vec::new(), Vec::new()));
    let session = &phone.session;
    assert!(session.has_parcels_to_send().await.unwrap());
    phone.hand_over(".half-made", &letter(true), b"x");
    phone.cycle().await;
    assert!(!session.has_parcels_to_send().await.unwrap());
    std::fs::remove_dir_all(phone.handed().join(".half-made")).unwrap();
    phone.hand_over("0001-text", &letter(true), "Bring milk".as_bytes());
    session.collect_shared_parcels().await.unwrap();
    assert_eq!(phone.left(), Vec::<String>::new());
    assert!(!session.has_parcels_to_send().await.unwrap());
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

fn letter_with(key: &str, value: Value) -> Value {
    let mut letter = letter(true);
    letter[key] = value;
    letter
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_given_up_from_the_share_sheet_is_told_one_by_one() {
    let pair = Pair::new(22).await;
    pair.meet().await;
    let phone = &pair.one;
    let old = json!(now_ms() - 8 * DAY_MS);
    let too_large = MAX_FILE_BYTES + 1;
    for (id, letter, content) in [
        ("a", json!("nothing"), &b"x"[..]),
        ("b", letter_with("v", json!(2)), b"x"),
        ("c", letter(true), &[0xff, 0xfe]),
        ("d", letter_with("createdMs", old), b"x"),
        ("e", letter(true), b""),
        ("f", letter(false), b"a photo"),
        ("g", letter(false), b"a film"),
        ("h", letter(true), b"x"),
        ("i", letter(true), b"x"),
        (".half-made", letter(true), b"x"),
    ] {
        phone.hand_over(id, &letter, content);
    }
    let film = std::fs::File::options()
        .write(true)
        .open(phone.handed().join("g").join("content"));
    film.unwrap().set_len(too_large).unwrap();
    std::fs::remove_file(phone.handed().join("h").join("content")).unwrap();
    std::fs::remove_file(phone.handed().join("i").join("parcel.json")).unwrap();
    let report = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!((report.sent, report.waiting), (0, 0));
    let unreadable = DropProblem::Unreadable;
    assert_eq!(
        report.problems,
        [
            unreadable,
            unreadable,
            unreadable,
            DropProblem::Waited,
            unreadable,
            DropProblem::NeedsRelay,
            DropProblem::TooLarge,
            unreadable,
            unreadable,
        ]
    );
    assert_eq!(phone.left(), [".half-made"]);
    let again = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!(again, SharedParcels::default());
    phone.cycle().await;
    assert_eq!(pair.two.cycle().await.texts, Vec::new());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_forged_hand_over_and_one_that_is_not_ours_go_unsent_and_untold() {
    let pair = Pair::new(27).await;
    pair.meet().await;
    let phone = &pair.one;
    let secret = phone.dir.path().join("secret");
    std::fs::write(&secret, "secret").unwrap();
    phone.hand_over("a", &letter_with("to", json!(["mac\n"])), b"x");
    phone.hand_over("b", &letter_with("spaceId", json!("a\nb")), b"x");
    phone.hand_over("c", &letter(true), b"x");
    phone.hand_over("d", &letter(true), b"x");
    phone.hand_over("e", &letter_with("name", json!("a".repeat(70_000))), b"x");
    for (id, name) in [("c", "content"), ("d", "parcel.json")] {
        let place = phone.handed().join(id).join(name);
        std::fs::remove_file(&place).unwrap();
        std::os::unix::fs::symlink(&secret, place).unwrap();
    }
    std::os::unix::fs::symlink(phone.dir.path(), phone.handed().join("f")).unwrap();
    let report = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!(report, SharedParcels::default());
    assert_eq!(phone.left(), Vec::<String>::new());
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "secret");
    phone.cycle().await;
    assert_eq!(pair.two.cycle().await.texts, Vec::new());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_cannot_be_read_right_now_waits_and_is_sent_later() {
    use std::os::unix::fs::PermissionsExt as _;
    let pair = Pair::new(28).await;
    pair.meet().await;
    let phone = &pair.one;
    let locked = |path: &Path, mode: u32| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(path, mode).unwrap();
    };
    for (id, name) in [("a", "parcel.json"), ("b", "content")] {
        phone.hand_over(id, &letter(true), id.as_bytes());
        locked(&phone.handed().join(id).join(name), 0o000);
    }
    let waiting = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!((waiting.sent, waiting.waiting), (0, 2));
    assert_eq!((phone.left().len(), waiting.problems.len()), (2, 0));
    for (id, name) in [("a", "parcel.json"), ("b", "content")] {
        locked(&phone.handed().join(id).join(name), 0o600);
    }
    let sent = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!((sent.sent, sent.waiting, sent.problems.len()), (2, 0, 0));

    phone.hand_over("c", &letter(true), b"c");
    let folder = phone.handed().join("c");
    locked(&folder.join("parcel.json"), 0o000);
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_hours(8 * 24);
    let folder = std::fs::File::open(folder).unwrap();
    folder.set_modified(long_ago).unwrap();
    let over = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!(over.problems, [DropProblem::Waited]);
    phone.cycle().await;
    let texts = pair.two.cycle().await.texts.into_iter();
    let mut texts: Vec<_> = texts.map(|text| text.text).collect();
    texts.sort();
    assert_eq!(texts, ["a", "b"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_shared_before_the_first_profile_is_known_waits() {
    let shared = tempfile::tempdir().unwrap();
    let entropy = sync_entropy(29);
    let phone = Phone::new(shared.path(), &entropy).await;
    let first = "firstaaaaaaaaaaaaaaaaaaaaa";
    let device = format!(
        r#"[{{"k":"dev:{first}","h":"0muorpc00.0000.{first}","v":{{"n":"iPad","k":"ipad","f":["drop"]}}}}]"#
    );
    let log = ("app", "faaaaaaaaaaaaaaaaaaaaaaaab", device.as_str());
    leave_log(shared.path(), &entropy, first, 1, log);
    let view = phone.cycle().await.snapshot.unwrap().view;
    assert_eq!((view.profiles.len(), view.devices.len()), (0, 2));
    phone.hand_over("a", &letter(true), b"Bring milk");
    let waiting = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!((waiting.sent, waiting.waiting), (0, 1));
    assert_eq!((phone.left().len(), waiting.problems.len()), (1, 0));
    mac_folder(shared.path(), &entropy);
    let other = Phone::new(shared.path(), &entropy).await;
    for phone in [&phone, &other, &phone] {
        phone.cycle().await;
    }
    let sent = phone.session.collect_shared_parcels().await.unwrap();
    assert_eq!((sent.sent, sent.problems.len()), (1, 0));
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
async fn turning_sync_off_forgets_what_waits_and_what_was_shared_and_nothing_else() {
    let pair = Pair::new(28).await;
    pair.meet().await;
    let phone = &pair.one;
    phone.hand_over("photo", &letter(false), b"a photo");
    phone.hand_over(".half", &letter(false), b"half a photo");
    let local = phone.dir.path().join("Local");
    let group = phone.dir.path().join("Group");
    let sealed = local.join("Drops").join("Texts").join("kept");
    std::fs::create_dir_all(sealed.parent().unwrap()).unwrap();
    for path in [
        sealed,
        local.join("pairing.json"),
        group.join("Sync").join("snapshot.json"),
    ] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"kept").unwrap();
    }
    for _ in 0..2 {
        sync_forget_parcels(path_text(&local), Some(path_text(&group)));
        assert!(!local.join("Drops").exists() && !phone.handed().exists());
        assert!(local.join("pairing.json").exists());
        assert!(group.join("Sync").join("snapshot.json").exists());
    }
    phone.hand_over("later", &letter(false), b"a photo");
    sync_forget_parcels(path_text(&local), None);
    assert_eq!(phone.left(), ["later"]);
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
    session.try_parcels_again_now();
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
