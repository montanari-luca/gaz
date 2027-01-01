use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zeroize::{Zeroize, Zeroizing};

use crate::code::{Algorithm, Generator};
use crate::{base32, Error};

pub const LONGEST_TEXT: usize = 200;
pub const MOST_SITES: usize = 32;
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub issuer: String,
    pub name: String,
    pub generator: Generator,
    pub sites: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub issuer: String,
    pub name: String,
    pub generator: Generator,
    pub sites: Vec<String>,
    pub created: i64,
    pub extra: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    v: u32,
    issuer: String,
    name: String,
    secret: String,
    algorithm: Algorithm,
    digits: u8,
    period: u32,
    #[serde(default)]
    sites: Vec<String>,
    #[serde(default)]
    created: i64,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl Drop for Stored {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

pub fn clean_text(text: &str) -> String {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(LONGEST_TEXT)
        .collect()
}

pub(crate) fn clean_sites<'a>(sites: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for site in sites {
        if out.len() < MOST_SITES
            && crate::sites::is_site(site)
            && !out.iter().any(|known| known == site)
        {
            out.push(site.to_owned());
        }
    }
    out
}

impl Draft {
    pub fn new(issuer: &str, name: &str, generator: Generator) -> Draft {
        Draft {
            issuer: clean_text(issuer),
            name: clean_text(name),
            generator,
            sites: Vec::new(),
        }
    }

    pub fn on_site(mut self, address: &str) -> Draft {
        if let Some(site) = crate::sites::site_of_address(address) {
            self.sites = vec![site];
        }
        self
    }

    pub fn save_as(self, id: String, created: i64) -> Account {
        Account {
            id,
            issuer: self.issuer,
            name: self.name,
            generator: self.generator,
            sites: clean_sites(self.sites.iter().map(String::as_str)),
            created,
            extra: Map::new(),
        }
    }
}

impl Account {
    pub fn title(&self) -> &str {
        [self.issuer.as_str(), self.name.as_str()]
            .into_iter()
            .find(|text| !text.is_empty())
            .unwrap_or("Account")
    }

    pub fn setup_link(&self) -> Zeroizing<String> {
        crate::uri::write(&self.issuer, &self.name, &self.generator)
    }

    pub(crate) fn to_bytes(&self) -> Result<Zeroizing<Vec<u8>>, Error> {
        let stored = Stored {
            v: VERSION,
            issuer: self.issuer.clone(),
            name: self.name.clone(),
            secret: base32::encode(&self.generator.secret).to_string(),
            algorithm: self.generator.algorithm,
            digits: self.generator.digits,
            period: self.generator.period,
            sites: self.sites.clone(),
            created: self.created,
            extra: self.extra.clone(),
        };
        let mut out = Zeroizing::new(Vec::with_capacity(4096));
        serde_json::to_writer(&mut *out, &stored).map_err(|_| Error::Format)?;
        Ok(out)
    }

    pub(crate) fn from_bytes(id: &str, bytes: &[u8]) -> Result<Account, Error> {
        let mut stored: Stored = serde_json::from_slice(bytes).map_err(|_| Error::Format)?;
        if stored.v != VERSION {
            return Err(Error::NewerVersion);
        }
        let generator = Generator::new(
            base32::decode(&stored.secret)?,
            stored.algorithm,
            stored.digits,
            stored.period,
        )?;
        Ok(Account {
            id: id.to_owned(),
            issuer: clean_text(&stored.issuer),
            name: clean_text(&stored.name),
            generator,
            sites: clean_sites(stored.sites.iter().map(String::as_str)),
            created: stored.created,
            extra: std::mem::take(&mut stored.extra),
        })
    }
}
