use anyhow::{Context, Result};
use tauri::AppHandle;

pub const ARG: &str = "--autostart";

// A debug build or a disposable sync profile must never replace the user's login entry.
fn manages_login() -> bool {
    !cfg!(debug_assertions)
        && std::env::var_os("ELSEWHERE_PROFILE").is_none()
        && std::env::var_os("ELSEWHERE_LOOPBACK").is_none()
}

pub fn apply(app: &AppHandle, enabled: bool) -> Result<()> {
    if manages_login() {
        platform::set(app, enabled).context("Could not change the login setting")?;
    }
    Ok(())
}

#[tauri::command]
pub fn startup_warning(app: AppHandle) -> Option<String> {
    if !manages_login() {
        return Some("This test profile leaves your computer’s startup settings unchanged.".into());
    }
    match platform::active(&app) {
        Ok(true) => None,
        Ok(false) => Some(
            "Automatic startup is blocked. Check your computer’s startup apps or login items."
                .into(),
        ),
        Err(e) => Some(format!("Could not verify automatic startup. {e}")),
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows_registry::{CURRENT_USER, Key};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const NAME: &str = "Elsewhere";

    fn command() -> Result<String> {
        let path = std::env::current_exe()?;
        Ok(format!(
            "\"{}\" {ARG}",
            path.to_str().context("Invalid executable path")?
        ))
    }

    fn register(key: &Key, value: Option<&str>) -> Result<()> {
        let previous = match key.get_string(NAME) {
            Ok(s) => Some(s),
            Err(e) if e.code().0 == 0x80070002_u32 as i32 => None, // ERROR_FILE_NOT_FOUND
            Err(e) => return Err(e.into()),
        };
        if previous.as_deref() != value {
            match value {
                Some(s) => key.set_string(NAME, s)?,
                None => key.remove_value(NAME)?,
            }
        }
        Ok(())
    }

    pub fn set(_: &AppHandle, enabled: bool) -> Result<()> {
        let value = enabled.then(command).transpose()?;
        register(&CURRENT_USER.create(RUN)?, value.as_deref())
    }

    pub fn active(_: &AppHandle) -> Result<bool> {
        // Respect a separate disable in Windows Startup Apps. Only Windows writes this flag.
        if let Ok(value) = CURRENT_USER.open(APPROVED).and_then(|k| k.get_value(NAME))
            && matches!(value.first(), Some(3 | 7))
        {
            return Ok(false);
        }
        Ok(CURRENT_USER.open(RUN)?.get_string(NAME)? == command()?)
    }

    #[test]
    fn login_entry_tracks_moves_and_can_be_disabled_twice() -> Result<()> {
        let tx = windows_registry::Transaction::new()?;
        let key = CURRENT_USER
            .options()
            .read()
            .write()
            .create()
            .transaction(&tx)
            .open(r"Software\ElsewhereLoginTest")?;
        let path = command()?;
        assert_eq!(
            path,
            format!("\"{}\" --autostart", std::env::current_exe()?.display())
        );
        register(&key, Some(r#""C:\Old Folder\Elsewhere.exe" --autostart"#))?;
        register(&key, Some(&path))?;
        register(&key, Some(&path))?;
        assert_eq!(key.get_string(NAME)?, path);
        register(&key, None)?;
        register(&key, None)?;
        assert!(key.get_string(NAME).is_err());
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    use tauri_plugin_autostart::ManagerExt;

    pub fn set(app: &AppHandle, enabled: bool) -> Result<()> {
        let login = app.autolaunch();
        if enabled {
            login.enable()?;
        } else {
            login.disable()?;
        }
        Ok(())
    }

    pub fn active(app: &AppHandle) -> Result<bool> {
        Ok(app.autolaunch().is_enabled()?)
    }
}
