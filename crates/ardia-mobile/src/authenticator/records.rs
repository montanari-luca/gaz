use ardia_authenticator::intake::Taken;
use ardia_authenticator::model::{
    self, DeviceUnlockState, ExportKind, LockAfter, Phase, Preview, Problem,
};
use ardia_otp::sites::Fit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AuthenticatorPhase {
    Loading,
    Missing,
    Damaged,
    TooNew,
    Locked,
    Open,
}

impl From<Phase> for AuthenticatorPhase {
    fn from(phase: Phase) -> Self {
        match phase {
            Phase::Loading => Self::Loading,
            Phase::Missing => Self::Missing,
            Phase::Damaged => Self::Damaged,
            Phase::TooNew => Self::TooNew,
            Phase::Locked => Self::Locked,
            Phase::Open => Self::Open,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AuthenticatorDeviceUnlock {
    Off,
    On,
    NotNow,
    Changed,
}

impl From<DeviceUnlockState> for AuthenticatorDeviceUnlock {
    fn from(state: DeviceUnlockState) -> Self {
        match state {
            DeviceUnlockState::Off => Self::Off,
            DeviceUnlockState::On => Self::On,
            DeviceUnlockState::NotNow => Self::NotNow,
            DeviceUnlockState::Changed => Self::Changed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AuthenticatorLockAfter {
    OneMinute,
    FiveMinutes,
    FifteenMinutes,
    OneHour,
}

impl From<LockAfter> for AuthenticatorLockAfter {
    fn from(after: LockAfter) -> Self {
        match after {
            LockAfter::OneMinute => Self::OneMinute,
            LockAfter::FiveMinutes => Self::FiveMinutes,
            LockAfter::FifteenMinutes => Self::FifteenMinutes,
            LockAfter::OneHour => Self::OneHour,
        }
    }
}

impl From<AuthenticatorLockAfter> for LockAfter {
    fn from(after: AuthenticatorLockAfter) -> Self {
        match after {
            AuthenticatorLockAfter::OneMinute => Self::OneMinute,
            AuthenticatorLockAfter::FiveMinutes => Self::FiveMinutes,
            AuthenticatorLockAfter::FifteenMinutes => Self::FifteenMinutes,
            AuthenticatorLockAfter::OneHour => Self::OneHour,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorEntry {
    pub id: String,
    pub title: String,
    pub issuer: String,
    pub name: String,
    pub sites: Vec<String>,
}

impl From<&model::Entry> for AuthenticatorEntry {
    fn from(entry: &model::Entry) -> Self {
        Self {
            id: entry.id.clone(),
            title: entry.title.clone(),
            issuer: entry.issuer.clone(),
            name: entry.name.clone(),
            sites: entry.sites.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorOther {
    pub accounts: u32,
    pub its_password_stays: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorView {
    pub phase: AuthenticatorPhase,
    pub device: Option<AuthenticatorDeviceUnlock>,
    pub entries: Vec<AuthenticatorEntry>,
    pub unreadable: u32,
    pub lock_after: AuthenticatorLockAfter,
    pub offers: bool,
    pub other: Option<AuthenticatorOther>,
}

pub(crate) fn count(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

impl From<&model::View> for AuthenticatorView {
    fn from(view: &model::View) -> Self {
        Self {
            phase: view.phase.into(),
            device: view.device.map(|device| device.state.into()),
            entries: view.entries.iter().map(AuthenticatorEntry::from).collect(),
            unreadable: count(view.unreadable),
            lock_after: view.lock_after.into(),
            offers: view.offers,
            other: view.other.map(|other| AuthenticatorOther {
                accounts: count(other.accounts),
                its_password_stays: other.its_password_stays,
            }),
        }
    }
}

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorCode {
    pub text: String,
    pub remaining: u32,
    pub period: u32,
}

impl std::fmt::Debug for AuthenticatorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuthenticatorCode(…)")
    }
}

impl From<model::ShownCode> for AuthenticatorCode {
    fn from(code: model::ShownCode) -> Self {
        Self {
            text: code.text.expose().to_owned(),
            remaining: code.remaining,
            period: code.period,
        }
    }
}

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorNewAccount {
    pub issuer: String,
    pub name: String,
    pub key: String,
    pub site: String,
}

impl std::fmt::Debug for AuthenticatorNewAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuthenticatorNewAccount(…)")
    }
}

impl From<AuthenticatorNewAccount> for model::NewAccount {
    fn from(new: AuthenticatorNewAccount) -> Self {
        Self {
            issuer: new.issuer,
            name: new.name,
            key: model::Secret::new(new.key),
            site: new.site,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorFound {
    pub title: String,
    pub name: String,
    pub already: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorSkipped {
    pub title: String,
    pub why: String,
}

pub(crate) fn skipped(list: Vec<(String, &'static str)>) -> Vec<AuthenticatorSkipped> {
    list.into_iter()
        .map(|(title, why)| AuthenticatorSkipped {
            title,
            why: why.to_owned(),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorPreview {
    pub source: String,
    pub found: Vec<AuthenticatorFound>,
    pub skipped: Vec<AuthenticatorSkipped>,
    pub parts_missing: u32,
    pub readable_file: Option<String>,
}

impl From<Preview> for AuthenticatorPreview {
    fn from(preview: Preview) -> Self {
        Self {
            source: preview.source.to_owned(),
            found: preview
                .found
                .into_iter()
                .map(|found| AuthenticatorFound {
                    title: found.title,
                    name: found.name,
                    already: found.already,
                })
                .collect(),
            skipped: skipped(preview.skipped),
            parts_missing: count(preview.parts_missing),
            readable_file: preview.readable_file,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AuthenticatorRead {
    Preview { preview: AuthenticatorPreview },
    BackupLocked,
}

impl From<Taken> for AuthenticatorRead {
    fn from(taken: Taken) -> Self {
        match taken {
            Taken::Read(preview) => Self::Preview {
                preview: preview.into(),
            },
            Taken::BackupLocked => Self::BackupLocked,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorAdded {
    pub ids: Vec<String>,
    pub already: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AuthenticatorExport {
    Backup,
    ApplePasswords,
    SetupLinks,
}

impl From<AuthenticatorExport> for ExportKind {
    fn from(kind: AuthenticatorExport) -> Self {
        match kind {
            AuthenticatorExport::Backup => Self::Backup,
            AuthenticatorExport::ApplePasswords => Self::ApplePasswords,
            AuthenticatorExport::SetupLinks => Self::SetupLinks,
        }
    }
}

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for AuthenticatorFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuthenticatorFile(…)")
    }
}

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorLinks {
    pub links: Vec<String>,
    pub skipped: Vec<AuthenticatorSkipped>,
}

impl std::fmt::Debug for AuthenticatorLinks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuthenticatorLinks(…)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuthenticatorMatch {
    pub entry: AuthenticatorEntry,
    pub sure: bool,
}

pub(crate) fn is_sure(fit: Fit) -> bool {
    fit == Fit::Saved
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AuthenticatorOffer {
    Nothing,
    Locked,
    Accounts { matches: Vec<AuthenticatorMatch> },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum AuthenticatorProblem {
    #[error("cancelled")]
    Cancelled,
    #[error("wrong password")]
    WrongPassword,
    #[error("wrong recovery key")]
    WrongRecoveryKey,
    #[error("too many tries")]
    TooManyTries { seconds: u64 },
    #[error("weak password")]
    WeakPassword,
    #[error("locked")]
    Locked,
    #[error("the device refused")]
    DeviceRefused,
    #[error("the device can't unlock now")]
    DeviceNotNow,
    #[error("the device's unlock changed")]
    DeviceChanged,
    #[error("couldn't save")]
    CouldNotSave,
    #[error("couldn't read")]
    CouldNotRead,
    #[error("nothing found")]
    NothingFound,
    #[error("no code on the page")]
    NoCodeOnPage,
    #[error("the page changed")]
    PageChanged,
    #[error("couldn't fill")]
    CouldNotFill,
    #[error("encrypted")]
    Encrypted,
    #[error("bad key")]
    BadKey,
    #[error("bad site")]
    BadSite,
    #[error("nothing to export")]
    NothingToExport,
    #[error("unsupported")]
    Unsupported { why: String },
    #[error("too many")]
    TooMany,
    #[error("stopped")]
    Stopped,
}

impl From<Problem> for AuthenticatorProblem {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Cancelled => Self::Cancelled,
            Problem::WrongPassword => Self::WrongPassword,
            Problem::WrongRecoveryKey => Self::WrongRecoveryKey,
            Problem::TooManyTries { seconds } => Self::TooManyTries { seconds },
            Problem::WeakPassword | Problem::PasswordsDiffer => Self::WeakPassword,
            Problem::Locked => Self::Locked,
            Problem::DeviceRefused(_) => Self::DeviceRefused,
            Problem::DeviceNotNow(_) => Self::DeviceNotNow,
            Problem::DeviceChanged(_) => Self::DeviceChanged,
            Problem::CouldNotSave => Self::CouldNotSave,
            Problem::CouldNotRead => Self::CouldNotRead,
            Problem::NothingFound => Self::NothingFound,
            Problem::NoCodeOnPage => Self::NoCodeOnPage,
            Problem::PageChanged => Self::PageChanged,
            Problem::CouldNotFill => Self::CouldNotFill,
            Problem::Encrypted => Self::Encrypted,
            Problem::BadKey => Self::BadKey,
            Problem::BadSite => Self::BadSite,
            Problem::NothingToExport => Self::NothingToExport,
            Problem::Unsupported(why) => Self::Unsupported {
                why: why.to_owned(),
            },
            Problem::TooMany => Self::TooMany,
            Problem::Stopped => Self::Stopped,
        }
    }
}
