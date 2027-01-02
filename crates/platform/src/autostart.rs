//! Fast per-user logon autostart via Windows Task Scheduler (zero Explorer startup delay,
//! no administrator rights required).
use crate::util;
use windows::core::{Error, Interface, BSTR};
use windows::Win32::Foundation::{E_FAIL, RPC_E_CHANGED_MODE, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ILogonTrigger, ITaskFolder, ITaskService, ITrigger, TaskScheduler, TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE, TASK_INSTANCES_IGNORE_NEW, TASK_LOGON_INTERACTIVE_TOKEN,
    TASK_RUNLEVEL_LUA, TASK_TRIGGER_LOGON,
};
use windows::Win32::System::Variant::VARIANT;

/// Unique per-user scheduled task name so standard users on shared machines never collide.
pub fn task_name(sid: Option<&str>) -> String {
    match sid {
        Some(s) if !s.is_empty() => format!("{}-{s}", smooth_core::APP),
        _ => smooth_core::APP.to_string(),
    }
}

/// Wraps an executable path in double quotes once so Task Scheduler never splits paths with spaces.
pub fn quote_path(exe: &str) -> String {
    format!("\"{}\"", exe.trim_matches('"'))
}

struct ComGuard(bool);
impl ComGuard {
    fn new() -> crate::Result<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self(true))
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self(false))
        } else {
            Err(hr.into())
        }
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn connect() -> crate::Result<(ComGuard, ITaskService, ITaskFolder)> {
    let com = ComGuard::new()?;
    let service: ITaskService = unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)? };
    let empty = VARIANT::default();
    unsafe { service.Connect(&empty, &empty, &empty, &empty)? };
    let folder = unsafe { service.GetFolder(&BSTR::from("\\"))? };
    Ok((com, service, folder))
}

/// Returns `(enabled, executable_path, arguments)` if the logon task exists.
pub fn query_task() -> Option<(bool, String, String)> {
    let (_com, _service, folder) = connect().ok()?;
    let name = BSTR::from(task_name(util::own_sid().as_deref()));
    let task = unsafe { folder.GetTask(&name).ok()? };
    let enabled = unsafe { task.Enabled().ok()?.as_bool() };
    let actions = unsafe { task.Definition().ok()?.Actions().ok()? };
    let mut count = 0;
    unsafe { actions.Count(&mut count).ok()? };
    if count < 1 {
        return None;
    }
    // COM Task Scheduler collections are 1-indexed.
    let action: IExecAction = unsafe { actions.get_Item(1).ok()?.cast().ok()? };
    let mut path = BSTR::new();
    unsafe { action.Path(&mut path).ok()? };
    let mut args = BSTR::new();
    let _ = unsafe { action.Arguments(&mut args) };
    Some((enabled, path.to_string().trim_matches('"').to_string(), args.to_string()))
}

/// Creates or updates a zero-delay per-user logon task for `exe` with optional `args`.
pub fn register_task(exe: &str, args: &str) -> crate::Result<()> {
    let sid = util::own_sid().ok_or_else(|| Error::from(E_FAIL))?;
    let (_com, service, folder) = connect()?;
    let def = unsafe { service.NewTask(0)? };

    let principal = unsafe { def.Principal()? };
    unsafe {
        principal.SetUserId(&BSTR::from(&sid))?;
        principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
        principal.SetRunLevel(TASK_RUNLEVEL_LUA)?;
    }

    let trigger: ILogonTrigger = unsafe { def.Triggers()?.Create(TASK_TRIGGER_LOGON)?.cast()? };
    unsafe {
        trigger.SetUserId(&BSTR::from(&sid))?;
        trigger.SetDelay(&BSTR::from("PT0S"))?;
        trigger.cast::<ITrigger>()?.SetEnabled(VARIANT_TRUE)?;
    }

    let action: IExecAction = unsafe { def.Actions()?.Create(TASK_ACTION_EXEC)?.cast()? };
    unsafe {
        action.SetPath(&BSTR::from(quote_path(exe)))?;
        if !args.is_empty() {
            action.SetArguments(&BSTR::from(args))?;
        }
    }

    let settings = unsafe { def.Settings()? };
    unsafe {
        settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
        settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
        settings.SetExecutionTimeLimit(&BSTR::from("PT0S"))?;
        settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;
        settings.SetEnabled(VARIANT_TRUE)?;
        settings.SetStartWhenAvailable(VARIANT_TRUE)?;
        settings.SetPriority(4)?;
    }

    let empty = VARIANT::default();
    let name = BSTR::from(task_name(Some(&sid)));
    unsafe {
        folder.RegisterTaskDefinition(&name, &def, TASK_CREATE_OR_UPDATE.0, &empty, &empty, TASK_LOGON_INTERACTIVE_TOKEN, &empty)?;
    }
    Ok(())
}

/// Deletes the logon task if present.
pub fn remove_task() {
    let Ok((_com, _service, folder)) = connect() else { return };
    let sid = util::own_sid();
    let _ = unsafe { folder.DeleteTask(&BSTR::from(task_name(sid.as_deref())), 0) };
    if sid.is_some() {
        let _ = unsafe { folder.DeleteTask(&BSTR::from(smooth_core::APP), 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::{quote_path, task_name};

    #[test]
    fn task_name_includes_user_sid_when_present() {
        assert_eq!(task_name(Some("S-1-5-21-100-200-300-1001")), "Smooth-S-1-5-21-100-200-300-1001");
        assert_eq!(task_name(Some("")), "Smooth");
        assert_eq!(task_name(None), "Smooth");
    }

    #[test]
    fn quote_path_wraps_once_without_doubling_quotes() {
        assert_eq!(quote_path(r"C:\My Apps\Smooth\smooth.exe"), r#""C:\My Apps\Smooth\smooth.exe""#);
        assert_eq!(quote_path(r#""C:\My Apps\Smooth\smooth.exe""#), r#""C:\My Apps\Smooth\smooth.exe""#);
    }
}
