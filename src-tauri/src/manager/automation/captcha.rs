use super::*;

impl Manager {
    pub fn captcha_needed(self: &Arc<Self>, url: &str, kind: &str, download: Option<&str>) {
        use tauri::Emitter;
        let s = self.settings();
        let Some(req) = crate::captcha::add(url, kind, download, s.captcha_timeout_secs) else {
            return;
        };
        let _ = self.app.emit(crate::captcha::EVT_CHANGED, ());
        if s.captcha_open_browser && crate::util::web_link(url) {
            use tauri_plugin_opener::OpenerExt;
            let _ = self.app.opener().open_url(url, None::<&str>);
        }
        if s.captcha_notice {
            self.notify(download, "captcha", &format!("{} · {}", req.site, req.kind));
        }
        let Some(id) = download.map(str::to_string) else {
            return;
        };
        if !s.captcha_auto_retry {
            return;
        }
        let this = self.clone();
        let step = std::time::Duration::from_secs(s.captcha_retry_secs);
        let timeout = s.captcha_timeout_secs;
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(step).await;
                if !crate::captcha::list(timeout).iter().any(|r| r.id == req.id) {
                    let _ = this.app.emit(crate::captcha::EVT_CHANGED, ());
                    break;
                }
                match this.record(&id).map(|r| r.status) {
                    Ok(Status::Failed) => {
                        let _ = this.resume(&id).await;
                    }
                    Ok(Status::Queued) => {}
                    _ => {
                        crate::captcha::remove(req.id);
                        let _ = this.app.emit(crate::captcha::EVT_CHANGED, ());
                        break;
                    }
                }
            }
        });
    }

    pub fn open_check(&self, id: &str, confirmed: bool, skip_scan: bool) -> Result<()> {
        let rec = self.record(id)?;
        let s = self.settings();
        if rec.quarantined && self.protection.in_quarantine(id) {
            bail!("in_quarantine");
        }
        if !confirmed
            && (rec.type_mismatch
                || (s.cloud_block_threats
                    && matches!(rec.cloud_state.as_str(), "threat" | "suspicious")))
        {
            bail!("blocked_threat");
        }
        if s.cloud_rescan_on_open
            && s.cloud_scan_accepted
            && !skip_scan
            && rec.cloud_state != "scanning"
        {
            let max_age = i64::from(s.cloud_rescan_days) * 24 * 3600 * 1000;
            let stale = rec
                .cloud_scanned_at
                .is_none_or(|at| now_ms() - at > max_age);
            let wanted = downloaded_files(&rec)
                .iter()
                .any(|f| matches_extension(f, &s.cloud_scan_extensions));
            if stale && wanted {
                bail!("rescan_needed");
            }
        }
        Ok(())
    }

    pub fn captcha_list(&self) -> Vec<crate::captcha::Request> {
        crate::captcha::list(self.settings().captcha_timeout_secs)
    }

    pub fn captcha_open(&self, id: u64) -> Result<()> {
        use tauri_plugin_opener::OpenerExt;
        let req =
            crate::captcha::get(id).ok_or_else(|| anyhow!("this CAPTCHA is no longer waiting"))?;
        if !crate::util::web_link(&req.url) {
            bail!("only web links can be opened");
        }
        self.app
            .opener()
            .open_url(&req.url, None::<&str>)
            .map_err(|e| anyhow!("{e}"))
    }

    pub fn captcha_dismiss(&self, id: u64) {
        use tauri::Emitter;
        if crate::captcha::remove(id) {
            let _ = self.app.emit(crate::captcha::EVT_CHANGED, ());
        }
    }
}
