use super::*;

pub(super) fn redirect_policy(
    block_insecure: bool,
    guard: Option<Arc<HomeGuard>>,
) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 15 {
            return attempt.error("too many redirects");
        }
        let downgrade = attempt.url().scheme() == "http"
            && attempt
                .previous()
                .last()
                .is_some_and(|p| p.scheme() == "https");
        if block_insecure && downgrade {
            let host = attempt.url().host_str().unwrap_or("?").to_string();
            return attempt.error(format!(
                "refused a redirect from HTTPS to unencrypted HTTP ({host})"
            ));
        }
        let refused = guard.as_ref().is_some_and(|guard| {
            attempt
                .previous()
                .last()
                .is_some_and(|from| !guard.allows(from, attempt.url()))
        });
        if refused {
            return attempt.error("refused a redirect to an address in your local network");
        }
        attempt.follow()
    })
}

pub(super) fn engine_tuning(s: &Settings) -> librqbit::Tuning {
    let (from, to) = (s.torrent_out_port_from, s.torrent_out_port_to);
    librqbit::Tuning {
        dials_per_second: s.torrent_dials_per_second,
        connections: s.torrent_max_connections,
        request_window: s.torrent_request_window,
        block_privileged_ports: s.torrent_block_low_ports,
        one_per_address: s.torrent_one_per_address,
        local_unlimited: !s.torrent_limit_local,
        outgoing_ports: match (from, to) {
            (0, 0) => None,
            (0, one) | (one, 0) => Some((one, one)),
            (a, b) => Some((a.min(b), a.max(b))),
        },
        announced_port: s.torrent_announce_port,
    }
}

pub(super) fn own_address() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket.local_addr().ok().map(|a| a.ip())
}

pub(crate) fn build_engine_client(s: &Settings) -> reqwest::Client {
    let guard = s
        .block_private_links
        .then(|| Arc::new(HomeGuard::default()));
    let route = choose_route(reqwest::Client::builder(), s, true, guard.clone());
    finish_engine_client(route, s, guard).expect("http client")
}

pub(super) fn build_web_source_client(s: &Settings) -> Option<(reqwest::Client, Arc<HomeGuard>)> {
    let guard = Arc::new(HomeGuard::default());
    let (proxy, device) = (s.torrent_proxy.trim(), s.torrent_bind_interface.trim());
    let route = if proxy.is_empty() {
        choose_route(reqwest::Client::builder(), s, true, Some(guard.clone()))
    } else {
        let proxy = proxy.replacen("socks5://", "socks5h://", 1);
        reqwest::Client::builder().proxy(reqwest::Proxy::all(proxy).ok()?)
    };
    #[cfg(windows)]
    if !device.is_empty() {
        return None;
    }
    #[cfg(not(windows))]
    let route = match device {
        "" => route,
        device => route.interface(device),
    };
    let strict = s.block_private_links.then(|| guard.clone());
    let client = finish_engine_client(route, s, strict).ok()?;
    Some((client, guard))
}

fn finish_engine_client(
    route: reqwest::ClientBuilder,
    s: &Settings,
    guard: Option<Arc<HomeGuard>>,
) -> reqwest::Result<reqwest::Client> {
    let accept_invalid = s.tls_accept_invalid_certs;
    let block_insecure = s.block_insecure_redirects;
    route
        .http1_only()
        .user_agent(crate::settings::DEFAULT_USER_AGENT)
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(30))
        .pool_max_idle_per_host(64)
        .pool_idle_timeout(Duration::from_secs(90))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30))
        .redirect(redirect_policy(block_insecure, guard))
        .min_tls_version(if s.require_tls13 {
            reqwest::tls::Version::TLS_1_3
        } else {
            reqwest::tls::Version::TLS_1_2
        })
        .danger_accept_invalid_certs(accept_invalid)
        .build()
}

pub(super) fn choose_route(
    mut builder: reqwest::ClientBuilder,
    s: &Settings,
    downloads: bool,
    guard: Option<Arc<HomeGuard>>,
) -> reqwest::ClientBuilder {
    let through = |address: &str| {
        reqwest::Proxy::all(address)
            .or_else(|e| {
                tracing::warn!("the proxy address is not valid: {e}");
                reqwest::Proxy::all(crate::settings::NO_WAY_OUT)
            })
            .expect("a proxy address")
    };
    if s.tor_enabled {
        builder = builder.proxy(through(s.tor_proxy.trim()));
    } else {
        builder = match s.proxy_mode.as_str() {
            "system" => builder,
            "manual" => match s.proxy_url() {
                Some(address) => builder.proxy(
                    through(&address).no_proxy(reqwest::NoProxy::from_string(&s.proxy_bypass)),
                ),
                None => builder.no_proxy(),
            },
            _ if downloads => builder.no_proxy(),
            _ => builder,
        };
        let servers = s.dns_servers();
        if (downloads && s.spread_connections) || !servers.is_empty() || guard.is_some() {
            let resolver = engine::SpreadResolver::new(downloads && s.spread_connections, servers);
            builder = builder.dns_resolver(Arc::new(resolver.guarded(guard)));
        }
    }
    if let Some(ip) = s.bind_ip() {
        builder = builder.local_address(ip);
    }
    builder
}

pub(super) fn build_api_client(s: &Settings) -> reqwest::Client {
    let guard = Arc::new(HomeGuard::default());
    choose_route(reqwest::Client::builder(), s, false, Some(guard.clone()))
        .user_agent(concat!(
            "Multron-Download-Manager/",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .redirect(redirect_policy(true, Some(guard)))
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .build()
        .expect("api client")
}

pub(super) fn restrict_to_user(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if dir.is_dir() {
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

pub(super) fn cookie_header(cookies: &[BrowserCookie], url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
    let parts: Vec<String> = cookies
        .iter()
        .filter(|c| {
            let d = c.domain.trim_start_matches('.').to_ascii_lowercase();
            host == d || host.ends_with(&format!(".{d}"))
        })
        .map(|c| format!("{}={}", c.name, c.value))
        .collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

impl Manager {
    pub fn web_client(&self) -> reqwest::Client {
        self.http.read().clone()
    }

    pub fn api_client(&self) -> reqwest::Client {
        self.api.read().clone()
    }

    pub(super) fn set_web_source_client(&self, engine: &TorrentEngine) {
        let (client, guard) = build_web_source_client(&self.settings()).unzip();
        engine.set_web_client(client, guard);
    }
}
