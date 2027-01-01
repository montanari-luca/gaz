use zeroize::Zeroizing;

use crate::account::Draft;
use crate::code::{Algorithm, Generator, DEFAULT_DIGITS, DEFAULT_PERIOD};
use crate::{base32, percent, Error};

pub const LONGEST_URI: usize = 4096;
const SCHEME: &str = "otpauth://";

pub fn is_setup_link(text: &str) -> bool {
    starts_with_folded(text.trim_start(), SCHEME)
}

pub(crate) fn starts_with_folded(text: &str, prefix: &str) -> bool {
    text.as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn number<T: std::str::FromStr>(
    value: Option<&Zeroizing<String>>,
    default: T,
    wrong: Error,
) -> Result<T, Error> {
    match value.map(|v| v.trim()) {
        None | Some("") => Ok(default),
        Some(text) => text.parse().map_err(|_| wrong),
    }
}

pub fn parse(text: &str) -> Result<Draft, Error> {
    let text = text.trim();
    if text.len() > LONGEST_URI {
        return Err(Error::TooLarge);
    }
    let rest = text
        .get(SCHEME.len()..)
        .filter(|_| is_setup_link(text))
        .and_then(|rest| rest.split('#').next())
        .ok_or(Error::Format)?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (kind, label) = path.split_once('/').unwrap_or((path, ""));
    match kind.to_ascii_lowercase().as_str() {
        "totp" => {}
        "hotp" => return Err(Error::CounterBased),
        _ => return Err(Error::Format),
    }
    let mut fields: Vec<(String, Zeroizing<String>)> = Vec::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = percent::decode(key, true).to_ascii_lowercase();
        if !fields.iter().any(|(known, _)| *known == key) {
            fields.push((key, percent::decode(value, true)));
        }
    }
    let field = |name: &str| {
        fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    };
    if field("encoder").is_some_and(|encoder| encoder.eq_ignore_ascii_case("steam")) {
        return Err(Error::Algorithm);
    }
    let label = percent::decode(label, false);
    let (prefix, name) = match label.split_once(':') {
        Some((prefix, name)) => (prefix.trim(), name.trim()),
        None => ("", label.trim()),
    };
    let issuer = field("issuer")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .unwrap_or(prefix);
    let algorithm = match field("algorithm").map(|v| v.trim()) {
        None | Some("") => Algorithm::default(),
        Some(name) => Algorithm::named(name)?,
    };
    let generator = Generator::new(
        base32::decode(field("secret").ok_or(Error::Secret)?)?,
        algorithm,
        number(field("digits"), DEFAULT_DIGITS, Error::Digits)?,
        number(field("period"), DEFAULT_PERIOD, Error::Period)?,
    )?;
    Ok(Draft::new(issuer, name, generator))
}

pub fn write(issuer: &str, name: &str, generator: &Generator) -> Zeroizing<String> {
    let label = match issuer {
        "" => percent::encode(name),
        issuer => format!("{}:{}", percent::encode(issuer), percent::encode(name)),
    };
    let secret = base32::encode(&generator.secret);
    let mut out = Zeroizing::new(String::with_capacity(
        SCHEME.len() + label.len() * 2 + secret.len() + 96,
    ));
    out.push_str(SCHEME);
    out.push_str("totp/");
    out.push_str(&label);
    out.push_str("?secret=");
    out.push_str(&secret);
    if !issuer.is_empty() {
        out.push_str("&issuer=");
        out.push_str(&percent::encode(issuer));
    }
    out.push_str(&format!(
        "&algorithm={}&digits={}&period={}",
        generator.algorithm.name(),
        generator.digits,
        generator.period
    ));
    out
}
