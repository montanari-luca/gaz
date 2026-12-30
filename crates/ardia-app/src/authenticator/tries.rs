use std::time::{Duration, Instant};

use ardia_ui::authenticator::AuthenticatorProblem as Problem;

const FREE: u32 = 5;
const LONGEST_WAIT: Duration = Duration::from_secs(300);

#[derive(Default)]
pub struct Tries {
    wrong: u32,
    wait_until: Option<Instant>,
}

fn wait_after(wrong: u32) -> Option<Duration> {
    let extra = wrong.checked_sub(FREE)?;
    Some(Duration::from_secs(5u64 << extra.min(6)).min(LONGEST_WAIT))
}

impl Tries {
    pub fn begin(&mut self, now: Instant) -> Result<(), Problem> {
        if let Some(until) = self.wait_until.filter(|until| *until > now) {
            let left = until.saturating_duration_since(now);
            return Err(Problem::TooManyTries {
                seconds: left.as_secs().max(1),
            });
        }
        self.wrong += 1;
        self.wait_until = wait_after(self.wrong).map(|wait| now + wait);
        Ok(())
    }

    pub fn forgive(&mut self) {
        self.wrong = self.wrong.saturating_sub(1);
        self.wait_until = None;
    }
}
