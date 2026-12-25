use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use parking_lot::Mutex;

const OURS: &str = "multron-";
static TURN: AtomicU32 = AtomicU32::new(0);
static TOLD: Mutex<Option<PathBuf>> = Mutex::new(None);

pub struct Picture<'a> {
    pub rgba: &'a [u8],
    pub width: u32,
    pub height: u32,
}

pub struct Folder {
    dir: PathBuf,
    stem: String,
}

pub fn parent() -> PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("tray-icon")
}

impl Folder {
    pub fn write(parent: &Path, idle: Picture, frames: &[Picture]) -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let turn = TURN.fetch_add(1, Ordering::Relaxed);
        let stem = format!("{OURS}{}-{turn}", std::process::id());
        std::fs::create_dir_all(parent)?;
        let dir = parent.canonicalize()?.join(&stem);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let folder = Self { dir, stem };
        folder.save(None, &idle)?;
        for (i, frame) in frames.iter().enumerate() {
            folder.save(Some(i), frame)?;
        }
        Ok(folder)
    }

    fn save(&self, frame: Option<usize>, picture: &Picture) -> std::io::Result<()> {
        let file = std::fs::File::create(self.dir.join(format!("{}.png", self.name(frame))))?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), picture.width, picture.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(picture.rgba)?;
        writer.finish()?;
        Ok(())
    }

    pub fn name(&self, frame: Option<usize>) -> String {
        match frame {
            Some(i) => format!("{}-{i}", self.stem),
            None => format!("{}-idle", self.stem),
        }
    }

    pub fn show(&self, tray: &tauri::tray::TrayIcon, frame: Option<usize>) {
        let name = self.name(frame);
        let dir = self.dir.clone();
        let _ = tray.with_inner_tray_icon(move |inner| {
            let mut indicator = unsafe { std::ptr::read(inner.app_indicator()) };
            let mut told = TOLD.lock();
            if told.as_ref() != Some(&dir) {
                indicator.set_icon_theme_path(&dir.to_string_lossy());
                *told = Some(dir);
            }
            indicator.set_icon_full(&name, "Multron Download Manager");
        });
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn tidy(parent: &Path, in_use: impl Fn(u32) -> bool) {
    for entry in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let owner = name
            .to_str()
            .and_then(|n| n.strip_prefix(OURS))
            .and_then(|n| n.split('-').next())
            .and_then(|n| n.parse().ok());
        if owner.is_some_and(|pid| !in_use(pid)) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub fn left_by_others() {
    let own = std::process::id();
    tidy(&parent(), |pid| {
        pid == own || Path::new(&format!("/proc/{pid}")).exists()
    });
}

pub fn leave() {
    let own = std::process::id();
    tidy(&parent(), |pid| pid != own);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(rgba: &[u8]) -> Picture<'_> {
        Picture {
            rgba,
            width: 2,
            height: 2,
        }
    }

    #[test]
    fn every_frame_is_a_file_of_one_folder() {
        let root = std::env::temp_dir().join(format!("multron-tray-{}", uuid::Uuid::new_v4()));
        let colours: Vec<Vec<u8>> = (0..12u8).map(|i| [i * 20, 1, 2, 255].repeat(4)).collect();
        let frames: Vec<Picture> = colours.iter().map(|c| picture(c)).collect();
        let idle = [9u8, 9, 9, 255].repeat(4);
        let folder = Folder::write(&root, picture(&idle), &frames).unwrap();
        let second = Folder::write(&root, picture(&idle), &frames).unwrap();
        assert_ne!(folder.name(Some(3)), second.name(Some(3)));
        assert_eq!(std::fs::read_dir(&folder.dir).unwrap().count(), 13);
        let file = std::fs::File::open(folder.dir.join(format!("{}.png", folder.name(Some(5)))));
        let mut reader = png::Decoder::new(std::io::BufReader::new(file.unwrap()))
            .read_info()
            .unwrap();
        let mut out = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut out).unwrap();
        assert_eq!(out, colours[5]);
        let gone = folder.dir.clone();
        drop(folder);
        assert!(!gone.exists() && second.dir.exists());
        std::mem::forget(second);
        std::fs::create_dir(root.join("tray-icon-77-1")).unwrap();
        std::fs::create_dir(root.join("multron-4000000000-0")).unwrap();
        tidy(&root, |pid| pid == std::process::id());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        tidy(&root, |_| false);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        assert!(root.join("tray-icon-77-1").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
