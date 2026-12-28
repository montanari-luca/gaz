use super::{Door, RelayWire, relay_url};
use crate::keys::{Entropy, entropy_of};
use ardia_sync_core::pairing::{INVITE_PREFIX, Invite};
use ardia_sync_merge::Millis;
use ardia_sync_merge::clocks::ClockSource;
use ardia_sync_protocol::relay::joining::{ASK_LIFE_MS, Invited, Over, OwnRequest, Step};
use std::sync::Arc;

pub enum JoinStep {
    Waiting,
    Compare(String),
    Joined(Entropy),
    Over(Over),
}

enum Stage {
    Invited(Invited<Door>),
    New(Door, String),
    Asking(OwnRequest<Door>, Millis),
    Over,
}

pub struct Join {
    address: String,
    stage: Stage,
    clocks: ClockSource,
}

pub fn is_invite(code: &str) -> bool {
    code.trim().starts_with(INVITE_PREFIX)
}

fn joined(phrase: &str) -> JoinStep {
    entropy_of(phrase).map_or(JoinStep::Over(Over::NotSafe), JoinStep::Joined)
}

impl Join {
    pub fn invited(code: &str, wire: Arc<dyn RelayWire>, clocks: ClockSource) -> Option<Join> {
        let (invite, address) = Invite::read(code)?;
        relay_url(&address)?;
        Some(Join {
            stage: Stage::Invited(Invited::new(Door::new(&address, wire), invite)),
            address,
            clocks,
        })
    }

    pub fn asking(
        address: &str,
        name: &str,
        wire: Arc<dyn RelayWire>,
        clocks: ClockSource,
    ) -> Option<Join> {
        relay_url(address)?;
        Some(Join {
            address: address.to_owned(),
            stage: Stage::New(Door::new(address, wire), name.to_owned()),
            clocks,
        })
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn advance(&mut self) -> JoinStep {
        let now = (self.clocks)().passed;
        let (stage, step) = match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Invited(invited) => match invited.take() {
                Ok(phrase) => (Stage::Over, joined(&phrase)),
                Err(over) => (Stage::Over, JoinStep::Over(over)),
            },
            Stage::New(door, name) => match OwnRequest::ask(door, &name) {
                Ok(request) => (
                    Stage::Asking(request, now + Millis::from(ASK_LIFE_MS)),
                    JoinStep::Waiting,
                ),
                Err(over) => (Stage::Over, JoinStep::Over(over)),
            },
            Stage::Asking(mut request, until) => match request.advance() {
                Ok(Step::Grant(phrase)) => (Stage::Over, joined(&phrase)),
                Ok(Step::Wait) if now >= until => (Stage::Over, JoinStep::Over(Over::TooLate)),
                Ok(Step::Wait) => {
                    let step = request
                        .code()
                        .map_or(JoinStep::Waiting, |code| JoinStep::Compare(code.to_owned()));
                    (Stage::Asking(request, until), step)
                }
                Err(over) => (Stage::Over, JoinStep::Over(over)),
            },
            Stage::Over => (Stage::Over, JoinStep::Over(Over::TooLate)),
        };
        self.stage = stage;
        step
    }
}
