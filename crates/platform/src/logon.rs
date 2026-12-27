//! A task that starts the program as soon as the user has signed in. It belongs to the user and needs no
//! administrator.
use std::path::Path;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;

fn var(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}
/// All users have their tasks in one folder.
fn name() -> BSTR {
    BSTR::from(format!("Smooth {}", var("USERNAME")))
}
fn folder() -> Result<ITaskFolder> {
    unsafe {
        // Whoever calls may have done this already, in either way.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_ALL)?;
        let no = VARIANT::default();
        s.Connect(&no, &no, &no, &no)?;
        s.GetFolder(&BSTR::from("\\"))
    }
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
/// Left alone, Windows would not start it on battery, end it after three days, and give it and everything started
/// from it less of the processor than others.
fn xml(user: &str, exe: &str, arg: &str) -> String {
    let (user, exe) = (escape(user), escape(exe));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?><Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\
        <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>\
        <Principals><Principal id=\"Author\"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\
        <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\
        <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>\
        <Actions Context=\"Author\"><Exec><Command>{exe}</Command><Arguments>{arg}</Arguments></Exec></Actions></Task>"
    )
}

pub fn set(exe: &Path, arg: &str) -> Result<()> {
    let x = xml(&format!("{}\\{}", var("USERDOMAIN"), var("USERNAME")), &exe.to_string_lossy(), arg);
    let no = VARIANT::default();
    unsafe { folder()?.RegisterTask(&name(), &BSTR::from(x), TASK_CREATE_OR_UPDATE.0, &no, &no, TASK_LOGON_INTERACTIVE_TOKEN, &no) }.map(|_| ())
}
/// Whether there is a task for this program. One that somebody has switched off counts: it is to stay that way.
pub fn is_set(exe: &Path) -> bool {
    let read = || unsafe {
        let t = folder()?.GetTask(&name())?;
        Ok::<_, Error>(t.Xml()?.to_string().contains(&format!("<Command>{}</Command>", escape(&exe.to_string_lossy()))))
    };
    read().unwrap_or(false)
}
pub fn remove() {
    let _ = folder().and_then(|f| unsafe { f.DeleteTask(&name(), 0) });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_path_cannot_break_the_task() {
        let x = xml(r"PC\a&b", r"C:\R&D\smooth.exe", "--startup");
        assert!(x.contains(r"<Command>C:\R&amp;D\smooth.exe</Command>") && x.contains(r"<UserId>PC\a&amp;b</UserId>"));
    }
}
