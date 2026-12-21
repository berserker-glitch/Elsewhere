use anyhow::{Result, ensure};
use elsewhere_engine::Node;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::UpdaterExt;
use tokio::time::sleep;

const INTERVAL: Duration = Duration::from_secs(4 * 3600);
const RETRY: Duration = Duration::from_secs(15 * 60);
const POLL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Updates {
    editing: AtomicBool,
    status: Mutex<String>,
}

#[tauri::command]
pub fn update_guard(state: State<'_, Updates>, busy: bool) {
    state.editing.store(busy, Ordering::Release);
}

#[tauri::command]
pub fn update_status(state: State<'_, Updates>) -> String {
    state.status.lock().unwrap().clone()
}

fn report(app: &AppHandle, message: &str) {
    *app.state::<Updates>().status.lock().unwrap() = message.to_owned();
    let _ = app.emit("update-status", message);
}

fn enabled_build(app: &AppHandle) -> bool {
    if cfg!(debug_assertions)
        || std::env::var_os("ELSEWHERE_PROFILE").is_some()
        || std::env::var_os("ELSEWHERE_LOOPBACK").is_some()
    {
        return false;
    }
    #[cfg(target_os = "linux")]
    return app.env().appimage.is_some();
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        true
    }
}

// The installer and the Unix restart path can both relaunch with the original
// command line. Only the expected version may consume this one-shot tray hint.
fn marker(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_local_data_dir()?.join("update-relaunch"))
}

pub fn resume_in_background(app: &AppHandle) -> bool {
    if !enabled_build(app) {
        return false;
    }
    let Ok(path) = marker(app) else { return false };
    let Ok(version) = fs::read_to_string(&path) else {
        return false;
    };
    let recent = path
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|d| d < Duration::from_secs(600));
    let _ = fs::remove_file(path);
    recent && version == app.package_info().version.to_string()
}

fn ready(app: &AppHandle, node: &Node) -> bool {
    app.get_webview_window("main").is_some_and(|w| {
        (!w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false))
            && !app.state::<Updates>().editing.load(Ordering::Acquire)
            && node.idle_for_update()
    })
}

fn expected_url(version: &str, url: &str) -> bool {
    let file = if cfg!(windows) {
        "x64-setup.exe"
    } else if cfg!(target_os = "macos") {
        "universal.app.tar.gz"
    } else {
        "amd64.AppImage"
    };
    url == format!(
        "https://github.com/berserker-glitch/Elsewhere/releases/download/v{version}/Elsewhere_{version}_{file}"
    )
}

async fn check(app: &AppHandle, node: &Node) -> Result<()> {
    report(app, "Checking for updates…");
    let updater = app
        .updater_builder()
        .version_comparator(|current, release| {
            release.version.pre.is_empty() && release.version > current
        })
        .timeout(Duration::from_secs(30))
        .build()?;
    let Some(mut update) = updater.check().await? else {
        report(app, "Up to date");
        return Ok(());
    };
    ensure!(
        expected_url(&update.version, update.download_url.as_str()),
        "Unexpected release URL"
    );
    if !node.settings().auto_update {
        return Ok(());
    }
    report(app, &format!("Downloading {}…", update.version));
    update.timeout = Some(Duration::from_secs(600));
    let bytes = update.download(|_, _| {}, || {}).await?;
    report(
        app,
        &format!(
            "{} will install when minimized or in the tray and sync is idle",
            update.version
        ),
    );
    // Require two idle observations to avoid restarting between files in a batch.
    let mut idle = false;
    loop {
        if !node.settings().auto_update {
            return Ok(());
        }
        let now = ready(app, node);
        if idle && now {
            break;
        }
        idle = now;
        sleep(POLL).await;
    }

    let path = marker(app)?;
    fs::write(&path, &update.version)?;
    // NSIS launches another process and exits directly, bypassing RunEvent::Exit.
    #[cfg(windows)]
    node.shutdown().await;
    let result = tauri::async_runtime::spawn_blocking(move || update.install(bytes)).await;
    if !matches!(&result, Ok(Ok(()))) {
        let _ = fs::remove_file(path);
        #[cfg(windows)]
        app.request_restart(); // Restore the sync engine if installer launch failed.
        result??;
    }
    #[cfg(not(windows))]
    app.request_restart();
    Ok(())
}

pub fn start(app: AppHandle, node: Node) {
    if !enabled_build(&app) {
        report(&app, "Updates unavailable for this build or test profile");
        return;
    }
    report(&app, "Checks automatically every four hours");
    tauri::async_runtime::spawn(async move {
        sleep(POLL).await;
        loop {
            if !node.settings().auto_update {
                report(&app, "Automatic updates are off");
                let mut changes = node.updates();
                while !node.settings().auto_update {
                    if changes.changed().await.is_err() {
                        return;
                    }
                }
            }
            let delay = match check(&app, &node).await {
                Ok(()) => INTERVAL,
                Err(error) => {
                    eprintln!("Update failed: {error:#}");
                    report(&app, "Update unavailable. Will retry automatically.");
                    RETRY
                }
            };
            sleep(delay).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_urls_are_bound_to_the_version_and_repository() {
        let base = "https://github.com/berserker-glitch/Elsewhere/releases/download/v1.2.3";
        let file = if cfg!(windows) {
            "x64-setup.exe"
        } else if cfg!(target_os = "macos") {
            "universal.app.tar.gz"
        } else {
            "amd64.AppImage"
        };
        let url = format!("{base}/Elsewhere_1.2.3_{file}");
        assert!(expected_url("1.2.3", &url));
        assert!(!expected_url("1.2.4", &url));
        assert!(!expected_url("1.2.3", &url.replace("https:", "http:")));
        assert!(!expected_url(
            "1.2.3",
            &url.replace("berserker-glitch", "other")
        ));
    }
}
