use super::*;
use std::collections::HashMap;

#[derive(Debug, PartialEq)]
enum Likeness {
    Same,
    Unfinished,
    Different,
}

pub(super) struct Shelf {
    spare: PathBuf,
    placed: HashMap<PathBuf, PathBuf>,
}

impl Shelf {
    pub(super) fn new(dest: &Path, archive: &Path) -> Self {
        let mark = crc32fast::hash(archive.to_string_lossy().as_bytes());
        Shelf {
            spare: dest.join(format!(".multron-{mark:08x}.unpacking")),
            placed: HashMap::new(),
        }
    }

    pub(super) fn place(&self, to: &Path) -> Result<PathBuf> {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let place = match self.placed.get(to) {
            Some(own) => own.clone(),
            None if crate::util::is_taken(to) => self.spare.clone(),
            None => return Ok(to.to_path_buf()),
        };
        match std::fs::remove_file(&place) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(place),
        }
    }

    pub(super) fn keep(&mut self, written: &Path, to: &Path) -> Result<PathBuf> {
        if written != self.spare {
            self.placed.insert(to.to_path_buf(), written.to_path_buf());
            return Ok(written.to_path_buf());
        }
        let place = match likeness(to, written).unwrap_or(Likeness::Different) {
            Likeness::Same => {
                std::fs::remove_file(written)?;
                return Ok(to.to_path_buf());
            }
            Likeness::Unfinished if std::fs::rename(written, to).is_ok() => to.to_path_buf(),
            _ => crate::util::move_to_free(written, to)?,
        };
        self.placed.insert(to.to_path_buf(), place.clone());
        Ok(place)
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.spare);
    }
}

fn likeness(there: &Path, new: &Path) -> std::io::Result<Likeness> {
    let kind = std::fs::symlink_metadata(there)?;
    let size = std::fs::metadata(new)?.len();
    if !kind.is_file() || kind.len() > size {
        return Ok(Likeness::Different);
    }
    let mut old = File::open(there)?;
    let mut fresh = File::open(new)?;
    let mut left = kind.len();
    let (mut a, mut b) = (vec![0u8; 256 * 1024], vec![0u8; 256 * 1024]);
    while left > 0 {
        let n = left.min(a.len() as u64) as usize;
        old.read_exact(&mut a[..n])?;
        fresh.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(Likeness::Different);
        }
        left -= n as u64;
    }
    Ok(if kind.len() == size {
        Likeness::Same
    } else {
        Likeness::Unfinished
    })
}

pub(super) fn trouble_here(e: &anyhow::Error) -> bool {
    use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem, StorageFull};
    e.to_string().contains(BOMB)
        || e.downcast_ref::<std::io::Error>().is_some_and(|e| {
            [PermissionDenied, ReadOnlyFilesystem, StorageFull].contains(&e.kind())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-shelf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(shelf: &mut Shelf, to: &Path, text: &str) -> PathBuf {
        let place = shelf.place(to).unwrap();
        std::fs::write(&place, text).unwrap();
        shelf.keep(&place, to).unwrap()
    }

    fn read(p: PathBuf) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn files_that_are_already_there_are_never_replaced() {
        let dir = folder("own");
        std::fs::write(dir.join("photo.jpg"), "my own").unwrap();
        std::fs::write(dir.join("same.txt"), "equal").unwrap();
        std::fs::write(dir.join("half.txt"), "beg").unwrap();
        std::fs::create_dir(dir.join("folder.txt")).unwrap();
        let mut shelf = Shelf::new(&dir, Path::new("/x/a.zip"));
        assert_eq!(
            put(&mut shelf, &dir.join("photo.jpg"), "from the archive"),
            dir.join("photo (1).jpg")
        );
        assert_eq!(
            put(&mut shelf, &dir.join("same.txt"), "equal"),
            dir.join("same.txt")
        );
        assert_eq!(
            put(&mut shelf, &dir.join("half.txt"), "beginning"),
            dir.join("half.txt")
        );
        assert_eq!(
            put(&mut shelf, &dir.join("folder.txt"), "text"),
            dir.join("folder (1).txt")
        );
        assert_eq!(
            put(&mut shelf, &dir.join("new/one.txt"), "new"),
            dir.join("new/one.txt")
        );
        drop(shelf);
        assert_eq!(read(dir.join("photo.jpg")), "my own");
        assert_eq!(read(dir.join("half.txt")), "beginning");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 7);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_of_two_equal_names_in_an_archive_wins() {
        let dir = folder("twice");
        std::fs::write(dir.join("b.txt"), "my own").unwrap();
        let mut shelf = Shelf::new(&dir, Path::new("/x/a.tar"));
        for text in ["first, longer", "second"] {
            put(&mut shelf, &dir.join("a.txt"), text);
            put(&mut shelf, &dir.join("b.txt"), text);
        }
        drop(shelf);
        assert_eq!(read(dir.join("a.txt")), "second");
        assert_eq!(read(dir.join("b.txt")), "my own");
        assert_eq!(read(dir.join("b (1).txt")), "second");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_full_disk_is_no_wrong_password() {
        let full = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::StorageFull));
        let broken = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::InvalidData));
        assert!(trouble_here(&full));
        assert!(trouble_here(&anyhow!("{BOMB}")));
        assert!(!trouble_here(&broken));
    }
}
