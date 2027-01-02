//! Thunderbolt and USB4: the controllers of the computer, and what is connected to them
use crate::devices::{present, Node};
use crate::util::looker;
use crate::Post;
use smooth_core::thunderbolt::*;
use std::sync::mpsc::Sender;
use windows::core::*;
use windows::Wdk::System::SystemInformation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::DEVPROPKEY;

/// look whenever asked to, away from the interface
pub fn start(post: Post<Thunderbolt>) -> Sender<()> {
    looker("thunderbolt", look, post)
}

fn look() -> Thunderbolt {
    let mut all: Vec<_> = present(w!("USB4")).iter().filter_map(entry).collect();
    // Those that Windows runs itself, and those that Intel's own driver does
    let ours = |id: &String| id.contains("USB4_MS_CM") || chip(id).and_then(known).is_some();
    let mut hosts: Vec<_> = present(w!("PCI")).iter().map(upper).filter(ours).collect();
    // Not every controller is a part of PCI, but all of them are at the beginning of something
    for e in &all {
        if !hosts.contains(&e.parent) && all.iter().all(|o| o.id != e.parent) {
            hosts.push(e.parent.clone());
        }
    }
    let controllers: Vec<_> = hosts.iter().map(|id| gather(id, controller(id), &mut all)).collect();
    Thunderbolt { guarded: if controllers.is_empty() { None } else { guarded() }, controllers }
}
fn upper(id: &HSTRING) -> String {
    id.to_string().to_uppercase()
}
fn controller(id: &str) -> Controller {
    let mut c = Controller { chip: chip(id).unwrap_or_default(), ..Default::default() };
    if let Some(d) = Node::find(&id.into()) {
        c.driver = [d.text(&DEVPKEY_Device_DriverProvider), d.text(&DEVPKEY_Device_DriverVersion)].join(" ").trim().into();
        c.problem = d.number(&DEVPKEY_Device_ProblemCode).unwrap_or(0);
    }
    c
}

/// what the drivers of Windows tell about a router: not documented, but its own settings show the same
const fn told(pid: u32) -> DEVPROPKEY {
    DEVPROPKEY { fmtid: GUID::from_u128(0x5df7e321_1c1b_4ce2_b4fa_55f4a5bc2cb6), pid }
}
fn entry(id: &HSTRING) -> Option<Entry> {
    let d = Node::find(id)?;
    let ids = [d.texts(&DEVPKEY_Device_HardwareIds), d.texts(&DEVPKEY_Device_CompatibleIds)].concat();
    let is = |what: &str| ids.iter().any(|i| i.eq_ignore_ascii_case(what));
    let (computer, old) = (is(r"USB4\USB4NET"), is(r"USB4\TBT3_DEVICE_ROUTER"));
    // There are others, which only help with saving power
    if !computer && !old && !is(r"USB4\DEVICE_ROUTER") && !is(r"USB4\ROOT_DEVICE_ROUTER") {
        return None;
    }
    let both = |a, b| d.number(&told(a)).zip(d.number(&told(b)));
    let router = Router {
        maker: d.text(&told(9)),
        model: d.text(&told(10)),
        old: old || d.number(&told(8)).is_some_and(|v| v != 0),
        version: d.number(&told(19)).and_then(|v| Router::version(v as u8)),
        firmware: d.text(&DEVPKEY_Device_FirmwareVersion),
        link: both(20, 21).and_then(|(speed, width)| Link::read(speed, width)),
        screens: both(22, 24).filter(|(_, all)| *all > 0),
        problem: d.number(&DEVPKEY_Device_ProblemCode).unwrap_or(0),
    };
    Some(Entry { id: upper(id), parent: d.text(&DEVPKEY_Device_Parent).to_uppercase(), device: Device { router, computer, behind: None } })
}

/// what Windows' "System Information" calls Kernel DMA Protection
fn guarded() -> Option<bool> {
    const DMA_GUARD: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(202);
    let (mut on, mut n) = (0u8, 0);
    let r = unsafe { NtQuerySystemInformation(DMA_GUARD, &mut on as *mut u8 as _, 1, &mut n) };
    (r.is_ok() && n == 1).then_some(on != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "looks for the controllers of this computer"]
    fn what_this_computer_has() {
        let t = std::time::Instant::now();
        let all = look();
        println!("{:?}\n{all:#?}", t.elapsed());
    }
}
