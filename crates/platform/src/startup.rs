//! Starting when the user signs in, by a scheduled task. The usual list in the registry comes later: Explorer takes its programs one
//! after the other and may wait half a minute for a single one. Whoever has asked for the taskbar by then stays with Explorer's.
use windows::core::*;
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameSamCompatible};
use windows::Win32::System::Com::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;

/// The user with the domain or the computer, as in `DESK\Ann`.
fn user() -> Result<String> {
    let (mut b, mut n) = ([0u16; 512], 512u32);
    if unsafe { GetUserNameExW(NameSamCompatible, Some(PWSTR(b.as_mut_ptr())), &mut n) } {
        Ok(crate::util::text(&b))
    } else {
        Err(Error::from_thread())
    }
}
/// All users of a computer share the list, and nobody may change the task of another.
fn title(name: &str, user: &str) -> BSTR {
    format!("{name} ({})", user.replace('\\', " ")).into()
}
fn folder() -> Result<ITaskFolder> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        s.Connect(&none, &none, &none, &none)?;
        s.GetFolder(&BSTR::from("\\"))
    }
}

fn describe(user: &str, exe: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (user, exe) = (esc(user), esc(exe));
    // Without these settings a task waits for mains power, ends after three days, and runs slower than a program started by hand.
    format!(
        r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<Triggers><LogonTrigger><UserId>{user}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="user"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>
<Actions Context="user"><Exec><Command>"{exe}"</Command></Exec></Actions>
</Task>"#
    )
}

/// Start this program whenever the user signs in. Needs no administrator, but a company may forbid it.
pub fn add(name: &str, exe: &str) -> Result<()> {
    let (user, none) = (user()?, VARIANT::default());
    unsafe { folder()?.RegisterTask(&title(name, &user), &describe(&user, exe).into(), TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, &none)? };
    Ok(())
}
pub fn remove(name: &str) -> Result<()> {
    unsafe { folder()?.DeleteTask(&title(name, &user()?), 0) }
}
/// What such a task starts, if there is one and it is switched on.
pub fn command(name: &str) -> Option<String> {
    let read = || unsafe {
        let task = folder()?.GetTask(&title(name, &user()?))?;
        let first: IExecAction = task.Definition()?.Actions()?.get_Item(1)?.cast()?;
        let mut path = BSTR::new();
        first.Path(&mut path)?;
        Result::Ok(task.Enabled()?.as_bool().then(|| path.to_string()))
    };
    read().ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_name_fits_into_the_description() {
        let d = describe(r"DESK\Tom & Ann", r"C:\Users\Tom & Ann\smooth.exe");
        assert_eq!(d.matches(r"<UserId>DESK\Tom &amp; Ann</UserId>").count(), 2);
        assert!(d.contains(r#"<Command>"C:\Users\Tom &amp; Ann\smooth.exe"</Command>"#));
        assert_eq!(title("Smooth", r"DESK\Ann").to_string(), "Smooth (DESK Ann)", "a backslash would be a folder");
    }
    #[test]
    #[ignore = "writes to the task list of Windows"]
    fn a_task_comes_and_goes() {
        let name = "Smooth test";
        assert_eq!(command(name), None);
        add(name, r"C:\Windows\System32\where.exe").unwrap();
        add(name, r"C:\Windows\System32\where.exe").unwrap();
        assert!(command(name).unwrap().contains(r"C:\Windows\System32\where.exe"));
        remove(name).unwrap();
        assert_eq!(command(name), None);
    }
}
