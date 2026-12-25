use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSError, NSString, NSUUID};
use objc2_web_kit::WKWebsiteDataStore;

/// Where the sign-ins and files of pages are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Store {
    #[default]
    Usual,
    Private,
    Own(String),
}

impl Store {
    /// The id for a new one.
    #[must_use]
    pub fn fresh() -> String {
        NSUUID::new().UUIDString().to_string()
    }

    pub(crate) fn open(&self, main: MainThreadMarker) -> Option<Retained<WKWebsiteDataStore>> {
        // SAFETY: These are WebKit's documented constructors, on the main thread, and the id is not empty.
        unsafe {
            match self {
                Self::Usual => Some(WKWebsiteDataStore::defaultDataStore(main)),
                Self::Private => Some(WKWebsiteDataStore::nonPersistentDataStore(main)),
                Self::Own(id) => {
                    let id = NSUUID::from_string(&NSString::from_str(id))?;
                    Some(WKWebsiteDataStore::dataStoreForIdentifier(&id, main))
                }
            }
        }
    }

    /// Forget everything in one of its own. Its pages must be closed.
    pub fn forget(&self) {
        let Self::Own(id) = self else { return };
        let (Some(id), Some(main)) = (NSUUID::from_string(&NSString::from_str(id)), MainThreadMarker::new()) else {
            return;
        };
        let done = RcBlock::new(|_: *mut NSError| ());
        // SAFETY: WebKit copies the block it calls once, and answers with an error when a page still uses it.
        unsafe { WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&id, &done, main) };
    }
}
