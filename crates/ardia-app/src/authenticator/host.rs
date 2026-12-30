use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};

use ardia_otp::Cost;
use ardia_state::TabId;
use ardia_ui::authenticator::offer::CodeOffer;
use ardia_ui::authenticator::{
    AuthenticatorAnswer as Answer, AuthenticatorCall as Call, AuthenticatorHost,
    AuthenticatorProblem as Problem, AuthenticatorReply, AuthenticatorView, Secret, ShownCode,
};
use ardia_ui::host_data::HostTopics;
use base64::Engine as _;
use futures::channel::oneshot;
use serde_json::{Value, json};

use crate::authenticator::desk::{Desk, save_export};
use crate::authenticator::device_lock;
use crate::authenticator::files::Files;
use crate::authenticator::keeper::{Keeper, Offer};
use crate::authenticator::marks::SystemMarkKeys;
use crate::coordinator::{AppCoordinator, ShellEffect};
use crate::page_world::{PageWorld, evaluate_in_world};
use crate::path_picker::PathRequest;
use crate::secrets::SecretStore;

const COPIED_CODE_STAYS: Duration = Duration::from_secs(30);
const RECOVERY_KEY_FILE: &str = "Gaz Authenticator Recovery Key.txt";
const PICTURE_DEADLINE: Duration = Duration::from_secs(5);
const READABLE: &[&str] = &[
    "csv",
    "json",
    "txt",
    "2fas",
    "gazbackup",
    "png",
    "jpg",
    "jpeg",
    "webp",
    "gif",
    "bmp",
];
const LINKS_WORLD: PageWorld = PageWorld {
    name: "ardia-setup-links",
    deadline: Duration::from_secs(2),
};
const LINKS: &str = r#"Array.from(document.querySelectorAll('a[href^="otpauth" i]'), (a) => a.getAttribute("href")).slice(0, 16)"#;

type Outcome = Result<Answer, Problem>;

fn now_ms() -> i64 {
    ardia_state::store::now_ms()
}

fn stopped<T>(done: Result<Result<T, Problem>, oneshot::Canceled>) -> Result<T, Problem> {
    done.unwrap_or(Err(Problem::Stopped))
}

impl AppCoordinator {
    pub(crate) fn authenticator(&self) -> Option<Arc<Desk>> {
        let data_dir = self.config.data_dir.as_ref()?;
        let desk = self.authenticator.get_or_init(|| {
            let keeper = Keeper::new(
                Box::new(Files::beside(data_dir)),
                Box::new(SystemMarkKeys(SecretStore::for_instance(
                    Some(data_dir),
                    self.config.scratch,
                ))),
                device_lock::system(),
                Box::new(self.clock()),
                Cost::default(),
            );
            Arc::new(Desk::new(keeper, Cost::default()))
        });
        Some(desk.clone())
    }

    pub(super) fn authenticator_in_use(&self) -> Option<Arc<Desk>> {
        let desk = self.authenticator.get()?.clone();
        if desk.keeper.lock_if_idle() {
            let desk = desk.clone();
            self.post(move |me| me.publish_authenticator(&desk));
        }
        Some(desk)
    }

    pub(crate) fn authenticator_view(&self) -> Option<Arc<AuthenticatorView>> {
        let desk = self.authenticator()?;
        if !desk.started.swap(true, Ordering::AcqRel) {
            self.check_authenticator();
        }
        self.authenticator_in_use();
        Some(desk.view())
    }

    pub(crate) fn check_authenticator(&self) {
        let Some(desk) = self.authenticator() else {
            return;
        };
        desk.started.store(true, Ordering::Release);
        let working = desk.clone();
        let checked =
            crate::counted::prepare_in_background(None, "ardia-authenticator-check", move || {
                working.keeper.load();
                working.keeper.check_device();
            });
        let me = self.weak();
        self.spawn(async move {
            let _ = checked.await;
            if let Some(me) = me.upgrade() {
                me.publish_authenticator(&desk);
            }
        });
    }

    pub(super) fn publish_authenticator(&self, desk: &Arc<Desk>) {
        if desk.refresh_view() {
            self.signal.emit(HostTopics::AUTHENTICATOR);
            self.watch_pages_for_codes();
        }
        self.sync_authenticator(desk);
        self.lock_authenticator_when_idle(desk);
    }

    fn lock_authenticator_when_idle(&self, desk: &Arc<Desk>) {
        if desk.keeper.locks_at().is_none() || desk.timing.swap(true, Ordering::AcqRel) {
            return;
        }
        let me = self.weak();
        let clock = self.clock();
        let desk = desk.clone();
        self.spawn(async move {
            let _claim = crate::if_it_crashes::IfItCrashes(|| {
                desk.keeper.lock();
                desk.timing.store(false, Ordering::Release);
            });
            while let Some(due) = desk.keeper.locks_at() {
                if clock
                    .sleep_until("ardia-authenticator-lock", due)
                    .await
                    .is_err()
                {
                    desk.keeper.lock();
                    break;
                }
                if desk.keeper.lock_if_idle() {
                    break;
                }
            }
            desk.timing.store(false, Ordering::Release);
            if let Some(me) = me.upgrade() {
                me.publish_authenticator(&desk);
            }
        });
    }

    pub(crate) fn lock_authenticator(&self) {
        let Some(desk) = self.authenticator.get() else {
            return;
        };
        desk.keeper.lock();
        let desk = desk.clone();
        self.post(move |me| me.publish_authenticator(&desk));
    }

    pub(crate) fn touch_authenticator(&self) {
        if let Some(desk) = self.authenticator_in_use() {
            desk.keeper.touch();
        }
    }

    pub(crate) fn authenticator_code(&self, id: &str) -> Option<ShownCode> {
        let since = self.clock().wall().duration_since(SystemTime::UNIX_EPOCH);
        self.authenticator_in_use()?.code(id, since.ok()?.as_secs())
    }

    pub(crate) fn authenticator_ids_for(&self, tab: &TabId) -> Vec<String> {
        let Some(desk) = self.authenticator_in_use() else {
            return Vec::new();
        };
        let Some(origin) = self.document_origin(tab) else {
            return Vec::new();
        };
        match desk.keeper.offer(&origin) {
            Offer::Accounts(found) => found.into_iter().map(|found| found.id).collect(),
            Offer::Nothing | Offer::Locked => Vec::new(),
        }
    }

    pub(crate) fn copy_authenticator_code(&self, id: &str) -> bool {
        let Some(desk) = self.authenticator_in_use() else {
            return false;
        };
        let Some(code) = self.authenticator_code(id) else {
            return false;
        };
        desk.keeper.touch();
        self.copy_secret_for_a_while(&desk, code.text);
        true
    }

    pub(crate) fn copy_authenticator_secret(&self, secret: Secret) {
        if let Some(desk) = self.authenticator.get().cloned() {
            self.copy_secret_for_a_while(&desk, secret);
        }
    }

    fn copy_secret_for_a_while(&self, desk: &Arc<Desk>, text: Secret) {
        let copy = desk.note_copy();
        self.effect(ShellEffect::CopySecret(text.clone()));
        let over = self.clock().sleep("ardia-copied-code", COPIED_CODE_STAYS);
        let me = self.weak();
        let desk = desk.clone();
        self.spawn(async move {
            if over.await.is_err() || !desk.is_latest_copy(copy) {
                return;
            }
            if let Some(me) = me.upgrade() {
                me.effect(ShellEffect::ClearCopiedSecret(text));
            }
        });
    }

    pub(crate) fn authenticator_call(&self, call: Call) -> AuthenticatorReply {
        let (send, reply) = oneshot::channel();
        let Some(desk) = self.authenticator() else {
            let _ = send.send(Err(Problem::Stopped));
            return reply;
        };
        desk.started.store(true, Ordering::Release);
        self.authenticator_in_use();
        let me = self.weak();
        self.spawn(async move {
            let outcome = Self::finish_authenticator_call(&me, &desk, call).await;
            if let Some(me) = me.upgrade() {
                me.publish_authenticator(&desk);
            }
            let _ = send.send(outcome);
        });
        reply
    }

    async fn finish_authenticator_call(
        me: &std::sync::Weak<AppCoordinator>,
        desk: &Arc<Desk>,
        call: Call,
    ) -> Outcome {
        let working = desk.clone();
        match call {
            Call::ReadFile => {
                let picked = Self::pick(me, PathRequest::open_file(READABLE)).await?;
                stopped(
                    crate::counted::prepare_in_background(
                        None,
                        "ardia-authenticator-file",
                        move || working.take_file(&picked),
                    )
                    .await,
                )
            }
            Call::Fill { tab, id } => Self::fill_code_on(me, desk, &tab, &id).await,
            Call::ReadPage(tab) => {
                let shown = || me.upgrade().and_then(|me| me.document_origin(&tab));
                let site = shown();
                let (links, picture) = Self::setup_code_on(me, &tab).await;
                let site = site.filter(|before| shown().as_ref() == Some(before));
                stopped(
                    crate::counted::prepare_in_background(
                        None,
                        "ardia-authenticator-page",
                        move || working.take_page(&links, picture.as_deref(), site.as_deref()),
                    )
                    .await,
                )
            }
            Call::Export {
                kind,
                password,
                backup_password,
            } => {
                let written = stopped(
                    crate::counted::prepare_in_background(
                        None,
                        "ardia-authenticator-export",
                        move || working.export(kind, &password, &backup_password, now_ms()),
                    )
                    .await,
                )?;
                let path = Self::pick(me, PathRequest::save(kind.file_name())).await?;
                stopped(
                    crate::counted::prepare_in_background(
                        None,
                        "ardia-authenticator-save",
                        move || save_export(path, &written),
                    )
                    .await,
                )
            }
            Call::SaveRecoveryKey(key) => {
                let path = Self::pick(me, PathRequest::save(RECOVERY_KEY_FILE)).await?;
                stopped(
                    crate::counted::prepare_in_background(
                        None,
                        "ardia-authenticator-save-key",
                        move || save_export(path, key.expose().as_bytes()),
                    )
                    .await,
                )
            }
            call => stopped(
                crate::counted::prepare_in_background(None, "ardia-authenticator", move || {
                    working.run(call, now_ms())
                })
                .await,
            ),
        }
    }

    async fn pick(
        me: &std::sync::Weak<AppCoordinator>,
        request: PathRequest,
    ) -> Result<std::path::PathBuf, Problem> {
        let picking = me
            .upgrade()
            .map(|me| me.choose_path(request))
            .ok_or(Problem::Stopped)?;
        match picking.await {
            Ok(Ok(Some(path))) => Ok(path),
            Ok(Ok(None)) => Err(Problem::Cancelled),
            Ok(Err(problem)) => {
                log::warn!("[authenticator] the file panel failed: {problem}");
                Err(Problem::Stopped)
            }
            Err(_) => Err(Problem::Stopped),
        }
    }

    async fn setup_code_on(
        me: &std::sync::Weak<AppCoordinator>,
        tab: &TabId,
    ) -> (Vec<String>, Option<Vec<u8>>) {
        let Some(coordinator) = me.upgrade() else {
            return (Vec::new(), None);
        };
        if coordinator.is_webkit_page(tab) {
            let (send, picture) = oneshot::channel();
            crate::webkit::page::picture(
                tab,
                1.0,
                Box::new(move |bytes| {
                    let _ = send.send(bytes);
                }),
            );
            return (Vec::new(), picture.await.ok().flatten());
        }
        let page = coordinator.engine().zip(coordinator.engine_tab(tab));
        drop(coordinator);
        let Some((engine, engine_tab)) = page else {
            return (Vec::new(), None);
        };
        let (links, _) =
            evaluate_in_world(engine.as_ref(), engine_tab, None, LINKS_WORLD, LINKS).await;
        let links: Vec<String> = links
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|link| link.as_str().map(str::to_owned))
            .collect();
        if !links.is_empty() {
            return (links, None);
        }
        let taken = engine
            .devtools_call(
                engine_tab,
                "Page.captureScreenshot",
                Some(json!({ "format": "png", "optimizeForSpeed": true })),
                PICTURE_DEADLINE,
            )
            .await;
        let picture = taken.ok().and_then(|taken| {
            let data = taken.get("data")?.as_str()?;
            base64::engine::general_purpose::STANDARD.decode(data).ok()
        });
        (Vec::new(), picture)
    }
}

impl AuthenticatorHost for AppCoordinator {
    fn authenticator(&self) -> Option<Arc<AuthenticatorView>> {
        self.authenticator_view()
    }

    fn authenticator_opened(&self) {
        self.touch_authenticator();
        self.check_authenticator();
    }

    fn take_setup_link(&self) -> Option<Secret> {
        self.authenticator().and_then(|desk| desk.take_links())
    }

    fn authenticator_used(&self) {
        self.touch_authenticator();
    }

    fn lock_authenticator(&self) {
        AppCoordinator::lock_authenticator(self);
    }

    fn authenticator_code(&self, id: &str) -> Option<ShownCode> {
        AppCoordinator::authenticator_code(self, id)
    }

    fn copy_authenticator_code(&self, id: &str) -> bool {
        AppCoordinator::copy_authenticator_code(self, id)
    }

    fn copy_authenticator_secret(&self, secret: Secret) {
        AppCoordinator::copy_authenticator_secret(self, secret);
    }

    fn authenticator_accounts_for(&self, tab: &TabId) -> Vec<String> {
        self.authenticator_ids_for(tab)
    }

    fn code_offer(&self, tab: &TabId) -> Option<CodeOffer> {
        self.code_offer_on(tab)
    }

    fn put_code_offer_aside(&self, tab: &TabId) {
        AppCoordinator::put_code_offer_aside(self, tab);
    }

    fn authenticator_call(&self, call: Call) -> AuthenticatorReply {
        AppCoordinator::authenticator_call(self, call)
    }
}
