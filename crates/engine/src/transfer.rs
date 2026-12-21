use crate::{
    Node,
    disk::Root,
    local::{Local, Transfer},
    model::*,
    protocol::{self, Change, INLINE, PAGE, Request, Response},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD as B64};
use iroh::endpoint::{Connection, SendStream};
use std::{
    io::SeekFrom,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    task::spawn_blocking,
    time::timeout,
};
use uuid::Uuid;

const BUFFER: usize = 256 * 1024;

struct Meter {
    local: Arc<Local>,
    key: String,
    last: Instant,
}

impl Meter {
    fn new(local: &Arc<Local>, peer: &str, entry: &Entry, offset: u64, sending: bool) -> Self {
        let key = Uuid::new_v4().to_string();
        local.state.lock().transfers.insert(
            key.clone(),
            Transfer {
                peer: peer.into(),
                path: entry.path.clone(),
                total: entry.size,
                done: offset,
                sending,
                bytes_per_second: 0,
            },
        );
        if entry.size > LARGE {
            local.signals.ui();
        }
        Self {
            local: local.clone(),
            key,
            last: Instant::now(),
        }
    }
    fn update(&mut self, n: u64) {
        let elapsed = self.last.elapsed();
        if elapsed < Duration::from_millis(180) {
            return;
        }
        self.last = Instant::now();
        if let Some(job) = self.local.state.lock().transfers.get_mut(&self.key) {
            let rate = (n.saturating_sub(job.done) as f64 / elapsed.as_secs_f64()) as u64;
            job.bytes_per_second = if job.bytes_per_second == 0 {
                rate
            } else {
                (job.bytes_per_second * 3 + rate) / 4
            };
            job.done = n;
        }
        self.local.signals.ui();
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.local.state.lock().transfers.remove(&self.key);
        self.local.signals.ui();
    }
}

pub(crate) type PathLocks =
    std::collections::BTreeMap<(String, String), std::sync::Weak<tokio::sync::Mutex<()>>>;

impl Node {
    pub(crate) fn list_changes(
        &self,
        peer: &str,
        id: &str,
        lane: usize,
        after: i64,
        fingerprint: &str,
    ) -> Result<Vec<Change>> {
        let local = self.authorize(peer, id)?;
        let _guard = local.gate.lock();
        let root = local.checked(fingerprint)?;
        let entries = local.db.page(id, lane, after, PAGE)?;
        let mut changes = Vec::with_capacity(entries.len());
        let mut bytes = 0;
        for Indexed { entry, seq, .. } in entries {
            local.check_included(&entry.path, entry.kind == Kind::Directory)?;
            let data = if entry.kind == Kind::File && entry.size <= INLINE {
                Some(B64.encode(local.read_small(&root, &entry)?))
            } else {
                None
            };
            let change = Change { seq, entry, data };
            bytes += serde_json::to_vec(&change)?.len() + 1;
            if bytes >= protocol::MAX_FRAME - 256 && !changes.is_empty() {
                break;
            }
            changes.push(change);
        }
        Ok(changes)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn send_file(
        &self,
        peer: &str,
        tx: &mut SendStream,
        id: &str,
        path: &str,
        hash: &str,
        offset: u64,
        rules: &str,
    ) -> Result<()> {
        let local = self.authorize(peer, id)?;
        let root = local.checked(rules)?;
        local.check_included(path, false)?;
        let entry = local
            .db
            .get(id, path)?
            .context("File is no longer available.")?
            .entry;
        ensure!(
            entry.kind == Kind::File
                && entry.hash == hash
                && offset <= entry.size
                && !local.db.is_hidden(id, path)?,
            "File changed."
        );
        let mut file = tokio::fs::File::from_std(root.regular(path)?);
        ensure!(file.metadata().await?.len() == entry.size, "File changed.");
        file.seek(SeekFrom::Start(offset)).await?;
        tx.set_priority(if entry.size > LARGE { -5 } else { 5 })?;
        protocol::send(
            tx,
            &Response::Contents {
                length: entry.size - offset,
            },
        )
        .await?;
        let mut meter = Meter::new(&local, peer, &entry, offset, true);
        let mut buf = vec![0; BUFFER.min((entry.size - offset) as usize)];
        let mut at = offset;
        while at < entry.size {
            ensure!(
                local.ready() && self.0.catalog.read().shares(id, peer),
                "Transfer stopped."
            );
            if meter.last.elapsed() >= Duration::from_millis(180) {
                local.checked(rules)?;
            }
            let n = buf.len().min((entry.size - at) as usize);
            file.read_exact(&mut buf[..n]).await?;
            timeout(Duration::from_secs(45), tx.write_all(&buf[..n])).await??;
            at += n as u64;
            meter.update(at);
        }
        tx.finish()?;
        Ok(())
    }

    pub(crate) fn start_pull(
        &self,
        conn: &Connection,
        peer: &str,
        local: Arc<Local>,
        lane: usize,
        through: i64,
        rules: String,
    ) {
        let key = (local.id.clone(), peer.to_string(), lane);
        if !self.0.pulls.lock().insert(key.clone()) {
            return;
        }
        let node = self.clone();
        let conn = conn.clone();
        local.state.lock().jobs += 1;
        local.signals.ui();
        self.0.tasks.spawn(async move {
            let result = tokio::select! {
                _=local.cancelled.cancelled()=>Ok(()),
                r=node.pull_page_loop(&conn,&key.1,&local,lane,through,&rules)=>r
            };
            let completed = result.is_ok();
            let tag = format!("{}:{lane}", key.1);
            let mut status = local.state.lock();
            status.jobs -= 1;
            let mut alert = None;
            match result {
                Ok(()) => {
                    status.errors.remove(&tag);
                }
                Err(error) if local.available() => {
                    let description = format!("{error:#}");
                    if cfg!(debug_assertions) && std::env::var_os("ELSEWHERE_TRACE").is_some() {
                        eprintln!("Pull: {description}");
                    }
                    if status.errors.get(&tag) != Some(&description) {
                        status.errors.insert(tag, description.clone());
                        alert = Some(description);
                    }
                }
                _ => (),
            }
            drop(status);
            if let Some(message) = alert {
                local.log("warning", &message);
            }
            node.0.pulls.lock().remove(&key);
            if completed {
                local.signals.changed();
            } else {
                local.signals.ui();
            }
        });
    }

    async fn pull_page_loop(
        &self,
        conn: &Connection,
        peer: &str,
        local: &Arc<Local>,
        lane: usize,
        through: i64,
        rules: &str,
    ) -> Result<()> {
        let mut at = local.db.cursor(&local.id, peer)?[lane];
        while at < through && local.ready() {
            let request = Request::Changes {
                space: local.id.clone(),
                lane,
                after: at,
                rules: rules.into(),
            };
            // A scan can start after the peer advertised a ready workspace.
            // Retry that page briefly instead of waiting for the idle heartbeat.
            let mut delay = 100;
            let page = loop {
                match Self::query(conn, &request).await? {
                    Response::Changes(page) => break page,
                    Response::Retry if delay <= 800 => {
                        tokio::time::sleep(Duration::from_millis(delay)).await;
                        if !local.ready() || local.rules().fingerprint() != rules {
                            return Ok(());
                        }
                        self.authorize(peer, &local.id)?;
                        delay *= 2;
                    }
                    _ => bail!("The source is still indexing changes. Will retry."),
                }
            };
            ensure!(page.len() <= PAGE, "Page limit exceeded.");
            let mut end = at;
            let mut updated = 0;
            let mut last = String::new();
            let mut inline = Vec::new();
            if page.is_empty() {
                end = through;
            }
            for change in page {
                self.authorize(peer, &local.id)?;
                ensure!(
                    change.seq > end && usize::from(change.entry.size > LARGE) == lane,
                    "Invalid index order."
                );
                end = change.seq;
                // A peer may have a different local .gitignore. Skip its
                // excluded entries without blocking unrelated files in this page.
                change.entry.validate()?;
                if local.excluded(&change.entry.path, change.entry.kind != Kind::File)? {
                    continue;
                }
                if change.entry.size <= INLINE {
                    inline.push(change);
                } else {
                    if !inline.is_empty() {
                        updated += Self::apply_inline(local, &mut inline, rules, &mut last).await?;
                    }
                    let entry = change.entry;
                    let path = entry.path.clone();
                    if self.receive_one(conn, peer, local, entry, rules).await? {
                        updated += 1;
                        last = path;
                    }
                }
            }
            if !inline.is_empty() {
                updated += Self::apply_inline(local, &mut inline, rules, &mut last).await?;
            }
            {
                let _guard = local.gate.lock();
                local.checked(rules)?;
                local.db.advance(&local.id, peer, lane, end)?;
            }
            at = end;
            if updated > 0 {
                let msg = if updated == 1 {
                    format!("Synced {last}")
                } else {
                    format!("Synced {updated} changes")
                };
                local.log("received", &msg);
            }
            local.signals.changed();
        }
        Ok(())
    }

    async fn apply_inline(
        local: &Arc<Local>,
        items: &mut Vec<Change>,
        rules: &str,
        last: &mut String,
    ) -> Result<usize> {
        let entries = std::mem::take(items);
        let local = local.clone();
        let rules = rules.to_string();
        let (count, path) = spawn_blocking(move || -> Result<_> {
            let root = local.checked(&rules)?;
            let mut count = 0;
            let mut path = String::new();
            for change in entries {
                let entry = change.entry;
                let part = if local.needs(&entry)? {
                    let bytes = B64.decode(change.data.context("Missing file bytes.")?)?;
                    ensure!(
                        bytes.len() as u64 == entry.size
                            && blake3::hash(&bytes).to_hex().as_str() == entry.hash,
                        "Received content does not match the file index."
                    );
                    Some(root.stage(&bytes)?)
                } else {
                    None
                };
                let name = entry.path.clone();
                let result = local.apply(entry, &rules, part.as_deref());
                if let Some(p) = part {
                    let _ = root.discard(&p);
                }
                if result? {
                    count += 1;
                    path = name;
                }
            }
            Ok((count, path))
        })
        .await??;
        if count > 0 {
            *last = path;
        }
        Ok(count)
    }

    async fn receive_one(
        &self,
        conn: &Connection,
        peer: &str,
        local: &Arc<Local>,
        entry: Entry,
        rules: &str,
    ) -> Result<bool> {
        let key = (local.id.clone(), entry.path.clone());
        // Re-evaluate the version after any other supplier finishes. Skipping
        // the entry entirely here would acknowledge unseen concurrent edits.
        let lock = {
            let mut locks = self.0.downloads.lock();
            locks.retain(|_, v| v.strong_count() > 0);
            let slot = locks.entry(key).or_default();
            slot.upgrade().unwrap_or_else(|| {
                let m = Arc::new(tokio::sync::Mutex::new(()));
                *slot = Arc::downgrade(&m);
                m
            })
        };
        let _guard = lock.lock_owned().await;
        let power = self.0.catalog.read().settings.power;
        let _permit = if entry.size > LARGE {
            let slots = match power {
                Power::Fast => 1,
                Power::Balanced => 2,
                Power::Saver => 3,
            };
            Some(self.0.large_jobs.clone().acquire_many_owned(slots).await?)
        } else {
            None
        };
        let root = local.checked(rules)?;
        let part = Root::partial(&entry);
        let need = local.needs(&entry)?;
        if need {
            let (file, offset) = root.open_part(&part, entry.size)?;
            let mut out = tokio::fs::File::from_std(file);
            let mut hasher = if offset == 0 {
                blake3::Hasher::new()
            } else {
                let old = root.regular(&part)?;
                spawn_blocking(move || -> Result<_> {
                    let mut hash = blake3::Hasher::new();
                    hash.update_reader(old)?;
                    Ok(hash)
                })
                .await??
            };
            if offset < entry.size {
                let (mut tx, mut rx) = conn.open_bi().await?;
                protocol::send(
                    &mut tx,
                    &Request::Fetch {
                        space: local.id.clone(),
                        path: entry.path.clone(),
                        hash: entry.hash.clone(),
                        offset,
                        rules: rules.to_owned(),
                    },
                )
                .await?;
                tx.finish()?;
                let reply: Response =
                    timeout(Duration::from_secs(25), protocol::receive(&mut rx, 1024)).await??;
                ensure!(
                    matches!(reply,Response::Contents{length} if length==entry.size-offset),
                    "The source has changed."
                );
                let mut buf = vec![0; BUFFER.min((entry.size - offset) as usize)];
                let mut meter = Meter::new(local, peer, &entry, offset, false);
                let mut at = offset;
                while at < entry.size {
                    ensure!(
                        local.ready() && self.0.catalog.read().shares(&local.id, peer),
                        "Transfer paused."
                    );
                    let n = buf.len().min((entry.size - at) as usize);
                    timeout(Duration::from_secs(45), rx.read_exact(&mut buf[..n])).await??;
                    hasher.update(&buf[..n]);
                    out.write_all(&buf[..n]).await?;
                    at += n as u64;
                    meter.update(at);
                    if power == Power::Saver && entry.size > LARGE {
                        tokio::time::sleep(Duration::from_millis(4)).await;
                    }
                }
            }
            out.flush().await?;
            out.sync_all().await?;
            drop(out);
            if hasher.finalize().to_hex().as_str() != entry.hash {
                root.discard(&part)?;
                bail!("The file changed or failed verification. Retrying from the beginning.");
            }
        }
        self.authorize(peer, &local.id)?;
        let local = local.clone();
        let rules = rules.to_owned();
        spawn_blocking(move || {
            let result = local.apply(entry, &rules, need.then_some(part.as_str()));
            if need && result.is_ok() {
                let _ = root.discard(&part);
            }
            result
        })
        .await?
    }
}
