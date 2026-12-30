use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ardia_fs::durable::{self, Options};
use ardia_otp::account::clean_text;
use ardia_otp::{Account, Cost, Draft, Generator, backup, export, google, sites, uri};
use ardia_ui::authenticator::{
    AuthenticatorAnswer as Answer, AuthenticatorCall as Call, AuthenticatorProblem as Problem,
    AuthenticatorView, Entry, ExportKind, NewAccount, Phase, Secret, ShownCode,
};
use parking_lot::Mutex;
use zeroize::Zeroizing;

use crate::authenticator::code_pages::CodePages;
use crate::authenticator::intake::{self, Intake, Taken};
use crate::authenticator::keeper::Keeper;
use crate::authenticator::{pictures, told};

type Outcome = Result<Answer, Problem>;

pub struct Desk {
    pub keeper: Keeper,
    pub(super) pages: CodePages,
    cost: Cost,
    intake: Mutex<Intake>,
    view: Mutex<Arc<AuthenticatorView>>,
    pub(super) started: AtomicBool,
    pub(super) timing: AtomicBool,
    copies: AtomicU64,
}

fn entry_of(account: &Account) -> Entry {
    Entry {
        id: account.id.clone(),
        title: account.title().to_owned(),
        issuer: account.issuer.clone(),
        name: account.name.clone(),
        sites: account.sites.clone(),
    }
}

fn site_in(text: &str) -> Result<Option<String>, Problem> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    sites::site_of_address(text)
        .map(Some)
        .ok_or(Problem::BadSite)
}

fn draft_of(new: &NewAccount) -> Result<Draft, Problem> {
    let key = new.key.expose().trim();
    let mut draft = match uri::is_setup_link(key) {
        true => uri::parse(key).map_err(told)?,
        false => Draft::new("", "", Generator::from_key(key).map_err(told)?),
    };
    for (typed, into) in [
        (&new.issuer, &mut draft.issuer),
        (&new.name, &mut draft.name),
    ] {
        let typed = clean_text(typed);
        if !typed.is_empty() {
            *into = typed;
        }
    }
    draft.sites.extend(site_in(&new.site)?);
    Ok(draft)
}

fn answer(taken: Taken) -> Answer {
    match taken {
        Taken::Read(preview) => Answer::Preview(preview),
        Taken::BackupLocked => Answer::BackupLocked,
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
            keeper,
            pages: CodePages::default(),
            cost,
            intake: Mutex::default(),
            view: Mutex::default(),
            started: AtomicBool::new(false),
            timing: AtomicBool::new(false),
            copies: AtomicU64::new(0),
        }
    }

    pub fn remember_site(&self, id: &str, origin: &str, now: i64) -> Result<(), Problem> {
        self.keeper.edit(id, now, |account| {
            sites::remember(account, origin);
        })
    }

    pub fn view(&self) -> Arc<AuthenticatorView> {
        self.view.lock().clone()
    }

    pub fn refresh_view(&self) -> bool {
        let shown = self.keeper.shown();
        if shown.phase != Phase::Open {
            self.intake.lock().clear();
        }
        let next = AuthenticatorView {
            phase: shown.phase,
            device: shown.device,
            entries: Arc::new(shown.accounts.iter().map(entry_of).collect()),
            unreadable: shown.unreadable,
            lock_after: shown.lock_after,
            offers: shown.offers,
            other: shown.other,
        };
        let mut view = self.view.lock();
        if **view == next {
            return false;
        }
        *view = Arc::new(next);
        true
    }

    pub fn code(&self, id: &str, unix_seconds: u64) -> Option<ShownCode> {
        let code = self.keeper.code(id, unix_seconds)?;
        Some(ShownCode {
            text: Secret::new(code.text.as_str()),
            remaining: code.remaining,
            period: code.period,
        })
    }

    pub fn note_copy(&self) -> u64 {
        self.copies.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn is_latest_copy(&self, copy: u64) -> bool {
        self.copies.load(Ordering::Relaxed) == copy
    }

    fn take(
        &self,
        read: impl FnOnce(&mut Intake, &[Account]) -> Result<Answer, Problem>,
    ) -> Outcome {
        let known = self.keeper.accounts()?;
        self.keeper.touch();
        let mut intake = self.intake.lock();
        let taken = read(&mut intake, &known);
        if self.keeper.accounts().is_err() {
            intake.clear();
            return Err(Problem::Locked);
        }
        taken
    }

    pub fn take_file(&self, path: &Path) -> Outcome {
        let bytes = intake::read_file(path)?;
        self.take(|intake, known| intake.take_file(bytes, path.to_owned(), known).map(answer))
    }

    pub fn take_page(
        &self,
        links: &[String],
        picture: Option<&[u8]>,
        origin: Option<&str>,
    ) -> Outcome {
        let site = origin.and_then(sites::site_of_origin);
        self.take(|intake, known| {
            let taken = match links.is_empty() {
                true => intake.take_picture(picture.ok_or(Problem::NoCodeOnPage)?, known),
                false => intake.take_text(&links.join("\n"), known),
            };
            let taken = taken.map_err(|problem| match problem {
                Problem::NothingFound | Problem::CouldNotRead => Problem::NoCodeOnPage,
                other => other,
            })?;
            intake.shown_on(site);
            Ok(answer(taken))
        })
    }

    pub fn export(
        &self,
        kind: ExportKind,
        password: &Secret,
        backup_password: &Secret,
        now: i64,
    ) -> Result<Zeroizing<Vec<u8>>, Problem> {
        let accounts = self.keeper.accounts_after_password(password.expose())?;
        if accounts.is_empty() {
            return Err(Problem::NothingToExport);
        }
        Ok(match kind {
            ExportKind::Backup => Zeroizing::new(
                backup::write(&accounts, backup_password.expose(), self.cost, now).map_err(told)?,
            ),
            ExportKind::ApplePasswords => {
                Zeroizing::new(export::apple_csv(&accounts).as_bytes().to_vec())
            }
            ExportKind::SetupLinks => {
                Zeroizing::new(export::setup_links(&accounts).as_bytes().to_vec())
            }
        })
    }

    fn pictures(&self, password: &Secret) -> Outcome {
        let accounts = self.keeper.accounts_after_password(password.expose())?;
        if accounts.is_empty() {
            return Err(Problem::NothingToExport);
        }
        let written = google::write(&accounts).map_err(told)?;
        let drawn: Option<Vec<_>> = written
            .links
            .iter()
            .map(|link| pictures::draw(link))
            .collect();
        Ok(Answer::Pictures {
            pictures: drawn.ok_or(Problem::Stopped)?,
            skipped: intake::left_out(written.skipped),
        })
    }

    fn import(&self, chosen: &[usize], trash_file: bool, now: i64) -> Outcome {
        let drafts = self.intake.lock().chosen(chosen);
        let added = self.keeper.add(drafts, now)?;
        let file = self.intake.lock().finish().filter(|_| trash_file);
        let trashed = file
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
            Call::Add(new) => keeper
                .add(vec![draft_of(&new)?], now)
                .map(|added| Answer::Added {
                    ids: added.ids,
                    already: added.already,
                    file_left: false,
                }),
            Call::Edit {
                id,
                issuer,
                name,
                sites,
            } => {
                let mut kept = Vec::new();
                for site in &sites {
                    kept.extend(site_in(site)?);
                }
                kept.dedup();
                keeper
                    .edit(&id, now, |account| {
                        account.issuer = clean_text(&issuer);
                        account.name = clean_text(&name);
                        account.sites = kept;
                    })
                    .map(done)
            }
            Call::Remove(id) => keeper.remove(&id).map(done),
            Call::ReadText(text) => {
                self.take(|intake, known| intake.take_text(text.expose(), known).map(answer))
            }
            Call::OpenBackup { password } => self.take(|intake, known| {
                intake
                    .open_backup(password.expose(), known)
                    .map(Answer::Preview)
            }),
            Call::Import { chosen, trash_file } => self.import(&chosen, trash_file, now),
            Call::Pictures { password } => self.pictures(&password),
            Call::Combine { password } => {
                keeper
                    .combine(password.expose(), now)
                    .map(|added| Answer::Added {
                        ids: added.ids,
                        already: added.already,
                        file_left: false,
                    })
            }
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
