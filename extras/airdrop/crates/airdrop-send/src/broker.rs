// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! A demand-start SCM service. The only request is a radio lease, released
//! on EOF, stop, shutdown, or an explicit release. No filenames cross this pipe.
use airdrop_radio::{
    card,
    runtime::RuntimeAssets,
    session::{recover_if_needed, RadioSession},
};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    process::ExitCode,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    sync::Notify,
    time::timeout,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::*,
        System::{Pipes::*, Services::*, Threading::*},
    },
};

pub const ROOT: &str = r"C:\Program Files\SmoothAirDrop";
const IMAGE: &str = r"C:\Program Files\SmoothAirDrop\airdrop-send.exe";
const PIPE: &str = r"\\.\pipe\SmoothAirDrop.Radio.v1";
const NAME: *const u16 = w!("SmoothAirDropRadio");
static STOP: Notify = Notify::const_new();

struct Service(SC_HANDLE);
impl Drop for Service {
    fn drop(&mut self) {
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn connect() -> io::Result<File> {
    // Verify the server PID against SCM. Never grant impersonation to a
    // process squatting on our pipe name while the service is stopped.
    unsafe {
        let manager = Service(OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT));
        check(!manager.0.is_null())?;
        let svc = Service(OpenServiceW(
            manager.0,
            NAME,
            SERVICE_START | SERVICE_QUERY_STATUS,
        ));
        check(!svc.0.is_null())?;
        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline {
            let mut status: SERVICE_STATUS_PROCESS = std::mem::zeroed();
            let mut count = 0;
            check(
                QueryServiceStatusEx(
                    svc.0,
                    SC_STATUS_PROCESS_INFO,
                    (&mut status as *mut SERVICE_STATUS_PROCESS).cast(),
                    std::mem::size_of_val(&status) as _,
                    &mut count,
                ) != 0,
            )?;
            if status.dwCurrentState == SERVICE_STOPPED {
                if StartServiceW(svc.0, 0, null()) == 0
                    && GetLastError() != ERROR_SERVICE_ALREADY_RUNNING
                {
                    return Err(io::Error::last_os_error());
                }
            } else if status.dwCurrentState == SERVICE_RUNNING {
                if let Ok(f) = OpenOptions::new()
                    .access_mode(FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | 0x100000)
                    .security_qos_flags(SECURITY_IDENTIFICATION)
                    .open(PIPE)
                {
                    let mut pid = 0;
                    check(GetNamedPipeServerProcessId(f.as_raw_handle(), &mut pid) != 0)?;
                    if pid != 0 && pid == status.dwProcessId {
                        return Ok(f);
                    }
                    return Err(io::Error::from(io::ErrorKind::PermissionDenied));
                }
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        Err(io::Error::from(io::ErrorKind::TimedOut))
    }
}

pub enum Lease {
    Local(Box<RadioSession>),
    Service(File),
}
impl Lease {
    pub async fn acquire(assets: &RuntimeAssets) -> Result<Self, String> {
        // Standalone, explicitly elevated CLI compatibility. Smooth always
        // uses the ordinary-user, installed executable with inherited stdio.
        if card::is_elevated() {
            return RadioSession::acquire(assets)
                .await
                .map(|s| Self::Local(Box::new(s)));
        }
        if std::env::current_exe().ok().as_deref() != Some(Path::new(IMAGE)) {
            return Err("Install SmoothAirDropRadio first".into());
        }
        tokio::task::spawn_blocking(|| -> io::Result<File> {
            let mut pipe = connect()?;
            pipe.write_all(b"A")?;
            let mut b = [0];
            pipe.read_exact(&mut b)?;
            if b != *b"+" {
                return Err(io::Error::other("radio failed; see service log"));
            }
            Ok(pipe)
        })
        .await
        .map_err(|e| e.to_string())?
        .map(Self::Service)
        .map_err(|e| format!("SmoothAirDropRadio: {e}"))
    }
    pub async fn release(&mut self) -> bool {
        match self {
            Self::Local(s) => {
                s.release().await;
                vendor_ready()
            }
            Self::Service(pipe) => {
                let mut ack = [0];
                pipe.write_all(b"R")
                    .and_then(|_| pipe.read_exact(&mut ack))
                    .is_ok()
                    && ack == *b"+"
            }
        }
    }
}

fn vendor_ready() -> bool {
    card::find_card(None).is_some_and(|c| c.vendor_driver_ready(""))
}

fn security(sid: &str) -> io::Result<Vec<u16>> {
    if !sid.starts_with("S-1-5-21-")
        || sid.len() > 96
        || !sid[2..].bytes().all(|x| x.is_ascii_digit() || x == b'-')
    {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    // Give the approved account data I/O, read attributes and synchronize only. In particular,
    // FILE_CREATE_PIPE_INSTANCE (also part of GENERIC_WRITE) is absent.
    Ok(format!("D:P(A;;GA;;;SY)(A;;0x100083;;;{sid})\0")
        .encode_utf16()
        .collect())
}
fn server() -> io::Result<NamedPipeServer> {
    let sid = std::fs::read_to_string(Path::new(ROOT).join("owner.sid"))?;
    make_pipe(PIPE, sid.trim())
}

fn make_pipe(name: &str, sid: &str) -> io::Result<NamedPipeServer> {
    let sddl = security(sid)?;
    unsafe {
        let mut sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as _,
            lpSecurityDescriptor: null_mut(),
            bInheritHandle: 0,
        };
        check(
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut sa.lpSecurityDescriptor,
                null_mut(),
            ) != 0,
        )?;
        let result = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .max_instances(1)
            .create_with_security_attributes_raw(
                name,
                (&mut sa as *mut SECURITY_ATTRIBUTES).cast(),
            );
        LocalFree(sa.lpSecurityDescriptor);
        result
    }
}
fn authorized(pipe: &NamedPipeServer) -> bool {
    unsafe {
        let mut pid = 0;
        if GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid) == 0 {
            return false;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(handle);
        ok && String::from_utf16_lossy(&buf[..len as usize]).eq_ignore_ascii_case(IMAGE)
    }
}
async fn serve() -> Result<(), String> {
    let root = Path::new(ROOT);
    let assets = RuntimeAssets::discover(Some(root))?;
    if assets.root != root {
        return Err("protected runtime missing".into());
    }
    let mut pipe = server().map_err(|e| e.to_string())?;
    tokio::select! {
        _=STOP.notified()=>return Ok(()),
        result=timeout(Duration::from_secs(20),pipe.connect())=>match result {
            Err(_)=>return Ok(()),Ok(r)=>r.map_err(|e|e.to_string())?
        }
    }
    if !authorized(&pipe)
        || !matches!(
            timeout(Duration::from_secs(3), pipe.read_u8()).await,
            Ok(Ok(b'A'))
        )
    {
        return Err("rejected client".into());
    }
    recover_if_needed()?;
    let mut session = match RadioSession::acquire(&assets).await {
        Ok(r) => r,
        Err(e) => {
            let _ = pipe.write_all(b"-").await;
            recover_if_needed()?;
            return Err(e);
        }
    };
    if pipe.write_all(b"+").await.is_ok() {
        tokio::select! {_=STOP.notified()=>(),_=pipe.read_u8()=>()}
    }
    session.release().await;
    if !vendor_ready() {
        recover_if_needed()?;
    }
    if !vendor_ready() {
        return Err("vendor driver not ready".into());
    }
    let _ = pipe.write_all(b"+").await;
    Ok(())
}
unsafe extern "system" fn control(code: u32) {
    if matches!(
        code,
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN | SERVICE_CONTROL_PRESHUTDOWN
    ) {
        STOP.notify_one();
    }
}
unsafe extern "system" fn entry(_: u32, _: *mut *mut u16) {
    let handle = RegisterServiceCtrlHandlerW(NAME, Some(control));
    if handle.is_null() {
        return;
    }
    let report = |state, accepted, err| {
        let status = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: state,
            dwControlsAccepted: accepted,
            dwWin32ExitCode: err,
            dwServiceSpecificExitCode: 0,
            dwCheckPoint: 0,
            dwWaitHint: 0,
        };
        SetServiceStatus(handle, &status);
    };
    super::init_logger(false);
    report(
        SERVICE_RUNNING,
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PRESHUTDOWN | SERVICE_ACCEPT_SHUTDOWN,
        0,
    );
    let result = tokio::runtime::Runtime::new()
        .map_err(|e| e.to_string())
        .and_then(|rt| rt.block_on(serve()));
    let err = if let Err(e) = result {
        log::error!("{e}");
        ERROR_GEN_FAILURE
    } else {
        0
    };
    report(SERVICE_STOPPED, 0, err);
}
pub fn dispatch() -> ExitCode {
    if std::env::current_exe().ok().as_deref() != Some(Path::new(IMAGE)) {
        return ExitCode::FAILURE;
    }
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: NAME.cast_mut(),
            lpServiceProc: Some(entry),
        },
        SERVICE_TABLE_ENTRYW {
            lpServiceName: null_mut(),
            lpServiceProc: None,
        },
    ];
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn protected_pipe_limits_clients_and_returns_handback_ack() {
        let who = std::process::Command::new(r"C:\Windows\System32\whoami.exe")
            .args(["/user", "/fo", "csv", "/nh"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&who.stdout);
        let sid = text.trim().rsplit(',').next().unwrap().trim_matches('"');
        let name = format!(r"\\.\pipe\SmoothAirDrop.test.{}", std::process::id());
        let mut pipe = make_pipe(&name, sid).unwrap();
        assert!(make_pipe(&name, sid).is_err());
        let client = tokio::task::spawn_blocking(move || {
            let mut f = OpenOptions::new()
                .access_mode(FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | 0x100000)
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(name)
                .unwrap();
            let mut server = 0;
            assert_ne!(
                unsafe { GetNamedPipeServerProcessId(f.as_raw_handle(), &mut server) },
                0
            );
            assert_eq!(server, std::process::id());
            f.write_all(b"A").unwrap();
            let mut b = [0];
            f.read_exact(&mut b).unwrap();
            assert_eq!(b, *b"+");
            assert!(tokio::runtime::Handle::current().block_on(Lease::Service(f).release()));
        });
        timeout(Duration::from_secs(4), pipe.connect())
            .await
            .unwrap()
            .unwrap();
        assert!(
            !authorized(&pipe),
            "uninstalled test image must not get the radio"
        );
        for expected in [b'A', b'R'] {
            assert_eq!(
                timeout(Duration::from_secs(4), pipe.read_u8())
                    .await
                    .unwrap()
                    .unwrap(),
                expected
            );
            pipe.write_all(b"+").await.unwrap();
        }
        client.await.unwrap();
    }

    #[test]
    fn pipe_rejects_acl_injection() {
        assert!(security("S-1-5-21-1-2-3-500").is_ok());
        assert!(security("S-1-5-21-1)(A;;GA;;;WD").is_err());
        assert!(security("WD").is_err());
    }
}
