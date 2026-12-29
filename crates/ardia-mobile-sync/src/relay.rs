mod join;

use crate::folder::{FolderEntry, FolderError, SyncFolder};
use crate::keys::SyncKeys;
use ardia_sync_core::vault::{Name, classify, file_name};
use ardia_sync_merge::Millis;
use ardia_sync_merge::clocks::{ClockSource, Clocks};
use ardia_sync_protocol::drops::carry::Sea;
use ardia_sync_protocol::relay::joining::{LETTER_LIMIT, Letters, Posted, delivered, posted};
use ardia_sync_protocol::relay::{
    BATCH_LIMIT, Index, MEDIA_LIMIT, METADATA_LIMIT, MOST_IDS, MOST_PAGES, Page, accepted,
    endpoint, error_code, read_question, refusal, removal, unpack,
};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use zeroize::Zeroizing;

pub use ardia_sync_protocol::relay::{
    MOVED, Problem, joining, moved_places, relay_address, relay_called, relay_location, relay_name,
    relay_url,
};

pub use join::{Join, JoinStep, is_invite};

const LOOK_AGAIN: Millis = 2_000;
const START_NEW_READS: Millis = 24_000;
const ASK_WAIT_MS: u32 = 12_000;
const CARRY_WAIT_MS: u32 = 60_000;
const SETTLED_LIMIT: usize = 1024;
const SEALING_ROOM: usize = 4096;
const LARGEST_PART: usize = 1_900_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayMethod {
    Get,
    Put,
    Post,
    Delete,
}

#[derive(Clone, PartialEq, Eq)]
pub struct RelayRequest {
    pub method: RelayMethod,
    pub url: String,
    pub token: Option<String>,
    pub device: Option<String>,
    pub body: Option<Vec<u8>>,
    pub most_bytes: u64,
    pub wait_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayReply {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayLost {
    Unreachable,
    Stopped,
    TooLong,
}

pub trait RelayWire: Send + Sync {
    fn send(&self, request: RelayRequest) -> Result<RelayReply, RelayLost>;
}

#[derive(Default)]
struct Ahead {
    scope: String,
    wanted: Vec<String>,
    held: HashMap<String, Vec<u8>>,
    began: Millis,
    landed: bool,
    over: bool,
}

pub struct RelayFolder {
    address: String,
    chain: String,
    token: Zeroizing<String>,
    device: String,
    wire: Arc<dyn RelayWire>,
    clocks: ClockSource,
    index: Mutex<Index>,
    looked: Mutex<Option<(Millis, Result<bool, Problem>)>>,
    ahead: Mutex<Ahead>,
    paused: Mutex<Option<(Millis, Problem)>>,
    problem: Mutex<Option<Problem>>,
    seq: AtomicU64,
    left_off: AtomicBool,
}

enum Trouble {
    Stopped,
    Relay(Problem),
}

impl From<Problem> for Trouble {
    fn from(problem: Problem) -> Self {
        Self::Relay(problem)
    }
}

impl Trouble {
    fn problem(self) -> Problem {
        match self {
            Self::Stopped => Problem::Unavailable,
            Self::Relay(problem) => problem,
        }
    }

    fn on_the_folder(self) -> FolderError {
        match self.problem() {
            Problem::Unavailable | Problem::Busy | Problem::DayLimit => FolderError::TimedOut,
            Problem::Missing | Problem::Deleted => FolderError::Missing,
            Problem::TooLarge => FolderError::TooLarge,
            problem => FolderError::Io(problem.to_string()),
        }
    }
}

impl RelayFolder {
    pub fn new(address: &str, keys: &SyncKeys, wire: Arc<dyn RelayWire>) -> Option<RelayFolder> {
        RelayFolder::timed(address, keys, wire, Arc::new(Clocks::read))
    }

    pub fn timed(
        address: &str,
        keys: &SyncKeys,
        wire: Arc<dyn RelayWire>,
        clocks: ClockSource,
    ) -> Option<RelayFolder> {
        relay_url(address)?;
        Some(RelayFolder {
            address: address.to_owned(),
            chain: keys.chain_tag().to_owned(),
            token: keys.relay_token(),
            device: crate::keys::new_device_id().ok()?,
            wire,
            clocks,
            index: Mutex::default(),
            looked: Mutex::default(),
            ahead: Mutex::default(),
            paused: Mutex::default(),
            problem: Mutex::default(),
            seq: AtomicU64::new(0),
            left_off: AtomicBool::new(false),
        })
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn problem(&self) -> Option<Problem> {
        *self.problem.lock()
    }

    pub fn has_heard_of(&self, seq: u64) -> bool {
        self.seq.load(Ordering::Acquire) >= seq
    }

    pub fn take_left_off(&self) -> bool {
        self.left_off.swap(false, Ordering::AcqRel)
    }

    pub fn live(&self) -> Option<RelayRequest> {
        Some(RelayRequest {
            method: RelayMethod::Get,
            url: endpoint(&self.address, &["live", &self.chain]).ok()?.into(),
            token: Some(self.token.as_str().to_owned()),
            device: Some(self.device.clone()),
            body: None,
            most_bytes: 4096,
            wait_ms: ASK_WAIT_MS,
        })
    }

    pub fn holds_the_chain(&self) -> Result<bool, Problem> {
        let mut looked = self.looked.lock();
        let now = (self.clocks)().passed;
        if let Some((at, answer)) = *looked
            && (0..LOOK_AGAIN).contains(&(now - at))
            && (answer != Ok(true) || self.index.lock().is_whole())
        {
            return answer;
        }
        let answer = match self.look() {
            Err(Trouble::Stopped) => return Err(Problem::Unavailable),
            answer => answer.map_err(Trouble::problem),
        };
        *looked = Some(((self.clocks)().passed, answer));
        *self.problem.lock() = answer.err();
        answer
    }

    fn look(&self) -> Result<bool, Trouble> {
        let mut index = self.index.lock();
        index.follow(&self.chain);
        for _ in 0..MOST_PAGES {
            let mut url = endpoint(&self.address, &["changes", &self.chain])?;
            url.query_pairs_mut().extend_pairs(index.question());
            let body = match self.call(
                RelayMethod::Get,
                url.as_str(),
                None,
                METADATA_LIMIT,
                ASK_WAIT_MS,
            ) {
                Ok(body) => body,
                Err(Trouble::Relay(Problem::Missing | Problem::Deleted)) => {
                    index.start_over();
                    return Ok(false);
                }
                Err(trouble) => return Err(trouble),
            };
            if index.take(Page::parse(&body)?, (self.clocks)().wall)? {
                self.seq.store(index.seq(), Ordering::Release);
                return Ok(true);
            }
        }
        Err(Problem::Invalid.into())
    }

    fn admit(&self) -> Result<(), Problem> {
        match *self.paused.lock() {
            Some((until, problem)) if until > (self.clocks)().passed => Err(problem),
            _ => Ok(()),
        }
    }

    fn call(
        &self,
        method: RelayMethod,
        url: &str,
        body: Option<&[u8]>,
        most_bytes: usize,
        wait_ms: u32,
    ) -> Result<Vec<u8>, Trouble> {
        let reply = self.ask(method, url, body, most_bytes, wait_ms)?;
        if (200..=299).contains(&reply.status) {
            return Ok(reply.body);
        }
        Err(self.refused(&reply).into())
    }

    fn ask(
        &self,
        method: RelayMethod,
        url: &str,
        body: Option<&[u8]>,
        most_bytes: usize,
        wait_ms: u32,
    ) -> Result<RelayReply, Trouble> {
        self.admit()?;
        let reply = self.wire.send(RelayRequest {
            method,
            url: url.to_owned(),
            token: Some(self.token.as_str().to_owned()),
            device: Some(self.device.clone()),
            body: body.map(<[u8]>::to_vec),
            most_bytes: most_bytes as u64,
            wait_ms,
        });
        match reply {
            Ok(reply) if reply.body.len() <= most_bytes => Ok(reply),
            Ok(_) | Err(RelayLost::TooLong) => Err(Problem::Invalid.into()),
            Err(RelayLost::Stopped) => Err(Trouble::Stopped),
            Err(RelayLost::Unreachable) => Err(Problem::Unavailable.into()),
        }
    }

    fn refused(&self, reply: &RelayReply) -> Problem {
        let problem = refusal(reply.status, error_code(&reply.body).as_deref());
        let now = (self.clocks)();
        if let Some(wait) = problem.pause_ms(now.wall) {
            *self.paused.lock() = Some((now.passed + wait, problem));
        }
        problem
    }

    fn settled(
        &self,
        method: RelayMethod,
        path: &[&str],
        body: Option<&[u8]>,
        wait_ms: u32,
    ) -> Result<(), Trouble> {
        let url = endpoint(&self.address, path)?;
        let send = || self.call(method, url.as_str(), body, SETTLED_LIMIT, wait_ms);
        let reply = match send() {
            Err(Trouble::Relay(Problem::Unavailable)) => send(),
            reply => reply,
        };
        Ok(accepted(&reply?)?)
    }

    fn settle(
        &self,
        method: RelayMethod,
        path: &[&str],
        body: Option<&[u8]>,
        wait_ms: u32,
    ) -> Result<(), FolderError> {
        self.settled(method, path, body, wait_ms)
            .map_err(|trouble| {
                let problem = match &trouble {
                    Trouble::Stopped => None,
                    Trouble::Relay(problem) => Some(*problem),
                };
                if matches!(problem, Some(Problem::Missing | Problem::Deleted)) {
                    *self.looked.lock() = None;
                } else if problem.is_some() {
                    *self.problem.lock() = problem;
                }
                trouble.on_the_folder()
            })
    }

    fn in_the_chain<'a>(&self, path: &'a str) -> Result<Vec<&'a str>, FolderError> {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.first() == Some(&self.chain.as_str()) && parts.len() <= 3 {
            Ok(parts)
        } else {
            Err(FolderError::Io("a relay holds nothing there".into()))
        }
    }

    fn scope_of<'a>(&self, path: &'a str) -> Result<&'a str, FolderError> {
        match self.in_the_chain(path)?.as_slice() {
            [_, scope] => Ok(scope),
            _ => Err(FolderError::Io("a relay holds nothing there".into())),
        }
    }

    fn file_of<'a>(&self, path: &'a str) -> Result<(&'a str, String), FolderError> {
        if let [_, scope, name] = self.in_the_chain(path)?.as_slice()
            && let Name::File(id) = classify(name)
        {
            return Ok((scope, id));
        }
        Err(FolderError::Io("a relay holds nothing there".into()))
    }

    fn files_in(&self, scope: &str) -> Result<Vec<FolderEntry>, FolderError> {
        match self.holds_the_chain() {
            Ok(true) => {}
            Ok(false) => return Err(FolderError::TimedOut),
            Err(problem) => return Err(Trouble::from(problem).on_the_folder()),
        }
        let files = self
            .index
            .lock()
            .scope(scope)
            .ok_or(FolderError::TimedOut)?;
        Ok(files
            .into_iter()
            .map(|(id, entry)| FolderEntry {
                name: file_name(&id),
                directory: false,
                size: entry.size,
                modified_ms: Some(entry.made),
                downloaded: true,
            })
            .collect())
    }

    fn fetch(&self, scope: &str, asked: &[String]) -> Result<Vec<(String, Vec<u8>)>, Trouble> {
        let url = endpoint(&self.address, &["read", &self.chain, scope])?;
        let reply = self.call(
            RelayMethod::Post,
            url.as_str(),
            Some(&read_question(asked)),
            BATCH_LIMIT,
            CARRY_WAIT_MS,
        )?;
        let files = unpack(&reply, asked)?;
        let answered = files.last().map_or(asked.len(), |(at, _)| at + 1);
        if files.len() < answered {
            self.index.lock().start_over();
        }
        Ok(files
            .into_iter()
            .filter_map(|(at, sealed)| Some((asked.get(at)?.clone(), sealed.to_vec())))
            .collect())
    }
}

impl Ahead {
    fn batch(&mut self, scope: &str, id: &str) -> Vec<String> {
        if self.scope == scope
            && let Some(at) = self.wanted.iter().position(|wanted| wanted == id)
        {
            self.wanted.drain(..at);
            return self.wanted.iter().take(MOST_IDS).cloned().collect();
        }
        vec![id.to_owned()]
    }
}

impl SyncFolder for RelayFolder {
    fn list(&self, path: &str) -> Result<Vec<FolderEntry>, FolderError> {
        if !path.is_empty() {
            return self.files_in(self.scope_of(path)?);
        }
        let holds = self
            .holds_the_chain()
            .map_err(|problem| Trouble::from(problem).on_the_folder())?;
        Ok(holds
            .then(|| FolderEntry {
                name: self.chain.clone(),
                directory: true,
                size: 0,
                modified_ms: None,
                downloaded: true,
            })
            .into_iter()
            .collect())
    }

    fn read(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FolderError> {
        let (scope, id) = self.file_of(path)?;
        let mut ahead = self.ahead.lock();
        if ahead.scope != scope {
            *ahead = Ahead {
                scope: scope.to_owned(),
                began: (self.clocks)().passed,
                ..Ahead::default()
            };
        }
        if !ahead.held.contains_key(&id) {
            let passed = (self.clocks)().passed;
            if ahead.landed && !ahead.over && passed - ahead.began >= START_NEW_READS {
                ahead.over = true;
                self.left_off.store(true, Ordering::Release);
            }
            if ahead.over {
                return Err(FolderError::NotYet);
            }
            let asked = ahead.batch(scope, &id);
            match self.fetch(scope, &asked) {
                Ok(files) => {
                    ahead.landed = true;
                    ahead.held = files.into_iter().collect();
                }
                Err(_) if ahead.landed => {
                    ahead.over = true;
                    return Err(FolderError::NotYet);
                }
                Err(_) => return Err(FolderError::TimedOut),
            }
        }
        let sealed = ahead.held.remove(&id).ok_or(FolderError::Missing)?;
        if sealed.len() as u64 > max_bytes {
            return Err(FolderError::TooLarge);
        }
        Ok(sealed)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FolderError> {
        let (scope, id) = self.file_of(path)?;
        if bytes.len() > MEDIA_LIMIT {
            return Err(FolderError::TooLarge);
        }
        self.settle(
            RelayMethod::Put,
            &["file", &self.chain, scope, &id],
            Some(bytes),
            CARRY_WAIT_MS,
        )?;
        let now = (self.clocks)().wall;
        self.index
            .lock()
            .wrote(&self.chain, scope, &id, bytes.len() as u64, now);
        Ok(())
    }

    fn create_directory(&self, path: &str) -> Result<(), FolderError> {
        if self.in_the_chain(path)?.len() == 1 {
            self.settle(RelayMethod::Put, &["chain", &self.chain], None, ASK_WAIT_MS)?;
            *self.looked.lock() = None;
        }
        Ok(())
    }

    fn remove(&self, path: &str) -> Result<(), FolderError> {
        let (scope, id) = self.file_of(path)?;
        let directory = format!("{}/{scope}", self.chain);
        self.remove_files(&directory, &[id])
    }

    fn start_a_check(&self) {
        *self.looked.lock() = None;
    }

    fn read_ahead(&self, directory: &str, ids: &[String]) {
        let Ok(scope) = self.scope_of(directory) else {
            return;
        };
        *self.ahead.lock() = Ahead {
            scope: scope.to_owned(),
            wanted: ids.to_vec(),
            began: (self.clocks)().passed,
            ..Ahead::default()
        };
    }

    fn remove_files(&self, directory: &str, ids: &[String]) -> Result<(), FolderError> {
        let scope = self.scope_of(directory)?;
        for some in ids.chunks(MOST_IDS) {
            self.settle(
                RelayMethod::Post,
                &["remove", &self.chain, scope],
                Some(&removal(some)),
                ASK_WAIT_MS,
            )?;
            self.index.lock().removed(&self.chain, scope, some);
        }
        Ok(())
    }

    fn files(&self) -> Option<&dyn Sea> {
        Some(self)
    }

    fn largest_payload(&self) -> Option<usize> {
        Some(MEDIA_LIMIT - SEALING_ROOM)
    }

    fn knows_when_it_is_empty(&self) -> bool {
        true
    }
}

impl Sea for RelayFolder {
    fn place(&self) -> String {
        format!("{}/{}", self.address, self.chain)
    }

    fn put(&self, blob: &str, part: u64, sealed: Vec<u8>) -> Result<(), Problem> {
        if sealed.len() > LARGEST_PART {
            return Err(Problem::TooLarge);
        }
        let path = ["drop", blob, &part.to_string()];
        self.settled(RelayMethod::Put, &path, Some(&sealed), CARRY_WAIT_MS)
            .map_err(Trouble::problem)
    }

    fn get(&self, blob: &str, part: u64) -> Result<Option<Vec<u8>>, Problem> {
        let url = endpoint(&self.address, &["drop", blob, &part.to_string()])?;
        let reply = self
            .ask(
                RelayMethod::Get,
                url.as_str(),
                None,
                LARGEST_PART,
                CARRY_WAIT_MS,
            )
            .map_err(Trouble::problem)?;
        if (200..=299).contains(&reply.status) {
            return Ok(Some(reply.body));
        }
        if reply.status == 404 && error_code(&reply.body).as_deref() == Some("none") {
            return Ok(None);
        }
        Err(self.refused(&reply))
    }

    fn delete(&self, blob: &str) -> Result<(), Problem> {
        self.settled(RelayMethod::Delete, &["drop", blob], None, ASK_WAIT_MS)
            .map_err(Trouble::problem)
    }
}

pub struct Door {
    address: String,
    wire: Arc<dyn RelayWire>,
}

impl Door {
    pub fn new(address: &str, wire: Arc<dyn RelayWire>) -> Door {
        Door {
            address: address.to_owned(),
            wire,
        }
    }

    fn send(
        &self,
        method: RelayMethod,
        path: &[&str],
        body: Option<&[u8]>,
    ) -> Result<(u16, Vec<u8>), Problem> {
        let reply = self
            .wire
            .send(RelayRequest {
                method,
                url: endpoint(&self.address, path)?.into(),
                token: None,
                device: None,
                body: body.map(<[u8]>::to_vec),
                most_bytes: LETTER_LIMIT as u64,
                wait_ms: ASK_WAIT_MS,
            })
            .map_err(|lost| match lost {
                RelayLost::TooLong => Problem::Invalid,
                RelayLost::Unreachable | RelayLost::Stopped => Problem::Unavailable,
            })?;
        if reply.body.len() > LETTER_LIMIT {
            return Err(Problem::Invalid);
        }
        Ok((reply.status, reply.body))
    }
}

impl Letters for Door {
    fn post(&self, room: &str, id: &str, step: &str, letter: &[u8]) -> Result<Posted, Problem> {
        let (status, reply) = self.send(RelayMethod::Put, &[room, id, step], Some(letter))?;
        posted(status, &reply)
    }

    fn letter(&self, room: &str, id: &str, step: &str) -> Result<Option<Vec<u8>>, Problem> {
        let (status, reply) = self.send(RelayMethod::Get, &[room, id, step], None)?;
        delivered(status, reply)
    }
}
