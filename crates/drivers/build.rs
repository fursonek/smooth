//! Builds the drivers in `vendor`, which are C++ and stay as BatteryHub has them, and the bridge to them.
use std::collections::BTreeSet;
use std::path::PathBuf;

/// All numbers such as 0x046D in a text. Those of makers and of their devices are among them.
fn numbers(text: &str) -> BTreeSet<u16> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_hexdigit).count();
    text.split("0x").skip(1).filter(|s| digits(s) == 4).filter_map(|s| u16::from_str_radix(&s[..4], 16).ok()).collect()
}
/// For each driver the numbers in it, for `knows`. What is in the files for all of them counts for each.
fn write_numbers(drivers: &[PathBuf]) {
    let read = |f: &PathBuf| numbers(&String::from_utf8_lossy(&std::fs::read(f).expect("a driver")));
    let shared: Vec<PathBuf> = std::fs::read_dir("vendor/src").expect("the drivers").flatten().map(|f| f.path()).filter(|f| f.is_file()).collect();
    let shared: BTreeSet<u16> = shared.iter().flat_map(read).collect();
    let all: Vec<Vec<u16>> = drivers.iter().map(|f| read(f).union(&shared).copied().collect()).collect();
    let text = format!("&{all:?}").replace(" [", " &[").replace("&[[", "&[&[");
    std::fs::write(PathBuf::from(std::env::var_os("OUT_DIR").expect("a folder")).join("numbers.rs"), text).expect("the numbers");
}

fn main() {
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=src/bridge.cpp");
    let mut files: Vec<PathBuf> = std::fs::read_dir("vendor/src/drivers").expect("the drivers").flatten().map(|f| f.path()).collect();
    files.retain(|f| f.extension().is_some_and(|x| x == "cpp"));
    files.sort();
    write_numbers(&files);
    files.extend(["vendor/src/devices.cpp", "vendor/src/hid.cpp", "src/bridge.cpp"].map(PathBuf::from));
    let mut b = cc::Build::new();
    b.cpp(true).std("c++17").include("vendor/src").files(files).warnings(false);
    for (name, value) in [("NOMINMAX", None), ("_CRT_SECURE_NO_WARNINGS", None), ("UNICODE", None), ("_UNICODE", None), ("_WIN32_WINNT", Some("0x0A00")), ("WINVER", Some("0x0A00"))] {
        b.define(name, value);
    }
    for flag in ["/permissive-", "/EHsc", "/utf-8", "/Gy", "/Gw"] {
        b.flag_if_supported(flag);
    }
    b.compile("batteryhub");
    for lib in ["hid", "setupapi", "cfgmgr32", "ole32", "oleaut32", "user32", "advapi32", "runtimeobject", "ws2_32", "bluetoothapis", "bcrypt", "shell32"] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
}
