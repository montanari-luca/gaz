use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_otp::{Cost, Draft, uri};
use parking_lot::Mutex;
use zeroize::Zeroizing;

use crate::authenticator::device_lock::{DeviceLock, DeviceRefusal, Readiness};
use crate::authenticator::files::Files;
use crate::authenticator::keeper::Keeper;
use crate::authenticator::marks::SystemMarkKeys;
use crate::clock::Clock;
use crate::secrets::SecretStore;

pub const PASSWORD: &str = "correct horse";
pub const CHEAP: Cost = Cost {
    memory: 19 * 1024,
    passes: 1,
    lanes: 1,
};
pub const GITHUB: &str = "https://github.com";

#[derive(Default)]
pub struct Fake {
    pub held: Mutex<Option<(String, Vec<u8>)>>,
    pub changed: Mutex<bool>,
    pub refuses: Mutex<Option<DeviceRefusal>>,
    pub before_open: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl DeviceLock for Fake {
    fn name(&self) -> &'static str {
        "Touch ID"
    }

    fn readiness(&self) -> Readiness {
        Readiness::Ready
    }

    fn seal(&self, key: &[u8; 32], vault: &str) -> Result<String, DeviceRefusal> {
        *self.held.lock() = Some((vault.to_owned(), key.to_vec()));
        *self.changed.lock() = false;
        Ok("sealed".to_owned())
    }

    fn open(&self, _: &str, vault: &str) -> Result<Zeroizing<Vec<u8>>, DeviceRefusal> {
        let first = self.before_open.lock().take();
        if let Some(first) = first {
            first();
        }
        if let Some(refusal) = *self.refuses.lock() {
            return Err(refusal);
        }
        if *self.changed.lock() {
            return Err(DeviceRefusal::Changed);
        }
        match &*self.held.lock() {
            Some((held, key)) if held == vault => Ok(Zeroizing::new(key.clone())),
            _ => Err(DeviceRefusal::Failed),
        }
    }

    fn forget(&self, vault: &str) {
        self.held.lock().take_if(|(held, _)| held == vault);
    }
}

pub struct Bench {
    pub dir: tempfile::TempDir,
    pub clock: Clock,
    pub passed: Arc<Mutex<Duration>>,
    pub fake: Arc<Fake>,
}

impl Bench {
    pub fn new() -> Bench {
        let clock = Clock::default();
        let start = Instant::now();
        let passed = Arc::new(Mutex::new(Duration::ZERO));
        let reading = passed.clone();
        clock.set(move || start + *reading.lock());
        Bench {
            dir: tempfile::tempdir().unwrap(),
            clock,
            passed,
            fake: Arc::default(),
        }
    }

    pub fn keeper(&self) -> Arc<Keeper> {
        Arc::new(self.started())
    }

    pub fn started(&self) -> Keeper {
        let keeper = Keeper::new(
            Box::new(Files::beside(self.dir.path())),
            Box::new(SystemMarkKeys(SecretStore::isolated(
                self.dir.path().to_path_buf(),
            ))),
            Some(self.fake.clone()),
            Box::new(self.clock.clone()),
            CHEAP,
        );
        keeper.load();
        keeper.check_device();
        keeper
    }

    pub fn made(&self) -> Arc<Keeper> {
        let keeper = self.keeper();
        keeper.create(PASSWORD, 1).unwrap();
        keeper
    }

    pub fn pass(&self, seconds: u64) {
        *self.passed.lock() += Duration::from_secs(seconds);
        self.clock.moved();
    }

    pub fn files(&self) -> String {
        let folder = self.dir.path().join("Authenticator");
        std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect()
    }
}

pub fn draft(issuer: &str) -> Draft {
    uri::parse(&format!(
        "otpauth://totp/{issuer}:me@example.com?secret=JBSWY3DPEHPK3PXP&issuer={issuer}"
    ))
    .unwrap()
}
