use std::fmt::Write as _;
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use sha2::{Digest as _, Sha256};
use shed_ui_core::Device;

use crate::{Error, fail, now};

/// The id of the client that reads the token from this machine's own disk.
pub const LOCAL: &str = "local";
const CODE_LIFE: u64 = 300;
const TRIES: u8 = 5;
const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| Error(format!("random: {e}")))?;
    Ok(bytes)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, b| {
        write!(out, "{b:02x}").ok();
        out
    })
}

pub fn new_id() -> Result<String, Error> {
    random::<8>().map(|b| hex(&b))
}

pub fn new_token() -> Result<String, Error> {
    random::<32>().map(|b| hex(&b))
}

/// The HMAC-SHA256 of `text`, as RFC 2104 makes it.
pub fn seal(secret: &[u8], text: &[u8]) -> Vec<u8> {
    let mut key = [0_u8; 64];
    let short = Sha256::digest(secret);
    let secret = if secret.len() > key.len() { &short[..] } else { secret };
    key.iter_mut().zip(secret).for_each(|(k, s)| *k = *s);
    let inner = Sha256::new().chain_update(key.map(|k| k ^ 0x36)).chain_update(text);
    let outer = Sha256::new().chain_update(key.map(|k| k ^ 0x5c));
    outer.chain_update(inner.finalize()).finalize().to_vec()
}

/// The same seal, in letters and digits.
pub fn sealed(secret: &[u8], text: &[u8]) -> String {
    hex(&seal(secret, text))
}

pub fn hash(token: &str) -> String {
    hash_bytes(token.as_bytes())
}

pub fn hash_bytes(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// The token this machine's own apps use, made on first run and readable by its owner only.
pub fn local_token(file: &Path) -> Result<String, Error> {
    if let Ok(text) = std::fs::read_to_string(file)
        && text.trim().len() == 64
    {
        return Ok(text.trim().to_owned());
    }
    let token = new_token()?;
    std::fs::remove_file(file).ok();
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file)?;
    out.write_all(token.as_bytes())?;
    Ok(token)
}

struct Code {
    text: String,
    expires: u64,
    tries: u8,
}

/// The one pairing code that is open, if any.
#[derive(Default)]
pub struct Pairing(Mutex<Option<Code>>);

impl Pairing {
    /// A fresh code, replacing any open one, with when it expires.
    pub fn open(&self) -> Result<(String, u64), Error> {
        let letter = |b: &u8| LETTERS.get(usize::from(b % 32)).copied().map_or('A', char::from);
        let text: String = random::<8>()?.iter().map(letter).collect();
        let expires = now() + CODE_LIFE;
        let code = Code {
            text: text.clone(),
            expires,
            tries: 0,
        };
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(code);
        Ok((text, expires))
    }

    /// The open code, with when it expires.
    pub fn shown(&self, at: u64) -> Option<(String, u64)> {
        let slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        slot.as_ref()
            .filter(|c| c.expires > at)
            .map(|c| (c.text.clone(), c.expires))
    }

    /// Use the open code up. Five wrong tries close it.
    pub fn redeem(&self, given: &str, at: u64) -> Result<(), Error> {
        let given: String = given
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_uppercase();
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(code) = slot.as_mut().filter(|c| c.expires > at) else {
            *slot = None;
            return fail("No pairing code is open. Make a new one on your computer.");
        };
        if hash(&code.text) == hash(&given) {
            *slot = None;
            return Ok(());
        }
        code.tries += 1;
        if code.tries >= TRIES {
            *slot = None;
            return fail("Too many wrong codes. Make a new one on your computer.");
        }
        fail("That code is not right")
    }
}

pub fn device(name: &str) -> Result<Device, Error> {
    let name: String = name.trim().chars().take(60).collect();
    let name = if name.is_empty() { "Device".to_owned() } else { name };
    Ok(Device {
        id: new_id()?,
        name,
        created: now(),
        seen: now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    #[test]
    fn a_code_works_once_in_time_and_closes_after_five_misses() {
        let pairing = Pairing::default();
        assert!(pairing.redeem("ABCD2345", 0).is_err());
        let (code, expires) = pairing.open().unwrap();
        assert!(pairing.redeem(&code, expires).is_err());
        let (code, _) = pairing.open().unwrap();
        let spaced = format!("{} {}", code[..4].to_lowercase(), &code[4..]);
        pairing.redeem(&spaced, now()).unwrap();
        assert!(pairing.redeem(&code, now()).is_err());
        let (code, _) = pairing.open().unwrap();
        for _ in 0..5 {
            assert!(pairing.redeem("0", now()).is_err());
        }
        assert!(pairing.redeem(&code, now()).is_err());
    }

    #[test]
    fn the_local_token_is_private_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("token");
        let token = local_token(&file).unwrap();
        assert_eq!(local_token(&file).unwrap(), token);
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
