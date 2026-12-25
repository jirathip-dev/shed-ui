#![cfg(target_os = "macos")]
#![allow(unsafe_code, reason = "WebKit is only reachable through Objective-C")]

mod awake;
mod cookie;
mod paper;
mod sheet;
mod store;

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use gpui::{App, NativeView, Window};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization as _, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSBitmapImageFileType, NSBitmapImageRep, NSImage,
};
use objc2_foundation::{NSDictionary, NSError, NSNumber, NSPoint, NSRect, NSSize, NSString, NSURL, NSURLRequest};
use objc2_web_kit::{
    WKFindConfiguration, WKFindResult, WKNavigationAction, WKSnapshotConfiguration, WKUIDelegate, WKWebView,
    WKWebViewConfiguration, WKWindowFeatures,
};

pub use awake::Awake;
pub use cookie::Cookie;
pub use paper::Paper;
pub use sheet::Sheet;
pub use store::Store;

const START: NSRect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(800., 600.));

define_class!(
    // SAFETY: NSObject has no subclassing rules, and the class has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShedUiWebPolicy"]
    struct Policy;

    // SAFETY: NSObjectProtocol has no rules of its own.
    unsafe impl NSObjectProtocol for Policy {}

    // SAFETY: The method has the signature WKUIDelegate declares.
    unsafe impl WKUIDelegate for Policy {
        // SAFETY: Returning nil tells WebKit that no new view was made.
        #[unsafe(method(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn open_here(
            &self,
            view: &WKWebView,
            _: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _: &WKWindowFeatures,
        ) -> *mut WKWebView {
            // SAFETY: Both objects are live, on the main thread WebKit calls this on.
            unsafe { view.loadRequest(&action.request()) };
            std::ptr::null_mut()
        }
    }
);

/// What a page shows right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub progress: f64,
    pub back: bool,
    pub forward: bool,
}

/// Which picture to take of a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shot {
    Whole,
    Part([f64; 4]),
    Small(f64),
}

/// One page of the embedded browser. Dropping it closes the page.
pub struct Web {
    view: Retained<WKWebView>,
    native: NativeView,
    _policy: Retained<Policy>,
}

fn told(error: *mut NSError) -> Option<String> {
    // SAFETY: WebKit passes a live error or null.
    let error = unsafe { error.as_ref() }?;
    Some(error.localizedDescription().to_string())
}

fn png(image: &NSImage) -> Option<Vec<u8>> {
    let tiff = image.TIFFRepresentation()?;
    let bitmap = NSBitmapImageRep::imageRepWithData(&tiff)?;
    // SAFETY: An empty dictionary asks for nothing.
    let data = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(data.to_vec())
}

impl Web {
    /// Put an empty page in this window; none when the window cannot hold one.
    pub fn new(store: &Store, window: &mut Window, cx: &mut App) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        // SAFETY: These are WebKit's documented constructor and setter, on the main thread.
        let config = unsafe {
            let config = WKWebViewConfiguration::new(main);
            let store = store.open(main)?;
            config.setWebsiteDataStore(&store);
            config
        };
        Self::with(&config, main, window, cx)
    }

    fn with(
        config: &WKWebViewConfiguration,
        main: MainThreadMarker,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        // SAFETY: Policy is a plain NSObject whose init takes nothing.
        let policy: Retained<Policy> = unsafe { msg_send![Policy::alloc(main), init] };
        // SAFETY: These are WebKit's documented constructors and setters, on the main thread.
        let view = unsafe {
            let view = WKWebView::initWithFrame_configuration(WKWebView::alloc(main), START, config);
            view.setAllowsBackForwardNavigationGestures(true);
            view.setInspectable(true);
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*policy)));
            view
        };
        // SAFETY: The view is a live NSView that no other view holds, and only GPUI places it.
        let native = unsafe { NativeView::new(NonNull::from(&*view).cast(), window, cx) }.ok()?;
        Some(Self {
            view,
            native,
            _policy: policy,
        })
    }

    /// The element that shows the page.
    #[must_use]
    pub fn element(&self) -> NativeView {
        self.native.clone()
    }

    pub fn load(&self, address: &str) {
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) {
            // SAFETY: The view is live, on the main thread it was made on.
            unsafe { self.view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
        }
    }

    pub fn back(&self) {
        // SAFETY: The view is live, on the main thread it was made on.
        unsafe { self.view.goBack() };
    }

    pub fn forward(&self) {
        // SAFETY: The view is live, on the main thread it was made on.
        unsafe { self.view.goForward() };
    }

    pub fn reload(&self) {
        // SAFETY: The view is live, on the main thread it was made on.
        unsafe { self.view.reload() };
    }

    pub fn stop(&self) {
        // SAFETY: The view is live, on the main thread it was made on.
        unsafe { self.view.stopLoading() };
    }

    pub fn zoom(&self, scale: f64) {
        // SAFETY: The view is live, on the main thread it was made on.
        unsafe { self.view.setPageZoom(scale) };
    }

    /// What the page is told the person's computer looks like; none: as it is.
    pub fn shade(&self, dark: Option<bool>) {
        // SAFETY: These are constants of AppKit.
        let (night, day) = unsafe { (NSAppearanceNameDarkAqua, NSAppearanceNameAqua) };
        let chosen = dark.and_then(|dark| NSAppearance::appearanceNamed(if dark { night } else { day }));
        self.view.setAppearance(chosen.as_deref());
    }

    /// The browser the page is told it runs in; none: this one.
    pub fn pose(&self, browser: Option<&str>) {
        let browser = browser.map(NSString::from_str);
        // SAFETY: The view is live, on the main thread it was made on.
        unsafe { self.view.setCustomUserAgent(browser.as_deref()) };
    }

    #[must_use]
    pub fn seen(&self) -> Seen {
        // SAFETY: The view is live, on the main thread it was made on.
        unsafe {
            Seen {
                url: self
                    .view
                    .URL()
                    .and_then(|u| u.absoluteString())
                    .map_or_default(|s| s.to_string()),
                title: self.view.title().map_or_default(|s| s.to_string()),
                loading: self.view.isLoading(),
                progress: self.view.estimatedProgress(),
                back: self.view.canGoBack(),
                forward: self.view.canGoForward(),
            }
        }
    }

    /// Select the next place that holds `text`; `then` hears whether there is one.
    pub fn find(&self, text: &str, backwards: bool, then: impl Fn(bool) + 'static) {
        let done = RcBlock::new(move |found: NonNull<WKFindResult>| {
            // SAFETY: WebKit passes a live result.
            then(unsafe { found.as_ref().matchFound() });
        });
        let Some(main) = MainThreadMarker::new() else { return };
        // SAFETY: The view is live, and WebKit copies the block it calls once.
        unsafe {
            let how = WKFindConfiguration::new(main);
            how.setBackwards(backwards);
            self.view
                .findString_withConfiguration_completionHandler(&NSString::from_str(text), Some(&how), &done);
        }
    }

    /// Run a script; `then` hears the text it ends with, or why it failed.
    pub fn run(&self, script: &str, then: impl FnOnce(Result<String, String>) + 'static) {
        let then = Rc::new(RefCell::new(Some(then)));
        let done = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            // SAFETY: WebKit passes a live object or null.
            let text = unsafe { value.as_ref() }.and_then(|v| v.downcast_ref::<NSString>());
            let text = text.map_or_default(ToString::to_string);
            if let Some(then) = then.borrow_mut().take() {
                then(told(error).map_or(Ok(text), Err));
            }
        });
        // SAFETY: The view is live, and WebKit copies the block it calls once.
        unsafe {
            self.view
                .evaluateJavaScript_completionHandler(&NSString::from_str(script), Some(&done));
        }
    }

    /// Take a picture of what is visible, or of a part of it, as a PNG.
    pub fn picture(&self, shot: Shot, then: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let then = Rc::new(RefCell::new(Some(then)));
        let done = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            // SAFETY: WebKit passes a live image or null.
            let bytes = unsafe { image.as_ref() }.and_then(png);
            if let Some(then) = then.borrow_mut().take() {
                then(bytes);
            }
        });
        let Some(main) = MainThreadMarker::new() else { return };
        // SAFETY: The view is live, and WebKit copies the block it calls once.
        unsafe {
            let how = WKSnapshotConfiguration::new(main);
            match shot {
                Shot::Whole => {}
                Shot::Part([left, top, width, height]) => {
                    how.setRect(NSRect::new(NSPoint::new(left, top), NSSize::new(width, height)));
                }
                Shot::Small(width) => how.setSnapshotWidth(Some(&NSNumber::new_f64(width))),
            }
            self.view
                .takeSnapshotWithConfiguration_completionHandler(Some(&how), &done);
        }
    }
}
