use super::*;

pub(super) fn shell(command: &str) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new(crate::util::system_tool("cmd.exe"));
        c.raw_arg(format!("/S /C \"{command}\""));
        c.creation_flags(0x0800_0000);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = std::process::Command::new("/bin/sh");
        c.arg("-c").arg(command);
        c
    }
}

pub(super) fn command_values(rec: &DownloadRecord) -> [(&'static str, &'static str, String); 4] {
    let file = match rec.media.as_ref().and_then(|m| m.files.first()) {
        Some(f) => PathBuf::from(f),
        None => rec.path(),
    };
    let clean = |v: &str| -> String {
        v.chars()
            .filter(|c| !c.is_control() && (*c != '"' || cfg!(not(windows))))
            .collect()
    };
    [
        ("{file}", "MULTRON_FILE", clean(&file.to_string_lossy())),
        ("{dir}", "MULTRON_DIR", clean(&rec.dir)),
        ("{name}", "MULTRON_NAME", clean(&rec.name)),
        ("{url}", "MULTRON_URL", clean(&rec.url)),
    ]
}

pub(super) fn command_line(
    command: &str,
    values: &[(&'static str, &'static str, String)],
    windows: bool,
) -> String {
    let mut out = String::with_capacity(command.len() + 64);
    let mut quote: Option<char> = None;
    let mut rest = command;
    while let Some(c) = rest.chars().next() {
        if let Some((mark, var, value)) = values.iter().find(|(m, ..)| rest.starts_with(m)) {
            let used = match (windows, value.is_empty()) {
                (_, true) => String::new(),
                (true, _) => format!("%{var}%"),
                (false, _) => format!("${{{var}}}"),
            };
            match quote {
                Some('\'') => out.push_str(&format!("'\"{used}\"'")),
                Some(_) => out.push_str(&used),
                None => out.push_str(&format!("\"{used}\"")),
            }
            rest = &rest[mark.len()..];
            continue;
        }
        let mut taken = c.len_utf8();
        match quote {
            _ if c == '\\' && !windows && quote != Some('\'') => {
                taken += rest[1..].chars().next().map_or(0, char::len_utf8);
            }
            Some(q) if c == q => quote = None,
            None if c == '"' || (c == '\'' && !windows) => quote = Some(c),
            _ => {}
        }
        out.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    out
}

pub(super) fn command_to_run(command: &str, rec: &DownloadRecord) -> std::process::Command {
    let values = command_values(rec);
    let mut cmd = shell(&command_line(command, &values, cfg!(windows)));
    cmd.envs(values.iter().map(|(_, var, value)| (*var, value)));
    cmd
}

pub(super) fn run_command(command: &str, rec: &DownloadRecord) {
    if command.is_empty() {
        return;
    }
    if let Err(e) = command_to_run(command, rec).spawn() {
        tracing::warn!("the set command could not be started: {e}");
    }
}

impl Manager {
    pub(in crate::manager) fn run_on_complete(&self, rec: &DownloadRecord) {
        let command = self.settings.read().on_complete_command.trim().to_string();
        run_command(&command, rec);
    }

    pub(in crate::manager) fn run_on_add(&self, rec: &DownloadRecord) {
        let command = self.settings.read().on_add_command.trim().to_string();
        run_command(&command, rec);
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;

    fn record(name: &str) -> DownloadRecord {
        let mut rec = crate::manager::blank_record_for_tests("https://a.example/x?a=1&b=2");
        rec.dir = "C:/Files".into();
        rec.name = name.into();
        rec
    }

    fn line(command: &str, windows: bool) -> String {
        command_line(command, &command_values(&record("a.zip")), windows)
    }

    #[test]
    fn scheduled_cloud_scans_run_when_they_are_due() {
        const DAY: i64 = 24 * 3600 * 1000;
        let now = 1_800_000_000_000;
        for never in ["off", "", "hourly"] {
            assert!(!schedule_due(never, None, now), "{never}");
        }
        assert!(schedule_due("weekly", None, now));
        assert!(!schedule_due("daily", Some(now - DAY + 1), now));
        assert!(schedule_due("daily", Some(now - DAY), now));
        assert!(!schedule_due("weekly", Some(now - 6 * DAY), now));
        assert!(schedule_due("weekly", Some(now - 7 * DAY), now));
        assert!(!schedule_due("monthly", Some(now - 29 * DAY), now));
        assert!(schedule_due("monthly", Some(now + DAY), now));
    }

    #[test]
    fn names_never_become_part_of_the_command_text() {
        assert_eq!(
            line("run {name} \"{dir}\" \"--from={url}\"", true),
            "run \"%MULTRON_NAME%\" \"%MULTRON_DIR%\" \"--from=%MULTRON_URL%\""
        );
        assert_eq!(
            line("run {name} \"{dir}\" '{file}' \\\"{url}", false),
            "run \"${MULTRON_NAME}\" \"${MULTRON_DIR}\" ''\"${MULTRON_FILE}\"'' \\\"\"${MULTRON_URL}\""
        );
        assert_eq!(line("plain é 'text'", false), "plain é 'text'");
        assert_eq!(line("ends with \\", false), "ends with \\");
        let none = command_line("x {name}", &command_values(&record("")), true);
        assert_eq!(none, "x \"\"");
    }

    #[test]
    fn hostile_names_do_not_run_anything() {
        let dir = std::env::temp_dir().join(format!("mdm-command-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let names = [
            "film & echo x> hit.txt & rem .mkv",
            "film $(touch hit.txt).mkv",
            "film `touch hit.txt`.mkv",
            "film; touch hit.txt #.mkv",
            "film' ; touch hit.txt ; '.mkv",
            "film\" ; touch hit.txt ; \".mkv",
            "film\" & echo x> hit.txt & \".mkv",
            "a %CMDCMDLINE:~0,1% %CMDCMDLINE:~-1% & echo x> hit.txt & rem .mkv",
            "a | echo x> hit.txt",
            "a\necho x> hit.txt",
        ];
        let commands: &[&str] = if cfg!(windows) {
            &[
                "echo {name}> out.txt",
                "echo \"{name}\"> out.txt",
                "\"C:\\Windows\\System32\\cmd.exe\" /C exit {name}",
                "{name}",
            ]
        } else {
            &[
                "echo {name} > out.txt",
                "echo \"{name}\" > out.txt",
                "echo '{name}' > out.txt",
                "\"/bin/echo\" \"--x={name}\"",
                "{name}",
            ]
        };
        for name in names {
            for command in commands {
                let status = command_to_run(command, &record(name))
                    .current_dir(&dir)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                assert!(status.is_ok());
                assert!(
                    !dir.join("hit.txt").exists(),
                    "{command} with {name} ran a command"
                );
            }
        }
        command_to_run(commands[0], &record("50% & $HOME `x` film.mkv"))
            .current_dir(&dir)
            .status()
            .unwrap();
        let out = std::fs::read_to_string(dir.join("out.txt")).unwrap();
        assert_eq!(out.trim().trim_matches('"'), "50% & $HOME `x` film.mkv");
        std::fs::remove_dir_all(&dir).ok();
    }
}
