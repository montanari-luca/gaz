use ardia_state::sync_api::{JoinRequest, Joining, SyncState, relay_location};
use ardia_sync_core::pairing::Invite;
use ardia_sync_protocol::relay::joining::{Letters, OwnRequest, Posted, Step};

use super::Problem;
use super::pairing::{Request, take_letter};
use super::tests::on_relay;
use crate::tests::{Mac, mac};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

fn request(device: &Mac) -> JoinRequest {
    let mut requests = device.engine.join_requests().unwrap();
    assert_eq!(requests.len(), 1);
    requests.remove(0)
}

#[test]
fn a_new_device_joins_after_both_show_the_same_code_and_one_is_approved() {
    let (one, host) = on_relay("One");
    let words = one.engine.recovery_words().unwrap();
    let two = mac("Two");
    assert_eq!(one.engine.join_requests(), Ok(vec![]));
    two.engine
        .ask_to_join(&relay_location(&host.address))
        .unwrap();
    assert_eq!(two.engine.join_progress(), Joining::Waiting);

    let asked = request(&one);
    assert_eq!((asked.name.as_str(), asked.code.as_ref()), ("Two", None));
    assert!(one.engine.approve_join(&asked.id, &words).is_err());
    assert_eq!(two.engine.join_progress(), Joining::Waiting);
    let asked = request(&one);
    let code = asked.code.clone().unwrap();
    assert_eq!(two.engine.join_progress(), Joining::Code(code.clone()));
    assert_eq!(two.engine.join_progress(), Joining::Code(code));
    assert_eq!(two.engine.status().state, SyncState::Off);

    assert!(one.engine.approve_join("someone-else", &words).is_err());
    one.engine.approve_join(&asked.id, &words).unwrap();
    assert!(request(&one).is_approved);
    assert_eq!(two.engine.join_progress(), Joining::Joined);
    assert_eq!(two.engine.recovery_words(), Some(words));
    assert_eq!(
        two.engine.published().folder,
        Some(relay_location(&host.address))
    );
    assert!(matches!(two.engine.join_progress(), Joining::Over(_)));
}

#[test]
fn a_declined_device_gets_nothing_and_can_ask_again() {
    let (one, host) = on_relay("One");
    let location = relay_location(&host.address);
    let two = mac("Two");
    two.engine.ask_to_join(&location).unwrap();
    request(&one);
    two.engine.join_progress();
    let asked = request(&one);
    one.engine.decline_join(&asked.id).unwrap();
    assert_eq!(one.engine.join_requests(), Ok(vec![]));
    assert!(take_letter(&host.address, "door", &asked.id, "grant").is_none());
    assert!(!two.engine.enabled());

    two.engine.ask_to_join(&location).unwrap();
    assert_ne!(request(&one).id, asked.id);
    two.engine.stop_joining();
    assert!(matches!(two.engine.join_progress(), Joining::Over(_)));
}

#[test]
fn only_one_of_two_computers_answers_a_new_device() {
    let (one, host) = on_relay("One");
    let location = relay_location(&host.address);
    let words = one.engine.recovery_words().unwrap();
    let other = mac("Other");
    other
        .engine
        .enter_phrase(&location, &words.join(" "))
        .unwrap();
    let two = mac("Two");
    two.engine.ask_to_join(&location).unwrap();
    request(&one);
    assert_eq!(other.engine.join_requests(), Ok(vec![]));
    two.engine.join_progress();
    let code = request(&one).code;
    assert!(code.is_some());
    assert_eq!(other.engine.join_requests(), Ok(vec![]));
}

#[test]
fn a_scanned_code_opens_the_phrase_once() {
    let (one, host) = on_relay("One");
    let words = one.engine.recovery_words().unwrap();
    let code = one.engine.relay_invite(&words).unwrap();
    assert!(
        words
            .iter()
            .all(|word| word.len() < 4 || !code.contains(word))
    );
    let (invite, address) = Invite::read(&code).unwrap();
    assert_eq!(address, host.address);
    let mailbox = invite.mailbox().unwrap();
    let gift = take_letter(&host.address, "door", &mailbox, "gift").unwrap();
    let gift = invite.open(&gift).unwrap();
    assert_eq!(
        *gift,
        format!(r#"{{"phrase":"{}"}}"#, words.join(" ")).into_bytes()
    );
    assert!(take_letter(&host.address, "door", &mailbox, "gift").is_none());
    let phone = mac("Phone");
    assert!(phone.engine.relay_invite(&words).is_err());
}

#[test]
fn asking_at_a_place_that_is_no_relay_says_so() {
    let two = mac("Two");
    for place in ["127.0.0.1:1", "not a place"] {
        let asked = two.engine.ask_to_join(&relay_location(place));
        assert!(asked.unwrap_err().contains("no relay with this name"));
    }
    assert!(two.engine.join_requests().is_err());
}

type Sent = BTreeMap<(String, String), Vec<u8>>;

#[derive(Clone, Default)]
struct Room {
    letters: Rc<RefCell<Sent>>,
    loses_replies: Rc<Cell<bool>>,
}

impl Room {
    fn reply<T>(&self, answer: T) -> Result<T, Problem> {
        if self.loses_replies.get() {
            Err(Problem::Unavailable)
        } else {
            Ok(answer)
        }
    }
}

impl Letters for Room {
    fn post(&self, room: &str, id: &str, step: &str, letter: &[u8]) -> Result<Posted, Problem> {
        assert_eq!(room == "door", ["ask", "nonce"].contains(&step));
        let mut letters = self.letters.borrow_mut();
        let known = letters
            .entry((id.to_owned(), step.to_owned()))
            .or_insert_with(|| letter.to_vec());
        self.reply(if known == letter {
            Posted::Yes
        } else {
            Posted::Taken
        })
    }

    fn letter(&self, room: &str, id: &str, step: &str) -> Result<Option<Vec<u8>>, Problem> {
        assert_eq!(room == "letter", ["ask", "nonce"].contains(&step));
        let letters = self.letters.borrow();
        self.reply(letters.get(&(id.to_owned(), step.to_owned())).cloned())
    }
}

struct Meeting {
    room: Room,
    guest: OwnRequest<Room>,
    host: Option<Request>,
    words: Vec<String>,
    approved: bool,
    joined: bool,
}

impl Meeting {
    fn new() -> Self {
        let room = Room::default();
        let Ok(guest) = OwnRequest::ask(room.clone(), "PC") else {
            panic!("the device can ask");
        };
        Self {
            room,
            guest,
            host: None,
            words: vec!["abandon".to_owned(); 24],
            approved: false,
            joined: false,
        }
    }

    fn act(&mut self, action: usize) {
        self.room.loses_replies.set(action % 2 == 1);
        match action / 2 {
            0 => match self.guest.advance() {
                Ok(Step::Wait) => {}
                Ok(Step::Grant(phrase)) => {
                    assert!(self.approved, "nothing is shared before it is approved");
                    assert_eq!(*phrase, self.words.join(" "));
                    self.joined = true;
                }
                Err(problem) => panic!("a lost reply ended the pairing: {problem}"),
            },
            1 => {
                if self.host.is_none() {
                    let id = self.room.letters.borrow().keys().next().unwrap().0.clone();
                    self.host = Request::open(&self.room, id).ok().flatten();
                }
                if let Some(host) = &mut self.host {
                    let _ = host.advance(&self.room);
                }
            }
            _ => {
                if let Some(host) = &mut self.host {
                    let shows_code = host.shown().is_some_and(|shown| shown.code.is_some());
                    let answer = host.approve(&self.room, &self.words);
                    self.approved |= shows_code && !matches!(answer, Ok(false));
                    assert!(shows_code || matches!(answer, Ok(false)));
                }
            }
        }
        let host = self.host.as_ref().and_then(Request::shown);
        if let (Some(code), Some(own)) = (host.and_then(|host| host.code), self.guest.code()) {
            assert_eq!(code, own);
        }
    }
}

#[test]
fn every_order_of_steps_with_lost_replies_still_ends_with_one_safe_pairing() {
    const ACTIONS: usize = 6;
    const LENGTH: u32 = 6;
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(6);
    std::thread::scope(|scope| {
        for worker in 0..workers {
            scope.spawn(move || {
                for run in (worker..ACTIONS.pow(LENGTH)).step_by(workers) {
                    let mut meeting = Meeting::new();
                    let mut left = run;
                    for _ in 0..LENGTH {
                        meeting.act(left % ACTIONS);
                        left /= ACTIONS;
                    }
                    for action in [2, 0, 2, 0, 4, 0] {
                        meeting.act(action);
                    }
                    assert!(meeting.joined, "run {run} got stuck");
                }
            });
        }
    });
}
