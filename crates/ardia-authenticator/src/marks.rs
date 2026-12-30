use ardia_crypto::{Backend, Crypto as _};
use zeroize::Zeroizing;

pub const KEY_BYTES: usize = 32;

#[derive(Clone)]
pub struct MarkKey(Zeroizing<[u8; KEY_BYTES]>);

impl MarkKey {
    pub fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }

    pub fn from_bytes(bytes: [u8; KEY_BYTES]) -> MarkKey {
        MarkKey(Zeroizing::new(bytes))
    }

    pub fn random() -> Option<MarkKey> {
        let mut key = MarkKey::from_bytes([0; KEY_BYTES]);
        Backend::fill_random(&mut *key.0).ok()?;
        Some(key)
    }
}

pub trait MarkKeys: Send + Sync {
    fn read(&self, vault: &str) -> Option<MarkKey>;
    fn make(&self, vault: &str) -> Option<MarkKey>;
    fn forget(&self, vault: &str);
}
