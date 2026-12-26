//! The font families installed on this computer, read off DirectWrite's system
//! collection. Names only; which of them to offer is `smooth_core::fonts` to say.
use windows::core::*;
use windows::Win32::Graphics::DirectWrite::*;

/// Every installed font family name, as Windows reports it. Empty when the
/// collection cannot be read; the caller still has the system default.
pub fn installed() -> Vec<String> {
    unsafe {
        let Ok(factory) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else { return vec![] };
        let mut collection = None;
        if factory.GetSystemFontCollection(&mut collection, false).is_err() {
            return vec![];
        }
        let Some(collection) = collection else { return vec![] };
        let count = collection.GetFontFamilyCount();
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            let Ok(family) = collection.GetFontFamily(i) else { continue };
            let Ok(names) = family.GetFamilyNames() else { continue };
            if let Some(name) = name(&names) {
                out.push(name);
            }
        }
        out
    }
}

/// A family's name in American English when it has one, else its first name.
fn name(names: &IDWriteLocalizedStrings) -> Option<String> {
    unsafe {
        let text = |index: u32| -> Option<String> {
            let len = names.GetStringLength(index).ok()?;
            // Room for the terminator too, or `GetString` refuses.
            let mut buffer = vec![0u16; len as usize + 1];
            names.GetString(index, &mut buffer).ok()?;
            Some(String::from_utf16_lossy(&buffer[..len as usize]))
        };
        let locale = HSTRING::from("en-us");
        let (mut index, mut exists) = (0u32, BOOL(0));
        if names.FindLocaleName(&locale, &mut index, &mut exists).is_ok() && exists.as_bool() {
            if let Some(s) = text(index).filter(|s| !s.is_empty()) {
                return Some(s);
            }
        }
        text(0).filter(|s| !s.is_empty())
    }
}
