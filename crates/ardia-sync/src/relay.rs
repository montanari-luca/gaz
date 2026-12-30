mod cloudflare;
mod cloudflare_login;
mod drops;
#[cfg(test)]
mod drops_tests;
pub(crate) mod engine;
#[cfg(test)]
mod files_tests;
mod live;
mod moving;
#[cfg(test)]
mod moving_tests;
mod pairing;
#[cfg(test)]
mod pairing_tests;
#[cfg(test)]
pub(crate) mod phone_tests;
#[cfg(test)]
mod profiles_tests;
pub mod setup;
#[cfg(test)]
mod setup_tests;
#[cfg(test)]
pub(crate) mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ardia_state::sync_engine::sync_core::SyncKeys;
use ardia_sync_protocol::relay::{
    BATCH_LIMIT, Index, METADATA_LIMIT, MOST_IDS, MOST_PAGES, Page, accepted, endpoint, error_code,
    read_question, refusal, removal, unpack,
};
pub(crate) use ardia_sync_protocol::relay::{Entry, MEDIA_LIMIT, Problem};
use parking_lot::Mutex;
use reqwest::{Method, StatusCode};
use sha2::{Digest as _, Sha256};
use url::Url;
use zeroize::Zeroizing;

const LOOK_AGAIN: Duration = Duration::from_secs(2);
const START_NEW_READS: Duration = Duration::from_secs(24);
const ASK_WAIT: Duration = Duration::from_secs(12);
const CARRY_WAIT: Duration = Duration::from_secs(60);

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
        if let Some(wait) = problem.pause_ms(crate::vault::clock_now()) {
            let wait = Duration::from_millis(wait.unsigned_abs());
            *self.paused.lock() = Some((Instant::now() + wait, problem));
        }
    }
}

pub(crate) fn token_hash(keys: &SyncKeys) -> String {
    let digest = Sha256::digest(keys.relay_token().as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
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
            self.settle(Method::POST, url, Some(removal(some)), ASK_WAIT)?;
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
            let body = Some(read_question(asked));
            let reply = match self.call(Method::POST, url, body, BATCH_LIMIT, CARRY_WAIT) {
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
        accepted(&reply)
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
        let problem = refusal(status.as_u16(), error_code(&reply).as_deref());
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
