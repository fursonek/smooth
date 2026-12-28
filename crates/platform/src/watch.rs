//! Waiting for a folder or a registry key to change, without polling.
use crate::Post;
use std::path::Path;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE};
use windows::Win32::System::Registry::{RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, KEY_NOTIFY, KEY_READ, REG_NOTIFY_FILTER};
use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, INFINITE};

/// One place to wait on: a folder, or a key of the registry.
pub enum Source {
    Dir(HANDLE),
    Reg(HKEY, HANDLE, REG_NOTIFY_FILTER),
}
impl Source {
    pub fn dir(path: &Path, subtree: bool, filter: FILE_NOTIFY_CHANGE) -> Option<Source> {
        let h = unsafe { FindFirstChangeNotificationW(&HSTRING::from(path.as_os_str()), subtree, filter) }.ok()?;
        (!h.is_invalid()).then_some(Source::Dir(h))
    }
    pub fn reg(root: HKEY, path: &str, filter: REG_NOTIFY_FILTER) -> Option<Source> {
        unsafe {
            let mut key = HKEY::default();
            RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_NOTIFY | KEY_READ, &mut key).ok().ok()?;
            let Ok(event) = CreateEventW(None, false, false, None) else {
                let _ = RegCloseKey(key);
                return None;
            };
            let s = Source::Reg(key, event, filter);
            s.arm().then_some(s)
        }
    }
    fn handle(&self) -> HANDLE {
        match *self {
            Source::Dir(h) | Source::Reg(_, h, _) => h,
        }
    }
    fn arm(&self) -> bool {
        unsafe {
            match *self {
                Source::Dir(h) => FindNextChangeNotification(h).is_ok(),
                Source::Reg(key, event, filter) => RegNotifyChangeKeyValue(key, false, filter, Some(event), true).is_ok(),
            }
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            match *self {
                Source::Dir(h) => {
                    let _ = FindCloseChangeNotification(h);
                }
                Source::Reg(key, event, _) => {
                    // Cancel any pending notification on the key before closing its event handle.
                    let _ = RegCloseKey(key);
                    let _ = CloseHandle(event);
                }
            }
        }
    }
}

/// Wake on any change, again and again until the `stop` event is set. A change is left to settle for `settle`
/// before it is reported, so that whatever is being written has been written whole.
pub fn wait(mut sources: Vec<Source>, stop: Option<HANDLE>, settle: Duration, post: Post<()>) {
    while !sources.is_empty() {
        let mut handles: Vec<HANDLE> = sources.iter().map(Source::handle).collect();
        if let Some(s) = stop {
            handles.push(s);
        }
        let r = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if i >= sources.len() {
            break;
        }
        if !settle.is_zero() {
            std::thread::sleep(settle);
        }
        if !sources[i].arm() {
            sources.remove(i);
        }
        post(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};
    use windows::Win32::Storage::FileSystem::{FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE};
    use windows::Win32::System::Registry::{RegCreateKeyExW, RegDeleteTreeW, RegSetKeyValueW, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ};
    use windows::Win32::System::Registry::{REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME};
    use windows::Win32::System::Threading::SetEvent;

    fn watch(make: impl FnOnce() -> Vec<Source> + Send + 'static, settle: Duration) -> (Receiver<()>, Receiver<()>, HANDLE, std::thread::JoinHandle<()>) {
        let stop = unsafe { CreateEventW(None, true, false, None) }.unwrap();
        let stop_raw = stop.0 as isize;
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let handle = std::thread::spawn(move || {
            let sources = make();
            let _ = ready_tx.send(());
            let post: Post<()> = std::sync::Arc::new(move |()| {
                let _ = tx.send(());
            });
            wait(sources, Some(HANDLE(stop_raw as _)), settle, post);
        });
        (rx, ready_rx, stop, handle)
    }
    fn stop(rx: Receiver<()>, ready: Receiver<()>, stop: HANDLE, handle: std::thread::JoinHandle<()>) {
        unsafe {
            let _ = SetEvent(stop);
        }
        handle.join().unwrap();
        unsafe {
            let _ = CloseHandle(stop);
        }
        drop(rx);
        drop(ready);
    }

    #[test]
    fn a_directory_watcher_hears_a_file_being_written() {
        let dir = std::env::temp_dir().join(format!("smooth-watch-{}-dir", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let watched = dir.clone();
        let (rx, ready, stop_ev, handle) =
            watch(move || vec![Source::dir(&watched, false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE).unwrap()], Duration::ZERO);
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        let file = dir.join("picture.jpg");
        std::fs::write(&file, b"one").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "a new file notifies");
        while rx.try_recv().is_ok() {}
        std::fs::write(&file, b"two").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "writing to the file again notifies");
        stop(rx, ready, stop_ev, handle);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_registry_watcher_hears_a_value_being_set() {
        let path = format!(r"Software\smooth-watch-test-{}", std::process::id());
        let mut key = HKEY::default();
        let created =
            unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path.as_str()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_NOTIFY | KEY_READ | KEY_SET_VALUE, None, &mut key, None) };
        assert_eq!(created.0, 0, "a key for the test");
        unsafe {
            let _ = RegCloseKey(key);
        }
        let watched = path.clone();
        let (rx, ready, stop_ev, handle) = watch(move || vec![Source::reg(HKEY_CURRENT_USER, &watched, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET).unwrap()], Duration::ZERO);
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        let value: Vec<u16> = "changed".encode_utf16().chain([0]).collect();
        unsafe {
            let r = RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path.as_str()), &HSTRING::from("Picture"), REG_SZ.0, Some(value.as_ptr() as _), value.len() as u32 * 2);
            assert_eq!(r.0, 0, "a value in the key");
        }
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "setting a value notifies");
        stop(rx, ready, stop_ev, handle);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(path.as_str()));
        }
    }
}
