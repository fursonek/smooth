//! Updates of Windows and of the programs on this computer. Looking for them is open to everybody. Those of Windows are installed by an
//! administrator, those of programs by the package manager of Windows, which asks for itself.
use smooth_core::updates::{self, App, End};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::{E_FAIL, VARIANT_BOOL};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::System::UpdateAgent::*;
use windows::Win32::System::Variant::VARIANT;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    /// Its id and the number of its version.
    pub id: String,
    pub title: String,
    pub size: u64,
    /// Windows leaves it to the user.
    pub optional: bool,
    pub driver: bool,
}
/// One that was installed: when, in seconds since 1970, and whether that went well.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Past {
    pub title: String,
    pub at: i64,
    pub ok: bool,
}

/// The first also finds what Windows only offers. Not every Windows understands it.
const WANTED: [&str; 2] =
    ["(IsInstalled=0 and IsHidden=0 and DeploymentAction='Installation') or (IsInstalled=0 and IsHidden=0 and DeploymentAction='OptionalInstallation')", "IsInstalled=0 and IsHidden=0"];

fn session() -> Result<IUpdateSession> {
    unsafe {
        let s: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_ALL)?;
        s.SetClientApplicationID(&BSTR::from("Smooth"))?;
        Ok(s)
    }
}
fn id(u: &IUpdate) -> Result<String> {
    unsafe {
        let i = u.Identity()?;
        Ok(format!("{}.{}", i.UpdateID()?, i.RevisionNumber()?))
    }
}
fn search(s: &IUpdateSession, online: bool) -> Result<Vec<IUpdate>> {
    unsafe {
        let f = s.CreateUpdateSearcher()?;
        f.SetOnline(VARIANT_BOOL::from(online))?;
        let r = f.Search(&BSTR::from(WANTED[0])).or_else(|_| f.Search(&BSTR::from(WANTED[1])))?;
        if ![orcSucceeded, orcSucceededWithErrors].contains(&r.ResultCode()?) {
            return Err(E_FAIL.into());
        }
        let all = r.Updates()?;
        (0..all.Count()?).map(|i| all.get_Item(i)).collect()
    }
}
/// Why it did not work, for those who do not know the numbers.
fn reason(e: &Error) -> String {
    match e.code().0 as u32 {
        0x8024402c | 0x80072ee7 | 0x80072efd | 0x80072ee2 | 0x8024401c | 0x80072f8f => "No connection to Windows Update".into(),
        0x80070422 | 0x8024001e => "Windows Update is switched off on this computer".into(),
        0x80240016 => "Another installation is under way".into(),
        0x8024002e => "This computer gets its updates from an organisation".into(),
        c => format!("Windows Update says 0x{c:08X}"),
    }
}
/// What is there to install. Takes up to a minute.
pub fn look() -> std::result::Result<Vec<Update>, String> {
    let read = |u: &IUpdate| -> Result<Update> {
        unsafe {
            let optional = u.cast::<IUpdate3>().and_then(|u| u.BrowseOnly()).is_ok_and(|b| b.as_bool());
            let size = u.MaxDownloadSize()?.Anonymous2.Lo64;
            Ok(Update { id: id(u)?, title: u.Title()?.to_string(), size, optional, driver: u.Type()? == utDriver })
        }
    };
    let all = session().and_then(|s| search(&s, true)).map_err(|e| reason(&e))?;
    let mut all: Vec<Update> = all.iter().filter_map(|u| read(u).ok()).collect();
    all.sort_by_key(|u| (u.optional, u.driver));
    Ok(all)
}
/// What was installed last, without the lists of viruses that come several times a day.
pub fn history() -> Vec<Past> {
    let read = || -> Result<Vec<Past>> {
        unsafe {
            let f = session()?.CreateUpdateSearcher()?;
            let n = f.GetTotalHistoryCount()?.min(200);
            if n == 0 {
                return Ok(vec![]);
            }
            let all = f.QueryHistory(0, n)?;
            let mut out = vec![];
            for i in 0..all.Count()? {
                let e = all.get_Item(i)?;
                let title = e.Title()?.to_string();
                if title.is_empty() || updates::is_signatures(&title) || e.Operation()? != uoInstallation {
                    continue;
                }
                // Those from the Store have its number in front, and come by themselves.
                let store = title.split_once('-').is_some_and(|(n, _)| n.len() == 12 && n.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
                if store || out.iter().any(|p: &Past| p.title == title) {
                    continue;
                }
                // Days since the end of 1899.
                let at = ((e.Date()? - 25569.0) * 86400.0).round() as i64;
                out.push(Past { title, at, ok: [orcSucceeded, orcSucceededWithErrors].contains(&e.ResultCode()?) });
                if out.len() == 5 {
                    break;
                }
            }
            Ok(out)
        }
    };
    read().unwrap_or_default()
}
/// Windows has to start again before it is done.
pub fn wants_restart() -> bool {
    unsafe { CoCreateInstance::<_, ISystemInformation>(&SystemInformation, None, CLSCTX_ALL).and_then(|s| s.RebootRequired()) }.is_ok_and(|b| b.as_bool())
}

#[implement(IDownloadProgressChangedCallback, IDownloadCompletedCallback, IInstallationProgressChangedCallback, IInstallationCompletedCallback)]
struct Deaf;
impl IDownloadProgressChangedCallback_Impl for Deaf_Impl {
    fn Invoke(&self, _: Ref<IDownloadJob>, _: Ref<IDownloadProgressChangedCallbackArgs>) -> Result<()> {
        Ok(())
    }
}
impl IDownloadCompletedCallback_Impl for Deaf_Impl {
    fn Invoke(&self, _: Ref<IDownloadJob>, _: Ref<IDownloadCompletedCallbackArgs>) -> Result<()> {
        Ok(())
    }
}
impl IInstallationProgressChangedCallback_Impl for Deaf_Impl {
    fn Invoke(&self, _: Ref<IInstallationJob>, _: Ref<IInstallationProgressChangedCallbackArgs>) -> Result<()> {
        Ok(())
    }
}
impl IInstallationCompletedCallback_Impl for Deaf_Impl {
    fn Invoke(&self, _: Ref<IInstallationJob>, _: Ref<IInstallationCompletedCallbackArgs>) -> Result<()> {
        Ok(())
    }
}

/// Needs an administrator. Installs what was chosen, and says how far it is.
pub fn install(ids: &[String], say: &mut dyn FnMut(&str)) -> std::result::Result<(), String> {
    let mut work = || -> Result<Vec<String>> {
        unsafe {
            say("Getting ready…");
            let s = session()?;
            let chosen = |online| -> Result<Vec<IUpdate>> { Ok(search(&s, online)?.into_iter().filter(|u| id(u).is_ok_and(|i| ids.contains(&i))).collect()) };
            let mut all = chosen(false).unwrap_or_default();
            if all.len() < ids.len() {
                all = chosen(true)?;
            }
            let list: IUpdateCollection = CoCreateInstance(&UpdateCollection, None, CLSCTX_ALL)?;
            for u in &all {
                if !u.EulaAccepted()?.as_bool() {
                    u.AcceptEula()?;
                }
                list.Add(u)?;
            }
            if all.is_empty() {
                return Ok(vec!["They are no longer offered. Look again".into()]);
            }
            let none = VARIANT::default();
            let wait = || std::thread::sleep(Duration::from_millis(500));
            let d = s.CreateUpdateDownloader()?;
            d.SetUpdates(&list)?;
            let deaf: IDownloadProgressChangedCallback = Deaf.into();
            let job = d.BeginDownload(&deaf, &deaf.cast::<IDownloadCompletedCallback>()?, &none)?;
            while !job.IsCompleted()?.as_bool() {
                say(&format!("Downloading, {} %", job.GetProgress()?.PercentComplete()?));
                wait();
            }
            d.EndDownload(&job)?;
            let here: IUpdateCollection = CoCreateInstance(&UpdateCollection, None, CLSCTX_ALL)?;
            let mut wrong = vec![];
            for u in &all {
                if u.IsDownloaded()?.as_bool() {
                    here.Add(u)?;
                } else {
                    wrong.push(u.Title()?.to_string());
                }
            }
            if here.Count()? == 0 {
                return Ok(vec!["The download did not work".into()]);
            }
            let i = s.CreateUpdateInstaller()?;
            i.SetUpdates(&here)?;
            let deaf: IInstallationProgressChangedCallback = Deaf.into();
            let job = i.BeginInstall(&deaf, &deaf.cast::<IInstallationCompletedCallback>()?, &none)?;
            while !job.IsCompleted()?.as_bool() {
                say(&format!("Installing, {} %", job.GetProgress()?.PercentComplete()?));
                wait();
            }
            let r = i.EndInstall(&job)?;
            for n in 0..here.Count()? {
                if r.GetUpdateResult(n)?.ResultCode()? != orcSucceeded {
                    wrong.push(here.get_Item(n)?.Title()?.to_string());
                }
            }
            Ok(wrong)
        }
    };
    match work() {
        Ok(wrong) if wrong.is_empty() => Ok(()),
        Ok(wrong) => Err(wrong.join(", ")),
        Err(e) => Err(reason(&e)),
    }
}

// ---- Programs ----

fn winget(args: &[&str]) -> Option<Command> {
    let exe = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\winget.exe");
    // It is a link of a kind that `is_file` does not follow.
    exe.symlink_metadata().ok()?;
    let mut c = Command::new(exe);
    c.args(args).arg("--disable-interactivity").stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0);
    Some(c)
}
const MISSING: &str = "winget is missing. It comes with App Installer from the Microsoft Store";
/// Programs with a newer version, also those that do not say which one they have.
pub fn apps() -> std::result::Result<Vec<App>, String> {
    let list = |more: &[&str]| {
        let out = winget(&[&["upgrade", "--include-unknown"], more].concat()).ok_or(MISSING)?.output().map_err(|e| e.to_string())?;
        Ok::<_, String>((updates::apps(&String::from_utf8_lossy(&out.stdout)), out.status.code().unwrap_or(1) as u32))
    };
    let (all, code) = list(&[])?;
    // No update is no mistake. And the Store has terms of its own: who has not agreed to them still gets the rest.
    if !all.is_empty() || [0, 0x8a15002b, 0x8a150014].contains(&code) {
        return Ok(all);
    }
    match list(&["--source", "winget"])? {
        (all, c) if !all.is_empty() || c == 0 || c == 0x8a15002b => Ok(all),
        (_, c) => Err(format!("winget could not look for updates (0x{c:08X})")),
    }
}
/// Update one of them. Its installer may ask for the rights of an administrator.
pub fn update(id: &str) -> End {
    let args = ["upgrade", "--id", id, "--exact", "--include-unknown", "--silent", "--accept-package-agreements", "--accept-source-agreements"];
    let Some(mut c) = winget(&args) else { return End::Failed(MISSING.into()) };
    match c.stdout(Stdio::null()).stderr(Stdio::null()).status() {
        Ok(s) => updates::end(s.code().unwrap_or(1)),
        Err(e) => End::Failed(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn com() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
    }
    /// Look and change nothing: `cargo test -p smooth-platform real_updates -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn looks_for_real_updates() {
        com();
        let t = std::time::Instant::now();
        let u = unsafe { session().unwrap().CreateUpdateSearcher().unwrap().Search(&BSTR::from(WANTED[0])) };
        println!("first question understood: {:?}", u.map(drop));
        println!("{:#?} {:?}\nrestart {}\n{:#?}", look(), t.elapsed(), wants_restart(), history());
    }
    #[test]
    #[ignore]
    fn lists_real_updates_of_programs() {
        println!("{:#?}", apps());
    }
}
