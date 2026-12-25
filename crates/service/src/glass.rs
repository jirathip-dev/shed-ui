use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Response};
use shed_ui_core::{Glass, Touch};

use crate::device::{Film, Next};
use crate::hub::Hub;
use crate::{Error, fail};

const STAYS: Duration = Duration::from_secs(8);
const LOOKS: Duration = Duration::from_millis(120);
const MARK: &str = "x-mark";

enum Kind<'a> {
    Page(&'a str),
    Device(&'a str),
}

fn kind(id: &str) -> Result<Kind<'_>, Error> {
    match id.split_once('/') {
        Some(("page", thread)) => Ok(Kind::Page(thread)),
        Some(("device", slot)) => Ok(Kind::Device(slot)),
        _ => fail("There is no such picture"),
    }
}

impl Hub {
    /// The live pictures a thread can show.
    pub fn glasses(&self, thread: &str) -> Vec<Glass> {
        let page = self.page_glass(thread).into_iter();
        page.chain(self.device_glasses(thread)).collect()
    }

    fn glimpse(&self, id: &str) -> Result<Vec<u8>, Error> {
        match kind(id)? {
            Kind::Page(thread) => self.page_picture(thread),
            Kind::Device(slot) => self.device_picture(slot),
        }
    }

    fn film(&self, id: &str) -> Result<Option<Arc<Film>>, Error> {
        Ok(match kind(id)? {
            Kind::Page(_) => None,
            Kind::Device(slot) => self.device_film(slot),
        })
    }

    /// Do on a live picture what a person does.
    pub fn touch_glass(&self, id: &str, how: &Touch) -> Result<(), Error> {
        match kind(id)? {
            Kind::Page(thread) => self.touch_page(thread, how),
            Kind::Device(slot) => self.touch_device(slot, how),
        }
    }

    pub fn close_glass(&self, id: &str) -> Result<(), Error> {
        match kind(id)? {
            Kind::Page(thread) => {
                self.close_leaf(thread);
                Ok(())
            }
            Kind::Device(slot) => self.close_device(slot, false),
        }
    }

    fn next_glimpse(&self, id: &str, last: &str) -> Result<Option<(String, Vec<u8>)>, Error> {
        let until = Instant::now() + STAYS;
        loop {
            match self.film(id)?.map(|film| film.next(last, until)) {
                Some(Next::New(mark, bytes)) => return Ok(Some((mark, bytes))),
                Some(Next::Same) => return Ok(None),
                Some(Next::Nothing) | None => {}
            }
            let bytes = self.glimpse(id)?;
            let mark = crate::auth::hash_bytes(&bytes);
            if mark != last {
                return Ok(Some((mark, bytes)));
            }
            if Instant::now() > until {
                return Ok(None);
            }
            std::thread::sleep(LOOKS);
        }
    }

    /// Write down which picture a thread has open.
    pub fn renew_glass(&self, thread: &str) {
        let name = self.glasses(thread).into_iter().next().map(|g| g.about);
        let name = name.as_deref();
        let known = self.world().live(thread).map(|l| l.record.thread.glass.clone());
        if known.is_ok_and(|k| k.as_deref() != name) {
            self.edit(thread, |r| r.thread.glass = name.map(str::to_owned)).ok();
        }
    }
}

/// The next picture of a glass, once it differs from the one the client has.
pub async fn serve(
    State(hub): State<Arc<Hub>>,
    Path((kind, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let last = headers
        .get(MARK)
        .and_then(|m| m.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let done = tokio::task::spawn_blocking(move || hub.next_glimpse(&format!("{kind}/{name}"), &last)).await;
    match done.unwrap_or_else(|_| fail("The picture failed")) {
        Ok(Some((mark, bytes))) => ([(MARK, mark)], bytes).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => crate::http::refuse(StatusCode::NOT_FOUND, e.0),
    }
}
