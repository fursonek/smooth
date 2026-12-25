//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    // Optional local provider icons are never required for a clean checkout.
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for name in ["codex-dark.png", "codex-light.png", "antigravity.png"] {
        let file = format!("assets/providers/{name}");
        println!("cargo:rerun-if-changed={file}");
        let bytes = std::fs::read(&file).unwrap_or_default();
        std::fs::write(out.join(name), bytes).expect("write provider icon to build directory");
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/smooth.ico").set_manifest_file("res/smooth.manifest").set("ProductName", "Smooth").set("FileDescription", "Smooth").set("LegalCopyright", "Smooth contributors, GPL-3.0");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
