//! Shared between the network panels on all displays. A run is always started
//! by the user, keeps running if the panel closes, and isn't persisted.
use crate::app::App;
use crate::jobs::Msg;
use crate::views::topic;
use smooth_platform::util;
use smooth_platform::web::speed::{self, Measurements, Problem};
use std::sync::{
    atomic::{AtomicBool, Ordering::Relaxed},
    Arc,
};

#[derive(Default)]
pub struct SpeedTest {
    pub values: Measurements,
    pub finished: Option<i64>,
    pub error: Option<Problem>,
    cancel: Option<Arc<AtomicBool>>,
}
pub enum Reply {
    Progress(Measurements),
    Done(Result<Measurements, Problem>),
}
impl SpeedTest {
    pub fn running(&self) -> bool {
        self.cancel.is_some()
    }
    pub fn stopping(&self) -> bool {
        self.cancel.as_ref().is_some_and(|c| c.load(Relaxed))
    }
    fn begin(&mut self) -> Option<Arc<AtomicBool>> {
        if self.running() {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *self = Self { cancel: Some(cancel.clone()), ..Default::default() };
        Some(cancel)
    }
    fn accept(&mut self, reply: Reply) {
        if !self.running() {
            return;
        }
        match reply {
            Reply::Progress(values) => {
                if !self.stopping() {
                    self.values = values;
                }
            }
            Reply::Done(result) => {
                if self.stopping() {
                    self.error = Some(Problem::Cancelled);
                    self.values = Default::default();
                } else {
                    match result {
                        Ok(done) => {
                            self.values = done;
                            self.finished = Some(util::now());
                        }
                        Err(e) => {
                            self.error = Some(e);
                            match self.values.phase {
                                speed::Phase::Download => self.values.download = None,
                                speed::Phase::Upload => self.values.upload = None,
                                _ => {}
                            }
                        }
                    }
                }
                self.cancel = None;
            }
        }
    }
}
impl App {
    pub fn start_speed_test(&mut self) {
        let Some(cancel) = self.st.speed_test.begin() else {
            return;
        };
        self.dirty |= topic::NET;
        let link = self.link.clone();
        util::thread("network-test", move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| speed::run(&cancel, |m| link.send(Msg::Speed(Reply::Progress(m)))))).unwrap_or(Err(Problem::Network));
            link.send(Msg::Speed(Reply::Done(result)));
        });
    }
    pub fn cancel_speed_test(&mut self) {
        if let Some(flag) = &self.st.speed_test.cancel {
            flag.store(true, Relaxed);
        }
        self.dirty |= topic::NET;
    }
    pub fn speed_reply(&mut self, reply: Reply) {
        self.st.speed_test.accept(reply);
        self.dirty |= topic::NET;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_wins_over_queued_progress_and_success_then_allows_restart() {
        let mut test = SpeedTest::default();
        let cancel = test.begin().unwrap();
        assert!(test.begin().is_none());
        cancel.store(true, Relaxed);
        let done = Measurements { latency: Some(15.), fraction: 1., ..Default::default() };
        test.accept(Reply::Progress(done));
        assert_eq!(test.values, Measurements::default());
        test.accept(Reply::Done(Ok(done)));
        assert_eq!(test.error, Some(Problem::Cancelled));
        assert!(test.finished.is_none() && !test.running());
        assert!(!test.begin().unwrap().load(Relaxed));
        test.accept(Reply::Done(Ok(done)));
        test.accept(Reply::Done(Err(Problem::Timeout)));
        assert!(test.error.is_none() && test.finished.is_some());
        assert_eq!(test.values, done);
    }
    #[test]
    fn failed_phase_discards_only_its_partial_result() {
        let mut test = SpeedTest::default();
        test.begin().unwrap();
        test.accept(Reply::Progress(Measurements { phase: speed::Phase::Upload, latency: Some(20.), download: Some(130.), upload: Some(2.), ..Default::default() }));
        test.accept(Reply::Done(Err(Problem::Network)));
        assert_eq!(test.values.download, Some(130.));
        assert_eq!(test.values.upload, None);
        assert!(test.begin().is_some() && test.error.is_none());
        assert_eq!(test.values, Measurements::default());
    }
}
