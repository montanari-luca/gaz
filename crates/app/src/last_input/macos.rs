use std::time::Duration;

pub fn since_last_input() -> Option<Duration> {
    let seconds = super::control_signals::seconds_since_input()?;
    Duration::try_from_secs_f64(seconds).ok()
}
