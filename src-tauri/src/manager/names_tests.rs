use super::*;

fn holder(id: &str, dir: &Path, name: &str, status: Status) -> Entry {
    let mut rec = blank_record(&format!("https://a.example/{id}"));
    rec.id = id.into();
    rec.name = name.into();
    rec.dir = dir.to_string_lossy().into_owned();
    rec.status = status;
    Entry {
        rec,
        live: Live::default(),
        run: None,
    }
}

fn video(id: &str, dir: &Path, title: Option<&str>, copy: u32) -> Entry {
    let mut entry = holder(id, dir, "page", Status::Queued);
    entry.rec.kind = Kind::Media;
    entry.rec.url = "https://v.example/watch".into();
    entry.rec.media = Some(MediaOptions {
        filename: title.map(str::to_string),
        copy,
        ..serde_json::from_value(serde_json::json!({ "quality": "best" })).unwrap()
    });
    entry
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mdm-names-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn unfinished_downloads_never_share_a_name() {
    let dir = folder("share");
    let entries = Mutex::new(vec![
        holder("a", &dir, "film.mkv", Status::Active),
        holder("b", &dir, "film (1).mkv", Status::Paused),
        holder("c", &dir, "film (2).mkv", Status::Completed),
    ]);
    let here = dir.to_string_lossy();
    assert_eq!(free_name(&entries, "x", &here, "film.mkv"), "film (2).mkv");
    assert_eq!(free_name(&entries, "a", &here, "film.mkv"), "film.mkv");
    assert_eq!(free_name(&entries, "x", &here, "other.mkv"), "other.mkv");
    std::fs::write(dir.join("film (2).mkv"), b"x").unwrap();
    assert_eq!(free_name(&entries, "x", &here, "film.mkv"), "film (3).mkv");
    assert!(name_in_use(&entries.lock(), "x", &here, "FILM.mkv"));
    assert!(!name_in_use(&entries.lock(), "a", &here, "film.mkv"));
    let elsewhere = folder("elsewhere");
    assert!(!name_in_use(
        &entries.lock(),
        "x",
        &elsewhere.to_string_lossy(),
        "film.mkv"
    ));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&elsewhere).ok();
}

#[test]
fn many_downloads_with_one_name_at_the_same_time_get_different_names() {
    let dir = folder("many");
    let here = dir.to_string_lossy().into_owned();
    let entries = Arc::new(Mutex::new(Vec::new()));
    let threads: Vec<_> = (0..12)
        .map(|n| {
            let (entries, dir, here) = (entries.clone(), dir.clone(), here.clone());
            std::thread::spawn(move || {
                for i in 0..12 {
                    let id = format!("{n}-{i}");
                    loop {
                        let name = free_name(&entries, &id, &here, "same.bin");
                        let mut list = entries.lock();
                        if name_in_use(&list, &id, &here, &name) {
                            continue;
                        }
                        list.push(holder(&id, &dir, &name, Status::Queued));
                        break;
                    }
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    let names: std::collections::HashSet<String> =
        entries.lock().iter().map(|e| e.rec.name.clone()).collect();
    assert_eq!(names.len(), 144);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_video_added_twice_gets_a_file_of_its_own() {
    let dir = folder("video");
    let entries = Mutex::new(vec![video("a", &dir, None, 0)]);
    assert_eq!(free_copy(&entries, &video("b", &dir, None, 0).rec), 1);
    entries.lock().push(video("b", &dir, None, 1));
    assert_eq!(free_copy(&entries, &video("c", &dir, None, 0).rec), 2);
    assert_eq!(free_copy(&entries, &video("a", &dir, None, 0).rec), 0);

    let titled = video("d", &dir, Some("Live now"), 0);
    assert_eq!(free_copy(&entries, &titled.rec), 0);
    std::fs::write(dir.join("Live now.mp4"), b"x").unwrap();
    assert_eq!(free_copy(&entries, &titled.rec), 1);

    let mut other = video("e", &dir, None, 0);
    other.rec.url = "https://v.example/another".into();
    assert_eq!(free_copy(&entries, &other.rec), 0);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_deleted_folder_is_made_again_but_not_a_missing_drive() {
    let dir = folder("again");
    let inner = dir.join("Torrents");
    make_folder_again(&inner);
    assert!(inner.is_dir());
    let far = dir.join("drive").join("Torrents");
    make_folder_again(&far);
    assert!(!far.exists());
    std::fs::remove_dir_all(&dir).ok();
}
