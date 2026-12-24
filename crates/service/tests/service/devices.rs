use crate::rig::{rig, ring, until};
use shed_ui_client::{Link, Session, pair};
use shed_ui_core::{DeviceCall, Reply};

#[test]
fn a_phone_pairs_once_works_and_is_cut_off_when_revoked() {
    let rig = rig();
    let Reply::Code { code, .. } = rig.call(DeviceCall::PairingCode) else {
        panic!()
    };
    let token = pair(&rig.url, &code, "Phone").unwrap().token;
    assert!(pair(&rig.url, &code, "Phone").is_err());
    let phone = Session::open(&rig.url, &token, ring).unwrap();
    until("phone online", || (phone.link() == Link::Online).then_some(()));
    assert!(phone.call(DeviceCall::PairingCode).is_err());
    assert!(phone.call(DeviceCall::List).is_err());
    let Reply::Devices { devices } = rig.call(DeviceCall::List) else {
        panic!()
    };
    assert_eq!(devices[0].name, "Phone");
    rig.call(DeviceCall::Revoke {
        device: devices[0].id.clone(),
    });
    rig.project(false);
    until("phone cut off", || (phone.link() == Link::Unpaired).then_some(()));
    let stranger = Session::open(&rig.url, "wrong", ring).unwrap();
    until("stranger refused", || (stranger.link() == Link::Unpaired).then_some(()));
    assert!(!rig.hub.knows(&devices[0].id));
}

#[test]
fn a_tunnel_reaches_a_server_here_only_for_a_paired_device() {
    use std::io::{Read as _, Write as _};
    let rig = rig();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for client in server.incoming() {
            let mut client = client.unwrap();
            let mut heard = [0; 4];
            client.read_exact(&mut heard).unwrap();
            client.write_all(&[heard.as_slice(), b" pong"].concat()).unwrap();
        }
    });
    let here = rig.runtime.block_on(rig.session.tunnel(port)).unwrap();
    assert_ne!(here, port);
    let mut app = std::net::TcpStream::connect(("127.0.0.1", here)).unwrap();
    app.write_all(b"ping").unwrap();
    let mut said = String::new();
    app.read_to_string(&mut said).unwrap();
    assert_eq!(said, "ping pong");

    let mut stranger = std::net::TcpStream::connect(rig.url.trim_start_matches("http://")).unwrap();
    let ask = format!(
        "GET /api/v1/tunnel/{port} HTTP/1.1\r\nhost: x\r\nconnection: upgrade\r\nupgrade: shed-ui-tunnel\r\n\r\n"
    );
    stranger.write_all(ask.as_bytes()).unwrap();
    let mut status = [0; 12];
    stranger.read_exact(&mut status).unwrap();
    assert_eq!(&status, b"HTTP/1.1 401");
}
