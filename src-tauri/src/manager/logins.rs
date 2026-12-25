use super::*;

impl Manager {
    pub async fn test_login(&self, login: crate::settings::SiteLogin) -> Result<u16> {
        let host = crate::settings::clean_host(&login.host);
        if host.is_empty() {
            bail!("enter the site first");
        }
        let client = self.http.read().clone();
        let mut req = client
            .get(format!("https://{host}/"))
            .timeout(Duration::from_secs(20));
        req = if login.kind == "bearer" {
            req.bearer_auth(login.password.trim())
        } else {
            req.basic_auth(login.user.trim(), Some(&login.password))
        };
        Ok(req.send().await?.status().as_u16())
    }

    pub(super) fn request_headers(&self, rec: &DownloadRecord) -> HeaderMap {
        let ua = rec
            .user_agent
            .clone()
            .unwrap_or_else(|| self.settings.read().user_agent.clone());
        let mut h = HeaderMap::new();
        if let Ok(v) = HeaderValue::from_str(&ua) {
            h.insert(USER_AGENT, v);
        }
        if let Some(auth) = self.auth_header(rec) {
            h.insert(reqwest::header::AUTHORIZATION, auth);
        }
        if self.settings.read().privacy_gpc {
            h.insert("sec-gpc", HeaderValue::from_static("1"));
            h.insert("dnt", HeaderValue::from_static("1"));
        }
        if let Some(r) = rec
            .referrer
            .as_deref()
            .and_then(|r| self.settings.read().referrer_to_send(r))
            .and_then(|r| HeaderValue::from_str(&r).ok())
        {
            h.insert(REFERER, r);
        }
        if let Some(c) = rec
            .cookie_header
            .as_deref()
            .filter(|_| rec.may_send_secrets())
            .and_then(|c| HeaderValue::from_str(c).ok())
        {
            h.insert(COOKIE, c);
        }
        h
    }

    pub async fn test_site_rule(
        &self,
        rule: crate::settings::SiteRule,
        url: &str,
    ) -> Result<crate::crawl::PageScan> {
        let url = url.trim();
        if !crate::util::web_link(url) {
            bail!("enter a full page address that starts with https://");
        }
        let rec = blank_record(url);
        let headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        let rule = crate::settings::SiteRule {
            enabled: true,
            host: crate::settings::clean_host(url),
            ..rule
        };
        crate::crawl::scan_with_rule(&client, url, headers, Some(&rule), 25).await
    }

    pub(super) async fn apply_site_rule(&self, req: &mut AddRequest) {
        let settings = self.settings();
        let Some(rule) = settings.site_rule(&req.url).filter(|r| r.on_add).cloned() else {
            return;
        };
        if req
            .kind
            .as_deref()
            .is_some_and(|k| k != "http" && k != "auto")
            || !crate::util::web_link(&req.url)
        {
            return;
        }
        let rec = DownloadRecord {
            referrer: req.referrer.clone(),
            cookie_header: cookie_header(&req.cookies, &req.url),
            ..blank_record(&req.url)
        };
        let headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        match crate::crawl::scan_with_rule(&client, &req.url, headers, Some(&rule), 25).await {
            Ok(scan) if !scan.is_file => {
                if let Some(first) = scan.links.first() {
                    tracing::info!(
                        "site rule {:?} turned {} into {}",
                        rule.name,
                        req.url,
                        first.url
                    );
                    req.referrer = Some(scan.url.clone());
                    req.url = first.url.clone();
                }
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("site rule {:?} failed on {}: {e:#}", rule.name, req.url),
        }
    }

    pub fn remember_login(&self, url: &str, user: &str, pass: &str) {
        let host = url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        if host.is_empty() {
            return;
        }
        let _ = self.update_settings(|s| {
            let host = crate::settings::clean_host(&host);
            s.site_logins.retain(|l| l.host != host);
            s.site_logins.push(crate::settings::SiteLogin {
                host,
                user: user.to_string(),
                password: pass.to_string(),
                ..Default::default()
            });
        });
    }

    pub async fn set_download_login(
        self: &Arc<Self>,
        id: &str,
        user: &str,
        pass: &str,
        remember: bool,
    ) -> Result<()> {
        let rec = self.record(id)?;
        if !url::Url::parse(&rec.url).is_ok_and(|u| u.scheme() == "https") {
            bail!("Passwords are only sent over encrypted (HTTPS) links.");
        }
        if remember {
            self.remember_login(&rec.url, user, pass);
        }
        self.with_entry(id, |e| {
            if !e.rec.may_send_secrets() {
                e.rec.cookie_header = None;
            }
            e.rec.secrets_for = e.rec.url.clone();
            e.rec.login_user = user.trim().to_string();
            e.rec.login_secret = crate::secret::protect(pass).unwrap_or_else(|| pass.to_string());
        });
        self.save_soon();
        if matches!(rec.status, Status::Failed | Status::Paused) {
            self.resume(id).await?;
        }
        Ok(())
    }

    pub(super) fn auth_header(&self, rec: &DownloadRecord) -> Option<HeaderValue> {
        use base64::Engine;
        let u = url::Url::parse(&rec.url).ok()?;
        if u.scheme() != "https" {
            return None;
        }
        let (kind, user, pass) = if !rec.login_user.is_empty() && rec.may_send_secrets() {
            let pass = if rec.login_secret.starts_with(crate::secret::PREFIX) {
                crate::secret::unprotect(&rec.login_secret).unwrap_or_default()
            } else {
                rec.login_secret.clone()
            };
            ("basic".to_string(), rec.login_user.clone(), pass)
        } else {
            let s = self.settings.read();
            if !s.logins_auto {
                return None;
            }
            let host = u.host_str()?;
            let l = s.site_logins.iter().find(|l| l.matches(host))?;
            (l.kind.clone(), l.user.clone(), l.password.clone())
        };
        let value = if kind == "bearer" {
            format!("Bearer {pass}")
        } else {
            format!(
                "Basic {}",
                base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"))
            )
        };
        let mut v = HeaderValue::from_str(&value).ok()?;
        v.set_sensitive(true);
        Some(v)
    }
}
