use tauri::AppHandle;

pub const QUIETLY: &str = "--minimized";

pub fn quietly(args: &[String]) -> bool {
    !args.is_empty() && args.iter().all(|a| a == QUIETLY)
}

pub fn is_on(app: &AppHandle) -> Option<bool> {
    if crate::msix::packaged() {
        return crate::msix::autostart_enabled();
    }
    #[cfg(windows)]
    let on = entries::Entries::of(app).map(|e| e.on());
    #[cfg(not(windows))]
    let on = {
        use tauri_plugin_autostart::ManagerExt;
        app.autolaunch().is_enabled()
    };
    on.map_err(|e| tracing::warn!("could not read whether the app starts with the system: {e}"))
        .ok()
}

pub fn turn(app: &AppHandle, on: bool) {
    if crate::msix::packaged() {
        crate::msix::set_autostart(on);
        return;
    }
    #[cfg(windows)]
    let done = entries::Entries::of(app).and_then(|e| if on { e.turn_on() } else { e.turn_off() });
    #[cfg(not(windows))]
    let done = {
        use tauri_plugin_autostart::ManagerExt;
        let auto = app.autolaunch();
        if on {
            auto.enable()
        } else {
            auto.disable()
        }
    };
    if let Err(e) = done {
        tracing::warn!("could not change whether the app starts with the system: {e}");
    }
}

pub fn repair(app: &AppHandle) {
    #[cfg(windows)]
    if !crate::msix::packaged() {
        if let Err(e) = entries::Entries::of(app).and_then(|e| e.repair()) {
            tracing::warn!("could not repair the start with Windows: {e}");
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

#[cfg(windows)]
mod entries {
    use anyhow::Result;
    use windows_registry::{Key, Type, CURRENT_USER, LOCAL_MACHINE};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const ALLOWED: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    pub struct Entries<'a> {
        user: &'a Key,
        machine: &'a Key,
        name: String,
        exe: String,
        #[cfg(test)]
        locked: bool,
    }

    impl Entries<'static> {
        pub fn of(app: &tauri::AppHandle) -> Result<Self> {
            let exe = crate::util::own_exe()?;
            let exe = exe.to_string_lossy();
            Ok(Self {
                user: CURRENT_USER,
                machine: LOCAL_MACHINE,
                name: app.package_info().name.clone(),
                exe: exe.strip_prefix(r"\\?\").unwrap_or(&exe).to_string(),
                #[cfg(test)]
                locked: false,
            })
        }
    }

    impl Entries<'_> {
        fn command(&self) -> String {
            format!("\"{}\" {}", self.exe, super::QUIETLY)
        }

        fn value(&self, root: &Key) -> Option<String> {
            root.open(RUN).ok()?.get_string(&self.name).ok()
        }

        fn starts(&self, root: &Key) -> bool {
            let turned_off = root
                .open(APPROVED)
                .and_then(|k| k.get_value(&self.name))
                .is_ok_and(|v| v.first().is_some_and(|b| b & 1 == 1));
            self.value(root).is_some() && !turned_off
        }

        fn remove(&self, root: &Key) -> Result<()> {
            if self.value(root).is_some() {
                #[cfg(test)]
                anyhow::ensure!(!self.locked || !std::ptr::eq(root, self.machine), "locked");
                root.options().write().open(RUN)?.remove_value(&self.name)?;
            }
            Ok(())
        }

        fn write(&self) -> Result<()> {
            Ok(self
                .user
                .create(RUN)?
                .set_string(&self.name, self.command())?)
        }

        pub fn on(&self) -> bool {
            self.starts(self.user) || self.starts(self.machine)
        }

        pub fn turn_on(&self) -> Result<()> {
            self.write()?;
            self.user
                .create(APPROVED)?
                .set_bytes(&self.name, Type::Bytes, &ALLOWED)?;
            if let Err(e) = self.remove(self.machine) {
                tracing::info!("the second start entry stays, it needs an administrator: {e}");
            }
            Ok(())
        }

        pub fn turn_off(&self) -> Result<()> {
            self.remove(self.user)?;
            self.remove(self.machine)
        }

        pub fn repair(&self) -> Result<()> {
            let unquoted = format!("{} {}", self.exe, super::QUIETLY);
            let ours = |v: &String| v.eq_ignore_ascii_case(&unquoted);
            if self.value(self.user).as_ref().is_some_and(ours) {
                self.write()?;
            }
            if self.value(self.machine).is_none() {
                return Ok(());
            }
            let (here, there) = (self.value(self.user).is_some(), self.starts(self.machine));
            if self.remove(self.machine).is_ok() && there && !here {
                self.turn_on()?;
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::Registry::{RegLoadAppKeyW, KEY_ALL_ACCESS};

        const NAME: &str = "Multron Download Manager";
        const EXE: &str = r"C:\Program Files\Multron Download Manager\multron-download-manager.exe";
        const TURNED_OFF: [u8; 12] = [3, 0, 0, 0, 9, 9, 9, 9, 9, 9, 9, 9];

        fn hive(file: &std::path::Path) -> Key {
            let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
            let mut key = std::ptr::null_mut();
            let code = unsafe { RegLoadAppKeyW(wide.as_ptr(), &mut key, KEY_ALL_ACCESS, 0, 0) };
            assert_eq!(code, 0, "the test registry did not open");
            unsafe { Key::from_raw(key) }
        }

        fn with(test: impl FnOnce(Entries)) {
            let dir = std::env::temp_dir().join(format!("mdm-start-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            {
                let user = hive(&dir.join("user"));
                let machine = hive(&dir.join("machine"));
                test(entries(&user, &machine));
            }
            std::fs::remove_dir_all(&dir).ok();
        }

        fn entries<'a>(user: &'a Key, machine: &'a Key) -> Entries<'a> {
            Entries {
                user,
                machine,
                name: NAME.into(),
                exe: EXE.into(),
                locked: false,
            }
        }

        fn put(root: &Key, value: &str) {
            root.create(RUN).unwrap().set_string(NAME, value).unwrap();
        }

        #[test]
        fn it_is_written_once_and_with_quotes() {
            with(|e| {
                assert!(!e.on());
                e.turn_on().unwrap();
                assert!(e.on());
                let quoted = format!("\"{EXE}\" --minimized");
                assert_eq!(e.value(e.user), Some(quoted));
                assert_eq!(e.value(e.machine), None);
                e.turn_off().unwrap();
                e.turn_off().unwrap();
                assert!(!e.on());
            });
        }

        #[test]
        fn a_second_entry_for_all_users_goes_away() {
            with(|e| {
                put(e.machine, &format!("{EXE} --minimized"));
                e.repair().unwrap();
                assert_eq!(e.value(e.machine), None);
                assert_eq!(e.value(e.user), Some(e.command()));
                put(e.machine, &format!("{EXE} --minimized"));
                e.turn_off().unwrap();
                assert!(!e.on());
            });
        }

        #[test]
        fn an_entry_without_quotes_gets_them() {
            with(|e| {
                put(e.user, &format!("{EXE} --minimized"));
                e.repair().unwrap();
                assert_eq!(e.value(e.user), Some(e.command()));
                put(e.user, "\"D:\\other\\app.exe\"");
                e.repair().unwrap();
                assert_eq!(e.value(e.user), Some("\"D:\\other\\app.exe\"".into()));
            });
        }

        #[test]
        fn turned_off_in_the_task_manager_stays_off() {
            with(|e| {
                e.turn_on().unwrap();
                let off = |root: &Key| {
                    let key = root.create(APPROVED).unwrap();
                    key.set_bytes(NAME, Type::Bytes, &TURNED_OFF).unwrap();
                };
                off(e.user);
                assert!(!e.on());
                e.repair().unwrap();
                assert!(!e.on());
                e.turn_on().unwrap();
                assert!(e.on());
                e.turn_off().unwrap();
                put(e.machine, &e.command());
                off(e.machine);
                e.repair().unwrap();
                assert!(!e.on());
                assert_eq!(e.value(e.user), None);
            });
        }

        #[test]
        fn an_entry_that_needs_an_administrator_does_no_harm() {
            with(|e| {
                put(e.machine, &format!("{EXE} --minimized"));
                let e = Entries { locked: true, ..e };
                e.repair().unwrap();
                assert!(e.on());
                assert_eq!(e.value(e.user), None);
                e.turn_on().unwrap();
                assert!(e.value(e.user).is_some());
                assert!(e.turn_off().is_err());
                assert_eq!(e.value(e.user), None);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_start_with_the_system_is_quiet() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(quietly(&s(&["--minimized"])));
        assert!(!quietly(&s(&[])));
        assert!(!quietly(&s(&["--minimized", "magnet:?xt=urn:btih:abc"])));
        assert!(!quietly(&s(&["https://example.com/a.zip"])));
    }
}
