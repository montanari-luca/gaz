use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ardia_sync_core::SyncKeys;
use parking_lot::Mutex;

use super::ledger::{Ledger, Recent, SENDING_KEPT_MS, Sending, Taking, new_key, text_id};
use super::shelf::{SealedTexts, Shelf, Staged, is_the_file, open_part, problem_of};
use super::{Contents, DropFile, DropProblem, KEPT_MS, Parcel, Stage};
use crate::relay::Problem;

const FIRST_PAUSE_MS: i64 = 10_000;
const LONGEST_PAUSE_MS: i64 = 15 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneKind {
    Sending,
    Taking,
}

#[derive(Clone, Copy, Debug)]
struct Pause {
    from: i64,
    until: i64,
}

#[derive(Clone, Copy, Debug, Default)]
struct Moving {
    done: u64,
    waits: Option<DropProblem>,
    tries: u32,
    pause: Option<Pause>,
}

#[derive(Default)]
pub struct Moves(Mutex<HashMap<String, Moving>>);

impl Moves {
    pub fn clear(&self) {
        self.0.lock().clear();
    }

    fn may_try(&self, id: &str, now: i64) -> bool {
        let moving = self.0.lock();
        let pause = moving.get(id).and_then(|moving| moving.pause);
        pause.is_none_or(|pause| !(pause.from..pause.until).contains(&now))
    }

    fn wait(&self, id: &str, problem: DropProblem, now: i64) {
        let mut all = self.0.lock();
        let moving = all.entry(id.to_owned()).or_default();
        moving.waits = Some(problem);
        let pause = FIRST_PAUSE_MS.saturating_mul(1 << moving.tries.min(10));
        moving.pause = Some(Pause {
            from: now,
            until: now.saturating_add(pause.min(LONGEST_PAUSE_MS)),
        });
        moving.tries += 1;
    }

    pub fn progress(&self, id: &str, done: u64) {
        let mut all = self.0.lock();
        let moving = all.entry(id.to_owned()).or_default();
        if done > moving.done {
            moving.tries = 0;
        }
        moving.done = done;
        moving.waits = None;
    }

    pub fn ended(&self, id: &str) {
        self.0.lock().remove(id);
    }

    pub fn try_again_now(&self) {
        for moving in self.0.lock().values_mut() {
            moving.pause = None;
        }
    }
}

pub fn dress(items: &mut Vec<Parcel>, moves: &Moves, texts: Option<&SealedTexts<'_>>) {
    let moves = moves.0.lock();
    items.retain_mut(|parcel| {
        if let Stage::Moving { done, waits, .. } = &mut parcel.stage
            && let Some(moving) = moves.get(&parcel.id)
        {
            (*done, *waits) = (moving.done, moving.waits);
        }
        let Contents::Text(shown) = &mut parcel.what else {
            return true;
        };
        let text = texts.and_then(|texts| texts.shown(text_id(&parcel.id)));
        text.map(|text| *shown = text).is_some()
    });
}

pub trait Sea {
    fn place(&self) -> String;
    fn put(&self, blob: &str, part: u64, sealed: Vec<u8>) -> Result<(), Problem>;
    fn get(&self, blob: &str, part: u64) -> Result<Option<Vec<u8>>, Problem>;
    fn delete(&self, blob: &str) -> Result<(), Problem>;
}

pub enum Way<'a> {
    Relay(&'a dyn Sea),
    Folder,
}

pub trait Desk {
    fn now(&self) -> i64;
    fn stopped(&self) -> bool;
    fn ledger(&self) -> Option<Ledger>;
    fn edit(&self, change: &mut dyn FnMut(&mut Ledger) -> bool) -> bool;
    fn download_folder(&self) -> Option<PathBuf>;
    fn list(&self, id: &str, file: &DropFile, path: &Path);
    fn progress(&self, id: &str, done: u64);
    fn arrived(&self, recent: &Recent);
    fn sent(&self, file: &DropFile, to: &[String], problem: Option<DropProblem>);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Done,
    Later(DropProblem),
}

pub struct Lane<'a> {
    pub desk: &'a dyn Desk,
    pub shelf: &'a Shelf,
    pub keys: &'a SyncKeys,
    pub way: Way<'a>,
}

enum Trouble {
    ForNow(DropProblem),
    ForGood(DropProblem),
}

fn trouble(problem: Problem) -> Trouble {
    match problem {
        Problem::Full => Trouble::ForGood(DropProblem::Full),
        Problem::TooLarge | Problem::Invalid => Trouble::ForGood(DropProblem::Refused),
        Problem::DayLimit => Trouble::ForNow(DropProblem::DayLimit),
        Problem::Unavailable
        | Problem::Busy
        | Problem::Denied
        | Problem::Gone
        | Problem::Taken
        | Problem::Deleted
        | Problem::Missing => Trouble::ForNow(DropProblem::Unreachable),
    }
}

impl Lane<'_> {
    pub fn run(&self, kind: LaneKind, moves: &Moves, after: &dyn Fn(Pace)) {
        let Some(ledger) = self.desk.ledger() else {
            return;
        };
        let carry = |id: &str, work: &dyn Fn() -> Pace| {
            if self.desk.stopped() || !moves.may_try(id, self.desk.now()) {
                return;
            }
            let pace = work();
            match pace {
                Pace::Done => moves.ended(id),
                Pace::Later(_) if self.desk.stopped() => {}
                Pace::Later(problem) => moves.wait(id, problem, self.desk.now()),
            }
            after(pace);
        };
        match kind {
            LaneKind::Sending => {
                let jobs = ledger.sending.iter();
                for (blob, job) in jobs.filter(|(_, job)| job.problem.is_none()) {
                    carry(blob, &|| self.send(blob, job));
                }
                self.delete_unneeded();
            }
            LaneKind::Taking => {
                for (key, taking) in &ledger.taking {
                    carry(key, &|| self.take(key, taking));
                }
            }
        }
    }

    fn unsent(&self, blob: &str) -> Pace {
        let is_over = |ledger: Ledger| !ledger.sending.contains_key(blob);
        if !self.desk.ledger().is_some_and(is_over) {
            return Pace::Later(DropProblem::NotNow);
        }
        self.shelf.drop_staged(blob);
        Pace::Done
    }

    fn fail(&self, blob: &str, job: &Sending, problem: DropProblem) -> Pace {
        let is_saved = self
            .desk
            .edit(&mut |ledger| ledger.failed_to_send(blob, problem));
        if !is_saved {
            return self.unsent(blob);
        }
        self.shelf.drop_staged(blob);
        self.desk.sent(&job.file.0, &job.to, Some(problem));
        Pace::Done
    }

    #[must_use]
    pub fn send(&self, blob: &str, job: &Sending) -> Pace {
        if self.desk.now().saturating_sub(job.at) >= SENDING_KEPT_MS {
            return self.fail(blob, job, DropProblem::GivenUp);
        }
        let Way::Relay(sea) = &self.way else {
            return self.fail(blob, job, DropProblem::NeedsRelay);
        };
        if sea.place() != job.on {
            return self.fail(blob, job, DropProblem::SetUpAnew);
        }
        for part in 0..job.file.0.parts() {
            if self.desk.stopped() {
                return Pace::Later(DropProblem::NotNow);
            }
            let is_wanted = |ledger: Ledger| ledger.sending.contains_key(blob);
            if !self.desk.ledger().is_some_and(is_wanted) {
                return self.unsent(blob);
            }
            self.desk.progress(blob, part);
            let sealed = match self.shelf.staged_part(blob, part) {
                Ok(Staged::Here(sealed)) => sealed,
                Ok(Staged::Sent) => continue,
                Err(_) => return self.fail(blob, job, DropProblem::Unreadable),
            };
            if let Err(problem) = sea.put(blob, part, sealed) {
                return match trouble(problem) {
                    Trouble::ForNow(problem) => Pace::Later(problem),
                    Trouble::ForGood(problem) => self.fail(blob, job, problem),
                };
            }
            if let Err(error) = self.shelf.was_sent(blob, part) {
                log::debug!("[sync] a sent part stays marked unsent: {:?}", error.kind());
            }
        }
        if !self
            .desk
            .edit(&mut |ledger| ledger.sent(blob, &mut new_key))
        {
            return self.unsent(blob);
        }
        self.shelf.drop_staged(blob);
        self.desk.sent(&job.file.0, &job.to, None);
        Pace::Done
    }

    pub fn delete_unneeded(&self) {
        let ledger = self.desk.ledger().unwrap_or_default();
        for blob in ledger.unneeded_blobs() {
            if self.desk.stopped() {
                return;
            }
            if let Way::Relay(sea) = &self.way
                && sea.delete(&blob).is_err()
            {
                return;
            }
            self.desk.edit(&mut |ledger| {
                let is_unneeded = ledger.blobs.get(&blob).is_some_and(|blob| blob.unneeded);
                is_unneeded && ledger.blobs.shift_remove(&blob).is_some()
            });
        }
    }

    fn end(&self, key: &str, end: Result<&Path, DropProblem>) -> Pace {
        let path = end.map(Path::to_string_lossy);
        let end = path.as_deref().map_err(|problem| *problem);
        let mut recent = None;
        let now = self.desk.now();
        let is_saved = self.desk.edit(&mut |ledger| {
            recent = ledger.took(key, end, now);
            recent.is_some()
        });
        if !is_saved {
            return Pace::Later(DropProblem::NotNow);
        }
        let _ = self.shelf.drop_partial(text_id(key));
        if let Some(recent) = recent {
            self.desk.arrived(&recent);
        }
        Pace::Done
    }

    fn landed(&self, key: &str, file: &DropFile, path: &Path) -> Pace {
        self.desk.list(text_id(key), file, path);
        self.end(key, Ok(path))
    }

    fn start_over(&self, key: &str) -> Result<(), DropProblem> {
        let is_saved = self.desk.edit(&mut |ledger| ledger.saving(key, None));
        if !is_saved {
            return Err(DropProblem::NotNow);
        }
        self.shelf
            .drop_partial(text_id(key))
            .map_err(|_| DropProblem::NoFolder)
    }

    fn download(&self, key: &str, file: &DropFile, sea: &dyn Sea) -> Result<(), Trouble> {
        let id = text_id(key);
        let no_room =
            |error: std::io::Error| Trouble::ForNow(problem_of(&error, DropProblem::NoFolder));
        let here = self.shelf.parts_here(id, file).map_err(no_room)?;
        for part in here..file.parts() {
            if self.desk.stopped() {
                return Err(Trouble::ForNow(DropProblem::NotNow));
            }
            self.desk.progress(key, part);
            let sealed = sea
                .get(&file.blob, part)
                .map_err(|problem| match trouble(problem) {
                    Trouble::ForGood(_) => Trouble::ForNow(DropProblem::Unreachable),
                    later @ Trouble::ForNow(_) => later,
                })?
                .ok_or(Trouble::ForGood(DropProblem::Lost))?;
            let bytes = open_part(self.keys, file, part, &sealed)
                .ok_or(Trouble::ForGood(DropProblem::Damaged))?;
            self.shelf.add_part(id, part, &bytes).map_err(no_room)?;
        }
        Ok(())
    }

    #[must_use]
    pub fn take(&self, key: &str, taking: &Taking) -> Pace {
        let (id, file) = (text_id(key), &taking.file.0);
        if let Some(path) = taking.saving.as_deref().map(Path::new)
            && (!self.shelf.has_partial(id) || is_the_file(path, file))
        {
            return self.landed(key, file, path);
        }
        if self.desk.now().saturating_sub(taking.at) >= KEPT_MS {
            return self.end(key, Err(DropProblem::Expired));
        }
        let Way::Relay(sea) = &self.way else {
            return Pace::Later(DropProblem::NeedsRelay);
        };
        let mut is_second_try = false;
        loop {
            match self.download(key, file, *sea) {
                Ok(()) => {}
                Err(Trouble::ForNow(problem)) => return Pace::Later(problem),
                Err(Trouble::ForGood(problem)) => return self.end(key, Err(problem)),
            }
            match self.shelf.is_whole(id, file) {
                Ok(true) => break,
                Ok(false) if is_second_try => return self.end(key, Err(DropProblem::Damaged)),
                Ok(false) => {}
                Err(error) => return Pace::Later(problem_of(&error, DropProblem::NoFolder)),
            }
            if let Err(problem) = self.start_over(key) {
                return Pace::Later(problem);
            }
            is_second_try = true;
        }
        let Some(folder) = self.desk.download_folder() else {
            return Pace::Later(DropProblem::NotNow);
        };
        let placed = self.shelf.place(id, file, &folder, |place| {
            let place = place.to_string_lossy();
            self.desk
                .edit(&mut |ledger| ledger.saving(key, Some(&place)))
        });
        match placed {
            Ok(Some(path)) => self.landed(key, file, &path),
            Ok(None) => Pace::Later(DropProblem::NotNow),
            Err(error) => Pace::Later(problem_of(&error, DropProblem::NoFolder)),
        }
    }
}
