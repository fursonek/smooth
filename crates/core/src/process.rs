//! Match the process shown in the memory panel with the one being confirmed.

/// Captured along with the displayed memory value. Never resolve a moving
/// row index or terminate a newly started process that reused the PID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instance {
    pub pid: u32,
    pub created: u64,
    pub memory: u64,
}

pub fn ordinary_app(exe: &str, windows: &str, own: &str) -> bool {
    !windows.is_empty() && !own.is_empty() && !exe.is_empty() && !exe.eq_ignore_ascii_case(own) && !exe.to_ascii_lowercase().starts_with(&format!("{}\\", windows.to_ascii_lowercase()))
}

impl Instance {
    pub fn matches(self, created: u64, expected: &str, actual: &str) -> bool {
        self.created != 0 && self.created == created && !expected.is_empty() && expected.eq_ignore_ascii_case(actual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_pid_or_changed_image_cannot_match() {
        let p = Instance { pid: 55, created: 99, memory: 1 };
        assert!(p.matches(99, "X.exe", "x.exe"));
        assert!(!p.matches(100, "X.exe", "x.exe"));
        assert!(!p.matches(99, "X.exe", "Y.exe"));
        assert!(!Instance { created: 0, ..p }.matches(0, "X.exe", "X.exe"));
        assert!(!ordinary_app(r"C:\Windows\System32\host.exe", r"C:\WINDOWS", "smooth.exe"));
        assert!(!ordinary_app("Smooth.exe", r"C:\WINDOWS", "smooth.exe"));
        assert!(!ordinary_app("app.exe", "", "smooth.exe"));
        assert!(ordinary_app(r"C:\Apps\app.exe", r"C:\Windows", "smooth.exe"));
    }
}
