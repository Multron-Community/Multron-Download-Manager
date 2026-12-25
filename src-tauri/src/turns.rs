use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

pub type Turn = tokio::sync::OwnedMutexGuard<()>;

const LOOK_AGAIN: Duration = Duration::from_millis(20);

#[derive(Default)]
pub struct Turns {
    all: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    held: Mutex<HashMap<String, bool>>,
}

pub struct Hold {
    turns: Arc<Turns>,
    key: String,
}

impl Turns {
    fn one(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut all = self.all.lock();
        all.retain(|_, m| Arc::strong_count(m) > 1);
        all.entry(key.to_string()).or_default().clone()
    }

    pub async fn take(&self, key: &str) -> Turn {
        self.one(key).lock_owned().await
    }

    pub fn hold(self: &Arc<Self>, key: &str, runs: bool) -> Hold {
        self.held.lock().insert(key.to_string(), runs);
        Hold {
            turns: self.clone(),
            key: key.to_string(),
        }
    }

    pub fn wish(&self, key: &str, runs: bool) -> bool {
        match self.held.lock().get_mut(key) {
            Some(wish) => {
                *wish = runs;
                true
            }
            None => false,
        }
    }

    pub fn goes_on(&self, key: &str) -> bool {
        self.held.lock().get(key) == Some(&true)
    }

    pub async fn take_or_wish(&self, key: &str, runs: bool) -> Option<Turn> {
        loop {
            if self.wish(key, runs) {
                return None;
            }
            if let Ok(turn) = self.one(key).try_lock_owned() {
                return Some(turn);
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

impl Hold {
    pub fn over(self) -> bool {
        self.turns.held.lock().remove(&self.key).unwrap_or(false)
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.turns.held.lock().remove(&self.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn waits(turns: &Turns, key: &str) -> bool {
        tokio::time::timeout(Duration::from_millis(40), turns.take(key))
            .await
            .is_err()
    }

    #[tokio::test]
    async fn one_download_is_moved_by_one_at_a_time() {
        let turns = Arc::new(Turns::default());
        let first = turns.take("a").await;
        assert!(waits(&turns, "a").await);
        assert!(!waits(&turns, "b").await);
        drop(first);
        assert!(!waits(&turns, "a").await);
        assert_eq!(turns.all.lock().len(), 1);
    }

    #[tokio::test]
    async fn the_last_wish_during_a_move_counts() {
        let turns = Arc::new(Turns::default());
        assert!(!turns.wish("a", true));
        let hold = turns.hold("a", true);
        assert!(turns.goes_on("a") && !turns.goes_on("b"));
        assert!(turns.wish("a", false));
        assert!(!turns.goes_on("a"));
        assert!(!turns.wish("b", false));
        assert!(!hold.over());
        let hold = turns.hold("a", false);
        assert!(turns.take_or_wish("a", true).await.is_none());
        assert!(hold.over());
        drop(turns.hold("a", true));
        assert!(!turns.wish("a", true), "nothing is held any more");
    }

    #[tokio::test]
    async fn a_start_waits_for_a_turn_that_ends_or_leaves_its_wish() {
        let turns = Arc::new(Turns::default());
        let turn = turns.take("a").await;
        let asks = {
            let turns = turns.clone();
            tokio::spawn(async move { turns.take_or_wish("a", true).await.is_some() })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        let hold = turns.hold("a", false);
        assert!(!asks.await.unwrap());
        assert!(hold.over());
        drop(turn);
        assert!(turns.take_or_wish("a", true).await.is_some());
    }
}
