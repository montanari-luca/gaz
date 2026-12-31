use std::sync::Weak;

use crate::coordinator::AppCoordinator;

pub(crate) struct QuitOnceRead(Weak<AppCoordinator>);

impl QuitOnceRead {
    pub(super) fn of(coordinator: Weak<AppCoordinator>) -> Self {
        Self(coordinator)
    }
}

impl Drop for QuitOnceRead {
    fn drop(&mut self) {
        if let Some(coordinator) = self.0.upgrade() {
            coordinator.post(AppCoordinator::request_quit);
        }
    }
}
