use zeroize::Zeroizing;

pub use crate::platform::authenticator_device_lock::system;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Absent,
    NotNow,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceRefusal {
    Cancelled,
    NotNow,
    Changed,
    Failed,
}

pub trait DeviceLock: Send + Sync {
    fn name(&self) -> &'static str;
    fn readiness(&self) -> Readiness;
    fn seal(&self, key: &[u8; 32], vault: &str) -> Result<String, DeviceRefusal>;
    fn open(&self, sealed: &str, vault: &str) -> Result<Zeroizing<Vec<u8>>, DeviceRefusal>;
    fn forget(&self, vault: &str);
}
