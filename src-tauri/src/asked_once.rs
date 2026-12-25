use std::collections::VecDeque;
use std::future::Future;
use std::sync::Arc;

use axum::http::StatusCode;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::OnceCell;

const REMEMBERED: usize = 64;
const LONGEST_ID: usize = 64;

pub type Answer = (StatusCode, Value);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked<T> {
    pub request_id: Option<String>,
    #[serde(flatten)]
    pub request: T,
}

#[derive(Default)]
pub struct AskedOnce {
    recent: Mutex<VecDeque<(String, Arc<OnceCell<Answer>>)>>,
}

impl AskedOnce {
    pub const fn new() -> Self {
        Self {
            recent: Mutex::new(VecDeque::new()),
        }
    }

    fn cell(&self, key: String) -> Arc<OnceCell<Answer>> {
        let mut recent = self.recent.lock();
        if let Some((_, cell)) = recent.iter().find(|(k, _)| *k == key) {
            return cell.clone();
        }
        let cell = Arc::new(OnceCell::new());
        recent.push_back((key, cell.clone()));
        if recent.len() > REMEMBERED {
            recent.pop_front();
        }
        cell
    }

    pub async fn answer<F>(&self, from: Option<&str>, id: Option<String>, work: F) -> Answer
    where
        F: Future<Output = Answer>,
    {
        match id.filter(|id| !id.is_empty() && id.len() <= LONGEST_ID) {
            Some(id) => {
                let key = format!("{} {id}", from.unwrap_or_default());
                self.cell(key).get_or_init(|| work).await.clone()
            }
            None => work.await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    async fn count(done: &AtomicUsize, wait: u64) -> Answer {
        tokio::time::sleep(Duration::from_millis(wait)).await;
        let n = done.fetch_add(1, Ordering::SeqCst);
        (StatusCode::OK, json!({ "n": n }))
    }

    #[tokio::test]
    async fn a_request_sent_twice_is_done_once() {
        let once = AskedOnce::new();
        let done = AtomicUsize::new(0);
        let id = || Some("one".to_string());
        let (a, b) = tokio::join!(
            once.answer(Some("x"), id(), count(&done, 60)),
            once.answer(Some("x"), id(), count(&done, 60)),
        );
        assert_eq!(a, b);
        assert_eq!(once.answer(Some("x"), id(), count(&done, 0)).await, a);
        assert_eq!(done.load(Ordering::SeqCst), 1);
        once.answer(Some("y"), id(), count(&done, 0)).await;
        once.answer(Some("x"), Some("two".into()), count(&done, 0))
            .await;
        once.answer(Some("x"), None, count(&done, 0)).await;
        once.answer(Some("x"), None, count(&done, 0)).await;
        assert_eq!(done.load(Ordering::SeqCst), 5);
    }

    #[tokio::test]
    async fn a_request_cut_off_halfway_is_done_by_the_second_one() {
        let once = AskedOnce::new();
        let done = AtomicUsize::new(0);
        let id = || Some("cut".to_string());
        let first = once.answer(None, id(), count(&done, 5_000));
        assert!(tokio::time::timeout(Duration::from_millis(30), first)
            .await
            .is_err());
        once.answer(None, id(), count(&done, 0)).await;
        assert_eq!(done.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn old_requests_are_forgotten_and_odd_ids_are_not_kept() {
        let once = AskedOnce::new();
        let done = AtomicUsize::new(0);
        for i in 0..REMEMBERED * 3 {
            once.answer(None, Some(i.to_string()), count(&done, 0))
                .await;
        }
        assert_eq!(once.recent.lock().len(), REMEMBERED);
        once.answer(None, Some("x".repeat(100_000)), count(&done, 0))
            .await;
        once.answer(None, Some(String::new()), count(&done, 0))
            .await;
        assert_eq!(once.recent.lock().len(), REMEMBERED);
        assert!(once.recent.lock().iter().all(|(k, _)| k.len() < 100));
    }
}
