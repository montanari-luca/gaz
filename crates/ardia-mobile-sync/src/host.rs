use crate::companion::{CommandAnswers, View};
use ardia_sync_merge::{Listing, Millis, RecoveryRead, Transport, TransportError};
use ardia_sync_protocol::drops::ledger::Texts;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChainStatus {
    Ok,
    Missing,
    Unavailable,
}

pub trait Host {
    fn chain_status(&self) -> ChainStatus;
    fn read(&self, scope: &str, known: &[String]) -> Result<Listing, TransportError>;
    fn write(&self, scope: &str, payload: &str) -> Result<String, TransportError>;
    fn remove(&self, scope: &str, ids: &[String]) -> Result<(), TransportError>;
    fn persist_journal(&self, scope: &str, batches: &[String]) -> Result<(), TransportError>;
    fn save_state(&self, json: &str, seqs: &BTreeMap<String, u64>) -> bool;

    fn max_payload_bytes(&self) -> Option<usize> {
        None
    }

    fn write_before(
        &self,
        scope: &str,
        payload: &str,
        _not_after: Option<f64>,
    ) -> Result<Option<String>, TransportError> {
        self.write(scope, payload).map(Some)
    }

    fn read_for_recovery(
        &self,
        scope: &str,
        known: &[String],
    ) -> Result<RecoveryRead, TransportError> {
        self.read(scope, known).map(RecoveryRead::Listing)
    }

    fn texts(&self) -> Option<&dyn Texts> {
        None
    }

    fn answers(&self) -> Option<&dyn CommandAnswers> {
        None
    }

    fn keep_view(&self, _view: &View) -> bool {
        true
    }

    fn is_called_off(&self) -> bool {
        false
    }

    fn passed_ms(&self) -> Millis {
        ardia_sync_merge::clocks::through_sleep_ms()
    }
}

pub(crate) struct HostTransport<'a> {
    pub host: &'a dyn Host,
}

impl Transport for HostTransport<'_> {
    fn max_payload_bytes(&self) -> Option<usize> {
        self.host.max_payload_bytes()
    }

    fn write(&self, scope: &str, payload: &str) -> Result<String, TransportError> {
        self.host.write(scope, payload)
    }

    fn read(&self, scope: &str, known: &[String]) -> Result<Listing, TransportError> {
        self.host.read(scope, known)
    }

    fn remove(&self, scope: &str, ids: &[String]) -> Result<(), TransportError> {
        self.host.remove(scope, ids)
    }

    fn write_before(
        &self,
        scope: &str,
        payload: &str,
        not_after: Option<f64>,
    ) -> Result<Option<String>, TransportError> {
        self.host.write_before(scope, payload, not_after)
    }

    fn read_for_recovery(
        &self,
        scope: &str,
        known: &[String],
    ) -> Result<RecoveryRead, TransportError> {
        self.host.read_for_recovery(scope, known)
    }
}
