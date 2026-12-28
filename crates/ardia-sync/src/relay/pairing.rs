use std::time::{Duration, Instant};

use ardia_state::sync_api::{JoinRequest, Joining, PhraseProblem, relay_address};
use ardia_sync_core::is_tag;
use ardia_sync_core::pairing::{Agreed, Guest, Host, Invite, PromisedGuest, new_mailbox};
use reqwest::{Method, StatusCode};
use serde_json::Value;
use zeroize::Zeroizing;

use super::{ASK_WAIT, Problem, endpoint, error_code, exchange, refusal};
use crate::SyncEngine;

const LETTER_LIMIT: usize = 16 * 1024;
const ASK_LIFE: Duration = Duration::from_secs(5 * 60);
const MOST_REQUESTS: usize = 8;
const NO_RELAY: &str = "Connecting this way needs a relay. Set one up with Cloudflare first.";
const NO_CODE: &str = "The code couldn’t be made. Try again.";
const NOT_A_RELAY: &str = "There’s no relay with this name. Check it on your other device.";
const NOT_ASKED: &str = "This device isn’t asking to connect anymore. Ask again from there.";
const TOO_LATE: &str = "Nobody approved this device in time. Ask again.";
const NOT_SAFE: &str =
    "The answer didn’t come from your other device, so nothing was shared. Ask again.";
const BUSY: &str = "Too many devices are asking right now. Try again in a few minutes.";

#[derive(Default)]
pub(crate) struct Pairing {
    requests: Vec<Request>,
    own: Option<OwnRequest<Door>>,
}

pub(super) struct Request {
    id: String,
    name: String,
    stage: Stage,
    until: Instant,
}

enum Stage {
    New(Host),
    Promised(Host),
    Revealing(Agreed, Vec<u8>),
    Shown(Agreed),
    Granting(Agreed, Vec<u8>),
    Approved(Agreed),
    Elsewhere,
}

pub(super) struct OwnRequest<D> {
    door: D,
    id: String,
    location: String,
    stage: OwnStage,
    until: Instant,
}

enum OwnStage {
    Asked(Guest),
    Promised(PromisedGuest),
    Shown(Agreed),
    Over,
}

struct Door {
    address: String,
    token: Option<Zeroizing<String>>,
}

pub(super) trait Letters {
    fn post(&self, room: &str, id: &str, step: &str, letter: &[u8]) -> Result<Posted, Problem>;
    fn letter(&self, room: &str, id: &str, step: &str) -> Result<Option<Vec<u8>>, Problem>;
}

pub(super) enum Posted {
    Yes,
    Taken,
    Expired,
}

impl Door {
    fn send(
        &self,
        method: Method,
        path: &[&str],
        body: Option<&[u8]>,
    ) -> Result<(StatusCode, Vec<u8>), Problem> {
        let (_, client) = crate::http_client::HTTP
            .as_ref()
            .ok_or(Problem::Unavailable)?;
        let mut request = client
            .request(method, endpoint(&self.address, path)?)
            .timeout(ASK_WAIT);
        if let Some(token) = &self.token {
            request = request.header("authorization", format!("Bearer {}", token.as_str()));
        }
        if let Some(body) = body {
            request = request.body(body.to_vec());
        }
        exchange(request, LETTER_LIMIT)
    }

    fn asks(&self) -> Result<Vec<String>, Problem> {
        let (status, reply) = self.send(Method::GET, &["mail"], None)?;
        if !status.is_success() {
            return Err(refusal(status, error_code(&reply).as_deref()));
        }
        let reply: Value = serde_json::from_slice(&reply).map_err(|_| Problem::Invalid)?;
        let asks = reply.get("asks").and_then(Value::as_array);
        let ids = asks.ok_or(Problem::Invalid)?.iter().take(MOST_REQUESTS);
        ids.map(|id| id.as_str().filter(|id| is_tag(id)).map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or(Problem::Invalid)
    }
}

impl Letters for Door {
    fn post(&self, room: &str, id: &str, step: &str, letter: &[u8]) -> Result<Posted, Problem> {
        let (status, reply) = self.send(Method::PUT, &[room, id, step], Some(letter))?;
        match (status, error_code(&reply).as_deref()) {
            (status, _) if status.is_success() => Ok(Posted::Yes),
            (StatusCode::CONFLICT, Some("exists")) => Ok(Posted::Taken),
            (StatusCode::NOT_FOUND, Some("expired")) => Ok(Posted::Expired),
            (status, code) => Err(refusal(status, code)),
        }
    }

    fn letter(&self, room: &str, id: &str, step: &str) -> Result<Option<Vec<u8>>, Problem> {
        let (status, reply) = self.send(Method::GET, &[room, id, step], None)?;
        match (status, error_code(&reply).as_deref()) {
            (status, _) if status.is_success() => Ok(Some(reply)),
            (StatusCode::NOT_FOUND, Some("none")) => Ok(None),
            (status, code) => Err(refusal(status, code)),
        }
    }
}

impl Request {
    pub(super) fn open(door: &impl Letters, id: String) -> Result<Option<Self>, Problem> {
        let Some(ask) = door.letter("letter", &id, "ask")? else {
            return Ok(None);
        };
        let host = Host::new(&id, &ask);
        Ok(Some(Self {
            name: host
                .as_ref()
                .map_or_else(|_| String::new(), |host| host.guest_name().to_owned()),
            stage: host.map_or(Stage::Elsewhere, Stage::New),
            until: Instant::now() + ASK_LIFE,
            id,
        }))
    }

    pub(super) fn advance(&mut self, door: &impl Letters) -> Result<(), Problem> {
        loop {
            let stage = std::mem::replace(&mut self.stage, Stage::Elsewhere);
            let (stage, waits) = match stage {
                Stage::New(host) => {
                    let posted = door.post("mail", &self.id, "commit", &host.commit());
                    match posted {
                        Ok(Posted::Yes) => (Stage::Promised(host), false),
                        Ok(_) => (Stage::Elsewhere, true),
                        Err(problem) => {
                            self.stage = Stage::New(host);
                            return Err(problem);
                        }
                    }
                }
                Stage::Promised(host) => match door.letter("letter", &self.id, "nonce") {
                    Ok(Some(nonce)) => match host.answered(&nonce) {
                        Ok((agreed, reveal)) => (Stage::Revealing(agreed, reveal), false),
                        Err(_) => (Stage::Elsewhere, true),
                    },
                    Ok(None) => (Stage::Promised(host), true),
                    Err(problem) => {
                        self.stage = Stage::Promised(host);
                        return Err(problem);
                    }
                },
                Stage::Revealing(agreed, reveal) => {
                    match door.post("mail", &self.id, "reveal", &reveal) {
                        Ok(Posted::Yes) => (Stage::Shown(agreed), true),
                        Ok(_) => (Stage::Elsewhere, true),
                        Err(problem) => {
                            self.stage = Stage::Revealing(agreed, reveal);
                            return Err(problem);
                        }
                    }
                }
                settled => (settled, true),
            };
            self.stage = stage;
            if waits {
                return Ok(());
            }
        }
    }

    pub(super) fn approve(
        &mut self,
        door: &impl Letters,
        words: &[String],
    ) -> Result<bool, Problem> {
        let (agreed, grant) = match std::mem::replace(&mut self.stage, Stage::Elsewhere) {
            Stage::Shown(agreed) => match agreed.seal(&phrase_gift(words)) {
                Ok(grant) => (agreed, grant),
                Err(_) => return Err(Problem::Invalid),
            },
            Stage::Granting(agreed, grant) => (agreed, grant),
            stage => {
                self.stage = stage;
                return Ok(false);
            }
        };
        let posted = door.post("mail", &self.id, "grant", &grant);
        let is_done = matches!(posted, Ok(Posted::Yes));
        self.stage = match posted {
            Ok(Posted::Yes) => Stage::Approved(agreed),
            Ok(_) => Stage::Elsewhere,
            Err(_) => Stage::Granting(agreed, grant),
        };
        posted.map(|_| is_done)
    }

    pub(super) fn shown(&self) -> Option<JoinRequest> {
        let (code, is_approved) = match &self.stage {
            Stage::Elsewhere => return None,
            Stage::New(_) | Stage::Promised(_) | Stage::Revealing(..) => (None, false),
            Stage::Shown(agreed) | Stage::Granting(agreed, _) => {
                (Some(agreed.code().to_owned()), false)
            }
            Stage::Approved(agreed) => (Some(agreed.code().to_owned()), true),
        };
        Some(JoinRequest {
            id: self.id.clone(),
            name: self.name.clone(),
            code,
            is_approved,
        })
    }
}

pub(super) enum Step {
    Wait,
    Grant(Zeroizing<String>),
}

pub(super) enum Refused {
    NoCode,
    Relay(Problem),
}

fn unless_it_passes<T>(answer: Result<Option<T>, Problem>) -> Result<Option<T>, String> {
    match answer {
        Ok(found) => Ok(found),
        Err(Problem::Unavailable | Problem::Busy) => Ok(None),
        Err(problem) => Err(problem.to_string()),
    }
}

impl<D: Letters> OwnRequest<D> {
    pub(super) fn ask(door: D, name: &str, location: &str) -> Result<Self, Refused> {
        let id = new_mailbox().map_err(|_| Refused::NoCode)?;
        let guest = Guest::new(&id, name).map_err(|_| Refused::NoCode)?;
        match door.post("door", &id, "ask", &guest.ask()) {
            Ok(Posted::Yes) => Ok(Self {
                door,
                id,
                location: location.to_owned(),
                stage: OwnStage::Asked(guest),
                until: Instant::now() + ASK_LIFE,
            }),
            Ok(_) => Err(Refused::Relay(Problem::Invalid)),
            Err(problem) => Err(Refused::Relay(problem)),
        }
    }

    fn letter(&self, step: &str) -> Result<Option<Vec<u8>>, String> {
        unless_it_passes(self.door.letter("door", &self.id, step))
    }

    pub(super) fn advance(&mut self) -> Result<Step, String> {
        let stage = std::mem::replace(&mut self.stage, OwnStage::Over);
        let stage = match stage {
            OwnStage::Asked(guest) => match self.letter("commit")? {
                Some(commit) => OwnStage::Promised(guest.promised(&commit).map_err(|_| NOT_SAFE)?),
                None => OwnStage::Asked(guest),
            },
            stage => stage,
        };
        let stage = match stage {
            OwnStage::Promised(guest) => match self.reveal_for(&guest)? {
                Some(reveal) => OwnStage::Shown(guest.revealed(&reveal).map_err(|_| NOT_SAFE)?),
                None => OwnStage::Promised(guest),
            },
            stage => stage,
        };
        let grant = match &stage {
            OwnStage::Shown(agreed) => match self.letter("grant")? {
                Some(grant) => Some(agreed.open(&grant).map_err(|_| NOT_SAFE)?),
                None => None,
            },
            _ => None,
        };
        self.stage = stage;
        match grant {
            None => Ok(Step::Wait),
            Some(grant) => phrase_in(&grant)
                .map(Step::Grant)
                .ok_or_else(|| NOT_SAFE.to_owned()),
        }
    }

    fn reveal_for(&self, guest: &PromisedGuest) -> Result<Option<Vec<u8>>, String> {
        let posted = self
            .door
            .post("door", &self.id, "nonce", &guest.nonce())
            .map(Some);
        match unless_it_passes(posted)? {
            None => Ok(None),
            Some(Posted::Yes) => self.letter("reveal"),
            Some(Posted::Taken) => Err(NOT_SAFE.to_owned()),
            Some(Posted::Expired) => Err(TOO_LATE.to_owned()),
        }
    }

    pub(super) fn shown(&self) -> Joining {
        match &self.stage {
            OwnStage::Shown(agreed) => Joining::Code(agreed.code().to_owned()),
            _ => Joining::Waiting,
        }
    }
}

#[derive(serde::Deserialize)]
struct Gift {
    phrase: String,
}

fn phrase_gift(words: &[String]) -> Zeroizing<Vec<u8>> {
    let mut gift = Zeroizing::new(Vec::with_capacity(512));
    gift.extend(b"{\"phrase\":\"");
    for (at, word) in words.iter().enumerate() {
        gift.extend(if at == 0 { &b""[..] } else { b" " });
        gift.extend(word.bytes().filter(u8::is_ascii_lowercase));
    }
    gift.extend(b"\"}");
    gift
}

fn phrase_in(gift: &[u8]) -> Option<Zeroizing<String>> {
    let gift: Gift = serde_json::from_slice(gift).ok()?;
    Some(Zeroizing::new(gift.phrase))
}

impl SyncEngine {
    fn own_door(&self) -> Option<Door> {
        let folder = self.published().folder.filter(|_| self.enabled())?;
        Some(Door {
            address: relay_address(&folder)?.to_owned(),
            token: Some(self.keys.keys()?.relay_token()),
        })
    }

    pub fn relay_invite(&self, words: &[String]) -> Result<Zeroizing<String>, String> {
        let door = self.own_door().ok_or(NO_RELAY)?;
        let invite = Invite::new().map_err(|_| NO_CODE)?;
        let mailbox = invite.mailbox().map_err(|_| NO_CODE)?;
        let gift = invite.seal(&phrase_gift(words)).map_err(|_| NO_CODE)?;
        match door.post("mail", &mailbox, "gift", &gift) {
            Ok(Posted::Yes) => Ok(invite.code(&door.address)),
            Ok(_) => Err(NO_CODE.to_owned()),
            Err(problem) => Err(problem.to_string()),
        }
    }

    pub fn join_requests(&self) -> Result<Vec<JoinRequest>, String> {
        let door = self.own_door().ok_or(NO_RELAY)?;
        let mut pairing = self.relay.pairing.lock();
        let asks = door.asks().map_err(|problem| problem.to_string())?;
        let now = Instant::now();
        pairing.requests.retain(|request| {
            let is_live = matches!(request.stage, Stage::Granting(..) | Stage::Approved(_))
                || asks.contains(&request.id);
            is_live && now < request.until
        });
        for id in asks {
            if pairing.requests.iter().all(|request| request.id != id) {
                let opened = Request::open(&door, id).map_err(|problem| problem.to_string())?;
                pairing.requests.extend(opened);
            }
        }
        for request in &mut pairing.requests {
            request
                .advance(&door)
                .map_err(|problem| problem.to_string())?;
        }
        Ok(pairing.requests.iter().filter_map(Request::shown).collect())
    }

    pub fn approve_join(&self, id: &str, words: &[String]) -> Result<(), String> {
        let door = self.own_door().ok_or(NO_RELAY)?;
        let mut pairing = self.relay.pairing.lock();
        let request = pairing.requests.iter_mut().find(|request| request.id == id);
        let Some(request) = request.filter(|request| Instant::now() < request.until) else {
            return Err(NOT_ASKED.to_owned());
        };
        match request.approve(&door, words) {
            Ok(true) => Ok(()),
            Ok(false) => Err(NOT_ASKED.to_owned()),
            Err(problem) => Err(problem.to_string()),
        }
    }

    pub fn decline_join(&self, id: &str) -> Result<(), String> {
        let door = self.own_door().ok_or(NO_RELAY)?;
        let mut pairing = self.relay.pairing.lock();
        if let Some(request) = pairing.requests.iter_mut().find(|request| request.id == id) {
            request.stage = Stage::Elsewhere;
        }
        let gone = door.send(Method::DELETE, &["mail", id], None);
        gone.map(|_| ()).map_err(|problem| problem.to_string())
    }

    pub fn ask_to_join(&self, location: &str) -> Result<(), String> {
        let address = relay_address(location).ok_or(NOT_A_RELAY)?;
        let door = Door {
            address: address.to_owned(),
            token: None,
        };
        let name = self.device_name.as_str();
        let name = if name.starts_with("This ") { "" } else { name };
        let mut pairing = self.relay.pairing.lock();
        let own = OwnRequest::ask(door, name, location).map_err(|refused| match refused {
            Refused::NoCode => NO_CODE.to_owned(),
            Refused::Relay(Problem::Busy) => BUSY.to_owned(),
            Refused::Relay(Problem::Gone | Problem::Invalid | Problem::Unavailable) => {
                NOT_A_RELAY.to_owned()
            }
            Refused::Relay(problem) => problem.to_string(),
        })?;
        pairing.own = Some(own);
        Ok(())
    }

    pub fn join_progress(&self) -> Joining {
        let mut pairing = self.relay.pairing.lock();
        let Some(own) = pairing.own.as_mut() else {
            return Joining::Over(TOO_LATE.to_owned());
        };
        let is_late = Instant::now() >= own.until;
        let over = match own.advance() {
            Ok(Step::Wait) if !is_late => return own.shown(),
            Ok(Step::Wait) => Joining::Over(TOO_LATE.to_owned()),
            Ok(Step::Grant(phrase)) => match self.enter_phrase(&own.location, &phrase) {
                Ok(()) => Joining::Joined,
                Err(PhraseProblem::Unavailable) if !is_late => return own.shown(),
                Err(_) => Joining::Over(NOT_SAFE.to_owned()),
            },
            Err(problem) => Joining::Over(problem),
        };
        pairing.own = None;
        over
    }

    pub fn stop_joining(&self) {
        self.relay.pairing.lock().own = None;
    }
}

#[cfg(test)]
pub(super) fn take_letter(address: &str, room: &str, id: &str, step: &str) -> Option<Vec<u8>> {
    let door = Door {
        address: address.to_owned(),
        token: None,
    };
    door.letter(room, id, step).unwrap()
}
