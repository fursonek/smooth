//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    // Keep optional database, networking and monitor APIs out of the loader's
    // critical path. MSVC resolves each import on its first actual use.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-lib=delayimp");
        for dll in ["winsqlite3", "winhttp", "wlanapi", "iphlpapi", "dxva2"] {
            println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}.dll");
        }
    }
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/smooth.ico").set_manifest_file("res/smooth.manifest").set("ProductName", "Smooth").set("FileDescription", "Smooth").set("LegalCopyright", "Smooth contributors, GPL-3.0");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
