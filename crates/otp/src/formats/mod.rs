use serde_json::Value;
use zeroize::Zeroize;

use crate::account::{clean_text, Draft};
use crate::code::{Algorithm, Generator, DEFAULT_DIGITS, DEFAULT_PERIOD};
use crate::{base32, google, uri, Error};

mod json;
mod tables;

pub const LARGEST_FILE: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub title: String,
    pub reason: Error,
}

impl Skipped {
    pub fn new(issuer: &str, name: &str, reason: Error) -> Skipped {
        let (issuer, name) = (clean_text(issuer), clean_text(name));
        let title = match (issuer.is_empty(), name.is_empty()) {
            (false, false) => format!("{issuer} ({name})"),
            (false, true) => issuer,
            (true, _) => name,
        };
        Skipped { title, reason }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    SetupLinks,
    GoogleAuthenticator,
    ApplePasswords,
    Aegis,
    TwoFas,
    Bitwarden,
    Spreadsheet,
    Backup,
    AnotherApp,
}

#[derive(Debug, Default)]
pub struct Imported {
    pub source: Option<Source>,
    pub drafts: Vec<Draft>,
    pub skipped: Vec<Skipped>,
    pub parts_missing: usize,
}

impl Imported {
    pub(crate) fn from(source: Source) -> Imported {
        Imported {
            source: Some(source),
            ..Imported::default()
        }
    }

    pub(crate) fn extend(&mut self, other: Imported) {
        self.source = self.source.or(other.source);
        self.drafts.extend(other.drafts);
        self.skipped.extend(other.skipped);
        self.parts_missing += other.parts_missing;
    }

    pub(crate) fn push(&mut self, issuer: &str, name: &str, read: Result<Draft, Error>) {
        match read {
            Ok(draft) => self.drafts.push(draft),
            Err(reason) => self.skipped.push(Skipped::new(issuer, name, reason)),
        }
    }

    pub(crate) fn found(self) -> Result<Imported, Error> {
        if self.drafts.is_empty() && self.skipped.is_empty() {
            return Err(Error::NothingToImport);
        }
        Ok(self)
    }
}

pub(crate) fn setup_text(issuer: &str, name: &str, setup: &str) -> Result<Draft, Error> {
    let setup = setup.trim();
    if uri::starts_with_folded(setup, "steam://") {
        return Err(Error::Algorithm);
    }
    if uri::is_setup_link(setup) {
        let mut draft = uri::parse(setup)?;
        if draft.issuer.is_empty() {
            draft.issuer = clean_text(issuer);
        }
        if draft.name.is_empty() {
            draft.name = clean_text(name);
        }
        return Ok(draft);
    }
    Ok(Draft::new(issuer, name, Generator::from_key(setup)?))
}

pub(crate) fn parts(
    secret: &str,
    algorithm: Option<&str>,
    digits: Option<u64>,
    period: Option<u64>,
) -> Result<Generator, Error> {
    Generator::new(
        base32::decode(secret)?,
        algorithm.map_or(Ok(Algorithm::default()), Algorithm::named)?,
        digits
            .map_or(Ok(DEFAULT_DIGITS), u8::try_from)
            .map_err(|_| Error::Digits)?,
        period
            .map_or(Ok(DEFAULT_PERIOD), u32::try_from)
            .map_err(|_| Error::Period)?,
    )
}

fn lines(text: &str) -> Result<Imported, Error> {
    let mut out = Imported::default();
    let mut batches: Vec<(i64, google::Joiner)> = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if google::is_export_link(line) {
            let part = google::parse(line)?;
            let batch = part.batch;
            match batches.iter_mut().find(|(known, _)| *known == batch) {
                Some((_, joiner)) => {
                    joiner.add(part);
                }
                None => {
                    let mut joiner = google::Joiner::default();
                    joiner.add(part);
                    batches.push((batch, joiner));
                }
            }
            out.source = out.source.or(Some(Source::GoogleAuthenticator));
        } else if uri::is_setup_link(line) {
            out.source = out.source.or(Some(Source::SetupLinks));
            let label = line.split(['?', '#']).next().unwrap_or_default();
            let label = label.rsplit('/').next().unwrap_or_default();
            out.push("", &crate::percent::decode(label, false), uri::parse(line));
        }
    }
    for (_, joiner) in batches {
        let progress = joiner.progress();
        out.parts_missing += progress.of - progress.have;
        out.extend(joiner.finish());
    }
    out.found()
}

fn wipe(value: &mut Value) {
    match value {
        Value::String(text) => text.zeroize(),
        Value::Array(items) => items.iter_mut().for_each(wipe),
        Value::Object(map) => map.values_mut().for_each(wipe),
        _ => {}
    }
}

pub fn read(bytes: &[u8]) -> Result<Imported, Error> {
    if bytes.len() > LARGEST_FILE {
        return Err(Error::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Error::Format)?;
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err(Error::NothingToImport);
    }
    if text.starts_with(['{', '[']) {
        let mut value: Value = serde_json::from_str(text).map_err(|_| Error::Format)?;
        let read = json::read(&value);
        wipe(&mut value);
        return read?.found();
    }
    if uri::is_setup_link(text) || google::is_export_link(text) {
        return lines(text);
    }
    match tables::read(text) {
        Err(Error::Format) if text.contains("otpauth") => lines(text),
        read => read?.found(),
    }
}
