//! The macOS window's title bar: the title centred (the "expanded" title bar style, as document
//! windows show it) with the app icon in front of it, as the modelled program shows its own.

use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSImage, NSWindowButton, NSWindowToolbarStyle};
use objc2_foundation::{NSData, NSSize, NSString};

/// Styles every window the application has. Returns false while there are none yet, so the
/// caller can try again on the next frame.
pub fn style_title_bar() -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let windows = NSApplication::sharedApplication(mtm).windows();
    if windows.is_empty() {
        return false;
    }
    let bytes = include_bytes!("../../../assets/app-icon/hicolor/32x32/apps/crawlcraft.png");
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes));
    if let Some(i) = &image {
        i.setSize(NSSize::new(16.0, 16.0));
    }
    // The icon button appears only for a window that represents a file: the running program.
    let path = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    for w in windows.iter() {
        w.setToolbarStyle(NSWindowToolbarStyle::Expanded);
        w.setRepresentedFilename(&NSString::from_str(&path));
        if let Some(b) = w.standardWindowButton(NSWindowButton::DocumentIconButton) {
            b.setImage(image.as_deref());
        }
    }
    true
}
