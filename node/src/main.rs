mod api;
mod explorer;
mod networking;
mod storage;
mod wire;

use anyhow::{ensure, Result};
use clap::Parser;
use libp2p::Multiaddr;
use std::{future::IntoFuture, net::SocketAddr, path::PathBuf};
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(version, about = "Orvethium experimental testnet node")]
struct Options {
    /// Local SQLite chain file. Each node must have its own file.
    #[arg(long, default_value = "orvethium-testnet.sqlite")]
    db: PathBuf,
    /// Loopback HTTP API for wallets, miners and explorers
    #[arg(long, default_value = "127.0.0.1:18731")]
    http: SocketAddr,
    /// libp2p TCP listen multiaddress
    #[arg(long, default_value = "/ip4/0.0.0.0/tcp/18732")]
    listen: Multiaddr,
    /// Bootstrap multiaddress, optionally ending in /p2p/PEER_ID. Repeat for more peers.
    #[arg(long)]
    bootstrap: Vec<Multiaddr>,
    /// Disable local-network peer discovery
    #[arg(long)]
    no_mdns: bool,
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let opts = Options::parse();
    ensure!(
        opts.http.ip().is_loopback(),
        "--http must bind a loopback address"
    );
    let service = storage::Service::start(opts.db.clone())?;
    let http = TcpListener::bind(opts.http).await?;
    let swarm = networking::build(networking::identity_for_db(&opts.db)?, opts.no_mdns)?;
    let peer_id = swarm.local_peer_id().to_string();
    let state = api::State::new(service.clone(), peer_id.clone());
    eprintln!(
        "Orvethium experimental testnet | local API http://{} | peer {}",
        http.local_addr()?,
        peer_id
    );
    tokio::select! {
        result = networking::run(swarm, service, state.peers.clone(), opts.listen, opts.bootstrap) => result?,
        result = axum::serve(http, api::routes(state)).into_future() => result?,
        result = tokio::signal::ctrl_c() => result?,
    }
    Ok(())
}
