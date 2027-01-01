//! Write-only access to the current user's local Windows Credential Manager.
use smooth_core::addons::{account_target, credential_target};
use windows::core::{Error, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_INVALID_DATA, ERROR_SUCCESS};
use windows::Win32::Security::Credentials::*;

struct Buffer<const N: usize>([u16; N]);
impl<const N: usize> Drop for Buffer<N> {
    fn drop(&mut self) {
        for word in &mut self.0 {
            // The compiler must not elide the wipe, also on cancellation or failure.
            unsafe { std::ptr::write_volatile(word, 0) };
        }
    }
}

/// No password passes through an edit control, message or setting of Smooth.
pub fn prompt(id: &str, key: Option<&str>, caption: &str, check: impl FnOnce(&[u16], &[u16]) -> Result<()>) -> Result<bool> {
    let name = match key {
        Some(key) => account_target(id, key),
        None => credential_target(id),
    };
    let target = HSTRING::from(name.ok_or_else(|| Error::from(ERROR_INVALID_DATA))?);
    let caption = HSTRING::from(caption);
    let info = CREDUI_INFOW { cbSize: size_of::<CREDUI_INFOW>() as u32, pszCaptionText: PCWSTR(caption.as_ptr()), pszMessageText: PCWSTR(target.as_ptr()), ..Default::default() };
    let mut name = Buffer([0; CREDUI_MAX_USERNAME_LENGTH as usize + 1]);
    let mut secret = Buffer([0; 257]);
    let flags = CREDUI_FLAGS_GENERIC_CREDENTIALS | CREDUI_FLAGS_ALWAYS_SHOW_UI | CREDUI_FLAGS_DO_NOT_PERSIST;
    match unsafe { CredUIPromptForCredentialsW(Some(&info), &target, None, 0, &mut name.0, &mut secret.0, None, flags) } {
        ERROR_CANCELLED => Ok(false),
        ERROR_SUCCESS => {
            let Some(len) = secret.0.iter().position(|c| *c == 0).filter(|n| *n > 0 && name.0[0] != 0) else {
                return Err(ERROR_INVALID_DATA.into());
            };
            check(&name.0, &secret.0)?;
            let entry = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(target.as_ptr().cast_mut()),
                UserName: PWSTR(name.0.as_mut_ptr()),
                CredentialBlob: secret.0.as_mut_ptr().cast(),
                CredentialBlobSize: (len * size_of::<u16>()) as u32,
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            unsafe { CredWriteW(&entry, 0)? };
            Ok(true)
        }
        code => Err(code.into()),
    }
}
