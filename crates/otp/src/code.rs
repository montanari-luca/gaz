use hmac::digest::{Digest, Key, KeyInit};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use zeroize::{Zeroize, Zeroizing};

use crate::Error;

pub const DEFAULT_DIGITS: u8 = 6;
pub const DEFAULT_PERIOD: u32 = 30;
pub const DIGITS: std::ops::RangeInclusive<u8> = 6..=8;
pub const PERIODS: std::ops::RangeInclusive<u32> = 5..=300;
pub const LONGEST_SECRET: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Algorithm {
    #[default]
    #[serde(rename = "SHA1")]
    Sha1,
    #[serde(rename = "SHA256")]
    Sha256,
    #[serde(rename = "SHA512")]
    Sha512,
}

impl Algorithm {
    pub fn named(name: &str) -> Result<Algorithm, Error> {
        let plain: String = name
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        match plain.strip_prefix("HMAC").unwrap_or(&plain) {
            "SHA1" => Ok(Algorithm::Sha1),
            "SHA256" => Ok(Algorithm::Sha256),
            "SHA512" => Ok(Algorithm::Sha512),
            _ => Err(Error::Algorithm),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Algorithm::Sha1 => "SHA1",
            Algorithm::Sha256 => "SHA256",
            Algorithm::Sha512 => "SHA512",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Generator {
    pub secret: Zeroizing<Vec<u8>>,
    pub algorithm: Algorithm,
    pub digits: u8,
    pub period: u32,
}

impl std::fmt::Debug for Generator {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Generator")
            .field("algorithm", &self.algorithm)
            .field("digits", &self.digits)
            .field("period", &self.period)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Code {
    pub text: Zeroizing<String>,
    pub remaining: u32,
    pub period: u32,
}

fn mac<M: Mac + KeyInit, H: Digest>(secret: &[u8], counter: u64) -> Zeroizing<Vec<u8>> {
    let mut key = Key::<M>::default();
    if secret.len() > key.len() {
        key.iter_mut()
            .zip(H::digest(secret))
            .for_each(|(to, from)| *to = from);
    } else {
        key.iter_mut()
            .zip(secret)
            .for_each(|(to, from)| *to = *from);
    }
    let mut mac = <M as KeyInit>::new(&key);
    key.as_mut_slice().zeroize();
    mac.update(&counter.to_be_bytes());
    Zeroizing::new(mac.finalize().into_bytes().to_vec())
}

impl Generator {
    pub fn new(
        secret: Zeroizing<Vec<u8>>,
        algorithm: Algorithm,
        digits: u8,
        period: u32,
    ) -> Result<Generator, Error> {
        if secret.is_empty() || secret.len() > LONGEST_SECRET {
            return Err(Error::Secret);
        }
        if !DIGITS.contains(&digits) {
            return Err(Error::Digits);
        }
        if !PERIODS.contains(&period) {
            return Err(Error::Period);
        }
        Ok(Generator {
            secret,
            algorithm,
            digits,
            period,
        })
    }

    pub fn from_key(text: &str) -> Result<Generator, Error> {
        Generator::new(
            crate::base32::decode(text)?,
            Algorithm::default(),
            DEFAULT_DIGITS,
            DEFAULT_PERIOD,
        )
    }

    pub fn counter_code(&self, counter: u64) -> Zeroizing<String> {
        let digest = match self.algorithm {
            Algorithm::Sha1 => mac::<Hmac<Sha1>, Sha1>(&self.secret, counter),
            Algorithm::Sha256 => mac::<Hmac<Sha256>, Sha256>(&self.secret, counter),
            Algorithm::Sha512 => mac::<Hmac<Sha512>, Sha512>(&self.secret, counter),
        };
        let at = digest.last().map_or(0, |last| usize::from(last & 0x0f));
        let number = digest
            .iter()
            .skip(at)
            .take(4)
            .fold(0u32, |number, byte| number << 8 | u32::from(*byte))
            & 0x7fff_ffff;
        let width = usize::from(self.digits);
        Zeroizing::new(format!(
            "{:0width$}",
            number % 10u32.pow(u32::from(self.digits))
        ))
    }

    pub fn code_at(&self, unix_seconds: u64) -> Code {
        let period = u64::from(self.period);
        Code {
            text: self.counter_code(unix_seconds / period),
            remaining: self.period - (unix_seconds % period) as u32,
            period: self.period,
        }
    }
}
