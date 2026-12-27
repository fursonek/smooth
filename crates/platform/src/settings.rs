//! What Windows can be set to: the list its own search uses, in the language of Windows, and the tasks of the control panel.
use crate::util::take;
use smooth_core::search::{self, Setting};
use std::collections::HashSet;
use windows::core::*;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const APP: &str = r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
const TASKS: &str = "shell:::{ED7BA470-8E54-465E-825C-99712043E01C}";

/// Takes a second or more: Windows looks every text up on its own. Nothing is found where a Windows keeps its list elsewhere.
pub fn all() -> Vec<Setting> {
    let mut seen = HashSet::new();
    let mut v = pages();
    v.extend(tasks().unwrap_or_default().into_iter().filter_map(|(id, i)| {
        let name = unsafe { i.GetDisplayName(SIGDN_NORMALDISPLAY).map(take).ok()? };
        Some(Setting { words: search::words(&name), name, page: id, whole: false })
    }));
    v.retain(|s| !s.name.is_empty() && seen.insert((s.name.clone(), s.page.clone())));
    v
}
fn pages() -> Vec<Setting> {
    let dir = std::env::var("SystemRoot").unwrap_or_default() + r"\ImmersiveControlPanel\Settings";
    // There is a list for each stage of a Windows still being rolled out. The longest knows the most.
    let list = std::fs::read_dir(dir).into_iter().flatten().flatten().max_by_key(|f| f.metadata().map_or(0, |m| m.len()));
    let xml = list.and_then(|f| std::fs::read_to_string(f.path()).ok()).unwrap_or_default();
    let read = |s: Setting| {
        let name = text(&s.name);
        Setting { words: search::words(&format!("{};{name}", text(&s.words))), name, ..s }
    };
    search::settings(&xml).into_iter().map(read).collect()
}
/// `@{package?ms-resource://…}` in the language of Windows.
fn text(from: &str) -> String {
    let mut b = [0u16; 2048];
    match unsafe { SHLoadIndirectString(&HSTRING::from(from), &mut b, None) } {
        Ok(()) => String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]),
        Err(_) => String::new(),
    }
}
/// The tasks of the control panel, each with its name in there.
fn tasks() -> Result<Vec<(String, IShellItem)>> {
    let mut out = vec![];
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(TASKS), None)?;
        let list: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let (mut one, mut n) = ([None], 0);
            if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                return Ok(out);
            }
            let Some(i) = one[0].take() else { continue };
            if let Ok(id) = i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) {
                out.push((take(id), i));
            }
        }
    }
}
pub fn open(page: &str) -> bool {
    if page.starts_with('{') {
        task(page).is_ok()
    } else {
        crate::util::run(APP, &format!("page={page}"), false)
    }
}

/// Windows does not find a task by its address, only in the list.
fn task(name: &str) -> Result<()> {
    let (_, item) = tasks()?.into_iter().find(|t| t.0 == name).ok_or(Error::from(E_INVALIDARG))?;
    unsafe {
        let id = SHGetIDListFromObject(&item)?;
        let mut how = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_IDLIST | SEE_MASK_NOASYNC, lpIDList: id as _, nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let r = ShellExecuteExW(&mut how);
        CoTaskMemFree(Some(id as _));
        r
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "opens a window of Windows"]
    fn a_task_opens() {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::util::thread("task", move || {
            // The environment variables of the user.
            tx.send(super::task("{37092408-D49C-451D-B56D-78B243DC475C}")).unwrap();
        });
        rx.recv().unwrap().unwrap();
    }
    #[test]
    #[ignore = "reads the settings of this Windows"]
    fn windows_has_a_list() {
        let (tx, rx) = std::sync::mpsc::channel();
        let t = std::time::Instant::now();
        crate::util::thread("settings", move || tx.send(super::all()).unwrap());
        let v = rx.recv().unwrap();
        println!("{} in {:?}, {} bytes", v.len(), t.elapsed(), v.iter().map(|s| s.name.len() + s.words.len() + s.page.len()).sum::<usize>());
        assert!(v.iter().any(|s| s.page == "SettingsPageAbout" && s.whole && !s.words.is_empty()));
        assert!(v.iter().any(|s| s.page.starts_with('{')));
    }
}
