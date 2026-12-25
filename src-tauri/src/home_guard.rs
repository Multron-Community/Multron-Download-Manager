use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use url::Url;

use crate::util;

const WATCH: Duration = Duration::from_secs(60);
const MOST: usize = 512;

#[derive(Default)]
pub struct HomeGuard {
    watched: Mutex<HashMap<String, Instant>>,
    inside: Mutex<HashSet<String>>,
}

fn plain(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

pub fn private_address(address: &SocketAddr) -> bool {
    match address.ip() {
        std::net::IpAddr::V4(ip) => util::private_v4(ip),
        std::net::IpAddr::V6(ip) => util::private_v6(ip),
    }
}

impl HomeGuard {
    fn is_inside(&self, url: &Url) -> bool {
        util::private_network_link(url.as_str())
            || url
                .host_str()
                .is_some_and(|h| self.inside.lock().contains(&plain(h)))
    }

    pub fn allows(&self, from: &Url, to: &Url) -> bool {
        if self.is_inside(from) {
            return true;
        }
        if util::private_network_link(to.as_str()) {
            return false;
        }
        if let Some(url::Host::Domain(host)) = to.host() {
            let mut watched = self.watched.lock();
            if watched.len() >= MOST {
                watched.retain(|_, since| since.elapsed() < WATCH);
            }
            watched.insert(plain(host), Instant::now());
        }
        true
    }

    pub fn found(&self, host: &str, addresses: &[SocketAddr]) -> std::io::Result<()> {
        if !addresses.iter().any(private_address) {
            return Ok(());
        }
        let host = plain(host);
        let watched = self
            .watched
            .lock()
            .get(&host)
            .is_some_and(|since| since.elapsed() < WATCH);
        if watched {
            return Err(std::io::Error::other(
                "refused a redirect to an address in your local network",
            ));
        }
        let mut inside = self.inside.lock();
        if inside.len() >= MOST {
            inside.clear();
        }
        inside.insert(host);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    fn at(address: &str) -> Vec<SocketAddr> {
        vec![address.parse().unwrap()]
    }

    #[test]
    fn a_public_site_cannot_redirect_to_a_name_that_leads_home() {
        let guard = HomeGuard::default();
        assert!(guard.allows(&url("https://a.example/x"), &url("http://Evil.example./y")));
        for home in [
            "192.168.1.1:80",
            "127.0.0.1:80",
            "10.0.0.8:80",
            "169.254.1.1:80",
            "[::1]:80",
            "[fd00::1]:80",
            "[::ffff:192.168.1.1]:80",
            "[64:ff9b::c0a8:101]:80",
        ] {
            assert!(guard.found("evil.example", &at(home)).is_err(), "{home}");
        }
        let mut both = at("93.184.216.34:80");
        both.extend(at("192.168.1.1:80"));
        assert!(guard.found("evil.example", &both).is_err());
        assert!(guard.found("evil.example", &at("93.184.216.34:80")).is_ok());
        assert!(!guard.allows(&url("https://a.example/"), &url("http://192.168.1.1/")));
        assert!(!guard.allows(&url("https://a.example/"), &url("http://router.lan/")));
    }

    #[test]
    fn own_servers_at_home_still_redirect() {
        let guard = HomeGuard::default();
        guard
            .found("nas.example.org", &at("192.168.1.5:80"))
            .unwrap();
        assert!(guard.allows(
            &url("http://nas.example.org/"),
            &url("https://nas.example.org/")
        ));
        assert!(guard
            .found("nas.example.org", &at("192.168.1.5:443"))
            .is_ok());
        assert!(guard.allows(
            &url("http://nas.example.org/"),
            &url("http://192.168.1.6/file")
        ));
        assert!(guard.allows(
            &url("http://192.168.1.5/"),
            &url("http://media.example.org/")
        ));
        assert!(guard
            .found("media.example.org", &at("192.168.1.7:80"))
            .is_ok());
    }

    #[test]
    fn thousands_of_names_do_not_fill_the_memory() {
        let guard = HomeGuard::default();
        for i in 0..5000 {
            guard.allows(
                &url("https://a.example/"),
                &url(&format!("https://h{i}.example/")),
            );
            let _ = guard.found(&format!("n{i}.example"), &at("10.0.0.1:80"));
        }
        assert!(guard.inside.lock().len() <= MOST);
        assert!(guard.watched.lock().len() <= 5000);
    }
}
