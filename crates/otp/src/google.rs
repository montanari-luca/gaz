use std::collections::BTreeMap;

use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use base64::Engine;
use zeroize::Zeroizing;

use crate::account::{Account, Draft};
use crate::code::{Algorithm, Generator, DEFAULT_PERIOD};
use crate::formats::{Imported, Skipped};
use crate::{percent, seal, uri, Error};

const PREFIX: &str = "otpauth-migration://offline";
const LONGEST_LINK: usize = 64 * 1024;
const MOST_PARTS: usize = 100;
pub const PER_PART: usize = 10;
const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

pub fn is_export_link(text: &str) -> bool {
    uri::starts_with_folded(text.trim_start(), "otpauth-migration://")
}

#[derive(Debug)]
pub struct Part {
    pub batch: i64,
    pub index: usize,
    pub size: usize,
    pub imported: Imported,
}

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

pub(crate) struct Reader<'a>(pub(crate) &'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn number(&mut self) -> Result<u64, Error> {
        let mut out = 0u64;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = self.0.split_first().ok_or(Error::Format)?;
            self.0 = rest;
            let bits = u64::from(byte & 0x7f);
            if shift == 63 && bits > 1 {
                return Err(Error::Format);
            }
            out |= bits << shift;
            if byte & 0x80 == 0 {
                return Ok(out);
            }
        }
        Err(Error::Format)
    }

    fn take(&mut self, length: u64) -> Result<&'a [u8], Error> {
        let length = usize::try_from(length).map_err(|_| Error::Format)?;
        let (head, rest) = self.0.split_at_checked(length).ok_or(Error::Format)?;
        self.0 = rest;
        Ok(head)
    }

    fn field(&mut self) -> Result<Option<(u64, Field<'a>)>, Error> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let tag = self.number()?;
        let value = match tag & 7 {
            0 => Field::Number(self.number()?),
            1 => Field::Bytes(self.take(8)?),
            2 => {
                let length = self.number()?;
                Field::Bytes(self.take(length)?)
            }
            5 => Field::Bytes(self.take(4)?),
            _ => return Err(Error::Format),
        };
        Ok(Some((tag >> 3, value)))
    }
}

fn split_label(name: &str, issuer: &str) -> (String, String) {
    match name.split_once(':') {
        Some((prefix, rest))
            if issuer.is_empty() || prefix.trim().eq_ignore_ascii_case(issuer.trim()) =>
        {
            let issuer = if issuer.is_empty() { prefix } else { issuer };
            (issuer.to_owned(), rest.to_owned())
        }
        _ => (issuer.to_owned(), name.to_owned()),
    }
}

fn read_entry(bytes: &[u8]) -> Result<Result<Draft, Skipped>, Error> {
    let mut reader = Reader(bytes);
    let mut secret = Zeroizing::new(Vec::new());
    let (mut name, mut issuer) = (String::new(), String::new());
    let (mut algorithm, mut digits, mut kind) = (0, 0, 0);
    while let Some(field) = reader.field()? {
        match field {
            (1, Field::Bytes(value)) => *secret = value.to_vec(),
            (2, Field::Bytes(value)) => name = String::from_utf8_lossy(value).into_owned(),
            (3, Field::Bytes(value)) => issuer = String::from_utf8_lossy(value).into_owned(),
            (4, Field::Number(value)) => algorithm = value,
            (5, Field::Number(value)) => digits = value,
            (6, Field::Number(value)) => kind = value,
            _ => {}
        }
    }
    let (issuer, name) = split_label(&name, &issuer);
    let generator = (|| {
        if kind == 1 {
            return Err(Error::CounterBased);
        }
        let algorithm = match algorithm {
            0 | 1 => Algorithm::Sha1,
            2 => Algorithm::Sha256,
            3 => Algorithm::Sha512,
            _ => return Err(Error::Algorithm),
        };
        let digits = match digits {
            0 | 1 => 6,
            2 => 8,
            _ => return Err(Error::Digits),
        };
        Generator::new(secret, algorithm, digits, DEFAULT_PERIOD)
    })();
    Ok(match generator {
        Ok(generator) => Ok(Draft::new(&issuer, &name, generator)),
        Err(reason) => Err(Skipped::new(&issuer, &name, reason)),
    })
}

pub fn parse(text: &str) -> Result<Part, Error> {
    let text = text.trim();
    if text.len() > LONGEST_LINK {
        return Err(Error::TooLarge);
    }
    if !uri::starts_with_folded(text, PREFIX) {
        return Err(Error::Format);
    }
    let query = text.split_once('?').ok_or(Error::Format)?.1;
    let data = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("data="))
        .ok_or(Error::Format)?;
    let data = percent::decode(data.split('#').next().unwrap_or_default(), false);
    let plain: Zeroizing<String> = Zeroizing::new(
        data.chars()
            .filter_map(|c| match c {
                ' ' | '-' => Some('+'),
                '_' => Some('/'),
                c if c.is_whitespace() => None,
                c => Some(c),
            })
            .collect(),
    );
    let payload = Zeroizing::new(
        LENIENT
            .decode(plain.as_bytes())
            .map_err(|_| Error::Format)?,
    );
    let mut reader = Reader(&payload);
    let mut imported = Imported::default();
    let (mut size, mut index, mut batch) = (1u64, 0u64, 0i64);
    while let Some(field) = reader.field()? {
        match field {
            (1, Field::Bytes(entry)) => match read_entry(entry)? {
                Ok(draft) => imported.drafts.push(draft),
                Err(skipped) => imported.skipped.push(skipped),
            },
            (3, Field::Number(value)) => size = value.max(1),
            (4, Field::Number(value)) => index = value,
            (5, Field::Number(value)) => batch = value as i64,
            _ => {}
        }
    }
    let size = usize::try_from(size)
        .ok()
        .filter(|size| *size <= MOST_PARTS)
        .ok_or(Error::Format)?;
    let index = usize::try_from(index)
        .ok()
        .filter(|index| *index < size)
        .ok_or(Error::Format)?;
    if imported.drafts.is_empty() && imported.skipped.is_empty() {
        return Err(Error::NothingToImport);
    }
    Ok(Part {
        batch,
        index,
        size,
        imported,
    })
}

#[derive(Debug, Default)]
pub struct Joiner {
    batch: Option<(i64, usize)>,
    parts: BTreeMap<usize, Imported>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub have: usize,
    pub of: usize,
}

impl Joiner {
    pub fn add(&mut self, part: Part) -> Progress {
        if self.batch != Some((part.batch, part.size)) {
            self.batch = Some((part.batch, part.size));
            self.parts.clear();
        }
        self.parts.insert(part.index, part.imported);
        self.progress()
    }

    pub fn progress(&self) -> Progress {
        Progress {
            have: self.parts.len(),
            of: self.batch.map_or(0, |(_, size)| size),
        }
    }

    pub fn is_complete(&self) -> bool {
        let progress = self.progress();
        progress.of > 0 && progress.have == progress.of
    }

    pub fn finish(self) -> Imported {
        let mut all = Imported::default();
        for (_, part) in self.parts {
            all.extend(part);
        }
        all
    }
}

fn put_number(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn put_field(out: &mut Vec<u8>, field: u64, value: u64) {
    put_number(out, field << 3);
    put_number(out, value);
}

fn put_bytes(out: &mut Vec<u8>, field: u64, bytes: &[u8]) {
    put_number(out, field << 3 | 2);
    put_number(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

pub struct Written {
    pub links: Vec<Zeroizing<String>>,
    pub skipped: Vec<Skipped>,
}

pub fn write(accounts: &[Account]) -> Result<Written, Error> {
    let mut skipped = Vec::new();
    let mut entries: Vec<Zeroizing<Vec<u8>>> = Vec::new();
    for account in accounts {
        let digits = match account.generator.digits {
            6 => 1,
            8 => 2,
            _ => {
                skipped.push(Skipped::new(&account.issuer, &account.name, Error::Digits));
                continue;
            }
        };
        if account.generator.period != DEFAULT_PERIOD {
            skipped.push(Skipped::new(&account.issuer, &account.name, Error::Period));
            continue;
        }
        let mut entry = Zeroizing::new(Vec::with_capacity(1024));
        put_bytes(&mut entry, 1, &account.generator.secret);
        put_bytes(&mut entry, 2, account.name.as_bytes());
        put_bytes(&mut entry, 3, account.issuer.as_bytes());
        let algorithm = match account.generator.algorithm {
            Algorithm::Sha1 => 1,
            Algorithm::Sha256 => 2,
            Algorithm::Sha512 => 3,
        };
        put_field(&mut entry, 4, algorithm);
        put_field(&mut entry, 5, digits);
        put_field(&mut entry, 6, 2);
        entries.push(entry);
    }
    let batch = u64::from(u32::from_be_bytes(seal::random()?) >> 1);
    let size = entries.len().div_ceil(PER_PART);
    let links = entries
        .chunks(PER_PART)
        .enumerate()
        .map(|(index, chunk)| {
            let mut payload = Zeroizing::new(Vec::with_capacity(PER_PART * 1024));
            for entry in chunk {
                put_bytes(&mut payload, 1, entry);
            }
            put_field(&mut payload, 2, 1);
            put_field(&mut payload, 3, size as u64);
            put_field(&mut payload, 4, index as u64);
            put_field(&mut payload, 5, batch);
            let data = Zeroizing::new(base64::engine::general_purpose::STANDARD.encode(&*payload));
            Zeroizing::new(format!("{PREFIX}?data={}", percent::encode(&data)))
        })
        .collect();
    Ok(Written { links, skipped })
}
