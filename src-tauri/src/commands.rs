use elsewhere_engine::{Invitation, Node, Preview, Settings, Snapshot};
use serde::Deserialize;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::State;
type Reply<T> = Result<T, String>;

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Settings {
        settings: Settings,
    },
    Create {
        name: String,
        path: String,
        peers: Vec<String>,
    },
    Join {
        id: String,
        path: String,
    },
    SetMembers {
        id: String,
        peers: Vec<String>,
    },
    Dismiss {
        id: String,
    },
    Pause {
        id: String,
        paused: bool,
    },
    Rescan {
        id: String,
    },
    ApproveDeletions {
        id: String,
        token: String,
    },
    Rules {
        id: String,
        text: String,
        original: String,
    },
    ResolveRules {
        id: String,
        accept: bool,
    },
    Folder {
        id: String,
        recovery: bool,
    },
    CopyPath {
        id: String,
    },
    Watch {
        id: String,
        peer: Option<String>,
    },
    Leave {
        id: String,
    },
    Unlink {
        id: String,
    },
    Approve {
        id: String,
        accept: bool,
    },
    CancelInvite,
    CancelLink {
        check: String,
    },
    ClearActivity,
}

fn execute(app: &tauri::AppHandle, node: &Node, action: Action) -> anyhow::Result<Option<String>> {
    match action {
        Action::Settings { settings } => {
            let old = node.settings();
            let enable_updates = !old.auto_update && settings.auto_update;
            let previous = old.start_at_login;
            let changed = settings.start_at_login != previous;
            if changed {
                crate::startup::apply(app, settings.start_at_login)?;
            }
            if let Err(error) = node.set_settings(settings) {
                if changed {
                    crate::startup::apply(app, previous)?;
                }
                return Err(error);
            }
            if enable_updates {
                crate::updates::request(app);
            }
        }
        Action::Create { name, path, peers } => {
            return node.create(&name, path, &peers).map(Some);
        }
        Action::Join { id, path } => {
            return node.join(&id, path).map(Some);
        }
        Action::SetMembers { id, peers } => node.set_members(&id, &peers)?,
        Action::Dismiss { id } => node.dismiss(&id)?,
        Action::Pause { id, paused } => node.pause(&id, paused)?,
        Action::Rescan { id } => node.rescan(&id)?,
        Action::ApproveDeletions { id, token } => node.approve_deletions(&id, &token)?,
        Action::Rules { id, text, original } => {
            node.save_rules_if_unchanged(&id, &text, &original)?
        }
        Action::ResolveRules { id, accept } => node.resolve_rules(&id, accept)?,
        Action::Folder { id, recovery } => {
            open::that(node.folder_path(&id, recovery)?)?;
        }
        Action::CopyPath { id } => {
            let workspace = node
                .snapshot()?
                .workspaces
                .into_iter()
                .find(|w| w.id == id)
                .ok_or_else(|| anyhow::anyhow!("Workspace no longer exists."))?;
            arboard::Clipboard::new()?.set_text(workspace.path)?;
        }
        Action::Watch { id, peer } => node.watch_destination(&id, peer)?,
        Action::Leave { id } => node.leave(&id)?,
        Action::Unlink { id } => node.unlink(&id)?,
        Action::Approve { id, accept } => node.approve(&id, accept)?,
        Action::CancelInvite => node.cancel_invitation(),
        Action::CancelLink { check } => node.cancel_link(&check),
        Action::ClearActivity => node.clear_activity()?,
    }
    Ok(None)
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Reply<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn action(
    app: tauri::AppHandle,
    node: State<'_, Node>,
    action: Action,
) -> Reply<Option<String>> {
    let node = node.inner().clone();
    blocking(move || execute(&app, &node, action)).await
}
#[tauri::command]
pub async fn snapshot(node: State<'_, Node>) -> Reply<Snapshot> {
    let node = node.inner().clone();
    blocking(move || node.snapshot()).await
}
#[tauri::command]
pub async fn invitation(node: State<'_, Node>) -> Reply<Invitation> {
    node.invitation().map_err(|e| format!("{e:#}"))
}
#[tauri::command]
pub async fn link(node: State<'_, Node>, code: String) -> Reply<()> {
    node.link(&code).await.map_err(|e| format!("{e:#}"))
}
#[tauri::command]
pub async fn server_folder(
    node: State<'_, Node>,
    peer: String,
    id: String,
    create: Option<String>,
) -> Reply<elsewhere_engine::ServerFolder> {
    node.server_folder(&peer, &id, create)
        .await
        .map_err(|e| format!("{e:#}"))
}
#[tauri::command]
pub async fn pick_folder() -> Reply<Option<String>> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Choose a local workspace folder")
        .pick_folder()
        .await;
    Ok(picked.map(|p| p.path().to_string_lossy().to_string()))
}
// The desktop has one workspace dialog. A late stop from an older scan must
// never cancel the next one. Zero is idle, including when the channel ID is 0.
#[derive(Default)]
pub struct PreviewScan(Arc<AtomicU64>);

impl PreviewScan {
    fn stop(&self, id: u32) {
        let _ = self
            .0
            .compare_exchange(u64::from(id) + 1, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn stop_preview(scan: State<'_, PreviewScan>, id: u32) {
    scan.stop(id);
}

#[tauri::command]
pub async fn preview_folder(
    node: State<'_, Node>,
    scan: State<'_, PreviewScan>,
    path: String,
    progress: tauri::ipc::Channel<u64>,
) -> Reply<Preview> {
    let node = node.inner().clone();
    let active = scan.0.clone();
    let id = progress.id();
    let token = u64::from(id) + 1;
    active.store(token, Ordering::Relaxed);
    let result = blocking(move || {
        let mut sent = Instant::now();
        node.preview_with_progress(path, |checked| {
            anyhow::ensure!(
                active.load(Ordering::Relaxed) == token,
                "Folder check stopped."
            );
            if sent.elapsed() >= Duration::from_millis(250) {
                progress.send(checked)?;
                sent = Instant::now();
            }
            Ok(())
        })
    })
    .await;
    scan.stop(id);
    result
}
#[tauri::command]
pub async fn test_rules(
    node: State<'_, Node>,
    id: String,
    text: String,
    path: String,
) -> Reply<elsewhere_engine::RuleMatch> {
    let node = node.inner().clone();
    blocking(move || node.test_workspace_rules(&id, &text, &path)).await
}
#[tauri::command]
pub fn copy_code(code: String) -> Reply<()> {
    let command = matches!(code.as_str(), "elsewhere link" | "elsewhere status")
        || code.strip_prefix("elsewhere approve ").is_some_and(|v| {
            v.len() == 9
                && v.bytes().enumerate().all(|(i, b)| {
                    if i == 4 {
                        b == b' '
                    } else {
                        b.is_ascii_hexdigit()
                    }
                })
        });
    if !command && (!code.starts_with("elsewhere1.") || code.len() > 8192) {
        return Err("Invalid invitation.".into());
    }
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(code))
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn restart(app: tauri::AppHandle) {
    app.request_restart();
}
