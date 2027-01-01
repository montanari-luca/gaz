use std::sync::Arc;

use crate::sync::{RelayWire, RelayWireError, SyncStart};
use crate::tests::{config, mac_folder, path_text, phone_browsing, sync_entropy};
use crate::{Core, sync_folder_at, sync_prepare_fresh, sync_store_at};
use mobile_sync::ChainStatus;
use mobile_sync::relay::{RelayReply, RelayRequest};

const PHONE: &str = "phonerelayaaaaaaaaaaaaaaaa";
const ADDRESS: &str = "relay.example";
const PLACE: &str = "ardia-relay:relay.example";
const INVITE: &str = "gaz-pair:1:BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc:relay.example";

struct NoNetwork;

impl RelayWire for NoNetwork {
    fn send(&self, _: RelayRequest) -> Result<RelayReply, RelayWireError> {
        Err(RelayWireError::Unreachable)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_relay_nobody_can_reach_never_looks_empty_or_answers_an_invite() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, local) = (dir.path().join("Shared"), dir.path().join("Local"));
    for d in [&shared, &local] {
        std::fs::create_dir_all(d).unwrap();
    }
    let entropy = sync_entropy(9);
    mac_folder(&shared, &entropy);
    let folder = sync_folder_at(path_text(&shared)).unwrap();
    let store = sync_store_at(path_text(&local)).unwrap();
    sync_prepare_fresh(Arc::clone(&store), PHONE.to_owned(), Vec::new()).unwrap();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let wire: Arc<dyn RelayWire> = Arc::new(NoNetwork);

    assert!(
        core.join_by_invite("gaz-pair:1:short".to_owned(), Arc::clone(&wire))
            .is_none()
    );
    let invited = core
        .join_by_invite(INVITE.to_owned(), Arc::clone(&wire))
        .unwrap();
    assert_eq!(invited.address(), ADDRESS);

    let start = SyncStart {
        device_id: PHONE.to_owned(),
        secret: entropy.clone(),
        folder_identity: "file:///shared/".to_owned(),
        chain_seen: false,
        parcels: None,
        takes_mac_engine: false,
    };
    let session = core
        .start_sync(start.clone(), folder, Arc::clone(&store))
        .await
        .unwrap()
        .session;
    let through_folder = session.cycle(phone_browsing(), false, None).await.unwrap();
    assert_eq!(through_folder.status, ChainStatus::Ok);

    let relay = core.relay(ADDRESS.to_owned(), entropy, wire).unwrap();
    session
        .change_to_relay(Arc::clone(&relay), PLACE.to_owned())
        .await
        .unwrap();
    let changed = session.cycle(phone_browsing(), false, None).await.unwrap();
    assert_eq!(changed.status, ChainStatus::Unavailable);
    session.retire().await.unwrap();

    let start = SyncStart {
        folder_identity: PLACE.to_owned(),
        ..start
    };
    let session = core
        .start_relay_sync(start, relay, store)
        .await
        .unwrap()
        .session;
    let restarted = session.cycle(phone_browsing(), false, None).await.unwrap();
    assert_eq!(restarted.status, ChainStatus::Unavailable);
    session.retire().await.unwrap();
}
