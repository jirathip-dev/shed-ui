mod pages;
mod site;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use shed_client::Calls as _;
use shed_client::proto::tools::{Ref, Source};
use shed_ui_core::{Action, Input, InputKind, Outcome};

pub use pages::{back, page, plain};

use crate::auth::new_token;
use crate::hub::Hub;
use crate::servers::{KEYS, Kept};
use crate::{Error, fail, now};
use site::{Door, Refused};

/// The header that lets an agent in.
pub const HEADER: &str = "Authorization";

const WORD: &str = "sign-in";
const LIFE: u64 = 900;
const EARLY: u64 = 30;

/// Who shed-ui is to a server.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guest {
    id: String,
    secret: Option<String>,
    basic: bool,
}

/// What a person's sign-in gave. shed keeps it as one value.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub token: String,
    refresh: Option<String>,
    until: Option<u64>,
    since: u64,
    at: String,
    guest: Guest,
    resource: String,
}

impl std::fmt::Debug for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grant")
            .field("since", &self.since)
            .finish_non_exhaustive()
    }
}

impl Grant {
    /// Whether its token has run out, or is about to.
    pub fn old(&self) -> bool {
        self.until.is_some_and(|until| until < now() + EARLY)
    }
}

struct Visit {
    name: String,
    project: Option<String>,
    proof: String,
    back: String,
    issuer: Option<String>,
    grant: Grant,
    born: u64,
}

/// The sign-ins to MCP servers that the service knows of now.
#[derive(Default)]
pub struct Desk {
    visits: Mutex<BTreeMap<String, Visit>>,
    held: Mutex<BTreeMap<String, Grant>>,
    shut: Mutex<BTreeMap<String, BTreeSet<String>>>,
    late: Mutex<BTreeSet<String>>,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a value is a sign-in.
pub fn signs(value: &Ref) -> bool {
    matches!(value, Ref::Secret(name) if is_key(name))
}

/// Whether shed keeps a sign-in under that name.
pub fn is_key(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, word)| word == WORD)
}

/// Whether the person signs in to a server, instead of giving it a key.
pub fn applies(source: &Source) -> bool {
    let Source::Http { headers, .. } = source else {
        return false;
    };
    let mut ways = headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case(HEADER));
    ways.all(|(_, value)| signs(value))
}

/// The SHA-256 of a secret, as PKCE sends it ahead.
pub fn proof_of(secret: &str) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let letter = |bits: u32| {
        let at = usize::try_from(bits & 63).unwrap_or_default();
        LETTERS.get(at).copied().map_or('A', char::from)
    };
    let mut out = String::new();
    for three in Sha256::digest(secret.as_bytes()).chunks(3) {
        let bits = three.iter().fold(0_u32, |all, byte| all << 8 | u32::from(*byte));
        let bits = bits << (8 * (3 - three.len()));
        let letters = [18, 12, 6, 0].map(|by| letter(bits >> by));
        out.extend(letters.into_iter().take(three.len() + 1));
    }
    out
}

/// The button that starts signing in to a server.
pub fn action(verb: &str, name: &str, project: Option<&str>) -> Action {
    let title = match verb {
        "enter" => "Sign in",
        "finish" => "Finish signing in",
        _ => "Sign out",
    };
    Action::new(title, format!("tool.{verb}"))
        .arg("name", name)
        .arg("project", project.unwrap_or_default())
}

fn own_client(kept: &Kept) -> Action {
    let id = kept.client.clone().unwrap_or_default();
    action("enter", &kept.server.name, kept.project.as_deref())
        .input(Input::new("client", "Client ID", InputKind::Line).value(id))
        .input(Input::new("secret", "Client secret", InputKind::Secret).hint("Empty when it has none"))
}

fn link(door: &Door, visit: &Visit, state: &str) -> String {
    let mut url = door.enter.clone();
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &visit.grant.guest.id)
        .append_pair("redirect_uri", &visit.back)
        .append_pair("state", state)
        .append_pair("code_challenge", &proof_of(&visit.proof))
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", &door.resource)
        .extend_pairs(door.scope.as_ref().map(|s| ("scope", s)));
    if url.host_str() == Some("accounts.google.com") {
        url.query_pairs_mut()
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent");
    }
    url.into()
}

impl Hub {
    fn back(&self) -> Result<String, Error> {
        let port = self
            .config
            .port
            .ok_or_else(|| Error("The service has no address".into()))?;
        Ok(format!("http://127.0.0.1:{port}/signed-in"))
    }

    /// Whether the browser has not come back yet.
    pub fn expects(&self, kept: &Kept) -> bool {
        let mut visits = lock(&self.desk.visits);
        visits.retain(|_, v| v.born + LIFE > now());
        visits.values().any(|v| kept.is(&v.name, v.project.as_deref()))
    }

    /// Whether the person is signed in to a server.
    pub fn signed(&self, kept: &Kept) -> bool {
        self.latest(&kept.secret(WORD)).is_some()
    }

    fn latest(&self, key: &str) -> Option<u64> {
        self.world().db.get(&format!("signed/{key}")).ok().flatten()
    }

    /// Start signing in to a server, or ask for what it needs to know first.
    pub fn enter(&self, kept: &Kept, client: Option<(&str, &str)>) -> Result<Outcome, Error> {
        let Source::Http { url, .. } = &kept.server.source else {
            return fail("Only a server with an address has a sign-in");
        };
        let (door, back) = (site::find(url)?, self.back()?);
        let guest = match client {
            Some((id, secret)) => Some(door.guest(id, Some(secret.to_owned()).filter(|s| !s.is_empty()))),
            None if kept.client.is_some() => None,
            None => door.register(&back)?,
        };
        let Some(guest) = guest else {
            return Ok(Outcome {
                text: Some(format!(
                    "{} takes only a client that you register with it yourself. Use this address for it to come back to: {back}",
                    kept.server.name
                )),
                ask: Some(own_client(kept)),
                ..Outcome::default()
            });
        };
        let visit = Visit {
            name: kept.server.name.clone(),
            project: kept.project.clone(),
            proof: new_token()?,
            back,
            issuer: door.issuer.clone(),
            grant: Grant {
                token: String::new(),
                refresh: None,
                until: None,
                since: self.latest(&kept.secret(WORD)).unwrap_or(0),
                at: door.token.to_string(),
                guest,
                resource: door.resource.clone(),
            },
            born: now(),
        };
        let state = new_token()?;
        let link = link(&door, &visit, &state);
        let mut visits = lock(&self.desk.visits);
        visits.retain(|_, v| !kept.is(&v.name, v.project.as_deref()));
        visits.insert(state, visit);
        Ok(Outcome {
            link: Some(link),
            text: Some("Go on in the browser. If its last page does not open, choose Finish signing in here".into()),
            ..Outcome::default()
        })
    }

    /// The browser came back from a server. Returns the server's name.
    pub fn arrive(&self, address: &str) -> Result<String, Error> {
        let url = Url::parse(address.trim()).map_err(|_| Error("That is not the whole address".into()))?;
        let words: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
        let word = |key: &str| words.get(key).map(String::as_str);
        let visit = word("state").and_then(|state| lock(&self.desk.visits).remove(state));
        let Some(visit) = visit.filter(|v| v.born + LIFE > now()) else {
            return fail("This sign-in is not expected any more. Start it again in shed-ui");
        };
        let strange = |iss: &str| visit.issuer.as_deref().is_some_and(|known| known != iss);
        if word("iss").is_some_and(strange) {
            return fail("Another server answered. Start again in shed-ui");
        }
        let Some(code) = word("code") else {
            let why = word("error_description").or_else(|| word("error"));
            return fail(why.unwrap_or("The server gave no code"));
        };
        let proof = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &visit.back),
            ("code_verifier", &visit.proof),
        ];
        let grant = site::trade(&visit.grant, &proof).map_err(|e| Error(e.why))?;
        let key = self.need_sign_in(&visit.name, visit.project.as_deref())?;
        self.keep_grant(&mut lock(&self.desk.held), &key, grant)?;
        let shut = lock(&self.desk.shut).remove(&key).unwrap_or_default();
        for thread in &shut {
            self.settle_offer(thread, &key).ok();
        }
        lock(&self.desk.late).extend(shut);
        Ok(visit.name)
    }

    fn keep_grant(&self, held: &mut BTreeMap<String, Grant>, key: &str, grant: Grant) -> Result<(), Error> {
        self.shed()
            .secret_set(Some(KEYS), key, serde_json::to_string(&grant)?)?;
        self.world().db.set(&format!("signed/{key}"), &grant.since)?;
        held.insert(key.to_owned(), grant);
        Ok(())
    }

    /// Sign out of a server.
    pub fn leave_all(&self, kept: &Kept) -> Result<(), Error> {
        lock(&self.desk.visits).retain(|_, v| !kept.is(&v.name, v.project.as_deref()));
        self.leave(&kept.secret(WORD))
    }

    fn leave(&self, key: &str) -> Result<(), Error> {
        lock(&self.desk.held).remove(key);
        if self.latest(key).is_some() {
            self.world().db.remove(&format!("signed/{key}"))?;
            self.shed().secret_rm(Some(KEYS), key)?;
        }
        Ok(())
    }

    fn need_sign_in(&self, name: &str, project: Option<&str>) -> Result<String, Error> {
        let mut all = self.servers();
        let Some(kept) = all.iter_mut().find(|k| k.is(name, project)) else {
            return fail("That server is gone");
        };
        let key = kept.secret(WORD);
        let refs = kept.server.source.refs_mut();
        refs.retain(|name, _| !name.eq_ignore_ascii_case(HEADER));
        refs.insert(HEADER.to_owned(), Ref::Secret(key.clone()));
        self.world().db.set("servers", &all)?;
        Ok(key)
    }

    /// What lets a thread's agent in to a server now. `held` is what its relay has, and the server refused.
    pub fn renew(&self, thread: &str, server: &str, held: Option<Grant>) -> Option<Grant> {
        let project = self.world().thread(thread).ok()?.project.clone();
        let all = self.servers();
        let own = all
            .iter()
            .find(|k| project.is_some() && k.is(server, project.as_deref()));
        let kept = own.or_else(|| all.iter().find(|k| k.is(server, None)))?;
        if !applies(&kept.server.source) {
            return None;
        }
        let key = kept.secret(WORD);
        let mut grants = lock(&self.desk.held);
        let newer = |a: &Grant, b: &Grant| a.since.cmp(&b.since);
        let refused = held.as_ref().map(|h| h.token.clone());
        let best = grants.remove(&key).into_iter().chain(held).max_by(newer);
        let latest = self.latest(&key);
        if best.as_ref().zip(latest).is_some_and(|(b, since)| b.since < since) {
            lock(&self.desk.late).insert(thread.to_owned());
            return None;
        }
        let Some(best) = best.filter(|_| latest.is_some()) else {
            drop(grants);
            self.shut_out(thread, kept, &key);
            return None;
        };
        if !best.old() && refused.as_ref() != Some(&best.token) {
            grants.insert(key, best.clone());
            return Some(best);
        }
        let given = best
            .refresh
            .as_deref()
            .map(|refresh| site::trade(&best, &[("grant_type", "refresh_token"), ("refresh_token", refresh)]));
        match given {
            Some(Ok(new)) => {
                self.keep_grant(&mut grants, &key, new.clone()).ok()?;
                Some(new)
            }
            Some(Err(Refused { gone: false, .. })) => {
                grants.insert(key, best);
                None
            }
            _ => {
                drop(grants);
                self.shut_out(thread, kept, &key);
                None
            }
        }
    }

    fn shut_out(&self, thread: &str, kept: &Kept, key: &str) {
        let (name, project) = (&kept.server.name, kept.project.as_deref());
        self.leave(key).ok();
        self.need_sign_in(name, project).ok();
        let mut shut = lock(&self.desk.shut);
        if shut.entry(key.to_owned()).or_default().insert(thread.to_owned()) {
            drop(shut);
            let about = "Once you did, its tools work from your next message on.";
            let form = action("enter", name, project)
                .confirm(format!("Your browser opens so that you can sign in to {name}."));
            let title = format!("{name} needs you to sign in");
            self.offer(thread, [&title, about], form, key).ok();
        }
    }

    /// Whether a thread's agent has to start again, since the person signed in to one of its servers.
    pub fn is_late(&self, thread: &str) -> bool {
        lock(&self.desk.late).remove(thread)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proof_is_the_digest_of_its_secret() {
        let known = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(proof_of(known), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn a_server_with_a_key_of_its_own_needs_no_sign_in() {
        let with = |headers: &str| {
            let json = format!(r#"{{"a": {{"url": "https://a.test/", "headers": {headers}}}}}"#);
            applies(&crate::servers::read(&json, None).unwrap().remove(0).0.server.source)
        };
        assert!(with("{}") && with(r#"{"X-Team": "one"}"#));
        assert!(!with(r#"{"authorization": "Bearer k"}"#));
        assert!(is_key("p.a.sign-in") && !is_key("a.Authorization") && !is_key("sign-in"));
    }
}
