//! On macOS, records SDK 15 as the one the desktop binary was built against. AppKit picks its
//! window design from that number: with it, the title stays centred in the title bar (as the
//! modelled program shows it) instead of moving to the left beside the window buttons.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg-bin=crawlcraft=-Wl,-platform_version,macos,11.0,15.0");
    }
}
