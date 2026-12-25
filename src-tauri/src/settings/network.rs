use super::*;

pub const NO_WAY_OUT: &str = "http://the-proxy-address-is-not-valid.invalid:1";

pub fn ban_ip(text: &str) -> Option<std::net::IpAddr> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(ip) = t.parse::<std::net::IpAddr>() {
        return Some(ip);
    }
    if let Ok(addr) = t.parse::<std::net::SocketAddr>() {
        return Some(addr.ip());
    }
    t.trim_start_matches('[')
        .split(']')
        .next()
        .and_then(|h| h.parse().ok())
}

impl Settings {
    pub fn proxy_url(&self) -> Option<String> {
        if self.proxy_mode != "manual" || self.proxy_host.is_empty() {
            return None;
        }
        let host = if self.proxy_host.contains(':') && !self.proxy_host.starts_with('[') {
            format!("[{}]", self.proxy_host)
        } else {
            self.proxy_host.clone()
        };
        let proxy = || {
            let address = format!("{}://{host}:{}", self.proxy_type, self.proxy_port);
            let mut url = url::Url::parse(&address).ok()?;
            url.host_str().filter(|h| !h.is_empty())?;
            if !self.proxy_user.is_empty() {
                url.set_username(&self.proxy_user).ok()?;
                url.set_password(Some(&self.proxy_password)).ok()?;
            }
            Some(url.to_string().trim_end_matches('/').to_string())
        };
        Some(proxy().unwrap_or_else(|| NO_WAY_OUT.into()))
    }

    pub fn dns_servers(&self) -> Vec<std::net::IpAddr> {
        if self.dns_mode != "custom" || self.tor_enabled {
            return Vec::new();
        }
        crate::net::preset_servers(&self.dns_provider).unwrap_or_else(|| {
            self.dns_custom
                .iter()
                .find(|d| d.name == self.dns_provider)
                .map(|d| crate::net::parse_servers(&d.servers))
                .unwrap_or_default()
        })
    }

    pub fn tor_stops_torrents(&self) -> bool {
        self.tor_enabled && self.tor_block_torrents
    }

    pub fn media_proxy(&self) -> Option<String> {
        if self.tor_enabled {
            Some(self.tor_proxy.clone())
        } else {
            self.proxy_url()
        }
    }

    pub fn remote_differs(&self, other: &Settings) -> bool {
        self.remote_enabled != other.remote_enabled
            || self.remote_port != other.remote_port
            || self.remote_password != other.remote_password
            || self.remote_lan != other.remote_lan
            || self.remote_local_only != other.remote_local_only
    }

    pub fn network_differs(&self, other: &Settings) -> bool {
        self.tls_accept_invalid_certs != other.tls_accept_invalid_certs
            || self.block_insecure_redirects != other.block_insecure_redirects
            || self.require_tls13 != other.require_tls13
            || self.block_private_links != other.block_private_links
            || self.tor_enabled != other.tor_enabled
            || self.tor_proxy != other.tor_proxy
            || self.spread_connections != other.spread_connections
            || self.proxy_mode != other.proxy_mode
            || self.proxy_url() != other.proxy_url()
            || self.proxy_bypass != other.proxy_bypass
            || self.dns_servers() != other.dns_servers()
            || self.bind_address != other.bind_address
    }

    pub fn bind_ip(&self) -> Option<std::net::IpAddr> {
        self.bind_address.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn through(kind: &str, host: &str) -> Settings {
        Settings {
            proxy_mode: "manual".into(),
            proxy_type: kind.into(),
            proxy_host: host.into(),
            proxy_port: 8080,
            ..Default::default()
        }
    }

    #[test]
    fn a_wrong_proxy_address_lets_nothing_out() {
        for host in ["not a host", "a b", "[::1", "::g", "%%%", "http://"] {
            let s = through("http", host);
            assert_eq!(s.proxy_url().as_deref(), Some(NO_WAY_OUT), "{host}");
            assert_eq!(s.media_proxy().as_deref(), Some(NO_WAY_OUT), "{host}");
        }
        assert!(reqwest::Proxy::all(NO_WAY_OUT).is_ok());
        assert_eq!(
            through("socks5h", "::1").proxy_url().as_deref(),
            Some("socks5h://[::1]:8080")
        );
        assert_eq!(
            through("http", "proxy.example").proxy_url().as_deref(),
            Some("http://proxy.example:8080")
        );
        assert_eq!(through("http", "").proxy_url(), None);
    }
}
