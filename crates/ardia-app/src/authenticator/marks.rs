use ardia_authenticator::marks::{MarkKey, MarkKeys};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use zeroize::Zeroizing;

use crate::secrets::{SecretRead, SecretStore};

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
        let key = MarkKey::random()?;
        let text = Zeroizing::new(BASE64.encode(key.bytes()));
        self.0.set(&account(vault), &text).then_some(key)
    }

    fn forget(&self, vault: &str) {
        if !self.0.delete(&account(vault)) {
            log::info!("[authenticator] there was no site key to remove");
        }
    }
}
