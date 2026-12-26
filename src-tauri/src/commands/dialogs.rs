use std::path::PathBuf;

use serde::Deserialize;
use tauri::{Window, Wry};
use tauri_plugin_dialog::{
    DialogExt, FileDialogBuilder, FilePath, MessageDialogButtons, MessageDialogKind,
    MessageDialogResult,
};
use tokio::sync::oneshot;

use super::*;

#[derive(Deserialize)]
pub struct Filter {
    name: String,
    extensions: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wanted {
    title: Option<String>,
    default_path: Option<PathBuf>,
    filters: Vec<Filter>,
    multiple: bool,
    directory: bool,
}

type Tell<T> = Box<dyn FnOnce(T) + Send>;

async fn answer<T: Send + 'static>(show: impl FnOnce(Tell<T>)) -> Option<T> {
    let (tell, told) = oneshot::channel();
    show(Box::new(move |chosen| {
        let _ = tell.send(chosen);
    }));
    told.await.ok()
}

fn start_at(wanted: PathBuf) -> (Option<PathBuf>, Option<String>) {
    let path: PathBuf = wanted.components().collect();
    if path.is_dir() {
        return (Some(path), None);
    }
    match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => (
            (folder.components().count() > 0).then(|| folder.to_path_buf()),
            Some(name.to_string_lossy().into_owned()),
        ),
        _ => (Some(path), None),
    }
}

fn dialog(window: &Window, wanted: Wanted, on_window: bool) -> FileDialogBuilder<Wry> {
    let mut dialog = window.dialog().file();
    if on_window {
        dialog = dialog.set_parent(window);
    }
    if let Some(title) = wanted.title {
        dialog = dialog.set_title(title);
    }
    if let Some(path) = wanted.default_path {
        let (folder, name) = start_at(path);
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        if let Some(name) = name {
            dialog = dialog.set_file_name(name);
        }
    }
    for filter in wanted.filters {
        let extensions: Vec<&str> = filter.extensions.iter().map(String::as_str).collect();
        dialog = dialog.add_filter(filter.name, &extensions);
    }
    dialog
}

#[tauri::command]
pub async fn choose_paths(window: Window, options: Wanted) -> R<Option<Vec<FilePath>>> {
    let (multiple, directory) = (options.multiple, options.directory);
    let dialog = dialog(&window, options, cfg!(any(windows, target_os = "macos")));
    let one = |path: Option<FilePath>| path.map(|p| vec![p]);
    let chosen = match (directory, multiple) {
        (true, true) => answer(|tell| dialog.pick_folders(tell)).await.flatten(),
        (true, false) => one(answer(|tell| dialog.pick_folder(tell)).await.flatten()),
        (false, true) => answer(|tell| dialog.pick_files(tell)).await.flatten(),
        (false, false) => one(answer(|tell| dialog.pick_file(tell)).await.flatten()),
    };
    Ok(chosen.map(|paths| paths.into_iter().map(FilePath::simplified).collect()))
}

#[tauri::command]
pub async fn choose_save_path(window: Window, options: Wanted) -> R<Option<FilePath>> {
    let dialog = dialog(&window, options, true);
    let chosen = answer(|tell| dialog.save_file(tell)).await.flatten();
    Ok(chosen.map(FilePath::simplified))
}

#[tauri::command]
pub async fn show_message(
    window: Window,
    message: String,
    title: Option<String>,
    kind: Option<MessageDialogKind>,
    buttons: Option<MessageDialogButtons>,
) -> R<MessageDialogResult> {
    let mut dialog = window
        .dialog()
        .message(message)
        .kind(kind.unwrap_or_default())
        .buttons(buttons.unwrap_or_default())
        .parent(&window);
    if let Some(title) = title {
        dialog = dialog.title(title);
    }
    Ok(answer(|tell| dialog.show_with_result(tell))
        .await
        .unwrap_or(MessageDialogResult::Cancel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_work_goes_on_while_a_dialog_is_open() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_time()
            .build()
            .unwrap();
        let (close, closed) = std::sync::mpsc::channel::<()>();
        let open = runtime.spawn(answer(move |tell: Tell<u32>| {
            std::thread::spawn(move || {
                closed.recv().unwrap();
                tell(7);
            });
        }));
        let (done, other) = std::sync::mpsc::channel();
        runtime.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            done.send(()).unwrap();
        });
        let went_on = other.recv_timeout(std::time::Duration::from_secs(10));
        close.send(()).unwrap();
        assert!(went_on.is_ok(), "an open dialog stopped everything else");
        assert_eq!(runtime.block_on(open).unwrap(), Some(7));
    }

    #[test]
    fn a_dialog_that_never_opened_counts_as_cancelled() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        assert_eq!(runtime.block_on(answer(|tell: Tell<u32>| drop(tell))), None);
    }

    #[test]
    fn dialogs_open_in_the_wanted_folder() {
        let there = std::env::temp_dir().join(format!("mdm-dialogs-{}", std::process::id()));
        std::fs::create_dir_all(&there).unwrap();
        assert_eq!(start_at(there.clone()), (Some(there.clone()), None));
        let named = (Some(there.clone()), Some("a.torrent".to_string()));
        assert_eq!(start_at(there.join("a.torrent")), named);
        std::fs::write(there.join("a.torrent"), b"x").unwrap();
        assert_eq!(start_at(there.join("a.torrent")), named);
        assert_eq!(
            start_at("backup.json".into()),
            (None, Some("backup.json".into()))
        );
        std::fs::remove_dir_all(there).unwrap();
    }
}
