//! Who is signed in: the picture, the names, and which computer and Windows this is.
use crate::util::{reg_keys, reg_text, text, user_name};
use windows::core::PWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    /// The path of the picture; empty if there is none.
    pub picture: String,
    /// The address of the Microsoft account, if it is one.
    pub mail: String,
    pub login: String,
    pub computer: String,
    /// Such as `Windows 11 25H2`.
    pub windows: String,
}

/// The number Windows knows the user by, such as `S-1-5-21-…-1001`.
fn sid() -> Option<String> {
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).ok()?;
        // Aligned for the pointer at the beginning.
        let (mut b, mut n) = ([0u64; 32], 0u32);
        let r = GetTokenInformation(t, TokenUser, Some(b.as_mut_ptr() as _), size_of_val(&b) as u32, &mut n);
        let _ = CloseHandle(t);
        r.ok()?;
        let s = (*(b.as_ptr() as *const TOKEN_USER)).User.Sid;
        let who = (*GetSidIdentifierAuthority(s)).Value.iter().fold(0u64, |a, x| a << 8 | *x as u64);
        let rest: String = (0..*GetSidSubAuthorityCount(s) as u32).map(|i| format!("-{}", *GetSidSubAuthority(s, i))).collect();
        Some(format!("S-1-{who}{rest}"))
    }
}
fn picture() -> Option<String> {
    let key = format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{}", sid()?);
    ["Image448", "Image424", "Image240", "Image192", "Image1080", "Image96"].iter().filter_map(|n| reg_text(HKEY_LOCAL_MACHINE, &key, n)).find(|p| std::path::Path::new(p).exists())
}
fn login() -> String {
    use windows::Win32::Security::Authentication::Identity::*;
    let (mut b, mut n) = ([0u16; 256], 256u32);
    // `COMPUTER\name`; the name of the folder of the user may be an older one.
    let full = if unsafe { GetUserNameExW(NameSamCompatible, Some(PWSTR(b.as_mut_ptr())), &mut n) } { text(&b) } else { user_name() };
    full.rsplit('\\').next().unwrap_or_default().to_string()
}
fn windows() -> String {
    let get = |n| reg_text(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", n).unwrap_or_default();
    // The name in there still says 10.
    let name = if get("CurrentBuild").parse::<u32>().is_ok_and(|b| b >= 22000) { "Windows 11" } else { "Windows 10" };
    format!("{name} {}", get("DisplayVersion")).trim_end().to_string()
}

pub fn who() -> Account {
    let mail = reg_keys(HKEY_CURRENT_USER, "Software\\Microsoft\\IdentityCRL\\UserExtendedProperties").into_iter().find(|k| k.contains('@'));
    Account { picture: picture().unwrap_or_default(), mail: mail.unwrap_or_default(), login: login(), computer: std::env::var("COMPUTERNAME").unwrap_or_default(), windows: windows() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn somebody_is_signed_in() {
        let a = super::who();
        assert!(super::sid().is_some_and(|s| s.starts_with("S-1-5-")));
        assert!(!a.login.is_empty() && !a.login.contains('\\') && a.windows.starts_with("Windows 1"));
    }
}
