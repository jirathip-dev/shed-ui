use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{CONNECTION, UPGRADE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use hyper_util::rt::TokioIo;
use shed_ui_core::TUNNEL;
use tokio::io::copy_bidirectional;
use tokio::net::TcpStream;

use crate::hub::Hub;

async fn cut_off(hub: &Hub, device: &str) {
    while hub.knows(device) {
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

async fn reach(port: u16) -> std::io::Result<TcpStream> {
    match TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await {
        Ok(server) => Ok(server),
        Err(_) => TcpStream::connect(("::1", port)).await,
    }
}

/// Turn a request into a plain connection to a server on this computer, for as long as the device is paired.
pub async fn open(
    hub: Arc<Hub>,
    device: String,
    port: u16,
    mut request: Request,
) -> Result<Response, (StatusCode, String)> {
    if request.headers().get(UPGRADE).is_none_or(|v| v != TUNNEL) {
        return Err((StatusCode::BAD_REQUEST, "This address is a tunnel".into()));
    }
    let mut server = reach(port)
        .await
        .map_err(|_| (StatusCode::BAD_GATEWAY, format!("Nothing answers on port {port}")))?;
    let upgrade = hyper::upgrade::on(&mut request);
    tokio::spawn(async move {
        let Ok(client) = upgrade.await else { return };
        let mut client = TokioIo::new(client);
        tokio::select! {
            _ = copy_bidirectional(&mut client, &mut server) => (),
            () = cut_off(&hub, &device) => (),
        }
    });
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    response
        .headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("upgrade"));
    response.headers_mut().insert(UPGRADE, HeaderValue::from_static(TUNNEL));
    Ok(response)
}
