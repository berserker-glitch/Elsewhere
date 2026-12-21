use crate::{
    disk::{self, PRIVATE, Root},
    local::Local,
    model::*,
};
use anyhow::{Context, Result, ensure};
use cap_std::fs::Metadata;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

#[derive(Default)]
struct Changes {
    count: usize,
    single: String,
}

impl Changes {
    fn record(&mut self, verb: &str, path: &str) {
        self.count += 1;
        if self.count == 1 {
            self.single = format!("{verb} {path}");
        }
    }
}

impl Local {
    // Call with gate held. A change is indexed at most once, including when a
    // watcher observes our own atomic replacement.
    pub(crate) fn observe(
        &self,
        root: &Root,
        path: &str,
        meta: Option<&Metadata>,
        force: bool,
    ) -> Result<bool> {
        let prior = self.db.get(&self.id, path)?;
        let hidden = prior.is_some() && self.db.is_hidden(&self.id, path)?;
        let (kind, size, modified, hash) = match meta {
            Some(m) if m.is_dir() => (Kind::Directory, 0, 0, String::new()),
            Some(m) if m.is_file() => {
                let modified = disk::stamp(m)?;
                if !force
                    && !hidden
                    && prior.as_ref().is_some_and(|p| {
                        p.entry.kind == Kind::File
                            && p.entry.size == m.len()
                            && p.modified == modified
                    })
                {
                    return Ok(false);
                }
                let hash = root
                    .hash(path)
                    .with_context(|| format!("Unable to read “{path}”"))?;
                let after = root
                    .meta(path)?
                    .context("The source changed during indexing.")?;
                ensure!(
                    after.is_file() && m.len() == after.len() && disk::stamp(&after)? == modified,
                    "The file “{path}” is being written. Retrying."
                );
                (Kind::File, m.len(), modified, hash)
            }
            Some(_) => return Ok(false),
            None if prior.is_some() => (Kind::Deleted, 0, 0, String::new()),
            None => return Ok(false),
        };
        let mut entry = Entry {
            path: path.into(),
            kind,
            size,
            hash,
            clock: prior
                .as_ref()
                .map(|p| p.entry.clock.clone())
                .unwrap_or_default(),
        };
        let unchanged = prior.as_ref().is_some_and(|p| p.entry.same_bytes(&entry));
        if unchanged && !hidden {
            if prior.is_some_and(|p| p.modified != modified) {
                self.db.touch(&self.id, path, modified)?;
            }
            return Ok(false);
        }
        if kind != Kind::Deleted {
            self.db.check_name(&self.id, path)?;
        }
        if !unchanged {
            entry.clock.tick(&self.me)?;
        }
        self.db.put(&self.id, &entry, modified, false)?;
        Ok(true)
    }

    fn full(&self, root: &Root, changes: &mut Changes) -> Result<()> {
        let text = root.read_rules()?;
        let mut rules = disk::Filters::new(&text)?;
        let rules_meta = root.meta(".ignore")?;
        let changed = self.observe(root, ".ignore", rules_meta.as_ref(), true)?;
        let entry = self.db.get(&self.id, ".ignore")?.map(|i| i.entry);
        if changed || self.state.lock().rules.text != text {
            self.db.rewind(&self.id)?;
        }
        if let Some(e) = entry.as_ref().filter(|e| e.kind == Kind::File) {
            ensure!(
                e.hash == blake3::hash(text.as_bytes()).to_hex().as_str(),
                "The .ignore file is changing."
            );
        }
        if changed {
            changes.record(
                if rules_meta.is_some() {
                    "Updated"
                } else {
                    "Deleted"
                },
                ".ignore",
            );
        }
        self.db.begin_scan(&self.id)?;
        let mut reported = Instant::now();
        let skipped = root.walk(
            &mut rules,
            |checked| {
                ensure!(self.available(), "Workspace paused.");
                if reported.elapsed() >= Duration::from_secs(1) {
                    self.state.lock().scan_checked = checked;
                    self.signals.ui();
                    reported = Instant::now();
                }
                Ok(())
            },
            |p, m| {
                if p != ".ignore" {
                    self.db.mark_seen(&self.id, p)?;
                    if self.observe(root, p, Some(m), false)? {
                        changes.record("Indexed", p);
                    }
                }
                Ok(())
            },
        )?;
        // No delete is inferred until traversal has completed and the original
        // root marker is still present. Exclusions never act like deletions.
        root.verify(&self.marker)?;
        ensure!(
            root.read_rules()? == text,
            "The .ignore file changed. Retrying."
        );
        let mut last = 0;
        loop {
            ensure!(self.available(), "Workspace paused.");
            let batch = self.db.unseen(&self.id, last, 512)?;
            if batch.is_empty() {
                break;
            }
            let mut hide = Vec::new();
            for (old, hidden) in batch {
                last = old.seq;
                let p = &old.entry.path;
                if rules.excluded(p, old.entry.kind == Kind::Directory) {
                    if !hidden {
                        hide.push(old.seq);
                    }
                } else if hidden {
                    self.db.forget_hidden(&self.id, p)?;
                } else if old.entry.kind != Kind::Deleted && root.meta(p)?.is_some() {
                    // A concurrent creation or a skipped special object is not a delete.
                    self.db.mark_seen(&self.id, p)?;
                }
            }
            self.db.hide_batch(&self.id, &hide)?;
        }
        self.db.remember_git_filters(&self.id, rules.git_digest())?;
        let pending = self.db.removal_summary(&self.id)?;
        let mut state = self.state.lock();
        let was_approved = state.approved.take().as_deref() == Some(&pending.token);
        state.skipped = skipped;
        state.matcher = Some(Arc::new(rules));
        state.rules = Rules { entry, text };
        if changed {
            state.review = None;
        }
        if pending.count >= DELETE_LIMIT && !was_approved {
            let notify = state
                .deletions
                .as_ref()
                .is_none_or(|d| d.token != pending.token);
            let message = format!("{} deletions are on hold.", pending.count);
            state.deletions = Some(pending);
            state.ready = false;
            drop(state);
            if notify {
                self.log("warning", &message);
                self.signals.alert("Review deletions", &message);
            }
            return Ok(());
        }
        state.deletions = None;
        drop(state);
        loop {
            let batch = self.db.pending_removals(&self.id, 256)?;
            if batch.is_empty() {
                break;
            }
            root.verify(&self.marker)?;
            for prev in batch {
                let p = &prev.entry.path;
                if root.meta(p)?.is_none() && self.observe(root, p, None, false)? {
                    changes.record("Deleted", p);
                }
                self.db.mark_seen(&self.id, p)?;
            }
        }
        Ok(())
    }

    fn scan(&self, paths: Option<BTreeSet<String>>) -> Result<()> {
        let _guard = self.gate.lock();
        if !self.available() {
            return Ok(());
        }
        let root = self.root()?;
        let existing = self.state.lock().rules.clone();
        let full = paths.is_none()
            || !self.ready()
            || root.read_rules()? != existing.text
            || paths.as_ref().is_some_and(|p| {
                p.len() >= DELETE_LIMIT
                    || p.contains(".ignore")
                    || p.iter().any(|name| disk::is_gitignore(name))
            });
        let mut changes = Changes::default();
        let mut rescan = full;
        if !full && let Some(paths) = paths {
            let filters = self
                .state
                .lock()
                .matcher
                .clone()
                .context("Workspace rules are not ready.")?;
            for path in paths {
                let meta = root.meta(&path)?;
                let directory = meta.as_ref().is_some_and(|m| m.is_dir());
                if filters.excluded(&path, directory) {
                    continue;
                }
                disk::validate_path(&path)?;
                if directory || meta.is_none() {
                    // A directory event may stand for an entire moved tree.
                    if meta.is_some() || self.db.get(&self.id, &path)?.is_some() {
                        rescan = true;
                    }
                    continue;
                }
                if self.observe(&root, &path, meta.as_ref(), true)? {
                    changes.record("Updated", &path);
                }
            }
        }
        if rescan {
            {
                let mut state = self.state.lock();
                state.scanning = true;
                state.scan_checked = 0;
                state.ready = false;
            }
            self.signals.ui();
            self.full(&root, &mut changes)?;
        }
        let mut state = self.state.lock();
        state.scanning = false;
        state.fault = None;
        state.ready = state.deletions.is_none() && self.available();
        drop(state);
        if changes.count > 0 {
            let msg = if changes.count == 1 {
                changes.single
            } else {
                format!("Indexed {} changes", changes.count)
            };
            self.log("local", &msg);
        }
        if changes.count > 0 || rescan {
            self.signals.changed();
        }
        Ok(())
    }

    fn watcher(
        &self,
        tx: mpsc::Sender<Vec<PathBuf>>,
        overflow: Arc<AtomicBool>,
    ) -> Result<RecommendedWatcher> {
        let mut watcher = RecommendedWatcher::new(
            move |r: notify::Result<Event>| {
                let paths = match r {
                    Ok(e) if e.need_rescan() => vec![],
                    Ok(e) if matches!(e.kind, EventKind::Access(_)) => return,
                    Ok(e) => e.paths,
                    Err(_) => vec![],
                };
                if tx.try_send(paths).is_err() {
                    overflow.store(true, Ordering::Relaxed);
                }
            },
            Config::default().with_follow_symlinks(false),
        )?;
        watcher.watch(&self.root, RecursiveMode::Recursive)?;
        Ok(watcher)
    }

    fn add_paths(&self, set: &mut BTreeSet<String>, paths: Vec<PathBuf>) -> bool {
        if paths.is_empty() {
            return true;
        }
        let filters = self.state.lock().matcher.clone();
        for path in paths {
            let rel = path
                .strip_prefix(&self.root)
                .or_else(|_| path.strip_prefix(Path::new(&disk::display_path(&self.root))));
            let Ok(rel) = rel else { return true };
            let Some(raw) = rel.to_str() else { return true };
            if raw.is_empty() {
                return true;
            }
            let name = if cfg!(windows) {
                raw.replace('\\', "/")
            } else {
                raw.to_owned()
            };
            if name.split('/').any(|n| n.eq_ignore_ascii_case(PRIVATE)) {
                if name == ".elsewhere/workspace" || name == ".elsewhere" {
                    return true;
                }
                continue;
            }
            // Drop bursts of events from ignored subtrees before they reach
            // the overflow threshold. Rules files themselves must trigger a recheck.
            if !disk::is_gitignore(&name)
                && filters.as_ref().is_some_and(|f| f.excluded(&name, false))
            {
                continue;
            }
            set.insert(name);
            if set.len() > 512 {
                return true;
            }
        }
        false
    }

    pub async fn monitor(self: Arc<Self>) {
        let (tx, mut rx) = mpsc::channel(1024);
        let overflow = Arc::new(AtomicBool::new(false));
        let mut watcher = None;
        let mut next = Some(None);
        let mut last_check = tokio::time::Instant::now();
        loop {
            if self.cancelled.is_cancelled() {
                break;
            }
            if self.available() && watcher.is_none() {
                let made = self.watcher(tx.clone(), overflow.clone());
                self.state.lock().warning = made
                    .as_ref()
                    .err()
                    .map(|e| format!("Watcher unavailable. Checking every 30 seconds. {e}"));
                watcher = made.ok();
            }
            if let Some(paths) = next.take() {
                if paths.is_none() {
                    last_check = tokio::time::Instant::now();
                }
                let this = self.clone();
                let result = tokio::task::spawn_blocking(move || this.scan(paths)).await;
                if let Err(e) = result.map_err(anyhow::Error::from).and_then(|r| r)
                    && self.available()
                {
                    self.fail(format!("{e:#}"));
                    watcher = None;
                }
            }
            if !self.available() {
                watcher = None;
                tokio::select! {
                    _=self.cancelled.cancelled()=>break,
                    _=self.reset.notified()=>{next=Some(None);}
                }
                continue;
            }
            let secs = if self.state.lock().fault.is_some() {
                5
            } else if watcher.is_none() {
                30
            } else {
                1800
            };
            tokio::select! {
                _=self.cancelled.cancelled()=>break,
                _=self.reset.notified()=> {next=Some(None);}
                _=tokio::time::sleep_until(last_check+Duration::from_secs(secs))=>{next=Some(None);}
                Some(batch)=rx.recv()=> {
                    let mut files=BTreeSet::new();
                    let mut full=self.add_paths(&mut files,batch);
                    if full || !files.is_empty() { tokio::time::sleep(Duration::from_millis(75)).await; }
                    while let Ok(batch)=rx.try_recv() {
                        if !full {full=self.add_paths(&mut files,batch);}
                    }
                    if full || overflow.swap(false,Ordering::Relaxed) {next=Some(None);}
                    else if !files.is_empty() {next=Some(Some(files));}
                }
            }
        }
    }
}
