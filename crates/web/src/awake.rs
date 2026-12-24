use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

/// Keeps macOS from slowing the app down while it is out of sight, until this is dropped.
pub struct Awake(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Awake {
    #[must_use]
    pub fn new(reason: &str) -> Self {
        let how = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep;
        Self(NSProcessInfo::processInfo().beginActivityWithOptions_reason(how, &NSString::from_str(reason)))
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: This is the token the same process info gave, and it is given back once.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}
