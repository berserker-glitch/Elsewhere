use crate::{
    db::Db,
    disk::{self, Preview, Root},
    link::Links,
    local::{Alert, Local, Signals},
    model::*,
    network::Seen,
};
use anyhow::{Context, Result, bail, ensure};
use iroh::{Endpoint, SecretKey, endpoint::presets};
use parking_lot::{Mutex, RwLock};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::{Semaphore, broadcast, watch};
use tokio_util::{sync::CancellationToken, task::TaskTracker};
use uuid::Uuid;

pub(crate) const ALPN: &[u8] = b"elsewhere/sync/1";

pub(crate) struct Inner {
    pub id: String,
    pub endpoint: Endpoint,
    pub home: PathBuf,
    pub relays: bool,
    pub loopback: bool,
    pub server: Option<crate::ServerConfig>,
    pub observed: Mutex<BTreeMap<String, SocketAddr>>,
    pub db: Arc<Db>,
    pub catalog: RwLock<Catalog>,
    pub spaces: RwLock<BTreeMap<String, Arc<Local>>>,
    pub links: Mutex<Links>,
    pub seen: Mutex<BTreeMap<String, Seen>>,
    pub signals: Signals,
    pub stop: CancellationToken,
    pub tasks: TaskTracker,
    pub incoming: Arc<Semaphore>,
    pub large_jobs: Arc<Semaphore>,
    pub downloads: Mutex<crate::transfer::PathLocks>,
    pub pulls: Mutex<std::collections::BTreeSet<(String, String, usize)>>,
    bindings: Mutex<()>,
    _lock: File,
}

#[derive(Clone)]
pub struct Node(pub(crate) Arc<Inner>);

fn device_key(home: &Path) -> Result<SecretKey> {
    let path = home.join("device.key");
    if path.try_exists()? {
        let bytes: [u8; 32] = fs::read(&path)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("Invalid device identity file."))?;
        return Ok(SecretKey::from_bytes(&bytes));
    }
    ensure!(
        !home.join("index.sqlite3").exists(),
        "Device key missing. Restore your profile before starting Elsewhere."
    );
    let secret = SecretKey::generate();
    let mut file = tempfile::NamedTempFile::new_in(home)?;
    file.write_all(&secret.to_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)?;
    Ok(secret)
}

async fn bind(key: &SecretKey, loopback: bool, relays: bool, port: u16) -> Result<Endpoint> {
    let mut builder = if relays {
        Endpoint::builder(presets::N0)
    } else {
        Endpoint::builder(presets::Minimal).clear_relay_transports()
    };
    let ip = if loopback {
        builder = builder.clear_ip_transports();
        Ipv4Addr::LOCALHOST
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    Ok(builder
        .secret_key(key.clone())
        .alpns(vec![ALPN.to_owned()])
        .bind_addr(SocketAddr::from((ip, port)))?
        .bind()
        .await?)
}

impl Node {
    pub async fn open(profile: impl AsRef<Path>) -> Result<Self> {
        Self::start(profile.as_ref(), false, None).await
    }

    /// For local integration tests. No relay, discovery, or LAN interfaces.
    pub async fn isolated(profile: impl AsRef<Path>) -> Result<Self> {
        Self::start(profile.as_ref(), true, None).await
    }

    pub(crate) async fn start(
        path: &Path,
        loopback: bool,
        server: Option<crate::ServerConfig>,
    ) -> Result<Self> {
        fs::create_dir_all(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
        let home = path.canonicalize()?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(home.join("instance.lock"))?;
        lock.try_lock()
            .context("Elsewhere is already using this profile.")?;
        let key = device_key(&home)?;
        let db = Arc::new(Db::open(&home)?);
        let mut catalog = db.catalog()?;
        let relays = !loopback && server.is_none() && catalog.settings.relays;
        let port = server
            .as_ref()
            .map_or(catalog.port, |s| s.public_addr.port());
        if let Some(config) = &server {
            catalog.settings.name = clean_name(&config.name)?;
            catalog.settings.relays = false;
        }
        let endpoint = match bind(&key, loopback, relays, port).await {
            Ok(ep) => ep,
            Err(_) if catalog.port != 0 && server.is_none() => {
                bind(&key, loopback, relays, 0).await?
            }
            Err(e) => return Err(e),
        };
        catalog.port = endpoint
            .bound_sockets()
            .into_iter()
            .find(|a| a.is_ipv4())
            .context("No IPv4 socket available.")?
            .port();
        ensure!(
            server.is_none() || catalog.port == port,
            "Server UDP port is unavailable."
        );
        db.save(&catalog)?;
        let workspaces = catalog.workspaces.clone();
        let node = Self(Arc::new(Inner {
            id: endpoint.id().to_string(),
            endpoint,
            home,
            loopback,
            server,
            observed: Default::default(),
            relays,
            db,
            catalog: RwLock::new(catalog),
            spaces: Default::default(),
            links: Default::default(),
            seen: Default::default(),
            signals: Signals::new(),
            stop: CancellationToken::new(),
            tasks: TaskTracker::new(),
            incoming: Arc::new(Semaphore::new(64)),
            large_jobs: Arc::new(Semaphore::new(3)),
            downloads: Default::default(),
            pulls: Default::default(),
            bindings: Mutex::new(()),
            _lock: lock,
        }));
        for ws in workspaces.into_values() {
            node.attach(&ws);
        }
        node.start_network();
        Ok(node)
    }

    /// Avoid a restart while pairing, scanning or exchanging files.
    pub fn idle_for_update(&self) -> bool {
        let links = self.0.links.lock();
        if links.incoming.is_some() || links.outgoing.is_some() {
            return false;
        }
        drop(links);
        self.0.spaces.read().values().all(|space| {
            let state = space.state.lock();
            !state.scanning && state.jobs == 0 && state.transfers.is_empty()
        })
    }

    pub async fn shutdown(&self) {
        self.0.stop.cancel();
        self.0.tasks.close();
        self.0.endpoint.close().await;
        self.0.tasks.wait().await;
    }

    pub fn id(&self) -> &str {
        &self.0.id
    }
    pub fn updates(&self) -> watch::Receiver<u64> {
        self.0.signals.ui.subscribe()
    }
    pub fn alerts(&self) -> broadcast::Receiver<Alert> {
        self.0.signals.alerts.subscribe()
    }
    pub fn settings(&self) -> Settings {
        self.0.catalog.read().settings.clone()
    }
    pub fn set_settings(&self, mut settings: Settings) -> Result<()> {
        settings.name = clean_name(&settings.name)?;
        self.edit(|c| {
            c.settings = settings;
            Ok(())
        })
    }

    pub(crate) fn profile(&self) -> Device {
        if let Some(server) = &self.0.server {
            return Device {
                id: self.id().into(),
                name: self.settings().name,
                os: "server".into(),
                addrs: vec![server.public_addr],
            };
        }
        let mut addrs: Vec<_> = self
            .0
            .endpoint
            .addr()
            .ip_addrs()
            .copied()
            .filter(|a| !a.ip().is_unspecified() && (!self.0.loopback || a.ip().is_loopback()))
            .take(16)
            .collect();
        if self.0.loopback || addrs.is_empty() {
            let sock = SocketAddr::from((Ipv4Addr::LOCALHOST, self.0.catalog.read().port));
            if !addrs.contains(&sock) {
                addrs.push(sock);
            }
        }
        Device {
            id: self.id().into(),
            name: self.settings().name,
            os: std::env::consts::OS.into(),
            addrs,
        }
    }

    pub(crate) fn edit<T>(&self, f: impl FnOnce(&mut Catalog) -> Result<T>) -> Result<T> {
        let mut catalog = self.0.catalog.write();
        let mut draft = catalog.clone();
        let result = f(&mut draft)?;
        if draft != *catalog {
            for ws in draft.workspaces.values_mut() {
                ws.remote_folders.retain(|peer, _| {
                    !ws.revoked
                        && ws.offer.members.contains_key(peer)
                        && !draft.blocked.contains(peer)
                });
            }
            self.0.db.save(&draft)?;
            *catalog = draft;
            drop(catalog);
            self.0.signals.changed();
        }
        Ok(result)
    }

    pub(crate) fn log(&self, space: Option<&str>, kind: &str, message: &str) {
        let _ = self.0.db.log(space, kind, message);
        self.0.signals.ui();
    }
    pub fn clear_activity(&self) -> Result<()> {
        self.0.db.clear_activity()?;
        self.0.signals.ui();
        Ok(())
    }

    pub(crate) fn local(&self, id: &str) -> Result<Arc<Local>> {
        self.0
            .spaces
            .read()
            .get(id)
            .cloned()
            .context("Workspace no longer exists.")
    }
    fn attach(&self, workspace: &Workspace) {
        let local = Local::new(
            workspace,
            self.id(),
            self.0.db.clone(),
            self.0.signals.clone(),
            self.0.stop.child_token(),
        );
        self.0
            .spaces
            .write()
            .insert(local.id.clone(), local.clone());
        self.0.tasks.spawn(local.monitor());
        self.0.signals.changed();
    }

    fn folder(&self, path: &Path) -> Result<PathBuf> {
        let root = disk::canonical_folder(path)?;
        ensure!(
            !disk::overlaps(&root, &self.0.home),
            "Choose a folder outside the Elsewhere profile."
        );
        for w in self.0.catalog.read().workspaces.values() {
            ensure!(
                !disk::overlaps(&root, &w.root),
                "That folder overlaps the “{}” workspace. Choose a separate folder.",
                w.offer.name
            );
        }
        Ok(root)
    }

    pub fn preview(&self, path: impl AsRef<Path>) -> Result<Preview> {
        self.preview_with_progress(path, |_| Ok(()))
    }

    /// Reports inspected entries, including exclusions. Returning an error stops the read-only walk.
    pub fn preview_with_progress(
        &self,
        path: impl AsRef<Path>,
        progress: impl FnMut(u64) -> Result<()>,
    ) -> Result<Preview> {
        Root::preview(&self.folder(path.as_ref())?, progress)
    }

    fn members(&self, ids: &[String]) -> Result<BTreeMap<String, Device>> {
        ensure!(
            ids.len() < MAX_PEERS,
            "Too many computers in one workspace."
        );
        let mut members = BTreeMap::from([(self.id().into(), self.profile())]);
        let catalog = self.0.catalog.read();
        for id in ids {
            let profile = catalog.peers.get(id).context("Link this computer first.")?;
            ensure!(
                members.insert(id.clone(), profile.clone()).is_none(),
                "A computer can only have one folder in this workspace."
            );
        }
        Ok(members)
    }

    pub fn create(&self, name: &str, path: impl AsRef<Path>, peers: &[String]) -> Result<String> {
        let offer = Offer {
            id: Uuid::new_v4().to_string(),
            name: clean_name(name)?,
            owner: self.id().into(),
            members: self.members(peers)?,
            revision: 1,
        };
        self.add(offer, path.as_ref(), false)
    }

    pub fn join(&self, id: &str, path: impl AsRef<Path>) -> Result<String> {
        self.join_from(id, path.as_ref(), None)
    }

    pub(crate) fn join_from(&self, id: &str, path: &Path, owner: Option<&str>) -> Result<String> {
        let offer = self
            .0
            .catalog
            .read()
            .offers
            .get(id)
            .cloned()
            .context("This invitation is no longer available.")?;
        ensure!(
            owner.is_none_or(|id| id == offer.owner),
            "The invitation changed."
        );
        self.add(offer, path, true)
    }

    fn add(&self, offer: Offer, path: &Path, join: bool) -> Result<String> {
        let _guard = self.0.bindings.lock();
        let root = self.folder(path)?;
        let marker = Uuid::new_v4().to_string();
        let id = offer.id.clone();
        ensure!(
            !self.0.catalog.read().workspaces.contains_key(&id),
            "You already have a folder in this workspace."
        );
        let disk = Root::bind(&root, &marker)?;
        let mut ws = Workspace {
            offer,
            remote_folders: Default::default(),
            root,
            marker,
            paused: false,
            revoked: false,
        };
        let result = self.edit(|c| {
            if join {
                ensure!(
                    c.offers
                        .get(&id)
                        .is_some_and(|current| current.same_invitation(&ws.offer))
                        && c.peers.contains_key(&ws.offer.owner),
                    "The invitation changed. Review it again."
                );
                ensure!(
                    ws.offer.members.keys().all(|id| !c.blocked.contains(id)),
                    "A member of this workspace was unlinked. Link it again first."
                );
                ws.offer = c.offers.remove(&id).context("Invitation withdrawn.")?;
            }
            ensure!(c.workspaces.len() < 128, "Workspace limit reached.");
            c.workspaces.insert(id.clone(), ws.clone());
            Ok(())
        });
        if let Err(e) = result {
            let _ = disk.detach(&ws.marker);
            return Err(e);
        }
        self.attach(&ws);
        self.log(
            Some(&id),
            "workspace",
            &format!(
                "{} {}",
                if join { "Joined" } else { "Created" },
                ws.offer.name
            ),
        );
        Ok(id)
    }

    pub fn set_members(&self, id: &str, peers: &[String]) -> Result<()> {
        let members = self.members(peers)?;
        self.edit(|c| {
            let ws = c.workspaces.get_mut(id).context("Workspace not found.")?;
            ensure!(
                ws.offer.owner == self.id(),
                "Only the creator can manage workspace membership."
            );
            ws.offer.members = members;
            ws.offer.revision += 1;
            Ok(())
        })?;
        self.log(Some(id), "workspace", "Updated workspace invitations");
        Ok(())
    }

    pub fn dismiss(&self, id: &str) -> Result<()> {
        self.edit(|c| {
            if let Some(offer) = c.offers.remove(id) {
                c.dismissed.insert(id.to_string(), offer.revision);
            }
            Ok(())
        })
    }

    pub fn pause(&self, id: &str, paused: bool) -> Result<()> {
        let local = self.local(id)?;
        self.edit(|c| {
            let ws = c.workspaces.get_mut(id).context("Workspace not found.")?;
            ensure!(!ws.revoked, "This computer no longer has workspace access.");
            ws.paused = paused;
            Ok(())
        })?;
        local.pause(paused);
        self.log(
            Some(id),
            "workspace",
            if paused {
                "Paused syncing"
            } else {
                "Resumed syncing"
            },
        );
        Ok(())
    }

    pub fn rescan(&self, id: &str) -> Result<()> {
        self.local(id)?.request_scan();
        self.0.signals.changed();
        Ok(())
    }

    pub fn approve_deletions(&self, id: &str, token: &str) -> Result<()> {
        self.local(id)?.approve_deletions(token)
    }

    pub fn save_rules(&self, id: &str, text: &str) -> Result<()> {
        self.local(id)?.save_rules(text, None)
    }
    pub fn test_workspace_rules(
        &self,
        id: &str,
        draft: &str,
        input: &str,
    ) -> Result<disk::RuleMatch> {
        let local = self.local(id)?;
        Root::checked(&local.root, &local.marker)?.test_path(draft, input)
    }
    pub fn save_rules_if_unchanged(&self, id: &str, text: &str, original: &str) -> Result<()> {
        self.local(id)?.save_rules(text, Some(original))
    }
    pub fn resolve_rules(&self, id: &str, accept: bool) -> Result<()> {
        self.local(id)?.resolve_rules(accept)
    }
    pub fn folder_path(&self, id: &str, recovery: bool) -> Result<PathBuf> {
        let local = self.local(id)?;
        let root = Root::checked(&local.root, &local.marker)?;
        if recovery {
            ensure!(
                root.meta(disk::RECOVERY)?.is_some_and(|m| m.is_dir()),
                "Recovery folder unavailable."
            );
            Ok(local.root.join(disk::RECOVERY))
        } else {
            Ok(local.root.clone())
        }
    }

    pub fn watch_destination(&self, id: &str, peer: Option<String>) -> Result<()> {
        if let Some(p) = &peer {
            ensure!(
                p != self.id() && self.0.catalog.read().shares(id, p),
                "Select a participating computer."
            );
        }
        self.local(id)?.state.lock().notify_peer = peer;
        self.0.signals.changed();
        Ok(())
    }

    pub fn leave(&self, id: &str) -> Result<()> {
        let _guard = self.0.bindings.lock();
        let local = self.local(id)?;
        self.edit(|c| {
            let old = c.workspaces.remove(id).context("Workspace not found.")?;
            if old.offer.owner != self.id() {
                c.dismissed.insert(id.into(), old.offer.revision);
            }
            Ok(())
        })?;
        self.0.spaces.write().remove(id);
        local.cancelled.cancel();
        let _io = local.gate.lock();
        if let Ok(r) = Root::checked(&local.root, &local.marker) {
            r.detach(&local.marker)?;
        }
        self.0.db.forget(id)?;
        self.log(
            None,
            "workspace",
            "Unlinked a workspace. Local files were kept.",
        );
        Ok(())
    }

    pub fn unlink(&self, peer: &str) -> Result<()> {
        let mut paused = Vec::new();
        self.edit(|c| {
            if c.peers.remove(peer).is_none() {
                bail!("Device is not paired.");
            }
            c.blocked.insert(peer.to_owned());
            c.offers.retain(|_, o| o.owner != peer);
            for (id, ws) in &mut c.workspaces {
                if ws.offer.owner == self.id() {
                    if ws.offer.members.remove(peer).is_some() {
                        ws.offer.revision += 1;
                    }
                } else if ws.offer.members.contains_key(peer) {
                    ws.revoked = true;
                    paused.push(id.clone());
                }
            }
            Ok(())
        })?;
        for id in paused {
            if let Ok(local) = self.local(&id) {
                local.pause(true);
            }
        }
        self.0.seen.lock().remove(peer);
        self.0.observed.lock().remove(peer);
        self.log(
            None,
            "device",
            "Unlinked computer. Existing copies were kept.",
        );
        Ok(())
    }
}
