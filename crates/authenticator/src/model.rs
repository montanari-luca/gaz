use std::path::PathBuf;
use std::sync::Arc;

use zeroize::Zeroizing;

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
pub struct View {
    pub phase: Phase,
    pub device: Option<DeviceUnlock>,
    pub entries: Arc<Vec<Entry>>,
    pub unreadable: usize,
    pub lock_after: LockAfter,
    pub offers: bool,
    pub other: Option<OtherAuthenticator>,
}

impl View {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub ids: Vec<String>,
    pub already: usize,
    pub file: Option<PathBuf>,
}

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
