// macOS: embeds Info.plist in the executable (__TEXT,__info_plist section), so
// macOS finds the Bluetooth and audio capture usage descriptions even when
// the binary runs outside PodBoost.app (e.g. `cargo run`).
// Windows: embeds the icon and version info (needs rc.exe or windres).
fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => {
            let plist = dir.join("Info.plist");
            println!("cargo:rerun-if-changed=Info.plist");
            println!("cargo:rustc-link-arg=-Wl,-sectcreate,__TEXT,__info_plist,{}", plist.display());
        }
        // Only when building on Windows (the resource compiler is there).
        #[cfg(windows)]
        Ok("windows") => {
            println!("cargo:rerun-if-changed=packaging/windows/podboost.ico");
            let mut res = winresource::WindowsResource::new();
            res.set_icon(&dir.join("packaging/windows/podboost.ico").display().to_string());
            res.set("ProductName", "PodBoost");
            res.set("FileDescription", "PodBoost");
            res.set("CompanyName", "EPMA - Everton");
            res.set("LegalCopyright", "MIT License");
            if let Err(e) = res.compile() {
                println!("cargo:warning=couldn't embed the Windows icon: {e}");
            }
        }
        _ => {}
    }
}
