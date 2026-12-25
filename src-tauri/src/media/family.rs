use super::*;
use std::collections::BTreeSet;
use std::process::Output;

static RUNNING: parking_lot::Mutex<BTreeSet<u32>> = parking_lot::Mutex::new(BTreeSet::new());

#[cfg(unix)]
const LAST_WORDS: Duration = Duration::from_secs(3);

pub(super) struct Family {
    first: Option<u32>,
}

pub(super) fn start(cmd: &mut Command) -> std::io::Result<(tokio::process::Child, Family)> {
    hide_console(cmd);
    #[cfg(unix)]
    cmd.process_group(0);
    let child = cmd.kill_on_drop(false).spawn()?;
    let first = child.id();
    RUNNING.lock().extend(first);
    Ok((child, Family { first }))
}

pub(super) async fn answer(mut cmd: Command, limit: Duration) -> Result<Option<Output>> {
    let (child, mut family) = start(&mut cmd).context("could not start yt-dlp")?;
    match tokio::time::timeout(limit, child.wait_with_output()).await {
        Ok(out) => {
            family.ended();
            Ok(Some(out?))
        }
        Err(_) => Ok(None),
    }
}

pub fn end_helpers() {
    for first in std::mem::take(&mut *RUNNING.lock()) {
        #[cfg(windows)]
        let _ = end_all(first).as_std_mut().spawn();
        #[cfg(unix)]
        signal(first, libc::SIGTERM);
    }
}

impl Family {
    fn leave(&mut self) -> Option<u32> {
        let first = self.first.take()?;
        RUNNING.lock().remove(&first);
        Some(first)
    }

    pub(super) fn ended(&mut self) {
        self.leave();
    }

    pub(super) fn end_rest(&mut self) {
        let Some(first) = self.leave() else {
            return;
        };
        #[cfg(unix)]
        signal(first, libc::SIGTERM);
        #[cfg(windows)]
        let _ = end_all(first).as_std_mut().spawn();
    }

    pub(super) async fn stop(&mut self, child: &mut tokio::process::Child) {
        if let Some(first) = self.leave() {
            #[cfg(windows)]
            let _ = end_all(first).status().await;
            #[cfg(unix)]
            {
                signal(first, libc::SIGTERM);
                let _ = tokio::time::timeout(LAST_WORDS, child.wait()).await;
                signal(first, libc::SIGKILL);
            }
        }
        let _ = child.kill().await;
    }
}

impl Drop for Family {
    fn drop(&mut self) {
        let Some(first) = self.leave() else {
            return;
        };
        #[cfg(windows)]
        let _ = end_all(first).as_std_mut().spawn();
        #[cfg(unix)]
        {
            signal(first, libc::SIGTERM);
            std::thread::spawn(move || {
                std::thread::sleep(LAST_WORDS);
                signal(first, libc::SIGKILL);
            });
        }
    }
}

#[cfg(windows)]
fn end_all(first: u32) -> Command {
    let mut cmd = Command::new(crate::util::system_tool("taskkill.exe"));
    cmd.args(["/T", "/F", "/PID", &first.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut cmd);
    cmd
}

#[cfg(unix)]
fn signal(first: u32, what: libc::c_int) {
    if let Some(group) = libc::pid_t::try_from(first).ok().filter(|g| *g > 1) {
        unsafe { libc::killpg(group, what) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talker(script_unix: &str, script_windows: &str) -> Command {
        #[cfg(windows)]
        let (program, flag, script, _) = (
            crate::util::system_tool("cmd.exe"),
            "/C",
            script_windows,
            script_unix,
        );
        #[cfg(not(windows))]
        let (program, flag, script, _) = ("sh", "-c", script_unix, script_windows);
        let mut cmd = Command::new(program);
        cmd.args([flag, script]);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    #[tokio::test]
    async fn an_answer_in_time_is_kept() {
        let out = answer(talker("echo ready", "echo ready"), Duration::from_secs(20))
            .await
            .unwrap()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "ready");
    }

    #[tokio::test]
    async fn a_program_that_is_missing_is_an_error() {
        let cmd = Command::new("multron-no-such-program");
        assert!(answer(cmd, Duration::from_secs(5)).await.is_err());
    }

    #[cfg(unix)]
    fn gone(file: &Path) -> bool {
        (0..80).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            !file.exists()
        })
    }

    #[cfg(unix)]
    fn tidy(name: &str) -> (PathBuf, Command) {
        let file = std::env::temp_dir().join(format!("multron-{name}-{}", uuid::Uuid::new_v4()));
        let script = format!(
            "trap 'sleep 0.4; rm -f {0}; exit 0' TERM; touch {0}; sleep 30 & wait",
            file.display()
        );
        (file, talker(&script, ""))
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_that_takes_too_long_may_tidy_up() {
        let (file, cmd) = tidy("late");
        assert!(answer(cmd, Duration::from_millis(600))
            .await
            .unwrap()
            .is_none());
        assert!(file.exists());
        assert!(gone(&file));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_stopped_program_may_tidy_up() {
        let (file, mut cmd) = tidy("stop");
        let (mut child, mut family) = start(&mut cmd).unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(file.exists());
        family.stop(&mut child).await;
        assert!(!file.exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_that_does_not_listen_is_ended_with_its_children() {
        let mut cmd = talker("trap '' TERM; sleep 41.7 & echo $!; sleep 41.8", "");
        let (mut child, mut family) = start(&mut cmd).unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let kid: libc::pid_t = lines.next_line().await.unwrap().unwrap().parse().unwrap();
        let began = std::time::Instant::now();
        family.stop(&mut child).await;
        assert!(began.elapsed() < Duration::from_secs(8));
        let ended = (0..60).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            let missing = unsafe { libc::kill(kid, 0) } != 0;
            missing
                || std::fs::read_to_string(format!("/proc/{kid}/stat"))
                    .is_ok_and(|s| s.contains(") Z "))
        });
        assert!(ended);
    }
}
