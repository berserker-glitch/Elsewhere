use crate::model::*;
use anyhow::{Result, ensure};
use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(crate) const MAX_FRAME: usize = 4 * 1024 * 1024;
pub(crate) const PAGE: usize = 96;
pub(crate) const INLINE: u64 = 4096;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Summary {
    // Optional for peers running 0.2 or 0.3.0. For display only, never a filesystem input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub ready: bool,
    pub paused: bool,
    pub seq: [i64; 2],
    pub ack: [i64; 2],
    pub rules: Rules,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Hello {
    pub device: Device,
    pub offers: Vec<Offer>,
    pub active: BTreeMap<String, Summary>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Change {
    pub seq: i64,
    pub entry: Entry,
    pub data: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Request {
    ServerFolder {
        space: String,
        create: Option<String>,
    },
    Pair {
        device: Device,
        token: String,
    },
    Hello(Hello),
    Changes {
        space: String,
        lane: usize,
        after: i64,
        rules: String,
    },
    Fetch {
        space: String,
        path: String,
        hash: String,
        offset: u64,
        rules: String,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Response {
    ServerFolder(crate::ServerFolder),
    ServerError(String),
    Paired(Device),
    Hello(Hello),
    Changes(Vec<Change>),
    Contents { length: u64 },
    Denied,
    Retry,
}

pub(crate) async fn send<T: Serialize>(stream: &mut SendStream, message: &T) -> Result<()> {
    let body = serde_json::to_vec(message)?;
    ensure!(body.len() <= MAX_FRAME, "Control message exceeds 4 MB.");
    stream.write_u32(body.len() as u32).await?;
    stream.write_all(&body).await?;
    Ok(())
}

pub(crate) async fn receive<T: DeserializeOwned>(
    stream: &mut RecvStream,
    limit: usize,
) -> Result<T> {
    let n = stream.read_u32().await? as usize;
    ensure!(n <= limit.min(MAX_FRAME), "Received an oversized message.");
    let mut body = vec![0; n];
    stream.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}
