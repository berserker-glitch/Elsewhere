use crate::model::{Entry, MAX_RULES, now};
use anyhow::{Context, Result, bail, ensure};
use cap_std::{
    ambient_authority,
    fs::{Dir, Metadata, OpenOptions},
};
use ignore::gitignore::{Gitignore, GitignoreBuilder, Glob};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use uuid::Uuid;

pub(crate) const PRIVATE: &str = ".elsewhere";
pub(crate) fn is_gitignore(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    if cfg!(any(windows, target_os = "macos")) {
        name.eq_ignore_ascii_case(".gitignore")
    } else {
        name == ".gitignore"
    }
}
const MARKER: &str = ".elsewhere/workspace";
pub(crate) const RECOVERY: &str = ".elsewhere/recovery";
const PARTS: &str = ".elsewhere/partial";

/// Our wire format contains relative, forward-slash paths that can be
/// represented on the three desktop platforms. Never map a remote root.
pub(crate) fn validate_path(path: &str) -> Result<()> {
    ensure!(!path.is_empty() && path.len() <= 8192, "Invalid file path.");
    for name in path.split('/') {
        let reserved = name
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        let device = matches!(
            reserved.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|p| {
            reserved.strip_prefix(p).is_some_and(|v| {
                matches!(
                    v,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
        ensure!(
            !name.is_empty()
                && name.len() <= 255
                && !name.ends_with([' ', '.'])
                && !name.eq_ignore_ascii_case(PRIVATE)
                && !device
                && !name
                    .chars()
                    .any(|c| c.is_control() || "\\:<>\"|?*".contains(c)),
            "“{path}” cannot be safely represented on all computers. Rename it to continue."
        );
    }
    ensure!(
        path == ".ignore" || !path.eq_ignore_ascii_case(".ignore"),
        "Use lowercase .ignore for workspace rules."
    );
    Ok(())
}

pub(crate) fn filter(text: &str) -> Result<Gitignore> {
    compile_rules(".ignore", text)
}

fn compile_rules(source: &str, text: &str) -> Result<Gitignore> {
    ensure!(
        text.len() <= MAX_RULES && !text.contains('\0'),
        "Use a UTF-8 {source} file of at most 64 KB."
    );
    let mut builder = GitignoreBuilder::new("");
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        builder
            .add_line(Some(source.into()), line)
            .with_context(|| format!("Invalid {source} rule on line {}", i + 1))?;
    }
    Ok(builder.build()?)
}

fn matching_rule<'a>(rules: &'a Gitignore, path: &str, directory: bool) -> Option<&'a Glob> {
    if path == ".ignore" || rules.is_empty() {
        return None;
    }
    // Pruned parents cannot be re-included by a rule matching only a child.
    for (i, _) in path.match_indices('/') {
        if let ignore::Match::Ignore(g) = rules.matched(&path[..i], true) {
            return Some(g);
        }
    }
    rules.matched(path, directory).inner().copied()
}

/// Index matchers by their containing directory. Never consult global Git
/// configuration or any ancestor of the selected workspace.
pub(crate) struct Filters {
    shared: Gitignore,
    git: BTreeMap<String, (Gitignore, blake3::Hash)>,
}

impl Filters {
    /// Include the directory as well as the contents. Moving a rules file
    /// changes its scope even if the pattern text is identical.
    pub fn git_digest(&self) -> blake3::Hash {
        let mut hash = blake3::Hasher::new();
        for (parent, (_, contents)) in &self.git {
            hash.update(parent.as_bytes())
                .update(&[0])
                .update(contents.as_bytes());
        }
        hash.finalize()
    }

    pub fn new(text: &str) -> Result<Self> {
        Ok(Self {
            shared: filter(text)?,
            git: BTreeMap::new(),
        })
    }

    fn add_git(&mut self, parent: &str, text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let source = if parent.is_empty() {
            ".gitignore".into()
        } else {
            format!("{parent}/.gitignore")
        };
        let matcher = compile_rules(&source, text)?;
        self.git
            .insert(parent.to_owned(), (matcher, blake3::hash(text.as_bytes())));
        Ok(())
    }

    fn git_rule(&self, path: &str, directory: bool) -> Option<&Glob> {
        if self.git.is_empty() {
            return None;
        }
        for (i, _) in path.rmatch_indices('/') {
            if let Some((rules, _)) = self.git.get(&path[..i])
                && let Some(pattern) = rules.matched(&path[i + 1..], directory).inner()
            {
                return Some(*pattern);
            }
        }
        self.git
            .get("")?
            .0
            .matched(path, directory)
            .inner()
            .copied()
    }

    // A nested whitelist can override a parent Git pattern but cannot
    // publish something explicitly excluded by the workspace.
    fn direct(&self, path: &str, directory: bool) -> Option<&Glob> {
        if path == ".ignore" {
            return None;
        }
        if let ignore::Match::Ignore(g) = self.shared.matched(path, directory) {
            return Some(g);
        }
        self.git_rule(path, directory).filter(|g| !g.is_whitelist())
    }

    pub fn excluded(&self, path: &str, directory: bool) -> bool {
        path.match_indices('/')
            .any(|(i, _)| self.direct(&path[..i], true).is_some())
            || self.direct(path, directory).is_some()
    }
}

#[test]
fn nested_filters_are_scoped_and_cannot_reopen_excluded_parents() -> Result<()> {
    let mut rules = Filters::new("private/\n")?;
    rules.add_git("", "*.tmp\ncache/\n")?;
    rules.add_git("app", "/dist/\n!keep.tmp\n!private/\n!cache/keep.tmp\n")?;
    assert!(rules.excluded("app/dist/file", false));
    assert!(!rules.excluded("app/nested/dist/file", false));
    assert!(!rules.excluded("sibling/dist/file", false));
    assert!(rules.excluded("sibling/keep.tmp", false));
    assert!(!rules.excluded("app/keep.tmp", false));
    assert!(rules.excluded("app/cache/keep.tmp", false));
    assert!(rules.excluded("app/private/file", false));
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct RuleMatch {
    pub excluded: bool,
    pub pattern: Option<String>,
    pub line: Option<usize>,
    pub source: Option<String>,
}

/// Test draft rules against a relative name without inspecting or changing any files.
pub fn test_rules(text: &str, input: &str) -> Result<RuleMatch> {
    let rules = filter(text)?;
    let normalized = input.replace('\\', "/");
    let directory = normalized.ends_with('/');
    let path = normalized.strip_suffix('/').unwrap_or(&normalized);
    ensure!(
        !path.starts_with('/') && !path.contains(':'),
        "Enter a path relative to the workspace."
    );
    validate_path(path)?;
    let matched = matching_rule(&rules, path, directory);
    let line = matched.and_then(|g| {
        text.lines()
            .enumerate()
            .filter(|(_, line)| line.trim_end_matches(' ') == g.original().trim_end_matches(' '))
            .map(|(i, _)| i + 1)
            .last()
    });
    Ok(RuleMatch {
        excluded: matched.is_some_and(|g| !g.is_whitelist()),
        pattern: matched.map(|g| g.original().to_owned()),
        line,
        source: matched.map(|_| ".ignore".to_owned()),
    })
}

fn link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

pub(crate) fn stamp(meta: &Metadata) -> Result<i64> {
    let t = meta.modified()?.into_std();
    Ok(match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_nanos()).unwrap_or(i64::MAX),
    })
}

pub(crate) fn canonical_folder(path: &Path) -> Result<PathBuf> {
    ensure!(
        path.is_absolute() && path.is_dir(),
        "Choose an existing local folder."
    );
    let p = path
        .canonicalize()
        .context("Unable to access that folder.")?;
    ensure!(
        p.parent().is_some() && p.to_str().is_some(),
        "Choose a folder below the drive root with a UTF-8 name."
    );
    Ok(p)
}

pub(crate) fn display_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    #[cfg(windows)]
    if let Some(path) = s.strip_prefix(r"\\?\") {
        return path
            .strip_prefix("UNC\\")
            .map(|p| format!(r"\\{p}"))
            .unwrap_or_else(|| path.to_owned());
    }
    s.into_owned()
}

pub(crate) fn overlaps(left: &Path, right: &Path) -> bool {
    if left.starts_with(right) || right.starts_with(left) {
        return true;
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        let a = PathBuf::from(left.to_string_lossy().to_lowercase());
        let b = PathBuf::from(right.to_string_lossy().to_lowercase());
        a.starts_with(&b) || b.starts_with(&a)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    false
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub path: String,
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub skipped_sample: Vec<SkippedEntry>,
    pub rules: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkippedEntry {
    pub path: String,
    pub reason: String,
    pub source: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Skipped {
    pub count: u64,
    pub sample: Vec<SkippedEntry>,
}

pub(crate) struct Root {
    dir: Dir,
}

impl Root {
    fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            dir: Dir::open_ambient_dir(path, ambient_authority())
                .context("Folder unavailable. Reconnect the drive or restore the folder.")?,
        })
    }

    pub fn bind(path: &Path, marker: &str) -> Result<Self> {
        let root = Self::open(path)?;
        filter(&root.read_rules()?)?;
        if root.meta(PRIVATE)?.is_some() {
            ensure!(
                root.meta(MARKER)?.is_none() && root.meta(".elsewhere/detached")?.is_some(),
                "This folder already has an Elsewhere binding. Choose another folder."
            );
        } else {
            root.dir.create_dir(PRIVATE)?;
        }
        for p in [PARTS, RECOVERY] {
            if let Some(m) = root.meta(p)? {
                ensure!(m.is_dir(), "Invalid workspace metadata.");
            } else {
                root.dir.create_dir(p)?;
            }
        }
        root.exclusive(MARKER, marker.as_bytes())?;
        Ok(root)
    }

    pub fn checked(path: &Path, marker: &str) -> Result<Self> {
        let root = Self::open(path)?;
        root.verify(marker)?;
        Ok(root)
    }

    pub fn verify(&self, marker: &str) -> Result<()> {
        ensure!(
            self.meta(MARKER)?
                .is_some_and(|m| m.is_file() && m.len() == marker.len() as u64)
                && self.dir.read(MARKER)? == marker.as_bytes(),
            "Folder identity missing or changed. Sync is paused to protect your files."
        );
        Ok(())
    }

    pub fn detach(&self, marker: &str) -> Result<()> {
        self.verify(marker)?;
        self.dir.rename(MARKER, &self.dir, ".elsewhere/detached")?;
        Ok(())
    }

    /// Verify every existing ancestor, including the last component.
    /// All subsequent IO is relative to a capability-scoped directory handle.
    pub fn meta(&self, path: &str) -> Result<Option<Metadata>> {
        for end in path
            .match_indices('/')
            .map(|(i, _)| i)
            .chain(std::iter::once(path.len()))
        {
            let prefix = &path[..end];
            let m = match self.dir.symlink_metadata(prefix) {
                Ok(m) => m,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e).with_context(|| format!("Cannot inspect {prefix}")),
            };
            ensure!(!link(&m), "Skipped link or junction “{prefix}”.");
            if end == path.len() {
                return Ok(Some(m));
            }
            ensure!(m.is_dir(), "A file is in the way at “{prefix}”.");
        }
        Ok(None)
    }

    pub fn read_rules(&self) -> Result<String> {
        self.read_filter(".ignore")
    }

    fn read_filter(&self, path: &str) -> Result<String> {
        let Some(m) = self.meta(path)? else {
            return Ok(String::new());
        };
        ensure!(
            m.is_file() && m.len() <= MAX_RULES as u64,
            "Use a regular {path} file up to 64 KB."
        );
        let mut text = String::new();
        self.dir
            .open(path)?
            .take(MAX_RULES as u64 + 1)
            .read_to_string(&mut text)
            .with_context(|| format!("{path} must contain UTF-8 text."))?;
        ensure!(
            text.len() <= MAX_RULES,
            "Use a regular {path} file up to 64 KB."
        );
        Ok(text)
    }

    fn load_git(&self, filters: &mut Filters, parent: &str) -> Result<()> {
        let name = if parent.is_empty() {
            ".gitignore".into()
        } else {
            format!("{parent}/.gitignore")
        };
        // Avoid checking every ancestor separately in the common case where
        // this directory has no rules. Never follow a linked rules file.
        match self.dir.symlink_metadata(&name) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).with_context(|| format!("Cannot inspect {name}")),
            Ok(m) if link(&m) || m.is_dir() => Ok(()),
            Ok(_) => filters.add_git(parent, &self.read_filter(&name)?),
        }
    }

    // A large initial index may take minutes. Don't expose a snapshot made
    // with an older version of a rule file that changed during that walk.
    fn verify_git(&self, rules: &Filters) -> Result<()> {
        for (parent, (_, expected)) in &rules.git {
            let name = if parent.is_empty() {
                ".gitignore".into()
            } else {
                format!("{parent}/.gitignore")
            };
            ensure!(
                blake3::hash(self.read_filter(&name)?.as_bytes()) == *expected,
                "{name} changed during the scan. Check the folder again."
            );
        }
        Ok(())
    }

    /// Look only along this relative path. A hypothetical path may not exist.
    pub fn test_path(&self, draft: &str, input: &str) -> Result<RuleMatch> {
        let shared = test_rules(draft, input)?;
        if shared.excluded || input == ".ignore" {
            return Ok(shared);
        }
        let normalized = input.replace('\\', "/");
        let path = normalized.trim_end_matches('/');
        let mut rules = Filters::new("")?;
        self.load_git(&mut rules, "")?;
        for end in path
            .match_indices('/')
            .map(|(i, _)| i)
            .chain(std::iter::once(path.len()))
        {
            let parent = &path[..end];
            let directory = end < path.len() || normalized.ends_with('/');
            if let Some(g) = rules.git_rule(parent, directory)
                && (!g.is_whitelist() || end == path.len())
            {
                return Ok(RuleMatch {
                    excluded: !g.is_whitelist(),
                    source: g.from().map(|p| p.to_string_lossy().into_owned()),
                    pattern: Some(g.original().to_owned()),
                    line: None,
                });
            }
            if end < path.len() && self.meta(parent)?.is_some_and(|m| m.is_dir()) {
                self.load_git(&mut rules, parent)?;
            }
        }
        Ok(shared)
    }

    fn exclusive(&self, path: &str, bytes: &[u8]) -> Result<()> {
        let mut file = self
            .dir
            .open_with(path, OpenOptions::new().create_new(true).write(true))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    }

    pub fn regular(&self, path: &str) -> Result<File> {
        ensure!(
            self.meta(path)?.is_some_and(|m| m.is_file()),
            "The file “{path}” is no longer available."
        );
        Ok(self.dir.open(path)?.into_std())
    }

    pub fn hash(&self, path: &str) -> Result<String> {
        let mut hasher = blake3::Hasher::new();
        hasher.update_reader(self.regular(path)?)?;
        Ok(hasher.finalize().to_hex().to_string())
    }

    pub fn preview(path: &Path, progress: impl FnMut(u64) -> Result<()>) -> Result<Preview> {
        let root = Root::open(path)?;
        ensure!(
            root.meta(PRIVATE)?.is_none()
                || (root.meta(MARKER)?.is_none() && root.meta(".elsewhere/detached")?.is_some()),
            "This folder is already bound, or contains a reserved .elsewhere directory."
        );
        let mut report = Preview {
            path: display_path(path),
            rules: root.read_rules()?,
            ..Default::default()
        };
        let mut filters = Filters::new(&report.rules)?;
        let skipped = root.walk(&mut filters, progress, |_, m| {
            if m.is_dir() {
                report.folders += 1;
            } else {
                report.files += 1;
                report.bytes += m.len();
            }
            Ok(())
        })?;
        report.skipped = skipped.count;
        report.skipped_sample = skipped.sample;
        Ok(report)
    }

    pub fn walk(
        &self,
        rules: &mut Filters,
        mut progress: impl FnMut(u64) -> Result<()>,
        mut visit: impl FnMut(&str, &Metadata) -> Result<()>,
    ) -> Result<Skipped> {
        let mut checked = 0;
        let mut stack = vec![String::new()];
        let mut skipped = Skipped::default();
        while let Some(parent) = stack.pop() {
            self.load_git(rules, &parent)?;
            let dir = if parent.is_empty() { "." } else { &parent };
            for e in self.dir.read_dir(dir)? {
                let e = e?;
                let name = e
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("A filename is not UTF-8."))?;
                if name.eq_ignore_ascii_case(PRIVATE) {
                    continue;
                }
                let path = if parent.is_empty() {
                    name
                } else {
                    format!("{parent}/{name}")
                };
                let meta = match e.metadata() {
                    Ok(m) => m,
                    Err(e) if e.kind() == ErrorKind::NotFound => continue,
                    Err(e) => return Err(e.into()),
                };
                // Ignored entries also take time to inspect and must remain cancellable.
                checked += 1;
                progress(checked)?;
                let mut source = None;
                let reason = if link(&meta) {
                    Some("Link or junction")
                } else if !meta.is_dir() && !meta.is_file() {
                    Some("Unsupported file type")
                } else {
                    rules.direct(&path, meta.is_dir()).map(|g| {
                        source = g.from();
                        g.original()
                    })
                };
                if let Some(reason) = reason {
                    skipped.count += 1;
                    // Keep snapshots bounded even when an ignored directory contains millions of files.
                    if skipped.sample.len() < 8 {
                        let name = if meta.is_dir() {
                            format!("{path}/")
                        } else {
                            path
                        };
                        skipped.sample.push(SkippedEntry {
                            path: name,
                            source: source.map(|p| p.to_string_lossy().into_owned()),
                            reason: reason.chars().take(256).collect(),
                        });
                    }
                    continue;
                }
                validate_path(&path)?;
                visit(&path, &meta)?;
                if meta.is_dir() {
                    stack.push(path);
                }
            }
        }
        self.verify_git(rules)?;
        Ok(skipped)
    }

    pub fn partial(entry: &Entry) -> String {
        let key = blake3::hash(format!("{}:{}", entry.path, entry.hash).as_bytes());
        format!("{PARTS}/{key}.part")
    }

    pub fn open_part(&self, part: &str, length: u64) -> Result<(File, u64)> {
        ensure!(
            self.meta(PARTS)?.is_some_and(|m| m.is_dir()),
            "Missing staging directory."
        );
        if let Some(m) = self.meta(part)? {
            ensure!(m.is_file(), "Invalid staged file.");
            if m.len() > length {
                self.dir.remove_file(part)?;
            }
        }
        let file = self
            .dir
            .open_with(part, OpenOptions::new().append(true).create(true))?
            .into_std();
        let len = file.metadata()?.len();
        Ok((file, len))
    }

    pub fn discard(&self, part: &str) -> Result<()> {
        match self.dir.remove_file(part) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn stage(&self, bytes: &[u8]) -> Result<String> {
        ensure!(
            self.meta(PARTS)?.is_some_and(|m| m.is_dir()),
            "Missing staging directory."
        );
        let path = format!("{PARTS}/{}.part", Uuid::new_v4());
        self.exclusive(&path, bytes)?;
        Ok(path)
    }

    fn ensure_parents(&self, path: &str) -> Result<()> {
        if let Some((dir, _)) = path.rsplit_once('/') {
            if self.meta(dir)?.is_none() {
                self.dir.create_dir_all(dir)?;
            }
            ensure!(
                self.meta(dir)?.is_some_and(|m| m.is_dir()),
                "Cannot create {dir}."
            );
        }
        Ok(())
    }

    pub fn ensure_directory(&self, path: &str) -> Result<()> {
        validate_path(path)?;
        self.ensure_parents(path)?;
        if let Some(m) = self.meta(path)? {
            ensure!(m.is_dir(), "A regular file already exists at “{path}”.");
        } else {
            self.dir.create_dir(path)?;
        }
        Ok(())
    }

    /// Save the old inode before replacing it. On filesystems without hard
    /// links, copying must succeed before changing the live file.
    fn preserve(&self, path: &str) -> Result<()> {
        let dest = format!("{RECOVERY}/{}-{}/{path}", now(), Uuid::new_v4().simple());
        self.ensure_parents(&dest)?;
        if self.dir.hard_link(path, &self.dir, &dest).is_err() {
            self.dir.copy(path, &self.dir, &dest)?;
        }
        Ok(())
    }

    pub fn install(&self, part: &str, path: &str, replace: bool) -> Result<i64> {
        validate_path(path)?;
        self.ensure_parents(path)?;
        ensure!(
            self.meta(part)?.is_some_and(|m| m.is_file()),
            "Staged content is unavailable."
        );
        if let Some(old) = self.meta(path)? {
            ensure!(
                old.is_file() && replace,
                "A file or directory already exists at “{path}”."
            );
            self.preserve(path)?;
        }
        self.dir
            .rename(part, &self.dir, path)
            .with_context(|| format!("Could not replace “{path}”. Close it and retry."))?;
        stamp(&self.dir.metadata(path)?)
    }

    pub fn remove(&self, path: &str) -> Result<()> {
        validate_path(path)?;
        match self.meta(path)? {
            None => (),
            Some(m) if m.is_dir() => self.dir.remove_dir(path).with_context(|| {
                format!("“{path}” still has local files. They were left in place.")
            })?,
            Some(m) if m.is_file() => {
                self.preserve(path)?;
                self.dir.remove_file(path)?;
            }
            _ => bail!("Unsupported file type at “{path}”."),
        }
        Ok(())
    }

    pub fn conflict(&self, entry: &Entry, staged: Option<&str>) -> Result<String> {
        let (parent, name) = entry
            .path
            .rsplit_once('/')
            .map(|(p, n)| (format!("{p}/"), n))
            .unwrap_or((String::new(), &entry.path));
        let stem = Path::new(name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file");
        let ext = Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let suffix = if ext.is_empty() {
            String::new()
        } else {
            format!(".{ext}")
        };
        let base = format!("{} (conflict {})", stem, &entry.hash[..10]);
        for n in 0..100 {
            let counter = if n == 0 {
                String::new()
            } else {
                format!(" {n}")
            };
            let mut path = format!("{parent}{base}{counter}{suffix}");
            if validate_path(&path).is_err() {
                path = format!("{parent}conflict-{}{counter}", &entry.hash[..16]);
            }
            validate_path(&path)?;
            if let Some(m) = self.meta(&path)? {
                if m.is_file() && m.len() == entry.size && self.hash(&path)? == entry.hash {
                    return Ok(path);
                }
                continue;
            }
            let mut src = self.regular(staged.unwrap_or(&entry.path))?;
            let mut dest = self
                .dir
                .open_with(&path, OpenOptions::new().create_new(true).write(true))?;
            std::io::copy(&mut src, &mut dest)?;
            dest.sync_all()?;
            return Ok(path);
        }
        bail!(
            "Choose a name for the conflicting version of “{}”.",
            entry.path
        )
    }
}
