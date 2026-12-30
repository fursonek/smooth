//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    println!("cargo:rustc-check-cfg=cfg(bundled_reader)");
    println!("cargo:rerun-if-env-changed=SMOOTH_T3_WSL");
    if std::env::var_os("SMOOTH_T3_WSL").is_some() {
        println!("cargo:rustc-cfg=bundled_reader");
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/smooth.ico")
        .set_manifest_file("res/smooth.manifest")
        .set("ProductName", "Smooth")
        .set("FileDescription", "Smooth")
        .set("CompanyName", "Smooth contributors")
        .set("OriginalFilename", "smooth.exe")
        .set("InternalName", "smooth")
        .set("LegalCopyright", "Smooth contributors, GPL-3.0");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
