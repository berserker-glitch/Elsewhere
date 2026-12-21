use crate::{
    db::Db,
    disk::{self, Root},
    model::*,
};
use anyhow::{Result, ensure};
use parking_lot::Mutex;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::{Notify, broadcast, watch};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize)]
pub struct Alert {
    pub title: String,
    pub body: String,
}

#[derive(Clone)]
pub(crate) struct Signals {
    pub ui: watch::Sender<u64>,
    pub network: watch::Sender<u64>,
    pub alerts: broadcast::Sender<Alert>,
}

impl Signals {
    pub fn new() -> Self {
        Self {
            ui: watch::channel(0).0,
            network: watch::channel(0).0,
            alerts: broadcast::channel(32).0,
        }
    }

    pub fn ui(&self) {
        self.ui.send_modify(|n| *n = n.wrapping_add(1));
    }
    pub fn changed(&self) {
        self.network.send_modify(|n| *n = n.wrapping_add(1));
        self.ui();
    }
    pub fn alert(&self, title: &str, body: &str) {
        let _ = self.alerts.send(Alert {
            title: title.into(),
            body: body.into(),
        });
    }
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeleteReview {
    pub count: usize,
    pub sample: Vec<String>,
    pub token: String,
}

#[derive(Debug, Clone)]
pub(crate) struct RuleReview {
    pub peer: String,
    pub local: Rules,
    pub remote: Rules,
}

#[derive(Default, Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub peer: String,
    pub path: String,
    pub done: u64,
    pub total: u64,
    pub sending: bool,
    pub bytes_per_second: u64,
}

#[derive(Default)]
pub(crate) struct Status {
    pub ready: bool,
    pub scanning: bool,
    pub scan_checked: u64,
    pub fault: Option<String>,
    pub warning: Option<String>,
    pub skipped: disk::Skipped,
    pub deletions: Option<DeleteReview>,
    pub approved: Option<String>,
    pub review: Option<RuleReview>,
    pub rules: Rules,
    pub matcher: Option<Arc<disk::Filters>>,
    pub transfers: BTreeMap<String, Transfer>,
    pub errors: BTreeMap<String, String>,
    pub jobs: usize,
    pub notify_peer: Option<String>,
}

/// A small critical section protects index and file commits from the watcher.
/// Stream transfers never hold it while waiting for a remote machine.
pub(crate) struct Local {
    pub id: String,
    pub me: String,
    pub root: PathBuf,
    pub marker: String,
    pub db: Arc<Db>,
    pub signals: Signals,
    pub cancelled: CancellationToken,
    pub reset: Notify,
    pub paused: AtomicBool,
    pub gate: Mutex<()>,
    pub state: Mutex<Status>,
}

impl Local {
    pub fn new(
        workspace: &Workspace,
        me: &str,
        db: Arc<Db>,
        signals: Signals,
        cancelled: CancellationToken,
    ) -> Arc<Self> {
        Arc::new(Self {
            id: workspace.offer.id.clone(),
            me: me.to_owned(),
            root: workspace.root.clone(),
            marker: workspace.marker.clone(),
            db,
            signals,
            cancelled,
            reset: Notify::new(),
            paused: AtomicBool::new(workspace.paused || workspace.revoked),
            gate: Mutex::new(()),
            state: Mutex::new(Status::default()),
        })
    }

    pub fn log(&self, kind: &str, text: &str) {
        let _ = self.db.log(Some(&self.id), kind, text);
        self.signals.ui();
    }
    pub fn request_scan(&self) {
        self.reset.notify_one();
    }
    pub fn pause(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
        let _guard = self.gate.lock();
        self.state.lock().ready = false;
        self.request_scan();
        self.signals.changed();
    }
    pub fn available(&self) -> bool {
        !self.cancelled.is_cancelled() && !self.paused.load(Ordering::Acquire)
    }
    pub fn ready(&self) -> bool {
        self.available() && self.state.lock().ready
    }
    pub fn root(&self) -> Result<Root> {
        ensure!(self.available(), "This workspace is paused.");
        Root::checked(&self.root, &self.marker)
    }
    pub fn checked(&self, fingerprint: &str) -> Result<Root> {
        let root = self.root()?;
        let state = self.state.lock();
        ensure!(
            state.ready && state.review.is_none() && state.rules.fingerprint() == fingerprint,
            "Workspace rules changed. Retrying."
        );
        if root.read_rules()? != state.rules.text {
            drop(state);
            self.request_scan();
            anyhow::bail!("Local .ignore changed. Retrying.");
        }
        Ok(root)
    }
    pub fn check_included(&self, path: &str, directory: bool) -> Result<()> {
        disk::validate_path(path)?;
        ensure!(!self.excluded(path, directory)?, "This path is excluded.");
        Ok(())
    }

    pub fn excluded(&self, path: &str, directory: bool) -> Result<bool> {
        let state = self.state.lock();
        let rules = state
            .matcher
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Workspace rules are not ready."))?;
        Ok(path == ".ignore" || rules.excluded(path, directory))
    }
    pub fn fail(&self, error: String) {
        let mut state = self.state.lock();
        let different = state.fault.as_ref() != Some(&error);
        state.ready = false;
        state.fault = Some(error.clone());
        state.scanning = false;
        drop(state);
        if different {
            self.log("error", &error);
            self.signals.alert(
                "Workspace needs attention",
                "Open Elsewhere to review the problem.",
            );
            self.signals.changed();
        }
    }
    pub fn approve_deletions(&self, token: &str) -> Result<()> {
        let mut s = self.state.lock();
        ensure!(
            s.deletions.as_ref().is_some_and(|r| r.token == token),
            "The deletion list changed. Review it again."
        );
        s.approved = Some(token.to_owned());
        drop(s);
        self.request_scan();
        Ok(())
    }
}
