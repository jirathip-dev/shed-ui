use std::cell::Cell;
use std::rc::Rc;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{
    NSDate, NSDictionary, NSHTTPCookie, NSHTTPCookieDomain, NSHTTPCookieExpires, NSHTTPCookieName, NSHTTPCookiePath,
    NSHTTPCookieSameSitePolicy, NSHTTPCookieSecure, NSHTTPCookieValue, NSString,
};

use super::Store;

/// One thing a site remembers, as another browser kept it.
#[derive(Clone, Default, PartialEq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    /// With a dot in front it also counts for the sites below it.
    pub host: String,
    pub path: String,
    pub secure: bool,
    /// Whether scripts of the page may not see it.
    pub hidden: bool,
    /// When it ends, in seconds since 1970; none when the app closes.
    pub ends: Option<f64>,
    /// `lax` or `strict`, or nothing.
    pub site: Option<String>,
}

impl Cookie {
    fn made(&self) -> Option<Retained<NSHTTPCookie>> {
        let text = |s: &str| Retained::into_super(Retained::into_super(NSString::from_str(s)));
        // SAFETY: These are constant strings that Foundation always has.
        let keys = unsafe {
            [
                (NSHTTPCookieName, self.name.as_str()),
                (NSHTTPCookieValue, self.value.as_str()),
                (NSHTTPCookieDomain, self.host.as_str()),
                (NSHTTPCookiePath, self.path.as_str()),
            ]
        };
        let mut all: Vec<(&NSString, Retained<AnyObject>)> = keys.map(|(k, v)| (k, text(v))).into();
        let hidden = NSString::from_str("HttpOnly");
        // SAFETY: These are constant strings that Foundation always has.
        let (secure, ends, site) = unsafe { (NSHTTPCookieSecure, NSHTTPCookieExpires, NSHTTPCookieSameSitePolicy) };
        all.extend(self.secure.then(|| (secure, text("TRUE"))));
        all.extend(self.hidden.then(|| (&*hidden, text("TRUE"))));
        all.extend(self.site.as_deref().map(|s| (site, text(s))));
        if let Some(at) = self.ends {
            let at = Retained::into_super(NSDate::dateWithTimeIntervalSince1970(at));
            all.push((ends, Retained::into_super(at)));
        }
        let (keys, values): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        let given = NSDictionary::from_retained_objects(&keys, &values);
        // SAFETY: Every value has the class that Foundation documents for its key.
        unsafe { NSHTTPCookie::cookieWithProperties(&given) }
    }
}

impl Store {
    /// Put cookies in, and say how many it took.
    pub fn fill(&self, cookies: &[Cookie], then: impl FnOnce(usize) + 'static) {
        let made: Vec<_> = cookies.iter().filter_map(Cookie::made).collect();
        let Some(store) = MainThreadMarker::new().and_then(|main| self.open(main)) else {
            return then(0);
        };
        if made.is_empty() {
            return then(0);
        }
        let (left, count, then) = (
            Rc::new(Cell::new(made.len())),
            made.len(),
            Rc::new(Cell::new(Some(then))),
        );
        // SAFETY: The store is live and on the main thread.
        let jar = unsafe { store.httpCookieStore() };
        for cookie in made {
            let (left, then, store) = (Rc::clone(&left), Rc::clone(&then), store.clone());
            let done = RcBlock::new(move || {
                let _held = &store;
                left.set(left.get().saturating_sub(1));
                if let Some(then) = (left.get() == 0).then(|| then.take()).flatten() {
                    then(count);
                }
            });
            // SAFETY: WebKit copies the block and calls it once, on the main thread.
            unsafe { jar.setCookie_completionHandler(&cookie, Some(&done)) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foundation_takes_every_part_of_a_cookie() {
        let ends = NSDate::dateWithTimeIntervalSinceNow(86_400.).timeIntervalSince1970();
        let cookie = Cookie {
            name: "sid".into(),
            value: "a=b; c,d".into(),
            host: ".example.com".into(),
            path: "/".into(),
            secure: true,
            hidden: true,
            ends: Some(ends),
            site: Some("strict".into()),
        };
        let made = cookie.made().unwrap();
        assert_eq!(made.value().to_string(), "a=b; c,d");
        assert_eq!(made.domain().to_string(), ".example.com");
        assert!(made.isSecure() && made.isHTTPOnly());
        assert_eq!(made.sameSitePolicy().unwrap().to_string(), "strict");
        assert!((made.expiresDate().unwrap().timeIntervalSince1970() - ends).abs() < 1.);
        let plain = Cookie {
            hidden: false,
            secure: false,
            site: None,
            ends: None,
            host: "example.com".into(),
            ..cookie
        };
        let made = plain.made().unwrap();
        assert!(!made.isSecure() && !made.isHTTPOnly() && made.isSessionOnly());
        assert!(made.sameSitePolicy().is_none() && made.domain().to_string() == "example.com");
    }
}
