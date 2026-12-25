use serde::Deserialize;

use super::*;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(super) struct Note {
    pub(super) path: PathBuf,
    pub(super) size: u64,
    #[serde(default)]
    pub(super) rules_done: bool,
    #[serde(default)]
    pub(super) from: Option<PathBuf>,
}

fn folder(data: &Path) -> PathBuf {
    data.join("finishing")
}

fn place(data: &Path, id: &str) -> PathBuf {
    folder(data).join(format!("{id}.json"))
}

pub(super) fn write(data: &Path, id: &str, note: &Note) {
    let done = std::fs::create_dir_all(folder(data))
        .map_err(anyhow::Error::from)
        .and_then(|_| Ok(serde_json::to_vec(note)?))
        .and_then(|bytes| util::write_note(&place(data, id), &bytes));
    if let Err(e) = done {
        tracing::warn!("could not note that a download is finishing: {e:#}");
    }
}

pub(super) fn forget(data: &Path, id: &str) {
    let _ = std::fs::remove_file(place(data, id));
}

pub(super) fn read(data: &Path, id: &str) -> Option<Note> {
    let bytes = std::fs::read(place(data, id)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn file_of_size(path: &Path, size: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == size)
}

fn finished_at<'a>(note: &'a Note, rec: &DownloadRecord) -> Option<(&'a Path, bool)> {
    let moved = file_of_size(&note.path, note.size).then_some((&*note.path, note.rules_done));
    if rec.status == Status::Completed {
        let from = note.from.as_deref()?;
        let place = moved.or_else(|| file_of_size(from, note.size).then_some((from, false)));
        return place.filter(|_| !rec.path().exists());
    }
    if rec.kind != Kind::Http {
        return None;
    }
    if util::part_path(&rec.path()).exists() {
        return None;
    }
    moved.or_else(|| {
        let from = note.from.as_deref()?;
        file_of_size(from, note.size).then_some((from, false))
    })
}

fn unfinished_moved_to<'a>(note: &'a Note, rec: &DownloadRecord) -> Option<&'a Path> {
    let from = note.from.as_deref()?;
    if rec.kind != Kind::Http || rec.status == Status::Completed {
        return None;
    }
    let size = |p: &Path| std::fs::metadata(util::part_path(p)).map(|m| m.len()).ok();
    let old = rec.path();
    let Some(here) = size(&old) else {
        return [&*note.path, from].into_iter().find(|p| size(p).is_some());
    };
    if from == old && note.path != old && size(&note.path) == Some(here) {
        let _ = std::fs::remove_file(util::part_path(&note.path));
    }
    None
}

fn put_at(rec: &mut DownloadRecord, path: &Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    rec.dir = dir.to_string_lossy().into_owned();
    rec.name = name.to_string_lossy().into_owned();
    true
}

fn leaving(data: &Path) -> PathBuf {
    data.join("leaving")
}

pub(super) fn note_leaving(data: &Path, id: &str, files: &[PathBuf]) {
    let done = std::fs::create_dir_all(leaving(data))
        .map_err(anyhow::Error::from)
        .and_then(|_| Ok(serde_json::to_vec(files)?))
        .and_then(|bytes| util::write_note(&leaving(data).join(format!("{id}.json")), &bytes));
    if let Err(e) = done {
        tracing::warn!("could not note the files of a removed download: {e:#}");
    }
}

pub(super) fn forget_leaving(data: &Path, id: &str) {
    let _ = std::fs::remove_file(leaving(data).join(format!("{id}.json")));
}

pub(super) fn delete_left_over(data: &Path, entries: &[Entry]) {
    let Ok(noted) = std::fs::read_dir(leaving(data)) else {
        return;
    };
    let used: std::collections::HashSet<PathBuf> = entries
        .iter()
        .map(|e| util::part_path(&e.rec.path()))
        .collect();
    for note in noted.flatten() {
        let files: Vec<PathBuf> = std::fs::read(note.path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        for file in files {
            let ours = file.extension().is_some_and(|e| e == "part");
            if ours && !used.contains(&file) && std::fs::remove_file(&file).is_ok() {
                tracing::info!("{} was left over from a removed download", file.display());
            }
        }
        let _ = std::fs::remove_file(note.path());
    }
}

pub(super) fn catch_up(data: &Path, entries: &mut [Entry]) {
    let Ok(noted) = std::fs::read_dir(folder(data)) else {
        return;
    };
    let mut ids: std::collections::HashSet<String> = noted
        .flatten()
        .filter_map(|f| Some(f.path().file_stem()?.to_string_lossy().into_owned()))
        .collect();
    for e in entries.iter_mut() {
        if !ids.contains(&e.rec.id) {
            continue;
        }
        if e.rec.kind == Kind::Torrent {
            ids.remove(&e.rec.id);
            continue;
        }
        let Some(note) = read(data, &e.rec.id) else {
            continue;
        };
        if note.from.is_some() {
            util::drop_half_moved(&note.path);
            util::drop_half_moved(&util::part_path(&note.path));
        }
        if let Some(path) = unfinished_moved_to(&note, &e.rec) {
            if put_at(&mut e.rec, path) {
                tracing::info!("{} was being moved when the app stopped", e.rec.name);
                ids.remove(&e.rec.id);
            }
            continue;
        }
        let Some((path, rules_done)) = finished_at(&note, &e.rec) else {
            continue;
        };
        if !put_at(&mut e.rec, path) {
            continue;
        }
        if e.rec.status == Status::Completed {
            tracing::info!("{} was being moved when the app stopped", e.rec.name);
            ids.remove(&e.rec.id);
            continue;
        }
        tracing::info!("{} was already finished when the app stopped", e.rec.name);
        e.rec.total = Some(note.size);
        e.rec.downloaded = note.size;
        e.rec.segments.clear();
        e.live.placed = true;
        e.live.finished = true;
        e.live.rules_done = rules_done;
        ids.remove(&e.rec.id);
    }
    for id in ids {
        forget(data, &id);
    }
}

impl Manager {
    pub(super) fn note_finishing(&self, id: &str, path: &Path, size: u64, rules_done: bool) {
        let note = Note {
            path: path.to_path_buf(),
            size,
            rules_done,
            from: None,
        };
        write(&self.paths.data, id, &note);
    }

    pub(super) fn forget_finishing(&self, id: &str) {
        forget(&self.paths.data, id);
    }

    pub(super) fn forget_finished(&self, id: &str) {
        let being_moved =
            read(&self.paths.data, id).is_some_and(|n| n.from.is_some() && !n.rules_done);
        if !being_moved {
            self.forget_finishing(id);
        }
    }

    pub(super) fn note_rule(&self, id: &str, from: &Path, to: &Path) {
        let Ok(m) = std::fs::metadata(from) else {
            return;
        };
        let note = Note {
            path: to.to_path_buf(),
            size: m.len(),
            rules_done: true,
            from: Some(from.to_path_buf()),
        };
        write(&self.paths.data, id, &note);
    }

    pub(super) async fn finish_with_rules(self: &Arc<Self>, id: &str) {
        let _turn = self.turns.take(id).await;
        let wanted = self.with_entry(id, |e| {
            let wanted = !std::mem::take(&mut e.live.rules_done);
            if wanted {
                self.moving.lock().insert(id.to_string(), None);
            }
            wanted
        });
        if wanted != Some(true) {
            return;
        }
        let (this, own) = (self.clone(), id.to_string());
        let orphan = tokio::task::spawn_blocking(move || this.apply_file_rules(&own)).await;
        let wish = self.moving.lock().remove(id).flatten();
        let (Ok(Some(file)), Some(wish)) = (orphan, wish) else {
            return;
        };
        if wish.recycle {
            self.recycle(vec![file]).await;
        } else {
            self.erase(vec![file], wish.shred).await;
        }
    }

    pub(super) async fn finished_before(&self, id: &str) -> bool {
        if self.with_entry(id, |e| std::mem::take(&mut e.live.finished)) != Some(true) {
            return false;
        }
        let Ok(rec) = self.record(id) else {
            return false;
        };
        let path = rec.path();
        if !std::fs::metadata(&path).is_ok_and(|m| Some(m.len()) == rec.total) {
            self.with_entry(id, |e| {
                e.rec.downloaded = 0;
                e.live.placed = false;
                e.live.rules_done = false;
            });
            return false;
        }
        self.verify_hash(id, &path).await;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(dir: &Path, id: &str, name: &str, status: Status) -> Entry {
        let mut rec = blank_record("https://a.example/f.bin");
        rec.id = id.into();
        rec.kind = Kind::Http;
        rec.dir = dir.to_string_lossy().into_owned();
        rec.name = name.into();
        rec.status = status;
        rec.downloaded = 3;
        Entry {
            rec,
            live: Live::default(),
            run: None,
        }
    }

    fn empty_folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_that_was_finished_before_a_crash_is_not_fetched_again() {
        let folder_here = empty_folder("finishing");
        let dir = folder_here.as_path();
        let note = |id: &str, name: &str, size: u64| {
            write(
                dir,
                id,
                &Note {
                    path: dir.join(name),
                    size,
                    rules_done: false,
                    from: None,
                },
            );
        };
        std::fs::write(dir.join("done.bin"), b"12345").unwrap();
        std::fs::write(dir.join("other.bin"), b"1234567").unwrap();
        std::fs::write(dir.join("half.bin"), b"12345").unwrap();
        std::fs::write(util::part_path(&dir.join("half.bin")), b"123").unwrap();
        note("a", "done.bin", 5);
        note("b", "other.bin", 5);
        note("c", "gone.bin", 5);
        note("d", "half.bin", 5);
        note("e", "done.bin", 5);
        note("nobody", "done.bin", 5);
        std::fs::write(place(dir, "f"), b"{ broken").unwrap();
        let mut list = vec![
            entry(dir, "a", "before.bin", Status::Queued),
            entry(dir, "b", "other.bin", Status::Queued),
            entry(dir, "c", "gone.bin", Status::Queued),
            entry(dir, "d", "half.bin", Status::Queued),
            entry(dir, "e", "done.bin", Status::Completed),
            entry(dir, "f", "x.bin", Status::Queued),
            entry(dir, "g", "y.bin", Status::Queued),
        ];
        catch_up(dir, &mut list);
        let finished: Vec<&str> = list
            .iter()
            .filter(|e| e.live.finished)
            .map(|e| e.rec.id.as_str())
            .collect();
        assert_eq!(finished, ["a"]);
        assert_eq!(list[0].rec.name, "done.bin");
        assert_eq!(list[0].rec.total, Some(5));
        assert_eq!(list[0].rec.downloaded, 5);
        assert_eq!(list[1].rec.downloaded, 3);
        let left: Vec<String> = std::fs::read_dir(folder(dir))
            .unwrap()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["a.json"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nothing_happens_without_notes() {
        let dir = empty_folder("nothing-finishing");
        let mut list = vec![entry(&dir, "a", "a.bin", Status::Queued)];
        catch_up(&dir, &mut list);
        assert!(!list[0].live.finished);
        assert_eq!(list[0].rec.downloaded, 3);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_move_that_was_cut_off_is_followed() {
        let dir = empty_folder("finishing-move");
        let (from, to) = (dir.join("a.bin"), dir.join("other/b.bin"));
        std::fs::create_dir_all(dir.join("other")).unwrap();
        let note = Note {
            path: to.clone(),
            size: 5,
            rules_done: false,
            from: Some(from.clone()),
        };
        let found = |status: Status| {
            write(&dir, "a", &note);
            let mut list = vec![entry(&dir, "a", "a.bin", status)];
            catch_up(&dir, &mut list);
            let e = &list[0];
            (e.live.finished, e.rec.path() == to)
        };
        let (part, moved_part) = (util::part_path(&from), util::part_path(&to));
        std::fs::write(&part, b"123").unwrap();
        assert_eq!(found(Status::Paused), (false, false));
        std::fs::write(&moved_part, b"123").unwrap();
        assert_eq!(found(Status::Paused), (false, false));
        assert!(part.exists() && !moved_part.exists());
        std::fs::rename(&part, &moved_part).unwrap();
        assert_eq!(found(Status::Paused), (false, true));
        assert!(read(&dir, "a").is_some(), "kept until the list is saved");
        std::fs::remove_file(&moved_part).unwrap();

        std::fs::write(&from, b"12345").unwrap();
        assert_eq!(found(Status::Active), (true, false));
        assert_eq!(found(Status::Completed), (false, false));
        std::fs::rename(&from, &to).unwrap();
        assert_eq!(found(Status::Active), (true, true));
        assert_eq!(found(Status::Completed), (false, true));

        let third = dir.join("third/b.bin");
        let next = Note {
            path: third,
            from: Some(to.clone()),
            ..note.clone()
        };
        let followed = |status: Status| {
            write(&dir, "a", &next);
            let mut list = vec![entry(&dir, "a", "a.bin", status)];
            catch_up(&dir, &mut list);
            list[0].rec.path() == to
        };
        assert!(
            followed(Status::Completed),
            "the list still has the first place"
        );
        std::fs::rename(&to, &moved_part).unwrap();
        assert!(followed(Status::Paused));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_rule_that_was_cut_off_is_told_apart() {
        let dir = empty_folder("finishing-rule");
        let (from, to) = (dir.join("a.bin"), dir.join("sorted/a.bin"));
        std::fs::create_dir_all(dir.join("sorted")).unwrap();
        let note = Note {
            path: to.clone(),
            size: 5,
            rules_done: true,
            from: Some(from.clone()),
        };
        write(&dir, "a", &note);
        let found = |status: Status| {
            let mut list = vec![entry(&dir, "a", "a.bin", status)];
            catch_up(&dir, &mut list);
            write(&dir, "a", &note);
            let e = &list[0];
            (e.live.finished, e.live.rules_done, e.rec.path() == to)
        };
        assert_eq!(found(Status::Active), (false, false, false));
        std::fs::write(&from, b"12345").unwrap();
        assert_eq!(found(Status::Active), (true, false, false));
        assert_eq!(found(Status::Completed), (false, false, false));
        std::fs::rename(&from, &to).unwrap();
        assert_eq!(found(Status::Active), (true, true, true));
        assert_eq!(found(Status::Completed), (false, false, true));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_our_own_unfinished_files_of_removed_downloads_go() {
        let dir = empty_folder("leaving");
        let part = |name: &str| util::part_path(&dir.join(name));
        for name in ["gone.bin", "again.bin"] {
            std::fs::write(part(name), b"123").unwrap();
        }
        std::fs::write(dir.join("mine.txt"), b"123").unwrap();
        note_leaving(&dir, "a", &[part("gone.bin"), dir.join("mine.txt")]);
        note_leaving(&dir, "b", &[part("again.bin")]);
        std::fs::write(leaving(&dir).join("c.json"), b"broken").unwrap();
        let list = vec![entry(&dir, "n", "again.bin", Status::Paused)];
        delete_left_over(&dir, &list);
        assert!(!part("gone.bin").exists());
        assert!(part("again.bin").exists());
        assert!(dir.join("mine.txt").exists());
        assert_eq!(std::fs::read_dir(leaving(&dir)).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
