//! What this computer is, in the words a bug report wants. Every fact is read plainly and
//! may simply be missing; nothing here is worth failing over.
use crate::util::{reg_text, text};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    /// `Windows 11 build 26300`.
    pub windows: Option<String>,
    pub cpu: Option<String>,
    pub gpu: Option<String>,
}

pub fn machine() -> Machine {
    Machine { windows: windows(), cpu: cpu(), gpu: gpu() }
}

fn windows() -> Option<String> {
    let build: u32 = reg_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild")?.trim().parse().ok()?;
    // Windows 11 starts at build 22000; before that the same registry says Windows 10.
    Some(format!("Windows {} build {build}", if build >= 22000 { 11 } else { 10 }))
}

fn cpu() -> Option<String> {
    let name = reg_text(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")?;
    // The name often comes padded with runs of spaces.
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

/// The first real graphics adapter. The software one Windows falls back to is only named
/// when there is no other, since it says nothing about the computer.
fn gpu() -> Option<String> {
    let mut names = vec![];
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for i in 0..16 {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break };
            if let Ok(desc) = adapter.GetDesc1() {
                let name = text(&desc.Description);
                let name = name.trim();
                // DXGI_ADAPTER_FLAG_SOFTWARE.
                if !name.is_empty() && desc.Flags & 2 == 0 {
                    names.push(name.to_string());
                }
            }
        }
    }
    names.iter().find(|n| !n.contains("Microsoft Basic Render")).cloned().or_else(|| names.into_iter().next())
}
