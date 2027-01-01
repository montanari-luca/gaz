use zeroize::Zeroizing;

use crate::account::{clean_sites, Account, Draft};
use crate::code::{Algorithm, Generator};
use crate::formats::{Imported, Source};
use crate::{sites, Error};

pub const MOST_HANDED: usize = 100_000;

#[derive(Clone, PartialEq, Eq)]
pub struct Handed {
    pub title: String,
    pub issuer: String,
    pub name: String,
    pub secret: Zeroizing<Vec<u8>>,
    pub algorithm: Algorithm,
    pub digits: u16,
    pub period: u32,
    pub addresses: Vec<String>,
}

impl Handed {
    fn draft(self) -> Result<Draft, Error> {
        let issuer = match self.issuer.trim().is_empty() {
            true => &self.title,
            false => &self.issuer,
        };
        let digits = u8::try_from(self.digits).map_err(|_| Error::Digits)?;
        let generator = Generator::new(self.secret, self.algorithm, digits, self.period)?;
        let found: Vec<String> = self
            .addresses
            .iter()
            .filter_map(|address| sites::site_of_address(address))
            .collect();
        let mut draft = Draft::new(issuer, &self.name, generator);
        draft.sites = clean_sites(found.iter().map(String::as_str));
        Ok(draft)
    }
}

pub fn read(handed: Vec<Handed>) -> Result<Imported, Error> {
    if handed.len() > MOST_HANDED {
        return Err(Error::TooLarge);
    }
    let mut out = Imported::from(Source::AnotherApp);
    for one in handed {
        let (title, name) = (one.title.clone(), one.name.clone());
        out.push(&title, &name, one.draft());
    }
    out.found()
}

pub fn write(accounts: &[Account]) -> Vec<Handed> {
    accounts
        .iter()
        .map(|account| Handed {
            title: account.title().to_owned(),
            issuer: account.issuer.clone(),
            name: account.name.clone(),
            secret: account.generator.secret.clone(),
            algorithm: account.generator.algorithm,
            digits: u16::from(account.generator.digits),
            period: account.generator.period,
            addresses: account
                .sites
                .iter()
                .map(|site| format!("https://{site}/"))
                .collect(),
        })
        .collect()
}
