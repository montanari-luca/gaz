use serde_json::Value;

use super::{parts, setup_text, Imported, Source};
use crate::account::Draft;
use crate::{backup, Error};

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn whole(value: &Value, key: &str) -> Option<u64> {
    value
        .get(key)
        .and_then(|v| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()))
}

fn first<'a>(texts: impl IntoIterator<Item = &'a str>) -> &'a str {
    texts
        .into_iter()
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

pub(super) fn read(value: &Value) -> Result<Imported, Error> {
    if backup::is_backup(value) {
        return Err(Error::EncryptedExport);
    }
    if value.get("header").is_some() && value.get("db").is_some() {
        return aegis(value);
    }
    if value.get("services").is_some() || value.get("servicesEncrypted").is_some() {
        return two_fas(value);
    }
    if value.get("items").is_some() || value.get("encrypted").is_some() {
        return bitwarden(value);
    }
    if value.get("kdfParams").is_some() || value.get("encryptedData").is_some() {
        return Err(Error::EncryptedExport);
    }
    Err(Error::Format)
}

fn aegis(value: &Value) -> Result<Imported, Error> {
    let db = value.get("db").ok_or(Error::Format)?;
    if db.is_string() {
        return Err(Error::EncryptedExport);
    }
    let mut out = Imported::from(Source::Aegis);
    for entry in db
        .get("entries")
        .and_then(Value::as_array)
        .ok_or(Error::Format)?
    {
        let (issuer, name) = (text(entry, "issuer"), text(entry, "name"));
        let info = entry.get("info").unwrap_or(&Value::Null);
        let read = match text(entry, "type") {
            "totp" => parts(
                text(info, "secret"),
                Some(text(info, "algo")).filter(|name| !name.is_empty()),
                whole(info, "digits"),
                whole(info, "period"),
            )
            .map(|generator| Draft::new(issuer, name, generator)),
            "hotp" => Err(Error::CounterBased),
            _ => Err(Error::Algorithm),
        };
        out.push(issuer, name, read);
    }
    Ok(out)
}

fn two_fas(value: &Value) -> Result<Imported, Error> {
    let services = value.get("services").and_then(Value::as_array);
    if services.is_none_or(Vec::is_empty) && !text(value, "servicesEncrypted").is_empty() {
        return Err(Error::EncryptedExport);
    }
    let mut out = Imported::from(Source::TwoFas);
    for service in services.ok_or(Error::Format)? {
        let otp = service.get("otp").unwrap_or(&Value::Null);
        let issuer = first([text(otp, "issuer"), text(service, "name")]);
        let name = first([text(otp, "account"), text(otp, "label")]);
        let read = match text(otp, "tokenType").to_ascii_uppercase().as_str() {
            "" | "TOTP" => parts(
                text(service, "secret"),
                Some(text(otp, "algorithm")).filter(|name| !name.is_empty()),
                whole(otp, "digits"),
                whole(otp, "period"),
            )
            .map(|generator| Draft::new(issuer, name, generator)),
            "HOTP" => Err(Error::CounterBased),
            _ => Err(Error::Algorithm),
        };
        out.push(issuer, name, read);
    }
    Ok(out)
}

fn bitwarden(value: &Value) -> Result<Imported, Error> {
    if value.get("encrypted").and_then(Value::as_bool) == Some(true) {
        return Err(Error::EncryptedExport);
    }
    let mut out = Imported::from(Source::Bitwarden);
    for item in value
        .get("items")
        .and_then(Value::as_array)
        .ok_or(Error::Format)?
    {
        let login = item.get("login").unwrap_or(&Value::Null);
        let setup = text(login, "totp");
        if setup.trim().is_empty() {
            continue;
        }
        let (issuer, name) = (text(item, "name"), text(login, "username"));
        let address = login
            .get("uris")
            .and_then(Value::as_array)
            .and_then(|uris| {
                uris.iter()
                    .map(|uri| text(uri, "uri"))
                    .find(|uri| !uri.is_empty())
            })
            .unwrap_or_default();
        out.push(
            issuer,
            name,
            setup_text(issuer, name, setup).map(|draft| draft.on_site(address)),
        );
    }
    Ok(out)
}
