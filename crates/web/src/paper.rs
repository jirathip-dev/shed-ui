use std::path::Path;
use std::ptr::NonNull;

use gpui::{App, NativeView, Window};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyClass;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::{NSString, NSURL};

use crate::START;

#[link(name = "Quartz", kind = "framework")]
unsafe extern "C" {}

/// One file as the system's own viewer shows it. Dropping it closes the file.
pub struct Paper {
    view: Retained<NSView>,
    native: NativeView,
}

impl Paper {
    /// Show a file in this window; none when the window cannot hold it.
    pub fn new(file: &Path, window: &mut Window, cx: &mut App) -> Option<Self> {
        MainThreadMarker::new()?;
        let class = AnyClass::get(c"QLPreviewView")?;
        // SAFETY: QLPreviewView is a view, and this is its documented constructor, on the main thread.
        let view: Option<Retained<NSView>> = unsafe {
            let empty: Allocated<NSView> = msg_send![class, alloc];
            msg_send![empty, initWithFrame: START, style: 0_usize]
        };
        let view = view?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(&file.display().to_string()));
        // SAFETY: A file's NSURL is a preview item, and the view keeps it.
        unsafe {
            let _: () = msg_send![&*view, setAutostarts: false];
            let _: () = msg_send![&*view, setPreviewItem: &*url];
        }
        // SAFETY: The view is a live NSView that no other view holds, and only GPUI places it.
        let native = unsafe { NativeView::new(NonNull::from(&*view).cast(), window, cx) }.ok()?;
        Some(Self { view, native })
    }

    /// The element that shows the file.
    #[must_use]
    pub fn element(&self) -> NativeView {
        self.native.clone()
    }
}

impl Drop for Paper {
    fn drop(&mut self) {
        // SAFETY: The view is live and is not asked for anything after this.
        unsafe {
            let _: () = msg_send![&*self.view, close];
        }
    }
}
