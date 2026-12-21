use crate::{
    Node,
    model::*,
    node::ALPN,
    protocol::{self, Request, Response},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tokio::{sync::oneshot, time::timeout};
use tokio_util::sync::CancellationToken;

const TTL: u64 = 300;
const APPROVAL: Duration = Duration::from_secs(120);
const PREFIX: &str = "elsewhere1.";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub code: String,
    pub expires_at: u64,
}

#[derive(Serialize, Deserialize)]
struct Ticket {
    host: Device,
    token: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkRequest {
    pub id: String,
    pub name: String,
    pub os: String,
    pub check: String,
}

#[derive(Default)]
pub(crate) struct Links {
    invite: Option<(String, Instant)>,
    pub incoming: Option<(LinkRequest, oneshot::Sender<bool>)>,
    pub outgoing: Option<(LinkRequest, CancellationToken)>,
}

fn verification(host: &str, client: &str, token: &str) -> String {
    let digest =
        blake3::hash(format!("elsewhere-link-v1|{host}|{client}|{token}").as_bytes()).to_hex();
    format!("{} {}", &digest[..4], &digest[4..8]).to_ascii_uppercase()
}

impl Node {
    pub fn invitation(&self) -> Result<Invitation> {
        let token = B64.encode(rand::random::<[u8; 32]>());
        let host = self.profile();
        let code = format!(
            "{PREFIX}{}",
            B64.encode(serde_json::to_vec(&Ticket {
                host,
                token: token.clone()
            })?)
        );
        let mut links = self.0.links.lock();
        ensure!(
            links.incoming.is_none(),
            "Review the current link request first."
        );
        links.invite = Some((token, Instant::now()));
        Ok(Invitation {
            code,
            expires_at: now() + TTL,
        })
    }

    pub fn cancel_invitation(&self) {
        self.0.links.lock().invite = None;
    }

    pub fn cancel_link(&self, check: &str) {
        if let Some((request, cancel)) = &self.0.links.lock().outgoing
            && request.check == check
        {
            cancel.cancel();
        }
    }

    fn remember(&self, device: Device) -> Result<()> {
        device.validate()?;
        ensure!(device.id != self.id(), "This is your own device.");
        let name = device.name.clone();
        self.edit(|c| {
            ensure!(c.peers.len() < MAX_PEERS, "Device limit reached.");
            c.blocked.remove(&device.id);
            c.peers.insert(device.id.clone(), device);
            Ok(())
        })?;
        self.log(None, "device", &format!("Linked {name}"));
        Ok(())
    }

    pub fn approve(&self, peer: &str, accept: bool) -> Result<()> {
        let mut links = self.0.links.lock();
        ensure!(
            links
                .incoming
                .as_ref()
                .is_some_and(|(request, _)| request.id == peer),
            "Link request expired."
        );
        let (_, answer) = links.incoming.take().context("Link request expired.")?;
        answer
            .send(accept)
            .map_err(|_| anyhow::anyhow!("Link request expired."))?;
        drop(links);
        self.0.signals.ui();
        Ok(())
    }

    pub(crate) async fn accept_link(
        &self,
        peer: &str,
        device: Device,
        token: String,
        stream: &iroh::endpoint::SendStream,
    ) -> Result<Response> {
        ensure!(
            peer == device.id && peer != self.id(),
            "Device identity mismatch."
        );
        device.validate()?;
        let check = verification(self.id(), peer, &token);
        let receiver = {
            let mut links = self.0.links.lock();
            let valid = links.invite.as_ref().is_some_and(|(key, start)| {
                key == &token && start.elapsed() < Duration::from_secs(TTL)
            });
            ensure!(
                valid && links.incoming.is_none(),
                "Invalid or expired link code."
            );
            links.invite = None;
            let (tx, rx) = oneshot::channel();
            links.incoming = Some((
                LinkRequest {
                    id: peer.into(),
                    name: device.name.clone(),
                    os: device.os.clone(),
                    check: check.clone(),
                },
                tx,
            ));
            rx
        };
        self.0.signals.alert(
            "Link request",
            "Compare the verification codes on your computers.",
        );
        self.0.signals.ui();
        let accepted = tokio::select! {
            _=stream.stopped()=>false,
            reply=timeout(APPROVAL,receiver)=>matches!(reply,Ok(Ok(true))),
        };
        {
            let mut links = self.0.links.lock();
            if links
                .incoming
                .as_ref()
                .is_some_and(|(r, _)| r.check == check)
            {
                links.incoming = None;
            }
        }
        self.0.signals.ui();
        if !accepted {
            return Ok(Response::Denied);
        }
        self.remember(device)?;
        Ok(Response::Paired(self.profile()))
    }

    pub async fn link(&self, code: &str) -> Result<()> {
        let raw = code
            .trim()
            .strip_prefix(PREFIX)
            .context("Paste an Elsewhere link code.")?;
        ensure!(raw.len() < 8192, "Invalid link code.");
        let ticket: Ticket =
            serde_json::from_slice(&B64.decode(raw).context("Invalid link code.")?)
                .context("Invalid link code.")?;
        ticket.host.validate()?;
        ensure!(
            ticket.host.id != self.id(),
            "This code belongs to this computer. Paste it on a different computer."
        );
        ensure!(
            !self.0.catalog.read().peers.contains_key(&ticket.host.id),
            "This computer is already linked."
        );
        ensure!(ticket.token.len() == 43, "Invalid link code.");
        let peer = &ticket.host;
        let cancel = CancellationToken::new();
        {
            let mut links = self.0.links.lock();
            ensure!(
                links.outgoing.is_none() && links.incoming.is_none(),
                "A link request is already in progress."
            );
            links.invite = None;
            links.outgoing = Some((
                LinkRequest {
                    id: peer.id.clone(),
                    name: peer.name.clone(),
                    os: peer.os.clone(),
                    check: verification(&peer.id, self.id(), &ticket.token),
                },
                cancel.clone(),
            ));
        }
        self.0.signals.ui();
        let request = async {
            let addr = self.address(peer)?;
            let conn=timeout(Duration::from_secs(15),self.0.endpoint.connect(addr,ALPN)).await
                .context("Could not reach the other computer. Check that both are online and using the same network mode.")??;
            let exchange = async {
                let (mut tx, mut rx) = conn.open_bi().await?;
                protocol::send(
                    &mut tx,
                    &Request::Pair {
                        device: self.profile(),
                        token: ticket.token,
                    },
                )
                .await?;
                tx.finish()?;
                let reply: Response = protocol::receive(&mut rx, 8192).await?;
                match reply {
                    Response::Paired(device) if device.id == peer.id => self.remember(device),
                    _ => bail!("The code expired, was already used, or the link was declined."),
                }
            };
            timeout(APPROVAL + Duration::from_secs(10), exchange)
                .await
                .context("Link confirmation timed out.")?
        };
        let result = tokio::select! {
            r=request=>r,
            _=cancel.cancelled()=>Err(anyhow::anyhow!("Link request canceled.")),
        };
        self.0.links.lock().outgoing = None;
        self.0.signals.ui();
        result
    }
}
