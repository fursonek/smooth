//! "Do not disturb" of Windows. There is no documented call for it; this is the one its own settings use.
use crate::util::take;
use windows::core::*;
use windows::Win32::System::Com::*;

const QUIET_HOURS: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);
const SETTINGS: GUID = GUID::from_u128(0x6bff4732_81ec_4ffb_ae67_b6c1bc29631f);
const OFF: PCWSTR = w!("Microsoft.QuietHoursProfile.Unrestricted");
const ON: PCWSTR = w!("Microsoft.QuietHoursProfile.PriorityOnly");

#[repr(C)]
struct Calls {
    base: IUnknown_Vtbl,
    get: unsafe extern "system" fn(*mut std::ffi::c_void, *mut PWSTR) -> HRESULT,
    put: unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR) -> HRESULT,
}
fn ask<T>(f: impl FnOnce(*mut std::ffi::c_void, &Calls) -> Result<T>) -> Result<T> {
    unsafe {
        let u: IUnknown = CoCreateInstance(&QUIET_HOURS, None, CLSCTX_LOCAL_SERVER)?;
        let mut p = std::ptr::null_mut();
        u.query(&SETTINGS, &mut p).ok()?;
        // Lets go of it at the end.
        let _own = IUnknown::from_raw(p);
        f(p, &**(p as *const *const Calls))
    }
}
pub fn get() -> Result<bool> {
    ask(|p, c| unsafe {
        let mut s = PWSTR::null();
        (c.get)(p, &mut s).ok()?;
        Ok(take(s) != OFF.to_string()?)
    })
}
/// Whether Windows shows the banners of its own notifications. They are kept in any case.
pub fn set(on: bool) -> Result<()> {
    if get()? == on {
        return Ok(());
    }
    ask(|p, c| unsafe { (c.put)(p, if on { ON } else { OFF }).ok() })
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "switches the notifications of Windows off and back on"]
    fn there_and_back() {
        unsafe { super::CoInitializeEx(None, super::COINIT_MULTITHREADED).unwrap() };
        let was = super::get().unwrap();
        super::set(!was).unwrap();
        let now = super::get().unwrap();
        super::set(was).unwrap();
        assert_eq!((now, super::get().unwrap()), (!was, was));
    }
}
