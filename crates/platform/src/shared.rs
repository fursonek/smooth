//! Memory that two processes can see (`SHAllocShared`). Some messages to the taskbar name a block of it by a number.
//!
//! Any program can send such a message, so neither the number nor what is in the block is believed.
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::*;
use windows::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};

type AllocFn = unsafe extern "system" fn(*const c_void, u32, u32) -> *mut c_void;
type LockFn = unsafe extern "system" fn(*mut c_void, u32) -> *mut c_void;
type UnlockFn = unsafe extern "system" fn(*mut c_void) -> BOOL;
type FreeFn = unsafe extern "system" fn(*mut c_void, u32) -> BOOL;
struct Api {
    alloc: AllocFn,
    lock: LockFn,
    unlock: UnlockFn,
    free: FreeFn,
}
fn api() -> Option<&'static Api> {
    type FarProc = unsafe extern "system" fn() -> isize;
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let m = LoadLibraryExW(w!("shlwapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let alloc = std::mem::transmute::<FarProc, AllocFn>(GetProcAddress(m, s!("SHAllocShared"))?);
        let lock = std::mem::transmute::<FarProc, LockFn>(GetProcAddress(m, s!("SHLockShared"))?);
        let unlock = std::mem::transmute::<FarProc, UnlockFn>(GetProcAddress(m, s!("SHUnlockShared"))?);
        let free = std::mem::transmute::<FarProc, FreeFn>(GetProcAddress(m, s!("SHFreeShared"))?);
        Some(Api { alloc, lock, unlock, free })
    })
    .as_ref()
}

/// A block, as long as we look at it.
pub struct Block(*mut c_void);
impl Block {
    /// One that another process made for us.
    pub fn open(number: isize) -> Option<Block> {
        Block::of(number, unsafe { GetCurrentProcessId() })
    }
    fn of(number: isize, pid: u32) -> Option<Block> {
        // Between two processes it is always a number like this. Windows takes any other for an address in this process and
        // follows it, so a wrong one would end Smooth.
        if !(0xC000..=0xFFFF).contains(&number) {
            return None;
        }
        let p = unsafe { (api()?.lock)(number as _, pid) };
        // Not `then_some`: a block that is not there may not be given back either.
        (!p.is_null()).then(|| Block(p))
    }
    /// How much of it can be there at most.
    fn room(&self) -> usize {
        let mut m = MEMORY_BASIC_INFORMATION::default();
        if unsafe { VirtualQuery(Some(self.0), &mut m, size_of_val(&m)) } == 0 || m.State != MEM_COMMIT {
            return 0;
        }
        (m.BaseAddress as usize + m.RegionSize).saturating_sub(self.0 as usize)
    }
    /// A copy of so much from its beginning, or nothing. The other program can still write to it, so it is never touched
    /// directly.
    pub fn read(&self, n: usize) -> Option<Vec<u8>> {
        let mut b = vec![0u8; n];
        (n <= self.room() && unsafe { ReadProcessMemory(GetCurrentProcess(), self.0, b.as_mut_ptr() as _, n, None) }.is_ok()).then_some(b)
    }
    /// Put this at its beginning.
    pub fn write(&self, b: &[u8]) -> bool {
        b.len() <= self.room() && unsafe { WriteProcessMemory(GetCurrentProcess(), self.0, b.as_ptr() as _, b.len(), None) }.is_ok()
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        if let Some(a) = api() {
            let _ = unsafe { (a.unlock)(self.0) };
        }
    }
}

/// A block that we make for another process.
pub struct Lent {
    number: isize,
    pid: u32,
}
impl Lent {
    pub fn new(b: &[u8], pid: u32) -> Option<Lent> {
        // For ourselves it would be a piece of our own memory.
        if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
            return None;
        }
        let number = unsafe { (api()?.alloc)(b.as_ptr() as _, b.len() as u32, pid) } as isize;
        (number != 0).then(|| Lent { number, pid })
    }
    pub fn number(&self) -> isize {
        self.number
    }
    /// What is in it now.
    pub fn read(&self, n: usize) -> Option<Vec<u8>> {
        Block::of(self.number, self.pid)?.read(n)
    }
}
impl Drop for Lent {
    fn drop(&mut self) {
        if let Some(a) = api() {
            let _ = unsafe { (a.free)(self.number as _, self.pid) };
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    /// Another process, for as long as it is needed.
    pub struct Other(Child);
    impl Other {
        pub fn new() -> Other {
            Other(Command::new("cmd.exe").args(["/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap())
        }
        /// A block that comes to us under a number, as from another process. Windows does not mind for whom it was made.
        pub fn lend(&self, b: &[u8]) -> Lent {
            Lent::new(b, self.0.id()).unwrap()
        }
    }
    impl Drop for Other {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    /// Numbers that no other process would send.
    pub const WRONG: [isize; 12] = [1, 4, 0x10, 0xBFFF, 0xC001, 0xFFFF, 0x10000, 0x1234_5678, 0x7FFE_0000, -1, isize::MIN, isize::MAX];

    #[test]
    fn a_block_of_another_process_is_read_and_written() {
        let other = Other::new();
        let lent = other.lend(b"question");
        assert!((0xC000..=0xFFFF).contains(&lent.number()), "{:x}", lent.number());
        {
            let b = Block::open(lent.number()).unwrap();
            assert_eq!(b.read(8).as_deref(), Some(&b"question"[..]));
            assert!(b.write(b"answer"));
            assert_eq!((b.read(1 << 20), b.write(&[0; 1 << 20])), (None, false), "there is not so much of it");
        }
        assert_eq!(lent.read(8).as_deref(), Some(&b"answeron"[..]));
        let gone = lent.number();
        drop(lent);
        assert!(Block::open(gone).is_none());
        assert!(Lent::new(b"x", std::process::id()).is_none() && Lent::new(b"x", 0).is_none());
    }
    #[test]
    fn a_wrong_number_is_no_block() {
        for n in WRONG.into_iter().chain([0]) {
            assert!(Block::open(n).is_none(), "{n:x}");
        }
        // The address of something of ours, as one of our own blocks has.
        let mine = [0u8; 64];
        assert!(Block::open(mine.as_ptr() as isize).is_none());
    }
    #[test]
    fn what_lies_behind_a_block_is_left_alone() {
        unsafe {
            // Two pages, the second of which nobody may touch.
            let p = VirtualAlloc(None, 8192, MEM_RESERVE, PAGE_NOACCESS) as *mut u8;
            assert!(!VirtualAlloc(Some(p as _), 4096, MEM_COMMIT, PAGE_READWRITE).is_null());
            // Not one of Windows, so it must not be given back.
            let at = |n: usize| std::mem::ManuallyDrop::new(Block(p.add(4096 - n) as _));
            assert_eq!(at(10).read(10), Some(vec![0; 10]));
            assert!(at(10).write(&[7; 10]) && at(10).read(10) == Some(vec![7; 10]));
            for n in [0, 1, 9] {
                assert_eq!((at(n).read(10), at(n).write(&[1; 10])), (None, false), "{n}");
            }
            let mut was = PAGE_PROTECTION_FLAGS::default();
            VirtualProtect(p as _, 4096, PAGE_NOACCESS, &mut was).unwrap();
            assert_eq!(at(10).read(10), None);
            VirtualFree(p as _, 0, MEM_RELEASE).unwrap();
        }
    }
}
