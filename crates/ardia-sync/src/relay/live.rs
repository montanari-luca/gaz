use std::io;
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use ardia_state::sync_api::relay_url;
use parking_lot::{Condvar, Mutex};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde_json::Value;
use tungstenite::client::IntoClientRequest as _;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, WebSocket};
use url::Url;
use zeroize::Zeroizing;

const CONNECT_WAIT: Duration = Duration::from_secs(8);
const QUIET: Duration = Duration::from_secs(50);
const PONG_WAIT: Duration = Duration::from_secs(10);
const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(300);
const HURRIED_UNTIL: Duration = Duration::from_secs(60);
const MOST_BYTES: usize = 4096;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) address: String,
    pub(crate) chain: String,
    pub(crate) token: Zeroizing<String>,
    pub(crate) device: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum News {
    Connected(bool),
    Changed(u64),
    Asked(String),
}

#[derive(Default)]
struct State {
    target: Option<Target>,
    turn: u64,
    running: bool,
    hurried: bool,
    plug: Option<TcpStream>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
pub(crate) struct Live(Arc<Shared>);

impl Live {
    pub(crate) fn follow(
        &self,
        target: Option<Target>,
        hear: impl FnOnce() -> Box<dyn Fn(News) + Send>,
    ) {
        let mut state = self.0.state.lock();
        if state.target == target {
            if state.plug.is_none() && !state.hurried {
                state.hurried = true;
                self.0.changed.notify_all();
            }
            return;
        }
        let wanted = target.is_some();
        state.target = target;
        state.turn += 1;
        if let Some(plug) = state.plug.take() {
            let _ = plug.shutdown(Shutdown::Both);
        }
        self.0.changed.notify_all();
        if !wanted || state.running {
            return;
        }
        let shared = Arc::clone(&self.0);
        let hear = hear();
        let started = ardia_telemetry::counted::utility_under(
            "ardia-sync-live",
            ardia_telemetry::counts::consent_in_scope(),
            move || run(&shared, &*hear),
        );
        match started {
            Ok(_) => state.running = true,
            Err(problem) => {
                state.target = None;
                log::warn!("[sync] the relay can't be listened to yet: {problem}");
            }
        }
    }

    pub(crate) fn stop(&self) {
        self.follow(None, || Box::new(|_| {}));
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(shared: &Shared, hear: &dyn Fn(News)) {
    let mut pause = FIRST_PAUSE;
    let mut served = 0;
    loop {
        let (target, turn) = {
            let mut state = shared.state.lock();
            let Some(target) = state.target.clone() else {
                state.running = false;
                return;
            };
            state.hurried = false;
            (target, state.turn)
        };
        if turn != served {
            pause = FIRST_PAUSE;
            served = turn;
        }
        let began = Instant::now();
        if let Err(problem) = listen(shared, &target, turn, hear) {
            log::debug!("[sync] the relay connection ended: {problem}");
        }
        shared.state.lock().plug = None;
        hear(News::Connected(false));
        if began.elapsed() > QUIET {
            pause = FIRST_PAUSE;
        }
        let jitter = Duration::from_millis(u64::from(uuid::Uuid::new_v4().as_bytes()[0]) * 4);
        let until = Instant::now() + pause + jitter;
        let mut state = shared.state.lock();
        while state.turn == turn && !(state.hurried && pause <= HURRIED_UNTIL) {
            if shared.changed.wait_until(&mut state, until).timed_out() {
                break;
            }
        }
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

enum Line {
    Plain(TcpStream),
    Sealed(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Line {
    fn tcp(&self) -> &TcpStream {
        match self {
            Line::Plain(tcp) => tcp,
            Line::Sealed(sealed) => &sealed.sock,
        }
    }
}

impl io::Read for Line {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Line::Plain(tcp) => tcp.read(buffer),
            Line::Sealed(sealed) => sealed.read(buffer),
        }
    }
}

impl io::Write for Line {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        match self {
            Line::Plain(tcp) => tcp.write(buffer),
            Line::Sealed(sealed) => sealed.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Line::Plain(tcp) => tcp.flush(),
            Line::Sealed(sealed) => sealed.flush(),
        }
    }
}

static TLS: LazyLock<Option<Arc<ClientConfig>>> = LazyLock::new(|| {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Some(Arc::new(config))
});

fn dial(url: &Url) -> io::Result<TcpStream> {
    let host = url.host_str().ok_or(io::ErrorKind::InvalidInput)?;
    let port = url
        .port_or_known_default()
        .ok_or(io::ErrorKind::InvalidInput)?;
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, CONNECT_WAIT) {
            Ok(tcp) => return Ok(tcp),
            Err(problem) => last = problem,
        }
    }
    Err(last)
}

fn connect(shared: &Shared, target: &Target, turn: u64) -> io::Result<WebSocket<Line>> {
    let gone = || io::Error::from(io::ErrorKind::ConnectionAborted);
    let url = relay_url(&target.address)
        .and_then(|url| Url::parse(&url).ok())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let tcp = dial(&url)?;
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(CONNECT_WAIT))?;
    tcp.set_write_timeout(Some(CONNECT_WAIT))?;
    {
        let mut state = shared.state.lock();
        if state.turn != turn {
            return Err(gone());
        }
        state.plug = Some(tcp.try_clone()?);
    }
    let sealed = url.scheme() == "https";
    let line = if sealed {
        let name = ServerName::try_from(url.host_str().unwrap_or_default().to_owned())
            .map_err(io::Error::other)?;
        let config = TLS.clone().ok_or_else(gone)?;
        let session = ClientConnection::new(config, name).map_err(io::Error::other)?;
        Line::Sealed(Box::new(StreamOwned::new(session, tcp)))
    } else {
        Line::Plain(tcp)
    };
    let scheme = if sealed { "wss" } else { "ws" };
    let mut request = format!("{scheme}://{}/v1/live/{}", target.address, target.chain)
        .into_client_request()
        .map_err(io::Error::other)?;
    let headers = request.headers_mut();
    let bearer = format!("Bearer {}", target.token.as_str());
    headers.insert("authorization", bearer.parse().map_err(io::Error::other)?);
    headers.insert(
        "x-gaz-device",
        target.device.parse().map_err(io::Error::other)?,
    );
    let config = WebSocketConfig::default()
        .max_message_size(Some(MOST_BYTES))
        .max_frame_size(Some(MOST_BYTES));
    tungstenite::client::client_with_config(request, line, Some(config))
        .map(|(socket, _)| socket)
        .map_err(|problem| io::Error::other(problem.to_string()))
}

fn listen(
    shared: &Shared,
    target: &Target,
    turn: u64,
    hear: &dyn Fn(News),
) -> Result<(), Box<dyn std::error::Error>> {
    let mut socket = connect(shared, target, turn)?;
    hear(News::Connected(true));
    let mut waits_for_pong = false;
    loop {
        let wait = if waits_for_pong { PONG_WAIT } else { QUIET };
        socket.get_ref().tcp().set_read_timeout(Some(wait))?;
        match socket.read() {
            Ok(Message::Text(text)) => {
                waits_for_pong = false;
                news(&text).into_iter().for_each(hear);
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(problem))
                if !waits_for_pong
                    && matches!(
                        problem.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
            {
                socket.send(Message::text("ping"))?;
                waits_for_pong = true;
            }
            Err(problem) => return Err(problem.into()),
        }
    }
}

fn news(text: &str) -> Vec<News> {
    let Ok(message) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let seq = message.get("seq").and_then(Value::as_u64);
    let asked = message
        .get("mail")
        .and_then(Value::as_str)
        .filter(|id| ardia_state::sync_engine::sync_core::is_tag(id));
    seq.map(News::Changed)
        .into_iter()
        .chain(asked.map(|id| News::Asked(id.to_owned())))
        .collect()
}

#[test]
fn only_a_well_formed_message_is_news() {
    let id = "a".repeat(26);
    assert_eq!(news(r#"{"seq":7}"#), [News::Changed(7)]);
    assert_eq!(
        news(&format!(r#"{{"seq":7,"mail":"{id}"}}"#)),
        [News::Changed(7), News::Asked(id)]
    );
    for text in ["pong", "", "[]", r#"{"seq":-1}"#, r#"{"mail":"../x"}"#, "7"] {
        assert_eq!(news(text), [], "{text}");
    }
}
