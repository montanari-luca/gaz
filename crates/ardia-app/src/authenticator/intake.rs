use std::path::PathBuf;

use ardia_otp::formats::{LARGEST_FILE, Source};
use ardia_otp::{Account, Draft, Imported, Skipped, backup, formats, google};
use ardia_ui::authenticator::{AuthenticatorProblem as Problem, Found, Preview};
use zeroize::Zeroizing;

use crate::authenticator::{pictures, told, why_not};

#[derive(Default)]
pub struct Intake {
    google: Zeroizing<String>,
    drafts: Vec<Draft>,
    locked_backup: Option<(Vec<u8>, PathBuf)>,
    file: Option<PathBuf>,
}

pub enum Taken {
    Read(Preview),
    BackupLocked,
}

fn source_name(source: Option<Source>) -> &'static str {
    match source {
        Some(Source::GoogleAuthenticator) => "Google Authenticator",
        Some(Source::ApplePasswords) => "Apple Passwords",
        Some(Source::Aegis) => "Aegis",
        Some(Source::TwoFas) => "2FAS",
        Some(Source::Bitwarden) => "Bitwarden",
        Some(Source::Backup) => "Gaz backup",
        Some(Source::Spreadsheet) => "Spreadsheet",
        Some(Source::SetupLinks) | None => "Setup links",
    }
}

pub fn left_out(skipped: Vec<Skipped>) -> Vec<(String, &'static str)> {
    skipped
        .into_iter()
        .map(|skipped| {
            let title = match skipped.title.is_empty() {
                true => "Unnamed account".to_owned(),
                false => skipped.title,
            };
            (title, why_not(skipped.reason))
        })
        .collect()
}

pub fn read_file(path: &std::path::Path) -> Result<Zeroizing<Vec<u8>>, Problem> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).map_err(|_| Problem::CouldNotRead)?;
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(LARGEST_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Problem::CouldNotRead)?;
    match bytes.len() > LARGEST_FILE {
        true => Err(Problem::TooMany),
        false => Ok(bytes),
    }
}

impl Intake {
    pub fn take_text(&mut self, text: &str, known: &[Account]) -> Result<Taken, Problem> {
        let mut parts = Zeroizing::new(String::new());
        for line in text.lines().filter(|line| google::is_export_link(line)) {
            parts.push_str(line.trim());
            parts.push('\n');
        }
        if parts.is_empty() {
            let read = formats::read(text.as_bytes()).map_err(told)?;
            return Ok(Taken::Read(self.keep(read, known)));
        }
        let joined = Zeroizing::new(format!("{}{}", *self.google, *parts));
        let read = formats::read(joined.as_bytes()).or_else(|_| {
            let alone = formats::read(parts.as_bytes()).map_err(told);
            self.google = Zeroizing::new(String::new());
            alone
        })?;
        self.google = match read.parts_missing {
            0 => Zeroizing::new(String::new()),
            _ if self.google.is_empty() => parts,
            _ => joined,
        };
        Ok(Taken::Read(self.keep(read, known)))
    }

    pub fn take_file(
        &mut self,
        bytes: Zeroizing<Vec<u8>>,
        path: PathBuf,
        known: &[Account],
    ) -> Result<Taken, Problem> {
        if backup::looks_like_backup(&bytes) {
            self.locked_backup = Some((bytes.to_vec(), path));
            return Ok(Taken::BackupLocked);
        }
        if pictures::is_picture(&bytes) {
            let taken = self.take_picture(&bytes, known)?;
            return Ok(match taken {
                Taken::Read(preview) => Taken::Read(self.keep_file(preview, path)),
                Taken::BackupLocked => Taken::BackupLocked,
            });
        }
        let read = formats::read(&bytes).map_err(told)?;
        let preview = self.keep(read, known);
        Ok(Taken::Read(self.keep_file(preview, path)))
    }

    pub fn take_picture(&mut self, bytes: &[u8], known: &[Account]) -> Result<Taken, Problem> {
        let links = pictures::setup_links_in(bytes).ok_or(Problem::CouldNotRead)?;
        if links.is_empty() {
            return Err(Problem::NothingFound);
        }
        self.take_text(&Zeroizing::new(links.join("\n")), known)
    }

    pub fn open_backup(&mut self, password: &str, known: &[Account]) -> Result<Preview, Problem> {
        let (bytes, _) = self.locked_backup.as_ref().ok_or(Problem::Stopped)?;
        let read = backup::read(bytes, password).map_err(told)?;
        self.locked_backup = None;
        Ok(self.keep(read, known))
    }

    fn keep(&mut self, read: Imported, known: &[Account]) -> Preview {
        let found = read
            .drafts
            .iter()
            .enumerate()
            .map(|(at, draft)| Found {
                title: match draft.issuer.is_empty() {
                    true if draft.name.is_empty() => "Unnamed account".to_owned(),
                    true => draft.name.clone(),
                    false => draft.issuer.clone(),
                },
                name: draft.name.clone(),
                already: known
                    .iter()
                    .any(|account| account.generator == draft.generator)
                    || read.drafts[..at]
                        .iter()
                        .any(|earlier| earlier.generator == draft.generator),
            })
            .collect();
        self.drafts = read.drafts;
        self.file = None;
        Preview {
            source: source_name(read.source),
            found,
            skipped: left_out(read.skipped),
            parts_missing: read.parts_missing,
            readable_file: None,
        }
    }

    fn keep_file(&mut self, preview: Preview, path: PathBuf) -> Preview {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        self.file = Some(path);
        Preview {
            readable_file: name,
            ..preview
        }
    }

    pub fn shown_on(&mut self, site: Option<String>) {
        if let ([only], Some(site)) = (self.drafts.as_mut_slice(), site)
            && !only.sites.contains(&site)
        {
            only.sites.push(site);
        }
    }

    pub fn chosen(&self, chosen: &[usize]) -> Vec<Draft> {
        chosen
            .iter()
            .filter_map(|at| self.drafts.get(*at).cloned())
            .collect()
    }

    pub fn finish(&mut self) -> Option<PathBuf> {
        std::mem::take(self).file
    }

    pub fn clear(&mut self) {
        *self = Intake::default();
    }
}
