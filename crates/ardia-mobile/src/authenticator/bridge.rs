use std::sync::Arc;

use ardia_authenticator::device_lock::{DeviceLock, DeviceRefusal, Readiness};
use ardia_authenticator::marks::{KEY_BYTES, MarkKey, MarkKeys};
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AuthenticatorDeviceReadiness {
    Absent,
    NotNow,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum AuthenticatorDeviceError {
    #[error("cancelled")]
    Cancelled,
    #[error("not now")]
    NotNow,
    #[error("changed")]
    Changed,
    #[error("failed")]
    Failed,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for AuthenticatorDeviceError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed
    }
}

impl From<AuthenticatorDeviceError> for DeviceRefusal {
    fn from(error: AuthenticatorDeviceError) -> Self {
        match error {
            AuthenticatorDeviceError::Cancelled => Self::Cancelled,
            AuthenticatorDeviceError::NotNow => Self::NotNow,
            AuthenticatorDeviceError::Changed => Self::Changed,
            AuthenticatorDeviceError::Failed => Self::Failed,
        }
    }
}

#[uniffi::export(rust, foreign)]
pub trait AuthenticatorDeviceLock: Send + Sync {
    fn readiness(&self) -> AuthenticatorDeviceReadiness;
    fn seal(&self, key: Vec<u8>, vault: String) -> Result<String, AuthenticatorDeviceError>;
    fn unseal(&self, sealed: String, vault: String) -> Result<Vec<u8>, AuthenticatorDeviceError>;
    fn forget(&self, vault: String);
}

#[uniffi::export(rust, foreign)]
pub trait AuthenticatorSiteKeys: Send + Sync {
    fn read(&self, vault: String) -> Option<Vec<u8>>;
    fn save(&self, vault: String, key: Vec<u8>) -> bool;
    fn forget(&self, vault: String);
}

pub(super) struct LockBridge(pub(super) Arc<dyn AuthenticatorDeviceLock>);

impl DeviceLock for LockBridge {
    fn name(&self) -> &'static str {
        "This device"
    }

    fn readiness(&self) -> Readiness {
        match self.0.readiness() {
            AuthenticatorDeviceReadiness::Absent => Readiness::Absent,
            AuthenticatorDeviceReadiness::NotNow => Readiness::NotNow,
            AuthenticatorDeviceReadiness::Ready => Readiness::Ready,
        }
    }

    fn seal(&self, key: &[u8; 32], vault: &str) -> Result<String, DeviceRefusal> {
        Ok(self.0.seal(key.to_vec(), vault.to_owned())?)
    }

    fn open(&self, sealed: &str, vault: &str) -> Result<Zeroizing<Vec<u8>>, DeviceRefusal> {
        let opened = self.0.unseal(sealed.to_owned(), vault.to_owned())?;
        Ok(Zeroizing::new(opened))
    }

    fn forget(&self, vault: &str) {
        self.0.forget(vault.to_owned());
    }
}

pub(super) struct SiteKeysBridge(pub(super) Arc<dyn AuthenticatorSiteKeys>);

impl MarkKeys for SiteKeysBridge {
    fn read(&self, vault: &str) -> Option<MarkKey> {
        let bytes = Zeroizing::new(self.0.read(vault.to_owned())?);
        let bytes: [u8; KEY_BYTES] = bytes.as_slice().try_into().ok()?;
        Some(MarkKey::from_bytes(bytes))
    }

    fn make(&self, vault: &str) -> Option<MarkKey> {
        let key = MarkKey::random()?;
        self.0
            .save(vault.to_owned(), key.bytes().to_vec())
            .then_some(key)
    }

    fn forget(&self, vault: &str) {
        self.0.forget(vault.to_owned());
    }
}
