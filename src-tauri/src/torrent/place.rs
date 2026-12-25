use super::*;

const MOST_NUMBERS: usize = 10_000;

#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub dir: &'a Path,
    pub end: Option<&'a Path>,
    pub taken: &'a [(PathBuf, u64)],
}

impl<'a> From<&'a Path> for Place<'a> {
    fn from(dir: &'a Path) -> Self {
        Place {
            dir,
            end: None,
            taken: &[],
        }
    }
}

impl<'a> From<&'a PathBuf> for Place<'a> {
    fn from(dir: &'a PathBuf) -> Self {
        dir.as_path().into()
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Spot {
    AsWanted,
    Folder(String),
    File(PathBuf),
}

pub fn path_key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if cfg!(any(windows, target_os = "macos")) {
        text.to_lowercase()
    } else {
        text
    }
}

struct Taken {
    files: HashMap<String, u64>,
    folders: HashSet<String>,
}

impl Taken {
    fn new(list: &[(PathBuf, u64)]) -> Self {
        Taken {
            files: list.iter().map(|(p, len)| (path_key(p), *len)).collect(),
            folders: list
                .iter()
                .flat_map(|(p, _)| p.ancestors().skip(1).map(path_key))
                .collect(),
        }
    }

    fn clashes(&self, path: &Path, len: u64) -> bool {
        let name = path_key(path);
        self.folders.contains(&name)
            || self.files.get(&name).is_some_and(|other| *other != len)
            || path
                .ancestors()
                .skip(1)
                .any(|p| self.files.contains_key(&path_key(p)))
    }
}

pub(super) fn free_spot(
    place: Place,
    files: &[(PathBuf, u64)],
    folder: Option<&str>,
    name: &str,
) -> Spot {
    if place.taken.is_empty() {
        return Spot::AsWanted;
    }
    let taken = Taken::new(place.taken);
    let roots: Vec<&Path> = std::iter::once(place.dir).chain(place.end).collect();
    let fits = |folder: Option<&str>, files: &[(PathBuf, u64)]| {
        roots.iter().all(|root| {
            let base = folder.map_or_else(|| root.to_path_buf(), |f| root.join(f));
            files
                .iter()
                .all(|(file, len)| !taken.clashes(&base.join(file), *len))
        })
    };
    let unused = |name: &Path| roots.iter().all(|root| !root.join(name).exists());
    if fits(folder, files) {
        return Spot::AsWanted;
    }
    if let (None, [(file, len)]) = (folder, files) {
        return (1..MOST_NUMBERS)
            .map(|n| crate::torrent_paths::with_suffix(file, n))
            .find(|f| fits(None, &[(f.clone(), *len)]) && unused(f))
            .map_or(Spot::AsWanted, Spot::File);
    }
    let wanted = folder.unwrap_or(name);
    let first = usize::from(folder.is_some());
    (first..MOST_NUMBERS)
        .map(|n| match n {
            0 => wanted.to_string(),
            _ => format!("{wanted} ({n})"),
        })
        .find(|f| fits(Some(f), files) && unused(Path::new(f)))
        .map_or(Spot::AsWanted, Spot::Folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(files: &[(&str, u64)]) -> Vec<(PathBuf, u64)> {
        files.iter().map(|(p, l)| (PathBuf::from(p), *l)).collect()
    }

    fn spot(taken: &[(&str, u64)], files: &[(&str, u64)], folder: Option<&str>) -> Spot {
        let taken = list(taken);
        let place = Place {
            dir: Path::new("/dl"),
            end: None,
            taken: &taken,
        };
        free_spot(place, &list(files), folder, "Pack")
    }

    #[test]
    fn a_single_file_does_not_overwrite_the_file_of_another_torrent() {
        let taken = [("/dl/one.bin", 9), ("/dl/one (1).bin", 5)];
        assert_eq!(
            spot(&taken, &[("one.bin", 12)], None),
            Spot::File("one (2).bin".into())
        );
        assert_eq!(spot(&taken, &[("one.bin", 9)], None), Spot::AsWanted);
        assert_eq!(spot(&taken, &[("two.bin", 12)], None), Spot::AsWanted);
        assert_eq!(spot(&[], &[("one.bin", 12)], None), Spot::AsWanted);
    }

    #[test]
    fn a_folder_and_a_file_never_get_the_same_name() {
        assert_eq!(
            spot(&[("/dl/x", 9)], &[("a", 1), ("b", 1)], Some("x")),
            Spot::Folder("x (1)".into())
        );
        assert_eq!(
            spot(&[("/dl/x/a", 9)], &[("x", 1)], None),
            Spot::File("x (1)".into())
        );
    }

    #[test]
    fn torrents_that_only_share_the_folder_stay_together() {
        let taken = [("/dl/Show/e1.mkv", 9)];
        assert_eq!(
            spot(&taken, &[("e2.mkv", 7), ("e3.mkv", 7)], Some("Show")),
            Spot::AsWanted
        );
        assert_eq!(
            spot(&taken, &[("e1.mkv", 7), ("e3.mkv", 7)], Some("Show")),
            Spot::Folder("Show (1)".into())
        );
        assert_eq!(
            spot(&[("/dl/a", 9)], &[("a", 7), ("b", 7)], None),
            Spot::Folder("Pack".into())
        );
    }

    #[test]
    fn the_place_it_moves_to_later_counts_as_well() {
        let taken = list(&[("/done/one.bin", 9)]);
        let place = Place {
            dir: Path::new("/parts"),
            end: Some(Path::new("/done")),
            taken: &taken,
        };
        assert_eq!(
            free_spot(place, &list(&[("one.bin", 12)]), None, "one.bin"),
            Spot::File("one (1).bin".into())
        );
    }
}
