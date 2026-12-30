pub mod code_pages;
pub mod desk;
pub mod device_lock;
pub mod files;
mod filling;
mod host;
pub mod intake;
pub mod keeper;
pub mod marks;
pub mod pictures;
mod sharing;
#[cfg(test)]
mod tests;
pub mod tries;

use ardia_ui::authenticator::AuthenticatorProblem;

pub fn told(error: ardia_otp::Error) -> AuthenticatorProblem {
    use ardia_otp::Error;
    match error {
        Error::Authentication => AuthenticatorProblem::WrongPassword,
        Error::WeakPassword => AuthenticatorProblem::WeakPassword,
        Error::Secret => AuthenticatorProblem::BadKey,
        Error::EncryptedExport => AuthenticatorProblem::Encrypted,
        Error::NothingToImport => AuthenticatorProblem::NothingFound,
        Error::TooLarge => AuthenticatorProblem::TooMany,
        Error::Format => AuthenticatorProblem::CouldNotRead,
        Error::Random => AuthenticatorProblem::Stopped,
        Error::CounterBased
        | Error::Algorithm
        | Error::Digits
        | Error::Period
        | Error::NewerVersion => AuthenticatorProblem::Unsupported(why_not(error)),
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
