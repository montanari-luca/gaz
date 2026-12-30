use ardia_sync_core::pairing::{Agreed, Guest, Invite, PromisedGuest, new_mailbox};
use zeroize::Zeroizing;

use super::{Problem, error_code, refusal};

pub const LETTER_LIMIT: usize = 16 * 1024;
pub const ASK_LIFE_MS: u32 = 5 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Over {
    #[error("The code couldn’t be made. Try again.")]
    NoCode,
    #[error("There’s no relay with this name. Check it on your other device.")]
    NotARelay,
    #[error("Too many devices are asking right now. Try again in a few minutes.")]
    Crowded,
    #[error("Nobody approved this device in time. Ask again.")]
    TooLate,
    #[error("The answer didn’t come from your other device, so nothing was shared. Ask again.")]
    NotSafe,
    #[error("This code was used already or ran out. Show a new one on your computer.")]
    Used,
    #[error(transparent)]
    Relay(Problem),
}

pub enum Posted {
    Yes,
    Taken,
    Expired,
}

pub trait Letters {
    fn post(&self, room: &str, id: &str, step: &str, letter: &[u8]) -> Result<Posted, Problem>;
    fn letter(&self, room: &str, id: &str, step: &str) -> Result<Option<Vec<u8>>, Problem>;
}

pub fn posted(status: u16, reply: &[u8]) -> Result<Posted, Problem> {
    match (status, error_code(reply).as_deref()) {
        (200..=299, _) => Ok(Posted::Yes),
        (409, Some("exists")) => Ok(Posted::Taken),
        (404, Some("expired")) => Ok(Posted::Expired),
        (status, code) => Err(refusal(status, code)),
    }
}

pub fn delivered(status: u16, reply: Vec<u8>) -> Result<Option<Vec<u8>>, Problem> {
    match (status, error_code(&reply).as_deref()) {
        (200..=299, _) => Ok(Some(reply)),
        (404, Some("none")) => Ok(None),
        (status, code) => Err(refusal(status, code)),
    }
}

pub struct Invited<D> {
    door: D,
    invite: Invite,
}

impl<D: Letters> Invited<D> {
    pub fn new(door: D, invite: Invite) -> Self {
        Self { door, invite }
    }

    pub fn take(&self) -> Result<Zeroizing<String>, Over> {
        let mailbox = self.invite.mailbox().map_err(|_| Over::NotSafe)?;
        let gift = match self.door.letter("door", &mailbox, "gift") {
            Ok(gift) => gift.ok_or(Over::Used)?,
            Err(Problem::Gone | Problem::Invalid) => return Err(Over::NotARelay),
            Err(problem) => return Err(Over::Relay(problem)),
        };
        let gift = self.invite.open(&gift).map_err(|_| Over::NotSafe)?;
        phrase_in(&gift).ok_or(Over::NotSafe)
    }
}

pub struct OwnRequest<D> {
    door: D,
    id: String,
    stage: OwnStage,
}

enum OwnStage {
    Asked(Guest),
    Promised(PromisedGuest),
    Shown(Agreed),
    Over,
}

pub enum Step {
    Wait,
    Grant(Zeroizing<String>),
}

fn unless_it_passes<T>(answer: Result<Option<T>, Problem>) -> Result<Option<T>, Over> {
    match answer {
        Ok(found) => Ok(found),
        Err(Problem::Unavailable | Problem::Busy) => Ok(None),
        Err(problem) => Err(Over::Relay(problem)),
    }
}

impl<D: Letters> OwnRequest<D> {
    pub fn ask(door: D, name: &str) -> Result<Self, Over> {
        let id = new_mailbox().map_err(|_| Over::NoCode)?;
        let guest = Guest::new(&id, name).map_err(|_| Over::NoCode)?;
        match door.post("door", &id, "ask", &guest.ask()) {
            Ok(Posted::Yes) => Ok(Self {
                door,
                id,
                stage: OwnStage::Asked(guest),
            }),
            Err(Problem::Busy) => Err(Over::Crowded),
            Ok(_) | Err(Problem::Gone | Problem::Invalid | Problem::Unavailable) => {
                Err(Over::NotARelay)
            }
            Err(problem) => Err(Over::Relay(problem)),
        }
    }

    fn letter(&self, step: &str) -> Result<Option<Vec<u8>>, Over> {
        unless_it_passes(self.door.letter("door", &self.id, step))
    }

    pub fn advance(&mut self) -> Result<Step, Over> {
        let stage = std::mem::replace(&mut self.stage, OwnStage::Over);
        let stage = match stage {
            OwnStage::Asked(guest) => match self.letter("commit")? {
                Some(commit) => {
                    OwnStage::Promised(guest.promised(&commit).map_err(|_| Over::NotSafe)?)
                }
                None => OwnStage::Asked(guest),
            },
            stage => stage,
        };
        let stage = match stage {
            OwnStage::Promised(guest) => match self.reveal_for(&guest)? {
                Some(reveal) => {
                    OwnStage::Shown(guest.revealed(&reveal).map_err(|_| Over::NotSafe)?)
                }
                None => OwnStage::Promised(guest),
            },
            stage => stage,
        };
        let grant = match &stage {
            OwnStage::Shown(agreed) => match self.letter("grant")? {
                Some(grant) => Some(agreed.open(&grant).map_err(|_| Over::NotSafe)?),
                None => None,
            },
            _ => None,
        };
        self.stage = stage;
        match grant {
            None => Ok(Step::Wait),
            Some(grant) => phrase_in(&grant).map(Step::Grant).ok_or(Over::NotSafe),
        }
    }

    fn reveal_for(&self, guest: &PromisedGuest) -> Result<Option<Vec<u8>>, Over> {
        let posted = self
            .door
            .post("door", &self.id, "nonce", &guest.nonce())
            .map(Some);
        match unless_it_passes(posted)? {
            None => Ok(None),
            Some(Posted::Yes) => self.letter("reveal"),
            Some(Posted::Taken) => Err(Over::NotSafe),
            Some(Posted::Expired) => Err(Over::TooLate),
        }
    }

    pub fn code(&self) -> Option<&str> {
        match &self.stage {
            OwnStage::Shown(agreed) => Some(agreed.code()),
            _ => None,
        }
    }
}

#[derive(serde::Deserialize)]
struct Gift {
    phrase: String,
}

#[must_use]
pub fn phrase_gift(words: &[String]) -> Zeroizing<Vec<u8>> {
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
