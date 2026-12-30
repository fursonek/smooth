//! How much each process has written since it started. No handle is opened for it.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use std::mem::offset_of;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
use windows::Win32::Foundation::{STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING};

/// What Windows says of a process, as far as it is needed here.
#[repr(C)]
struct Raw {
    next: u32,
    threads: u32,
    _a: [u64; 6],
    name: UNICODE_STRING,
    _priority: i32,
    pid: usize,
    _parent: usize,
    _session: [u32; 2],
    _key: usize,
    _memory: [usize; 12],
    _counts: [i64; 3],
    _read: i64,
    written: i64,
    _other: i64,
}
// As the system lays them out on 64 bits.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Raw>() == 256 && offset_of!(Raw, name) == 56 && offset_of!(Raw, pid) == 80 && offset_of!(Raw, written) == 240);

/// Every process: its number, its file and how many bytes.
pub(crate) fn all() -> Vec<(u32, String, u64)> {
    let mut b: Vec<u64> = vec![0; 128 * 1024];
    for _ in 0..6 {
        let mut n = 0;
        let r = unsafe { NtQuerySystemInformation(SystemProcessInformation, b.as_mut_ptr() as _, (b.len() * 8) as u32, &mut n) };
        if r.is_ok() {
            return unsafe { read(&b, n as usize) };
        }
        if r != STATUS_INFO_LENGTH_MISMATCH {
            return vec![];
        }
        // More may start until the next question.
        b = vec![0; n as usize / 8 + 16 * 1024];
    }
    vec![]
}
/// `len`: how much of the answer Windows has filled.
unsafe fn read(b: &[u64], len: usize) -> Vec<(u32, String, u64)> {
    let (mut out, mut at) = (vec![], 0usize);
    let start = b.as_ptr() as *const u8;
    while at + size_of::<Raw>() <= len.min(b.len() * 8) {
        unsafe {
            // Windows lays them out evenly, but nothing says that it has to.
            let r = (start.add(at) as *const Raw).read_unaligned();
            // One that has ended is listed for as long as somebody holds on to it.
            if r.threads > 0 && !r.name.Buffer.is_null() {
                let file = std::slice::from_raw_parts(r.name.Buffer.0, r.name.Length as usize / 2);
                out.push((r.pid as u32, String::from_utf16_lossy(file), r.written.max(0) as u64));
            }
            if r.next == 0 {
                break;
            }
            at += r.next as usize;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn this_program_is_one_of_them() {
        assert!(all().iter().any(|p| p.0 == std::process::id() && p.1.to_lowercase().ends_with(".exe")));
    }
}
