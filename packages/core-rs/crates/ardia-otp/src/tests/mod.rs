mod codes;
mod formats;
mod hostile;
mod pictures;
mod sites;
mod synced;
mod transfer;
mod vaults;

use crate::account::{Account, Draft};
use crate::code::{Algorithm, Generator};
use crate::kdf::Cost;
use crate::vault::new_id;

pub(crate) const QUICK: Cost = Cost {
    memory: 8,
    passes: 1,
    lanes: 1,
};
pub(crate) const KEY: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

pub(crate) fn draft(issuer: &str, name: &str, secret: &[u8]) -> Draft {
    let generator = Generator::new(secret.to_vec().into(), Algorithm::Sha1, 6, 30).unwrap();
    Draft::new(issuer, name, generator)
}

pub(crate) fn account(issuer: &str, name: &str, secret: &[u8]) -> Account {
    draft(issuer, name, secret).save_as(new_id().unwrap(), 1)
}

pub(crate) struct Dice(pub u64);

impl Dice {
    pub(crate) fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}
