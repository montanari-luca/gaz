use std::sync::Arc;
use std::time::Instant;

use parking_lot::{Condvar, Mutex};

#[derive(Clone, Default)]
pub(crate) struct Unwritten(Arc<(Mutex<usize>, Condvar)>);

#[must_use]
pub(crate) struct ToWrite(Unwritten);

impl Unwritten {
    pub(crate) fn one(&self) -> ToWrite {
        *self.0.0.lock() += 1;
        ToWrite(self.clone())
    }

    pub(crate) fn none_left_by(&self, deadline: Instant) -> bool {
        let (left, written) = &*self.0;
        let mut left = left.lock();
        while *left > 0 {
            if written.wait_until(&mut left, deadline).timed_out() {
                return *left == 0;
            }
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn left(&self) -> usize {
        *self.0.0.lock()
    }
}

impl Drop for ToWrite {
    fn drop(&mut self) {
        let (left, written) = &*self.0.0;
        let mut left = left.lock();
        *left -= 1;
        if *left == 0 {
            written.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
    use std::time::Duration;

    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Request {
        Asked,
        Answered,
        BeingWritten,
        Over,
    }

    struct Served {
        at: Request,
        unwritten: Unwritten,
        answers: SyncSender<ToWrite>,
        asker: Option<Receiver<ToWrite>>,
        writing: Option<ToWrite>,
    }

    impl Served {
        fn new(unwritten: &Unwritten) -> Self {
            let (answers, receiver) = sync_channel(1);
            Self {
                at: Request::Asked,
                unwritten: unwritten.clone(),
                answers,
                asker: Some(receiver),
                writing: None,
            }
        }

        fn step(&mut self, gives_up: bool) {
            self.at = match (self.at, gives_up) {
                (Request::Asked, false) => {
                    let _ = self.answers.send(self.unwritten.one());
                    Request::Answered
                }
                (Request::Answered, false) => {
                    self.writing = Some(self.asker.as_ref().unwrap().try_recv().unwrap());
                    Request::BeingWritten
                }
                (Request::Asked, true) => {
                    self.asker = None;
                    let _ = self.answers.send(self.unwritten.one());
                    Request::Over
                }
                (Request::Answered, true) => {
                    self.asker = None;
                    Request::Over
                }
                (Request::BeingWritten | Request::Over, _) => {
                    self.writing = None;
                    Request::Over
                }
            };
        }

        fn is_owed(&self) -> bool {
            matches!(self.at, Request::Answered | Request::BeingWritten)
        }
    }

    #[test]
    fn a_quit_waits_exactly_while_an_answer_is_ready_and_not_yet_written() {
        const REQUESTS: usize = 3;
        const STEPS: u32 = 7;
        let choices = REQUESTS * 2;
        for order in 0..choices.pow(STEPS) {
            let unwritten = Unwritten::default();
            let mut served: Vec<_> = (0..REQUESTS).map(|_| Served::new(&unwritten)).collect();
            let mut rest = order;
            for _ in 0..STEPS {
                let choice = rest % choices;
                rest /= choices;
                served[choice / 2].step(choice % 2 == 1);
                let owed = served.iter().filter(|one| one.is_owed()).count();
                assert_eq!(unwritten.left(), owed, "order {order}");
                assert_eq!(unwritten.none_left_by(Instant::now()), owed == 0);
            }
            drop(served);
            assert_eq!(unwritten.left(), 0, "order {order}");
        }
    }

    #[test]
    fn a_waiting_quit_goes_on_as_soon_as_the_last_answer_is_written() {
        let unwritten = Unwritten::default();
        let (first, last) = (unwritten.one(), unwritten.one());
        let quit = std::thread::spawn(move || {
            unwritten.none_left_by(Instant::now() + Duration::from_secs(60))
        });
        drop(first);
        assert!(!quit.is_finished());
        drop(last);
        assert!(quit.join().unwrap());
    }
}
