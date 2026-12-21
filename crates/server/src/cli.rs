use anyhow::{Context, Result, bail, ensure};
use elsewhere_engine::{Node, ServerConfig};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    signal::unix::{SignalKind, signal},
    time::timeout,
};

const HELP: &str = "Elsewhere Server
  elsewhere link                            Generate a private five-minute invitation
  elsewhere status [--json]                 Devices, requests, folders and reviews
  elsewhere approve A1B2 C3D4               Confirm the code shown on both devices
  elsewhere reject                          Reject a pending request
  elsewhere join ID                         Create a folder with the workspace name
  elsewhere join ID FOLDER [--merge]        Choose a name. Use --merge for an existing folder
  elsewhere pause ID | resume ID | rescan ID
  elsewhere deletions ID TOKEN              Approve the reviewed deletion batch
  elsewhere rules ID accept|reject          Resolve an incoming .ignore change
  elsewhere leave ID | unlink DEVICE_ID     Keep existing files
  elsewhere health | version";

fn dispatch(node: &Node, args: &[String]) -> Result<String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["health"] => return Ok("ready".into()),
        ["link"] => {
            return Ok(format!(
                "On your computer, open Elsewhere > Computers > Link a server.\nPaste this private code and click Request link within five minutes.\n\n{}\n\nBack here, run 'elsewhere status' and compare the codes.\nOnly approve a trusted device. It may create new folders here.",
                node.invitation()?.code
            ));
        }
        ["status", "--json"] => return Ok(serde_json::to_string(&node.snapshot()?)?),
        ["status"] => {
            let s = node.snapshot()?;
            let mut lines = vec![format!(
                "{} · Elsewhere {} · {} linked devices · {} workspaces",
                s.device.name,
                env!("CARGO_PKG_VERSION"),
                s.devices.iter().filter(|d| d.paired).count(),
                s.workspaces.len()
            )];
            if s.incoming.is_none() && !s.devices.iter().any(|d| d.paired) {
                lines.push("To connect your first computer, run  elsewhere link".into());
            }
            if let Some(link) = s.incoming {
                lines.push(format!("Link request from {} ({})\nIf both screens show {}, run  elsewhere approve {}\nOtherwise run  elsewhere reject",link.name,link.os,link.check,link.check));
            }
            for d in s.devices {
                lines.push(format!(
                    "{}  {}  {}",
                    d.id,
                    d.name,
                    if d.online { "online" } else { "offline" }
                ));
            }
            for i in s.invitations {
                let owner = i
                    .members
                    .iter()
                    .find(|d| d.id == i.owner)
                    .map_or("the inviting computer", |d| d.name.as_str());
                lines.push(format!(
                    "Folder needed for {:?}. On {}, open Workspaces and click Set up folder.\nOr create a new folder with the workspace name here by running  elsewhere join {}",
                    i.name, owner, i.id
                ));
            }
            for w in s.workspaces {
                lines.push(format!(
                    "{}  {}  {}  {}  {} files  {} bytes",
                    w.id, w.name, w.path, w.state, w.files, w.bytes
                ));
                if let Some(p) = w.problem {
                    lines.push(format!("Problem: {p:?}"));
                }
                if let Some(r) = w.deletions {
                    lines.push(format!(
                        "Review {} deletions, sample {:?}, token {}",
                        r.count, r.sample, r.token
                    ));
                }
                if let Some(r) = w.review {
                    lines.push(format!(
                        "Review .ignore, current {:?}, proposed {:?}",
                        w.rules, r.text
                    ));
                }
            }
            return Ok(lines.join("\n"));
        }
        ["approve", ..] | ["reject"] => {
            let link = node
                .snapshot()?
                .incoming
                .context("No pending link request. Run elsewhere status.")?;
            let accept = args[0] == "approve";
            ensure!(
                !accept
                    || args[1..]
                        .concat()
                        .eq_ignore_ascii_case(&link.check.replace(' ', "")),
                "Compare the eight characters before approving."
            );
            node.approve(&link.id, accept)?;
        }
        ["join", id] => {
            let invite = node
                .snapshot()?
                .invitations
                .into_iter()
                .find(|i| i.id == *id)
                .context(
                    "No matching invitation. Run elsewhere status to see pending workspaces.",
                )?;
            node.join_server_folder(id, &invite.name, false)?;
        }
        ["join", id, name] => node.join_server_folder(id, name, false)?,
        ["join", id, name, "--merge"] => node.join_server_folder(id, name, true)?,
        ["pause", id] => node.pause(id, true)?,
        ["resume", id] => node.pause(id, false)?,
        ["rescan", id] => node.rescan(id)?,
        ["deletions", id, token] => node.approve_deletions(id, token)?,
        ["rules", id, "accept"] => node.resolve_rules(id, true)?,
        ["rules", id, "reject"] => node.resolve_rules(id, false)?,
        ["leave", id] => node.leave(id)?,
        ["unlink", id] => node.unlink(id)?,
        _ => bail!("{HELP}"),
    }
    Ok("Done".into())
}

// The control socket lives with the private profile. No admin TCP listener.
async fn handle(node: Node, mut stream: UnixStream) -> Result<()> {
    let mut bytes = Vec::new();
    (&mut stream).take(8193).read_to_end(&mut bytes).await?;
    ensure!(bytes.len() <= 8192, "Command too large.");
    let args: Vec<String> = serde_json::from_slice(&bytes)?;
    let reply = dispatch(&node, &args).map_err(|e| e.to_string());
    stream.write_all(&serde_json::to_vec(&reply)?).await?;
    stream.shutdown().await?;
    Ok(())
}

fn location(var: &str, default: &str) -> PathBuf {
    env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| default.into())
}

async fn serve(profile: &Path, socket: &Path) -> Result<()> {
    let root = location("ELSEWHERE_ROOT", "/sync");
    let public_addr = env::var("ELSEWHERE_ADDRESS")
        .context("Set ELSEWHERE_ADDRESS to the public IPv4 address and UDP port.")?
        .parse()?;
    let name = env::var("ELSEWHERE_NAME").unwrap_or_else(|_| "Ubuntu VPS".into());
    let node = Node::server(
        profile,
        ServerConfig {
            public_addr,
            root,
            name,
        },
    )
    .await?;
    // The engine holds the exclusive profile lock before stale socket removal.
    if socket.try_exists()? {
        fs::remove_file(socket)?;
    }
    let listener = UnixListener::bind(socket)?;
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600))?;
    let mut term = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    println!(
        "Elsewhere Server {} ready. Device {}. UDP {}.",
        env!("CARGO_PKG_VERSION"),
        node.id(),
        public_addr.port()
    );
    loop {
        tokio::select! {
            _=term.recv()=>break,
            _=interrupt.recv()=>break,
            accepted=listener.accept()=>{
                let (stream,_)=accepted?;
                let node=node.clone();
                tokio::spawn(async move {let _=timeout(Duration::from_secs(15),handle(node,stream)).await;});
            }
        }
    }
    drop(listener);
    let _ = fs::remove_file(socket);
    node.shutdown().await;
    Ok(())
}

pub async fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let profile = location("ELSEWHERE_DATA", "/data");
    let socket = profile.join("control.sock");
    match args.first().map(String::as_str) {
        Some("serve") => serve(&profile, &socket).await,
        Some("version" | "--version") => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        None | Some("--help" | "help") => {
            println!("{HELP}");
            Ok(())
        }
        _ => {
            let mut stream = UnixStream::connect(socket)
                .await
                .context("Server unavailable. Run this command inside the Elsewhere container.")?;
            stream.write_all(&serde_json::to_vec(&args)?).await?;
            stream.shutdown().await?;
            let mut reply = Vec::new();
            timeout(Duration::from_secs(16), stream.read_to_end(&mut reply)).await??;
            match serde_json::from_slice::<Result<String, String>>(&reply)? {
                Ok(out) => {
                    println!("{out}");
                    Ok(())
                }
                Err(message) => bail!("{message}"),
            }
        }
    }
}
