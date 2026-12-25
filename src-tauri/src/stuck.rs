use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LET_IT_CLOSE: Duration = Duration::from_secs(10);
const LET_IT_SAVE: Duration = Duration::from_secs(25);
const LET_IT_END: Duration = Duration::from_secs(3);
const LOOK_AGAIN: Duration = Duration::from_millis(250);

fn replaced_name(me: &Path) -> PathBuf {
    let mut name = me.as_os_str().to_owned();
    name.push(" (deleted)");
    name.into()
}

fn runs_replaced(entry: &Path, me: &Path) -> bool {
    std::fs::read_link(entry.join("exe")).is_ok_and(|exe| exe == replaced_name(me))
}

fn arguments(entry: &Path) -> Vec<String> {
    let text = std::fs::read(entry.join("cmdline")).unwrap_or_default();
    text.split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect()
}

fn knows_the_command_line(entry: &Path) -> bool {
    let wanted = crate::cli::STATE_FILE.as_bytes();
    let Ok(mut file) = std::fs::File::open(entry.join("exe")) else {
        return false;
    };
    let mut block = vec![0; 1 << 20];
    let mut kept = 0;
    loop {
        match file.read(&mut block[kept..]) {
            Ok(0) | Err(_) => return false,
            Ok(n) => {
                let have = kept + n;
                if block[..have].windows(wanted.len()).any(|w| w == wanted) {
                    return true;
                }
                kept = have.min(wanted.len() - 1);
                block.copy_within(have - kept..have, 0);
            }
        }
    }
}

fn older_copies(proc: &Path, me: &Path) -> Vec<PathBuf> {
    let user = unsafe { libc::geteuid() };
    let Ok(list) = std::fs::read_dir(proc) else {
        return Vec::new();
    };
    list.flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.parse::<u32>().is_ok())
        })
        .filter(|p| runs_replaced(p, me))
        .filter(|p| p.metadata().is_ok_and(|m| m.uid() == user))
        .filter(|p| {
            let args = arguments(p);
            !crate::cli::is_invocation(&args) && !crate::nativehost::is_invocation(&args)
        })
        .filter(|p| knows_the_command_line(p))
        .collect()
}

fn wait_until_gone(copies: &mut Vec<PathBuf>, me: &Path, longest: Duration) -> bool {
    let began = Instant::now();
    loop {
        copies.retain(|p| runs_replaced(p, me));
        if copies.is_empty() {
            return true;
        }
        if began.elapsed() >= longest {
            return false;
        }
        std::thread::sleep(LOOK_AGAIN);
    }
}

fn signal(copies: &[PathBuf], me: &Path, what: libc::c_int) {
    for copy in copies.iter().filter(|p| runs_replaced(p, me)) {
        let pid = copy.file_name().and_then(|n| n.to_str()?.parse().ok());
        if let Some(pid) = pid {
            unsafe { libc::kill(pid, what) };
        }
    }
}

pub fn make_room() {
    let Ok(me) = crate::own_exe::own_exe() else {
        return;
    };
    let mut copies = older_copies(Path::new("/proc"), &me);
    let began = Instant::now();
    while !wait_until_gone(&mut copies, &me, LOOK_AGAIN) {
        if crate::cli::listening() {
            return;
        }
        let longest = match crate::one_app::somebody_saves() {
            true => LET_IT_SAVE,
            false => LET_IT_CLOSE,
        };
        if began.elapsed() >= longest {
            tracing::warn!("an older version was stuck while closing and is ended now");
            signal(&copies, &me, libc::SIGTERM);
            if !wait_until_gone(&mut copies, &me, LET_IT_END) {
                signal(&copies, &me, libc::SIGKILL);
                wait_until_gone(&mut copies, &me, LET_IT_END);
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(proc: &Path, id: &str, exe: &Path, args: &[&str]) {
        let entry = proc.join(id);
        std::fs::create_dir_all(&entry).unwrap();
        std::os::unix::fs::symlink(exe, entry.join("exe")).unwrap();
        std::fs::write(entry.join("cmdline"), args.join("\0")).unwrap();
    }

    #[test]
    fn only_a_replaced_app_with_a_command_line_counts() {
        let dir = std::env::temp_dir().join(format!("mdm-stuck-{}", uuid::Uuid::new_v4()));
        let proc = dir.join("proc");
        std::fs::create_dir_all(&proc).unwrap();
        let me = dir.join("app");
        let replaced = replaced_name(&me);
        let mut program = vec![7u8; (1 << 20) - 3];
        program.extend_from_slice(b"cli.json and more");
        std::fs::write(&me, &program).unwrap();
        std::fs::write(&replaced, &program).unwrap();
        let ancient = dir.join("ancient");
        std::fs::write(replaced_name(&ancient), b"no such file name").unwrap();

        process(&proc, "10", &replaced, &["app", "--minimized"]);
        process(&proc, "11", &me, &["app"]);
        process(&proc, "12", &replaced, &["app", "list", "--json"]);
        process(&proc, "13", &replaced, &["app", "chrome-extension://x/"]);
        process(&proc, "self", &replaced, &["app"]);
        process(&proc, "14", &replaced_name(&ancient), &["ancient"]);

        assert_eq!(older_copies(&proc, &me), vec![proc.join("10")]);
        assert!(older_copies(&proc, &ancient).is_empty());
        let mut copies = older_copies(&proc, &me);
        assert!(!wait_until_gone(&mut copies, &me, Duration::ZERO));
        std::fs::remove_dir_all(proc.join("10")).unwrap();
        assert!(wait_until_gone(&mut copies, &me, Duration::ZERO));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
