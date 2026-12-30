use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use zeroize::Zeroizing;

use crate::secrets::{SecretRead, SecretStore};

const KEY_BYTES: usize = 32;

#[derive(Clone)]
pub struct MarkKey(Zeroizing<[u8; KEY_BYTES]>);

impl MarkKey {
    pub fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }

    pub fn from_bytes(bytes: [u8; KEY_BYTES]) -> MarkKey {
        MarkKey(Zeroizing::new(bytes))
    }
}

pub trait MarkKeys: Send + Sync {
    fn read(&self, vault: &str) -> Option<MarkKey>;
    fn make(&self, vault: &str) -> Option<MarkKey>;
    fn forget(&self, vault: &str);
}

pub struct SystemMarkKeys(pub SecretStore);

fn account(vault: &str) -> String {
    format!("authenticator-sites-{vault}")
}

impl MarkKeys for SystemMarkKeys {
    fn read(&self, vault: &str) -> Option<MarkKey> {
        let SecretRead::Found(text) = self.0.read(&account(vault)) else {
            return None;
        };
        let bytes = Zeroizing::new(BASE64.decode(Zeroizing::new(text).as_bytes()).ok()?);
        Some(MarkKey::from_bytes(bytes.as_slice().try_into().ok()?))
    }

    fn make(&self, vault: &str) -> Option<MarkKey> {
        use ardia_crypto::{Backend, Crypto as _};
        let mut bytes = Zeroizing::new([0u8; KEY_BYTES]);
        Backend::fill_random(&mut *bytes).ok()?;
        let text = Zeroizing::new(BASE64.encode(*bytes));
        self.0
            .set(&account(vault), &text)
            .then(|| MarkKey::from_bytes(*bytes))
    }

    fn forget(&self, vault: &str) {
        if !self.0.delete(&account(vault)) {
            log::info!("[authenticator] there was no site key to remove");
        }
    }
}
