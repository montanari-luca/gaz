use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ardia_mobile_store::downloads::{DownloadRecord, DownloadState};
use ardia_mobile_store::{Store, now_ms};
use ardia_mobile_sync::companion::view::View;
use ardia_mobile_sync::engine::{
    CachedSnapshot, Carrier, CarryNotice, CarryWatcher, Enclosure, ParcelToSend, ReceivedFile,
};
use ardia_omnibox::safety::is_clean_id;
use ardia_sync_protocol::drops::carry::LaneKind;
use ardia_sync_protocol::drops::shelf::Shelf;
use ardia_sync_protocol::drops::{Contents, DropProblem, MAX_FILE_BYTES, Parcel, Stage};
use serde::Deserialize;

use super::SyncSession;
use crate::core::Inner;
use crate::delivery::{SharedEngine, profile_to_use};
use crate::error::{CoreError, CoreResult};
use crate::events::{CoreEvent, EventHub};
use crate::logging::{LogLevel, log};
use crate::worker::Lane;

const HANDED_OVER: &str = "Parcels";
const LETTER: &str = "parcel.json";
const CONTENT: &str = "content";
const LETTER_BYTES: u64 = 64 * 1024;
const HANDED_KEPT_MS: i64 = 7 * 86_400_000;
const HALF_MADE_KEPT_MS: i64 = 86_400_000;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ParcelStage {
    Moving {
        done: u64,
        parts: u64,
        waits: Option<DropProblem>,
    },
    Here,
    Failed {
        problem: DropProblem,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ParcelView {
    pub id: String,
    pub to: Vec<String>,
    pub from: Option<String>,
    pub at_ms: i64,
    pub text: Option<String>,
    pub file_name: Option<String>,
    pub file_bytes: u64,
    pub path: Option<String>,
    pub stage: ParcelStage,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProfileParcelViews {
    pub profile_sync_id: String,
    pub takers: Vec<String>,
    pub takes_files: bool,
    pub items: Vec<ParcelView>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct SharedParcels {
    pub sent: u32,
    pub waiting: u32,
    pub problems: Vec<DropProblem>,
}

impl From<Parcel> for ParcelView {
    fn from(parcel: Parcel) -> Self {
        let (text, file_name, file_bytes, path) = match parcel.what {
            Contents::Text(text) => (Some(text.to_string()), None, 0, None),
            Contents::File { name, size, path } => (None, Some(name), size, path),
        };
        Self {
            id: parcel.id,
            to: parcel.to,
            from: parcel.from,
            at_ms: parcel.at,
            text,
            file_name,
            file_bytes,
            path,
            stage: match parcel.stage {
                Stage::Moving { done, parts, waits } => ParcelStage::Moving { done, parts, waits },
                Stage::Here => ParcelStage::Here,
                Stage::Failed(problem) => ParcelStage::Failed { problem },
            },
        }
    }
}

struct Watcher {
    store: Arc<Store>,
    hub: Arc<EventHub>,
}

impl CarryWatcher for Watcher {
    fn list(&self, file: &ReceivedFile) {
        let bytes = i64::try_from(file.size).ok();
        let record = DownloadRecord {
            id: file.id.clone(),
            source_url: String::new(),
            file_name: file.name.clone(),
            mime_type: None,
            expected_bytes: bytes,
            received_bytes: bytes.unwrap_or_default(),
            state: DownloadState::Finished,
            failure: None,
            started_ms: file.at_ms,
            finished_ms: Some(file.at_ms),
        };
        let is_listed = self
            .store
            .put_download(&record)
            .and_then(|_| self.store.flush())
            .and_then(|()| self.store.database().persist());
        if is_listed.is_err() {
            log(LogLevel::Warn, "core.parcels.unlisted", None);
        }
    }

    fn moved(&self) {
        self.hub.send(CoreEvent::ParcelsChanged);
    }
}

pub(super) struct Parcels {
    carrier: Arc<Carrier>,
    engine: SharedEngine,
    handed_over: Option<PathBuf>,
    desk: Lane,
    sending: Lane,
    taking: Lane,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Letter {
    v: u32,
    is_text: bool,
    name: String,
    #[serde(default)]
    to: Option<Vec<String>>,
    #[serde(default)]
    space_id: Option<String>,
    created_ms: i64,
}

enum Handed {
    Later,
    GivenUp(DropProblem),
    NotOurs,
}

impl Handed {
    fn unread(error: &std::io::Error, folder: &Path) -> Self {
        match error.kind() {
            ErrorKind::NotFound => Self::GivenUp(DropProblem::Unreadable),
            _ if is_older_than(folder, HANDED_KEPT_MS) => Self::GivenUp(DropProblem::Waited),
            _ => Self::Later,
        }
    }
}

fn read_letter(folder: &Path) -> Result<Letter, Handed> {
    let unread = |error| Handed::unread(&error, folder);
    if !std::fs::symlink_metadata(folder).map_err(unread)?.is_dir() {
        return Err(Handed::NotOurs);
    }
    let place = folder.join(LETTER);
    let meta = std::fs::symlink_metadata(&place).map_err(unread)?;
    if !meta.is_file() || meta.len() > LETTER_BYTES {
        return Err(Handed::NotOurs);
    }
    let letter = std::fs::read(place).map_err(unread)?;
    let letter = serde_json::from_slice(&letter).ok();
    letter
        .filter(|letter: &Letter| letter.v == 1)
        .ok_or(Handed::GivenUp(DropProblem::Unreadable))
}

fn open_handed(
    folder: &Path,
    id: &str,
    view: Option<&View>,
    space: Option<&str>,
) -> Result<ParcelToSend, Handed> {
    let unread = |error| Handed::unread(&error, folder);
    let letter = read_letter(folder)?;
    let ids = letter.to.iter().flatten().chain(&letter.space_id);
    let are_clean = ids.into_iter().all(|id| is_clean_id(id));
    let content = folder.join(CONTENT);
    let meta = std::fs::symlink_metadata(&content).map_err(unread)?;
    if !meta.is_file() || !are_clean {
        return Err(Handed::NotOurs);
    }
    if now_ms().saturating_sub(letter.created_ms) > HANDED_KEPT_MS {
        return Err(Handed::GivenUp(DropProblem::Waited));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(Handed::GivenUp(DropProblem::TooLarge));
    }
    let mut file = std::fs::File::open(&content).map_err(unread)?;
    let profile = view.and_then(|view| profile_to_use(view, letter.space_id.as_deref(), space));
    let profile_sync_id = profile.ok_or(Handed::Later)?;
    let what = if letter.is_text {
        let mut words = Vec::new();
        file.read_to_end(&mut words).map_err(unread)?;
        let text = String::from_utf8(words);
        let text = text.map_err(|_| Handed::GivenUp(DropProblem::Unreadable))?;
        Enclosure::Text { text }
    } else {
        Enclosure::File {
            path: content.to_string_lossy().into_owned(),
            name: letter.name,
        }
    };
    Ok(ParcelToSend {
        profile_sync_id,
        to: letter.to,
        what,
        handed_over: Some(id.to_owned()),
    })
}

fn is_older_than(folder: &Path, most_ms: i64) -> bool {
    let changed = std::fs::symlink_metadata(folder).and_then(|meta| meta.modified());
    changed.is_ok_and(|at| {
        at.elapsed()
            .is_ok_and(|age| age.as_millis() > most_ms.unsigned_abs().into())
    })
}

fn names_in(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

fn collect(
    carrier: &Carrier,
    engine: &SharedEngine,
    handed: &Path,
    store: &Store,
) -> SharedParcels {
    let mut report = SharedParcels::default();
    let (half_made, names): (Vec<_>, Vec<_>) = names_in(handed)
        .into_iter()
        .partition(|name| name.starts_with('.'));
    for name in half_made {
        let folder = handed.join(name);
        if is_older_than(&folder, HALF_MADE_KEPT_MS) {
            let _ = std::fs::remove_dir_all(&folder);
        }
    }
    if names.is_empty() {
        return report;
    }
    let cached = engine.lock().cached_snapshot();
    let view = match &cached {
        CachedSnapshot::Read(snapshot) => Some(&snapshot.view),
        CachedSnapshot::Missing | CachedSnapshot::Unreadable => None,
    };
    let space = store.spaces().current;
    for name in names {
        let folder = handed.join(&name);
        let parcel = open_handed(&folder, &name, view, space.as_deref());
        let sent = parcel.and_then(|parcel| {
            carrier.send(&parcel).map_err(|problem| match problem {
                DropProblem::NotNow | DropProblem::NoSpace => Handed::Later,
                problem => Handed::GivenUp(problem),
            })
        });
        match sent {
            Ok(()) => report.sent = report.sent.saturating_add(1),
            Err(Handed::Later) => {
                report.waiting = report.waiting.saturating_add(1);
                continue;
            }
            Err(Handed::GivenUp(problem)) => report.problems.push(problem),
            Err(Handed::NotOurs) => log(LogLevel::Warn, "core.parcels.not_ours", None),
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
    report
}

impl Parcels {
    pub(super) fn new(
        inner: &Arc<Inner>,
        engine: &SharedEngine,
        secret: &[u8],
        downloads: &str,
    ) -> CoreResult<Self> {
        let watcher = Watcher {
            store: Arc::clone(&inner.store),
            hub: Arc::clone(&inner.hub),
        };
        let carrier = Carrier::new(
            Arc::clone(engine),
            secret,
            PathBuf::from(downloads),
            Arc::new(watcher),
        )
        .ok_or_else(|| CoreError::internal("parcels.start"))?;
        Ok(Self {
            carrier: Arc::new(carrier),
            engine: Arc::clone(engine),
            handed_over: inner.desk.group().map(|group| group.join(HANDED_OVER)),
            desk: Lane::new("ardia-parcels")?,
            sending: Lane::new("ardia-sending")?,
            taking: Lane::new("ardia-taking")?,
        })
    }
}

impl SyncSession {
    async fn on_parcels<T: Send + 'static>(
        &self,
        otherwise: T,
        work: impl FnOnce(&Carrier) -> T + Send + 'static,
    ) -> CoreResult<T> {
        let Some(parcels) = &self.parcels else {
            return Ok(otherwise);
        };
        let carrier = Arc::clone(&parcels.carrier);
        parcels.desk.run(move || Ok(work(&carrier))).await
    }

    async fn carry(&self, kind: LaneKind) -> CoreResult<Vec<CarryNotice>> {
        let Some(parcels) = &self.parcels else {
            return Ok(Vec::new());
        };
        let carrier = Arc::clone(&parcels.carrier);
        let lane = match kind {
            LaneKind::Sending => &parcels.sending,
            LaneKind::Taking => &parcels.taking,
        };
        lane.run(move || Ok(carrier.carry(kind))).await
    }
}

#[uniffi::export]
pub fn sync_forget_parcels(shelf: String, group: Option<String>) {
    Shelf::new(Path::new(&shelf)).clear();
    if let Some(group) = group {
        let _ = std::fs::remove_dir_all(Path::new(&group).join(HANDED_OVER));
    }
}

#[uniffi::export]
impl SyncSession {
    pub async fn parcels(&self) -> CoreResult<Vec<ProfileParcelViews>> {
        self.on_parcels(Vec::new(), |carrier| {
            let takes_files = carrier.takes_files();
            let profiles = carrier.parcels().into_iter();
            profiles
                .map(|profile| ProfileParcelViews {
                    profile_sync_id: profile.profile_sync_id,
                    takers: profile.takers,
                    takes_files,
                    items: profile.items.into_iter().map(ParcelView::from).collect(),
                })
                .collect()
        })
        .await
    }

    pub async fn send_parcel(&self, parcel: ParcelToSend) -> CoreResult<Option<DropProblem>> {
        self.on_parcels(Some(DropProblem::NotNow), move |carrier| {
            carrier.send(&parcel).err()
        })
        .await
    }

    pub async fn forget_parcel(
        &self,
        profile_sync_id: String,
        id: Option<String>,
    ) -> CoreResult<bool> {
        self.on_parcels(false, move |carrier| {
            carrier.forget(&profile_sync_id, id.as_deref())
        })
        .await
    }

    pub async fn collect_shared_parcels(&self) -> CoreResult<SharedParcels> {
        let Some((parcels, handed)) = self
            .parcels
            .as_ref()
            .and_then(|parcels| Some((parcels, parcels.handed_over.clone()?)))
        else {
            return Ok(SharedParcels::default());
        };
        let (carrier, engine) = (Arc::clone(&parcels.carrier), Arc::clone(&parcels.engine));
        let store = Arc::clone(&self.inner.store);
        parcels
            .desk
            .run(move || Ok(collect(&carrier, &engine, &handed, &store)))
            .await
    }

    pub async fn carry_parcels_out(&self) -> CoreResult<Vec<CarryNotice>> {
        self.carry(LaneKind::Sending).await
    }

    pub async fn carry_parcels_in(&self) -> CoreResult<Vec<CarryNotice>> {
        self.carry(LaneKind::Taking).await
    }

    pub async fn has_parcels_to_carry(&self) -> CoreResult<bool> {
        self.on_parcels(false, Carrier::has_work).await
    }

    pub async fn has_parcels_to_send(&self) -> CoreResult<bool> {
        let handed = self
            .parcels
            .as_ref()
            .and_then(|parcels| parcels.handed_over.clone());
        self.on_parcels(false, move |carrier| {
            carrier.has_unsent()
                || handed.is_some_and(|handed| {
                    names_in(&handed).iter().any(|name| !name.starts_with('.'))
                })
        })
        .await
    }

    pub fn pause_parcels(&self) {
        if let Some(parcels) = &self.parcels {
            parcels.carrier.pause();
        }
    }

    pub fn resume_parcels(&self) {
        if let Some(parcels) = &self.parcels {
            parcels.carrier.go_on();
        }
    }

    pub fn try_parcels_again_now(&self) {
        if let Some(parcels) = &self.parcels {
            parcels.carrier.try_again_now();
        }
    }
}
