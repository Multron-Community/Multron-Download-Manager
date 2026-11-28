use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use base64::Engine as _;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::{watch, Notify};

pub const POLL_WAIT: Duration = Duration::from_secs(25);
const CONNECTED_FOR: Duration = Duration::from_secs(70);
const MAX_BODY: usize = 12 << 20;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub version: u32,
    pub provider: String,
    pub op: String,
    pub url: String,
    pub binary: bool,
    pub deadline_ms: u64,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct JobResult {
    pub id: String,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub status: u16,
    #[serde(default)]
    pub final_url: String,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub cf_mitigated: Option<String>,
    #[serde(default)]
    pub retry_after: Option<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub error: Option<String>,
}

impl JobResult {
    pub fn bytes(&self) -> Result<Vec<u8>> {
        let data = base64::engine::general_purpose::STANDARD
            .decode(self.body.as_bytes())
            .map_err(|_| anyhow!("the browser sent a damaged answer"))?;
        if data.len() > MAX_BODY {
            bail!("the answer from the site is too large");
        }
        Ok(data)
    }
}

type Shared = watch::Receiver<Option<JobResult>>;
type Waiting = HashMap<String, (String, watch::Sender<Option<JobResult>>, Shared)>;

#[derive(Default)]
pub struct Broker {
    queue: Mutex<VecDeque<(Job, Instant)>>,
    waiting: Mutex<Waiting>,
    notify: Notify,
    last_poll: Mutex<Option<(Instant, String)>>,
}

impl Broker {
    pub fn connected(&self) -> Option<String> {
        self.last_poll
            .lock()
            .as_ref()
            .filter(|(at, _)| at.elapsed() < CONNECTED_FOR)
            .map(|(_, ua)| ua.clone())
    }

    pub async fn next(&self, browser: &str) -> Option<Job> {
        let deadline = Instant::now() + POLL_WAIT;
        loop {
            *self.last_poll.lock() = Some((Instant::now(), browser.to_string()));
            let wait = self.notify.notified();
            {
                let mut q = self.queue.lock();
                q.retain(|(_, expires)| *expires > Instant::now());
                if let Some((job, _)) = q.pop_front() {
                    return Some(job);
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || tokio::time::timeout(left, wait).await.is_err() {
                return None;
            }
        }
    }

    pub fn complete(&self, result: JobResult) -> bool {
        let entry = self.waiting.lock().remove(&result.id);
        match entry {
            Some((_, tx, _)) => tx.send(Some(result)).is_ok(),
            None => false,
        }
    }

    pub async fn run(
        &self,
        provider: &str,
        op: &str,
        url: &str,
        timeout: Duration,
    ) -> Result<JobResult> {
        if self.connected().is_none() {
            bail!("browser_unavailable");
        }
        let key = format!("{provider}|{op}|{url}");
        let mut rx = {
            let mut waiting = self.waiting.lock();
            if let Some((_, _, rx)) = waiting.values().find(|(k, _, _)| *k == key) {
                rx.clone()
            } else {
                let id = uuid::Uuid::new_v4().simple().to_string();
                let (tx, rx) = watch::channel(None);
                waiting.insert(id.clone(), (key.clone(), tx, rx.clone()));
                let job = Job {
                    id,
                    version: 1,
                    provider: provider.to_string(),
                    op: op.to_string(),
                    url: url.to_string(),
                    binary: op == "torrent",
                    deadline_ms: timeout.as_millis() as u64,
                };
                self.queue.lock().push_back((job, Instant::now() + timeout));
                self.notify.notify_waiters();
                rx
            }
        };
        let got = tokio::time::timeout(timeout, rx.wait_for(|r| r.is_some())).await;
        match got {
            Ok(Ok(r)) => r
                .clone()
                .ok_or_else(|| anyhow!("no answer from the browser")),
            _ => {
                self.waiting.lock().retain(|_, (k, _, _)| *k != key);
                self.queue
                    .lock()
                    .retain(|(j, _)| format!("{}|{}|{}", j.provider, j.op, j.url) != key);
                bail!("timeout")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn without_a_browser_jobs_fail_fast() {
        let b = Broker::default();
        let err = b
            .run(
                "rutracker",
                "check",
                "https://rutracker.org/forum/index.php",
                Duration::from_secs(1),
            )
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "browser_unavailable");
    }

    #[tokio::test]
    async fn jobs_go_to_the_browser_and_back_once() {
        let b = Arc::new(Broker::default());
        *b.last_poll.lock() = Some((Instant::now(), "test".into()));
        let worker = {
            let b = b.clone();
            tokio::spawn(async move {
                let job = b.next("test").await.expect("a job");
                assert_eq!(job.op, "search");
                b.complete(JobResult {
                    id: job.id,
                    ok: true,
                    status: 200,
                    body: base64::engine::general_purpose::STANDARD.encode("hi"),
                    ..Default::default()
                });
            })
        };
        let url = "https://rutracker.org/forum/tracker.php?nm=a";
        let (a, c) = tokio::join!(
            b.run("rutracker", "search", url, Duration::from_secs(5)),
            b.run("rutracker", "search", url, Duration::from_secs(5))
        );
        worker.await.unwrap();
        assert_eq!(a.unwrap().bytes().unwrap(), b"hi");
        assert_eq!(c.unwrap().status, 200);
        assert!(b.queue.lock().is_empty());
    }

    #[tokio::test]
    async fn a_timed_out_job_is_withdrawn() {
        let b = Broker::default();
        *b.last_poll.lock() = Some((Instant::now(), "test".into()));
        let err = b
            .run(
                "nnmclub",
                "check",
                "https://nnmclub.to/forum/index.php",
                Duration::from_millis(50),
            )
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "timeout");
        assert!(b.queue.lock().is_empty());
        assert!(b.waiting.lock().is_empty());
    }
}
