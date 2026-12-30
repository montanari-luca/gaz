use super::Companion;
use ardia_authenticator::sync::SyncedVault;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct SharedCodes(Option<Arc<dyn SyncedVault>>);

impl std::fmt::Debug for SharedCodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SharedCodes({})", self.0.is_some())
    }
}

impl Companion {
    pub fn share_codes(&mut self, codes: Option<Arc<dyn SyncedVault>>) {
        self.codes = SharedCodes(codes);
    }

    pub(crate) fn codes(&self) -> Option<Arc<dyn SyncedVault>> {
        self.codes.0.clone()
    }
}
