// Embeds Info.plist in the executable (__TEXT,__info_plist section), so
// macOS finds the Bluetooth and audio capture usage descriptions even when
// the binary runs outside PodBoost.app (e.g. `cargo run`).
fn main() {
    let plist = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Info.plist");
    println!("cargo:rerun-if-changed=Info.plist");
    println!("cargo:rustc-link-arg=-Wl,-sectcreate,__TEXT,__info_plist,{}", plist.display());
}
