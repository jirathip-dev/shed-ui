use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use shed_ui_core::applet::unfold;
use shed_ui_core::sketch::fold;

use crate::{Error, fail};

const HEAD: &str = "-----BEGIN PRIVATE KEY-----";
const TAIL: &str = "-----END PRIVATE KEY-----";
const OPENSSL: &str = "/usr/bin/openssl";

/// A pasted key as OpenSSL reads it, whatever became of its line ends.
pub fn key(pasted: &str) -> Result<String, Error> {
    let inside = pasted.trim().strip_prefix(HEAD).and_then(|t| t.strip_suffix(TAIL));
    let bytes = inside.and_then(unfold).filter(|b| (60..400).contains(&b.len()));
    let Some(bytes) = bytes else {
        return fail("That is not a key from Apple. Paste the whole .p8 file, with its first and last line");
    };
    let mut text = format!("{HEAD}\n");
    for (at, letter) in fold(&bytes).char_indices() {
        if at > 0 && at.is_multiple_of(64) {
            text.push('\n');
        }
        text.push(letter);
    }
    Ok(format!("{text}\n{TAIL}\n"))
}

fn whole(der: &[u8]) -> Option<(&[u8], &[u8])> {
    let (&[2, long], rest) = der.split_first_chunk::<2>()? else {
        return None;
    };
    rest.split_at_checked(long.into())
}

fn plain(der: &[u8]) -> Option<Vec<u8>> {
    let (&[0x30, long], rest) = der.split_first_chunk::<2>()? else {
        return None;
    };
    let (r, rest) = whole(rest.get(..long.into())?)?;
    let (s, _) = whole(rest)?;
    let mut out = Vec::with_capacity(64);
    for number in [r, s] {
        let number = number.strip_prefix(&[0]).unwrap_or(number);
        out.resize(out.len() + 32_usize.checked_sub(number.len())?, 0);
        out.extend(number);
    }
    Some(out)
}

fn part(bytes: &[u8]) -> String {
    fold(bytes).trim_end_matches('=').replace('+', "-").replace('/', "_")
}

fn seal(key: &str, file: &Path) -> Result<Vec<u8>, Error> {
    let mut asked = Command::new(OPENSSL);
    let asked = asked
        .args(["dgst", "-sha256", "-sign", "/dev/stdin"])
        .arg(file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut asked = asked?;
    if let Some(mut way) = asked.stdin.take() {
        way.write_all(key.as_bytes()).ok();
    }
    let answer = asked.wait_with_output()?;
    let sealed = plain(&answer.stdout).filter(|_| answer.status.success());
    sealed.ok_or_else(|| Error("This computer could not sign with that key".into()))
}

/// The token Apple knows a sender by, good for an hour from `at`. The key itself is never on disk outside the database.
pub fn token(key: &str, id: &str, team: &str, at: u64, folder: &Path) -> Result<String, Error> {
    let part_of = |value: Value| part(value.to_string().as_bytes());
    let head = part_of(json!({"alg": "ES256", "kid": id}));
    let text = format!("{head}.{}", part_of(json!({"iss": team, "iat": at})));
    let file = folder.join(format!("push-{}", crate::auth::new_id()?));
    std::fs::write(&file, &text)?;
    let sealed = seal(key, &file);
    std::fs::remove_file(&file).ok();
    Ok(format!("{text}.{}", part(&sealed?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_is_two_numbers_of_the_same_length() {
        let der = [&[0x30, 0x25, 2, 0x20][..], &[7; 32], &[2, 1, 5]].concat();
        let sealed = plain(&der).unwrap();
        assert_eq!((sealed.len(), sealed[0], sealed[62], sealed[63]), (64, 7, 0, 5));
        let der = [&[0x30, 0x26, 2, 0x21, 0][..], &[200; 32], &[2, 1, 5]].concat();
        assert_eq!(plain(&der).unwrap()[0], 200);
        assert_eq!(plain(&[0x30, 9, 2]), None);
        assert_eq!(plain(&[]), None);
    }

    #[test]
    fn a_key_survives_a_field_that_joins_its_lines() {
        let body = fold(&[9; 138]);
        let joined = format!("{HEAD} {} {} {TAIL}", &body[..64], &body[64..]);
        let whole = key(&joined).unwrap();
        assert_eq!(key(&whole).unwrap(), whole);
        assert!(whole.lines().all(|l| l.len() <= 64));
        for wrong in ["", "s3cret", &format!("{HEAD}{TAIL}"), &format!("{HEAD}!{TAIL}")] {
            assert!(key(wrong).is_err(), "{wrong}");
        }
    }
}
