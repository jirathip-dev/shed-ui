use std::cell::RefCell;
use std::path::Path;

use block2::DynBlock;
use gpui::{App, NativeView, Window};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSString, NSURL};
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationType, WKWebView,
    WKWebViewConfiguration, WKWebsiteDataStore,
};

use crate::Web;

#[derive(Default)]
struct Kept {
    pressed: RefCell<Option<String>>,
    file: Option<String>,
}

define_class!(
    // SAFETY: NSObject has no subclassing rules, and the class has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShedUiSheetKeeper"]
    #[ivars = Kept]
    struct Keeper;

    // SAFETY: NSObjectProtocol has no rules of its own.
    unsafe impl NSObjectProtocol for Keeper {}

    // SAFETY: The method has the signature WKNavigationDelegate declares, and answers its handler once.
    unsafe impl WKNavigationDelegate for Keeper {
        // SAFETY: As above.
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn stay(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            answer: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // SAFETY: The action is live, on the main thread WebKit calls this on.
            let (request, kind) = unsafe { (action.request(), action.navigationType()) };
            let address = request.URL().and_then(|u| u.absoluteString());
            let address = address.map_or_default(|a| a.to_string());
            // SAFETY: As above; the frame lives as long as the action.
            let inner = unsafe { action.targetFrame().is_some_and(|f| !f.isMainFrame()) };
            let file = self.ivars().file.as_deref();
            let own = file.is_some_and(|f| address.split('#').next() == Some(f));
            if own || address.starts_with("about:blank") || inner && kind != WKNavigationType::LinkActivated {
                answer.call((WKNavigationActionPolicy::Allow,));
                return;
            }
            if kind == WKNavigationType::LinkActivated && address.starts_with("https://") {
                self.ivars().pressed.replace(Some(address));
            }
            answer.call((WKNavigationActionPolicy::Cancel,));
        }
    }
);

/// One page of given HTML. It keeps nothing, and a link in it goes nowhere by itself.
pub struct Sheet {
    web: Web,
    keeper: Retained<Keeper>,
}

impl Sheet {
    /// Show `html` in this window; none when the window cannot hold it.
    pub fn new(html: &str, window: &mut Window, cx: &mut App) -> Option<Self> {
        let sheet = Self::with(Kept::default(), window, cx)?;
        sheet.show(html);
        Some(sheet)
    }

    /// Show a file that may use the files of the folder `within`; none when the window cannot hold it.
    pub fn open(file: &Path, within: &Path, window: &mut Window, cx: &mut App) -> Option<Self> {
        let url = |path: &Path| NSURL::fileURLWithPath(&NSString::from_str(&path.display().to_string()));
        let (file, within) = (url(file), url(within));
        let kept = Kept {
            file: Some(file.absoluteString()?.to_string()),
            ..Kept::default()
        };
        let sheet = Self::with(kept, window, cx)?;
        // SAFETY: The view is live, on the main thread it was made on.
        unsafe { sheet.web.view.loadFileURL_allowingReadAccessToURL(&file, &within) };
        Some(sheet)
    }

    fn with(kept: Kept, window: &mut Window, cx: &mut App) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let keeper = Keeper::alloc(main).set_ivars(kept);
        // SAFETY: Keeper is a plain NSObject whose init takes nothing.
        let keeper: Retained<Keeper> = unsafe { msg_send![super(keeper), init] };
        // SAFETY: These are WebKit's documented constructors and setters, on the main thread.
        let config = unsafe {
            let config = WKWebViewConfiguration::new(main);
            config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main));
            config
        };
        let web = Web::with(&config, main, window, cx)?;
        // SAFETY: The view is live, and the keeper lives as long as it.
        unsafe {
            web.view.setAllowsBackForwardNavigationGestures(false);
            web.view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*keeper)));
        }
        Some(Self { web, keeper })
    }

    pub fn show(&self, html: &str) {
        // SAFETY: The view is live, on the main thread it was made on.
        unsafe { self.web.view.loadHTMLString_baseURL(&NSString::from_str(html), None) };
    }

    /// The element that shows the page.
    #[must_use]
    pub fn element(&self) -> NativeView {
        self.web.element()
    }

    /// Run a script; `then` hears the text it ends with, or why it failed.
    pub fn run(&self, script: &str, then: impl FnOnce(Result<String, String>) + 'static) {
        self.web.run(script, then);
    }

    /// The link that was pressed since the last look.
    #[must_use]
    pub fn pressed(&self) -> Option<String> {
        self.keeper.ivars().pressed.take()
    }
}
