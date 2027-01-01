use zeroize::Zeroizing;

use super::{setup_text, Imported, Source};
use crate::{csv, Error};

const CODES: &[&str] = &[
    "otpauth",
    "otpauth url",
    "login_totp",
    "totp",
    "otp",
    "otpurl",
    "two_factor_code",
    "2fa",
];
const TITLES: &[&str] = &["title", "name", "issuer", "service"];
const NAMES: &[&str] = &[
    "username",
    "login_username",
    "user",
    "account",
    "email",
    "login",
];
const ADDRESSES: &[&str] = &["url", "login_uri", "website", "uri", "address"];

fn column(head: &[String], names: &[&str]) -> Option<usize> {
    names
        .iter()
        .find_map(|name| head.iter().position(|column| column == name))
}

fn without_username(title: &str, name: &str) -> String {
    title
        .strip_suffix(')')
        .and_then(|rest| rest.strip_suffix(name))
        .and_then(|rest| rest.strip_suffix('('))
        .filter(|_| !name.is_empty())
        .map_or(title, str::trim_end)
        .to_owned()
}

pub(super) fn read(text: &str) -> Result<Imported, Error> {
    let rows = csv::read(text)?;
    let (head, rows) = rows.split_first().ok_or(Error::NothingToImport)?;
    let head: Vec<String> = head
        .iter()
        .map(|cell| cell.trim().to_ascii_lowercase())
        .collect();
    let code = column(&head, CODES).ok_or(Error::Format)?;
    let (title, name, address) = (
        column(&head, TITLES),
        column(&head, NAMES),
        column(&head, ADDRESSES),
    );
    let source = match head.get(code).map(String::as_str) {
        Some("otpauth") => Source::ApplePasswords,
        Some("login_totp") => Source::Bitwarden,
        _ => Source::Spreadsheet,
    };
    let mut out = Imported::from(source);
    for row in rows {
        let cell = |at: Option<usize>| {
            at.and_then(|at| row.get(at))
                .map_or("", |c: &Zeroizing<String>| c.trim())
        };
        let setup = cell(Some(code));
        if setup.is_empty() {
            continue;
        }
        let (name, address) = (cell(name), cell(address));
        let title = without_username(cell(title), name);
        out.push(
            &title,
            name,
            setup_text(&title, name, setup).map(|draft| draft.on_site(address)),
        );
    }
    Ok(out)
}
