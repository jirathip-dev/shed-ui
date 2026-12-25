use std::sync::Arc;

use axum::extract::{Request, State};
use axum::response::Html;

use crate::Error;
use crate::hub::Hub;

/// Text for a page.
pub fn plain(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A page with nothing to do on it.
pub fn page(title: &str, about: &str) -> Html<String> {
    let look = ":root{color-scheme:light dark;font:15px system-ui}\
        body{display:grid;place-content:center;min-height:90vh;margin:0 24px;text-align:center}\
        h1{font-size:20px;margin:0}p{opacity:.7}";
    let (title, about) = (plain(title), plain(about));
    Html(format!(
        "<!doctype html><meta charset=utf-8><title>shed-ui</title><style>{look}</style>\
        <main><h1>{title}</h1><p>{about}</p></main>"
    ))
}

/// Where the browser ends after a person signed in to an MCP server.
pub async fn back(State(hub): State<Arc<Hub>>, request: Request) -> Html<String> {
    let address = format!("http://localhost{}", request.uri());
    let done = tokio::task::spawn_blocking(move || hub.arrive(&address)).await;
    match done.unwrap_or_else(|_| Err(Error("Signing in failed".into()))) {
        Ok(name) => page(&format!("Signed in to {name}"), "You can close this page."),
        Err(why) => page("Signing in did not work", &why.0),
    }
}
