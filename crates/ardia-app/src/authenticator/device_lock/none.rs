use std::sync::Arc;

use crate::authenticator::device_lock::DeviceLock;

pub fn system() -> Option<Arc<dyn DeviceLock>> {
    None
}
