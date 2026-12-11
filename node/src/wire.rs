use async_trait::async_trait;
use futures::{
    io::{AsyncRead, AsyncWrite},
    AsyncReadExt, AsyncWriteExt,
};
use libp2p::{request_response, StreamProtocol};
use orvethium_core::{Block, Transaction};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io;

// Canonical blocks are at most 128 KiB. Transport allows JSON field names and framing.
pub const MAX_BODY: usize = 512 * 1024;
const MAX_QUERY: usize = 8 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Query {
    Next { locator: Vec<String> },
    Pending { after: Option<String> },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Reply {
    Next(Option<Block>),
    Pending(Option<Transaction>),
}

pub fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl Query {
    pub fn valid(&self) -> bool {
        match self {
            Self::Next { locator } => {
                !locator.is_empty() && locator.len() <= 80 && locator.iter().all(|s| is_hash(s))
            }
            Self::Pending { after } => after.as_deref().is_none_or(is_hash),
        }
    }
}

#[derive(Clone, Default)]
pub struct Codec;
fn bad(reason: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.to_string())
}
async fn read<T: DeserializeOwned>(io: &mut (impl AsyncRead + Unpin), max: usize) -> io::Result<T> {
    let mut bytes = Vec::new();
    io.take(max as u64 + 1).read_to_end(&mut bytes).await?;
    if bytes.len() > max {
        return Err(bad("wire message exceeds limit"));
    }
    serde_json::from_slice(&bytes).map_err(bad)
}
async fn write<T: Serialize>(
    io: &mut (impl AsyncWrite + Unpin),
    value: &T,
    max: usize,
) -> io::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(bad)?;
    if bytes.len() > max {
        return Err(bad("wire message exceeds limit"));
    }
    io.write_all(&bytes).await?;
    io.close().await
}

#[async_trait]
impl request_response::Codec for Codec {
    type Protocol = StreamProtocol;
    type Request = Query;
    type Response = Reply;
    async fn read_request<T: AsyncRead + Unpin + Send>(
        &mut self,
        _: &Self::Protocol,
        io: &mut T,
    ) -> io::Result<Query> {
        let q: Query = read(io, MAX_QUERY).await?;
        if !q.valid() {
            return Err(bad("invalid inventory request"));
        }
        Ok(q)
    }
    async fn read_response<T: AsyncRead + Unpin + Send>(
        &mut self,
        _: &Self::Protocol,
        io: &mut T,
    ) -> io::Result<Reply> {
        read(io, MAX_BODY).await
    }
    async fn write_request<T: AsyncWrite + Unpin + Send>(
        &mut self,
        _: &Self::Protocol,
        io: &mut T,
        value: Query,
    ) -> io::Result<()> {
        write(io, &value, MAX_QUERY).await
    }
    async fn write_response<T: AsyncWrite + Unpin + Send>(
        &mut self,
        _: &Self::Protocol,
        io: &mut T,
        value: Reply,
    ) -> io::Result<()> {
        write(io, &value, MAX_BODY).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::io::Cursor;
    use libp2p::request_response::Codec as _;
    #[tokio::test]
    async fn rejects_invalid_or_oversized_requests() {
        let proto = StreamProtocol::new("/orvethium/testnet/sync/1");
        let oversized = vec![b' '; MAX_QUERY + 1];
        for raw in [
            br#"{"Next":{"locator":[]}}"#.to_vec(),
            br#"{"Pending":{"after":"bad"}}"#.to_vec(),
            vec![0xff],
            oversized,
        ] {
            assert!(Codec
                .read_request(&proto, &mut Cursor::new(raw))
                .await
                .is_err());
        }
    }
    #[tokio::test]
    async fn mutated_inventory_frames_only_decode_to_bounded_valid_queries() {
        let protocol = StreamProtocol::new("/orvethium/testnet/sync/1");
        let original = serde_json::to_vec(&Query::Next {
            locator: vec!["a".repeat(64)],
        })
        .unwrap();
        for index in 0..original.len() {
            // Deterministic byte mutations keep parser regression runs reproducible.
            for byte in [0, b'"', b'[', b'}', b'0', b'x', 0xff] {
                let mut bytes = original.clone();
                bytes[index] = byte;
                if let Ok(parsed) = Codec.read_request(&protocol, &mut Cursor::new(bytes)).await {
                    assert!(parsed.valid());
                }
            }
        }
    }
    #[tokio::test]
    async fn rejects_oversized_response_even_if_json_prefix_is_valid() {
        let mut bytes = br#"{"Next":null}"#.to_vec();
        bytes.resize(MAX_BODY + 1, b' ');
        assert!(read::<Reply>(&mut Cursor::new(bytes), MAX_BODY)
            .await
            .is_err());
    }
}
