use super::finishing::{forget, read, write, Note};
use super::*;
use crate::torrent_paths::{disk_relative, move_file, remove_empty_dirs, with_part_extension};

fn same_content(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    size(a).is_some() && size(a) == size(b) && sha256_file(a).ok() == sha256_file(b).ok()
}

fn go_on(old: &Path, new: &Path, files: &[PathBuf]) -> Result<bool> {
    let mut arrived = false;
    for rel in files
        .iter()
        .flat_map(|f| [f.clone(), with_part_extension(f)])
    {
        let (from, to) = (old.join(&rel), new.join(&rel));
        if from.exists() {
            if !to.exists() {
                move_file(&from, &to)
                    .with_context(|| format!("could not move {}", from.display()))?;
            } else if same_content(&from, &to) {
                std::fs::remove_file(&from)?;
            } else {
                bail!("{} already exists", to.display());
            }
            remove_empty_dirs(from.parent(), old);
        }
        arrived |= to.exists();
    }
    if arrived {
        let _ = std::fs::remove_dir(old);
    }
    Ok(arrived)
}

fn tell_session(state: &Path, hash: &str, folder: &Path) -> Result<()> {
    let file = state.join("session.json");
    let mut session: serde_json::Value = match std::fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let mut changed = false;
    if let Some(all) = session
        .get_mut("torrents")
        .and_then(serde_json::Value::as_object_mut)
    {
        for t in all.values_mut() {
            let same = t["info_hash"]
                .as_str()
                .is_some_and(|h| h.eq_ignore_ascii_case(hash));
            if same {
                t["output_folder"] = serde_json::to_value(folder)?;
                changed = true;
            }
        }
    }
    if changed {
        util::write_safely(&file, &serde_json::to_vec(&session)?)?;
    }
    Ok(())
}

fn files_of(rec: &DownloadRecord) -> Vec<PathBuf> {
    let Some(t) = rec.torrent.as_ref() else {
        return Vec::new();
    };
    t.files
        .iter()
        .enumerate()
        .map(|(i, f)| disk_relative(t.renames.get(&i).unwrap_or(&f.name)))
        .collect()
}

impl Manager {
    pub(super) fn note_move(&self, id: &str, from: &Path, to: &Path, size: u64) {
        let note = Note {
            path: to.to_path_buf(),
            size,
            rules_done: false,
            from: Some(from.to_path_buf()),
        };
        write(&self.paths.data, id, &note);
    }

    pub(super) fn note_plain_move(&self, id: &str, to: &Path) {
        let Ok(rec) = self.record(id) else {
            return;
        };
        let from = rec.path();
        let size = std::fs::metadata(&from)
            .or_else(|_| std::fs::metadata(util::part_path(&from)))
            .map(|m| m.len());
        if let Ok(size) = size {
            self.note_move(id, &from, to, size);
        }
    }

    pub(super) fn finish_interrupted_moves(&self) {
        let recs: Vec<DownloadRecord> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.kind == Kind::Torrent && e.run.is_none())
            .map(|e| e.rec.clone())
            .collect();
        let mut changed = false;
        for rec in recs {
            let data = &self.paths.data;
            let Some(Note {
                path: new,
                from: Some(old),
                ..
            }) = read(data, &rec.id)
            else {
                continue;
            };
            let files = files_of(&rec);
            if !new.is_dir() && !files.iter().any(|f| old.join(f).exists()) {
                continue;
            }
            tracing::info!("{} was being moved when the app stopped", rec.name);
            match go_on(&old, &new, &files) {
                Ok(true) => {
                    let hash = rec.torrent.as_ref().and_then(|t| t.info_hash.clone());
                    let told = hash
                        .map(|h| tell_session(&self.paths.torrent_state, &h, &new))
                        .transpose();
                    if let Err(e) = told {
                        tracing::warn!("could not note the new folder of {}: {e:#}", rec.name);
                    }
                    self.with_entry(&rec.id, |e| {
                        e.rec.dir = new.to_string_lossy().into_owned();
                        if let Some(t) = e.rec.torrent.as_mut() {
                            t.move_when_done = None;
                        }
                    });
                    changed = true;
                }
                Ok(false) => {}
                Err(e) => tracing::warn!("could not finish moving {}: {e:#}", rec.name),
            }
        }
        if changed {
            self.mark_dirty();
            self.persist();
        }
        let ids: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.kind == Kind::Torrent)
            .filter(|e| {
                read(&self.paths.data, &e.rec.id)
                    .is_some_and(|n| n.path == Path::new(&e.rec.dir) || n.from.is_none())
            })
            .map(|e| e.rec.id.clone())
            .collect();
        for id in ids {
            forget(&self.paths.data, &id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_move_that_was_cut_off_goes_on() {
        let base = root("go-on");
        let (old, new) = (base.join("unfinished/Pack"), base.join("done/Pack"));
        let files: Vec<PathBuf> = ["a.bin", "sub/b.bin", "sub/c.bin", "d.bin"]
            .map(PathBuf::from)
            .to_vec();
        put(&new.join("a.bin"), "a");
        put(&old.join("sub/b.bin"), "b");
        put(&new.join("sub/b.bin"), "b");
        put(&old.join("sub/c.bin"), "c");
        put(&old.join("d.bin"), "d");
        assert!(go_on(&old, &new, &files).unwrap());
        for (f, text) in files.iter().zip(["a", "b", "c", "d"]) {
            assert_eq!(std::fs::read_to_string(new.join(f)).unwrap(), text);
        }
        assert!(!old.exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn another_file_in_the_new_place_is_never_overwritten() {
        let base = root("go-on-other");
        let (old, new) = (base.join("old"), base.join("new"));
        put(&old.join("a.bin"), "mine");
        put(&new.join("a.bin"), "your");
        assert!(go_on(&old, &new, &[PathBuf::from("a.bin")]).is_err());
        assert_eq!(std::fs::read_to_string(old.join("a.bin")).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(new.join("a.bin")).unwrap(), "your");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_session_learns_the_new_folder() {
        let base = root("session");
        tell_session(&base, "aa", &base).unwrap();
        let text = r#"{"torrents":{"0":{"info_hash":"aa","output_folder":"x","trackers":[]},"3":{"info_hash":"bb","output_folder":"y"}}}"#;
        put(&base.join("session.json"), text);
        tell_session(&base, "AA", Path::new("z")).unwrap();
        let now: serde_json::Value =
            serde_json::from_slice(&std::fs::read(base.join("session.json")).unwrap()).unwrap();
        assert_eq!(now["torrents"]["0"]["output_folder"], "z");
        assert_eq!(now["torrents"]["3"]["output_folder"], "y");
        std::fs::remove_dir_all(base).unwrap();
    }
}
