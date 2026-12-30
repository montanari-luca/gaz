pub mod desk;
pub mod device_lock;
pub mod intake;
pub mod keeper;
pub mod marks;
pub mod model;
pub mod storage;
pub mod sync;
mod tries;

use std::time::{Instant, SystemTime};

pub use desk::Desk;
pub use keeper::{Keeper, Offer};

use crate::model::Problem;

pub const CODE_FIELD_SCRIPT: &str = include_str!("code_field.js");

pub trait Time: Send + Sync {
    fn now(&self) -> Instant;
    fn wall(&self) -> SystemTime;
}

pub struct SystemTimes;

impl Time for SystemTimes {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
}

pub fn told(error: ardia_otp::Error) -> Problem {
    use ardia_otp::Error;
    match error {
        Error::Authentication => Problem::WrongPassword,
        Error::WeakPassword => Problem::WeakPassword,
        Error::Secret => Problem::BadKey,
        Error::EncryptedExport => Problem::Encrypted,
        Error::NothingToImport => Problem::NothingFound,
        Error::TooLarge => Problem::TooMany,
        Error::Format => Problem::CouldNotRead,
        Error::Random => Problem::Stopped,
        Error::CounterBased
        | Error::Algorithm
        | Error::Digits
        | Error::Period
        | Error::NewerVersion => Problem::Unsupported(why_not(error)),
    }
}

pub fn why_not(error: ardia_otp::Error) -> &'static str {
    use ardia_otp::Error;
    match error {
        Error::CounterBased => "Counter-based codes don’t work in Gaz.",
        Error::Algorithm => "Gaz doesn’t know how this code is made.",
        Error::Digits => "Gaz can’t make codes of that length.",
        Error::Period => "Gaz can’t make codes that change at that pace.",
        Error::NewerVersion => "A newer version of Gaz made this.",
        Error::Secret => "Its setup key isn’t valid.",
        _ => "Gaz couldn’t read it.",
    }
}
