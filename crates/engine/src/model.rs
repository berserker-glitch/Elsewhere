use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) const LARGE: u64 = 256 * 1024;
pub(crate) const MAX_RULES: usize = 64 * 1024;
pub(crate) const MAX_PEERS: usize = 32;
pub(crate) const DELETE_LIMIT: usize = 50;

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(crate) fn clean_name(input: &str) -> Result<String> {
    let name = input.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 64,
        "Enter a name between 1 and 64 characters."
    );
    ensure!(
        !name.chars().any(char::is_control),
        "Names cannot contain control characters."
    );
    Ok(name.into())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Device {
    pub id: String,
    pub name: String,
    pub os: String,
    pub addrs: Vec<SocketAddr>,
}

impl Device {
    pub fn validate(&self) -> Result<()> {
        let id: iroh::EndpointId = self.id.parse()?;
        ensure!(id.to_string() == self.id, "Invalid device ID.");
        clean_name(&self.name)?;
        clean_name(&self.os)?;
        ensure!(
            self.addrs.len() <= 16
                && self.addrs.iter().all(|a| {
                    !a.ip().is_multicast() && !a.ip().is_unspecified() && a.port() != 0
                }),
            "Invalid address."
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Offer {
    pub id: String,
    pub owner: String,
    pub name: String,
    pub members: BTreeMap<String, Device>,
    pub revision: u64,
}

impl Offer {
    pub fn same_invitation(&self, other: &Self) -> bool {
        // Only network routes may change without another review.
        self.id == other.id
            && self.owner == other.owner
            && self.name == other.name
            && self.revision == other.revision
            && self.members.len() == other.members.len()
            && self.members.iter().all(|(id, device)| {
                other.members.get(id).is_some_and(|next| {
                    device.id == next.id && device.name == next.name && device.os == next.os
                })
            })
    }

    pub fn check(&self, owner: &str, me: &str) -> Result<()> {
        ensure!(
            uuid::Uuid::parse_str(&self.id)?.to_string() == self.id,
            "Invalid workspace ID."
        );
        ensure!(
            self.owner == owner
                && self.members.contains_key(owner)
                && self.members.contains_key(me),
            "Invalid workspace membership."
        );
        clean_name(&self.name)?;
        ensure!(
            self.members.len() <= MAX_PEERS,
            "Too many workspace members."
        );
        for (id, d) in &self.members {
            ensure!(*id == d.id, "Invalid workspace member.");
            d.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Workspace {
    pub offer: Offer,
    #[serde(default)]
    pub remote_folders: BTreeMap<String, String>,
    pub root: PathBuf,
    pub marker: String,
    pub paused: bool,
    pub revoked: bool,
}

#[derive(Default, Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Power {
    #[default]
    Balanced,
    Saver,
    Fast,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub name: String,
    pub relays: bool,
    #[serde(default = "enabled_by_default")]
    pub start_at_login: bool,
    #[serde(default = "enabled_by_default")]
    pub auto_update: bool,
    pub tray: bool,
    pub notifications: bool,
    pub power: Power,
}

fn enabled_by_default() -> bool {
    true
}

#[test]
fn login_defaults_on_for_existing_profiles_and_remembers_opt_out() {
    let mut settings = serde_json::to_value(Settings::default()).unwrap();
    assert_eq!(settings["startAtLogin"], true);
    settings.as_object_mut().unwrap().remove("startAtLogin");
    settings.as_object_mut().unwrap().remove("autoUpdate");
    settings["tray"] = false.into();
    let mut upgraded: Settings = serde_json::from_value(settings).unwrap();
    assert!(upgraded.start_at_login);
    assert!(upgraded.auto_update);
    assert!(!upgraded.tray);
    upgraded.start_at_login = false;
    upgraded.auto_update = false;
    let saved = serde_json::to_string(&upgraded).unwrap();
    assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap(), upgraded);
}

impl Default for Settings {
    fn default() -> Self {
        let name = hostname::get()
            .ok()
            .and_then(|s| s.into_string().ok())
            .and_then(|s| clean_name(&s).ok())
            .unwrap_or_else(|| "My computer".into());
        Self {
            name,
            relays: false,
            start_at_login: enabled_by_default(),
            auto_update: enabled_by_default(),
            tray: true,
            notifications: true,
            power: Power::Balanced,
        }
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Catalog {
    pub settings: Settings,
    pub port: u16,
    pub peers: BTreeMap<String, Device>,
    pub blocked: BTreeSet<String>,
    pub workspaces: BTreeMap<String, Workspace>,
    pub offers: BTreeMap<String, Offer>,
    pub dismissed: BTreeMap<String, u64>,
}

impl Catalog {
    pub fn contacts(&self, me: &str) -> BTreeMap<String, Device> {
        let mut peers = self.peers.clone();
        for ws in self.workspaces.values().filter(|w| !w.revoked) {
            for (id, d) in &ws.offer.members {
                if id != me && !self.blocked.contains(id) {
                    peers.entry(id.clone()).or_insert_with(|| d.clone());
                }
            }
        }
        peers
    }

    pub fn shares(&self, space: &str, peer: &str) -> bool {
        !self.blocked.contains(peer)
            && self
                .workspaces
                .get(space)
                .is_some_and(|w| !w.paused && !w.revoked && w.offer.members.contains_key(peer))
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Kind {
    File,
    Directory,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct Clock(pub BTreeMap<String, u64>);

impl Clock {
    pub fn sees(&self, other: &Clock) -> bool {
        other
            .0
            .iter()
            .all(|(key, n)| self.0.get(key).is_some_and(|v| v >= n))
    }

    pub fn merge(&mut self, other: &Clock) {
        for (id, n) in &other.0 {
            let own = self.0.entry(id.clone()).or_default();
            *own = (*own).max(*n);
        }
    }

    pub fn tick(&mut self, id: &str) -> Result<()> {
        let n = self.0.entry(id.to_owned()).or_default();
        *n = n
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("Version counter overflow."))?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Entry {
    pub path: String,
    pub kind: Kind,
    pub size: u64,
    pub hash: String,
    pub clock: Clock,
}

impl Entry {
    pub fn same_bytes(&self, other: &Entry) -> bool {
        self.kind == other.kind && self.size == other.size && self.hash == other.hash
    }
    pub fn validate(&self) -> Result<()> {
        crate::disk::validate_path(&self.path)?;
        ensure!(
            (1..=128).contains(&self.clock.0.len())
                && self.clock.0.iter().all(|(d, n)| d.len() == 64
                    && d.bytes().all(|b| b.is_ascii_hexdigit())
                    && *n > 0
                    && *n < u64::MAX - 1),
            "Invalid change history."
        );
        if self.kind == Kind::File {
            ensure!(
                self.size < i64::MAX as u64
                    && self.hash.len() == 64
                    && self.hash.bytes().all(|b| b.is_ascii_hexdigit()),
                "Invalid file."
            );
        } else {
            ensure!(
                self.size == 0 && self.hash.is_empty(),
                "Invalid directory or deletion."
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Indexed {
    pub entry: Entry,
    pub modified: i64,
    pub seq: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Rules {
    pub entry: Option<Entry>,
    pub text: String,
}

impl Rules {
    pub fn fingerprint(&self) -> String {
        blake3::hash(self.text.as_bytes()).to_hex().to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: i64,
    pub at: u64,
    pub space: Option<String>,
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Totals {
    pub count: u64,
    pub bytes: u64,
    pub seq: [i64; 2],
}
