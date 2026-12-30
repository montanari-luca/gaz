use ardia_otp::vault::{Made, VaultKey};
use ardia_otp::{Vault, synced};
use ardia_sync::adapters::authenticator::VaultToSync;
use ardia_ui::authenticator::{
    AuthenticatorCall as Call, AuthenticatorProblem as Problem, DeviceUnlockState, Phase, Secret,
};

use super::app::App;
use super::bench::{Bench, CHEAP, GITHUB, PASSWORD, draft};
use crate::authenticator::keeper::{Keeper, Offer};

const THEIRS: &str = "their password";

fn other_vault(created: i64, issuers: &[&str]) -> (Vault, VaultKey) {
    let Made { mut vault, key, .. } = Vault::create(THEIRS, CHEAP, created).unwrap();
    let drafts = issuers.iter().map(|issuer| other_draft(issuer)).collect();
    vault.add(&key, drafts, created).unwrap();
    (vault, key)
}

fn other_draft(issuer: &str) -> ardia_otp::Draft {
    let secret = ardia_otp::base32::encode(issuer.repeat(4).as_bytes());
    let secret = secret.as_str();
    ardia_otp::uri::parse(&format!("otpauth://totp/{issuer}:me?secret={secret}")).unwrap()
}

fn saved(keeper: &Keeper) -> Vault {
    match keeper.saved_for_sync() {
        VaultToSync::Vault(vault) => *vault,
        _ => panic!("no vault"),
    }
}

fn titles(keeper: &Keeper) -> Vec<String> {
    let accounts = keeper.shown().accounts;
    accounts.iter().map(|a| a.title().to_owned()).collect()
}

#[test]
fn a_device_without_codes_takes_the_ones_it_is_sent_and_stays_locked() {
    let bench = Bench::new();
    let keeper = bench.keeper();
    let (vault, _) = other_vault(5, &["GitHub", "Vercel"]);
    assert!(matches!(keeper.saved_for_sync(), VaultToSync::Nothing));
    assert!(keeper.take_synced(None, vault.clone()));
    assert_eq!(keeper.shown().phase, Phase::Locked);
    assert_eq!(keeper.create(PASSWORD, 9), Err(Problem::Stopped));
    let keeper = bench.keeper();
    assert_eq!(keeper.unlock(PASSWORD), Err(Problem::WrongPassword));
    keeper.unlock(THEIRS).unwrap();
    assert_eq!(titles(&keeper), ["GitHub", "Vercel"]);
    assert_eq!(saved(&keeper), vault);
}

#[test]
fn changes_from_another_device_show_at_once_and_never_overwrite_a_newer_edit() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.add(vec![draft("GitHub")], 2).unwrap();
    let before = saved(&keeper);
    let mut after = before.clone();
    let key = after.unlock(PASSWORD).unwrap();
    after.add(&key, vec![other_draft("Vercel")], 3).unwrap();
    assert!(keeper.take_synced(Some(&before), after.clone()));
    assert_eq!(titles(&keeper), ["GitHub", "Vercel"]);

    keeper.add(vec![other_draft("Hostinger")], 4).unwrap();
    assert!(!keeper.take_synced(Some(&after), before.clone()));
    assert!(!keeper.take_synced(None, before));
    assert_eq!(titles(&keeper), ["GitHub", "Hostinger", "Vercel"]);
}

#[test]
fn a_password_changed_elsewhere_replaces_this_one_in_every_file() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.use_device(true).unwrap();
    let before = saved(&keeper);
    let mut after = before.clone();
    let key = after.unlock(PASSWORD).unwrap();
    after.set_password(&key, THEIRS, CHEAP, 9).unwrap();
    assert!(keeper.take_synced(Some(&before), after));
    assert!(!bench.files().contains(&before.keys.password.salt));
    keeper.lock();
    assert_eq!(keeper.unlock(PASSWORD), Err(Problem::WrongPassword));
    keeper.unlock_with_device().unwrap();
    keeper.lock();
    keeper.unlock(THEIRS).unwrap();
}

#[test]
fn combining_keeps_every_code_this_devices_unlock_and_its_offers() {
    for (created, its_password_stays, password) in [(0, true, THEIRS), (9, false, PASSWORD)] {
        let bench = Bench::new();
        let keeper = bench.made();
        keeper.add(vec![draft("GitHub")], 2).unwrap();
        keeper.use_device(true).unwrap();
        let (other, _) = other_vault(created, &["Vercel"]);
        assert_eq!(keeper.combine(THEIRS, 10), Err(Problem::Stopped));
        assert!(keeper.note_other(Some(&other)));
        assert!(!keeper.note_other(Some(&other)));
        let shown = keeper.shown().other.unwrap();
        assert_eq!(
            (shown.accounts, shown.its_password_stays),
            (1, its_password_stays)
        );
        assert_eq!(keeper.combine(PASSWORD, 10), Err(Problem::WrongPassword));
        assert_eq!(titles(&keeper), ["GitHub"]);
        keeper.take_edited();
        assert_eq!(keeper.combine(THEIRS, 10).unwrap().ids.len(), 1);
        assert!(keeper.take_edited());
        assert_eq!(keeper.shown().other, None);
        assert_eq!(titles(&keeper), ["GitHub", "Vercel"]);

        keeper.lock();
        assert!(matches!(keeper.offer(GITHUB), Offer::Locked));
        keeper.unlock_with_device().unwrap();
        let keeper = bench.keeper();
        assert!(matches!(keeper.offer(GITHUB), Offer::Locked));
        keeper.unlock_with_device().unwrap();
        keeper.lock();
        keeper.unlock(password).unwrap();
        assert_eq!(titles(&keeper), ["GitHub", "Vercel"]);
        let now = saved(&keeper);
        assert_eq!(now.id == other.id, its_password_stays);
    }
}

#[test]
fn combining_needs_the_authenticator_open() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.note_other(Some(&other_vault(9, &["Vercel"]).0));
    keeper.lock();
    assert_eq!(keeper.combine(THEIRS, 10), Err(Problem::Locked));
    assert_eq!(keeper.leave_other_out(), Err(Problem::Locked));
    assert!(keeper.shown().other.is_some());
}

#[test]
fn codes_left_out_stay_out_after_a_restart() {
    let bench = Bench::new();
    let keeper = bench.made();
    let (other, _) = other_vault(9, &["Vercel"]);
    keeper.note_other(Some(&other));
    keeper.leave_other_out().unwrap();
    assert_eq!(keeper.shown().other, None);
    drop(keeper);
    let ours = saved(&bench.keeper());
    let mut folder = synced::records(&ours);
    folder.extend(synced::records(&other));
    let folder = synced::Remote::read(folder.iter().map(|(key, value)| (key.as_str(), value)));
    assert_eq!(folder.other_than(&ours), None);
}

#[test]
fn a_crash_between_combining_and_sealing_asks_for_the_password_once() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.use_device(true).unwrap();
    let folder = bench.dir.path().join("Authenticator");
    let device = std::fs::read(folder.join("device.json")).unwrap();
    keeper.note_other(Some(&other_vault(0, &["Vercel"]).0));
    keeper.combine(THEIRS, 10).unwrap();
    std::fs::write(folder.join("device.json"), device).unwrap();
    let keeper = bench.keeper();
    assert_eq!(
        keeper.shown().device.unwrap().state,
        DeviceUnlockState::Changed
    );
    keeper.unlock(THEIRS).unwrap();
    keeper.lock();
    keeper.unlock_with_device().unwrap();
}

#[test]
fn deleting_the_codes_here_neither_deletes_nor_fetches_them_through_sync() {
    let forgot = |keeper: &Keeper| {
        keeper.lock();
        keeper.start_over()
    };
    let erase = |keeper: &Keeper| keeper.erase(PASSWORD);
    for delete in [&forgot as &dyn Fn(&Keeper) -> Result<(), Problem>, &erase] {
        let bench = Bench::new();
        let keeper = bench.made();
        keeper.add(vec![draft("GitHub")], 2).unwrap();
        keeper.use_device(true).unwrap();
        let vault = saved(&keeper);
        delete(&keeper).unwrap();
        assert_eq!(keeper.shown().phase, Phase::Missing);
        assert!(keeper.is_leaving_sync());
        assert!(matches!(keeper.saved_for_sync(), VaultToSync::Unreadable));
        assert!(!keeper.take_synced(None, vault.clone()));
        keeper.left_sync();
        assert!(keeper.take_synced(None, vault));
        assert_eq!(keeper.shown().phase, Phase::Locked);
        assert!(!bench.files().contains("sealed\":\"sealed"));
    }
}

#[test]
fn starting_over_with_the_codes_open_is_refused() {
    let bench = Bench::new();
    let keeper = bench.made();
    assert_eq!(keeper.start_over(), Err(Problem::Stopped));
    assert_eq!(keeper.shown().phase, Phase::Open);
}

#[test]
fn what_sync_brings_reaches_the_screen() {
    let app = App::start();
    let shared = app.app.authenticator_for_sync().unwrap();
    let (vault, _) = other_vault(5, &["GitHub"]);
    assert!(matches!(shared.saved(), VaultToSync::Nothing));
    assert!(shared.replace(None, vault));
    let locked = |app: &crate::coordinator::AppCoordinator| {
        (app.authenticator_view()?.phase == Phase::Locked).then_some(())
    };
    app.until("the vault it was sent", locked);
    let password = Secret::new(THEIRS);
    app.ask(Call::Unlock { password }).unwrap();
    let (other, _) = other_vault(9, &["Vercel", "Hostinger"]);
    shared.found(Some(&other));
    let shown = app.until("the other device's codes", |app| {
        app.authenticator_view()?.other
    });
    assert_eq!(shown.accounts, 2);
    let password = Secret::new(PASSWORD);
    app.ask(Call::Erase {
        password: Secret::new(THEIRS),
    })
    .unwrap();
    until_sync_is_told(&app);
    assert_eq!(codes_sync_here(&app), Some(true));
    app.ask(Call::Create { password }).unwrap();
}

fn until_sync_is_told(app: &App) {
    app.until("sync being told", |app| {
        (!app.authenticator()?.keeper.is_leaving_sync()).then_some(())
    });
}

fn codes_sync_here(app: &App) -> Option<bool> {
    let (doc, problem) = crate::sync_engine::commits::head_or_legacy_doc(app.dir.path());
    assert_eq!(problem, None);
    doc.types.get("authenticator").copied()
}

#[test]
fn deleting_the_codes_while_sync_starts_stops_them_syncing_here() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (dir, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let on = serde_json::json!({
        "v": 1, "enabled": true, "folder": folder.path(), "deviceId": "dev-1"
    });
    std::fs::write(dir.path().join("sync.json"), on.to_string()).unwrap();
    let app = App::start_in(dir);
    let password = || Secret::new(PASSWORD);
    app.ask(Call::Create {
        password: password(),
    })
    .unwrap();
    app.ask(Call::Erase {
        password: password(),
    })
    .unwrap();
    until_sync_is_told(&app);
    assert_eq!(codes_sync_here(&app), Some(false));
    let by = std::time::Instant::now() + std::time::Duration::from_secs(60);
    crate::sync_engine::ui_bridge::shutdown_by(&app.app, by);
}
