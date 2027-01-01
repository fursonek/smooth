//! looking at the devices of the computer
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::DEVPROPTYPE;
use windows::Win32::Foundation::DEVPROPKEY;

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
/// ids of the present devices that this part of Windows looks after, such as `PCI`
pub fn present(part: PCWSTR) -> Vec<HSTRING> {
    let all = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    unsafe { filled(|n| CM_Get_Device_ID_List_SizeW(n, part, all), |b| CM_Get_Device_ID_ListW(part, b, all)) }
}

/// a device in the list of Windows, with what is known about it
pub struct Node(u32);
impl Node {
    pub fn find(id: &HSTRING) -> Option<Node> {
        let mut n = 0;
        (unsafe { CM_Locate_DevNodeW(&mut n, id, CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS).then_some(Node(n))
    }
    fn read(&self, key: &DEVPROPKEY) -> Vec<u8> {
        let mut b = vec![0u8; 512];
        for _ in 0..3 {
            let (mut kind, mut n) = (DEVPROPTYPE::default(), b.len() as u32);
            let r = unsafe { CM_Get_DevNode_PropertyW(self.0, key, &mut kind, Some(b.as_mut_ptr()), &mut n, 0) };
            b.resize(n as usize, 0);
            match r {
                CR_SUCCESS => return b,
                CR_BUFFER_SMALL => {}
                _ => break,
            }
        }
        vec![]
    }
    pub fn texts(&self, key: &DEVPROPKEY) -> Vec<String> {
        let b: Vec<_> = self.read(key).as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        list(&b).iter().map(|s| s.to_string()).collect()
    }
    /// empty when nothing is known
    pub fn text(&self, key: &DEVPROPKEY) -> String {
        self.texts(key).into_iter().next().unwrap_or_default()
    }
    /// of any size (yes is one that is not 0)
    pub fn number(&self, key: &DEVPROPKEY) -> Option<u32> {
        let (b, mut n) = (self.read(key), [0; 4]);
        n.get_mut(..b.len()).filter(|n| !n.is_empty())?.copy_from_slice(&b);
        Some(u32::from_le_bytes(n))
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
    #[test]
    fn every_device_is_connected_to_something() {
        use windows::Win32::Devices::Properties::{DEVPKEY_Device_FriendlyName, DEVPKEY_Device_Parent, DEVPKEY_Device_ProblemCode};
        let all = present(w!("ROOT"));
        let d = Node::find(all.first().unwrap()).unwrap();
        assert_eq!(d.text(&DEVPKEY_Device_Parent).to_uppercase(), r"HTREE\ROOT\0");
        assert!(d.number(&DEVPKEY_Device_ProblemCode).is_some());
        assert_eq!(d.number(&DEVPKEY_Device_Parent), None, "a text is not a number");
        assert_eq!(Node::find(h!(r"HTREE\ROOT\0")).unwrap().text(&DEVPKEY_Device_FriendlyName), "");
        assert!(present(w!("nothing")).is_empty() && Node::find(h!("nothing")).is_none());
    }
}
