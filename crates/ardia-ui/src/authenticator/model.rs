use std::path::PathBuf;
use std::sync::Arc;

pub use ardia_authenticator::model::{
    DeviceUnlock, DeviceUnlockState, Entry, ExportKind, Found, LockAfter, NewAccount,
    OtherAuthenticator, Phase, Preview, Problem as AuthenticatorProblem, SHORTEST_PASSWORD, Secret,
    ShownCode, View as AuthenticatorView,
};
use gpui::Image;

use crate::i18n::{t, tf};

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

pub fn problem_text(problem: &AuthenticatorProblem) -> String {
    let words = match problem {
        AuthenticatorProblem::Cancelled => return String::new(),
        AuthenticatorProblem::TooManyTries { seconds } => {
            return tf(
                "Too many tries. Try again in {seconds} seconds.",
                &[("seconds", &seconds.to_string())],
            );
        }
        AuthenticatorProblem::WeakPassword => {
            return tf(
                "Use at least {count} characters.",
                &[("count", &SHORTEST_PASSWORD.to_string())],
            );
        }
        AuthenticatorProblem::DeviceRefused(name) => {
            return tf(
                "{name} didn’t unlock it. Use your password.",
                &[("name", name)],
            );
        }
        AuthenticatorProblem::DeviceNotNow(name) => {
            return tf(
                "{name} isn’t available right now. Use your password.",
                &[("name", name)],
            );
        }
        AuthenticatorProblem::DeviceChanged(name) => {
            return tf(
                "{name} changed on this computer. Type your password to turn it back on.",
                &[("name", name)],
            );
        }
        AuthenticatorProblem::WrongPassword => "That password isn’t right.",
        AuthenticatorProblem::WrongRecoveryKey => "That recovery key isn’t right.",
        AuthenticatorProblem::PasswordsDiffer => "The two passwords don’t match.",
        AuthenticatorProblem::Locked => "The authenticator locked. Unlock it and try again.",
        AuthenticatorProblem::CouldNotSave => "Gaz couldn’t save that. Nothing changed.",
        AuthenticatorProblem::CouldNotRead => "Gaz couldn’t read that file.",
        AuthenticatorProblem::NothingFound => "There are no codes in it.",
        AuthenticatorProblem::NoCodeOnPage => "Gaz found no setup code on this page.",
        AuthenticatorProblem::PageChanged => "The page changed before Gaz could fill the code.",
        AuthenticatorProblem::CouldNotFill => {
            "Gaz couldn’t fill the code, so it copied it. Paste it instead."
        }
        AuthenticatorProblem::Encrypted => {
            "That file is encrypted. Export it again without a password, then import that file."
        }
        AuthenticatorProblem::BadKey => "That isn’t a valid setup key.",
        AuthenticatorProblem::BadSite => "That isn’t a website address.",
        AuthenticatorProblem::NothingToExport => "There are no codes to export yet.",
        AuthenticatorProblem::Unsupported(reason) => reason,
        AuthenticatorProblem::TooMany => "That’s more than Gaz can hold.",
        AuthenticatorProblem::Stopped => "Gaz couldn’t finish that. Try again.",
    };
    t(words).to_owned()
}

pub type AuthenticatorReply =
    futures::channel::oneshot::Receiver<Result<AuthenticatorAnswer, AuthenticatorProblem>>;
