use std::collections::HashSet;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;

use ardia_state::sync_api::{PhraseProblem, SyncState, relay_location};
use ardia_state::sync_engine::Transport as _;

use super::live::{Live, News, Target};
use super::*;
use crate::tests::{Mac, mac, open_win};
use crate::vault::{ChainStatus, Vault};

const PATIENCE: Duration = Duration::from_secs(30);

pub(super) struct Host {
    process: Child,
    pub(super) address: String,
}

impl Host {
    fn accepting(hash: &str) -> Self {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/relay/test/serve.mjs");
        let mut process = Command::new("node")
            .arg("--no-warnings")
            .arg(script)
            .args(["unused", hash])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("node runs the relay");
        let mut port = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut port)
            .unwrap();
        Self {
            process,
            address: format!("127.0.0.1:{}", port.trim()),
        }
    }

    pub(super) fn for_keys(keys: &SyncKeys) -> Self {
        Self::accepting(&token_hash(keys))
    }

    pub(super) fn device(&self, keys: &Arc<SyncKeys>) -> Vault {
        Vault::relayed(Arc::clone(keys), Session::new(&self.address))
    }

    pub(super) fn stop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(super) fn keys(seed: u8) -> Arc<SyncKeys> {
    Arc::new(SyncKeys::new(&[seed; 32]))
}

fn again(vault: Vault, host: &Host, keys: &Arc<SyncKeys>) -> Vault {
    drop(vault);
    host.device(keys)
}

fn answers(replies: Vec<(u16, &'static str)>, run: impl FnOnce(&str)) -> Vec<String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    let server = std::thread::spawn(move || {
        let mut asked = Vec::new();
        for (status, body) in replies {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            asked.push(line.trim().to_owned());
            let mut length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if let Some(size) = header.to_lowercase().strip_prefix("content-length:") {
                    length = size.trim().parse().unwrap();
                }
                if header.trim().is_empty() {
                    break;
                }
            }
            reader.read_exact(&mut vec![0; length]).unwrap();
            let size = body.len();
            write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-length: {size}\r\nconnection: close\r\n\r\n{body}"
            )
            .unwrap();
        }
        asked
    });
    run(&address);
    server.join().unwrap()
}

#[test]
fn two_devices_share_files_and_removals() {
    let keys = keys(1);
    let host = Host::for_keys(&keys);
    let one = host.device(&keys);
    assert_eq!(one.status(), ChainStatus::Missing);
    one.create_chain().unwrap();
    assert_eq!(one.status(), ChainStatus::Ok);
    let first = one.write("app", r#"{"n":1}"#).unwrap();
    let second = one.write("app", r#"{"n":2}"#).unwrap();
    let own = one.read("app", &[first.clone(), second.clone()]).unwrap();
    assert_eq!(own.present.len(), 2, "a device sees what it just wrote");

    let two = host.device(&keys);
    let read = two.read("app", std::slice::from_ref(&first)).unwrap();
    assert_eq!(read.files, [(second.clone(), r#"{"n":2}"#.to_owned())]);
    assert_eq!(read.present.len(), 2);
    assert!(two.read("other", &[]).unwrap().present.is_empty());

    two.remove("app", std::slice::from_ref(&first)).unwrap();
    assert_eq!(
        two.read("app", &[]).unwrap().present,
        std::slice::from_ref(&second)
    );
    let one = again(one, &host, &keys);
    assert_eq!(one.read("app", &[]).unwrap().present, [second]);
}

#[test]
fn a_long_listing_arrives_whole_and_nothing_is_read_twice() {
    let keys = keys(2);
    let host = Host::for_keys(&keys);
    let one = host.device(&keys);
    one.create_chain().unwrap();
    let big = format!(r#"{{"big":"{}"}}"#, "x".repeat(900_000));
    let mut written = HashSet::new();
    for n in 0..620 {
        let text = format!(r#"{{"n":{n}}}"#);
        let id = one
            .write("app", if n % 100 == 0 { &big } else { &text })
            .unwrap();
        assert!(written.insert(id));
    }
    let read = host.device(&keys).read("app", &[]).unwrap();
    let ids: Vec<_> = read.files.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(ids.len(), written.len());
    assert_eq!(ids.into_iter().collect::<HashSet<_>>(), written);
    assert!(read.pending.is_empty() && read.damaged.is_empty());
}

#[test]
fn a_file_that_doesnt_open_is_damaged_and_never_merged() {
    let keys = keys(3);
    let host = Host::for_keys(&keys);
    let vault = host.device(&keys);
    vault.create_chain().unwrap();
    let session = Session::new(&host.address);
    let relay = Relay::new(session, &keys);
    let id = "a".repeat(26);
    let scope = keys.scope_tag("app");
    relay.write(&scope, &id, vec![7; 2000]).unwrap();
    let elsewhere = keys.seal(b"{}", &keys.scope_tag("other"), &id).unwrap();
    let moved = "b".repeat(26);
    relay.write(&scope, &moved, elsewhere).unwrap();
    for _ in 0..2 {
        let read = vault.read("app", &[]).unwrap();
        assert!(read.files.is_empty() && read.pending.is_empty());
        assert_eq!(read.damaged.len(), 2);
        assert_eq!(read.present.len(), 2);
    }
}

#[test]
fn a_relay_that_cant_be_reached_or_refuses_never_looks_empty() {
    let keys = keys(4);
    let mut host = Host::for_keys(&keys);
    let vault = host.device(&keys);
    vault.create_chain().unwrap();
    vault.write("app", "{}").unwrap();

    let stranger = host.device(&self::keys(5));
    assert_eq!(stranger.status(), ChainStatus::Unavailable);
    assert_eq!(
        stranger.read("app", &[]).unwrap_err().to_string(),
        TransportError::Unreadable(String::new()).to_string()
    );
    assert_eq!(stranger.relay_chain_exists(), Some(Err(Problem::Denied)));

    host.stop();
    let offline = again(vault, &host, &keys);
    assert_eq!(offline.status(), ChainStatus::Unavailable);
    assert!(matches!(
        offline.read("app", &[]),
        Err(TransportError::Unreadable(_))
    ));
    assert!(matches!(
        offline.write("app", "{}"),
        Err(TransportError::Unreadable(_))
    ));
}

#[test]
fn a_deleted_sync_is_missing_on_every_device_and_cant_come_back() {
    let keys = keys(6);
    let host = Host::for_keys(&keys);
    let (one, two) = (host.device(&keys), host.device(&keys));
    one.create_chain().unwrap();
    one.write("app", "{}").unwrap();
    assert_eq!(two.read("app", &[]).unwrap().present.len(), 1);
    one.delete_chain().unwrap();
    assert_eq!(one.status(), ChainStatus::Missing);
    let two = again(two, &host, &keys);
    assert!(matches!(
        two.read("app", &[]),
        Err(TransportError::ChainMissing)
    ));
    assert!(matches!(
        two.write("app", "{}"),
        Err(TransportError::ChainMissing)
    ));
    assert!(two.create_chain().is_err());
}

#[test]
fn a_lost_answer_is_asked_again_and_a_limit_stops_the_asking() {
    let keys = keys(7);
    let asked = answers(vec![(503, ""), (200, r#"{"ok":true}"#)], |address| {
        let relay = Relay::new(Session::new(address), &keys);
        relay.write("s", "i", vec![1]).unwrap();
    });
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0], asked[1]);
    for (status, body, problem) in [
        (429, "error code: 1027", Problem::DayLimit),
        (429, r#"{"error":"day-limit"}"#, Problem::DayLimit),
        (429, r#"{"error":"busy"}"#, Problem::Busy),
    ] {
        answers(vec![(status, body)], |address| {
            let relay = Relay::new(Session::new(address), &keys);
            assert_eq!(relay.exists(), Err(problem));
            assert_eq!(relay.write("s", "i", vec![1]), Err(problem));
        });
    }
    for (status, body, problem) in [
        (404, "<html>There is nothing here yet</html>", Problem::Gone),
        (
            200,
            "<html>Sign in to this network</html>",
            Problem::Invalid,
        ),
        (507, r#"{"error":"full"}"#, Problem::Full),
        (401, r#"{"error":"denied"}"#, Problem::Denied),
    ] {
        answers(vec![(status, body)], |address| {
            let relay = Relay::new(Session::new(address), &keys);
            assert_eq!(relay.write("s", "i", vec![1]), Err(problem), "{body}");
        });
    }
}

#[test]
fn the_daily_limit_ends_at_midnight() {
    assert_eq!(until_the_limit_resets(0), Duration::from_secs(86_400));
    assert_eq!(until_the_limit_resets(DAY_MS - 1), Duration::from_millis(1));
    assert_eq!(until_the_limit_resets(-1), Duration::from_millis(1));
}

#[test]
fn an_answer_that_doesnt_match_the_question_is_refused() {
    let asked = ["a", "b", "c"].map(|name| name.repeat(26));
    let file = |name: &str, body: &[u8], size: u32| {
        let head = [name.repeat(26).as_bytes(), &size.to_be_bytes()].concat();
        [head, body.to_vec()].concat()
    };
    let both = [file("a", b"one", 3), file("c", b"", 0)].concat();
    assert_eq!(
        unpack(&both, &asked).unwrap(),
        [(0, &b"one"[..]), (2, &b""[..])]
    );
    for reply in [
        file("d", b"one", 3),
        file("a", b"one", 4),
        [file("b", b"", 0), file("a", b"", 0)].concat(),
        [file("a", b"", 0), file("a", b"", 0)].concat(),
        both[..both.len() - 1].to_vec(),
    ] {
        assert_eq!(unpack(&reply, &asked), Err(Problem::Invalid));
    }
}

#[test]
fn a_listening_device_hears_what_others_write_and_when_the_relay_goes_away() {
    let keys = keys(8);
    let mut host = Host::for_keys(&keys);
    let vault = host.device(&keys);
    vault.create_chain().unwrap();
    let live = Live::default();
    let (tell, heard) = channel();
    let target = Target {
        address: host.address.clone(),
        chain: keys.chain_tag().to_owned(),
        token: keys.relay_token(),
        device: "listener".to_owned(),
    };
    live.follow(Some(target), || {
        Box::new(move |news| tell.send(news).unwrap())
    });
    let next = || heard.recv_timeout(PATIENCE).unwrap();
    assert_eq!(next(), News::Connected(true));
    assert_eq!(next(), News::Changed(0));
    vault.write("app", "{}").unwrap();
    assert_eq!(next(), News::Changed(1));
    host.stop();
    assert_eq!(next(), News::Connected(false));
    live.stop();
    assert!(
        heard.into_iter().all(|news| news == News::Connected(false)),
        "a stopped listener ends its thread"
    );
}

pub(super) fn on_relay(name: &str) -> (Mac, Host) {
    let device = mac(name);
    let host = relay_of(&device);
    (device, host)
}

pub(super) fn relay_of(device: &Mac) -> Host {
    let mut host = None;
    device
        .engine
        .turn_on_relay(|hash| {
            let started = Host::accepting(hash);
            let address = started.address.clone();
            host = Some(started);
            Ok(address)
        })
        .unwrap();
    host.unwrap()
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting until {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_second_computer_joins_with_the_phrase_and_changes_arrive_live() {
    let (one, mut host) = on_relay("One");
    let location = relay_location(&host.address);
    let phrase = one.engine.recovery_words().unwrap().join(" ");
    let two = mac("Two");
    assert_eq!(
        two.engine
            .enter_phrase(&relay_location("127.0.0.1:1"), &phrase),
        Err(PhraseProblem::Unavailable)
    );
    two.engine.enter_phrase(&location, &phrase).unwrap();
    for device in [&one, &two] {
        device.engine.start_loop();
    }
    let synced = |device: &Mac| device.engine.status().state == SyncState::Updated;
    wait_until("both have synced", || synced(&one) && synced(&two));
    wait_until("both listen", || {
        [&one, &two]
            .iter()
            .all(|device| device.engine.schedule.lock().hears_relay())
    });
    wait_until("each knows the other", || {
        [&one, &two]
            .iter()
            .all(|device| device.engine.published().view.devices.len() == 2)
    });
    let before = two.engine.relay.session(&host.address).seq();
    open_win(
        &one.store,
        &ardia_state::ProfileId::new("default"),
        Some("https://example.com/"),
    );
    one.engine.schedule(Duration::ZERO);
    let asked = Instant::now();
    wait_until("the other hears about it", || {
        two.engine.relay.session(&host.address).seq() > before
    });
    assert!(asked.elapsed() < Duration::from_secs(5));

    host.stop();
    wait_until("both notice the relay is gone", || {
        [&one, &two]
            .iter()
            .all(|device| !device.engine.schedule.lock().hears_relay())
    });
    for device in [&one, &two] {
        assert!(device.engine.shutdown_within(PATIENCE));
    }
}
