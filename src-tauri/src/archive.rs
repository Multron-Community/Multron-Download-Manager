use std::fs::File;
use std::io::Read;
use std::path::Path;

const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
const SEVEN_ZIP_MAGIC: &[u8] = b"7z\xBC\xAF\x27\x1C";
const RAR_MAGIC: &[u8] = b"Rar!\x1A\x07";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Zip,
    SevenZip,
    Rar,
}

fn kind_of(path: &Path) -> Option<Kind> {
    let mut head = [0u8; 8];
    let mut file = File::open(path).ok()?;
    let n = file.read(&mut head).ok()?;
    let head = &head[..n];
    if head.starts_with(ZIP_MAGIC) {
        Some(Kind::Zip)
    } else if head.starts_with(SEVEN_ZIP_MAGIC) {
        Some(Kind::SevenZip)
    } else if head.starts_with(RAR_MAGIC) {
        Some(Kind::Rar)
    } else {
        None
    }
}

pub fn locked(path: &Path) -> Option<Kind> {
    match kind_of(path)? {
        Kind::Zip => zip_locked(path).then_some(Kind::Zip),
        Kind::SevenZip => seven_zip_locked(path).then_some(Kind::SevenZip),
        Kind::Rar => rar_locked(path).then_some(Kind::Rar),
    }
}

fn zip_locked(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(mut zip) = zip::ZipArchive::new(file) else {
        return false;
    };
    (0..zip.len()).any(|i| zip.by_index_raw(i).is_ok_and(|f| f.encrypted()))
}

fn seven_zip_locked(path: &Path) -> bool {
    let mut reader = match sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty())
    {
        Ok(r) => r,
        Err(e) => return is_password_error(&e),
    };
    let mut locked = false;
    let result = reader.for_each_entries(|entry, data| {
        if !entry.has_stream || entry.is_directory || entry.size == 0 {
            return Ok(true);
        }
        let mut probe = [0u8; 1];
        match data.read_exact(&mut probe) {
            Ok(()) => Ok(false),
            Err(e) => {
                locked = true;
                Err(sevenz_rust2::Error::from(e))
            }
        }
    });
    locked || matches!(result, Err(ref e) if is_password_error(e))
}

fn is_password_error(e: &sevenz_rust2::Error) -> bool {
    matches!(
        e,
        sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_)
    )
}

fn read_vint(data: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *data.get(*pos)?;
        *pos += 1;
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn rar_locked(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut data = vec![0u8; 64 * 1024];
    let Ok(n) = file.read(&mut data) else {
        return false;
    };
    data.truncate(n);
    if data.starts_with(b"Rar!\x1A\x07\x01\x00") {
        let mut pos = 8 + 4;
        let Some(_size) = read_vint(&data, &mut pos) else {
            return false;
        };
        return read_vint(&data, &mut pos) == Some(4);
    }
    if data.starts_with(b"Rar!\x1A\x07\x00") {
        let mut pos = 7;
        while pos + 7 <= data.len() {
            let kind = data[pos + 2];
            let flags = u16::from_le_bytes([data[pos + 3], data[pos + 4]]);
            let size = u16::from_le_bytes([data[pos + 5], data[pos + 6]]) as usize;
            match kind {
                0x73 if flags & 0x0080 != 0 => return true,
                0x74 => return flags & 0x0004 != 0,
                _ => {}
            }
            if size < 7 {
                return false;
            }
            let mut next = pos + size;
            if flags & 0x8000 != 0 && pos + 11 <= data.len() {
                next += u32::from_le_bytes([
                    data[pos + 7],
                    data[pos + 8],
                    data[pos + 9],
                    data[pos + 10],
                ]) as usize;
            }
            pos = next;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unpack::password_fits;
    use std::io::Write;
    use std::path::PathBuf;
    use zip::write::SimpleFileOptions;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-archive-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_zip(path: &Path, mode: zip::AesMode) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let options = SimpleFileOptions::default().with_aes_encryption(mode, "secret");
        zip.start_file("inner/setup.exe", options).unwrap();
        zip.write_all(b"MZ pretend program").unwrap();
        zip.start_file("../../readme.txt", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"hello").unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn finds_and_opens_password_protected_zips() {
        for (name, mode) in [
            ("aes256", zip::AesMode::Aes256),
            ("aes128", zip::AesMode::Aes128),
        ] {
            let dir = temp(name);
            let archive = dir.join("files.zip");
            write_zip(&archive, mode);
            assert_eq!(locked(&archive), Some(Kind::Zip));
            assert!(!password_fits(&archive, "wrong"));
            assert!(password_fits(&archive, "secret"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn plain_files_are_not_locked() {
        let dir = temp("plain");
        let text = dir.join("a.txt");
        std::fs::write(&text, b"hello").unwrap();
        assert_eq!(locked(&text), None);
        let archive = dir.join("open.zip");
        let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
        zip.start_file("a.txt", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"hello").unwrap();
        zip.finish().unwrap();
        assert_eq!(locked(&archive), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_and_opens_password_protected_7z() {
        let dir = temp("7z");
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("tool.exe"), b"MZ another pretend program").unwrap();
        let archive = dir.join("files.7z");
        sevenz_rust2::compress_to_path_encrypted(&src, &archive, "secret".into()).unwrap();
        assert_eq!(locked(&archive), Some(Kind::SevenZip));
        assert!(!password_fits(&archive, "wrong"));
        assert!(password_fits(&archive, "secret"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_rar_encryption_flags() {
        let dir = temp("rar");
        let rar5 = dir.join("locked5.rar");
        std::fs::write(
            &rar5,
            b"Rar!\x1A\x07\x01\x00\x00\x00\x00\x00\x05\x04\x00\x00\x00",
        )
        .unwrap();
        assert_eq!(locked(&rar5), Some(Kind::Rar));
        let open5 = dir.join("open5.rar");
        std::fs::write(
            &open5,
            b"Rar!\x1A\x07\x01\x00\x00\x00\x00\x00\x05\x01\x00\x00\x00",
        )
        .unwrap();
        assert_eq!(locked(&open5), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
