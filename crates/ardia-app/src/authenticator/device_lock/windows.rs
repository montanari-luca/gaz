use std::sync::Arc;

use ardia_otp::signed::Challenge;
use windows::Security::Credentials::{
    KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialRetrievalResult,
    KeyCredentialStatus,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows_core::{Array, HSTRING};
use zeroize::Zeroizing;

use crate::authenticator::device_lock::{DeviceLock, DeviceRefusal, Readiness};

pub fn system() -> Option<Arc<dyn DeviceLock>> {
    Some(Arc::new(WindowsHello))
}

struct Runtime(bool);

impl Runtime {
    fn enter() -> Runtime {
        Runtime(unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if self.0 {
            unsafe { RoUninitialize() };
        }
    }
}

fn named(vault: &str) -> HSTRING {
    HSTRING::from(format!("Gaz Authenticator {vault}"))
}

fn failed(problem: windows_core::Error) -> DeviceRefusal {
    log::warn!("[authenticator] Windows Hello failed: {problem}");
    DeviceRefusal::Failed
}

fn allowed(status: KeyCredentialStatus) -> Result<(), DeviceRefusal> {
    match status {
        KeyCredentialStatus::Success => Ok(()),
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            Err(DeviceRefusal::Cancelled)
        }
        KeyCredentialStatus::NotFound => Err(DeviceRefusal::Changed),
        KeyCredentialStatus::SecurityDeviceLocked => Err(DeviceRefusal::NotNow),
        _ => Err(DeviceRefusal::Failed),
    }
}

fn credential(found: KeyCredentialRetrievalResult) -> Result<KeyCredential, DeviceRefusal> {
    allowed(found.Status().map_err(failed)?)?;
    found.Credential().map_err(failed)
}

fn signed(
    credential: &KeyCredential,
    challenge: &Challenge,
) -> Result<Zeroizing<Vec<u8>>, DeviceRefusal> {
    let asked = CryptographicBuffer::CreateFromByteArray(&challenge.bytes()).map_err(failed)?;
    let answer = credential
        .RequestSignAsync(&asked)
        .and_then(|asking| asking.join())
        .map_err(failed)?;
    allowed(answer.Status().map_err(failed)?)?;
    let signature = answer.Result().map_err(failed)?;
    let mut bytes = Array::<u8>::new();
    CryptographicBuffer::CopyToByteArray(&signature, &mut bytes).map_err(failed)?;
    Ok(Zeroizing::new(bytes.to_vec()))
}

struct WindowsHello;

impl DeviceLock for WindowsHello {
    fn name(&self) -> &'static str {
        "Windows Hello"
    }

    fn readiness(&self) -> Readiness {
        let _runtime = Runtime::enter();
        match KeyCredentialManager::IsSupportedAsync().and_then(|asking| asking.join()) {
            Ok(true) => Readiness::Ready,
            _ => Readiness::Absent,
        }
    }

    fn seal(&self, key: &[u8; 32], vault: &str) -> Result<String, DeviceRefusal> {
        let _runtime = Runtime::enter();
        let made = KeyCredentialManager::RequestCreateAsync(
            &named(vault),
            KeyCredentialCreationOption::ReplaceExisting,
        )
        .and_then(|asking| asking.join())
        .map_err(failed)?;
        let credential = credential(made)?;
        let challenge = Challenge::new().map_err(|_| DeviceRefusal::Failed)?;
        let signature = signed(&credential, &challenge)?;
        challenge
            .seal(&signature, vault, key)
            .map_err(|_| DeviceRefusal::Failed)
    }

    fn open(&self, sealed: &str, vault: &str) -> Result<Zeroizing<Vec<u8>>, DeviceRefusal> {
        let _runtime = Runtime::enter();
        let challenge = Challenge::of(sealed).map_err(|_| DeviceRefusal::Changed)?;
        let found = KeyCredentialManager::OpenAsync(&named(vault))
            .and_then(|asking| asking.join())
            .map_err(failed)?;
        let signature = signed(&credential(found)?, &challenge)?;
        challenge
            .open(&signature, vault, sealed)
            .map(|key| Zeroizing::new(key.bytes().to_vec()))
            .map_err(|_| DeviceRefusal::Changed)
    }

    fn forget(&self, vault: &str) {
        let _runtime = Runtime::enter();
        let forgotten =
            KeyCredentialManager::DeleteAsync(&named(vault)).and_then(|asking| asking.join());
        if let Err(problem) = forgotten {
            log::info!("[authenticator] Windows Hello kept its old key: {problem}");
        }
    }
}
