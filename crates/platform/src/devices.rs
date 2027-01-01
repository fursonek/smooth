//! looking at the devices of the computer and asking them
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;

/// texts that follow each other, the last one empty
fn list(b: &[u16]) -> Vec<HSTRING> {
    b.split(|c| *c == 0).take_while(|s| !s.is_empty()).map(HSTRING::from_wide).collect()
}
/// fill a buffer that may have become too small since its size was asked for
fn filled(size: impl Fn(&mut u32) -> CONFIGRET, fill: impl Fn(&mut [u16]) -> CONFIGRET) -> Vec<HSTRING> {
    for _ in 0..3 {
        let mut n = 0;
        if size(&mut n) != CR_SUCCESS {
            break;
        }
        let mut b = vec![0u16; n as usize + 1];
        match fill(&mut b) {
            CR_SUCCESS => return list(&b),
            CR_BUFFER_SMALL => {}
            _ => break,
        }
    }
    vec![]
}
/// where the present devices of this kind can be opened
pub fn interfaces(kind: &GUID) -> Vec<HSTRING> {
    let all = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    unsafe { filled(|n| CM_Get_Device_Interface_List_SizeW(n, kind, None, all), |b| CM_Get_Device_Interface_ListW(kind, None, b, all)) }
}

/// a device that is open for questions
pub struct Device(HANDLE);
impl Device {
    pub fn open(path: &HSTRING, access: GENERIC_ACCESS_RIGHTS) -> Option<Device> {
        unsafe { CreateFileW(path, access.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok().map(Device) }
    }
    /// The answer and its length. Both sides have to be plain numbers, for which any bytes will do
    pub fn ask<Q: Copy, A: Copy>(&self, code: u32, question: &Q) -> Option<(A, usize)> {
        unsafe {
            let (mut a, mut n) = (std::mem::zeroed::<A>(), 0);
            DeviceIoControl(self.0, code, Some(question as *const Q as _), size_of::<Q>() as u32, Some(&mut a as *mut A as _), size_of::<A>() as u32, Some(&mut n), None).ok()?;
            Some((a, n as usize))
        }
    }
    /// the same, for answers that always have this length
    pub fn exactly<Q: Copy, A: Copy>(&self, code: u32, question: &Q) -> Option<A> {
        self.ask(code, question).filter(|(_, n)| *n == size_of::<A>()).map(|(a, _)| a)
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_ends_with_an_empty_text() {
        let b: Vec<u16> = "one\0two\0\0rest".encode_utf16().collect();
        assert_eq!(list(&b), ["one", "two"]);
        assert!(list(&[0, 0]).is_empty());
        assert!(list(&[]).is_empty());
    }
}
