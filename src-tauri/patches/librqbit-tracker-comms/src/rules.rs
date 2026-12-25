use std::{
    net::IpAddr,
    sync::{Arc, LazyLock},
};

use anyhow::{Context, bail};
use parking_lot::RwLock;
use url::{Host, Url};

type Blocked = Arc<dyn Fn(IpAddr) -> bool + Send + Sync>;

#[derive(Clone, Default)]
struct Rules {
    announce_ip: Option<IpAddr>,
    guard_local: bool,
    resolve: bool,
    blocked: Option<Blocked>,
}

static RULES: LazyLock<RwLock<Rules>> = LazyLock::new(Default::default);

pub fn set_tracker_rules(announce_ip: Option<IpAddr>, guard_local: bool, resolve: bool) {
    *RULES.write() = Rules {
        announce_ip,
        guard_local,
        resolve,
        blocked: None,
    };
}

pub fn set_tracker_filter(blocked: Blocked) {
    RULES.write().blocked = Some(blocked);
}

pub(crate) fn announce_ip() -> Option<IpAddr> {
    RULES.read().announce_ip
}

pub(crate) fn announce_ip_field() -> u32 {
    match announce_ip() {
        Some(IpAddr::V4(ip)) => u32::from(ip),
        _ => 0,
    }
}

impl Rules {
    fn check(&self, url: &Url, ip: IpAddr) -> anyhow::Result<()> {
        let ip = ip.to_canonical();
        if self.guard_local
            && ip.is_loopback()
            && url.scheme() != "udp"
            && !url.path().starts_with("/announce")
        {
            bail!("trackers on this computer need a path that starts with /announce");
        }
        if self.blocked.as_ref().is_some_and(|blocked| blocked(ip)) {
            bail!("the tracker's address {ip} is in the IP filter");
        }
        Ok(())
    }
}

pub(crate) fn check_address(url: &Url, ip: IpAddr) -> anyhow::Result<()> {
    let rules = RULES.read().clone();
    rules.check(url, ip)
}

pub(crate) async fn check_tracker(url: &Url) -> anyhow::Result<()> {
    let rules = RULES.read().clone();
    if !rules.guard_local && rules.blocked.is_none() {
        return Ok(());
    }
    match url.host().context("missing host")? {
        Host::Ipv4(ip) => rules.check(url, ip.into()),
        Host::Ipv6(ip) => rules.check(url, ip.into()),
        Host::Domain(name) if name.trim_end_matches('.').eq_ignore_ascii_case("localhost") => {
            rules.check(url, std::net::Ipv4Addr::LOCALHOST.into())
        }
        Host::Domain(name) if rules.resolve => {
            let port = url.port_or_known_default().unwrap_or(80);
            for addr in tokio::net::lookup_host((name, port)).await? {
                rules.check(url, addr.ip())?;
            }
            Ok(())
        }
        Host::Domain(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(rules: &Rules, url: &str, ip: &str) -> bool {
        rules
            .check(&Url::parse(url).unwrap(), ip.parse().unwrap())
            .is_ok()
    }

    #[test]
    fn local_trackers_need_an_announce_path() {
        let rules = Rules {
            guard_local: true,
            ..Default::default()
        };
        assert!(allowed(&rules, "http://a.example/announce", "127.0.0.1"));
        assert!(allowed(&rules, "http://a.example/announce.php", "::1"));
        assert!(!allowed(&rules, "http://a.example/admin?x=1", "127.0.0.1"));
        assert!(!allowed(&rules, "https://a.example/", "::ffff:127.0.0.1"));
        assert!(allowed(&rules, "http://a.example/x", "198.51.100.1"));
        assert!(allowed(&rules, "udp://a.example:80", "127.0.0.1"));
        assert!(allowed(
            &Rules::default(),
            "http://a.example/x",
            "127.0.0.1"
        ));
    }

    #[test]
    fn filtered_addresses_are_not_asked() {
        let rules = Rules {
            blocked: Some(Arc::new(|ip| ip == IpAddr::from([198, 51, 100, 1]))),
            ..Default::default()
        };
        assert!(!allowed(
            &rules,
            "http://a.example/announce",
            "198.51.100.1"
        ));
        assert!(!allowed(
            &rules,
            "udp://a.example:80",
            "::ffff:198.51.100.1"
        ));
        assert!(allowed(&rules, "http://a.example/announce", "198.51.100.2"));
    }
}
