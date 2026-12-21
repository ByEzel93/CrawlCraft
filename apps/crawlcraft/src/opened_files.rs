//! Files the Finder hands the app: a double click on a saved crawl, "Open With", or a drop on the Dock icon. They
//! arrive as an Apple event, which winit doesn't pass on.
//!
//! The one module with `unsafe` (AGENTS.md, "This repository"): the calls into Objective-C have no safe form.
#![allow(unsafe_code)]

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol};
use objc2::{AnyThread, DefinedClass, define_class, msg_send, sel};
use objc2_app_kit::NSApplicationWillFinishLaunchingNotification;
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter};

/// Apple's codes for "open these documents" and for what an event is about.
const CORE_SUITE: u32 = u32::from_be_bytes(*b"aevt");
const OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

struct Desk {
    files: Sender<PathBuf>,
    /// Woken for each file, once there is a window.
    window: Arc<OnceLock<egui::Context>>,
}

define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "CrawlCraftOpenedFiles"]
    #[ivars = Desk]
    struct Listener;

    impl Listener {
        /// The place to ask for these events: late enough for AppKit not to take them back, early enough for the file
        /// that started the app.
        #[unsafe(method(willFinishLaunching:))]
        fn will_finish_launching(&self, _: &NSNotification) {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            // SAFETY: The method takes an object, a selector and two four-letter codes and returns nothing. The
            // selector is the method below, which takes the two descriptors such a handler gets. The manager doesn't
            // retain the handler, and `OpenedFiles` keeps it for as long as the app runs.
            let () = unsafe {
                msg_send![&manager, setEventHandler: self, andSelector: sel!(openDocuments:withReplyEvent:), forEventClass: CORE_SUITE, andEventID: OPEN_DOCUMENTS]
            };
        }

        #[unsafe(method(openDocuments:withReplyEvent:))]
        fn open_documents(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            // SAFETY: The method takes a four-letter code and returns a descriptor or nil.
            let list: Option<Retained<NSAppleEventDescriptor>> = unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
            for file in list.iter().flat_map(|l| paths(l)) {
                let _ = self.ivars().files.send(file);
            }
            if let Some(ctx) = self.ivars().window.get() {
                ctx.request_repaint();
            }
        }
    }

    // SAFETY: NSObjectProtocol has no rules of its own.
    unsafe impl NSObjectProtocol for Listener {}
);

/// The files a descriptor names: a list of them, or one alone.
fn paths(d: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    let one = |d: &NSAppleEventDescriptor| d.fileURLValue().and_then(|u| u.to_file_path());
    // Its items count from 1. What isn't a list has none.
    let listed: Vec<PathBuf> = (1..=d.numberOfItems()).filter_map(|i| d.descriptorAtIndex(i)).filter_map(|d| one(&d)).collect();
    if listed.is_empty() { one(d).into_iter().collect() } else { listed }
}

pub struct OpenedFiles {
    /// Kept alive: neither the notification centre nor the event manager does.
    _listener: Retained<Listener>,
    files: Receiver<PathBuf>,
    window: Arc<OnceLock<egui::Context>>,
}

impl OpenedFiles {
    /// Call before the application runs, or the file that started it is lost.
    pub fn listen() -> OpenedFiles {
        let (tx, files) = channel();
        let window = Arc::new(OnceLock::new());
        let this = Listener::alloc().set_ivars(Desk { files: tx, window: window.clone() });
        // SAFETY: `init` is NSObject's.
        let listener: Retained<Listener> = unsafe { msg_send![super(this), init] };
        // SAFETY: The selector is a method of the listener that takes the notification. The name is a constant of
        // AppKit. The centre holds the listener weakly.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &listener,
                sel!(willFinishLaunching:),
                Some(NSApplicationWillFinishLaunchingNotification),
                None,
            );
        }
        OpenedFiles { _listener: listener, files, window }
    }

    /// Has the window woken when a file comes.
    pub fn wake(&self, ctx: &egui::Context) {
        let _ = self.window.set(ctx.clone());
    }

    /// The file to show, once. A window shows one crawl, so of several it is the last.
    pub fn take(&self) -> Option<PathBuf> {
        self.files.try_iter().last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSURL;

    #[test]
    fn the_files_of_an_event_are_read_from_a_list_or_alone() {
        let file = |p: &str| NSAppleEventDescriptor::descriptorWithFileURL(&NSURL::from_file_path(p).expect("a path"));
        let list = NSAppleEventDescriptor::listDescriptor();
        assert!(paths(&list).is_empty());
        list.insertDescriptor_atIndex(&file("/tmp/a b.crawlcraft"), 1);
        list.insertDescriptor_atIndex(&file("/tmp/ı.crawlcraft"), 2);
        assert_eq!(paths(&list), [PathBuf::from("/tmp/a b.crawlcraft"), PathBuf::from("/tmp/ı.crawlcraft")]);
        assert_eq!(paths(&file("/tmp/one.crawlcraft")), [PathBuf::from("/tmp/one.crawlcraft")]);
    }
}
