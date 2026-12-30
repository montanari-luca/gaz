#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Format,
    Authentication,
    Random,
    Secret,
    CounterBased,
    Algorithm,
    Digits,
    Period,
    TooLarge,
    EncryptedExport,
    NothingToImport,
    NewerVersion,
    WeakPassword,
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Error::Format => "format",
            Error::Authentication => "authentication",
            Error::Random => "random",
            Error::Secret => "secret",
            Error::CounterBased => "counterBased",
            Error::Algorithm => "algorithm",
            Error::Digits => "digits",
            Error::Period => "period",
            Error::TooLarge => "tooLarge",
            Error::EncryptedExport => "encryptedExport",
            Error::NothingToImport => "nothingToImport",
            Error::NewerVersion => "newerVersion",
            Error::WeakPassword => "weakPassword",
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(self.code())
    }
}

impl std::error::Error for Error {}

impl From<ardia_crypto::CryptoError> for Error {
    fn from(error: ardia_crypto::CryptoError) -> Error {
        match error {
            ardia_crypto::CryptoError::Authentication => Error::Authentication,
            ardia_crypto::CryptoError::Random => Error::Random,
            _ => Error::Format,
        }
    }
}
