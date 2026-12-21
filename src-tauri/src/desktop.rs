use elsewhere_engine::{Node, Snapshot};
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager,
    menu::{MenuBuilder, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_notification::NotificationExt;

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = window.emit("updated", ());
        crate::updates::request(app);
    }
}

struct TrayMenu {
    info: MenuItem<tauri::Wry>,
    pause: MenuItem<tauri::Wry>,
    resume: MenuItem<tauri::Wry>,
}

fn tray_label(s: &Snapshot) -> String {
    if s.incoming.is_some() {
        return "Link request waiting".into();
    }
    let count = s.workspaces.len();
    let matching = |states: &[&str]| {
        s.workspaces
            .iter()
            .filter(|w| states.contains(&w.state.as_str()))
            .count()
    };
    let attention = matching(&["review", "attention", "removed"]);
    let active = matching(&["syncing"]);
    let paused = matching(&["paused"]);
    let synced = matching(&["synced"]);
    if attention == 1 {
        "1 workspace needs attention".into()
    } else if attention > 1 {
        format!("{attention} workspaces need attention")
    } else if !s.invitations.is_empty() {
        "Workspace invitation waiting".into()
    } else if count == 0 {
        "No workspaces yet".into()
    } else if active > 0 {
        format!("Syncing {active} of {count}")
    } else if matching(&["indexing", "checking"]) > 0 {
        "Checking for changes".into()
    } else if paused == count {
        "Sync paused".into()
    } else if synced == count {
        "All workspaces up to date".into()
    } else if matching(&["local"]) == count {
        "This computer only".into()
    } else if paused > 0 {
        format!("{synced} of {count} up to date · {paused} paused")
    } else if matching(&["waiting", "invited"]) > 0 {
        "Waiting for other computers".into()
    } else {
        format!("{synced} of {count} up to date")
    }
}

fn tray(app: &tauri::App) -> tauri::Result<TrayMenu> {
    let info = MenuItem::with_id(app, "status", "Elsewhere is running", false, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "Pause all workspaces", false, None::<&str>)?;
    let resume = MenuItem::with_id(app, "resume", "Resume all workspaces", false, None::<&str>)?;
    let menu = MenuBuilder::new(app)
        .item(&info)
        .separator()
        .text("show", "Open Elsewhere")
        .item(&pause)
        .item(&resume)
        .separator()
        .text("quit", "Quit Elsewhere")
        .build()?;
    let mut tray = TrayIconBuilder::with_id("elsewhere")
        .tooltip("Elsewhere")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show(app),
            "quit" => app.exit(0),
            "pause" | "resume" => {
                let pause = event.id.as_ref() == "pause";
                let node = app.state::<Node>().inner().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if let Ok(s) = node.snapshot() {
                        for ws in s.workspaces {
                            if ws.paused != pause && !ws.revoked {
                                let _ = node.pause(&ws.id, pause);
                            }
                        }
                    }
                });
            }
            _ => (),
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(TrayMenu {
        info,
        pause,
        resume,
    })
}

pub fn install(app: &tauri::App, node: Node) {
    #[cfg(windows)]
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_decorations(false);
        let _ = window.set_shadow(true);
    }
    let info = tray(app).ok();
    let from_login = std::env::args_os().any(|arg| arg == crate::startup::ARG);
    let updated = crate::updates::resume_in_background(app.handle());
    if updated && (!node.settings().tray || info.is_none()) {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.minimize();
            let _ = window.show();
        }
    } else if (!from_login && !updated) || !node.settings().tray || info.is_none() {
        show(app.handle());
    }
    if let Some(window) = app.get_webview_window("main") {
        let app = app.handle().clone();
        let has_tray = info.is_some();
        window.on_window_event(move |event| {
            if let tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_) = event
                && let Some(win) = app.get_webview_window("main")
                && let Ok(minimized) = win.is_minimized()
            {
                crate::updates::window_state(&app, minimized);
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && has_tray
                && app.state::<Node>().settings().tray
                && let Some(win) = app.get_webview_window("main")
                && win.hide().is_ok()
            {
                api.prevent_close();
            }
        });
    }
    let mut changes = node.updates();
    let mut alerts = node.alerts();
    let handle = app.handle().clone();
    let state = node.clone();
    tauri::async_runtime::spawn(async move {
        let mut previous = None;
        loop {
            changes.borrow_and_update();
            if let Some(window) = handle.get_webview_window("main")
                && window.is_visible().unwrap_or(false)
            {
                let _ = window.emit("updated", ());
            }
            if let Some(item) = info.as_ref()
                && let Ok(s) = state.snapshot()
            {
                let next = (
                    tray_label(&s),
                    s.workspaces.iter().any(|w| !w.paused && !w.revoked),
                    s.workspaces.iter().any(|w| w.paused && !w.revoked),
                );
                if previous.as_ref() != Some(&next) {
                    let _ = item.info.set_text(&next.0);
                    let _ = item.pause.set_enabled(next.1);
                    let _ = item.resume.set_enabled(next.2);
                    if let Some(icon) = handle.tray_by_id("elsewhere") {
                        let _ = icon.set_tooltip(Some(format!("Elsewhere · {}", next.0)));
                    }
                    previous = Some(next);
                }
            }
            if changes.changed().await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    });
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match alerts.recv().await {
                Ok(alert) if node.settings().notifications => {
                    let _ = handle
                        .notification()
                        .builder()
                        .title(alert.title)
                        .body(alert.body)
                        .show();
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                _ => (),
            }
        }
    });
}
