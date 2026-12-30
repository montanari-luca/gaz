use ardia_authenticator::model::Secret;
use ardia_otp::transfer::Handed;
use ardia_otp::{Algorithm, sites};
use zeroize::Zeroizing;

use super::{Authenticator, AuthenticatorRead, Outcome};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AuthenticatorHashing {
    Sha1,
    Sha256,
    Sha512,
}

impl From<AuthenticatorHashing> for Algorithm {
    fn from(hashing: AuthenticatorHashing) -> Self {
        match hashing {
            AuthenticatorHashing::Sha1 => Self::Sha1,
            AuthenticatorHashing::Sha256 => Self::Sha256,
            AuthenticatorHashing::Sha512 => Self::Sha512,
        }
    }
}

impl From<Algorithm> for AuthenticatorHashing {
    fn from(algorithm: Algorithm) -> Self {
        match algorithm {
            Algorithm::Sha1 => Self::Sha1,
            Algorithm::Sha256 => Self::Sha256,
            Algorithm::Sha512 => Self::Sha512,
        }
    }
}

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorHanded {
    pub title: String,
    pub issuer: String,
    pub name: String,
    pub secret: Vec<u8>,
    pub hashing: AuthenticatorHashing,
    pub digits: u16,
    pub period: u32,
    pub addresses: Vec<String>,
}

impl From<AuthenticatorHanded> for Handed {
    fn from(handed: AuthenticatorHanded) -> Self {
        Self {
            title: handed.title,
            issuer: handed.issuer,
            name: handed.name,
            secret: Zeroizing::new(handed.secret),
            algorithm: handed.hashing.into(),
            digits: handed.digits,
            period: handed.period,
            addresses: handed.addresses,
        }
    }
}

impl From<Handed> for AuthenticatorHanded {
    fn from(handed: Handed) -> Self {
        Self {
            title: handed.title,
            issuer: handed.issuer,
            name: handed.name,
            secret: handed.secret.to_vec(),
            hashing: handed.algorithm.into(),
            digits: handed.digits,
            period: handed.period,
            addresses: handed.addresses,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorSuggestion {
    pub id: String,
    pub label: String,
    pub sites: Vec<String>,
}

#[uniffi::export]
impl Authenticator {
    pub async fn read_handed(
        &self,
        handed: Vec<AuthenticatorHanded>,
    ) -> Outcome<AuthenticatorRead> {
        let handed: Vec<Handed> = handed.into_iter().map(Handed::from).collect();
        self.run(move |desk| {
            let taken = desk.take(|intake, known| intake.take_handed(handed, known));
            Ok(taken?.into())
        })
        .await
    }

    pub async fn hand_over(&self, password: String) -> Outcome<Vec<AuthenticatorHanded>> {
        let password = Secret::new(password);
        self.run(move |desk| {
            let handed = desk.hand_over(&password)?;
            Ok(handed.into_iter().map(AuthenticatorHanded::from).collect())
        })
        .await
    }

    #[must_use]
    pub fn suggestions(&self) -> Option<Vec<AuthenticatorSuggestion>> {
        let desk = &self.codes.desk;
        if !desk.view().offers {
            return Some(Vec::new());
        }
        let accounts = desk.keeper.accounts().ok()?;
        let suggestions = accounts.iter().filter_map(|account| {
            let sites = sites::known(account);
            let title = account.title();
            let label = if account.name.is_empty() || account.name == title {
                title.to_owned()
            } else {
                format!("{title} ({})", account.name)
            };
            (!sites.is_empty()).then(|| AuthenticatorSuggestion {
                id: account.id.clone(),
                label,
                sites,
            })
        });
        Some(suggestions.collect())
    }
}
