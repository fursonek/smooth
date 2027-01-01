// Build the actual 0.7.1 view functions, including their tests, against the
// Linux platform and display-list implementations. Never patch the checkout.
use std::{env, fs, path::PathBuf};

// Translate only upstream chrome strings, never document names, search
// queries, clipboard content or user-authored events.
fn labels(mut source: String) -> String {
    source = source
        .replace("l.section(\"Windows\");", "l.section(\"GNOME\");")
        .replace("\"Segoe UI\"", "\"Selawik\"")
        .replace(r#""windows" => "W""#, r#""windows" => "G""#)
        .replace(r#"C:\\…\\limits.json"#, "~/limits.json");
    let labels: Vec<_> = source.split("tr(\"").skip(1).filter_map(|t| t.split_once("\")")).map(|(s, _)| s.to_owned()).filter(|s| s.contains("Windows") && !s.contains('\"')).collect();
    for label in labels {
        let old = format!(r#"tr("{label}")"#);
        source = source.replace(&old, &format!("crate::platform::label({old})"));
    }
    source
}

fn main() {
    let src = PathBuf::from("../crates/shell/src");
    println!("cargo:rerun-if-changed={}", src.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::create_dir_all(out.join("views")).unwrap();
    let audio = src.join("../../platform/src/audio.rs");
    println!("cargo:rerun-if-changed={}", audio.display());
    let a = fs::read_to_string(audio).unwrap();
    let mut fft = a[a.find("const SILENCE:").unwrap()..a.find("fn the_player_decides_which_output").unwrap()].to_owned();
    fft.truncate(fft.rfind("#[test]").unwrap());
    fft.push('}');
    fft.push_str("\n#[cfg(test)]\n");
    fft.push_str(&a[a.find("fn together(").unwrap()..a.find("const N: usize").unwrap()]);
    fs::write(out.join("spectrum.rs"), fft).unwrap();
    let mut modules = String::new();
    // ICU exports versioned C symbols on Linux. Keep the calendar formatting logic shared.
    let mut dates = include_str!("../crates/platform/src/calendars.rs").lines().filter(|l| !l.starts_with("use windows::")).collect::<Vec<_>>().join("\n");
    let start = dates.find("let m = LoadLibrary").unwrap();
    let end = dates.find("    };\n    ICU.get_or_init").unwrap();
    dates.replace_range(
        start..end,
        r#"
        for v in (60..=90).rev() {
            let name=CString::new(format!("libicui18n.so.{v}")).ok()?;
            let m=libc::dlopen(name.as_ptr(),libc::RTLD_LAZY|libc::RTLD_LOCAL);
            if m.is_null(){continue}
            let sym=|n:&str|std::ptr::NonNull::new(libc::dlsym(m,CString::new(format!("{n}_{v}")).ok()?.as_ptr())).map(|p|p.as_ptr());
            return Some(Icu {
                open:std::mem::transmute::<*mut c_void,Open>(sym("udat_open")?),
                format:std::mem::transmute::<*mut c_void,Format>(sym("udat_format")?),
                open_ways:std::mem::transmute::<*mut c_void,OpenWays>(sym("udatpg_open")?),
                best_way:std::mem::transmute::<*mut c_void,BestWay>(sym("udatpg_getBestPattern")?),
                close_ways:std::mem::transmute::<*mut c_void,Close>(sym("udatpg_close")?),
            })
        }
        None
"#,
    );
    fs::write(out.join("calendars.rs"), dates).unwrap();
    modules.push_str(&format!("#[path={:?}] pub mod calendars;\n", out.join("calendars.rs")));
    for name in ["ui", "state", "layout", "search", "views"] {
        let file = if name == "views" { "views/mod.rs".into() } else { format!("{name}.rs") };
        modules.push_str(&format!("#[path={:?}] pub mod {name};\n", out.join(&file)));
        if name == "views" {
            for entry in fs::read_dir(src.join("views")).unwrap().flatten() {
                let mut s = fs::read_to_string(entry.path()).unwrap();
                if entry.file_name() == "switcher.rs" || entry.file_name() == "widgets.rs" {
                    // The minimized-preview test uses a WinRT dispatcher for Direct2D only.
                    let a = s.find("use windows::Win32::System::WinRT").unwrap();
                    let b = s[a..].find("Controller(queue) }.unwrap();").unwrap() + a + "Controller(queue) }.unwrap();".len();
                    s.replace_range(a..b, "");
                }
                if entry.file_name() == "menu.rs" {
                    s = s.replace(r#"vec!["Like Windows".into()]"#, r#"vec!["Like GNOME".into()]"#);
                }

                if entry.file_name() == "settings.rs" {
                    s = s
                        .replace(r#"Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume."))"#, r#"Hide::Always => {}"#)
                        .replace(".filter(|i| !i.fixed() && *i != Island::Tray)", "")
                        .replace("l.note(tr(\"While a window that runs as administrator is in front, Windows keeps these keys to itself.\"));", "")
                        .replace("tr(\"Windows key\")", "\"Super\"")
                        .replace("tr(\"The pill shows the volume instead of the Windows bubble\")", "tr(\"Volume\")")
                        .replace("tr(\"Start, Win+1–9, Win+A, Win+N, Win+B, Win+S\")", "\"Super+1–9, Super+A, Super+N, Super+B, Super+S\"")
                        .replace("Win + ", "Super + ")
                        .replace("\"Win\", tr(", "\"Super\", tr(");
                }
                if entry.file_name() == "note.rs" {
                    // Open the containing folder for newly downloaded files.
                    s = s.replace("To::File(p) => Act::Url(p.clone())", "To::File(p) => Act::Reveal(p.clone())");
                }
                if entry.file_name() == "quick.rs" {
                    s = s
                        .replace("tr(\"Windows hides the network list\")", "tr(\"Wi-Fi is off\")")
                        .replace("tr(\"Allow location access for desktop apps\")", "\"\"")
                        .replace("ms-settings:privacy-location", "ms-settings:network-wifi");
                }
                if entry.file_name() == "widgets.rs" {
                    s = s
                        .replace("if !w.minimized {", "if !w.minimized || ui.st.snapshots.contains(&w.hwnd) {")
                        .replace(r#"format!("{} ({}:)", d.label, d.letter)"#, "d.label.clone()")
                        .replace(r#"format!("{}:\\", d.letter)"#, "d.label.clone()");
                }
                fs::write(out.join("views").join(entry.file_name()), labels(s)).unwrap();
            }
            continue;
        }
        let mut s = fs::read_to_string(src.join(&file)).unwrap();
        if name == "search" {
            s = s
                .replace(r#"u.to_lowercase().ends_with(r"\system32\devmgmt.msc")"#, r#"u=="ms-settings:devices""#)
                .replace("u.ends_with(p)", "(u.ends_with(p)||*u==smooth_platform::util::system(p))")
                .replace("std::path::Path::new(p).exists()", "!p.is_empty()")
                .replace("a.target.contains", "a.target.starts_with('/') || a.target.contains")
                .replace("join(\"src\")", "join(\"../crates/shell/src\")");
        }
        if name == "ui" {
            // The compositor owns text editing. The DirectWrite-specific
            // caret test has no Linux implementation.
            s = s
                .replace("use windows::System::DispatcherQueueController;", "")
                .replace("use windows::Win32::System::WinRT::*;", "")
                .replace("use smooth_compose::reading::starts_rtl;", "")
                .replace("_queue: DispatcherQueueController,", "")
                .replace("smooth_compose::Gfx::new().unwrap(), _queue", "Rc::new(smooth_compose::Gfx::new().unwrap())")
                .replace("pub fn edit(&mut self, mut a:", "pub fn edit(&mut self, a:");
            let t = s.find("fn the_caret_goes_the_way_the_text_is_read").unwrap();
            s.truncate(s[..t].rfind("#[test]").unwrap());
            s.push('}');
            let q = s.find("// Every test has a thread").unwrap();
            let end = q + s[q..].find("Self { gfx:").unwrap();
            s.replace_range(q..end, "");
            // Native St.Entry owns the IME, selection and caret in each field.
            let a = s.find("let empty = Default::default();").unwrap();
            let b = s.find("    /// Draw an app or file picture").unwrap();
            s.replace_range(a..b, "let _ = placeholder; self.out.edits.push((f, a, size));\n    }\n");
        }
        if name == "state" {
            s = s.replace("pub wins:", "pub snapshots:Vec<isize>,pub wins:").replace("wins: vec![],", "snapshots:vec![],wins: vec![],");
        }
        fs::write(out.join(file), labels(s)).unwrap();
    }
    fs::write(out.join("modules.rs"), modules).unwrap();
}
