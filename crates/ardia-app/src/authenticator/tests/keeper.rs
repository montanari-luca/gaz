use ardia_authenticator::storage::Storage as _;
use ardia_ui::authenticator::{
    AuthenticatorProblem as Problem, DeviceUnlockState, LockAfter, Phase,
};

use super::bench::{Bench, GITHUB, PASSWORD, draft};
use crate::authenticator::device_lock::DeviceRefusal;
use crate::authenticator::files::Files;
use crate::authenticator::keeper::Offer;

#[test]
fn it_opens_only_with_its_password_and_keeps_accounts_across_a_restart() {
    let bench = Bench::new();
    let keeper = bench.keeper();
    assert_eq!(keeper.shown().phase, Phase::Missing);
    assert_eq!(keeper.create("short", 1), Err(Problem::WeakPassword));
    keeper.create(PASSWORD, 1).unwrap();
    assert_eq!(keeper.create(PASSWORD, 1), Err(Problem::Stopped));
    keeper.add(vec![draft("GitHub")], 2).unwrap();
    drop(keeper);

    let keeper = bench.keeper();
    assert_eq!(keeper.shown().phase, Phase::Locked);
    assert!(keeper.shown().accounts.is_empty());
    assert_eq!(keeper.unlock("wrong password"), Err(Problem::WrongPassword));
    keeper.unlock(PASSWORD).unwrap();
    let shown = keeper.shown();
    assert_eq!((shown.phase, shown.accounts.len()), (Phase::Open, 1));
    assert_eq!(
        keeper.code(&shown.accounts[0].id, 59).unwrap().text.len(),
        6
    );
}

#[test]
fn nothing_readable_reaches_the_disk() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.add(vec![draft("GitHub")], 2).unwrap();
    keeper.use_device(true).unwrap();
    let files = bench.files().to_lowercase();
    for word in ["github", "example.com", "jbswy3dpehpk3pxp", PASSWORD] {
        assert!(!files.contains(word), "{word}");
    }
}

#[test]
fn locking_takes_the_codes_away_and_idle_time_locks() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.add(vec![draft("GitHub")], 2).unwrap();
    let id = keeper.accounts().unwrap()[0].id.clone();
    bench.pass(299);
    assert!(!keeper.lock_if_idle());
    keeper.touch();
    bench.pass(299);
    assert!(!keeper.lock_if_idle());
    bench.pass(1);
    assert!(keeper.lock_if_idle());
    assert_eq!(keeper.shown().phase, Phase::Locked);
    assert!(keeper.code(&id, 59).is_none());
    assert_eq!(keeper.accounts().err(), Some(Problem::Locked));
    assert_eq!(
        keeper.add(vec![draft("Vercel")], 3).err(),
        Some(Problem::Locked)
    );
    assert_eq!(keeper.locks_at(), None);

    keeper.unlock(PASSWORD).unwrap();
    keeper.set_lock_after(LockAfter::OneMinute).unwrap();
    bench.pass(60);
    assert!(keeper.lock_if_idle());
}

#[test]
fn a_lock_during_an_unlock_wins() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.use_device(true).unwrap();
    keeper.lock();
    let other = keeper.clone();
    *bench.fake.before_open.lock() = Some(Box::new(move || {
        other.lock();
    }));
    assert_eq!(keeper.unlock_with_device(), Err(Problem::Locked));
    assert_eq!(keeper.shown().phase, Phase::Locked);
    keeper.unlock_with_device().unwrap();
    assert_eq!(keeper.shown().phase, Phase::Open);
}

#[test]
fn changed_fingerprints_turn_the_shortcut_off_until_the_password_is_typed() {
    let bench = Bench::new();
    let keeper = bench.made();
    let state = || keeper.shown().device.unwrap().state;
    assert_eq!(state(), DeviceUnlockState::Off);
    keeper.use_device(true).unwrap();
    assert_eq!(state(), DeviceUnlockState::On);
    keeper.lock();
    *bench.fake.refuses.lock() = Some(DeviceRefusal::Cancelled);
    assert_eq!(keeper.unlock_with_device(), Err(Problem::Cancelled));
    assert_eq!(state(), DeviceUnlockState::On);
    *bench.fake.refuses.lock() = None;
    *bench.fake.changed.lock() = true;
    assert_eq!(
        keeper.unlock_with_device(),
        Err(Problem::DeviceChanged("Touch ID"))
    );
    assert_eq!(state(), DeviceUnlockState::Changed);
    assert_eq!(
        keeper.unlock_with_device(),
        Err(Problem::DeviceRefused("Touch ID"))
    );
    keeper.unlock(PASSWORD).unwrap();
    assert_eq!(state(), DeviceUnlockState::On);
    keeper.lock();
    keeper.unlock_with_device().unwrap();
}

#[test]
fn wrong_passwords_slow_down_and_a_garbled_recovery_key_does_not_reset_that() {
    let bench = Bench::new();
    let keeper = bench.made();
    for _ in 0..5 {
        assert_eq!(keeper.unlock("wrong password"), Err(Problem::WrongPassword));
    }
    let waits = |seconds| Err(Problem::TooManyTries { seconds });
    assert_eq!(keeper.unlock(PASSWORD), waits(5));
    assert_eq!(keeper.recover("garbled", "another password", 3), waits(5));
    bench.pass(5);
    assert_eq!(
        keeper.recover("garbled", "another password", 3),
        Err(Problem::WrongRecoveryKey)
    );
    assert_eq!(keeper.unlock("wrong password"), Err(Problem::WrongPassword));
    assert_eq!(keeper.unlock(PASSWORD), waits(10));
    bench.pass(10);
    keeper.unlock(PASSWORD).unwrap();
    assert_eq!(keeper.unlock("wrong password"), Err(Problem::WrongPassword));
    keeper.unlock(PASSWORD).unwrap();
}

#[test]
fn a_recovery_key_sets_a_new_password_and_old_ones_stop_working() {
    let bench = Bench::new();
    let keeper = bench.keeper();
    let first = keeper.create(PASSWORD, 1).unwrap();
    keeper.add(vec![draft("GitHub")], 2).unwrap();
    keeper.lock();
    keeper.recover(&first, "another password", 3).unwrap();
    assert_eq!(keeper.accounts().unwrap().len(), 1);
    keeper.lock();
    assert_eq!(keeper.unlock(PASSWORD), Err(Problem::WrongPassword));
    keeper.unlock("another password").unwrap();
    let second = keeper.new_recovery_key("another password", 4).unwrap();
    keeper.lock();
    assert_eq!(
        keeper.recover(&first, PASSWORD, 5),
        Err(Problem::WrongRecoveryKey)
    );
    keeper.recover(&second, PASSWORD, 5).unwrap();
    keeper
        .change_password(PASSWORD, "a third password", 6)
        .unwrap();
    drop(keeper);
    let vault = bench.dir.path().join("Authenticator/vault.json");
    std::fs::write(&vault, "damaged").unwrap();
    let keeper = bench.keeper();
    assert_eq!(keeper.unlock(PASSWORD), Err(Problem::WrongPassword));
    keeper.unlock("a third password").unwrap();
}

#[test]
fn while_locked_it_knows_its_sites_without_naming_them() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.add(vec![draft("GitHub")], 2).unwrap();
    assert!(matches!(keeper.offer(GITHUB), Offer::Accounts(found) if found.len() == 1));
    drop(keeper);
    let keeper = bench.keeper();
    assert!(matches!(keeper.offer(GITHUB), Offer::Locked));
    for other in [
        "https://github.com.evil.test",
        "http://github.com",
        "https://example.com",
    ] {
        assert!(matches!(keeper.offer(other), Offer::Nothing), "{other}");
    }
    keeper.unlock(PASSWORD).unwrap();
    let id = keeper.accounts().unwrap()[0].id.clone();
    keeper.remove(&id).unwrap();
    keeper.lock();
    assert!(matches!(keeper.offer(GITHUB), Offer::Nothing));
}

#[test]
fn a_damaged_vault_is_never_replaced_by_itself() {
    let bench = Bench::new();
    drop(bench.made());
    let folder = bench.dir.path().join("Authenticator");
    for name in ["vault.json", "vault.json.bak"] {
        std::fs::write(folder.join(name), "damaged").unwrap();
    }
    let keeper = bench.keeper();
    assert_eq!(keeper.shown().phase, Phase::Damaged);
    assert_eq!(keeper.create(PASSWORD, 9), Err(Problem::Stopped));
    keeper.start_over().unwrap();
    assert_eq!(keeper.start_over(), Err(Problem::Stopped));
    assert_eq!(keeper.shown().phase, Phase::Missing);
    let kept = crate::state_files::kept_aside(&folder.join("vault.json"));
    assert_eq!(kept.len(), 1);
    keeper.create(PASSWORD, 9).unwrap();
}

#[test]
fn a_vault_from_a_newer_gaz_is_left_alone() {
    let bench = Bench::new();
    drop(bench.made());
    let path = bench.dir.path().join("Authenticator/vault.json");
    let newer = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\"version\": 1", "\"version\": 2");
    std::fs::write(&path, &newer).unwrap();
    let keeper = bench.keeper();
    assert_eq!(keeper.shown().phase, Phase::TooNew);
    assert_eq!(keeper.create(PASSWORD, 9), Err(Problem::Stopped));
    assert_eq!(keeper.unlock(PASSWORD), Err(Problem::Locked));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
}

#[test]
fn erasing_needs_the_password_and_leaves_no_file() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.use_device(true).unwrap();
    assert_eq!(keeper.erase("wrong password"), Err(Problem::WrongPassword));
    keeper.erase(PASSWORD).unwrap();
    assert_eq!(keeper.shown().phase, Phase::Missing);
    assert_eq!(bench.files(), "");
    assert!(bench.fake.held.lock().is_none());
}

#[test]
fn a_save_that_fails_changes_nothing() {
    let bench = Bench::new();
    let keeper = bench.made();
    let path = bench.dir.path().join("Authenticator/vault.json");
    let refusal = ardia_fs::durable::refuse_writes_to(&path);
    assert_eq!(
        keeper.add(vec![draft("GitHub")], 2).err(),
        Some(Problem::CouldNotSave)
    );
    assert_eq!(
        keeper.change_password(PASSWORD, "another password", 2),
        Err(Problem::CouldNotSave)
    );
    assert!(keeper.accounts().unwrap().is_empty());
    drop(refusal);
    keeper.lock();
    keeper.unlock(PASSWORD).unwrap();
    assert_eq!(keeper.add(vec![draft("GitHub")], 2).unwrap().ids.len(), 1);
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Unlock,
    Wrong,
    Touch,
    Lock,
    Add,
    Wait,
    Restart,
}

#[test]
fn every_order_of_five_steps_shows_codes_only_while_it_is_open() {
    const STEPS: [Step; 7] = [
        Step::Unlock,
        Step::Wrong,
        Step::Touch,
        Step::Lock,
        Step::Add,
        Step::Wait,
        Step::Restart,
    ];
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.add(vec![draft("GitHub")], 2).unwrap();
    let id = keeper.accounts().unwrap()[0].id.clone();
    keeper.use_device(true).unwrap();
    let sealed = bench.fake.held.lock().clone();
    let mut keeper = keeper;
    for order in 0..STEPS.len().pow(5) {
        keeper.lock();
        let (mut open, mut idle) = (false, 0);
        let mut left = order;
        for _ in 0..5 {
            let step = STEPS[left % STEPS.len()];
            left /= STEPS.len();
            match step {
                Step::Unlock => {
                    bench.fake.held.lock().clone_from(&sealed);
                    keeper.unlock_with_device().unwrap();
                    (open, idle) = (true, 0);
                }
                Step::Wrong => {
                    *bench.fake.held.lock() = None;
                    assert!(keeper.unlock_with_device().is_err());
                }
                Step::Touch => {
                    keeper.touch();
                    idle = 0;
                }
                Step::Lock => {
                    assert_eq!(keeper.lock(), open);
                    open = false;
                }
                Step::Add => {
                    let again = keeper.accounts().map(|accounts| accounts.len());
                    assert_eq!(again.is_ok(), open);
                }
                Step::Wait => {
                    bench.pass(150);
                    idle += 150;
                    assert_eq!(keeper.lock_if_idle(), open && idle >= 300);
                    open &= idle < 300;
                }
                Step::Restart if order % 97 == 0 => {
                    keeper = bench.keeper();
                    open = false;
                }
                Step::Restart => {}
            }
            assert_eq!(
                keeper.shown().phase == Phase::Open,
                open,
                "{order} {step:?}"
            );
            assert_eq!(keeper.code(&id, 59).is_some(), open, "{order} {step:?}");
            assert_eq!(keeper.shown().accounts.is_empty(), !open);
        }
    }
}

#[test]
fn turning_suggestions_off_forgets_which_sites_have_codes() {
    let bench = Bench::new();
    let keeper = bench.made();
    keeper.add(vec![draft("GitHub")], 2).unwrap();
    let marked = || {
        !Files::beside(bench.dir.path())
            .read_device()
            .marks
            .is_empty()
    };
    assert!(marked());
    keeper.set_offers(false).unwrap();
    assert!(!marked());
    keeper.add(vec![draft("Vercel")], 3).unwrap();
    assert!(!marked());
    keeper.lock();
    assert!(matches!(keeper.offer(GITHUB), Offer::Nothing));

    keeper.set_offers(true).unwrap();
    assert!(matches!(keeper.offer(GITHUB), Offer::Nothing));
    keeper.unlock(PASSWORD).unwrap();
    keeper.lock();
    assert!(matches!(keeper.offer(GITHUB), Offer::Locked));
}

#[test]
fn time_spent_asleep_counts_towards_locking() {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime};
    static MINUTES: AtomicU64 = AtomicU64::new(1_000);
    let wall = || {
        let minutes = MINUTES.load(Ordering::Relaxed);
        SystemTime::UNIX_EPOCH + Duration::from_secs(minutes * 60)
    };
    let bench = Bench::new();
    bench.clock.set_wall(wall);
    let keeper = bench.keeper();
    keeper.create(PASSWORD, 1).unwrap();
    MINUTES.store(500, Ordering::Relaxed);
    assert!(!keeper.lock_if_idle());
    keeper.touch();
    MINUTES.store(504, Ordering::Relaxed);
    assert!(!keeper.lock_if_idle());
    MINUTES.store(505, Ordering::Relaxed);
    assert!(keeper.lock_if_idle());
    assert_eq!(keeper.shown().phase, Phase::Locked);
}
