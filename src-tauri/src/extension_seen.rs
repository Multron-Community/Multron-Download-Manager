use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::browsers::Browser;

const MINUTE: i64 = 60 * 1000;
const DAY: i64 = 24 * 60 * MINUTE;
const STILL_THERE: i64 = 5 * MINUTE;
const SOME_CHROMIUM: &str = "chromium";
const FORGOTTEN_AFTER: i64 = 30 * DAY;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Visit {
    origin: String,
    at: i64,
    #[serde(skip)]
    saved: i64,
}

pub struct Extensions {
    file: PathBuf,
    visits: Mutex<BTreeMap<String, Visit>>,
}

pub struct Trust<'a> {
    pub bridge_running: bool,
    pub needs_approval: bool,
    pub trusted: &'a [String],
}

impl Extensions {
    pub fn load(data: &Path) -> Self {
        let file = data.join("extensions.json");
        let visits = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            file,
            visits: Mutex::new(visits),
        }
    }

    pub fn seen(&self, origin: &str, agent: &str, brands: &str, trusted: &[String], now: i64) {
        let family = family_of_request(agent, brands);
        let is_trusted = |o: &str| trusted.iter().any(|t| t == o);
        let mut visits = self.visits.lock();
        let has_a_name_now = family != SOME_CHROMIUM
            && visits
                .get(SOME_CHROMIUM)
                .is_some_and(|v| v.origin == origin && now - v.at >= STILL_THERE);
        if has_a_name_now {
            visits.remove(SOME_CHROMIUM);
            self.save(&visits);
        }
        if let Some(v) = visits.get_mut(family) {
            let there = (0..STILL_THERE).contains(&(now - v.at));
            if v.origin == origin {
                v.at = now;
                if (0..DAY).contains(&(now - v.saved)) {
                    return;
                }
            } else if there && (is_trusted(&v.origin) || !is_trusted(origin)) {
                return;
            }
        }
        visits.insert(
            family.to_string(),
            Visit {
                origin: origin.to_string(),
                at: now,
                saved: now,
            },
        );
        self.save(&visits);
    }

    pub fn forget(&self, origin: Option<&str>) {
        let mut visits = self.visits.lock();
        let before = visits.len();
        visits.retain(|_, v| origin.is_some_and(|o| o != v.origin));
        if visits.len() != before {
            self.save(&visits);
        }
    }

    pub fn mark(&self, browsers: &mut [Browser], trust: &Trust, now: i64) {
        let visits = self.visits.lock();
        let recent = |family: &str| visits.get(family).filter(|v| now - v.at < FORGOTTEN_AFTER);
        let families: Vec<&str> = browsers
            .iter()
            .map(|b| family_of_browser(&b.id, &b.engine))
            .collect();
        let unnamed = recent(SOME_CHROMIUM);
        let may_be_unnamed =
            |family: &str| matches!(family, "chrome" | "brave") && recent(family).is_none();
        let guesses = families.iter().filter(|f| may_be_unnamed(f)).count();
        for (b, family) in browsers.iter_mut().zip(&families) {
            let alone = families.iter().filter(|f| *f == family).count() == 1;
            let guess = unnamed.filter(|_| may_be_unnamed(family));
            b.extension = match recent(family).or(guess) {
                Some(_) if guess.is_some() && guesses > 1 => None,
                None => Some("missing"),
                Some(_) if !alone => None,
                Some(v) => {
                    let approved = !trust.needs_approval || trust.trusted.contains(&v.origin);
                    Some(if trust.bridge_running && approved {
                        "ok"
                    } else {
                        "attention"
                    })
                }
            };
        }
    }

    fn save(&self, visits: &BTreeMap<String, Visit>) {
        let saved = serde_json::to_vec(visits)
            .map_err(anyhow::Error::from)
            .and_then(|b| crate::util::write_note(&self.file, &b));
        if let Err(e) = saved {
            tracing::warn!("the list of connected browsers could not be saved: {e:#}");
        }
    }
}

fn family_of_request(agent: &str, brands: &str) -> &'static str {
    for (word, family) in [
        ("Microsoft Edge", "edge"),
        ("Brave", "brave"),
        ("Opera", "opera"),
    ] {
        if brands.contains(word) {
            return family;
        }
    }
    for (word, family) in [("Edg/", "edge"), ("OPR/", "opera"), ("Firefox/", "firefox")] {
        if agent.contains(word) {
            return family;
        }
    }
    if brands.contains("Chrom") {
        "chrome"
    } else {
        SOME_CHROMIUM
    }
}

fn family_of_browser(id: &str, engine: &str) -> &'static str {
    if engine == "firefox" {
        return "firefox";
    }
    let id = id.to_ascii_lowercase();
    for family in ["edge", "brave", "opera"] {
        if id.contains(family) {
            return family;
        }
    }
    "chrome"
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME: &str = "Mozilla/5.0 (X11; Linux x86_64) Chrome/150.0.0.0 Safari/537.36";
    const ID: &str = "chrome-extension://abc";

    fn browser(id: &str, engine: &str) -> Browser {
        Browser {
            id: id.into(),
            engine: engine.into(),
            ..Default::default()
        }
    }

    fn states(e: &Extensions, trust: &Trust, now: i64) -> Vec<Option<&'static str>> {
        let mut list = [
            browser("chrome", "chromium"),
            browser("flatpak:com.brave.Browser", "chromium"),
            browser("edge", "chromium"),
            browser("firefox", "firefox"),
            browser("librewolf", "firefox"),
        ];
        e.mark(&mut list, trust, now);
        list.iter().map(|b| b.extension).collect()
    }

    #[test]
    fn each_browser_shows_how_its_extension_is_doing() {
        let dir = std::env::temp_dir().join(format!("mdm-seen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = 1_800_000_000_000;
        let trusted = [ID.to_string()];
        let trust = Trust {
            bridge_running: true,
            needs_approval: true,
            trusted: &trusted,
        };
        let e = Extensions::load(&dir);
        let none = Some("missing");
        assert_eq!(states(&e, &trust, now), [none; 5]);

        e.seen(
            ID,
            CHROME,
            "\"Chromium\";v=\"150\", \"Brave\";v=\"150\"",
            &trusted,
            now,
        );
        let fox = "Gecko/20100101 Firefox/150.0";
        e.seen("moz-extension://x", fox, "", &trusted, now);
        e.seen(
            "chrome-extension://new",
            &format!("{CHROME} Edg/150"),
            "",
            &trusted,
            now,
        );
        let want = [none, Some("ok"), Some("attention"), None, None];
        assert_eq!(states(&e, &trust, now), want);

        let again = Extensions::load(&dir);
        assert_eq!(states(&again, &trust, now), want);
        assert_eq!(states(&again, &trust, now + 31 * DAY), [none; 5]);
        let off = Trust {
            bridge_running: false,
            ..trust
        };
        assert_eq!(states(&again, &off, now)[1], Some("attention"));

        again.forget(Some(ID));
        assert_eq!(states(&again, &off, now)[1], none);
        again.forget(None);
        assert_eq!(states(&Extensions::load(&dir), &off, now), [none; 5]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_copy_does_not_hide_the_one_that_works() {
        let dir = std::env::temp_dir().join(format!("mdm-seen-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let brands = "\"Google Chrome\";v=\"150\"";
        let trusted = [ID.to_string()];
        let e = Extensions::load(&dir);
        let now = 1_800_000_000_000;
        let origin = || e.visits.lock()["chrome"].origin.clone();
        e.seen("chrome-extension://copy", CHROME, brands, &trusted, now);
        assert_eq!(origin(), "chrome-extension://copy");
        e.seen(ID, CHROME, brands, &trusted, now + MINUTE);
        assert_eq!(origin(), ID);
        for minute in 2..20 {
            e.seen(ID, CHROME, brands, &trusted, now + minute * MINUTE);
            let copy = "chrome-extension://copy";
            e.seen(copy, CHROME, brands, &trusted, now + minute * MINUTE);
            assert_eq!(origin(), ID);
        }
        let saved = Extensions::load(&dir).visits.lock()["chrome"].at;
        assert_eq!(saved, now + MINUTE, "written again without need");
        let later = now + 30 * MINUTE;
        e.seen("chrome-extension://copy", CHROME, brands, &trusted, later);
        assert_eq!(origin(), "chrome-extension://copy");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_browser_without_a_name_is_not_called_disconnected() {
        let dir = std::env::temp_dir().join(format!("mdm-seen-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let trust = Trust {
            bridge_running: true,
            needs_approval: false,
            trusted: &[],
        };
        let e = Extensions::load(&dir);
        e.seen(ID, CHROME, "", &[], DAY);
        let none = Some("missing");
        assert_eq!(
            states(&e, &trust, DAY),
            [None, None, none, none, none],
            "Chrome or Brave"
        );
        let mut only = [browser("edge", "chromium"), browser("chrome", "chromium")];
        e.mark(&mut only, &trust, DAY);
        assert_eq!(only[0].extension, none);
        assert_eq!(only[1].extension, Some("ok"), "only Chrome is left");
        e.seen("chrome-extension://b", CHROME, "Brave", &[], DAY);
        assert_eq!(
            states(&e, &trust, DAY)[..2],
            [Some("ok"), Some("ok")],
            "Brave has said its name"
        );
        let later = DAY + STILL_THERE;
        e.seen(ID, CHROME, "Google Chrome,Chromium", &[], later);
        e.forget(Some("chrome-extension://b"));
        assert_eq!(
            states(&e, &trust, later)[..2],
            [Some("ok"), none],
            "an updated extension is not counted for Brave as well"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_list_is_started_anew() {
        let dir = std::env::temp_dir().join(format!("mdm-seen-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("extensions.json"), b"[1, 2").unwrap();
        let e = Extensions::load(&dir);
        assert!(e.visits.lock().is_empty());
        e.seen(ID, CHROME, "\"Google Chrome\";v=\"150\"", &[], 5);
        assert_eq!(Extensions::load(&dir).visits.lock()["chrome"].at, 5);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
