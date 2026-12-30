use std::path::PathBuf;
use std::sync::Arc;

use gpui::Image;
use zeroize::Zeroizing;

use crate::i18n::{t, tf};

pub const SHORTEST_PASSWORD: usize = 8;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(text: impl Into<String>) -> Secret {
        Secret(Zeroizing::new(text.into()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Loading,
    Missing,
    Damaged,
    TooNew,
    Locked,
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceUnlockState {
    Off,
    On,
    NotNow,
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceUnlock {
    pub name: &'static str,
    pub state: DeviceUnlockState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LockAfter {
    OneMinute,
    #[default]
    FiveMinutes,
    FifteenMinutes,
    OneHour,
}

impl LockAfter {
    pub const ALL: [LockAfter; 4] = [
        LockAfter::OneMinute,
        LockAfter::FiveMinutes,
        LockAfter::FifteenMinutes,
        LockAfter::OneHour,
    ];

    pub fn seconds(self) -> u64 {
        match self {
            LockAfter::OneMinute => 60,
            LockAfter::FiveMinutes => 5 * 60,
            LockAfter::FifteenMinutes => 15 * 60,
            LockAfter::OneHour => 60 * 60,
        }
    }

    pub fn of_seconds(seconds: u64) -> LockAfter {
        Self::ALL
            .into_iter()
            .find(|choice| choice.seconds() == seconds)
            .unwrap_or_default()
    }

    pub fn title(self) -> &'static str {
        match self {
            LockAfter::OneMinute => "1 minute",
            LockAfter::FiveMinutes => "5 minutes",
            LockAfter::FifteenMinutes => "15 minutes",
            LockAfter::OneHour => "1 hour",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub issuer: String,
    pub name: String,
    pub sites: Vec<String>,
}

impl Entry {
    pub fn detail(&self) -> Option<&str> {
        (self.name != self.title && !self.name.is_empty()).then_some(self.name.as_str())
    }

    pub fn spoken(&self) -> String {
        match self.detail() {
            Some(name) => format!("{}, {name}", self.title),
            None => self.title.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtherAuthenticator {
    pub accounts: usize,
    pub its_password_stays: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthenticatorView {
    pub phase: Phase,
    pub device: Option<DeviceUnlock>,
    pub entries: Arc<Vec<Entry>>,
    pub unreadable: usize,
    pub lock_after: LockAfter,
    pub offers: bool,
    pub other: Option<OtherAuthenticator>,
}

impl AuthenticatorView {
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn device_opens(&self) -> Option<&'static str> {
        self.device
            .filter(|device| device.state == DeviceUnlockState::On)
            .map(|device| device.name)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ShownCode {
    pub text: Secret,
    pub remaining: u32,
    pub period: u32,
}

impl ShownCode {
    pub fn grouped(&self) -> String {
        let text = self.text.expose();
        match text.split_at_checked(text.len() / 2) {
            Some((first, second)) if !first.is_empty() => format!("{first} {second}"),
            _ => text.to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    Backup,
    ApplePasswords,
    SetupLinks,
}

impl ExportKind {
    pub fn file_name(self) -> &'static str {
        match self {
            ExportKind::Backup => "Gaz Authenticator.gazbackup",
            ExportKind::ApplePasswords => "Gaz Authenticator.csv",
            ExportKind::SetupLinks => "Gaz Authenticator.txt",
        }
    }

    pub fn is_readable(self) -> bool {
        self != ExportKind::Backup
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewAccount {
    pub issuer: String,
    pub name: String,
    pub key: Secret,
    pub site: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthenticatorCall {
    Create {
        password: Secret,
    },
    Unlock {
        password: Secret,
    },
    UnlockWithDevice,
    Recover {
        key: Secret,
        password: Secret,
    },
    ChangePassword {
        current: Secret,
        password: Secret,
    },
    NewRecoveryKey {
        password: Secret,
    },
    UseDevice(bool),
    LockAfter(LockAfter),
    Offers(bool),
    Add(NewAccount),
    Edit {
        id: String,
        issuer: String,
        name: String,
        sites: Vec<String>,
    },
    Remove(String),
    Fill {
        tab: ardia_state::TabId,
        id: String,
    },
    ReadText(Secret),
    ReadFile,
    ReadPage(ardia_state::TabId),
    OpenBackup {
        password: Secret,
    },
    Import {
        chosen: Vec<usize>,
        trash_file: bool,
    },
    SaveRecoveryKey(Secret),
    Export {
        kind: ExportKind,
        password: Secret,
        backup_password: Secret,
    },
    Pictures {
        password: Secret,
    },
    Combine {
        password: Secret,
    },
    LeaveOtherOut,
    Erase {
        password: Secret,
    },
    StartOver,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub title: String,
    pub name: String,
    pub already: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preview {
    pub source: &'static str,
    pub found: Vec<Found>,
    pub skipped: Vec<(String, &'static str)>,
    pub parts_missing: usize,
    pub readable_file: Option<String>,
}

impl Preview {
    pub fn fresh(&self) -> Vec<usize> {
        self.found
            .iter()
            .enumerate()
            .filter_map(|(at, found)| (!found.already).then_some(at))
            .collect()
    }
}

#[derive(Clone, Debug)]
pub enum AuthenticatorAnswer {
    Done,
    RecoveryKey(Secret),
    Added {
        ids: Vec<String>,
        already: usize,
        file_left: bool,
    },
    Preview(Preview),
    BackupLocked,
    Saved(PathBuf),
    Pictures {
        pictures: Vec<Arc<Image>>,
        skipped: Vec<(String, &'static str)>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthenticatorProblem {
    Cancelled,
    WrongPassword,
    WrongRecoveryKey,
    TooManyTries { seconds: u64 },
    WeakPassword,
    PasswordsDiffer,
    Locked,
    DeviceRefused(&'static str),
    DeviceNotNow(&'static str),
    DeviceChanged(&'static str),
    CouldNotSave,
    CouldNotRead,
    NothingFound,
    NoCodeOnPage,
    PageChanged,
    CouldNotFill,
    Encrypted,
    BadKey,
    BadSite,
    NothingToExport,
    Unsupported(&'static str),
    TooMany,
    Stopped,
}

impl AuthenticatorProblem {
    pub fn text(&self) -> String {
        let words = match self {
            Self::Cancelled => return String::new(),
            Self::TooManyTries { seconds } => {
                return tf(
                    "Too many tries. Try again in {seconds} seconds.",
                    &[("seconds", &seconds.to_string())],
                );
            }
            Self::WeakPassword => {
                return tf(
                    "Use at least {count} characters.",
                    &[("count", &SHORTEST_PASSWORD.to_string())],
                );
            }
            Self::DeviceRefused(name) => {
                return tf(
                    "{name} didn’t unlock it. Use your password.",
                    &[("name", name)],
                );
            }
            Self::DeviceNotNow(name) => {
                return tf(
                    "{name} isn’t available right now. Use your password.",
                    &[("name", name)],
                );
            }
            Self::DeviceChanged(name) => {
                return tf(
                    "{name} changed on this computer. Type your password to turn it back on.",
                    &[("name", name)],
                );
            }
            Self::WrongPassword => "That password isn’t right.",
            Self::WrongRecoveryKey => "That recovery key isn’t right.",
            Self::PasswordsDiffer => "The two passwords don’t match.",
            Self::Locked => "The authenticator locked. Unlock it and try again.",
            Self::CouldNotSave => "Gaz couldn’t save that. Nothing changed.",
            Self::CouldNotRead => "Gaz couldn’t read that file.",
            Self::NothingFound => "There are no codes in it.",
            Self::NoCodeOnPage => "Gaz found no setup code on this page.",
            Self::PageChanged => "The page changed before Gaz could fill the code.",
            Self::CouldNotFill => "Gaz couldn’t fill the code, so it copied it. Paste it instead.",
            Self::Encrypted => {
                "That file is encrypted. Export it again without a password, then import that file."
            }
            Self::BadKey => "That isn’t a valid setup key.",
            Self::BadSite => "That isn’t a website address.",
            Self::NothingToExport => "There are no codes to export yet.",
            Self::Unsupported(reason) => reason,
            Self::TooMany => "That’s more than Gaz can hold.",
            Self::Stopped => "Gaz couldn’t finish that. Try again.",
        };
        t(words).to_owned()
    }
}

pub type AuthenticatorReply =
    futures::channel::oneshot::Receiver<Result<AuthenticatorAnswer, AuthenticatorProblem>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_split_in_the_middle() {
        let shown = |text: &str| {
            ShownCode {
                text: Secret::new(text),
                remaining: 1,
                period: 30,
            }
            .grouped()
        };
        assert_eq!(shown("123456"), "123 456");
        assert_eq!(shown("1234567"), "123 4567");
        assert_eq!(shown("12345678"), "1234 5678");
    }

    #[test]
    fn every_lock_delay_reads_back_and_an_unknown_one_is_five_minutes() {
        for choice in LockAfter::ALL {
            assert_eq!(LockAfter::of_seconds(choice.seconds()), choice);
        }
        assert_eq!(LockAfter::of_seconds(0), LockAfter::FiveMinutes);
        assert_eq!(LockAfter::of_seconds(u64::MAX), LockAfter::FiveMinutes);
    }
}
