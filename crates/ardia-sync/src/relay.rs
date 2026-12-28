mod cloudflare;
mod cloudflare_login;
mod drops;
#[cfg(test)]
mod drops_tests;
pub(crate) mod engine;
#[cfg(test)]
mod files_tests;
mod index;
mod live;
mod moving;
#[cfg(test)]
mod moving_tests;
mod pairing;
#[cfg(test)]
mod pairing_tests;
pub mod setup;
#[cfg(test)]
mod setup_tests;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ardia_state::sync_api::relay_url;
use ardia_state::sync_engine::scope::TransportError;
use ardia_state::sync_engine::sync_core::SyncKeys;
use parking_lot::Mutex;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use url::Url;
use zeroize::Zeroizing;

pub(crate) use index::Entry;
use index::{Index, Page};

pub(crate) const MEDIA_LIMIT: usize = 4_000_000;
const METADATA_LIMIT: usize = 4 * 1024 * 1024;
const NAME_BYTES: usize = 26;
const HEAD_BYTES: usize = NAME_BYTES + 4;
const MOST_IDS: usize = 500;
const BATCH_BYTES: usize = 2_000_000;
const MOST_PAGES: usize = 1_000;
const LOOK_AGAIN: Duration = Duration::from_secs(2);
const START_NEW_READS: Duration = Duration::from_secs(24);
const ASK_WAIT: Duration = Duration::from_secs(12);
const CARRY_WAIT: Duration = Duration::from_secs(60);
const BUSY_PAUSE: Duration = Duration::from_secs(30);
const DAY_LIMIT_PAUSE: Duration = Duration::from_secs(15 * 60);
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Problem {
    #[error("Your relay can’t be reached. Check your connection.")]
    Unavailable,
    #[error("Your relay doesn’t accept this recovery phrase.")]
    Denied,
    #[error("There’s no relay at this address anymore. Set it up again to keep syncing.")]
    Gone,
    #[error("Your relay reached Cloudflare’s free daily limit. Sync goes on after midnight UTC.")]
    DayLimit,
    #[error("Your relay is busy. Sync goes on in a moment.")]
    Busy,
    #[error("Your relay is full.")]
    Full,
    #[error("Your relay sent an answer Gaz can’t read.")]
    Invalid,
    #[error("This sync file is too large for your relay.")]
    TooLarge,
    #[error("This relay already holds another sync.")]
    Taken,
    #[error("This sync was deleted. Set up a new sync instead.")]
    Deleted,
    #[error("This sync isn’t on your relay.")]
    Missing,
}

impl From<Problem> for std::io::Error {
    fn from(problem: Problem) -> Self {
        Self::other(problem)
    }
}

impl From<Problem> for TransportError {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Missing | Problem::Deleted => Self::ChainMissing,
            problem => Self::Unreadable(problem.to_string()),
        }
    }
}

pub(crate) struct Session {
    address: String,
    device: String,
    index: Mutex<Index>,
    seq: AtomicU64,
    paused: Mutex<Option<(Instant, Problem)>>,
    problem: Mutex<Option<Problem>>,
}

impl Session {
    pub(crate) fn new(address: &str) -> Arc<Self> {
        Arc::new(Self {
            address: address.to_owned(),
            device: uuid::Uuid::new_v4().simple().to_string(),
            index: Mutex::default(),
            seq: AtomicU64::new(0),
            paused: Mutex::default(),
            problem: Mutex::default(),
        })
    }

    pub(crate) fn address(&self) -> &str {
        &self.address
    }

    pub(crate) fn device(&self) -> &str {
        &self.device
    }

    pub(crate) fn seq(&self) -> u64 {
        self.seq.load(Ordering::Acquire)
    }

    pub(crate) fn problem(&self) -> Option<Problem> {
        *self.problem.lock()
    }

    fn admit(&self) -> Result<(), Problem> {
        match *self.paused.lock() {
            Some((until, problem)) if until > Instant::now() => Err(problem),
            _ => Ok(()),
        }
    }

    fn pause(&self, problem: Problem) {
        let wait = match problem {
            Problem::Busy => BUSY_PAUSE,
            Problem::DayLimit => {
                DAY_LIMIT_PAUSE.min(until_the_limit_resets(crate::vault::clock_now()))
            }
            _ => return,
        };
        *self.paused.lock() = Some((Instant::now() + wait, problem));
    }
}

pub(crate) fn token_hash(keys: &SyncKeys) -> String {
    let digest = Sha256::digest(keys.relay_token().as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn until_the_limit_resets(now: i64) -> Duration {
    Duration::from_millis((DAY_MS - now.rem_euclid(DAY_MS)).unsigned_abs())
}

pub(crate) struct Relay {
    session: Arc<Session>,
    chain: String,
    token: Zeroizing<String>,
    until: Instant,
    looked: Mutex<Option<(Instant, Result<bool, Problem>)>>,
}

impl Relay {
    pub(crate) fn new(session: Arc<Session>, keys: &SyncKeys) -> Self {
        Self {
            session,
            chain: keys.chain_tag().to_owned(),
            token: keys.relay_token(),
            until: Instant::now() + START_NEW_READS,
            looked: Mutex::default(),
        }
    }

    pub(crate) fn exists(&self) -> Result<bool, Problem> {
        let mut looked = self.looked.lock();
        if let Some((at, answer)) = *looked
            && at.elapsed() < LOOK_AGAIN
            && (answer != Ok(true) || self.session.index.lock().is_whole())
        {
            return answer;
        }
        let answer = self.look();
        *looked = Some((Instant::now(), answer));
        *self.session.problem.lock() = answer.err();
        answer
    }

    fn look(&self) -> Result<bool, Problem> {
        let mut index = self.session.index.lock();
        index.follow(&self.chain);
        for _ in 0..MOST_PAGES {
            let mut url = self.endpoint(&["changes", &self.chain])?;
            url.query_pairs_mut().extend_pairs(index.question());
            let body = match self.call(Method::GET, url, None, METADATA_LIMIT, ASK_WAIT) {
                Ok(body) => body,
                Err(Problem::Missing | Problem::Deleted) => {
                    index.start_over();
                    return Ok(false);
                }
                Err(problem) => return Err(problem),
            };
            if index.take(Page::parse(&body)?, crate::vault::clock_now())? {
                self.session.seq.store(index.seq(), Ordering::Release);
                return Ok(true);
            }
        }
        Err(Problem::Invalid)
    }

    pub(crate) fn scope(&self, scope: &str) -> Result<Vec<(String, Entry)>, Problem> {
        if !self.exists()? {
            return Err(Problem::Missing);
        }
        let index = self.session.index.lock();
        index.scope(scope).ok_or(Problem::Unavailable)
    }

    pub(crate) fn create_chain(&self) -> Result<(), Problem> {
        let url = self.endpoint(&["chain", &self.chain])?;
        self.settle(Method::PUT, url, None, ASK_WAIT)?;
        *self.looked.lock() = None;
        Ok(())
    }

    pub(crate) fn delete_chain(&self) -> Result<(), Problem> {
        let url = self.endpoint(&["chain", &self.chain])?;
        self.settle(Method::DELETE, url, None, ASK_WAIT)?;
        self.session.index.lock().start_over();
        *self.looked.lock() = None;
        Ok(())
    }

    pub(crate) fn write(&self, scope: &str, id: &str, sealed: Vec<u8>) -> Result<(), Problem> {
        if sealed.len() > MEDIA_LIMIT {
            return Err(Problem::TooLarge);
        }
        let size = sealed.len() as u64;
        let url = self.endpoint(&["file", &self.chain, scope, id])?;
        self.settle(Method::PUT, url, Some(sealed), CARRY_WAIT)?;
        let now = crate::vault::clock_now();
        self.session
            .index
            .lock()
            .wrote(&self.chain, scope, id, size, now);
        Ok(())
    }

    pub(crate) fn remove(&self, scope: &str, ids: &[String]) -> Result<(), Problem> {
        for some in ids.chunks(MOST_IDS) {
            let url = self.endpoint(&["remove", &self.chain, scope])?;
            let body = json!({ "ids": some }).to_string().into_bytes();
            self.settle(Method::POST, url, Some(body), ASK_WAIT)?;
            self.session.index.lock().removed(&self.chain, scope, some);
        }
        Ok(())
    }

    pub(crate) fn reject(&self, scope: &str, id: &str) {
        self.session.index.lock().reject(&self.chain, scope, id);
    }

    pub(crate) fn fetch(
        &self,
        scope: &str,
        wanted: &[String],
        each: impl FnMut(usize, &[u8]),
    ) -> Result<(), Problem> {
        self.fetch_until(Some(self.until), scope, wanted, each)
    }

    pub(crate) fn fetch_whole(
        &self,
        scope: &str,
        wanted: &[String],
        each: impl FnMut(usize, &[u8]),
    ) -> Result<(), Problem> {
        self.fetch_until(None, scope, wanted, each)
    }

    fn fetch_until(
        &self,
        until: Option<Instant>,
        scope: &str,
        wanted: &[String],
        mut each: impl FnMut(usize, &[u8]),
    ) -> Result<(), Problem> {
        let mut left = wanted;
        while !left.is_empty() {
            let started = left.len() < wanted.len();
            if started && until.is_some_and(|until| Instant::now() >= until) {
                return Ok(());
            }
            let asked = &left[..left.len().min(MOST_IDS)];
            let url = self.endpoint(&["read", &self.chain, scope])?;
            let body = json!({ "ids": asked, "most": BATCH_BYTES })
                .to_string()
                .into_bytes();
            let cap = MEDIA_LIMIT + MOST_IDS * HEAD_BYTES;
            let reply = match self.call(Method::POST, url, Some(body), cap, CARRY_WAIT) {
                Ok(reply) => reply,
                Err(_) if started => return Ok(()),
                Err(problem) => return Err(problem),
            };
            let files = unpack(&reply, asked)?;
            let next = files.last().map_or(asked.len(), |(at, _)| at + 1);
            if files.len() < next {
                self.session.index.lock().start_over();
            }
            let first = wanted.len() - left.len();
            for (at, sealed) in files {
                each(first + at, sealed);
            }
            left = &left[next..];
        }
        Ok(())
    }

    fn endpoint(&self, path: &[&str]) -> Result<Url, Problem> {
        endpoint(&self.session.address, path)
    }

    fn settle(
        &self,
        method: Method,
        url: Url,
        body: Option<Vec<u8>>,
        wait: Duration,
    ) -> Result<(), Problem> {
        let first = self.call(method.clone(), url.clone(), body.clone(), 1024, wait);
        let reply = match first {
            Err(Problem::Unavailable) => self.call(method, url, body, 1024, wait),
            reply => reply,
        }?;
        serde_json::from_slice::<Value>(&reply)
            .ok()
            .filter(|reply| reply.get("ok") == Some(&Value::Bool(true)))
            .map(|_| ())
            .ok_or(Problem::Invalid)
    }

    fn call(
        &self,
        method: Method,
        url: Url,
        body: Option<Vec<u8>>,
        cap: usize,
        wait: Duration,
    ) -> Result<Vec<u8>, Problem> {
        self.session.admit()?;
        let (status, reply) = self.send(method, url, body, cap, wait)?;
        if status.is_success() {
            return Ok(reply);
        }
        let problem = refusal(status, error_code(&reply).as_deref());
        self.session.pause(problem);
        Err(problem)
    }

    fn send(
        &self,
        method: Method,
        url: Url,
        body: Option<Vec<u8>>,
        cap: usize,
        wait: Duration,
    ) -> Result<(StatusCode, Vec<u8>), Problem> {
        let (_, client) = crate::http_client::HTTP
            .as_ref()
            .ok_or(Problem::Unavailable)?;
        let mut request = client
            .request(method, url)
            .timeout(wait)
            .header("authorization", format!("Bearer {}", self.token.as_str()))
            .header("x-gaz-device", self.session.device.as_str());
        if let Some(body) = body {
            request = request.body(body);
        }
        exchange(request, cap)
    }
}

fn endpoint(address: &str, path: &[&str]) -> Result<Url, Problem> {
    let mut url = relay_url(address)
        .and_then(|url| Url::parse(&url).ok())
        .ok_or(Problem::Gone)?;
    url.path_segments_mut()
        .map_err(|()| Problem::Gone)?
        .clear()
        .push("v1")
        .extend(path);
    Ok(url)
}

fn exchange(
    request: reqwest::RequestBuilder,
    cap: usize,
) -> Result<(StatusCode, Vec<u8>), Problem> {
    let (runtime, _) = crate::http_client::HTTP
        .as_ref()
        .ok_or(Problem::Unavailable)?;
    runtime.block_on(async move {
        let mut answer = request.send().await.map_err(|_| Problem::Unavailable)?;
        let status = answer.status();
        let mut reply = Vec::new();
        while let Some(chunk) = answer.chunk().await.map_err(|_| Problem::Unavailable)? {
            if reply.len() + chunk.len() > cap {
                return if status.is_success() {
                    Err(Problem::Invalid)
                } else {
                    Ok((status, Vec::new()))
                };
            }
            reply.extend_from_slice(&chunk);
        }
        Ok((status, reply))
    })
}

fn error_code(reply: &[u8]) -> Option<String> {
    let reply: Value = serde_json::from_slice(reply).ok()?;
    Some(reply.get("error")?.as_str()?.to_owned())
}

fn refusal(status: StatusCode, code: Option<&str>) -> Problem {
    match (status.as_u16(), code) {
        (_, Some("chain-missing")) => Problem::Missing,
        (_, Some("chain-deleted")) => Problem::Deleted,
        (_, Some("other-chain")) => Problem::Taken,
        (401 | 403, Some(_)) => Problem::Denied,
        (413, _) => Problem::TooLarge,
        (429, Some("busy")) => Problem::Busy,
        (429, _) => Problem::DayLimit,
        (507, _) => Problem::Full,
        (404, None) => Problem::Gone,
        (400..=499, _) => Problem::Invalid,
        _ => Problem::Unavailable,
    }
}

fn unpack<'a>(reply: &'a [u8], asked: &[String]) -> Result<Vec<(usize, &'a [u8])>, Problem> {
    let mut files = Vec::new();
    let mut rest = reply;
    let mut next = 0;
    while !rest.is_empty() {
        let (head, body) = rest.split_at_checked(HEAD_BYTES).ok_or(Problem::Invalid)?;
        let (name, size) = head.split_at(NAME_BYTES);
        let at = (next..asked.len())
            .find(|at| asked[*at].as_bytes() == name)
            .ok_or(Problem::Invalid)?;
        let size = u32::from_be_bytes(size.try_into().map_err(|_| Problem::Invalid)?) as usize;
        let (sealed, after) = body.split_at_checked(size).ok_or(Problem::Invalid)?;
        files.push((at, sealed));
        next = at + 1;
        rest = after;
    }
    Ok(files)
}
