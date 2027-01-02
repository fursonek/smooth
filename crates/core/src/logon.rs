//! The task of the Task Scheduler that starts Smooth at sign-in. Windows works through the `Run`
//! entries one after another and takes its time, so a shell started that way can be a minute late.
//! A task runs at once. The `Run` entry stays: it is the switch that Task Manager shows, and it
//! still starts Smooth where no task can be made.

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `user` as `DOMAIN\name`, `exe` as a full path.
pub fn task_xml(user: &str, exe: &str) -> String {
    let (user, exe) = (escape(user), escape(exe));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>--logon</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_with_signs_of_xml_stays_a_path() {
        let xml = task_xml(r"PC\Tom & Ann", r"C:\Tom & Ann\<new>\smooth.exe");
        assert!(xml.contains(r"<Command>C:\Tom &amp; Ann\&lt;new&gt;\smooth.exe</Command>"));
        assert!(xml.contains(r"<UserId>PC\Tom &amp; Ann</UserId>"));
    }

    #[test]
    fn it_runs_on_battery_and_is_never_stopped() {
        let xml = task_xml(r"PC\me", r"C:\smooth.exe");
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<Arguments>--logon</Arguments>"));
    }
}
