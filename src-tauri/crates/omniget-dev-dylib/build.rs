fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-env-changed=OMNIGET_SYSTEM_LD");
        if std::env::var("PROFILE").as_deref() == Ok("debug")
            && std::env::var("OMNIGET_SYSTEM_LD").as_deref() != Ok("1")
        {
            for candidate in ["/opt/homebrew/bin/ld64.lld", "/usr/local/bin/ld64.lld"] {
                if std::path::Path::new(candidate).is_file() {
                    println!("cargo:rustc-link-arg=-fuse-ld={candidate}");
                    break;
                }
            }
        }
        // WHY: rustc passes -exported_symbols_list for Rust dylibs on macOS, hiding native C symbols from bundled static archives that downstream crates call from generic monomorphizations.
        println!("cargo:rustc-link-arg=-ObjC");
        println!("cargo:rustc-link-arg=-Wl,-exported_symbol,_sqlite3_*");
        println!("cargo:rustc-link-arg=-Wl,-u,_objc2_exception_helper_0_1_try_catch");
        println!("cargo:rustc-link-arg=-Wl,-exported_symbol,_objc2_exception_helper_*");
    }
}
