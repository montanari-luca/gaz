use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use crypto::{Backend, Crypto, KEY_BYTES, NONCE_BYTES, TAG_BYTES};
use zeroize::Zeroizing;

use crate::Error;

const VERSION: u8 = 1;
const LENGTH_BYTES: usize = 4;
const PADDING: usize = 128;
const FINGERPRINT_BYTES: usize = 16;
pub const LONGEST_SEALED: usize = 16 * 1024 * 1024;

pub fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut out = [0u8; N];
    Backend::fill_random(&mut out)?;
    Ok(out)
}

pub fn derive(
    key: &[u8; KEY_BYTES],
    salt: &str,
    purpose: &str,
) -> Result<Zeroizing<[u8; KEY_BYTES]>, Error> {
    let mut out = Zeroizing::new([0u8; KEY_BYTES]);
    let info = format!("ardia-otp/1/{purpose}");
    Backend::hkdf_sha256(key, salt.as_bytes(), info.as_bytes(), &mut *out)?;
    Ok(out)
}

pub fn fingerprint(key: &[u8; KEY_BYTES], parts: &[&str]) -> String {
    let mut framed = Vec::new();
    for part in parts {
        framed.extend_from_slice(&(part.len() as u32).to_be_bytes());
        framed.extend_from_slice(part.as_bytes());
    }
    let full = Backend::hmac_sha256(key, &[&framed]);
    BASE64.encode(full.split_at(FINGERPRINT_BYTES).0)
}

pub fn digest(data: &[u8]) -> [u8; 32] {
    Backend::sha256(data)
}

fn bound(context: &[&str]) -> Vec<u8> {
    let mut out = b"ardia-otp/1".to_vec();
    for part in context {
        out.extend_from_slice(&(part.len() as u32).to_be_bytes());
        out.extend_from_slice(part.as_bytes());
    }
    out
}

pub fn seal(key: &[u8; KEY_BYTES], context: &[&str], plain: &[u8]) -> Result<String, Error> {
    let length = u32::try_from(plain.len()).map_err(|_| Error::TooLarge)?;
    let padded = (LENGTH_BYTES + plain.len()).next_multiple_of(PADDING);
    let mut framed = Zeroizing::new(Vec::with_capacity(padded));
    framed.extend_from_slice(&length.to_be_bytes());
    framed.extend_from_slice(plain);
    framed.resize(padded, 0);
    let nonce = random::<NONCE_BYTES>()?;
    let sealed = Backend::aes256gcm_seal(key, &nonce, &bound(context), &framed)?;
    let mut out = Vec::with_capacity(1 + NONCE_BYTES + sealed.len());
    out.push(VERSION);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(BASE64.encode(out))
}

pub fn open(
    key: &[u8; KEY_BYTES],
    context: &[&str],
    sealed: &str,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    if sealed.len() > LONGEST_SEALED {
        return Err(Error::TooLarge);
    }
    let bytes = BASE64.decode(sealed).map_err(|_| Error::Format)?;
    let (version, rest) = bytes.split_first().ok_or(Error::Format)?;
    if *version != VERSION {
        return Err(Error::NewerVersion);
    }
    let (nonce, body) = rest
        .split_first_chunk::<NONCE_BYTES>()
        .ok_or(Error::Format)?;
    if body.len() < TAG_BYTES + LENGTH_BYTES {
        return Err(Error::Format);
    }
    let framed = Backend::aes256gcm_open(key, nonce, &bound(context), body)?;
    let (length, plain) = framed
        .split_first_chunk::<LENGTH_BYTES>()
        .ok_or(Error::Format)?;
    let length = u32::from_be_bytes(*length) as usize;
    Ok(Zeroizing::new(
        plain.get(..length).ok_or(Error::Format)?.to_vec(),
    ))
}
