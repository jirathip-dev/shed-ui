use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};
use shed_ui_core::{applet, sketch};

use super::Wanted;
use super::carry::{self, Envelope};
use super::reach::Near;
use super::speak::{Ask, Refusal, number};
use crate::auth::{hash, new_id, new_token};
use crate::hub::Hub;
use crate::now;
use crate::outside::Outsider;

const LONGEST: u64 = 60 * 60;
const SHORTEST: u64 = 60;
const MOST: usize = 32;
const GRACE: u64 = 5 * 60;
const PROVEN: u64 = 24 * 60 * 60;
const FAILED: u64 = 10;

/// How the calls to an address went.
#[derive(Debug, Clone, Default)]
pub struct Health {
    pub last: Option<u64>,
    pub error: Option<&'static str>,
    pub since: Option<u64>,
}

/// An address that is called for some events.
#[derive(Debug, Clone)]
pub struct Post {
    /// Tells a renewed subscription from one that ended.
    pub born: String,
    pub who: String,
    pub url: reqwest::Url,
    pub wanted: Wanted,
    pub secret: Vec<u8>,
    before: Option<(Vec<u8>, u64)>,
    pub ends: u64,
    /// Everything up to here was taken or given up.
    pub cursor: String,
    pub health: Health,
}

impl Post {
    /// The secrets that sign now.
    pub fn secrets(&self) -> Vec<Vec<u8>> {
        let before = self.before.iter().filter(|(_, until)| *until > now());
        let mut all = vec![self.secret.clone()];
        all.extend(before.map(|(secret, _)| secret.clone()));
        all
    }
}

struct Proof {
    failed: Option<&'static str>,
    until: u64,
}

/// The addresses apps want to be called at, for as long as the service runs.
#[derive(Default)]
pub struct Posts {
    all: Mutex<BTreeMap<String, Post>>,
    proofs: Mutex<BTreeMap<(String, String), Proof>>,
}

impl Posts {
    pub fn all(&self) -> MutexGuard<'_, BTreeMap<String, Post>> {
        let mut all = self.all.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, p| p.ends > now());
        all
    }

    /// How many calls an app has asked for.
    pub fn of(&self, who: &str) -> usize {
        self.all().values().filter(|p| p.who == who).count()
    }

    pub fn get(&self, id: &str, born: &str) -> Option<Post> {
        self.all().get(id).filter(|p| p.born == born).cloned()
    }

    pub fn change(&self, id: &str, born: &str, change: impl FnOnce(&mut Post)) {
        if let Some(post) = self.all().get_mut(id).filter(|p| p.born == born) {
            change(post);
        }
    }

    pub fn drop(&self, id: &str, born: &str) {
        self.all().retain(|known, p| known != id || p.born != born);
    }

    fn proofs(&self) -> MutexGuard<'_, BTreeMap<(String, String), Proof>> {
        let mut all = self.proofs.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, p| p.until > now());
        all
    }
}

fn secret(delivery: &Value) -> Result<Vec<u8>, Refusal> {
    let given = delivery.get("secret").and_then(Value::as_str).unwrap_or_default();
    let bytes = given.strip_prefix("whsec_").and_then(applet::unfold);
    bytes
        .filter(|b| (24..=64).contains(&b.len()))
        .ok_or_else(|| Refusal::wrong("delivery.secret must be whsec_ and 24 to 64 bytes in base64"))
}

fn id_of(who: &str, url: &str, wanted: &Wanted) -> String {
    let w = wanted;
    let key = json!([who, url, w.kind, w.threads, w.projects, w.workflows, w.subagents]);
    let whole = hash(&key.to_string());
    format!("sub_{}", whole.get(..24).unwrap_or(&whole))
}

fn at(params: &Value) -> Result<(&Value, &str), Refusal> {
    let delivery = params.get("delivery").filter(|d| d.is_object());
    let delivery = delivery.ok_or_else(|| Refusal::wrong("delivery must be an object"))?;
    let mode = delivery.get("mode").and_then(Value::as_str).unwrap_or("webhook");
    if mode != "webhook" {
        let data = json!({"feature": "deliveryMode", "value": mode});
        return Err(Refusal::new(-32026, "Unsupported", data));
    }
    let url = delivery.get("url").and_then(Value::as_str);
    Ok((delivery, url.ok_or_else(|| Refusal::wrong("delivery.url is missing"))?))
}

fn broken() -> Refusal {
    Refusal::new(-32603, "The service failed on that call", Value::Null)
}

fn moment(at: u64) -> String {
    let at = i64::try_from(at)
        .ok()
        .and_then(|at| jiff::Timestamp::from_second(at).ok());
    at.map_or_default(|at| at.to_string())
}

fn stands(post: &Post) -> Value {
    let health = &post.health;
    let mut told = json!({
        "active": true, "lastDeliveryAt": health.last.map(moment), "lastError": health.error,
    });
    if let (Some(since), Some(told)) = (health.since, told.as_object_mut()) {
        told.insert("failedSince".into(), json!(moment(since)));
    }
    told
}

impl Hub {
    /// The hosts the person let apps be called at, although they are not public.
    pub fn near(&self) -> Near {
        Near(self.world().db.get("outside.hosts").ok().flatten().unwrap_or_default())
    }

    fn prove(&self, post: &Post, id: &str) -> Result<(), Refusal> {
        let posts = &self.gate.log.posts;
        let key = (post.who.clone(), post.url.to_string());
        let refused = |reason: &str| {
            let data = json!({"reason": reason});
            Err(Refusal::new(-32027, "CallbackEndpointError", data))
        };
        let known = posts.proofs().get(&key).map(|p| p.failed);
        match known {
            Some(None) => return Ok(()),
            Some(Some(reason)) => return refused(reason),
            None => {}
        }
        let nonce = new_token().map_err(|_| broken())?;
        let body = json!({"type": "verification", "challenge": nonce}).to_string();
        let letter = Envelope::new(Some("verification"), body).map_err(|_| broken())?;
        let failed = carry::prove(&self.near(), post, id, &letter, &nonce).err();
        let until = now() + if failed.is_some() { FAILED } else { PROVEN };
        posts.proofs().insert(key, Proof { failed, until });
        failed.map_or(Ok(()), refused)
    }

    /// Call an address about events from now on, or go on doing so.
    pub fn subscribe(self: &Arc<Self>, who: &Outsider, params: &Value, ask: &Ask) -> Result<Value, Refusal> {
        let (delivery, url) = at(params)?;
        let secret = secret(delivery)?;
        let ttl = number(params, "ttlMs")?.map_or(LONGEST, |ms| ms / 1_000);
        let url = self.near().refuse(url).map_err(Refusal::wrong)?;
        let id = id_of(&who.id, url.as_str(), &ask.wanted);
        let (log, posts) = (&self.gate.log, &self.gate.log.posts);
        let ends = now() + ttl.clamp(SHORTEST, LONGEST);
        if let Some(post) = posts.all().get_mut(&id) {
            if post.secret != secret {
                let old = std::mem::replace(&mut post.secret, secret);
                post.before = Some((old, now() + GRACE));
            }
            post.ends = ends;
            return Ok(json!({
                "resultType": "complete", "id": id, "refreshBefore": moment(ends),
                "cursor": post.cursor, "truncated": false, "deliveryStatus": stands(post),
            }));
        }
        let full = || {
            Refusal::new(
                -32025,
                "ResourceExhausted",
                json!({"limit": "subscriptions", "max": MOST}),
            )
        };
        if posts.of(&who.id) >= MOST {
            return Err(full());
        }
        let (cursor, truncated) = log.start(ask.cursor.as_deref(), ask.since);
        let post = Post {
            born: new_id().map_err(|_| broken())?,
            who: who.id.clone(),
            url,
            wanted: ask.wanted.clone(),
            secret,
            before: None,
            ends,
            cursor: cursor.clone(),
            health: Health::default(),
        };
        self.prove(&post, &id)?;
        let born = post.born.clone();
        {
            let mut all = posts.all();
            if all.values().filter(|p| p.who == who.id).count() >= MOST {
                return Err(full());
            }
            all.insert(id.clone(), post);
        }
        tokio::spawn(carry::deliver(Arc::clone(self), id.clone(), born));
        Ok(json!({
            "resultType": "complete", "id": id, "refreshBefore": moment(ends),
            "cursor": cursor, "truncated": truncated,
        }))
    }

    /// Stop calling an address.
    pub fn unsubscribe(&self, who: &Outsider, params: &Value, wanted: &Wanted) -> Result<Value, Refusal> {
        let (_, url) = at(params)?;
        let url = reqwest::Url::parse(url).map_err(|_| Refusal::wrong("The address is not one"))?;
        let id = id_of(&who.id, url.as_str(), wanted);
        match self.gate.log.posts.all().remove(&id) {
            Some(_) => Ok(json!({"resultType": "complete"})),
            None => Err(Refusal::new(-32023, "NotFound", json!({"kind": "subscription"}))),
        }
    }
}

/// How a call is signed, with every secret that is good now.
pub fn signed(secrets: &[Vec<u8>], name: &str, at: u64, body: &str) -> String {
    let text = format!("{name}.{at}.{body}");
    let one = |secret: &Vec<u8>| format!("v1,{}", sketch::fold(&crate::auth::seal(secret, text.as_bytes())));
    let all: Vec<String> = secrets.iter().map(one).collect();
    all.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_signed_as_standard_webhooks_writes_it() {
        let key = applet::unfold("MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw").unwrap();
        let said = signed(
            &[key.clone(), key],
            "msg_p5jXN8AQM9LWM0D4loKWxJek",
            1_614_265_330,
            r#"{"test": 2432232314}"#,
        );
        let one = "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=";
        assert_eq!(said, format!("{one} {one}"));
    }

    #[test]
    fn a_secret_must_be_long_and_well_written() {
        let of = |text: String| secret(&json!({"secret": text})).is_ok();
        assert!(of(format!("whsec_{}", sketch::fold(&[7; 24]))));
        assert!(of(format!("whsec_{}", sketch::fold(&[7; 64]))));
        assert!(!of(format!("whsec_{}", sketch::fold(&[7; 23]))));
        assert!(!of(format!("whsec_{}", sketch::fold(&[7; 65]))));
        assert!(!of(sketch::fold(&[7; 32])));
        assert!(!of("whsec_???".into()));
    }

    #[test]
    fn a_wish_keeps_its_name() {
        let wish = |kind: &str| Wanted {
            kind: kind.into(),
            ..Wanted::default()
        };
        let (a, b) = (wish("pr.watch_wake"), wish("thread.needs_input"));
        let id = id_of("me", "https://a.example.com/", &a);
        assert_eq!(id, id_of("me", "https://a.example.com/", &a));
        assert_ne!(id, id_of("me", "https://a.example.com/", &b));
        assert_ne!(id, id_of("other", "https://a.example.com/", &a));
    }
}
