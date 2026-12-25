use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs as _};
use std::time::Duration;

use reqwest::Url;
use reqwest::blocking::{Client, Response};
use reqwest::redirect::Policy;

const PATIENCE: Duration = Duration::from_secs(10);

/// The hosts that may get calls although they are not public, or not https.
#[derive(Debug, Clone, Default)]
pub struct Near(pub Vec<String>);

const CLOSED_4: [(Ipv4Addr, u32); 15] = [
    (Ipv4Addr::UNSPECIFIED, 8),
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
    (Ipv4Addr::new(127, 0, 0, 0), 8),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 0, 0, 0), 24),
    (Ipv4Addr::new(192, 0, 2, 0), 24),
    (Ipv4Addr::new(192, 88, 99, 0), 24),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(198, 18, 0, 0), 15),
    (Ipv4Addr::new(198, 51, 100, 0), 24),
    (Ipv4Addr::new(203, 0, 113, 0), 24),
    (Ipv4Addr::new(224, 0, 0, 0), 4),
    (Ipv4Addr::new(240, 0, 0, 0), 4),
];

const CLOSED_6: [(Ipv6Addr, u32); 4] = [
    (Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 23),
    (Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16),
    (Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0), 20),
];

fn public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(a) => !CLOSED_4
            .iter()
            .any(|(net, bits)| (a.to_bits() ^ net.to_bits()) >> (32 - bits) == 0),
        IpAddr::V6(a) => {
            let open = a.to_bits() >> 125 == 1;
            open && !CLOSED_6
                .iter()
                .any(|(net, bits)| (a.to_bits() ^ net.to_bits()) >> (128 - bits) == 0)
        }
    }
}

impl Near {
    fn holds(&self, url: &Url) -> bool {
        url.host_str()
            .is_some_and(|h| self.0.iter().any(|n| n.eq_ignore_ascii_case(h)))
    }

    /// Why an address cannot get calls.
    pub fn refuse(&self, text: &str) -> Result<Url, String> {
        let url = Url::parse(text).map_err(|_| "The address is not one".to_owned())?;
        if url.scheme() != "https" && !(url.scheme() == "http" && self.holds(&url)) {
            return Err("The address must start with https://".into());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("The address must hold no name and no password".into());
        }
        self.places(&url).map(|_| url)
    }

    fn places(&self, url: &Url) -> Result<Vec<SocketAddr>, String> {
        let host = url.host_str().unwrap_or_default();
        let port = url.port_or_known_default().unwrap_or(443);
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        let found = (bare, port).to_socket_addrs();
        let found: Vec<SocketAddr> = found.map_err(|_| format!("{host} was not found"))?.collect();
        if found.is_empty() || (!self.holds(url) && !found.iter().all(|a| public(a.ip()))) {
            return Err(format!("{host} is not a public address"));
        }
        Ok(found)
    }

    /// Send a call to the very address that was checked. The error is a word of the protocol.
    pub fn send(&self, url: &Url, headers: &[(&str, String)], body: String) -> Result<Response, &'static str> {
        let places = self.places(url).map_err(|_| "connection_refused")?;
        let client = Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .timeout(PATIENCE)
            .resolve_to_addrs(url.host_str().unwrap_or_default(), &places)
            .build()
            .map_err(|_| "tls_error")?;
        let mut call = client.post(url.clone()).header("content-type", "application/json");
        for (name, value) in headers {
            call = call.header(*name, value);
        }
        let answer = call.body(body).send().map_err(|e| failure(&e))?;
        match answer.status().as_u16() {
            200..300 => Ok(answer),
            410 | 413 => Err("gone"),
            500.. => Err("http_5xx"),
            _ => Err("http_4xx"),
        }
    }
}

fn failure(why: &reqwest::Error) -> &'static str {
    let mut text = String::new();
    let mut source: Option<&dyn std::error::Error> = Some(why);
    while let Some(e) = source {
        text.push_str(&e.to_string().to_lowercase());
        source = e.source();
    }
    if why.is_timeout() {
        "timeout"
    } else if ["certificate", "tls", "ssl", "handshake"]
        .iter()
        .any(|w| text.contains(w))
    {
        "tls_error"
    } else {
        "connection_refused"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_get_calls() {
        for closed in [
            "127.0.0.1",
            "10.1.2.3",
            "100.100.1.1",
            "169.254.169.254",
            "192.168.1.1",
            "255.255.255.255",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:10.0.0.1",
            "2001:db8::1",
        ] {
            assert!(!public(closed.parse().unwrap()), "{closed}");
        }
        for open in ["1.1.1.1", "100.128.0.1", "172.32.0.1", "2606:4700::1111"] {
            assert!(public(open.parse().unwrap()), "{open}");
        }
    }

    #[test]
    fn an_address_must_be_https_unless_the_person_named_it() {
        let none = Near::default();
        let named = Near(vec!["127.0.0.1".into()]);
        for bad in [
            "http://1.1.1.1/a",
            "https://127.0.0.1/a",
            "https://[::1]/a",
            "https://a:b@1.1.1.1/",
            "ftp://1.1.1.1",
            "no",
        ] {
            assert!(none.refuse(bad).is_err(), "{bad}");
        }
        assert!(none.refuse("https://1.1.1.1/a").is_ok());
        assert!(named.refuse("http://127.0.0.1:9/a").is_ok() && named.refuse("http://1.1.1.1/a").is_err());
    }
}
