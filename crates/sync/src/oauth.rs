pub(crate) mod redirect;

use base64::Engine as _;
use sha2::Digest;
use zeroize::Zeroizing;

pub(crate) fn pkce_verifier() -> Zeroizing<String> {
    let half = || uuid::Uuid::new_v4().simple();
    Zeroizing::new(format!("{}{}", half(), half()))
}

pub fn pkce_challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(sha2::Sha256::digest(verifier.as_bytes()))
}

pub(crate) fn is_plain_token(token: &str) -> bool {
    (1..=8192).contains(&token.len()) && token.bytes().all(|byte| (b'!'..=b'~').contains(&byte))
}

pub fn form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
