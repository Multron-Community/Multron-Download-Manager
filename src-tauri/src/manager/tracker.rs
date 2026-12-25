use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use futures_util::future::join_all;

use super::Manager;
use crate::providers::{self, AccessView, Provider};
use crate::search::{SearchOutcome, SearchResult, SiteError};
use crate::util::now_ms;

const JOB_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_PAGE_BYTES: usize = 8 << 20;

pub struct Fetched {
    pub status: u16,
    pub final_url: String,
    pub content_type: Option<String>,
    pub cf_mitigated: Option<String>,
    pub retry_after: Option<String>,
    pub body: Vec<u8>,
}

fn judge(p: &Provider, f: &Fetched, html: &str) -> (&'static str, String) {
    let (state, message) =
        providers::classify(p, f.status, &f.final_url, f.cf_mitigated.as_deref(), html);
    match (
        state,
        f.retry_after
            .as_deref()
            .and_then(|r| r.trim().parse::<u64>().ok()),
    ) {
        ("limited", Some(secs)) => (
            state,
            format!("The site limits requests right now. Try again in {secs} seconds."),
        ),
        _ => (state, message),
    }
}

fn friendly(code: &str, p: &Provider) -> String {
    match code {
        "browser_unavailable" => format!("{} needs your browser: open the browser with the Multron Download Manager extension, then try again.", p.name),
        "timeout" => "The browser did not answer in time. Check that the browser is open, then try again.".into(),
        "tab_closed" => format!("The {} tab was closed before the answer arrived. Try again.", p.name),
        "not_allowed" => "The browser refused this request.".into(),
        other => other.to_string(),
    }
}

impl Manager {
    async fn tracker_fetch(&self, p: &Provider, op: &str, url: &str) -> Result<Fetched> {
        if !providers::allowed(p, op, url) {
            bail!("this address is not allowed for {}", p.name);
        }
        if p.protected {
            let r = self
                .broker
                .run(p.id, op, url, JOB_TIMEOUT)
                .await
                .map_err(|e| anyhow!(friendly(&e.to_string(), p)))?;
            if !r.ok {
                bail!(friendly(r.error.as_deref().unwrap_or("network error"), p));
            }
            let body = r.bytes()?;
            return Ok(Fetched {
                status: r.status,
                final_url: r.final_url,
                content_type: r.content_type,
                cf_mitigated: r.cf_mitigated,
                retry_after: r.retry_after,
                body,
            });
        }
        let allow = |u: &url::Url| providers::allowed_redirect(p, u);
        let reply = crate::http_helper::get(
            &self.api_client(),
            url,
            &crate::http_helper::Options {
                headers: Vec::new(),
                timeout: Duration::from_secs(20),
                max_bytes: MAX_PAGE_BYTES,
                allow_redirect: &allow,
            },
        )
        .await
        .map_err(|e| anyhow!("could not reach {}: {e:#}", p.name))?;
        Ok(Fetched {
            status: reply.status,
            final_url: reply.final_url,
            content_type: reply.content_type,
            cf_mitigated: reply.cf_mitigated,
            retry_after: reply.retry_after,
            body: reply.body,
        })
    }

    fn remember_access(&self, p: &Provider, state: &str, message: String) -> AccessView {
        let mut map = self.tracker_access.lock();
        let previous = map.get(p.id).and_then(|v| v.confirmed_at);
        let now = now_ms();
        let view = AccessView {
            site: p.id.into(),
            state: state.into(),
            message,
            checked_at: Some(now),
            confirmed_at: if state == "ready" {
                Some(now)
            } else {
                previous
            },
            browser: self.broker.connected(),
        };
        map.insert(p.id.into(), view.clone());
        view
    }

    pub fn tracker_access_views(&self) -> Vec<AccessView> {
        let map = self.tracker_access.lock();
        providers::ALL
            .iter()
            .filter(|p| p.protected)
            .map(|p| {
                map.get(p.id).cloned().unwrap_or_else(|| AccessView {
                    site: p.id.into(),
                    state: if self.broker.connected().is_some() {
                        "unknown".into()
                    } else {
                        "unavailable".into()
                    },
                    browser: self.broker.connected(),
                    ..Default::default()
                })
            })
            .collect()
    }

    pub async fn tracker_check(&self, site: &str) -> Result<AccessView> {
        let p = providers::get(site).ok_or_else(|| anyhow!("unknown site"))?;
        match self
            .tracker_fetch(&p, "check", &providers::check_url(&p))
            .await
        {
            Ok(f) => {
                let html = providers::decode(&p, &f.body, f.content_type.as_deref());
                let (state, message) = judge(&p, &f, &html);
                Ok(self.remember_access(&p, state, message))
            }
            Err(e) => {
                let state = if self.broker.connected().is_none() {
                    "unavailable"
                } else {
                    "network"
                };
                Ok(self.remember_access(&p, state, format!("{e:#}")))
            }
        }
    }

    async fn tracker_search(
        &self,
        p: Provider,
        query: &str,
        match_titles: bool,
    ) -> Result<Vec<SearchResult>> {
        let f = self
            .tracker_fetch(&p, "search", &providers::search_url(&p, query))
            .await?;
        let html = providers::decode(&p, &f.body, f.content_type.as_deref());
        let mut found = providers::parse(&p, &html);
        if found.is_empty() && !providers::has_results_table(&p, &html) {
            let (state, message) = judge(&p, &f, &html);
            if state != "ready" {
                self.remember_access(&p, state, message.clone());
                bail!(message);
            }
        }
        if p.protected {
            self.remember_access(&p, "ready", String::new());
        }
        if match_titles {
            crate::search::keep_matching(&mut found, query);
        }
        Ok(found)
    }

    pub async fn search_all(self: &Arc<Self>, query: &str, only: &[String]) -> SearchOutcome {
        let s = self.settings();
        let chosen: Vec<Provider> = crate::search::sites(&s)
            .into_iter()
            .filter(|v| v.enabled && (only.is_empty() || only.contains(&v.id)))
            .filter_map(|v| providers::get(&v.id))
            .collect();
        let client = self.api_client();
        let (mut out, answers) = tokio::join!(
            crate::search::search(&client, &s, query, only),
            join_all(chosen.iter().map(|p| self.tracker_search(
                *p,
                query,
                crate::search::match_titles(&s, p.id)
            )))
        );
        if query.trim().is_empty() {
            return out;
        }
        for (p, answer) in chosen.iter().zip(answers) {
            match answer {
                Ok(found) => out.results.extend(found),
                Err(e) => out.errors.push(SiteError {
                    site: p.id.into(),
                    error: format!("{e:#}"),
                }),
            }
        }
        out.results
            .sort_by_key(|r| std::cmp::Reverse(r.seeders.unwrap_or(0)));
        out
    }

    pub async fn tracker_torrent(&self, site: &str, url: &str) -> Result<PathBuf> {
        let p = providers::get(site).ok_or_else(|| anyhow!("unknown site"))?;
        let f = self.tracker_fetch(&p, "torrent", url).await?;
        if crate::trackers::Bencode::parse(&f.body).is_some_and(|b| b.get("info").is_some()) {
            std::fs::create_dir_all(&self.paths.torrents)?;
            let file = self.paths.torrents.join(format!(
                "incoming-{}.torrent",
                uuid::Uuid::new_v4().simple()
            ));
            std::fs::write(&file, &f.body)?;
            return Ok(file);
        }
        let html = providers::decode(&p, &f.body, f.content_type.as_deref());
        let (state, message) = judge(&p, &f, &html);
        if state != "ready" {
            self.remember_access(&p, state, message.clone());
            bail!(message);
        }
        bail!("{} did not return a torrent file", p.name)
    }
}
