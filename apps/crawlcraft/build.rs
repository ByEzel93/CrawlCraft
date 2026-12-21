//! What the desktop program carries for its system.
//!
//! On Windows, its icon and its name and version, for Explorer and the Task Manager.
//!
//! On macOS, SDK 15 as the one the binary was built against. AppKit picks its window design from
//! that number: with it, the title stays centred in the title bar (as the modelled program shows
//! it) instead of moving to the left beside the window buttons.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => describe(),
        Ok("macos") => {
            pretend_sdk();
            Ok(())
        }
        _ => Ok(()),
    }
}

const ICON: &str = "../../assets/app-icon/crawlcraft.ico";

/// The version comes from Cargo.toml by itself.
fn describe() -> std::io::Result<()> {
    let mut r = winresource::WindowsResource::new();
    r.set_icon(ICON).set("ProductName", "CrawlCraft").set("FileDescription", "CrawlCraft").set("OriginalFilename", "crawlcraft.exe");
    r.compile()
}

fn pretend_sdk() {
    // The oldest macOS the binary runs on stays the toolchain's own (Rust's defaults: 11.0 on
    // Apple silicon, 10.12 on Intel), so the linker isn't given two different ones.
    let min = std::env::var("MACOSX_DEPLOYMENT_TARGET")
        .unwrap_or_else(|_| if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") { "11.0".into() } else { "10.12".into() });
    println!("cargo:rustc-link-arg-bin=crawlcraft=-Wl,-platform_version,macos,{min},15.0");
}
