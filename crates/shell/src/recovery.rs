//! A profile-local marker keeps Windows in control until the user retries.
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum Restart {
    Stop,
    Retry,
    Safe,
}

pub fn after_exit(crashed: bool, uptime: Duration, retried: bool) -> Restart {
    if !crashed {
        Restart::Stop
    } else if retried || uptime <= Duration::from_secs(60) {
        Restart::Safe
    } else {
        Restart::Retry
    }
}

pub struct Marker(PathBuf);

impl Marker {
    pub fn current() -> Self {
        Self(smooth_platform::util::data_dir().join("safe-mode"))
    }

    pub fn armed(&self) -> bool {
        // An unreadable marker must also prevent takeover.
        !matches!(fs::symlink_metadata(&self.0), Err(e) if e.kind() == io::ErrorKind::NotFound)
    }

    pub fn arm(&self) -> io::Result<()> {
        if let Some(dir) = self.0.parent() {
            fs::create_dir_all(dir)?;
        }
        match fs::OpenOptions::new().write(true).create_new(true).open(&self.0) {
            Ok(file) => file.sync_all(),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(e),
        }
    }

    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.0) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_first_crash_after_a_stable_run_gets_a_normal_retry() {
        let early = Duration::from_secs(60);
        let stable = early + Duration::from_millis(1);
        assert_eq!(after_exit(false, stable, false), Restart::Stop);
        assert_eq!(after_exit(false, early, true), Restart::Stop);
        assert_eq!(after_exit(true, early, false), Restart::Safe);
        assert_eq!(after_exit(true, stable, false), Restart::Retry);
        assert_eq!(after_exit(true, stable, true), Restart::Safe);
    }

    #[test]
    fn marker_survives_an_interrupted_launch_until_cleared() {
        let path = std::env::temp_dir().join(format!("smooth-recovery-test-{}", std::process::id())).join("safe-mode");
        let marker = Marker(path.clone());
        marker.clear().unwrap();
        assert!(!marker.armed());
        marker.arm().unwrap();
        marker.arm().unwrap();
        assert!(Marker(path.clone()).armed());
        marker.clear().unwrap();
        marker.clear().unwrap();
        assert!(!Marker(path.clone()).armed());
        fs::remove_dir(path.parent().unwrap()).unwrap();
    }
}
