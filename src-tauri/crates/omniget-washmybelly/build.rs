fn main() {
    println!("cargo:rerun-if-changed=../../icons/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut about = tauri_winres::WindowsResource::new();
    about
        .set_icon("../../icons/icon.ico")
        .set("ProductName", "OmniGet")
        .set("FileDescription", "OmniGet administrator tasks")
        .set("CompanyName", "OmniGet")
        .set(
            "LegalCopyright",
            "Copyright (C) OmniGet contributors. GPL-3.0",
        )
        .set("OriginalFilename", "omniget-elevate.exe");
    if let Err(e) = about.compile() {
        println!("cargo:warning=the program has no version information: {e}");
    }
}
