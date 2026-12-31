use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use super::Level;
use crate::auth::hash;
use crate::hub::Hub;
use crate::{Error, fail, now};

/// The way back, for a link that goes both ways.
#[derive(Serialize, Deserialize)]
pub struct Back {
    pub url: String,
    pub code: String,
}

/// What a computer says when it wants to be linked.
#[derive(Serialize, Deserialize)]
pub struct Ask {
    pub code: String,
    /// The id of the computer that asks.
    pub from: String,
    pub name: String,
    pub level: Level,
    /// Whether what the person does in an app there counts like their own hand here.
    #[serde(default)]
    pub trusted: bool,
    #[serde(default)]
    pub back: Option<Back>,
}

/// Who answered, and the token that lets the other one in.
#[derive(Serialize, Deserialize)]
pub struct Me {
    pub id: String,
    pub name: String,
    pub token: String,
    /// Why the way back did not work.
    #[serde(default)]
    pub trouble: Option<String>,
}

impl Hub {
    /// What other computers know this service by.
    pub fn own_id(&self) -> String {
        let mut id = hash(&format!("computer {}", self.local));
        id.truncate(16);
        id
    }

    fn linked_by(&self, ask: &Ask) -> Result<Me, Error> {
        let known = ask.from.len() == 16 && ask.from.chars().all(|c| c.is_ascii_hexdigit());
        if !known {
            return fail("That is no computer with shed-ui");
        }
        if ask.from == self.own_id() {
            return fail("That is this computer itself");
        }
        self.gate.codes.redeem(&ask.code, now())?;
        let name: String = ask.name.chars().filter(|c| !c.is_control()).take(60).collect();
        let (own, token) = self.let_in(&name, ask.level, Some(ask.from.clone()))?;
        let back = ask.back.as_ref();
        let trouble = back.and_then(|b| {
            self.link_computer(&b.url, &b.code, (ask.level, ask.trusted), None)
                .err()
        });
        if ask.trusted && ask.level > Level::Read && trouble.is_none() {
            self.trust(&own, true)?;
        }
        Ok(Me {
            id: self.own_id(),
            name: self.config.called(),
            token,
            trouble: trouble.map(|e| e.0),
        })
    }
}

/// Another computer links itself to this one with a code from here.
pub async fn join(State(hub): State<Arc<Hub>>, Json(ask): Json<Ask>) -> Response {
    let done = tokio::task::spawn_blocking(move || hub.linked_by(&ask)).await;
    match done.unwrap_or_else(|_| fail("That did not work")) {
        Ok(me) => Json(me).into_response(),
        Err(e) => (StatusCode::FORBIDDEN, e.0).into_response(),
    }
}

/// A linked computer says that it forgets this one.
pub async fn part(State(hub): State<Arc<Hub>>, headers: HeaderMap) -> StatusCode {
    let gone = move || {
        let who = hub.outsider(&headers).filter(|o| o.computer.is_some())?;
        hub.drop_outsider(&who.id).ok()
    };
    match tokio::task::spawn_blocking(gone).await {
        Ok(Some(())) => StatusCode::NO_CONTENT,
        _ => StatusCode::UNAUTHORIZED,
    }
}
