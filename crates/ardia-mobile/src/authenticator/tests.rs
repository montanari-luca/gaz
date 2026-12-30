use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use ardia_mobile_store::{SettingKey, SettingValue};
use ardia_otp::Cost;
use parking_lot::Mutex;

use super::elsewhere::open_autofill_codes;
use super::transfer::AuthenticatorSuggestion;
use super::*;
use crate::tests::config;

const CHEAP: Cost = Cost {
    memory: 19 * 1024,
    passes: 1,
    lanes: 1,
};
const PASSWORD: &str = "correct horse";
const LINK: &str = "otpauth://totp/GitHub:sam?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
const GITHUB: &str = "https://github.com";

#[derive(Default)]
struct Phone {
    held: Mutex<HashMap<String, Vec<u8>>>,
    keys: Mutex<HashMap<String, Vec<u8>>>,
    changed: Mutex<bool>,
}

impl AuthenticatorDeviceLock for Phone {
    fn readiness(&self) -> AuthenticatorDeviceReadiness {
        AuthenticatorDeviceReadiness::Ready
    }

    fn seal(&self, key: Vec<u8>, vault: String) -> Result<String, AuthenticatorDeviceError> {
        self.held.lock().insert(vault, key);
        *self.changed.lock() = false;
        Ok("sealed".to_owned())
    }

    fn unseal(&self, _: String, vault: String) -> Result<Vec<u8>, AuthenticatorDeviceError> {
        if *self.changed.lock() {
            return Err(AuthenticatorDeviceError::Changed);
        }
        let held = self.held.lock();
        held.get(&vault)
            .cloned()
            .ok_or(AuthenticatorDeviceError::Failed)
    }

    fn forget(&self, vault: String) {
        self.held.lock().remove(&vault);
    }
}

impl AuthenticatorSiteKeys for Phone {
    fn read(&self, vault: String) -> Option<Vec<u8>> {
        self.keys.lock().get(&vault).cloned()
    }

    fn save(&self, vault: String, key: Vec<u8>) -> bool {
        self.keys.lock().insert(vault, key);
        true
    }

    fn forget(&self, vault: String) {
        self.keys.lock().remove(&vault);
    }
}

async fn opened(dir: &Path, phone: &Arc<Phone>) -> (Arc<Core>, Arc<Authenticator>) {
    let core = Core::open(config(dir, None)).await.unwrap();
    let folder = core.inner.store.data_dir().to_owned();
    let codes = core
        .start_authenticator(folder, Some(phone.clone()), phone.clone(), CHEAP)
        .await
        .unwrap();
    (core, codes)
}

fn typed(key: &str) -> AuthenticatorNewAccount {
    AuthenticatorNewAccount {
        issuer: String::new(),
        name: String::new(),
        key: key.to_owned(),
        site: String::new(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codes_survive_a_restart_locked_and_open_with_the_password_or_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let phone = Arc::new(Phone::default());
    let (core, codes) = opened(dir.path(), &phone).await;
    assert_eq!(codes.view().phase, AuthenticatorPhase::Missing);
    let recovery = codes.create(PASSWORD.to_owned()).await.unwrap();
    assert_ne!(recovery, "");
    let added = codes.add(typed(LINK)).await.unwrap();
    codes.use_device(true).await.unwrap();
    let id = added.ids.first().unwrap().clone();
    let shown = codes.code(id.clone(), 59).unwrap();
    assert_eq!((shown.text.len(), shown.remaining), (6, 1));
    core.close().await.unwrap();
    assert_eq!(codes.code(id.clone(), 59), None);

    let (_core, codes) = opened(dir.path(), &phone).await;
    let view = codes.view();
    assert_eq!(view.phase, AuthenticatorPhase::Locked);
    assert_eq!(view.entries, []);
    assert_eq!(view.device, Some(AuthenticatorDeviceUnlock::On));
    assert_eq!(codes.code(id.clone(), 59), None);
    assert_eq!(
        codes.unlock("wrong horse".to_owned()).await,
        Err(AuthenticatorProblem::WrongPassword)
    );
    codes.unlock_with_device().await.unwrap();
    assert_eq!(codes.code(id.clone(), 59), Some(shown.clone()));
    codes.lock();
    codes.unlock(PASSWORD.to_owned()).await.unwrap();
    assert_eq!(codes.code(id, 59), Some(shown));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_face_turns_the_shortcut_off_until_the_password_is_typed() {
    let dir = tempfile::tempdir().unwrap();
    let phone = Arc::new(Phone::default());
    let (_core, codes) = opened(dir.path(), &phone).await;
    codes.create(PASSWORD.to_owned()).await.unwrap();
    codes.use_device(true).await.unwrap();
    codes.lock();
    *phone.changed.lock() = true;
    assert_eq!(
        codes.unlock_with_device().await,
        Err(AuthenticatorProblem::DeviceChanged)
    );
    assert_eq!(
        codes.view().device,
        Some(AuthenticatorDeviceUnlock::Changed)
    );
    codes.unlock(PASSWORD.to_owned()).await.unwrap();
    assert_eq!(codes.view().device, Some(AuthenticatorDeviceUnlock::On));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_matching_sites_are_offered_and_locked_offers_name_nobody() {
    let dir = tempfile::tempdir().unwrap();
    let phone = Arc::new(Phone::default());
    let (_core, codes) = opened(dir.path(), &phone).await;
    codes.create(PASSWORD.to_owned()).await.unwrap();
    codes.add(typed(LINK)).await.unwrap();
    let offer = |origin: &str| codes.offer(origin.to_owned());
    let AuthenticatorOffer::Accounts { matches } = offer(GITHUB) else {
        panic!("GitHub is offered");
    };
    assert_eq!(matches.len(), 1);
    assert!(!matches[0].sure);
    for other in [
        "https://github.com.evil.example",
        "http://github.com",
        "https://example.com",
    ] {
        assert_eq!(offer(other), AuthenticatorOffer::Nothing, "{other}");
    }
    let id = matches[0].entry.id.clone();
    codes.remember_site(id, GITHUB.to_owned()).await.unwrap();
    let AuthenticatorOffer::Accounts { matches } = offer(GITHUB) else {
        panic!("GitHub is still offered");
    };
    assert!(matches[0].sure);
    codes.lock();
    assert_eq!(offer(GITHUB), AuthenticatorOffer::Locked);
    assert_eq!(offer("https://example.com"), AuthenticatorOffer::Nothing);
    codes.unlock(PASSWORD.to_owned()).await.unwrap();
    codes.set_offers(false).await.unwrap();
    assert_eq!(offer(GITHUB), AuthenticatorOffer::Nothing);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_backup_made_here_opens_on_another_phone() {
    let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let phone = Arc::new(Phone::default());
    let (_one, codes) = opened(here.path(), &phone).await;
    codes.create(PASSWORD.to_owned()).await.unwrap();
    codes.add(typed(LINK)).await.unwrap();
    let kind = AuthenticatorExport::Backup;
    let (own, backup) = (PASSWORD.to_owned(), "battery staple".to_owned());
    let refused = codes.export(kind, "wrong horse".to_owned(), backup.clone());
    assert_eq!(refused.await, Err(AuthenticatorProblem::WrongPassword));
    let file = codes.export(kind, own, backup.clone()).await.unwrap();
    assert!(!String::from_utf8_lossy(&file.bytes).contains("GitHub"));

    let phone = Arc::new(Phone::default());
    let (_two, codes) = opened(there.path(), &phone).await;
    codes.create("another horse".to_owned()).await.unwrap();
    let read = codes.read_file(file.bytes, file.name).await.unwrap();
    assert_eq!(read, AuthenticatorRead::BackupLocked);
    let preview = codes.open_backup(backup).await.unwrap();
    assert_eq!(preview.found.len(), 1);
    assert_eq!(codes.import(vec![0]).await.unwrap().ids.len(), 1);
    assert_eq!(codes.view().entries[0].title, "GitHub");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleting_everything_stops_code_sync_on_this_phone_only() {
    let dir = tempfile::tempdir().unwrap();
    let phone = Arc::new(Phone::default());
    let (core, codes) = opened(dir.path(), &phone).await;
    codes.create(PASSWORD.to_owned()).await.unwrap();
    codes.add(typed(LINK)).await.unwrap();
    assert!(core.inner.codes_to_sync().is_some());
    codes.erase(PASSWORD.to_owned()).await.unwrap();
    assert_eq!(codes.view().phase, AuthenticatorPhase::Missing);
    assert!(core.inner.codes_to_sync().is_none());
    assert_eq!(
        core.inner.store.setting(SettingKey::AuthenticatorSync),
        SettingValue::Bool(false)
    );
    assert!(phone.keys.lock().is_empty());
    let left: Vec<_> = std::fs::read_dir(core.inner.store.data_dir().join("Authenticator"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_vault_the_phone_cannot_read_yet_is_waited_for_and_never_called_damaged() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let phone = Arc::new(Phone::default());
    let (core, codes) = opened(dir.path(), &phone).await;
    codes.create(PASSWORD.to_owned()).await.unwrap();
    let vault = core.inner.store.data_dir().join("Authenticator/vault.json");
    core.close().await.unwrap();
    let mode = |bits| std::fs::set_permissions(&vault, std::fs::Permissions::from_mode(bits));
    mode(0o000).unwrap();

    let (_core, codes) = opened(dir.path(), &phone).await;
    assert_eq!(codes.view().phase, AuthenticatorPhase::Loading);
    assert_eq!(codes.start_over().await, Err(AuthenticatorProblem::Stopped));
    assert_eq!(
        codes.create("another horse".to_owned()).await,
        Err(AuthenticatorProblem::Stopped)
    );
    mode(0o600).unwrap();
    codes.check_device().await.unwrap();
    assert_eq!(codes.view().phase, AuthenticatorPhase::Locked);
    codes.unlock(PASSWORD.to_owned()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_picture_or_a_link_is_read_only_while_open_and_shown_before_it_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let phone = Arc::new(Phone::default());
    let (_core, codes) = opened(dir.path(), &phone).await;
    codes.create(PASSWORD.to_owned()).await.unwrap();
    assert!(codes.locks_in_ms().is_some_and(|left| left > 0));
    for name in [None, Some("codes.png".to_owned())] {
        let read = codes
            .read_picture(vec![LINK.to_owned()], name.clone())
            .await;
        let Ok(AuthenticatorRead::Preview { preview }) = read else {
            panic!("{name:?} gave {read:?}");
        };
        assert_eq!(preview.found.len(), 1);
        assert_eq!(codes.view().entries, []);
    }
    codes.lock();
    assert_eq!(codes.locks_in_ms(), None);
    assert!(
        codes
            .read_picture(vec![LINK.to_owned()], None)
            .await
            .is_err()
    );
}

fn everything_in(folder: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| (path.clone(), std::fs::read(path).unwrap()))
        .collect();
    files.sort();
    files
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn other_apps_get_a_code_from_a_copy_that_never_writes() {
    let dir = tempfile::tempdir().unwrap();
    let phone = Arc::new(Phone::default());
    let shared = tempfile::tempdir().unwrap();
    let folder = shared.path().to_str().unwrap().to_owned();
    let core = Core::open(config(dir.path(), None)).await.unwrap();
    let empty = open_autofill_codes(folder.clone(), None).await.unwrap();
    assert_eq!(empty.view().phase, AuthenticatorPhase::Missing);

    let codes = core
        .start_authenticator(
            shared.path().to_owned(),
            Some(phone.clone()),
            phone.clone(),
            CHEAP,
        )
        .await
        .unwrap();
    codes.create(PASSWORD.to_owned()).await.unwrap();
    let id = codes.add(typed(LINK)).await.unwrap().ids.remove(0);
    codes.use_device(true).await.unwrap();
    let shown = codes.code(id.clone(), 59);
    let before = everything_in(&shared.path().join("Authenticator"));

    let other = open_autofill_codes(folder.clone(), Some(phone.clone()))
        .await
        .unwrap();
    assert_eq!(other.view().phase, AuthenticatorPhase::Locked);
    assert_eq!(other.matches(vec![GITHUB.to_owned()]), []);
    assert_eq!(other.code(id.clone(), 59), None);
    assert_eq!(
        other.unlock("wrong horse".to_owned()).await,
        Err(AuthenticatorProblem::WrongPassword)
    );
    other.unlock_with_device().await.unwrap();
    let origins = ["https://nothing.example", GITHUB, "https://gist.github.com"];
    let found = other.matches(origins.map(str::to_owned).to_vec());
    let ids: Vec<_> = found.iter().map(|found| found.entry.id.clone()).collect();
    assert_eq!(ids, std::slice::from_ref(&id));
    assert_eq!(other.matches(vec!["http://github.com".to_owned()]), []);
    assert_eq!(other.code(id.clone(), 59), shown);
    other.lock();
    assert_eq!(other.code(id.clone(), 59), None);

    *phone.changed.lock() = true;
    let after_change = open_autofill_codes(folder, Some(phone)).await.unwrap();
    assert_eq!(
        after_change.unlock_with_device().await,
        Err(AuthenticatorProblem::DeviceChanged)
    );
    after_change.unlock(PASSWORD.to_owned()).await.unwrap();
    assert_eq!(after_change.code(id, 59), shown);
    assert_eq!(everything_in(&shared.path().join("Authenticator")), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codes_are_handed_to_another_app_only_after_the_password_and_come_back_as_a_preview() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let phone = Arc::new(Phone::default());
    let (_core, codes) = opened(one.path(), &phone).await;
    codes.create(PASSWORD.to_owned()).await.unwrap();
    assert!(matches!(
        codes.hand_over(PASSWORD.to_owned()).await,
        Err(AuthenticatorProblem::NothingToExport)
    ));
    codes.add(typed(LINK)).await.unwrap();
    assert!(matches!(
        codes.hand_over("wrong horse".to_owned()).await,
        Err(AuthenticatorProblem::WrongPassword)
    ));
    let Ok(handed) = codes.hand_over(PASSWORD.to_owned()).await else {
        panic!("nothing was handed over");
    };

    let (_other_core, other) = opened(two.path(), &phone).await;
    other.create(PASSWORD.to_owned()).await.unwrap();
    let read = other.read_handed(handed.clone()).await;
    let Ok(AuthenticatorRead::Preview { preview }) = read else {
        panic!("{read:?}");
    };
    assert_eq!(preview.found.len(), 1);
    assert_eq!(other.view().entries, []);
    let added = other.import(vec![0]).await.unwrap();
    let (first, second) = (codes.view().entries[0].clone(), added.ids[0].clone());
    assert_eq!(other.code(second, 59), codes.code(first.id, 59));
    other.lock();
    assert_eq!(
        other.read_handed(handed).await,
        Err(AuthenticatorProblem::Locked)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn suggestions_for_the_system_follow_the_setting_and_need_an_open_authenticator() {
    let dir = tempfile::tempdir().unwrap();
    let phone = Arc::new(Phone::default());
    let (_core, codes) = opened(dir.path(), &phone).await;
    codes.create(PASSWORD.to_owned()).await.unwrap();
    let id = codes.add(typed(LINK)).await.unwrap().ids.remove(0);
    let suggestion = AuthenticatorSuggestion {
        id,
        label: "GitHub (sam)".to_owned(),
        sites: vec!["github.com".to_owned()],
    };
    assert_eq!(codes.suggestions(), Some(vec![suggestion]));
    codes.lock();
    assert_eq!(codes.suggestions(), None);
    codes.set_offers(false).await.unwrap();
    assert_eq!(codes.suggestions(), Some(Vec::new()));
}
