use super::*;

pub(super) const RSS_KEEP_ITEMS: usize = 200;
pub(super) const FEEDS_AT_ONCE: usize = 6;
pub(super) const RSS_KEEP_DOWNLOADED: usize = 5000;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FeedState {
    pub title: Option<String>,
    pub items: Vec<RssItem>,
    pub error: Option<String>,
    pub updated: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RssStore {
    pub(super) feeds: HashMap<String, FeedState>,
    pub(super) downloaded: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FeedView {
    pub url: String,
    pub name: String,
    pub enabled: bool,
    pub state: FeedState,
    pub downloaded: Vec<String>,
}

impl Manager {
    pub(super) fn rss_path(&self) -> PathBuf {
        self.paths.data.join("rss.json")
    }

    pub(super) fn with_rss<T>(&self, f: impl FnOnce(&mut RssStore) -> T) -> T {
        let mut st = self.auto.lock();
        if st.rss.is_none() {
            let loaded = util::read_json_or_keep(&self.rss_path()).unwrap_or_default();
            st.rss = Some(loaded);
        }
        f(st.rss.as_mut().expect("loaded above"))
    }

    pub(super) fn save_rss(&self) {
        let data = self.with_rss(|r| serde_json::to_vec(r).ok());
        if let Some(bytes) = data {
            if let Err(e) = util::write_safely(&self.rss_path(), &bytes) {
                tracing::warn!("could not save the feeds: {e}");
            }
        }
    }

    pub fn rss_views(&self) -> Vec<FeedView> {
        let feeds = self.settings().rss_feeds.clone();
        self.with_rss(|r| {
            let downloaded: HashSet<&String> = r.downloaded.iter().collect();
            feeds
                .iter()
                .map(|f| {
                    let state = r.feeds.get(&f.url).cloned().unwrap_or_default();
                    let done = state
                        .items
                        .iter()
                        .filter(|i| downloaded.contains(&i.id))
                        .map(|i| i.id.clone())
                        .collect();
                    FeedView {
                        url: f.url.clone(),
                        name: if f.name.trim().is_empty() {
                            state.title.clone().unwrap_or_else(|| f.url.clone())
                        } else {
                            f.name.clone()
                        },
                        enabled: f.enabled,
                        state,
                        downloaded: done,
                    }
                })
                .collect()
        })
    }

    pub async fn refresh_rss(self: &Arc<Self>) -> Result<usize> {
        {
            let mut st = self.auto.lock();
            if st.rss_busy {
                return Ok(0);
            }
            st.rss_busy = true;
            st.rss_last = Some(Instant::now());
        }
        let s = self.settings();
        let mut added = 0;
        let mut taken = HashSet::new();
        let feeds: Vec<_> = s.rss_feeds.iter().filter(|f| f.enabled).cloned().collect();
        let mut answers = futures_util::stream::iter(feeds)
            .map(|feed| {
                let request = self
                    .api_client()
                    .get(&feed.url)
                    .timeout(Duration::from_secs(30));
                async move {
                    let result = async {
                        let resp = request.send().await?.error_for_status()?;
                        crate::util::limited_text(resp, 2 * crate::util::MAX_PAGE).await
                    }
                    .await;
                    (feed, result)
                }
            })
            .buffer_unordered(FEEDS_AT_ONCE);
        while let Some((feed, result)) = answers.next().await {
            let (title, items, error) = match result {
                Ok(xml) => {
                    let (title, items) = rss::parse(&xml);
                    let items = rss::only_once(rss::with_safe_links(
                        &feed.url,
                        crate::feeds::only_matching(&feed.url, items),
                    ));
                    if items.is_empty() && title.is_none() {
                        (
                            None,
                            Vec::new(),
                            Some("not an RSS or Atom feed".to_string()),
                        )
                    } else {
                        (title, items, None)
                    }
                }
                Err(e) => (None, Vec::new(), Some(format!("{e:#}"))),
            };
            let matched: Vec<(RssItem, crate::settings::RssRule)> = self.with_rss(|r| {
                let state = r.feeds.entry(feed.url.clone()).or_default();
                state.error = error.clone();
                state.updated = Some(now_ms());
                if error.is_none() {
                    state.title = title.clone().or(state.title.take());
                    let mut merged = items.clone();
                    for old in &state.items {
                        if !merged.iter().any(|i| i.id == old.id) {
                            merged.push(old.clone());
                        }
                    }
                    merged.truncate(RSS_KEEP_ITEMS);
                    state.items = merged;
                }
                let downloaded: HashSet<String> = r.downloaded.iter().cloned().collect();
                items
                    .iter()
                    .filter(|i| !downloaded.contains(&i.id))
                    .filter_map(|i| {
                        s.rss_rules
                            .iter()
                            .find(|rule| rss::matches(rule, &feed.url, &i.title))
                            .map(|rule| (i.clone(), rule.clone()))
                    })
                    .collect()
            });
            let before = added;
            for (item, rule) in matched {
                if taken.contains(&item.download) {
                    self.remember_rss_item(&item.id);
                    continue;
                }
                if self
                    .rss_add(&item, &rule.save_dir, rule.start_paused)
                    .await
                    .is_ok()
                {
                    added += 1;
                    taken.insert(item.download);
                }
            }
            if added > before {
                self.save_rss();
            }
        }
        self.save_rss();
        self.auto.lock().rss_busy = false;
        if added > 0 {
            self.toast("info", format!("RSS: {added} new downloads"));
        }
        let _ = self.app.emit("rss://changed", ());
        Ok(added)
    }

    pub(super) async fn rss_add(
        self: &Arc<Self>,
        item: &RssItem,
        dir: &str,
        paused: bool,
    ) -> Result<String> {
        let id = self
            .add(AddRequest {
                url: item.download.clone(),
                kind: Some("auto".into()),
                dir: (!dir.trim().is_empty()).then(|| dir.trim().to_string()),
                page_title: Some(item.title.clone()),
                start_paused: paused,
                ..Default::default()
            })
            .await?;
        self.remember_rss_item(&item.id);
        Ok(id)
    }

    pub(super) fn remember_rss_item(&self, item_id: &str) {
        self.with_rss(|r| {
            if r.downloaded.iter().any(|d| d == item_id) {
                return;
            }
            r.downloaded.push(item_id.to_string());
            let len = r.downloaded.len();
            if len > RSS_KEEP_DOWNLOADED {
                r.downloaded.drain(0..len - RSS_KEEP_DOWNLOADED);
            }
        });
    }

    pub fn rss_mark(&self, feed: &str, item_id: &str) -> Result<()> {
        let known = self.with_rss(|r| {
            r.feeds
                .get(feed)
                .is_some_and(|f| f.items.iter().any(|i| i.id == item_id))
        });
        anyhow::ensure!(known, "item not found");
        self.remember_rss_item(item_id);
        self.save_rss();
        let _ = self.app.emit("rss://changed", ());
        Ok(())
    }

    pub async fn rss_download(self: &Arc<Self>, feed: &str, item_id: &str) -> Result<String> {
        let item = self
            .with_rss(|r| {
                r.feeds
                    .get(feed)
                    .and_then(|f| f.items.iter().find(|i| i.id == item_id).cloned())
            })
            .ok_or_else(|| anyhow!("item not found"))?;
        let id = self.rss_add(&item, "", false).await?;
        self.save_rss();
        let _ = self.app.emit("rss://changed", ());
        Ok(id)
    }
}
