use crate::{
    disk::{self, Root},
    local::{Local, RuleReview},
    model::*,
};
use anyhow::{Context, Result, bail, ensure};
use std::io::Read;

// Textareas normalize CRLF to LF. Compare logical lines so identical rules
// copied between Windows and Unix do not trigger an unnecessary review.
fn exclusions_only(previous: &str, updated: &str) -> bool {
    let mut lines = updated.lines();
    previous.lines().all(|line| lines.next() == Some(line))
        && lines.all(|line| !line.trim_start().starts_with('!'))
}

impl Local {
    pub fn rules(&self) -> Rules {
        self.state.lock().rules.clone()
    }

    pub fn save_rules(&self, text: &str, original: Option<&str>) -> Result<()> {
        let _guard = self.gate.lock();
        let root = self.root()?;
        disk::filter(text)?;
        let old = root.read_rules()?;
        ensure!(
            original.is_none_or(|previous| previous == old),
            "The .ignore file changed. Review the latest rules before saving."
        );
        if old == text {
            return Ok(());
        }
        let part = root.stage(text.as_bytes())?;
        root.install(&part, ".ignore", true)?;
        self.state.lock().ready = false;
        self.request_scan();
        Ok(())
    }

    fn install_rules(&self, root: &Root, previous: &Rules, chosen: &Rules) -> Result<()> {
        ensure!(
            root.read_rules()? == previous.text,
            "Rules changed locally. Review again."
        );
        let entry = chosen.entry.as_ref().context("Missing rule history.")?;
        let modified = if entry.kind == Kind::Deleted {
            root.remove(".ignore")?;
            0
        } else {
            let part = root.stage(chosen.text.as_bytes())?;
            root.install(&part, ".ignore", true)?
        };
        self.db.put(&self.id, entry, modified, false)?;
        self.db.rewind(&self.id)?;
        let mut s = self.state.lock();
        s.ready = false;
        s.review = None;
        s.rules = chosen.clone();
        drop(s);
        self.request_scan();
        self.signals.changed();
        Ok(())
    }

    pub fn resolve_rules(&self, accept: bool) -> Result<()> {
        let _guard = self.gate.lock();
        let root = self.root()?;
        let review = self
            .state
            .lock()
            .review
            .clone()
            .context("This rule change has already been resolved.")?;
        ensure!(
            self.rules() == review.local,
            "Local rules changed. Review the latest copy."
        );
        let mut chosen = if accept {
            review.remote.clone()
        } else {
            review.local.clone()
        };
        let mut clock = Clock::default();
        for r in [&review.local.entry, &review.remote.entry]
            .into_iter()
            .flatten()
        {
            clock.merge(&r.clock);
        }
        clock.tick(&self.me)?;
        let entry = chosen.entry.get_or_insert_with(|| Entry {
            kind: Kind::Deleted,
            path: ".ignore".into(),
            size: 0,
            hash: String::new(),
            clock: Clock::default(),
        });
        entry.clock = clock;
        self.install_rules(&root, &review.local, &chosen)
    }

    /// Exchange filters before requesting or exposing any file lists. Only a
    /// strictly more restrictive append can be adopted without local review.
    pub fn reconcile_rules(&self, peer: &str, remote: &Rules) -> Result<bool> {
        let _guard = self.gate.lock();
        if !self.ready() || self.state.lock().review.is_some() {
            return Ok(false);
        }
        let local = self.rules();
        if &local == remote {
            return Ok(true);
        }
        let Some(theirs) = &remote.entry else {
            ensure!(remote.text.is_empty(), "Unversioned rule contents.");
            return Ok(local.text.is_empty());
        };
        theirs.validate()?;
        ensure!(
            theirs.path == ".ignore"
                && theirs.kind != Kind::Directory
                && ((theirs.kind == Kind::File
                    && theirs.size == remote.text.len() as u64
                    && theirs.hash == blake3::hash(remote.text.as_bytes()).to_hex().as_str())
                    || (theirs.kind == Kind::Deleted && remote.text.is_empty())),
            "Invalid rule version."
        );
        disk::filter(&remote.text)?;
        let ours = local.entry.as_ref();
        if ours.is_some_and(|e| e.clock.sees(&theirs.clock)) {
            return Ok(local.text == remote.text);
        }
        let concurrent = ours.is_some_and(|e| !theirs.clock.sees(&e.clock));
        let only_excludes = exclusions_only(&local.text, &remote.text);
        if local.text == remote.text || (!concurrent && (only_excludes || local.text.is_empty())) {
            let mut next = remote.clone();
            if let (Some(out), Some(old)) = (&mut next.entry, ours) {
                out.clock.merge(&old.clock);
                if local.text == remote.text
                    && old.kind == Kind::File
                    && out.kind == Kind::Deleted
                    && concurrent
                {
                    out.kind = Kind::File;
                    out.hash = old.hash.clone();
                }
            }
            self.install_rules(&self.root()?, &local, &next)?;
            self.log("received", "Received workspace ignore rules");
        } else {
            self.state.lock().review = Some(RuleReview {
                peer: peer.into(),
                local,
                remote: remote.clone(),
            });
            self.log(
                "warning",
                "Review incoming .ignore rules before sharing newly included files.",
            );
            self.signals.alert(
                "Review ignore rules",
                "A change may make additional files available to other devices.",
            );
            self.signals.ui();
        }
        Ok(false)
    }

    pub fn read_small(&self, root: &Root, entry: &Entry) -> Result<Vec<u8>> {
        let mut buf = Vec::with_capacity(entry.size as usize);
        root.regular(&entry.path)?
            .take(entry.size + 1)
            .read_to_end(&mut buf)?;
        ensure!(
            buf.len() as u64 == entry.size && blake3::hash(&buf).to_hex().as_str() == entry.hash,
            "Source changed during transfer."
        );
        Ok(buf)
    }

    pub fn needs(&self, entry: &Entry) -> Result<bool> {
        entry.validate()?;
        self.check_included(&entry.path, entry.kind == Kind::Directory)?;
        let old = self.db.get(&self.id, &entry.path)?;
        Ok(entry.kind == Kind::File
            && old.is_none_or(|i| !i.entry.clock.sees(&entry.clock) && !i.entry.same_bytes(entry)))
    }

    pub fn apply(
        &self,
        mut remote: Entry,
        fingerprint: &str,
        staged: Option<&str>,
    ) -> Result<bool> {
        let _guard = self.gate.lock();
        remote.validate()?;
        let root = self.checked(fingerprint)?;
        self.check_included(&remote.path, remote.kind == Kind::Directory)?;
        let path = remote.path.clone();
        let before = self.db.get(&self.id, &path)?;
        if before
            .as_ref()
            .is_some_and(|p| p.entry.clock.sees(&remote.clock))
        {
            return Ok(false);
        }
        self.db.check_name(&self.id, &path)?;
        let actual = root.meta(&path)?;
        if actual.is_none()
            && before
                .as_ref()
                .is_some_and(|p| p.entry.kind != Kind::Deleted)
        {
            self.request_scan();
            bail!("A local deletion needs to be indexed first.");
        }
        if actual.is_some() {
            // The watcher may be behind an editor. Read the current bytes
            // before replacing a different version on the destination.
            let force = before.as_ref().is_none_or(|v| !v.entry.same_bytes(&remote));
            self.observe(&root, &path, actual.as_ref(), force)?;
        }
        let prior = self.db.get(&self.id, &path)?;
        if let Some(Indexed {
            entry: old,
            modified,
            ..
        }) = &prior
        {
            if old.clock.sees(&remote.clock) {
                return Ok(false);
            }
            let concurrent = !remote.clock.sees(&old.clock);
            remote.clock.merge(&old.clock);
            if old.same_bytes(&remote) {
                self.db.put(&self.id, &remote, *modified, false)?;
                return Ok(true);
            }
            if old.kind != Kind::Deleted && remote.kind != Kind::Deleted && old.kind != remote.kind
            {
                bail!("A file and folder are both named “{path}”. Rename one to continue.");
            }
            if concurrent {
                // Concurrent edits choose the same primary version everywhere.
                // Preserve the other as an ordinary, independently synced file.
                let keep_local = match (old.kind, remote.kind) {
                    (Kind::Deleted, _) => false,
                    (_, Kind::Deleted) => true,
                    _ => old.hash > remote.hash,
                };
                if remote.kind == Kind::File && old.kind == Kind::File {
                    let copy = if keep_local {
                        root.conflict(&remote, Some(staged.context("Missing conflict bytes.")?))?
                    } else {
                        root.conflict(old, None)?
                    };
                    self.log(
                        "conflict",
                        &format!("Kept both copies of {path}. The second is {copy}."),
                    );
                    self.signals.alert(
                        "Two versions kept",
                        "Review the conflict copy in your workspace.",
                    );
                    self.request_scan();
                } else {
                    self.log(
                        "conflict",
                        &format!("Kept the edit to {path} made during a deletion."),
                    );
                }
                if keep_local {
                    let mut result = old.clone();
                    result.clock = remote.clock;
                    self.db.put(&self.id, &result, *modified, false)?;
                    return Ok(true);
                }
            }
        }
        root.verify(&self.marker)?;
        let modified = match remote.kind {
            Kind::Deleted => {
                root.remove(&path)?;
                0
            }
            Kind::Directory => {
                root.ensure_directory(&path)?;
                0
            }
            Kind::File => {
                let part =
                    staged.context("The destination changed. Fetching the new version again.")?;
                root.install(part, &path, actual.is_some())?
            }
        };
        self.db.put(&self.id, &remote, modified, false)?;
        if disk::is_gitignore(&path) {
            self.request_scan();
        }
        Ok(true)
    }
}
