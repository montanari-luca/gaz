use std::sync::Arc;

use ardia_mobile_sync::RelayFolder;
use ardia_mobile_sync::keys::SyncKeys;
use ardia_mobile_sync::relay::joining::Over;
use ardia_mobile_sync::relay::{
    Join, JoinStep, Problem, RelayLost, RelayReply, RelayRequest, is_invite, relay_address,
    relay_called, relay_name,
};
use ardia_sync_merge::clocks::Clocks;
use parking_lot::Mutex;
use zeroize::Zeroizing;

use super::{LocalStore, SyncSession, SyncStart, SyncStarted, checked_secret, checked_text};
use crate::core::{Core, Inner};
use crate::error::{CoreError, CoreResult, InvalidReason};

const LONGEST_NAME_TYPED: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum RelayWireError {
    #[error("unreachable")]
    Unreachable,
    #[error("stopped")]
    Stopped,
    #[error("too long")]
    TooLong,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for RelayWireError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Unreachable
    }
}

#[uniffi::export(foreign)]
pub trait RelayWire: Send + Sync {
    fn send(&self, request: RelayRequest) -> Result<RelayReply, RelayWireError>;
}

struct WireBridge(Arc<dyn RelayWire>);

impl ardia_mobile_sync::relay::RelayWire for WireBridge {
    fn send(&self, request: RelayRequest) -> Result<RelayReply, RelayLost> {
        self.0.send(request).map_err(|error| match error {
            RelayWireError::Unreachable => RelayLost::Unreachable,
            RelayWireError::Stopped => RelayLost::Stopped,
            RelayWireError::TooLong => RelayLost::TooLong,
        })
    }
}

fn bridged(wire: Arc<dyn RelayWire>) -> Arc<dyn ardia_mobile_sync::relay::RelayWire> {
    Arc::new(WireBridge(wire))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RelayProblem {
    Unreachable,
    Denied,
    Gone,
    DayLimit,
    Busy,
    Full,
    Unreadable,
    TooLarge,
    Taken,
    Deleted,
    Missing,
}

impl From<Problem> for RelayProblem {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Unavailable => Self::Unreachable,
            Problem::Denied => Self::Denied,
            Problem::Gone => Self::Gone,
            Problem::DayLimit => Self::DayLimit,
            Problem::Busy => Self::Busy,
            Problem::Full => Self::Full,
            Problem::Invalid => Self::Unreadable,
            Problem::TooLarge => Self::TooLarge,
            Problem::Taken => Self::Taken,
            Problem::Deleted => Self::Deleted,
            Problem::Missing => Self::Missing,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RelayCheck {
    Holds,
    Empty,
    Refused { problem: RelayProblem },
}

#[derive(uniffi::Object)]
pub struct SyncRelay {
    inner: Arc<Inner>,
    pub(crate) folder: Arc<RelayFolder>,
}

impl SyncRelay {
    pub(super) fn new(inner: Arc<Inner>, folder: RelayFolder) -> Arc<Self> {
        Arc::new(Self {
            inner,
            folder: Arc::new(folder),
        })
    }

    pub(crate) fn open(
        inner: Arc<Inner>,
        address: &str,
        secret: Vec<u8>,
        wire: Arc<dyn RelayWire>,
    ) -> CoreResult<Arc<Self>> {
        let secret = Zeroizing::new(secret);
        checked_secret(&secret)?;
        let keys = SyncKeys::from_secret(&secret)?;
        let folder = RelayFolder::new(address, &keys, bridged(wire))
            .ok_or_else(|| CoreError::invalid("relay", InvalidReason::Malformed))?;
        Ok(Self::new(inner, folder))
    }
}

#[uniffi::export]
impl SyncRelay {
    #[must_use]
    pub fn address(&self) -> String {
        self.folder.address().to_owned()
    }

    #[must_use]
    pub fn problem(&self) -> Option<RelayProblem> {
        self.folder.problem().map(RelayProblem::from)
    }

    #[must_use]
    pub fn take_left_off(&self) -> bool {
        self.folder.take_left_off()
    }

    #[must_use]
    pub fn has_heard_of(&self, seq: u64) -> bool {
        self.folder.has_heard_of(seq)
    }

    #[must_use]
    pub fn live(&self) -> Option<RelayRequest> {
        self.folder.live()
    }

    pub async fn check(&self) -> CoreResult<RelayCheck> {
        let folder = Arc::clone(&self.folder);
        self.inner
            .worker
            .run(move || {
                Ok(match folder.holds_the_chain() {
                    Ok(true) => RelayCheck::Holds,
                    Ok(false) => RelayCheck::Empty,
                    Err(problem) => RelayCheck::Refused {
                        problem: problem.into(),
                    },
                })
            })
            .await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RelayJoinProblem {
    NoCode,
    NotARelay,
    Crowded,
    TooLate,
    NotSafe,
    Used,
    Relay { problem: RelayProblem },
}

impl From<Over> for RelayJoinProblem {
    fn from(over: Over) -> Self {
        match over {
            Over::NoCode => Self::NoCode,
            Over::NotARelay => Self::NotARelay,
            Over::Crowded => Self::Crowded,
            Over::TooLate => Self::TooLate,
            Over::NotSafe => Self::NotSafe,
            Over::Used => Self::Used,
            Over::Relay(problem) => Self::Relay {
                problem: problem.into(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RelayJoinStep {
    Waiting,
    Compare { code: String },
    Joined { entropy: Vec<u8> },
    Over { reason: RelayJoinProblem },
}

#[derive(uniffi::Object)]
pub struct RelayJoin {
    inner: Arc<Inner>,
    address: String,
    join: Arc<Mutex<Join>>,
}

impl RelayJoin {
    fn new(inner: Arc<Inner>, join: Join) -> Arc<Self> {
        Arc::new(Self {
            inner,
            address: join.address().to_owned(),
            join: Arc::new(Mutex::new(join)),
        })
    }

    pub(crate) fn invited(
        inner: Arc<Inner>,
        code: &str,
        wire: Arc<dyn RelayWire>,
    ) -> Option<Arc<Self>> {
        let join = Join::invited(code, bridged(wire), Arc::new(Clocks::read))?;
        Some(Self::new(inner, join))
    }

    pub(crate) fn asking(
        inner: Arc<Inner>,
        address: &str,
        name: &str,
        wire: Arc<dyn RelayWire>,
    ) -> CoreResult<Arc<Self>> {
        checked_text(name, "device name")?;
        let join = Join::asking(address, name, bridged(wire), Arc::new(Clocks::read))
            .ok_or_else(|| CoreError::invalid("relay", InvalidReason::Malformed))?;
        Ok(Self::new(inner, join))
    }
}

#[uniffi::export]
impl RelayJoin {
    #[must_use]
    pub fn address(&self) -> String {
        self.address.clone()
    }

    pub async fn advance(&self) -> CoreResult<RelayJoinStep> {
        let join = Arc::clone(&self.join);
        self.inner
            .worker
            .run(move || {
                Ok(match join.lock().advance() {
                    JoinStep::Waiting => RelayJoinStep::Waiting,
                    JoinStep::Compare(code) => RelayJoinStep::Compare { code },
                    JoinStep::Joined(entropy) => RelayJoinStep::Joined {
                        entropy: entropy.to_vec(),
                    },
                    JoinStep::Over(over) => RelayJoinStep::Over {
                        reason: over.into(),
                    },
                })
            })
            .await
    }
}

#[uniffi::export]
#[must_use]
pub fn sync_relay_address(typed: String) -> Option<String> {
    if typed.len() > LONGEST_NAME_TYPED {
        return None;
    }
    let location = relay_called(&typed)?;
    relay_address(&location).map(str::to_owned)
}

#[uniffi::export]
#[must_use]
pub fn sync_relay_name(address: String) -> String {
    relay_name(&address).to_owned()
}

#[uniffi::export]
#[must_use]
pub fn sync_is_invite(code: String) -> bool {
    is_invite(&code)
}

#[uniffi::export]
impl Core {
    pub async fn start_relay_sync(
        &self,
        start: SyncStart,
        relay: Arc<SyncRelay>,
        store: Arc<dyn LocalStore>,
    ) -> CoreResult<SyncStarted> {
        let folder = Arc::clone(&relay.folder) as Arc<dyn ardia_mobile_sync::SyncFolder>;
        SyncSession::start(Arc::clone(&self.inner), start, folder, store).await
    }

    pub fn relay(
        &self,
        address: String,
        secret: Vec<u8>,
        wire: Arc<dyn RelayWire>,
    ) -> CoreResult<Arc<SyncRelay>> {
        SyncRelay::open(Arc::clone(&self.inner), &address, secret, wire)
    }

    #[must_use]
    pub fn join_by_invite(&self, code: String, wire: Arc<dyn RelayWire>) -> Option<Arc<RelayJoin>> {
        RelayJoin::invited(Arc::clone(&self.inner), &code, wire)
    }

    pub fn ask_to_join(
        &self,
        address: String,
        device_name: String,
        wire: Arc<dyn RelayWire>,
    ) -> CoreResult<Arc<RelayJoin>> {
        RelayJoin::asking(Arc::clone(&self.inner), &address, &device_name, wire)
    }
}

#[uniffi::export]
impl SyncSession {
    pub async fn change_to_relay(
        &self,
        relay: Arc<SyncRelay>,
        folder_identity: String,
    ) -> CoreResult<()> {
        checked_text(&folder_identity, "folder identity")?;
        self.with_engine(move |engine| {
            let folder = Arc::clone(&relay.folder) as Arc<dyn ardia_mobile_sync::SyncFolder>;
            Ok(engine.change_folder(folder, &folder_identity)?)
        })
        .await
    }

    pub async fn moved_to(&self, wire: Arc<dyn RelayWire>) -> CoreResult<Option<Arc<SyncRelay>>> {
        let inner = Arc::clone(&self.inner);
        self.with_engine(move |engine| {
            let relay = engine.moved_to(&bridged(wire))?;
            Ok(relay.map(|folder| SyncRelay::new(inner, folder)))
        })
        .await
    }
}
