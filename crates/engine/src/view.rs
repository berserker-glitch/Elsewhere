use crate::{
    Node, disk,
    link::LinkRequest,
    local::{DeleteReview, Local, Transfer},
    model::*,
    network::Seen,
    protocol::Summary,
};
use anyhow::Result;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub os: String,
    pub paired: bool,
    pub online: bool,
    pub last_seen: u64,
}

impl DeviceView {
    fn build(d: &Device, paired: bool, seen: Option<&Seen>) -> Self {
        Self {
            id: d.id.clone(),
            name: d.name.clone(),
            os: d.os.clone(),
            paired,
            online: seen.is_some_and(|s| s.online),
            last_seen: seen.map(|s| s.at).unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    pub id: String,
    pub folder: Option<String>,
    pub name: String,
    pub os: String,
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    pub id: String,
    pub owner: String,
    pub name: String,
    pub members: Vec<DeviceView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesView {
    pub peer: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceView {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub path: String,
    pub state: String,
    pub paused: bool,
    pub revoked: bool,
    pub scanning: bool,
    pub scan_checked: u64,
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub members: Vec<MemberView>,
    pub transfers: Vec<Transfer>,
    pub skipped_sample: Vec<disk::SkippedEntry>,
    pub problem: Option<String>,
    pub warning: Option<String>,
    pub rules: String,
    pub review: Option<RulesView>,
    pub deletions: Option<DeleteReview>,
    pub notify_peer: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub device: DeviceView,
    pub settings: Settings,
    pub relays_active: bool,
    pub devices: Vec<DeviceView>,
    pub workspaces: Vec<WorkspaceView>,
    pub invitations: Vec<OfferView>,
    pub incoming: Option<LinkRequest>,
    pub outgoing: Option<LinkRequest>,
    pub activity: Vec<Activity>,
}

fn caught_up(cursor: [i64; 2], seq: [i64; 2]) -> bool {
    cursor[0] >= seq[0] && cursor[1] >= seq[1]
}

impl Node {
    pub(crate) fn check_destination(
        &self,
        local: &Local,
        peer: &str,
        other: &Summary,
    ) -> Result<()> {
        let mut status = local.state.lock();
        if status.notify_peer.as_deref() != Some(peer)
            || !status.ready
            || status.review.is_some()
            || !other.ready
            || status.rules != other.rules
            || !status.errors.is_empty()
            || !caught_up(other.ack, self.0.db.totals(&local.id)?.seq)
            || !caught_up(self.0.db.cursor(&local.id, peer)?, other.seq)
        {
            return Ok(());
        }
        status.notify_peer = None;
        drop(status);
        let catalog = self.0.catalog.read();
        if let Some(ws) = catalog.workspaces.get(&local.id)
            && let Some(d) = ws.offer.members.get(peer)
        {
            let msg = format!("{} is ready on {}.", ws.offer.name, d.name);
            local.log("ready", &msg);
            local.signals.alert("Workspace ready", &msg);
        }
        Ok(())
    }

    fn workspace_view(
        &self,
        local: &Local,
        w: &Workspace,
        seen: &BTreeMap<String, Seen>,
        catalog: &Catalog,
    ) -> Result<WorkspaceView> {
        let state = local.state.lock();
        let total = local.db.totals(&local.id)?;
        let mut members = Vec::new();
        for (id, device) in &w.offer.members {
            if id == self.id() {
                continue;
            }
            let d = catalog.peers.get(id).unwrap_or(device);
            let status = if w.revoked {
                "removed"
            } else if w.paused {
                "paused"
            } else if let Some(contact) = seen.get(id).filter(|s| s.online) {
                if let Some(other) = contact.active.get(&local.id) {
                    if other.paused {
                        "paused"
                    } else if !other.ready || !state.ready {
                        "checking"
                    } else if state.rules == other.rules
                        && caught_up(other.ack, total.seq)
                        && caught_up(local.db.cursor(&local.id, id)?, other.seq)
                    {
                        "synced"
                    } else {
                        "syncing"
                    }
                } else {
                    "invited"
                }
            } else {
                "offline"
            };
            members.push(MemberView {
                id: id.clone(),
                folder: w.remote_folders.get(id).cloned(),
                name: d.name.clone(),
                os: d.os.clone(),
                state: status.into(),
            });
        }
        let problem = state
            .fault
            .clone()
            .or_else(|| state.errors.values().next().cloned());
        let label = if w.revoked {
            "removed"
        } else if w.paused {
            "paused"
        } else if state.deletions.is_some() || state.review.is_some() {
            "review"
        } else if problem.is_some() {
            "attention"
        } else if state.scanning || !state.ready {
            "indexing"
        } else if members.is_empty() {
            "local"
        } else if state.jobs > 0
            || !state.transfers.is_empty()
            || members.iter().any(|m| m.state == "syncing")
        {
            "syncing"
        } else if members.iter().all(|m| m.state == "synced") {
            "synced"
        } else if members.iter().any(|m| m.state == "invited") {
            "invited"
        } else if members.iter().any(|m| m.state == "checking") {
            "checking"
        } else {
            "waiting"
        };
        Ok(WorkspaceView {
            id: local.id.clone(),
            name: w.offer.name.clone(),
            owner: w.offer.owner.clone(),
            path: disk::display_path(&local.root),
            state: label.into(),
            paused: w.paused,
            revoked: w.revoked,
            scanning: state.scanning,
            scan_checked: if state.scanning {
                state.scan_checked
            } else {
                0
            },
            files: total.count,
            bytes: total.bytes,
            skipped: state.skipped.count,
            skipped_sample: state.skipped.sample.clone(),
            members,
            transfers: state.transfers.values().cloned().collect(),
            problem,
            warning: state.warning.clone(),
            rules: state.rules.text.clone(),
            notify_peer: state.notify_peer.clone(),
            review: state.review.as_ref().map(|r| RulesView {
                peer: r.peer.clone(),
                text: r.remote.text.clone(),
            }),
            deletions: state.deletions.clone(),
        })
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let mut me = DeviceView::build(&self.profile(), true, None);
        me.online = true;
        let catalog = self.0.catalog.read().clone();
        let seen = self.0.seen.lock().clone();
        let contacts = catalog.contacts(self.id());
        let mut devices = contacts
            .values()
            .map(|d| DeviceView::build(d, catalog.peers.contains_key(&d.id), seen.get(&d.id)))
            .collect::<Vec<_>>();
        devices.sort_by_key(|d| d.name.to_lowercase());
        let mut workspaces = Vec::new();
        for (id, w) in &catalog.workspaces {
            if let Ok(local) = self.local(id) {
                workspaces.push(self.workspace_view(&local, w, &seen, &catalog)?);
            }
        }
        workspaces.sort_by_key(|w| w.name.to_lowercase());
        let invitations = catalog
            .offers
            .values()
            .map(|o| OfferView {
                id: o.id.clone(),
                owner: o.owner.clone(),
                name: o.name.clone(),
                members: o
                    .members
                    .values()
                    .filter(|d| d.id != self.id())
                    .map(|d| {
                        DeviceView::build(d, catalog.peers.contains_key(&d.id), seen.get(&d.id))
                    })
                    .collect(),
            })
            .collect();
        let links = self.0.links.lock();
        Ok(Snapshot {
            device: me,
            settings: catalog.settings,
            relays_active: self.0.relays,
            devices,
            workspaces,
            invitations,
            incoming: links.incoming.as_ref().map(|i| i.0.clone()),
            outgoing: links.outgoing.as_ref().map(|(r, _)| r.clone()),
            activity: self.0.db.activity()?,
        })
    }
}
