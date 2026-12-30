use std::io::Read as _;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ardia_authenticator::intake::Taken;
use ardia_fs::durable::{self, Options};
use ardia_otp::Cost;
use ardia_otp::formats::LARGEST_FILE;
use ardia_otp::vault::Added;
use ardia_ui::authenticator::{
    AuthenticatorAnswer as Answer, AuthenticatorCall as Call, AuthenticatorProblem as Problem,
    Secret,
};
use parking_lot::Mutex;
use zeroize::Zeroizing;

use crate::authenticator::code_pages::CodePages;
use crate::authenticator::keeper::Keeper;
use crate::authenticator::pictures;

type Outcome = Result<Answer, Problem>;

const MOST_LINKS: usize = 32;

pub struct Desk {
    vault: ardia_authenticator::Desk,
    pub(super) pages: CodePages,
    pub(super) started: AtomicBool,
    pub(super) timing: AtomicBool,
    copies: AtomicU64,
    links: Mutex<Vec<Secret>>,
}

impl Deref for Desk {
    type Target = ardia_authenticator::Desk;

    fn deref(&self) -> &ardia_authenticator::Desk {
        &self.vault
    }
}

fn answer(taken: Taken) -> Answer {
    match taken {
        Taken::Read(preview) => Answer::Preview(preview),
        Taken::BackupLocked => Answer::BackupLocked,
    }
}

fn read_file(path: &Path) -> Result<Zeroizing<Vec<u8>>, Problem> {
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

pub fn save_export(path: PathBuf, bytes: &[u8]) -> Outcome {
    match durable::replace_durably(&path, bytes, Options::PLAIN.private()) {
        Ok(_) => Ok(Answer::Saved(path)),
        Err(problem) => {
            log::warn!(
                "[authenticator] couldn't save an export: {}",
                problem.kind()
            );
            Err(Problem::CouldNotSave)
        }
    }
}

impl Desk {
    pub fn new(keeper: Keeper, cost: Cost) -> Desk {
        Desk {
            vault: ardia_authenticator::Desk::new(keeper, cost),
            pages: CodePages::default(),
            started: AtomicBool::new(false),
            timing: AtomicBool::new(false),
            copies: AtomicU64::new(0),
            links: Mutex::default(),
        }
    }

    pub fn note_copy(&self) -> u64 {
        self.copies.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn is_latest_copy(&self, copy: u64) -> bool {
        self.copies.load(Ordering::Relaxed) == copy
    }

    pub fn hold_link(&self, link: Secret) {
        let mut links = self.links.lock();
        if links.len() < MOST_LINKS {
            links.push(link);
        }
    }

    pub fn take_links(&self) -> Option<Secret> {
        let links = std::mem::take(&mut *self.links.lock());
        let joined = links.iter().map(Secret::expose).collect::<Vec<_>>();
        (!joined.is_empty()).then(|| Secret::new(joined.join("\n")))
    }

    pub fn take_file(&self, path: &Path) -> Outcome {
        let bytes = read_file(path)?;
        let path = path.to_owned();
        if !pictures::is_picture(&bytes) {
            return self.vault.take_file(&bytes, path).map(answer);
        }
        let links = pictures::setup_links_in(&bytes).ok_or(Problem::CouldNotRead)?;
        self.vault
            .take(|intake, known| intake.take_picture(&links, path, known))
            .map(answer)
    }

    pub fn take_page(
        &self,
        links: &[String],
        picture: Option<&[u8]>,
        origin: Option<&str>,
    ) -> Outcome {
        let seen;
        let links = match links.is_empty() {
            true => {
                let drawn = picture.and_then(pictures::setup_links_in);
                seen = drawn.ok_or(Problem::NoCodeOnPage)?;
                &seen
            }
            false => links,
        };
        self.vault.take_page(links, origin).map(answer)
    }

    fn pictures(&self, password: &Secret) -> Outcome {
        let written = self.vault.google_links(password)?;
        let drawn: Option<Vec<_>> = written
            .links
            .iter()
            .map(|link| pictures::draw(link))
            .collect();
        Ok(Answer::Pictures {
            pictures: drawn.ok_or(Problem::Stopped)?,
            skipped: written.skipped,
        })
    }

    fn import(&self, chosen: &[usize], trash_file: bool, now: i64) -> Outcome {
        let added = self.vault.import(chosen, now)?;
        let trashed = added
            .file
            .filter(|_| trash_file)
            .is_none_or(|file| crate::native_ui::move_to_trash(&file.to_string_lossy()).moved());
        Ok(Answer::Added {
            ids: added.ids,
            already: added.already,
            file_left: !trashed,
        })
    }

    pub fn run(&self, call: Call, now: i64) -> Outcome {
        self.keeper.load();
        let keeper = &self.keeper;
        let done = |()| Answer::Done;
        let added = |added: Added| Answer::Added {
            ids: added.ids,
            already: added.already,
            file_left: false,
        };
        let key = |key: Zeroizing<String>| Answer::RecoveryKey(Secret::new(key.as_str()));
        match call {
            Call::Create { password } => keeper.create(password.expose(), now).map(key),
            Call::Unlock { password } => keeper.unlock(password.expose()).map(done),
            Call::UnlockWithDevice => {
                let unlocked = keeper.unlock_with_device().map(done);
                if unlocked.is_err() {
                    keeper.check_device();
                }
                unlocked
            }
            Call::Recover { key, password } => keeper
                .recover(key.expose(), password.expose(), now)
                .map(done),
            Call::ChangePassword { current, password } => keeper
                .change_password(current.expose(), password.expose(), now)
                .map(done),
            Call::NewRecoveryKey { password } => {
                keeper.new_recovery_key(password.expose(), now).map(key)
            }
            Call::UseDevice(on) => keeper.use_device(on).map(done),
            Call::LockAfter(after) => keeper.set_lock_after(after).map(done),
            Call::Offers(on) => keeper.set_offers(on).map(done),
            Call::Add(new) => self.vault.add(&new, now).map(added),
            Call::Edit {
                id,
                issuer,
                name,
                sites,
            } => self
                .vault
                .rename(&id, (&issuer, &name), &sites, now)
                .map(done),
            Call::Remove(id) => keeper.remove(&id).map(done),
            Call::ReadText(text) => self.vault.take_text(text.expose()).map(answer),
            Call::OpenBackup { password } => self
                .vault
                .open_backup(password.expose())
                .map(Answer::Preview),
            Call::Import { chosen, trash_file } => self.import(&chosen, trash_file, now),
            Call::Pictures { password } => self.pictures(&password),
            Call::Combine { password } => keeper.combine(password.expose(), now).map(added),
            Call::LeaveOtherOut => keeper.leave_other_out().map(done),
            Call::Erase { password } => keeper.erase(password.expose()).map(done),
            Call::StartOver => keeper.start_over().map(done),
            Call::ReadFile
            | Call::ReadPage(_)
            | Call::Fill { .. }
            | Call::SaveRecoveryKey(_)
            | Call::Export { .. } => Err(Problem::Stopped),
        }
    }
}
