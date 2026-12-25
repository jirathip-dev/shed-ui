use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;
use shed_ui_forge::text;

use crate::{Error, fail};

const LIST: &str = "https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json";
const NAME: &str = "chrome-headless-shell";
const KNOWN: [&str; 12] = [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
    "/usr/bin/brave-browser",
    "/usr/bin/microsoft-edge",
    "/snap/bin/chromium",
    "/usr/local/bin/chromium",
];

fn platform() -> &'static str {
    match (cfg!(target_os = "macos"), cfg!(target_arch = "aarch64")) {
        (true, true) => "mac-arm64",
        (true, false) => "mac-x64",
        (false, true) => "linux-arm64",
        (false, false) => "linux64",
    }
}

/// The browser that was fetched for agents, with its version.
pub fn own(folder: &Path) -> Option<(PathBuf, String)> {
    let all = std::fs::read_dir(folder.join("got")).ok()?;
    all.flatten().find_map(|e| {
        let program = e.path().join(format!("{NAME}-{}", platform())).join(NAME);
        program
            .is_file()
            .then(|| (program, e.file_name().to_string_lossy().into_owned()))
    })
}

/// The browser agents use: the named one, their own, or an installed one.
pub fn find(named: Option<&Path>, folder: &Path) -> Option<PathBuf> {
    if let Some(named) = named {
        return named.is_file().then(|| named.to_owned());
    }
    let known = || KNOWN.iter().map(PathBuf::from).find(|p| p.is_file());
    own(folder).map(|(program, _)| program).or_else(known)
}

/// Where the newest one is, out of the published list.
pub fn newest(list: &Value) -> Option<(String, String)> {
    let stable = list.pointer("/channels/Stable")?;
    let all = stable.pointer(&format!("/downloads/{NAME}"))?.as_array()?;
    let ours = all.iter().find(|d| text(d, "/platform") == platform())?;
    let (version, url) = (text(stable, "/version"), text(ours, "/url"));
    let plain = version.split('.').all(|p| p.parse::<u32>().is_ok());
    let there = url.starts_with("https://storage.googleapis.com/chrome-for-testing-public/");
    (plain && there).then_some((version, url))
}

/// Fetch a browser for agents and put it in place of the one before.
pub fn fetch(folder: &Path) -> Result<String, Error> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("shed-ui")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_mins(4))
        .build()
        .map_err(|e| Error(e.to_string()))?;
    let get = |url: &str| {
        let answer = client
            .get(url)
            .send()
            .and_then(reqwest::blocking::Response::error_for_status);
        answer.map_err(|e| Error(format!("The browser could not be fetched: {e}")))
    };
    let list: Value = get(LIST)?.json().map_err(|e| Error(e.to_string()))?;
    let Some((version, url)) = newest(&list) else {
        return fail("There is no browser for this system");
    };
    let new = folder.join("new");
    std::fs::remove_dir_all(&new).ok();
    let at = new.join(&version);
    std::fs::create_dir_all(&at)?;
    let zip = new.join("browser.zip");
    let bytes = get(&url)?.bytes().map_err(|e| Error(e.to_string()))?;
    std::fs::write(&zip, bytes)?;
    let done = Command::new("unzip").arg("-q").arg(&zip).arg("-d").arg(&at).output();
    let done = done.map_err(|_| Error("Install unzip on this computer first".into()))?;
    std::fs::remove_file(&zip)?;
    if !done.status.success() {
        return fail(format!(
            "The browser could not be unpacked: {}",
            String::from_utf8_lossy(&done.stderr).trim()
        ));
    }
    let got = folder.join("got");
    std::fs::remove_dir_all(&got).ok();
    std::fs::rename(&new, &got)?;
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_published_place_is_fetched_from() {
        let list = |version: &str, url: &str| {
            json!({"channels": {"Stable": {"version": version, "downloads": {NAME: [
                {"platform": "win64", "url": "https://example.com"}, {"platform": platform(), "url": url}]}}}})
        };
        let good = "https://storage.googleapis.com/chrome-for-testing-public/1.2/x.zip";
        assert_eq!(newest(&list("1.2", good)), Some(("1.2".into(), good.into())));
        assert_eq!(newest(&list("../1", good)), None);
        assert_eq!(newest(&list("1.2", "https://example.com/x.zip")), None);
    }

    #[test]
    fn a_named_browser_has_to_be_there() {
        let dir = tempfile::tempdir().unwrap();
        let named = dir.path().join("chrome");
        assert_eq!(find(Some(&named), dir.path()), None);
        std::fs::write(&named, "").unwrap();
        assert_eq!(find(Some(&named), dir.path()), Some(named));
        let own_at = dir.path().join(format!("got/1.2/{NAME}-{}", platform()));
        std::fs::create_dir_all(&own_at).unwrap();
        std::fs::write(own_at.join(NAME), "").unwrap();
        assert_eq!(own(dir.path()).unwrap().1, "1.2");
        assert_eq!(find(None, dir.path()), Some(own_at.join(NAME)));
    }
}
