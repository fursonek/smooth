//! Which output each program plays on. Windows has this in its volume mixer and no documented way to it. Where the way is
//! missing nothing is offered, and nothing else is changed instead.
use windows::core::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::WinRT::RoGetActivationFactory;

const BEFORE: &str = r"\\?\SWD#MMDEVAPI#";
const BEHIND: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

/// As far as it is needed. The first ones are those of `IInspectable`, and the others are not for us.
#[repr(C)]
struct Table {
    base: IUnknown_Vtbl,
    others: [usize; 22],
    set: unsafe extern "system" fn(*mut std::ffi::c_void, u32, EDataFlow, ERole, *mut std::ffi::c_void) -> HRESULT,
    get: unsafe extern "system" fn(*mut std::ffi::c_void, u32, EDataFlow, ERole, *mut HSTRING) -> HRESULT,
}
#[repr(transparent)]
#[derive(Clone)]
struct Now(IUnknown);
unsafe impl Interface for Now {
    type Vtable = Table;
    const IID: GUID = GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324);
}
/// The same before Windows 11.
#[repr(transparent)]
#[derive(Clone)]
struct Before(IUnknown);
unsafe impl Interface for Before {
    type Vtable = Table;
    const IID: GUID = GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258);
}
enum Way {
    Now(Now),
    Before(Before),
}

pub struct Routes(Way);
impl Routes {
    pub fn open() -> Option<Routes> {
        let name = h!("Windows.Media.Internal.AudioPolicyConfig");
        unsafe { RoGetActivationFactory(name).map(Way::Now).or_else(|_| RoGetActivationFactory(name).map(Way::Before)).ok().map(Routes) }
    }
    fn table(&self) -> (&Table, *mut std::ffi::c_void) {
        match &self.0 {
            Way::Now(w) => (w.vtable(), w.as_raw()),
            Way::Before(w) => (w.vtable(), w.as_raw()),
        }
    }
    /// The output chosen for a program; empty when it goes where the others go.
    pub fn of(&self, pid: u32) -> Option<String> {
        let (table, me) = self.table();
        let mut id = HSTRING::new();
        unsafe { (table.get)(me, pid, eRender, eMultimedia, &mut id).ok().ok()? };
        bare(&id.to_string_lossy())
    }
    /// Windows keeps the choice for the program, also after it was closed. Its own mixer sets these two roles as well, and
    /// leaves the one for calls alone.
    pub fn set(&self, pid: u32, output: &str) {
        let (table, me) = self.table();
        let id = HSTRING::from(full(output));
        for role in [eMultimedia, eConsole] {
            // An empty one is a null pointer, which takes the choice back.
            let _ = unsafe { (table.set)(me, pid, eRender, role, std::mem::transmute_copy(&id)) };
        }
    }
}

fn full(id: &str) -> String {
    if id.is_empty() {
        String::new()
    } else {
        format!("{BEFORE}{id}{BEHIND}")
    }
}
/// `None` for something that is not an output.
fn bare(id: &str) -> Option<String> {
    if id.is_empty() {
        return Some(String::new());
    }
    let (start, end) = (id.get(..BEFORE.len())?, id.len().checked_sub(BEHIND.len())?);
    let known = start.eq_ignore_ascii_case(BEFORE) && id.get(end..)?.eq_ignore_ascii_case(BEHIND);
    known.then(|| id.get(BEFORE.len()..end).map(str::to_string)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_of_outputs_survive_the_way_there_and_back() {
        let id = "{0.0.0.00000000}.{b3f8fa53-0004-438e-9003-51a46e139bfc}";
        assert_eq!(bare(&full(id)).as_deref(), Some(id));
        assert_eq!(bare(&full(id).to_uppercase()), Some(id.to_uppercase()));
        assert_eq!((full("").as_str(), bare("").as_deref()), ("", Some("")));
        // A microphone, half a name, and something else altogether.
        for other in [r"\\?\SWD#MMDEVAPI#{0.0.1}#{2eef81be-33fa-4800-9670-1cd474972c3f}", BEFORE, BEHIND, "é"] {
            assert_eq!(bare(other), None, "{other}");
        }
    }
}
