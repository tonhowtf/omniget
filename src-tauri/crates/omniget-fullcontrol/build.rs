fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // WHY: this program runs with full rights, so it only loads libraries from the system folder.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    println!("cargo:rerun-if-changed=../../icons/icon.ico");
    let mut about = tauri_winres::WindowsResource::new();
    about
        .set_icon("../../icons/icon.ico")
        .set("ProductName", "OmniGet")
        .set("FileDescription", "OmniGet Full Control")
        .set("CompanyName", "OmniGet")
        .set("LegalCopyright", "GPL-3.0")
        .set("OriginalFilename", "omniget-fullcontrol.exe");
    if let Err(e) = about.compile() {
        println!("cargo:warning=the program has no version information: {e}");
    }
}
