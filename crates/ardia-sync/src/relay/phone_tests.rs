use std::sync::Arc;
use std::time::Duration;

use ardia_mobile_sync::keys::{SyncKeys as PhoneKeys, entropy_of};
use ardia_mobile_sync::relay::joining::Over;
use ardia_mobile_sync::relay::{
    Join, JoinStep, RelayLost, RelayMethod, RelayReply, RelayRequest, RelayWire,
};
use ardia_mobile_sync::{
    ChainStatus, EngineOptions, FsFolder, LocalStore, MemoryStore, RelayFolder, SyncEngine,
    SyncFolder,
};
use ardia_state::sync_api::{Joining, relay_location};
use ardia_state::sync_engine::clocks::Clocks;
use reqwest::Method;

use super::setup::Existing;
use super::setup_tests::Account;
use super::tests::on_relay;
use crate::phone_interop_tests::phone_browsing;
use crate::tests::{Mac, mac, open_win, tmp};

const SCANNING: &str = "iphoneeeeeeeeeeeeeeeeeeeee";
const FOLLOWING: &str = "iphoneffffffffffffffffffff";

pub(crate) struct Wire;

impl RelayWire for Wire {
    fn send(&self, request: RelayRequest) -> Result<RelayReply, RelayLost> {
        let (runtime, client) = crate::http_client::HTTP
            .as_ref()
            .ok_or(RelayLost::Unreachable)?;
        let method = match request.method {
            RelayMethod::Get => Method::GET,
            RelayMethod::Put => Method::PUT,
            RelayMethod::Post => Method::POST,
            RelayMethod::Delete => Method::DELETE,
        };
        let mut asked = client
            .request(method, &request.url)
            .timeout(Duration::from_millis(u64::from(request.wait_ms)));
        if let Some(token) = &request.token {
            asked = asked.bearer_auth(token);
        }
        if let Some(device) = &request.device {
            asked = asked.header("x-gaz-device", device);
        }
        if let Some(body) = request.body {
            asked = asked.body(body);
        }
        runtime
            .block_on(async {
                let reply = asked.send().await?;
                let status = reply.status().as_u16();
                let body = reply.bytes().await?.to_vec();
                Ok(RelayReply { status, body })
            })
            .map_err(|_: reqwest::Error| RelayLost::Unreachable)
    }
}

fn invited(code: &str) -> Join {
    Join::invited(code, Arc::new(Wire), Arc::new(Clocks::read)).unwrap()
}

fn asking(address: &str) -> Join {
    Join::asking(address, "iPhone", Arc::new(Wire), Arc::new(Clocks::read)).unwrap()
}

fn phone_on(id: &str, words: &[String], folder: Arc<dyn SyncFolder>, place: &str) -> SyncEngine {
    let store: Arc<dyn LocalStore> = Arc::new(MemoryStore::new());
    SyncEngine::prepare_fresh(store.as_ref(), id, &[]).unwrap();
    let entropy = entropy_of(&words.join(" ")).unwrap();
    let options = EngineOptions::default();
    SyncEngine::new(id, entropy.as_slice(), folder, place, store, options).unwrap()
}

fn sees(phone: &mut SyncEngine, url: &str) -> bool {
    phone.forget_view();
    let outcome = phone.cycle(&phone_browsing(), false, None);
    let view = outcome.unwrap().snapshot.unwrap().view;
    let mut tabs = view
        .profiles
        .iter()
        .flat_map(|profile| &profile.device_tabs);
    tabs.any(|device| device.tabs.iter().any(|tab| tab.url == url))
}

fn open(device: &Mac, url: &str) {
    let home = ardia_state::ProfileId::default_profile();
    open_win(&device.store, &home, Some(url));
}

#[test]
fn a_phone_that_scans_the_macs_code_gets_the_sync_once() {
    let (mac, host) = on_relay("Mac");
    let words = mac.engine.recovery_words().unwrap();
    let code = mac.engine.relay_invite(&words).unwrap();
    let mut scan = invited(&code);
    assert_eq!(scan.address(), host.address);
    let JoinStep::Joined(entropy) = scan.advance() else {
        panic!("a fresh code opens");
    };
    assert_eq!(*entropy, *entropy_of(&words.join(" ")).unwrap());
    assert!(matches!(
        invited(&code).advance(),
        JoinStep::Over(Over::Used)
    ));
    let keys = PhoneKeys::from_secret(entropy.as_slice()).unwrap();
    let relay = RelayFolder::new(&host.address, &keys, Arc::new(Wire)).unwrap();
    assert_eq!(relay.holds_the_chain(), Ok(true));

    open(&mac, "https://mac.example/");
    mac.cycles(2);
    let mut phone = phone_on(
        SCANNING,
        &words,
        Arc::new(relay),
        &relay_location(&host.address),
    );
    assert!(sees(&mut phone, "https://mac.example/"));
    mac.cycles(2);
    let devices = mac.engine.published().view.devices;
    assert!(devices.iter().any(|device| device.id == SCANNING));
}

#[test]
fn a_phone_and_a_mac_compare_six_digits() {
    let (mac, host) = on_relay("Mac");
    let words = mac.engine.recovery_words().unwrap();
    let mut join = asking(&host.address);
    assert!(matches!(join.advance(), JoinStep::Waiting));
    let request = || mac.engine.join_requests().unwrap().remove(0);
    assert_eq!(request().name, "iPhone");
    assert!(matches!(join.advance(), JoinStep::Waiting));
    assert!(request().code.is_some());
    let JoinStep::Compare(code) = join.advance() else {
        panic!("the phone shows its number");
    };
    let asked = request();
    assert_eq!(asked.code.as_ref(), Some(&code));
    mac.engine.approve_join(&asked.id, &words).unwrap();
    let JoinStep::Joined(entropy) = join.advance() else {
        panic!("an approved phone joins");
    };
    assert_eq!(*entropy, *entropy_of(&words.join(" ")).unwrap());
    assert!(matches!(join.advance(), JoinStep::Over(Over::TooLate)));
}

#[test]
fn a_phone_hears_no_when_the_mac_declines_or_nothing_is_there() {
    let (mac, host) = on_relay("Mac");
    let mut join = asking(&host.address);
    join.advance();
    mac.engine.join_requests().unwrap();
    join.advance();
    let asked = mac.engine.join_requests().unwrap().remove(0);
    mac.engine.decline_join(&asked.id).unwrap();
    assert!(!matches!(join.advance(), JoinStep::Joined(_)));
    let nowhere = asking("127.0.0.1:1").advance();
    assert!(matches!(nowhere, JoinStep::Over(_)));
}

#[test]
fn a_phone_on_the_folder_follows_the_mac_to_its_relay() {
    let folder = tmp();
    let mac = mac("Mac");
    mac.turn_on_dir(folder.path());
    let words = mac.engine.recovery_words().unwrap();
    open(&mac, "https://before.example/");
    mac.cycles(2);
    let files: Arc<dyn SyncFolder> = Arc::new(FsFolder::new(folder.path()));
    let mut phone = phone_on(FOLLOWING, &words, files, "file:///sync/");
    assert!(sees(&mut phone, "https://before.example/"));
    let wire: Arc<dyn RelayWire> = Arc::new(Wire);
    assert!(phone.moved_to(&wire).unwrap().is_none());

    let account = Account::new("named");
    mac.engine
        .move_onto(&account.open(), Existing::Keep, |_| Ok(account.relay()))
        .unwrap();
    open(&mac, "https://after.example/");
    mac.cycles(2);
    let relay = phone.moved_to(&wire).unwrap().expect("the note leads on");
    assert_eq!(relay.address(), account.relay());
    let place = relay_location(relay.address());
    phone.change_folder(Arc::new(relay), &place).unwrap();
    assert!(sees(&mut phone, "https://after.example/"));
    assert!(sees(&mut phone, "https://before.example/"));
    assert!(phone.moved_to(&wire).unwrap().is_none());
    mac.cycles(2);
    let devices = mac.engine.published().view.devices;
    assert!(devices.iter().any(|device| device.id == FOLLOWING));
    assert!(matches!(mac.engine.join_progress(), Joining::Over(_)));
    let outcome = phone.cycle(&phone_browsing(), false, None).unwrap();
    assert_eq!(outcome.status, ChainStatus::Ok);
}
