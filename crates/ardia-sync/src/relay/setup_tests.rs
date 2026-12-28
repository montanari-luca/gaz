use std::io::{BufRead as _, BufReader};
use std::process::{Child, Command, Stdio};

use ardia_state::sync_api::{relay_address, relay_location};
use reqwest::{Method, StatusCode};
use serde_json::Value;
use url::Url;

use super::cloudflare::{Cloudflare, Problem, Published, send, token_page};
use super::setup::{Existing, RelaySetup};
use crate::tests::{Mac, mac};
use crate::vault::ChainStatus;

const TOKEN: &str = "test-token-0123456789";

pub(super) struct Account {
    process: Child,
    root: String,
}

impl Account {
    pub(super) fn new(kind: &str) -> Self {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/relay/test/cloudflare.mjs");
        let mut process = Command::new("node")
            .arg("--no-warnings")
            .arg(script)
            .args([kind, TOKEN])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("node runs the stand-in for Cloudflare");
        let mut port = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut port)
            .unwrap();
        Self {
            process,
            root: format!("http://127.0.0.1:{}", port.trim()),
        }
    }

    fn open_with<'a>(&self, token: &'a str) -> Result<Cloudflare<'a>, Problem> {
        Cloudflare::open_at(token, self.url("/client/v4/"))
    }

    pub(super) fn open(&self) -> Cloudflare<'static> {
        self.open_with(TOKEN).unwrap()
    }

    fn url(&self, path: &str) -> Url {
        Url::parse(&format!("{}{path}", self.root)).unwrap()
    }

    pub(super) fn seen(&self) -> Value {
        let (status, reply) = send(Method::GET, self.url("/test"), None, None, 65_536).unwrap();
        assert_eq!(status, StatusCode::OK);
        serde_json::from_slice(&reply).unwrap()
    }

    pub(super) fn relay(&self) -> String {
        format!("127.0.0.1:{}", self.seen()["port"].as_u64().unwrap())
    }

    pub(super) fn set_up(&self, device: &Mac, existing: Existing) -> Result<RelaySetup, String> {
        device
            .engine
            .set_up_on(&self.open(), existing, |published: Published| {
                assert!(published.address.starts_with("gaz-relay."));
                assert!(published.address.ends_with(".workers.dev"));
                assert_eq!(self.seen()["isPublic"], true);
                Ok(self.relay())
            })
    }
}

impl Drop for Account {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn syncs(device: &Mac, address: &str) -> bool {
    let folder = relay_location(address);
    device.engine.enabled()
        && device.engine.published().folder.as_deref() == Some(folder.as_str())
        && device.engine.vault(&folder).unwrap().status() == ChainStatus::Ok
}

#[test]
fn a_new_account_gets_an_address_and_a_relay_that_syncs() {
    let account = Account::new("taken");
    let device = mac("One");
    assert_eq!(
        account.set_up(&device, Existing::Keep),
        Ok(RelaySetup::Ready)
    );
    assert!(syncs(&device, &account.relay()));
    let seen = account.seen();
    let name = seen["subdomain"].as_str().unwrap();
    assert_eq!(name.len(), 14);
    assert!(name.starts_with("gaz-"));
    let asked: Vec<_> = seen["asked"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        asked,
        [
            "GET /client/v4/accounts?per_page=50",
            "GET /workers/scripts",
            "GET /workers/subdomain",
            "PUT /workers/subdomain",
            "PUT /workers/subdomain",
            "PUT /workers/scripts/gaz-relay",
            "POST /workers/scripts/gaz-relay/subdomain",
        ]
    );
}

#[test]
fn a_second_computer_finds_the_relay_and_only_start_over_replaces_it() {
    let account = Account::new("named");
    let (one, two) = (mac("One"), mac("Two"));
    account.set_up(&one, Existing::Keep).unwrap();
    let first = account.relay();
    assert!(syncs(&one, &first));

    let Ok(RelaySetup::Found(location)) = account.set_up(&two, Existing::Keep) else {
        panic!("the relay is there");
    };
    assert_eq!(
        relay_address(&location),
        Some("gaz-relay.someone.workers.dev")
    );
    assert!(!two.engine.enabled());
    assert_eq!(account.relay(), first);

    assert_eq!(
        account.set_up(&two, Existing::Replace),
        Ok(RelaySetup::Ready)
    );
    assert_ne!(account.relay(), first);
    assert!(syncs(&two, &account.relay()));
}

#[test]
fn a_setup_that_fails_halfway_leaves_no_relay_behind() {
    let account = Account::new("named");
    let device = mac("One");
    let failed = device
        .engine
        .set_up_on(&account.open(), Existing::Keep, |_| Err(Problem::NotReady));
    assert_eq!(failed, Err(Problem::NotReady.to_string()));
    let unreachable = device
        .engine
        .set_up_on(&account.open(), Existing::Keep, |_| {
            Ok("127.0.0.1:1".to_owned())
        });
    assert!(unreachable.is_err());
    assert!(!device.engine.enabled());
    assert_eq!(account.seen()["port"], Value::Null);
    assert_eq!(
        account.set_up(&device, Existing::Keep),
        Ok(RelaySetup::Ready)
    );

    let hidden = Account::new("hidden");
    assert!(hidden.set_up(&mac("Two"), Existing::Keep).is_err());
    assert_eq!(hidden.seen()["port"], Value::Null);
}

#[test]
fn a_computer_already_on_a_relay_never_touches_the_account() {
    let account = Account::new("named");
    let device = mac("One");
    account.set_up(&device, Existing::Keep).unwrap();
    let before = account.seen();
    let refused = device
        .engine
        .set_up_relay(Some(TOKEN), Existing::Replace, |_| {
            panic!("nothing is opened")
        });
    assert!(refused.is_err());
    assert_eq!(account.seen(), before);
}

#[test]
fn a_token_that_cant_do_the_setup_says_why() {
    let named = Account::new("named");
    for token in ["", "with space", "line\nbreak", "another-token-01234567"] {
        assert_eq!(
            named.open_with(token).err(),
            Some(Problem::Token),
            "{token}"
        );
    }
    for (kind, problem) in [("none", Problem::NoAccount), ("two", Problem::ManyAccounts)] {
        let account = Account::new(kind);
        assert_eq!(account.open_with(TOKEN).err(), Some(problem));
    }
    let limited = Account::new("read-only");
    assert_eq!(
        limited.set_up(&mac("One"), Existing::Keep),
        Err(Problem::Permission.to_string())
    );
    let nowhere = Url::parse("http://127.0.0.1:1/").unwrap();
    assert_eq!(
        Cloudflare::open_at(TOKEN, nowhere).err(),
        Some(Problem::Unavailable)
    );
}

#[test]
fn the_token_page_asks_for_exactly_two_permissions() {
    let page = Url::parse(&token_page()).unwrap();
    assert_eq!(page.host_str(), Some("dash.cloudflare.com"));
    let asked = page
        .query_pairs()
        .find(|(key, _)| key == "permissionGroupKeys")
        .unwrap()
        .1;
    assert_eq!(
        serde_json::from_str::<Value>(&asked).unwrap(),
        serde_json::json!([
            {"key": "workers_scripts", "type": "edit"},
            {"key": "account_settings", "type": "read"},
        ])
    );
}
