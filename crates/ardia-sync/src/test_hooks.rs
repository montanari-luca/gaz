use std::sync::Arc;

use ardia_state::sync::SyncDoc;

use crate::adapters::pinned::owners::PIN_OWNER;
use ardia_state::sync_engine::scope::Adapter;

pub(crate) type TestHook = Arc<dyn Fn() + Send + Sync>;

pub(crate) type ScopeHook = Box<dyn Fn(&str) + Send>;

pub(crate) type DocHook = Arc<dyn Fn(&SyncDoc) + Send + Sync>;

#[derive(Default)]
pub(crate) struct TestHooks {
    pub(crate) edit_clock_held: Option<TestHook>,
    pub(crate) retired: Option<TestHook>,
    pub(crate) stop_saved: Option<TestHook>,
    pub(crate) setting_edit_held: Option<TestHook>,
    pub(crate) setting_staged: Option<TestHook>,
    pub(crate) publication_built: Option<TestHook>,
    pub(crate) cycle_began: Option<DocHook>,
    pub(crate) snapshot_taken: Option<TestHook>,
    pub(crate) vault_taken: Option<TestHook>,
    pub(crate) launch: Option<String>,
    pub(crate) monotonic: Option<fn() -> f64>,
    pub(crate) settings_thread_refused: bool,
    pub(crate) no_tile_owners: bool,
}

impl TestHooks {
    pub(crate) fn leave_out_records(&self, list: &mut Vec<Box<dyn Adapter>>) {
        if self.no_tile_owners {
            list.retain(|adapter| adapter.prefix() != PIN_OWNER);
        }
    }
}
