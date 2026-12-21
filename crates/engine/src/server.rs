use crate::{
    Node, disk,
    node::ALPN,
    protocol::{Request, Response},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};

pub struct ServerConfig {
    pub public_addr: SocketAddr,
    pub root: PathBuf,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerFolder {
    pub folder: Option<String>,
    pub available: Option<u64>,
    pub version: String,
}

fn child(root: &Path, name: &str) -> Result<PathBuf> {
    disk::validate_path(name)?;
    ensure!(
        !name.starts_with('.') && !name.contains('/') && name.trim() == name,
        "Choose a single folder name without a leading dot or spaces at the ends."
    );
    Ok(root.join(name))
}

impl Node {
    pub async fn server(profile: &Path, mut config: ServerConfig) -> Result<Self> {
        ensure!(
            config.public_addr.is_ipv4()
                && !config.public_addr.ip().is_unspecified()
                && !config.public_addr.ip().is_multicast()
                && config.public_addr.port() != 0,
            "Set a reachable IPv4 address and UDP port."
        );
        config.root = disk::canonical_folder(&config.root)?;
        fs::create_dir_all(profile)?;
        ensure!(
            !disk::overlaps(&config.root, &profile.canonicalize()?),
            "Keep server data separate from the sync root."
        );
        Self::start(profile, config.public_addr.ip().is_loopback(), Some(config)).await
    }

    /// Only a terminal operator may merge an existing folder.
    pub fn join_server_folder(&self, space: &str, name: &str, merge: bool) -> Result<()> {
        self.accept_folder(space, name, merge, None)
    }

    fn accept_folder(
        &self,
        space: &str,
        name: &str,
        merge: bool,
        owner: Option<&str>,
    ) -> Result<()> {
        let server = self.0.server.as_ref().context("This is not a server.")?;
        let path = child(&server.root, name)?;
        let created = match fs::create_dir(&path) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && merge => false,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                bail!("That name is in use. Choose another name or join from the server terminal.")
            }
            Err(_) => bail!("Cannot create the folder. Check server storage and permissions."),
        };
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_dir() && !meta.is_symlink() && path.canonicalize()? == path,
            "Expected a real folder under the sync root."
        );
        if let Err(error) = self.join_from(space, &path, owner) {
            if created {
                let _ = fs::remove_dir(&path);
            }
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn manage_folder(
        &self,
        peer: &str,
        space: &str,
        create: Option<String>,
    ) -> Result<ServerFolder> {
        let config = self.0.server.as_ref().context("Server mode is disabled.")?;
        let existing = {
            let catalog = self.0.catalog.read();
            ensure!(
                catalog.peers.contains_key(peer) && !catalog.blocked.contains(peer),
                "A direct link is required."
            );
            if let Some(ws) = catalog.workspaces.get(space) {
                ensure!(
                    ws.offer.owner == peer && !ws.revoked,
                    "Only the workspace owner can manage this folder."
                );
                Some(
                    ws.root
                        .file_name()
                        .context("Invalid folder")?
                        .to_string_lossy()
                        .into_owned(),
                )
            } else {
                ensure!(
                    catalog
                        .offers
                        .get(space)
                        .is_some_and(|offer| offer.owner == peer),
                    "The server has not received this invitation. Try again in a moment."
                );
                None
            }
        };
        let folder = match (existing, create) {
            (None, Some(name)) => {
                self.accept_folder(space, &name, false, Some(peer))?;
                Some(name)
            }
            (old, _) => old,
        };
        #[cfg(unix)]
        let available = rustix::fs::statvfs(&config.root)
            .ok()
            .map(|s| s.f_bavail.saturating_mul(s.f_frsize));
        #[cfg(not(unix))]
        let available = {
            let _ = config;
            None
        };
        Ok(ServerFolder {
            folder,
            available,
            version: env!("CARGO_PKG_VERSION").into(),
        })
    }

    pub async fn server_folder(
        &self,
        peer: &str,
        space: &str,
        create: Option<String>,
    ) -> Result<ServerFolder> {
        let device = {
            let c = self.0.catalog.read();
            let ws = c.workspaces.get(space).context("Unknown workspace.")?;
            ensure!(
                ws.offer.owner == self.id() && ws.offer.members.contains_key(peer),
                "Invite the server first."
            );
            c.peers.get(peer).context("Link the server first.")?.clone()
        };
        ensure!(device.os == "server", "Select an Elsewhere server.");
        let conn = tokio::time::timeout(
            Duration::from_secs(12),
            self.0.endpoint.connect(self.address(&device)?, ALPN),
        )
        .await
        .context("Server connection timed out.")??;
        match Self::query(
            &conn,
            &Request::ServerFolder {
                space: space.into(),
                create,
            },
        )
        .await?
        {
            Response::ServerFolder(info) => Ok(info),
            Response::ServerError(error) => bail!("{error}"),
            _ => bail!("The server could not accept this request."),
        }
    }
}
