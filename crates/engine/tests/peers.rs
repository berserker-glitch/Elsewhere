use anyhow::{Result, bail};
use elsewhere_engine::{Node, Snapshot};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};

struct Computer {
    node: Node,
    base: TempDir,
}

impl Computer {
    async fn new(name: &str) -> Result<Self> {
        let base = tempfile::tempdir()?;
        let node = Node::isolated(base.path().join("profile")).await?;
        let mut settings = node.settings();
        settings.name = name.to_string();
        node.set_settings(settings)?;
        Ok(Self { node, base })
    }
    fn folder(&self, name: &str) -> Result<PathBuf> {
        let p = self.base.path().join(name);
        fs::create_dir_all(&p)?;
        Ok(p)
    }
    async fn link(&self, other: &Self) -> Result<()> {
        let code = self.node.invitation()?.code;
        let request = other.node.link(&code);
        let accept = async {
            let pending = wait_state(&self.node, |s| s.incoming.is_some()).await?;
            assert!(!self.node.idle_for_update());
            let challenge = pending.incoming.unwrap();
            assert_eq!(challenge.id, other.node.id());
            assert_eq!(
                challenge.check,
                other.node.snapshot()?.outgoing.unwrap().check
            );
            self.node.approve(&challenge.id, true)
        };
        tokio::try_join!(request, accept)?;
        wait_state(&other.node, |s| {
            s.devices.iter().any(|d| d.id == self.node.id() && d.online)
        })
        .await?;
        Ok(())
    }
    async fn join(&self, id: &str, path: &Path) -> Result<()> {
        wait_state(&self.node, |s| s.invitations.iter().any(|o| o.id == id)).await?;
        self.node.join(id, path)?;
        Ok(())
    }
    async fn synced(&self, id: &str) -> Result<()> {
        wait_state(&self.node, |s| {
            s.workspaces
                .iter()
                .any(|w| w.id == id && w.state == "synced")
        })
        .await?;
        Ok(())
    }
}

async fn wait_state(node: &Node, f: impl Fn(&Snapshot) -> bool) -> Result<Snapshot> {
    let mut updates = node.updates();
    let start = Instant::now();
    loop {
        let state = node.snapshot()?;
        if f(&state) {
            return Ok(state);
        }
        if start.elapsed() > Duration::from_secs(15) {
            bail!(
                "State timeout on {}, pending={:?}, devices={:?}, workspaces={:?}, activity={:?}",
                state.settings.name,
                state.invitations,
                state.devices,
                state.workspaces,
                &state.activity[..state.activity.len().min(5)]
            );
        }
        let _ = timeout(Duration::from_millis(250), updates.changed()).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn server_only_creates_fresh_folders_and_syncs_both_ways() -> Result<()> {
    let base = tempfile::tempdir()?;
    let root = base.path().join("sync");
    fs::create_dir(&root)?;
    let address = std::net::UdpSocket::bind("127.0.0.1:0")?.local_addr()?;
    let node = Node::server(
        &base.path().join("data"),
        elsewhere_engine::ServerConfig {
            public_addr: address,
            root: root.clone(),
            name: "VPS".into(),
        },
    )
    .await?;
    let server = Computer { base, node };
    let desktop = Computer::new("Laptop").await?;
    server.link(&desktop).await?;
    let folder = desktop.folder("Project")?;
    let peer = server.node.id();
    let id = desktop
        .node
        .create("Project", &folder, &[peer.to_string()])?;
    wait_state(&server.node, |s| s.invitations.iter().any(|o| o.id == id)).await?;
    let info = desktop.node.server_folder(peer, &id, None).await?;
    assert!(info.folder.is_none());
    fs::create_dir(root.join("private"))?;
    fs::write(root.join("private/secret"), "private")?;
    for name in [
        "../escape",
        "sub/folder",
        ".hidden",
        "private",
        "C:\\secret",
    ] {
        assert!(
            desktop
                .node
                .server_folder(peer, &id, Some(name.into()))
                .await
                .is_err()
        );
    }
    let info = desktop
        .node
        .server_folder(peer, &id, Some("shared".into()))
        .await?;
    assert_eq!(info.folder.as_deref(), Some("shared"));
    wait_state(&desktop.node, |s| {
        s.workspaces[0].members[0].folder.as_deref() == Some("shared")
    })
    .await?;
    wait_state(&server.node, |s| {
        s.workspaces[0].members[0].folder.as_deref() == Some("Project")
    })
    .await?;
    let again = desktop
        .node
        .server_folder(peer, &id, Some("duplicate".into()))
        .await?;
    assert_eq!(again.folder, info.folder);
    assert!(!root.join("duplicate").exists());
    fs::write(folder.join("desktop.txt"), "from desktop")?;
    fs::write(root.join("shared/server.txt"), "from server")?;
    until(|| folder.join("server.txt").exists() && root.join("shared/desktop.txt").exists())
        .await?;
    assert_eq!(
        fs::read_to_string(folder.join("server.txt"))?,
        "from server"
    );
    assert_eq!(
        fs::read_to_string(root.join("shared/desktop.txt"))?,
        "from desktop"
    );
    assert!(!folder.join("secret").exists());
    desktop.node.shutdown().await;
    server.node.shutdown().await;
    Ok(())
}

async fn until(f: impl Fn() -> bool) -> Result<()> {
    timeout(Duration::from_secs(12), async {
        while !f() {
            sleep(Duration::from_millis(15)).await;
        }
    })
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn canceling_a_link_clears_both_prompts_and_consumes_the_code() -> Result<()> {
    let a = Computer::new("Desktop").await?;
    let b = Computer::new("Book").await?;
    let code = a.node.invitation()?.code;
    let abort = async {
        let pending = wait_state(&a.node, |s| s.incoming.is_some()).await?;
        b.node.cancel_link(&pending.incoming.unwrap().check);
        Ok::<_, anyhow::Error>(())
    };
    let (result, aborted) = tokio::join!(b.node.link(&code), abort);
    aborted?;
    assert!(result.is_err());
    wait_state(&a.node, |s| s.incoming.is_none()).await?;
    assert!(b.node.snapshot()?.outgoing.is_none());
    assert!(b.node.link(&code).await.is_err());
    assert!(a.node.snapshot()?.devices.is_empty());
    assert!(b.node.snapshot()?.devices.is_empty());
    a.link(&b).await?;
    a.node.shutdown().await;
    b.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn three_peers_two_workspaces_and_owner_asleep() -> Result<()> {
    let a = Computer::new("Desk").await?;
    let b = Computer::new("Book").await?;
    let c = Computer::new("Linux").await?;
    a.link(&b).await?;
    a.link(&c).await?;
    let one = a.folder("A")?;
    let two = b.folder("B")?;
    let three = c.folder("C")?;
    let pa = a.folder("Research")?;
    let pb = b.folder("Sources")?;
    let id = a
        .node
        .create("Studio", &one, &[b.node.id().into(), c.node.id().into()])?;
    let research = a.node.create("Research", &pa, &[b.node.id().into()])?;
    b.join(&id, &two).await?;
    c.join(&id, &three).await?;
    b.join(&research, &pb).await?;
    b.synced(&id).await?;
    c.synced(&id).await?;
    a.synced(&research).await?;
    fs::write(pa.join("plan.txt"), b"private")?;
    fs::write(one.join("plan.txt"), b"shared")?;
    until(|| {
        is(pb.join("plan.txt"), b"private")
            && is(three.join("plan.txt"), b"shared")
            && is(two.join("plan.txt"), b"shared")
    })
    .await?;
    assert_eq!(c.node.snapshot()?.workspaces.len(), 1);
    assert!(c.node.snapshot()?.invitations.is_empty());
    assert!(
        a.node
            .create("Overlap", one.join(".elsewhere"), &[])
            .is_err()
    );
    assert!(b.node.join(&id, b.folder("B2")?).is_err());
    assert!(a.node.create("Duplicate", &one, &[]).is_err());
    a.node.shutdown().await;
    fs::write(two.join("from-mac"), b"no master required")?;
    until(|| is(three.join("from-mac"), b"no master required")).await?;
    fs::write(three.join("from-linux"), b"hello mac")?;
    until(|| is(two.join("from-linux"), b"hello mac")).await?;
    b.node.shutdown().await;
    c.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shared_rules_do_not_delete_existing_copies() -> Result<()> {
    let a = Computer::new("Desk").await?;
    let b = Computer::new("Laptop").await?;
    a.link(&b).await?;
    let one = a.folder("A")?;
    let two = b.folder("B")?;
    fs::create_dir(one.join("target"))?;
    fs::write(one.join("target/private"), b"private")?;
    fs::write(one.join("ignored.log"), b"not sent")?;
    fs::write(one.join("keep.log"), b"yes")?;
    fs::write(one.join(".ignore"), b"target/\r\n*.log\r\n!keep.log\r\n")?;
    let id = a.node.create("Rules", &one, &[b.node.id().into()])?;
    b.join(&id, &two).await?;
    a.synced(&id).await?;
    assert!(is(
        two.join(".ignore"),
        b"target/\r\n*.log\r\n!keep.log\r\n"
    ));
    assert!(is(two.join("keep.log"), b"yes"));
    assert!(!two.join("ignored.log").exists());
    assert!(!two.join("target").exists());
    fs::write(one.join("later.temp"), b"was public")?;
    until(|| is(two.join("later.temp"), b"was public")).await?;
    a.node
        .save_rules(&id, "target/\n*.log\n!keep.log\n*.temp\n")?;
    until(|| is(two.join(".ignore"), b"target/\n*.log\n!keep.log\n*.temp\n")).await?;
    fs::write(one.join("later.temp"), b"now private")?;
    fs::write(one.join("fresh"), b"ping")?;
    until(|| is(two.join("fresh"), b"ping")).await?;
    assert!(is(two.join("later.temp"), b"was public"));
    a.node.save_rules(&id, "")?;
    wait_state(&b.node, |s| s.workspaces[0].review.is_some()).await?;
    b.node.resolve_rules(&id, true)?;
    until(|| is(two.join("ignored.log"), b"not sent")).await?;
    a.synced(&id).await?;
    a.node.shutdown().await;
    b.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_edits_preserve_both_versions() -> Result<()> {
    let a = Computer::new("Desk").await?;
    let b = Computer::new("Laptop").await?;
    a.link(&b).await?;
    let one = a.folder("A")?;
    let two = b.folder("B")?;
    fs::write(one.join("plan.txt"), b"initial")?;
    let id = a.node.create("Studio", &one, &[b.node.id().into()])?;
    b.join(&id, &two).await?;
    a.synced(&id).await?;
    b.node.pause(&id, true)?;
    fs::write(one.join("plan.txt"), b"desktop edit")?;
    fs::write(two.join("plan.txt"), b"laptop edit")?;
    a.node.rescan(&id)?;
    sleep(Duration::from_millis(220)).await;
    assert!(is(two.join("plan.txt"), b"laptop edit"));
    b.node.pause(&id, false)?;
    until(|| {
        [&one, &two].iter().all(|dir| {
            let files = dir
                .read_dir()
                .unwrap()
                .flatten()
                .filter_map(|e| fs::read(e.path()).ok())
                .collect::<Vec<_>>();
            files.contains(&b"desktop edit".to_vec()) && files.contains(&b"laptop edit".to_vec())
        })
    })
    .await?;
    a.synced(&id).await?;
    assert_eq!(
        fs::read(one.join("plan.txt"))?,
        fs::read(two.join("plan.txt"))?
    );
    a.node.shutdown().await;
    b.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn interruption_resume_and_small_file_during_bulk() -> Result<()> {
    let a = Computer::new("Desk").await?;
    let b = Computer::new("Laptop").await?;
    let mut settings = b.node.settings();
    settings.power = elsewhere_engine::Power::Saver;
    b.node.set_settings(settings)?;
    a.link(&b).await?;
    let one = a.folder("A")?;
    let two = b.folder("B")?;
    let id = a.node.create("Film", &one, &[b.node.id().into()])?;
    b.join(&id, &two).await?;
    a.synced(&id).await?;
    let path = one.join("film.bin");
    let mut bytes = vec![53u8; 32 * 1024 * 1024];
    bytes[123456] = 89;
    fs::write(&path, &bytes)?;
    wait_state(&b.node, |s| {
        s.workspaces[0]
            .transfers
            .iter()
            .any(|t| t.done > 0 && !t.sending)
    })
    .await?;
    fs::write(one.join("priority.txt"), b"")?;
    let at = Instant::now();
    until(|| is(two.join("priority.txt"), b"")).await?;
    eprintln!("empty file during transfer: {:?}", at.elapsed());
    assert!(
        !two.join("film.bin").exists(),
        "the small save must overtake the large transfer"
    );
    b.node.pause(&id, true)?;
    until(|| {
        b.node.snapshot().unwrap().workspaces[0]
            .transfers
            .is_empty()
    })
    .await?;
    let partial = two
        .join(".elsewhere/partial")
        .read_dir()?
        .flatten()
        .map(|e| e.metadata().unwrap().len())
        .max()
        .unwrap();
    assert!(partial > 0 && partial < bytes.len() as u64);
    b.node.pause(&id, false)?;
    wait_state(&b.node, |s| {
        s.workspaces[0].transfers.iter().any(|t| t.done >= partial)
    })
    .await?;
    until(|| two.join("film.bin").exists()).await?;
    assert!(is(two.join("film.bin"), &bytes));
    a.synced(&id).await?;
    a.node.shutdown().await;
    b.node.shutdown().await;
    Ok(())
}

fn is(path: impl AsRef<Path>, bytes: &[u8]) -> bool {
    fs::read(path).is_ok_and(|s| s == bytes)
}

#[test]
fn rule_tester_matches_the_sync_filter() -> Result<()> {
    use elsewhere_engine::test_rules;
    let rules =
        "# On this computer\r\nbuild/\r\n*.tmp\r\n!keep.tmp\r\n*.bak\r\n!build/notes.tmp\r\n";
    let blocked = test_rules(rules, r"build\notes.tmp")?;
    assert!(blocked.excluded);
    assert_eq!(blocked.pattern.as_deref(), Some("build/"));
    assert_eq!(blocked.line, Some(2));
    assert!(!test_rules(rules, "build")?.excluded);
    assert!(test_rules(rules, "build/")?.excluded);
    assert_eq!(test_rules(rules, "docs/file.tmp")?.line, Some(3));
    let allowed = test_rules(rules, "docs/keep.tmp")?;
    assert!(!allowed.excluded);
    assert_eq!(allowed.line, Some(4));
    assert!(!test_rules("*", ".ignore")?.excluded);
    assert!(test_rules(rules, "../outside").is_err());
    assert!(test_rules(rules, "/absolute").is_err());
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nested_gitignore_prunes_before_preview_and_follows_live_edits() -> Result<()> {
    let a = Computer::new("Workstation").await?;
    let root = a.folder("Projects")?;
    let project = root.join("site");
    fs::create_dir_all(project.join("node_modules/pkg"))?;
    fs::create_dir_all(root.join("other/node_modules"))?;
    fs::write(root.join(".ignore"), b"private/\n")?;
    fs::write(root.join(".gitignore"), b"*.log\n")?;
    let rules = project.join(".gitignore");
    fs::write(&rules, b"/node_modules/\n!keep.log\n!private/\n")?;
    fs::write(project.join("node_modules/pkg/.gitignore"), [0xff])?;
    fs::write(project.join("node_modules/pkg/dependency"), b"ignored")?;
    fs::write(root.join("other/node_modules/visible"), b"visible")?;
    fs::write(project.join("keep.log"), b"keep")?;
    fs::create_dir(project.join("private"))?;
    fs::write(project.join("private/hidden"), b"hidden")?;
    fs::write(root.join("ignored.log"), b"ignored")?;
    let preview = a.node.preview(&root)?;
    assert_eq!((preview.files, preview.skipped), (5, 3));
    assert!(
        preview
            .skipped_sample
            .iter()
            .any(|s| s.path == "site/node_modules/")
    );
    let id = a.node.create("Projects", &root, &[])?;
    let result = a
        .node
        .test_workspace_rules(&id, "", "site/node_modules/pkg/a.js")?;
    assert!(result.excluded);
    assert_eq!(result.source.as_deref(), Some("site/.gitignore"));
    assert!(
        !a.node
            .test_workspace_rules(&id, "", "site/keep.log")?
            .excluded
    );
    assert!(
        a.node
            .test_workspace_rules(&id, "*.log", "site/keep.log")?
            .excluded
    );
    wait_state(&a.node, |s| {
        s.workspaces[0].state == "local" && s.workspaces[0].files == 5
    })
    .await?;
    fs::write(&rules, b"node_modules/\n")?;
    wait_state(&a.node, |s| {
        s.workspaces[0].files == 4 && s.workspaces[0].skipped == 4
    })
    .await?;
    assert!(is(project.join("keep.log"), b"keep"));
    assert!(is(root.join(".ignore"), b"private/\n"));
    fs::write(&rules, b"node_modules/\n!keep.log\n")?;
    wait_state(&a.node, |s| s.workspaces[0].files == 5).await?;
    a.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn gitignore_blocks_transfers_both_ways_and_keeps_prior_copies() -> Result<()> {
    let a = Computer::new("A").await?;
    let b = Computer::new("B").await?;
    a.link(&b).await?;
    let from = a.folder("Projects")?;
    let to = b.folder("Mirror")?;
    fs::create_dir(from.join("app"))?;
    fs::write(from.join("app/old.log"), b"original")?;
    let id = a.node.create("Projects", &from, &[b.node.id().into()])?;
    b.join(&id, &to).await?;
    a.synced(&id).await?;
    fs::write(from.join("app/.gitignore"), b"*.log\nnode_modules/\n")?;
    until(|| to.join("app/.gitignore").exists()).await?;
    wait_state(&a.node, |s| s.workspaces[0].skipped == 1).await?;
    wait_state(&b.node, |s| s.workspaces[0].skipped == 1).await?;
    fs::write(from.join("app/old.log"), b"local only")?;
    fs::create_dir(to.join("app/node_modules"))?;
    fs::write(to.join("app/node_modules/pkg"), b"private")?;
    fs::write(to.join("app/main.rs"), b"back")?;
    fs::write(from.join("app/readme"), b"forward")?;
    until(|| is(from.join("app/main.rs"), b"back") && is(to.join("app/readme"), b"forward"))
        .await?;
    a.synced(&id).await?;
    assert!(is(to.join("app/old.log"), b"original"));
    assert!(!from.join("app/node_modules").exists());
    assert!(!from.join(".ignore").exists());
    a.node.shutdown().await;
    b.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ignoring_previously_indexed_tree_retires_multiple_pages_without_deletes() -> Result<()> {
    let a = Computer::new("Desk").await?;
    let root = a.folder("Repo")?;
    let deps = root.join("node_modules");
    fs::create_dir(&deps)?;
    for i in 0..525 {
        fs::write(deps.join(i.to_string()), b"x")?;
    }
    a.node.create("Repo", &root, &[])?;
    wait_state(&a.node, |s| {
        s.workspaces[0].state == "local" && s.workspaces[0].files == 525
    })
    .await?;
    fs::write(root.join(".gitignore"), b"node_modules/\n")?;
    let done = wait_state(&a.node, |s| {
        s.workspaces[0].state == "local" && s.workspaces[0].skipped == 1
    })
    .await?;
    assert_eq!(done.workspaces[0].files, 1);
    assert_eq!(done.workspaces[0].bytes, 14);
    assert!(done.workspaces[0].deletions.is_none());
    assert_eq!(fs::read_dir(&deps)?.count(), 525);
    a.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_preview_preserves_the_folder_and_allows_retry() -> Result<()> {
    let a = Computer::new("Desk").await?;
    let root = a.folder("Review")?;
    fs::write(root.join(".ignore"), b"*.tmp\n")?;
    for n in 0..12 {
        fs::write(root.join(format!("{n}.tmp")), b"ignored")?;
    }
    let mut checked = 0;
    let stopped = a.node.preview_with_progress(&root, |count| {
        checked = count;
        anyhow::ensure!(count < 5, "Stopped");
        Ok(())
    });
    assert_eq!(stopped.unwrap_err().to_string(), "Stopped");
    assert_eq!(checked, 5);
    assert!(!root.join(".elsewhere").exists());
    assert!(a.node.snapshot()?.workspaces.is_empty());
    let preview = a.node.preview_with_progress(&root, |count| {
        checked = count;
        Ok(())
    })?;
    assert_eq!(checked, 13);
    assert_eq!(preview.skipped, 12);
    assert_eq!(preview.files, 1);
    a.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preview_and_index_agree_and_limit_skipped_samples() -> Result<()> {
    let a = Computer::new("Desk").await?;
    let root = a.folder("Studio")?;
    fs::write(root.join(".ignore"), b"*.tmp\n")?;
    for n in 0..32 {
        fs::write(root.join(format!("temp-{n}.tmp")), b"draft")?;
    }
    fs::write(root.join("live"), b"hello")?;
    let preview = a.node.preview(&root)?;
    assert_eq!(preview.skipped, 32);
    assert_eq!(preview.skipped_sample.len(), 8);
    assert!(preview.skipped_sample.iter().all(|s| s.reason == "*.tmp"));
    a.node.create("Test", &root, &[])?;
    let snapshot = wait_state(&a.node, |s| s.workspaces[0].state == "local").await?;
    let ws = &snapshot.workspaces[0];
    assert_eq!(ws.files, preview.files);
    assert_eq!(ws.bytes, preview.bytes);
    assert_eq!(ws.skipped, preview.skipped);
    assert_eq!(ws.skipped_sample.len(), 8);
    fs::write(root.join(".ignore"), b"*.tmp\n*.env\n")?;
    assert!(
        a.node
            .save_rules_if_unchanged(&ws.id, "*.bak\n", &ws.rules)
            .is_err()
    );
    assert!(is(root.join(".ignore"), b"*.tmp\n*.env\n"));
    a.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deletion_approval_stays_bound_to_the_reviewed_paths() -> Result<()> {
    let desktop = Computer::new("Desktop").await?;
    let laptop = Computer::new("Laptop").await?;
    desktop.link(&laptop).await?;
    let from = desktop.folder("Docs")?;
    let to = laptop.folder("Documents")?;
    for i in 0..56 {
        fs::write(from.join(format!("note-{i}.txt")), b"draft")?;
    }
    let space = desktop
        .node
        .create("Notes", &from, &[laptop.node.id().into()])?;
    laptop.join(&space, &to).await?;
    desktop.synced(&space).await?;
    desktop.node.pause(&space, true)?;
    for i in 0..55 {
        fs::remove_file(from.join(format!("note-{i}.txt")))?;
    }
    desktop.node.pause(&space, false)?;
    let first = wait_state(&desktop.node, |s| s.workspaces[0].deletions.is_some()).await?;
    let review = first.workspaces[0].deletions.as_ref().unwrap();
    assert_eq!(review.count, 55);
    assert!(is(to.join("note-0.txt"), b"draft"));
    // Same count, different paths. The open dialog may no longer approve the batch.
    fs::write(from.join("note-0.txt"), b"draft")?;
    fs::remove_file(from.join("note-55.txt"))?;
    desktop.node.rescan(&space)?;
    let second = wait_state(&desktop.node, |s| {
        s.workspaces[0]
            .deletions
            .as_ref()
            .is_some_and(|r| r.count == 55 && r.token != review.token)
    })
    .await?;
    assert!(
        desktop
            .node
            .approve_deletions(&space, &review.token)
            .is_err()
    );
    assert!(is(to.join("note-55.txt"), b"draft"));
    desktop.node.approve_deletions(
        &space,
        &second.workspaces[0].deletions.as_ref().unwrap().token,
    )?;
    until(|| !to.join("note-55.txt").exists() && !to.join("note-1.txt").exists()).await?;
    desktop.synced(&space).await?;
    assert!(is(to.join("note-0.txt"), b"draft"));
    assert_eq!(fs::read_dir(to.join(".elsewhere/recovery"))?.count(), 55);
    desktop.node.shutdown().await;
    laptop.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn missing_folder_identity_never_propagates_a_deletion() -> Result<()> {
    let a = Computer::new("Desktop").await?;
    let b = Computer::new("Laptop").await?;
    a.link(&b).await?;
    let source = a.folder("External")?;
    let target = b.folder("Local")?;
    fs::write(source.join("only.txt"), b"keep me")?;
    let id = a.node.create("Photos", &source, &[b.node.id().into()])?;
    b.join(&id, &target).await?;
    a.synced(&id).await?;
    a.node.pause(&id, true)?;
    let marker = source.join(".elsewhere/workspace");
    let original = fs::read(&marker)?;
    fs::write(&marker, b"wrong volume")?;
    fs::remove_file(source.join("only.txt"))?;
    a.node.pause(&id, false)?;
    wait_state(&a.node, |s| s.workspaces[0].state == "attention").await?;
    assert!(is(target.join("only.txt"), b"keep me"));
    fs::write(source.join("only.txt"), b"back online")?;
    fs::write(&marker, original)?;
    a.node.rescan(&id)?;
    until(|| is(target.join("only.txt"), b"back online")).await?;
    a.synced(&id).await?;
    a.node.shutdown().await;
    b.node.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_peers_exchange_files_and_directories() -> Result<()> {
    let a = Computer::new("Desk").await?;
    let b = Computer::new("Book").await?;
    a.link(&b).await?;
    let one = a.folder("A")?;
    let two = b.folder("B")?;
    fs::write(one.join("first.txt"), b"hello")?;
    fs::create_dir_all(one.join("album/empty"))?;
    fs::write(two.join("second.txt"), b"world")?;
    let id = a.node.create("Studio", &one, &[b.node.id().into()])?;
    b.join(&id, &two).await?;
    a.synced(&id).await?;
    b.synced(&id).await?;
    wait_state(&a.node, |s| {
        s.workspaces[0].members[0].folder.as_deref() == Some("B")
    })
    .await?;
    wait_state(&b.node, |s| {
        s.workspaces[0].members[0].folder.as_deref() == Some("A")
    })
    .await?;
    assert!(is(two.join("first.txt"), b"hello"));
    assert!(is(one.join("second.txt"), b"world"));
    assert!(two.join("album/empty").is_dir());
    let at = Instant::now();
    fs::write(one.join("empty.txt"), b"")?;
    until(|| is(two.join("empty.txt"), b"")).await?;
    eprintln!("empty file reached receiver after {:?}", at.elapsed());
    fs::write(two.join("first.txt"), b"new bytes")?;
    until(|| is(one.join("first.txt"), b"new bytes")).await?;
    fs::remove_file(one.join("first.txt"))?;
    until(|| !two.join("first.txt").exists()).await?;
    assert!(two.join(".elsewhere/recovery").read_dir()?.next().is_some());
    fs::rename(two.join("second.txt"), two.join("renamed.txt"))?;
    until(|| is(one.join("renamed.txt"), b"world") && !one.join("second.txt").exists()).await?;
    a.synced(&id).await?;
    a.node.shutdown().await;
    b.node.shutdown().await;
    Ok(())
}
