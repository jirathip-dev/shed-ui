use std::path::Path;

use crate::Error;
use crate::git::run;

const OLDEST: (u32, u32) = (2, 31);

/// Why the git of a computer cannot be used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unfit {
    /// In plain words, with what helps.
    pub why: String,
    /// What git or the system said, which may hold folders.
    pub said: String,
}

impl Unfit {
    fn started(said: &str) -> Self {
        Self {
            why: "Git cannot be started. Install it, on a Mac with the command xcode-select --install".into(),
            said: said.trim().to_owned(),
        }
    }
}

fn too_old(said: &str) -> Option<Unfit> {
    let mut parts = said.split_whitespace().nth(2)?.split('.').map(str::parse::<u32>);
    let found = (parts.next()?.ok()?, parts.next()?.ok()?);
    let ((major, minor), (least, more)) = (found, OLDEST);
    (found < OLDEST).then(|| Unfit {
        why: format!("Git {major}.{minor} is too old. Install {least}.{more} or newer"),
        said: said.trim().to_owned(),
    })
}

/// Why the git of this computer cannot be used, if so.
#[must_use]
pub fn unfit() -> Option<Unfit> {
    judged(run(Path::new("/"), "git", &["--version"]))
}

fn judged(told: Result<(bool, String, String), Error>) -> Option<Unfit> {
    match told {
        Ok((true, said, _)) => too_old(&said),
        Ok((false, _, said)) => Some(Unfit::started(&said)),
        Err(said) => Some(Unfit::started(&said.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fail;

    #[test]
    fn only_a_git_that_is_too_old_is_turned_away() {
        for good in [
            "git version 2.31.0",
            "git version 2.43.0",
            "git version 3.0.1 (Apple Git-155)",
            "git",
        ] {
            assert_eq!(too_old(good), None, "{good}");
        }
        for bad in ["git version 2.30.9", "git version 1.99.windows.1"] {
            let unfit = too_old(bad).unwrap();
            assert!(unfit.why.contains("Install 2.31") && unfit.said == bad, "{unfit:?}");
        }
        assert_eq!(unfit(), None);
        let raw = "xcrun: no tools at /some/folder";
        for told in [Ok((false, String::new(), format!("{raw}\n"))), fail(raw)] {
            let unfit = judged(told).unwrap();
            assert!(unfit.why.starts_with("Git cannot be started. Install it") && unfit.said == raw);
        }
    }
}
