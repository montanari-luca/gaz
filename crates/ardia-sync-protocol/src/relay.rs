mod address;
mod index;
pub mod joining;
mod moving;

use ardia_sync_merge::TransportError;
use serde_json::{Value, json};
use url::Url;

pub use address::{relay_address, relay_called, relay_location, relay_name, relay_url};
pub use index::{Entry, Index, Page};
pub use moving::{MOVED, move_note, moved_places};

pub const MEDIA_LIMIT: usize = 4_000_000;
pub const METADATA_LIMIT: usize = 4 * 1024 * 1024;
pub const MOST_IDS: usize = 500;
pub const BATCH_BYTES: usize = 2_000_000;
pub const BATCH_LIMIT: usize = MEDIA_LIMIT + MOST_IDS * HEAD_BYTES;
pub const MOST_PAGES: usize = 1_000;
const NAME_BYTES: usize = 26;
const HEAD_BYTES: usize = NAME_BYTES + 4;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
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

impl Problem {
    #[must_use]
    pub fn pause_ms(self, now: i64) -> Option<i64> {
        match self {
            Self::Busy => Some(30_000),
            Self::DayLimit => Some((DAY_MS - now.rem_euclid(DAY_MS)).min(15 * 60_000)),
            _ => None,
        }
    }
}

pub fn endpoint(address: &str, path: &[&str]) -> Result<Url, Problem> {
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

#[must_use]
pub fn error_code(reply: &[u8]) -> Option<String> {
    let reply: Value = serde_json::from_slice(reply).ok()?;
    Some(reply.get("error")?.as_str()?.to_owned())
}

#[must_use]
pub fn refusal(status: u16, code: Option<&str>) -> Problem {
    match (status, code) {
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

pub fn accepted(reply: &[u8]) -> Result<(), Problem> {
    serde_json::from_slice::<Value>(reply)
        .ok()
        .filter(|reply| reply.get("ok") == Some(&Value::Bool(true)))
        .map(|_| ())
        .ok_or(Problem::Invalid)
}

#[must_use]
pub fn read_question(ids: &[String]) -> Vec<u8> {
    json!({ "ids": ids, "most": BATCH_BYTES })
        .to_string()
        .into_bytes()
}

#[must_use]
pub fn removal(ids: &[String]) -> Vec<u8> {
    json!({ "ids": ids }).to_string().into_bytes()
}

pub fn unpack<'a>(reply: &'a [u8], asked: &[String]) -> Result<Vec<(usize, &'a [u8])>, Problem> {
    let mut files = Vec::new();
    let mut rest = reply;
    let mut next = 0;
    while !rest.is_empty() {
        let (head, body) = rest.split_at_checked(HEAD_BYTES).ok_or(Problem::Invalid)?;
        let (name, size) = head.split_at(NAME_BYTES);
        let at = asked
            .iter()
            .enumerate()
            .skip(next)
            .find(|(_, id)| id.as_bytes() == name)
            .map(|(at, _)| at)
            .ok_or(Problem::Invalid)?;
        let size = u32::from_be_bytes(size.try_into().map_err(|_| Problem::Invalid)?) as usize;
        let (sealed, after) = body.split_at_checked(size).ok_or(Problem::Invalid)?;
        files.push((at, sealed));
        next = at + 1;
        rest = after;
    }
    Ok(files)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_ends_when_the_reason_for_it_does() {
        assert_eq!(Problem::Busy.pause_ms(5), Some(30_000));
        assert_eq!(Problem::DayLimit.pause_ms(0), Some(15 * 60_000));
        assert_eq!(Problem::DayLimit.pause_ms(DAY_MS - 1), Some(1));
        assert_eq!(Problem::DayLimit.pause_ms(-1), Some(1));
        assert_eq!(Problem::Unavailable.pause_ms(0), None);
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
}
