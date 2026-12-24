use std::net::Ipv4Addr;
use std::sync::Arc;

use reqwest::StatusCode;
use reqwest::header::{CONNECTION, UPGRADE};
use shed_ui_core::TUNNEL;
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};

use crate::{Error, Session, Shared, lock};

async fn carry(shared: Arc<Shared>, port: u16, mut app: TcpStream) -> Option<()> {
    let request = shared
        .http
        .get(shared.at(&format!("tunnel/{port}")))
        .bearer_auth(&shared.token)
        .header(CONNECTION, "upgrade")
        .header(UPGRADE, TUNNEL);
    let response = request.send().await.ok()?;
    if response.status() != StatusCode::SWITCHING_PROTOCOLS {
        return None;
    }
    let mut server = response.upgrade().await.ok()?;
    copy_bidirectional(&mut app, &mut server).await.ok()?;
    Some(())
}

impl Session {
    /// Make a server on the service's computer answer here too, on the same port when that is free.
    pub async fn tunnel(&self, port: u16) -> Result<u16, Error> {
        if let Some(here) = lock(&self.shared.tunnels).get(&port) {
            return Ok(*here);
        }
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        let shared = Arc::clone(&self.shared);
        let work = runtime.spawn(async move {
            let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
                Ok(listener) => listener,
                Err(_) => TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?,
            };
            let here = listener.local_addr()?.port();
            lock(&shared.tunnels).insert(port, here);
            tokio::spawn(async move {
                while let Ok((app, _)) = listener.accept().await {
                    tokio::spawn(carry(Arc::clone(&shared), port, app));
                }
                lock(&shared.tunnels).remove(&port);
            });
            Ok::<u16, std::io::Error>(here)
        });
        let done = work.await.map_err(|e| Error::Offline(e.to_string()))?;
        done.map_err(|e| Error::Refused(e.to_string()))
    }
}
