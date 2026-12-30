use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use ardia_engine::{BrowserEngine, MockBrowserEngine};
use ardia_ui::authenticator::{
    AuthenticatorAnswer as Answer, AuthenticatorCall as Call, AuthenticatorProblem as Problem,
    NewAccount, Phase, Secret,
};
use ardia_ui::host_data::HostTopics;
use parking_lot::Mutex;

use super::bench::PASSWORD;
use crate::coordinator::{AppCoordinator, CoordinatorConfig, ShellEffect};

const PATIENCE: Duration = Duration::from_secs(30);
const A_FRESH_CODE: Duration = Duration::from_secs(1_800_000_000);

pub(super) struct App {
    pub app: Arc<AppCoordinator>,
    pub mock: Arc<MockBrowserEngine>,
    passed: Arc<Mutex<Duration>>,
    pub dir: tempfile::TempDir,
}

impl App {
    pub fn start() -> App {
        App::start_in(tempfile::tempdir().unwrap())
    }

    pub fn start_in(dir: tempfile::TempDir) -> App {
        let store = Arc::new(crate::test_fixtures::fresh_store(
            ardia_state::ids::IdGen::with_launch("authenticator-app"),
        ));
        let mock = Arc::new(MockBrowserEngine::started());
        let engine: Arc<dyn BrowserEngine> = mock.clone();
        let config = CoordinatorConfig {
            data_dir: Some(dir.path().to_path_buf()),
            scratch: true,
            ..CoordinatorConfig::default()
        };
        let app = AppCoordinator::new(store, engine, config);
        let passed = Arc::new(Mutex::new(Duration::ZERO));
        let (start, reading) = (Instant::now(), passed.clone());
        app.set_clock(move || start + *reading.lock());
        let reading = passed.clone();
        app.clock()
            .set_wall(move || SystemTime::UNIX_EPOCH + A_FRESH_CODE + *reading.lock());
        app.set_waker(|| {});
        app.start();
        App {
            app,
            mock,
            passed,
            dir,
        }
    }

    pub fn until<T>(&self, what: &str, mut found: impl FnMut(&AppCoordinator) -> Option<T>) -> T {
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            self.app.pump();
            self.app.poll_parked();
            if let Some(found) = found(&self.app) {
                return found;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("{what} never happened");
    }

    pub fn ask(&self, call: Call) -> Result<Answer, Problem> {
        let mut reply = self.app.authenticator_call(call);
        self.until("an answer", |_| reply.try_recv().ok().flatten())
    }

    pub fn phase(&self) -> Phase {
        self.app.authenticator_view().unwrap().phase
    }

    pub fn pass(&self, time: Duration) {
        *self.passed.lock() += time;
        self.app.clock().moved();
    }

    pub fn with_a_code() -> (App, String) {
        let app = App::start();
        let password = Secret::new(PASSWORD);
        assert!(matches!(
            app.ask(Call::Create { password }),
            Ok(Answer::RecoveryKey(_))
        ));
        let new = NewAccount {
            issuer: "GitHub".to_owned(),
            key: Secret::new("JBSWY3DPEHPK3PXP"),
            ..NewAccount::default()
        };
        let Ok(Answer::Added { ids, .. }) = app.ask(Call::Add(new)) else {
            panic!("not added");
        };
        (app, ids[0].clone())
    }

    fn secrets(&self) -> Vec<ShellEffect> {
        self.app
            .take_effects()
            .into_iter()
            .filter(|effect| {
                matches!(
                    effect,
                    ShellEffect::CopySecret(_) | ShellEffect::ClearCopiedSecret(_)
                )
            })
            .collect()
    }
}

#[test]
fn it_locks_by_itself_once_nobody_has_used_it_for_a_while() {
    let (app, id) = App::with_a_code();
    assert!(app.app.authenticator_code(&id).is_some());
    app.pass(Duration::from_secs(4 * 60));
    app.app.touch_authenticator();
    app.pass(Duration::from_secs(4 * 60));
    app.app.pump();
    app.app.poll_parked();
    assert_eq!(app.phase(), Phase::Open);

    let told = Arc::new(AtomicUsize::new(0));
    let heard = told.clone();
    let _listening = app
        .app
        .signal
        .subscribe(HostTopics::AUTHENTICATOR, move |_| {
            heard.fetch_add(1, Ordering::Relaxed);
        });
    app.pass(Duration::from_secs(61));
    assert!(app.app.authenticator_code(&id).is_none());
    app.until("locking", |_| (app.phase() == Phase::Locked).then_some(()));
    assert_eq!(told.load(Ordering::Relaxed), 1);
    assert!(app.app.authenticator_view().unwrap().entries.is_empty());
}

#[test]
fn it_still_locks_by_itself_after_being_opened_a_second_time() {
    let (app, _) = App::with_a_code();
    app.app.lock_authenticator();
    app.until("locking", |_| (app.phase() == Phase::Locked).then_some(()));
    let password = Secret::new(PASSWORD);
    app.ask(Call::Unlock { password }).unwrap();
    assert_eq!(app.phase(), Phase::Open);
    app.pass(Duration::from_secs(5 * 60 + 1));
    app.until("locking again", |_| {
        (app.phase() == Phase::Locked).then_some(())
    });
}

#[test]
fn a_copied_code_is_cleared_after_half_a_minute_unless_another_was_copied() {
    let (app, id) = App::with_a_code();
    app.app.take_effects();
    assert!(app.app.copy_authenticator_code(&id));
    assert!(matches!(
        app.secrets().as_slice(),
        [ShellEffect::CopySecret(_)]
    ));
    app.pass(Duration::from_secs(20));
    app.app.copy_authenticator_secret(Secret::new("second"));
    app.pass(Duration::from_secs(20));
    app.app.pump();
    app.app.poll_parked();
    assert!(matches!(
        app.secrets().as_slice(),
        [ShellEffect::CopySecret(_)]
    ));
    app.pass(Duration::from_secs(11));
    let mut seen = Vec::new();
    app.until("clearing", |_| {
        seen.extend(app.secrets());
        (!seen.is_empty()).then_some(())
    });
    assert_eq!(
        seen,
        [ShellEffect::ClearCopiedSecret(Secret::new("second"))]
    );
}

#[test]
fn a_locked_authenticator_copies_nothing() {
    let (app, id) = App::with_a_code();
    app.app.lock_authenticator();
    app.app.take_effects();
    assert!(!app.app.copy_authenticator_code(&id));
    assert!(app.secrets().is_empty());
}
