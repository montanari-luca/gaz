use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use zeroize::Zeroizing;

use crate::{seal, Error, VaultKey};

const SALT_BYTES: usize = 32;
const SHORTEST_SIGNATURE: usize = 64;

pub struct Challenge([u8; SALT_BYTES]);

impl Challenge {
    pub fn new() -> Result<Challenge, Error> {
        Ok(Challenge(seal::random()?))
    }

    pub fn of(sealed: &str) -> Result<Challenge, Error> {
        let (salt, _) = sealed.split_once('.').ok_or(Error::Format)?;
        let salt = BASE64.decode(salt).map_err(|_| Error::Format)?;
        Ok(Challenge(salt.try_into().map_err(|_| Error::Format)?))
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut out = b"ardia-otp/1/device-unlock".to_vec();
        out.extend_from_slice(&self.0);
        out
    }

    fn wrapping_key(&self, signature: &[u8], vault: &str) -> Result<Zeroizing<[u8; 32]>, Error> {
        if signature.len() < SHORTEST_SIGNATURE {
            return Err(Error::Format);
        }
        let salt = format!("{vault}.{}", BASE64.encode(self.0));
        seal::derive(
            &Zeroizing::new(seal::digest(signature)),
            &salt,
            "device-unlock",
        )
    }

    pub fn seal(&self, signature: &[u8], vault: &str, key: &[u8; 32]) -> Result<String, Error> {
        let wrapping = self.wrapping_key(signature, vault)?;
        let sealed = seal::seal(&wrapping, &["device-unlock", vault], key)?;
        Ok(format!("{}.{sealed}", BASE64.encode(self.0)))
    }

    pub fn open(&self, signature: &[u8], vault: &str, sealed: &str) -> Result<VaultKey, Error> {
        let (_, sealed) = sealed.split_once('.').ok_or(Error::Format)?;
        let wrapping = self.wrapping_key(signature, vault)?;
        VaultKey::from_bytes(&seal::open(&wrapping, &["device-unlock", vault], sealed)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7; 32];
    const SIGNATURE: [u8; 256] = [9; 256];

    #[test]
    fn only_the_same_signature_and_vault_open_it() {
        let challenge = Challenge::new().unwrap();
        let sealed = challenge.seal(&SIGNATURE, "one", &KEY).unwrap();
        let again = Challenge::of(&sealed).unwrap();
        assert_eq!(again.bytes(), challenge.bytes());
        assert_eq!(
            again.open(&SIGNATURE, "one", &sealed).unwrap().bytes(),
            &KEY
        );
        assert!(again.open(&SIGNATURE, "two", &sealed).is_err());
        let mut other = SIGNATURE;
        other[255] ^= 1;
        assert!(again.open(&other, "one", &sealed).is_err());
        assert!(Challenge::new()
            .unwrap()
            .open(&SIGNATURE, "one", &sealed)
            .is_err());
    }

    #[test]
    fn each_sealing_asks_for_a_different_signature() {
        assert_ne!(
            Challenge::new().unwrap().bytes(),
            Challenge::new().unwrap().bytes()
        );
    }

    #[test]
    fn a_missing_signature_never_seals_or_opens() {
        let challenge = Challenge::new().unwrap();
        assert!(challenge.seal(&[], "one", &KEY).is_err());
        let sealed = challenge.seal(&SIGNATURE, "one", &KEY).unwrap();
        assert!(challenge.open(&[], "one", &sealed).is_err());
    }

    #[test]
    fn damaged_text_is_refused() {
        for text in ["", ".", "nodot", "AAAA.AAAA", "!!.!!"] {
            assert!(Challenge::of(text).is_err(), "{text}");
        }
        let challenge = Challenge::new().unwrap();
        assert!(challenge.open(&SIGNATURE, "one", "x.").is_err());
    }
}
