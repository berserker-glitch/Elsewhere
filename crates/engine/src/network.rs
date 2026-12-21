use crate::{
    Node,
    local::Local,
    model::*,
    node::ALPN,
    protocol::{self, Hello, Request, Response, Summary},
};
use anyhow::{Context, Result, bail, ensure};
use iroh::{
    EndpointAddr,
    endpoint::{Connection, RecvStream, SendStream},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};
use tokio::time::{sleep, timeout};

#[derive(Default, Clone)]
pub(crate) struct Seen {
    pub online: bool,
    pub at: u64,
    pub active: BTreeMap<String, Summary>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Announcement {
    Request,
    Reply,
}

// Share just the folder name, without account names or parent directories.
// The standard container mount is a useful location and exposes no host paths.
fn folder_label(root: &std::path::Path, server: bool) -> Option<String> {
    let name = root.file_name()?.to_str()?;
    if name.contains(['/', '\\']) || name.chars().any(char::is_control) || name.len() > 1024 {
        return None;
    }
    if server && root.parent() == Some(std::path::Path::new("/sync")) {
        Some(format!("/sync/{name}"))
    } else {
        Some(name.to_owned())
    }
}

impl Node {
    pub(crate) fn address(&self, device: &Device) -> Result<EndpointAddr> {
        device.validate()?;
        let mut addr = EndpointAddr::new(device.id.parse()?);
        // Reply to authenticated NAT mappings, not peer-supplied LAN addresses.
        if self.0.server.is_some() {
            let address = self
                .0
                .observed
                .lock()
                .get(&device.id)
                .copied()
                .context("Waiting for this computer to connect.")?;
            return Ok(addr.with_ip_addr(address));
        }
        for ip in &device.addrs {
            if !self.0.loopback || ip.ip().is_loopback() {
                addr = addr.with_ip_addr(*ip);
            }
        }
        ensure!(
            self.0.relays || !addr.is_empty(),
            "No direct address for this computer."
        );
        Ok(addr)
    }

    pub(crate) fn start_network(&self) {
        let node = self.clone();
        self.0.tasks.spawn(async move {
            loop {
                tokio::select! {
                    _=node.0.stop.cancelled()=>return,
                    incoming=node.0.endpoint.accept()=>{
                        let Some(incoming)=incoming else {return};
                        let host=node.clone();
                        node.0.tasks.spawn(async move {
                            tokio::select! {
                                _=host.0.stop.cancelled()=>{},
                                _=async {
                                    if let Ok(Ok(conn))=timeout(Duration::from_secs(12),incoming).await {
                                        host.listen(conn).await;
                                    }
                                }=>{}
                            }
                        });
                    }
                }
            }
        });
        let node = self.clone();
        self.0.tasks.spawn(async move {
            let mut updates = node.0.signals.network.subscribe();
            let mut workers = BTreeMap::new();
            loop {
                let contacts = node.0.catalog.read().contacts(node.id());
                for id in contacts.keys() {
                    workers.entry(id.clone()).or_insert_with(|| {
                        let child = node.0.stop.child_token();
                        let cancel = child.clone();
                        let host = node.clone();
                        let id = id.clone();
                        node.0.tasks.spawn(async move {
                            tokio::select! {
                                _=cancel.cancelled()=>{},
                                _=host.worker(&id)=>{}
                            }
                        });
                        child
                    });
                }
                workers.retain(|id, child| {
                    if !contacts.contains_key(id) {
                        child.cancel();
                        return false;
                    }
                    true
                });
                tokio::select! {
                    _=node.0.stop.cancelled()=>return,
                    _=updates.changed()=>{},
                }
            }
        });
    }

    async fn listen(&self, conn: Connection) {
        let peer = conn.remote_id().to_string();
        loop {
            let next = timeout(Duration::from_secs(145), conn.accept_bi()).await;
            let Ok(Ok((tx, rx))) = next else { return };
            let Ok(permit) = self.0.incoming.clone().try_acquire_owned() else {
                continue;
            };
            let node = self.clone();
            let remote = peer.clone();
            let source =
                conn.paths()
                    .iter()
                    .find(|p| p.is_selected())
                    .and_then(|p| match p.remote_addr() {
                        iroh::TransportAddr::Ip(addr) => Some(*addr),
                        _ => None,
                    });
            self.0.tasks.spawn(async move {
                let _permit = permit;
                tokio::select! {
                    _=node.0.stop.cancelled()=>{},
                    _=node.serve(&remote,tx,rx,source)=>{}
                }
            });
        }
    }

    async fn serve(
        &self,
        peer: &str,
        mut tx: SendStream,
        mut rx: RecvStream,
        source: Option<std::net::SocketAddr>,
    ) -> Result<()> {
        let known = self.0.catalog.read().contacts(self.id()).contains_key(peer);
        let limit = if known {
            protocol::MAX_FRAME
        } else {
            16 * 1024
        };
        let req: Request =
            timeout(Duration::from_secs(12), protocol::receive(&mut rx, limit)).await??;
        let reply = match req {
            Request::Pair { device, token } => self
                .accept_link(peer, device, token, &tx)
                .await
                .unwrap_or(Response::Denied),
            _ if !known => Response::Denied,
            Request::ServerFolder { space, create } => {
                let host = self.clone();
                let peer = peer.to_owned();
                match tokio::task::spawn_blocking(move || host.manage_folder(&peer, &space, create))
                    .await?
                {
                    Ok(folder) => Response::ServerFolder(folder),
                    Err(err) => Response::ServerError(err.to_string()),
                }
            }
            Request::Hello(hello) => {
                self.accept_hello(peer, hello, Announcement::Request)?;
                if self.0.server.is_some()
                    && let Some(source) = source
                {
                    let old = self.0.observed.lock().insert(peer.to_owned(), source);
                    if old != Some(source) {
                        self.0.signals.changed();
                    }
                }
                Response::Hello(self.hello(peer)?)
            }
            Request::Changes {
                space,
                lane,
                after,
                rules,
            } => {
                let host = self.clone();
                let peer = peer.to_owned();
                let changes = tokio::task::spawn_blocking(move || {
                    host.list_changes(&peer, &space, lane, after, &rules)
                })
                .await?;
                match changes {
                    Ok(changes) => Response::Changes(changes),
                    Err(error) => {
                        if cfg!(debug_assertions) && std::env::var_os("ELSEWHERE_TRACE").is_some() {
                            eprintln!("List changes: {error:#}");
                        }
                        Response::Retry
                    }
                }
            }
            Request::Fetch {
                space,
                path,
                hash,
                offset,
                rules,
            } => {
                return self
                    .send_file(peer, &mut tx, &space, &path, &hash, offset, &rules)
                    .await;
            }
        };
        protocol::send(&mut tx, &reply).await?;
        tx.finish()?;
        Ok(())
    }

    pub(crate) async fn query(conn: &Connection, req: &Request) -> Result<Response> {
        timeout(Duration::from_secs(25), async {
            let (mut tx, mut rx) = conn.open_bi().await?;
            tx.set_priority(10)?;
            protocol::send(&mut tx, req).await?;
            tx.finish()?;
            let msg = protocol::receive(&mut rx, protocol::MAX_FRAME).await?;
            Ok::<_, anyhow::Error>(msg)
        })
        .await
        .context("The peer did not respond.")?
    }

    async fn worker(&self, peer: &str) {
        let mut events = self.0.signals.network.subscribe();
        let mut retry = 1;
        loop {
            let device = self.0.catalog.read().contacts(self.id()).get(peer).cloned();
            let Some(device) = device else { return };
            let session = async {
                let addr = self.address(&device)?;
                let conn =
                    timeout(Duration::from_secs(10), self.0.endpoint.connect(addr, ALPN)).await??;
                loop {
                    events.borrow_and_update();
                    let hello = self.hello(peer)?;
                    let Response::Hello(info) = Self::query(&conn, &Request::Hello(hello)).await?
                    else {
                        bail!("Computer is no longer linked.");
                    };
                    retry = 1;
                    let active = info.active.clone();
                    self.accept_hello(peer, info, Announcement::Reply)?;
                    for (id, summary) in active {
                        if !summary.ready
                            || summary.paused
                            || !self.0.catalog.read().shares(&id, peer)
                        {
                            continue;
                        }
                        let Ok(local) = self.local(&id) else { continue };
                        if !local.ready() {
                            continue;
                        }
                        if local.rules() != summary.rules {
                            let other = summary.rules.clone();
                            let peer = peer.to_owned();
                            let space = local.clone();
                            if !tokio::task::spawn_blocking(move || {
                                space.reconcile_rules(&peer, &other)
                            })
                            .await??
                            {
                                continue;
                            }
                        }
                        let cursor = self.0.db.cursor(&id, peer)?;
                        for (lane, &at) in cursor.iter().enumerate() {
                            if at < summary.seq[lane] {
                                self.start_pull(
                                    &conn,
                                    peer,
                                    local.clone(),
                                    lane,
                                    summary.seq[lane],
                                    summary.rules.fingerprint(),
                                );
                            }
                        }
                        self.check_destination(&local, peer, &summary)?;
                    }
                    tokio::select! {
                        _=events.changed()=>{sleep(Duration::from_millis(16)).await;}
                        _=sleep(Duration::from_secs(15))=>{},
                        _=conn.closed()=>return Ok::<(),anyhow::Error>(()),
                    }
                }
            }
            .await;
            if let Err(e) = session
                && cfg!(debug_assertions)
                && std::env::var_os("ELSEWHERE_TRACE").is_some()
            {
                eprintln!("Peer {}: {e:#}", &peer[..8]);
            }
            if let Some(status) = self.0.seen.lock().get_mut(peer) {
                status.online = false;
                self.0.signals.ui();
            }
            tokio::select! {
                _=sleep(Duration::from_secs(retry))=>{},
                _=events.changed()=>{sleep(Duration::from_millis(250)).await;}
            }
            retry = (retry * 2).min(30);
        }
    }

    fn hello(&self, peer: &str) -> Result<Hello> {
        let device = self.profile();
        let catalog = self.0.catalog.read();
        let mut active = BTreeMap::new();
        let mut offers = Vec::new();
        let confirmed: BTreeSet<String> = self
            .0
            .seen
            .lock()
            .get(peer)
            .map(|s| s.active.keys().cloned().collect())
            .unwrap_or_default();
        for (id, ws) in &catalog.workspaces {
            if ws.revoked || !ws.offer.members.contains_key(peer) || catalog.blocked.contains(peer)
            {
                continue;
            }
            if ws.offer.owner == self.id() {
                let mut offer = ws.offer.clone();
                offer.members.insert(self.id().into(), device.clone());
                for (key, d) in &mut offer.members {
                    if let Some(current) = catalog.peers.get(key) {
                        *d = current.clone();
                    }
                }
                offers.push(offer);
            }
            let Ok(local) = self.local(id) else { continue };
            let state = local.state.lock();
            let ready = state.ready
                && local.available()
                && !ws.paused
                && confirmed.contains(id)
                && state.review.is_none();
            let (seq, ack, rules) = if ready {
                (
                    self.0.db.totals(id)?.seq,
                    self.0.db.cursor(id, peer)?,
                    state.rules.clone(),
                )
            } else {
                ([0; 2], [0; 2], Rules::default())
            };
            active.insert(
                id.clone(),
                Summary {
                    folder: if confirmed.contains(id) && !ws.paused {
                        folder_label(&ws.root, self.0.server.is_some())
                    } else {
                        None
                    },
                    ready,
                    paused: ws.paused,
                    seq,
                    ack,
                    rules,
                },
            );
        }
        Ok(Hello {
            device,
            offers,
            active,
        })
    }

    fn accept_hello(&self, peer: &str, hello: Hello, source: Announcement) -> Result<()> {
        ensure!(
            hello.device.id == peer && hello.offers.len() <= 128 && hello.active.len() <= 128,
            "Invalid peer announcement."
        );
        hello.device.validate()?;
        for offer in &hello.offers {
            offer.check(peer, self.id())?;
        }
        let mut new_invite = false;
        let mut revoked = Vec::new();
        self.edit(|c| {
            ensure!(
                !c.blocked.contains(peer) && c.contacts(self.id()).contains_key(peer),
                "Computer unlinked."
            );
            // Each peer sends one request at a time. The reply to our own request
            // can cross that stream and predate an invitation or a revocation.
            // Only the owner's request stream may change the membership list.
            if source == Announcement::Request
                && let Some(device) = c.peers.get_mut(peer)
            {
                *device = hello.device.clone();
                let granted: BTreeSet<_> = hello.offers.iter().map(|o| o.id.as_str()).collect();
                c.offers
                    .retain(|id, o| o.owner != peer || granted.contains(id.as_str()));
                for (id, ws) in &mut c.workspaces {
                    if ws.offer.owner == peer && !ws.revoked && !granted.contains(id.as_str()) {
                        ws.revoked = true;
                        revoked.push(id.clone());
                    }
                }
                for offer in &hello.offers {
                    if let Some(ws) = c.workspaces.get_mut(&offer.id) {
                        if ws.offer.owner == peer
                            && !ws.revoked
                            && ws.offer.revision <= offer.revision
                        {
                            ws.offer = offer.clone();
                        }
                    } else if c
                        .offers
                        .get(&offer.id)
                        .is_none_or(|old| old.owner == peer && old.revision <= offer.revision)
                        && c.dismissed
                            .get(&offer.id)
                            .is_none_or(|rev| *rev < offer.revision)
                    {
                        new_invite |= !c.offers.contains_key(&offer.id);
                        c.offers.insert(offer.id.clone(), offer.clone());
                    }
                }
            }
            if source == Announcement::Request {
                for (id, ws) in &mut c.workspaces {
                    if ws.revoked || !ws.offer.members.contains_key(peer) {
                        continue;
                    }
                    match hello.active.get(id) {
                        Some(other) => {
                            if let Some(label) = &other.folder {
                                let name = if hello.device.os == "server" {
                                    label.strip_prefix("/sync/").unwrap_or(label)
                                } else {
                                    label.as_str()
                                };
                                if !name.is_empty()
                                    && name.len() <= 1024
                                    && !matches!(name, "." | "..")
                                    && !name.contains(['/', '\\'])
                                    && !name.chars().any(char::is_control)
                                {
                                    ws.remote_folders.insert(peer.into(), label.clone());
                                }
                            }
                        }
                        None => {
                            ws.remote_folders.remove(peer);
                        }
                    }
                }
            }
            Ok(())
        })?;
        for id in revoked {
            if let Ok(local) = self.local(&id) {
                local
                    .paused
                    .store(true, std::sync::atomic::Ordering::Release);
                local.request_scan();
                local.log(
                    "warning",
                    "Workspace access was removed. Your local files are safe.",
                );
            }
        }
        if new_invite {
            self.log(
                None,
                "workspace",
                &format!("Workspace invitation from {}", hello.device.name),
            );
            self.0.signals.alert(
                "Workspace invitation",
                "Choose a local folder to start syncing.",
            );
        }
        let old = self.0.seen.lock().insert(
            peer.into(),
            Seen {
                online: true,
                at: now(),
                active: hello.active.clone(),
            },
        );
        if old.is_none_or(|s| !s.online || s.active != hello.active) {
            self.0.signals.changed();
        }
        Ok(())
    }

    pub(crate) fn authorize(&self, peer: &str, space: &str) -> Result<Arc<Local>> {
        ensure!(
            self.0.catalog.read().shares(space, peer),
            "Workspace is private."
        );
        ensure!(
            self.0
                .seen
                .lock()
                .get(peer)
                .and_then(|s| s.active.get(space))
                .is_some_and(|s| !s.paused),
            "No folder has been linked on the other computer."
        );
        let local = self.local(space)?;
        ensure!(local.ready(), "Workspace is not ready.");
        Ok(local)
    }
}

#[tokio::test]
async fn delayed_replies_cannot_revoke_or_resurrect_an_invitation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let node = Node::isolated(dir.path()).await?;
    let owner = Device {
        id: iroh::SecretKey::generate().public().to_string(),
        name: "Owner".into(),
        os: "linux".into(),
        addrs: vec![],
    };
    let peer = owner.id.clone();
    node.edit(|c| {
        c.peers.insert(peer.clone(), owner.clone());
        Ok(())
    })?;
    let id = uuid::Uuid::new_v4().to_string();
    let empty = Hello {
        device: owner.clone(),
        offers: vec![],
        active: BTreeMap::new(),
    };
    let mut invited = empty.clone();
    invited.offers.push(Offer {
        id: id.clone(),
        owner: peer.clone(),
        name: "Shared".into(),
        revision: 1,
        members: BTreeMap::from([
            (peer.clone(), owner),
            (node.id().to_owned(), node.profile()),
        ]),
    });
    node.accept_hello(&peer, invited.clone(), Announcement::Request)?;
    node.accept_hello(&peer, empty.clone(), Announcement::Reply)?;
    assert!(node.0.catalog.read().offers.contains_key(&id));
    let original = &invited.offers[0];
    let mut refreshed = original.clone();
    refreshed
        .members
        .get_mut(&peer)
        .unwrap()
        .addrs
        .push("127.0.0.1:43127".parse()?);
    assert!(original.same_invitation(&refreshed));
    refreshed.revision += 1;
    assert!(!original.same_invitation(&refreshed));
    refreshed.revision -= 1;
    refreshed.members.remove(&peer);
    assert!(!original.same_invitation(&refreshed));
    node.accept_hello(&peer, empty, Announcement::Request)?;
    node.accept_hello(&peer, invited, Announcement::Reply)?;
    assert!(node.0.catalog.read().offers.is_empty());
    node.shutdown().await;
    Ok(())
}
