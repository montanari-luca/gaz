use std::path::PathBuf;
use std::sync::Arc;

use ardia_otp::account::clean_text;
use ardia_otp::transfer::{self, Handed};
use ardia_otp::vault::Added;
use ardia_otp::{Account, Cost, Draft, Generator, backup, export, google, sites, uri};
use parking_lot::Mutex;
use zeroize::Zeroizing;

use crate::intake::{Intake, Taken, left_out};
use crate::keeper::Keeper;
use crate::model::{
    Entry, ExportKind, Imported, NewAccount, Phase, Preview, Problem, Secret, ShownCode, View,
};
use crate::told;

pub struct Desk {
    pub keeper: Keeper,
    cost: Cost,
    intake: Mutex<Intake>,
    view: Mutex<Arc<View>>,
}

pub struct SetupLinks {
    pub links: Vec<Zeroizing<String>>,
    pub skipped: Vec<(String, &'static str)>,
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

impl Desk {
    pub fn new(keeper: Keeper, cost: Cost) -> Desk {
        Desk {
            keeper,
            cost,
            intake: Mutex::default(),
            view: Mutex::default(),
        }
    }

    pub fn remember_site(&self, id: &str, origin: &str, now: i64) -> Result<(), Problem> {
        self.keeper.edit(id, now, |account| {
            sites::remember(account, origin);
        })
    }

    pub fn view(&self) -> Arc<View> {
        self.view.lock().clone()
    }

    pub fn refresh_view(&self) -> bool {
        let shown = self.keeper.shown();
        if shown.phase != Phase::Open {
            self.intake.lock().clear();
        }
        let next = View {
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

    pub fn take(
        &self,
        read: impl FnOnce(&mut Intake, &[Account]) -> Result<Taken, Problem>,
    ) -> Result<Taken, Problem> {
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

    pub fn take_text(&self, text: &str) -> Result<Taken, Problem> {
        self.take(|intake, known| intake.take_text(text, known))
    }

    pub fn take_file(&self, bytes: &[u8], path: PathBuf) -> Result<Taken, Problem> {
        self.take(|intake, known| intake.take_file(bytes, path, known))
    }

    pub fn take_page(&self, links: &[String], origin: Option<&str>) -> Result<Taken, Problem> {
        let site = origin.and_then(sites::site_of_origin);
        self.take(|intake, known| {
            let taken = intake
                .take_links(links, known)
                .map_err(|problem| match problem {
                    Problem::NothingFound | Problem::CouldNotRead => Problem::NoCodeOnPage,
                    other => other,
                })?;
            intake.shown_on(site);
            Ok(taken)
        })
    }

    pub fn open_backup(&self, password: &str) -> Result<Preview, Problem> {
        let taken = self.take(|intake, known| intake.open_backup(password, known).map(Taken::Read));
        match taken? {
            Taken::Read(preview) => Ok(preview),
            Taken::BackupLocked => Err(Problem::Stopped),
        }
    }

    pub fn import(&self, chosen: &[usize], now: i64) -> Result<Imported, Problem> {
        let drafts = self.intake.lock().chosen(chosen);
        let Added { ids, already } = self.keeper.add(drafts, now)?;
        let file = self.intake.lock().finish();
        Ok(Imported { ids, already, file })
    }

    pub fn add(&self, new: &NewAccount, now: i64) -> Result<Added, Problem> {
        self.keeper.add(vec![draft_of(new)?], now)
    }

    pub fn rename(
        &self,
        id: &str,
        (issuer, name): (&str, &str),
        typed_sites: &[String],
        now: i64,
    ) -> Result<(), Problem> {
        let mut kept = Vec::new();
        for site in typed_sites {
            kept.extend(site_in(site)?);
        }
        kept.dedup();
        self.keeper.edit(id, now, |account| {
            account.issuer = clean_text(issuer);
            account.name = clean_text(name);
            account.sites = kept;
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

    pub fn hand_over(&self, password: &Secret) -> Result<Vec<Handed>, Problem> {
        let accounts = self.keeper.accounts_after_password(password.expose())?;
        if accounts.is_empty() {
            return Err(Problem::NothingToExport);
        }
        Ok(transfer::write(&accounts))
    }

    pub fn google_links(&self, password: &Secret) -> Result<SetupLinks, Problem> {
        let accounts = self.keeper.accounts_after_password(password.expose())?;
        if accounts.is_empty() {
            return Err(Problem::NothingToExport);
        }
        let written = google::write(&accounts).map_err(told)?;
        Ok(SetupLinks {
            links: written.links,
            skipped: left_out(written.skipped),
        })
    }
}
