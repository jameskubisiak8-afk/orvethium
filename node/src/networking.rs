use crate::{
    storage::Service,
    wire::{Codec, Query, Reply},
};
use anyhow::{ensure, Result};
use futures::StreamExt;
use libp2p::{
    connection_limits, identity, mdns, noise,
    request_response::{self as rr, Message, OutboundRequestId, ProtocolSupport},
    swarm::{behaviour::toggle::Toggle, dial_opts::DialOpts, NetworkBehaviour, SwarmEvent},
    tcp, yamux, Multiaddr, PeerId, StreamProtocol, Swarm, SwarmBuilder,
};
use orvethium_core::Chain;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

pub type Peers = Arc<RwLock<Vec<String>>>;

pub fn identity_for_db(path: &Path) -> Result<identity::Keypair> {
    use std::io::Write;
    let mut name = path.as_os_str().to_owned();
    name.push(".peer-key");
    let file = Path::new(&name);
    match std::fs::read(file) {
        Ok(bytes) => Ok(identity::Keypair::from_protobuf_encoding(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let key = identity::Keypair::generate_ed25519();
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut f = options.open(file)?;
            f.write_all(&key.to_protobuf_encoding()?)?;
            f.sync_all()?;
            Ok(key)
        }
        Err(e) => Err(e.into()),
    }
}

// libp2p's derive emits a conversion for the connection limiter's uninhabited
// event type. Scope the lint allowance to the generated behaviour.
#[allow(unreachable_code)]
mod behaviour {
    use super::*;
    #[derive(NetworkBehaviour)]
    pub struct Behaviour {
        pub(super) exchange: rr::Behaviour<Codec>,
        pub(super) discovery: Toggle<mdns::tokio::Behaviour>,
        pub(super) limits: connection_limits::Behaviour,
    }
}
pub use behaviour::Behaviour;
use behaviour::BehaviourEvent;

pub fn build(identity: identity::Keypair, no_mdns: bool) -> Result<Swarm<Behaviour>> {
    let discovery = if no_mdns {
        None
    } else {
        Some(mdns::tokio::Behaviour::new(
            mdns::Config::default(),
            identity.public().to_peer_id(),
        )?)
    };
    let limits = connection_limits::ConnectionLimits::default()
        .with_max_pending_incoming(Some(16))
        .with_max_pending_outgoing(Some(16))
        .with_max_established(Some(24))
        .with_max_established_per_peer(Some(1));
    Ok(SwarmBuilder::with_existing_identity(identity)
        .with_tokio()
        .with_tcp(
            tcp::Config::default(),
            noise::Config::new,
            yamux::Config::default,
        )?
        .with_behaviour(|_| Behaviour {
            exchange: rr::Behaviour::with_codec(
                Codec,
                [(
                    StreamProtocol::new("/orvethium/testnet/sync/1"),
                    ProtocolSupport::Full,
                )],
                rr::Config::default()
                    .with_request_timeout(Duration::from_secs(30))
                    .with_max_concurrent_streams(4),
            ),
            discovery: discovery.into(),
            limits: connection_limits::Behaviour::new(limits),
        })?
        .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(90)))
        .build())
}

fn locator(chain: &Chain, cursor: Option<String>) -> Vec<String> {
    let active = chain.active_blocks();
    let mut hashes = Vec::new();
    if let Some(cursor) = cursor {
        hashes.push(cursor);
    }
    let mut index = active.len() - 1;
    let mut step = 1usize;
    loop {
        let hash = active[index].id();
        if hashes.last() != Some(&hash) {
            hashes.push(hash);
        }
        if index == 0 {
            break;
        }
        index = index.saturating_sub(step);
        if hashes.len() >= 10 {
            step = step.saturating_mul(2);
        }
    }
    hashes
}

fn answer(chain: &Chain, query: Query) -> Reply {
    match query {
        Query::Next { locator } => {
            let active = chain.active_blocks();
            // Resolve each advertised locator through the DAG, then check canonical membership by height.
            let next = locator
                .iter()
                .find_map(|hash| {
                    let candidate = chain.get(hash)?;
                    let index = usize::try_from(candidate.header.height).ok()?;
                    active
                        .get(index)
                        .filter(|b| b.id() == *hash)
                        .map(|_| index + 1)
                })
                .and_then(|i| active.get(i).copied());
            Reply::Next(next.cloned())
        }
        Query::Pending { after } => {
            let next = chain
                .mempool()
                .into_iter()
                .map(|tx| (tx.id(), tx))
                .filter(|(id, _)| after.as_ref().is_none_or(|a| id > a))
                .min_by(|a, b| a.0.cmp(&b.0));
            Reply::Pending(next.map(|(_, tx)| tx))
        }
    }
}

struct PeerState {
    window: Instant,
    requests: u32,
    strikes: u8,
    cursor: Option<String>,
    after: Option<String>,
    active_block: bool,
    active_tx: bool,
}
impl Default for PeerState {
    fn default() -> Self {
        Self {
            window: Instant::now(),
            requests: 0,
            strikes: 0,
            cursor: None,
            after: None,
            active_block: false,
            active_tx: false,
        }
    }
}
impl PeerState {
    fn allow(&mut self) -> bool {
        if self.window.elapsed() >= Duration::from_secs(10) {
            self.window = Instant::now();
            self.requests = 0;
        }
        self.requests = self.requests.saturating_add(1);
        self.requests <= 80
    }
}

fn queue(
    swarm: &mut Swarm<Behaviour>,
    inflight: &mut HashMap<OutboundRequestId, (PeerId, Query)>,
    peer: PeerId,
    query: Query,
) {
    let id = swarm
        .behaviour_mut()
        .exchange
        .send_request(&peer, query.clone());
    inflight.insert(id, (peer, query));
}
fn clear_flag(node: &mut PeerState, q: &Query) {
    match q {
        Query::Next { .. } => node.active_block = false,
        Query::Pending { .. } => node.active_tx = false,
    }
}
fn update_peers(peers: &Peers, connected: &HashMap<PeerId, PeerState>) {
    *peers.write().unwrap() = connected.keys().map(ToString::to_string).collect();
}

// Unknown or conflicting pending spends can result from normal fork timing.
// An invalid block, mismatched reply or malformed frame counts against the peer.
async fn receive(
    service: &Service,
    node: &mut PeerState,
    query: Query,
    response: Reply,
) -> Result<()> {
    match (query, response) {
        (Query::Next { locator }, Reply::Next(Some(block))) => {
            ensure!(
                locator.contains(&block.header.previous),
                "mismatched synchronization parent"
            );
            node.cursor = Some(service.call(move |l| l.accept_block(block)).await?);
        }
        (Query::Next { .. }, Reply::Next(None)) => {}
        (Query::Pending { after }, Reply::Pending(Some(tx))) => {
            let id = tx.id();
            ensure!(
                after.is_none_or(|a| id > a),
                "unordered transaction response"
            );
            node.after = Some(id.clone());
            service
                .call(move |l| {
                    if !l.chain.mempool().iter().any(|t| t.id() == id) {
                        let _ = l.submit(tx);
                    }
                    Ok(())
                })
                .await?;
        }
        (Query::Pending { .. }, Reply::Pending(None)) => {
            node.after = None;
        }
        _ => anyhow::bail!("wrong response type"),
    }
    Ok(())
}

pub async fn run(
    mut swarm: Swarm<Behaviour>,
    service: Service,
    peers: Peers,
    listen: Multiaddr,
    bootstrap: Vec<Multiaddr>,
) -> Result<()> {
    swarm.listen_on(listen)?;
    for addr in &bootstrap {
        swarm.dial(addr.clone())?;
    }
    let mut connected = HashMap::<PeerId, PeerState>::new();
    let mut inflight = HashMap::new();
    let mut banned = HashMap::<PeerId, Instant>::new();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut reconnect = Instant::now();
    loop {
        let event = tokio::select! {
            _ = tick.tick() => None,
            event = swarm.select_next_some() => Some(event),
        };
        let Some(event) = event else {
            banned.retain(|_, when| when.elapsed() < Duration::from_secs(120));
            if reconnect.elapsed() >= Duration::from_secs(15) {
                for addr in &bootstrap {
                    let known = addr.iter().last().and_then(|p| {
                        if let libp2p::multiaddr::Protocol::P2p(id) = p {
                            Some(id)
                        } else {
                            None
                        }
                    });
                    if known
                        .is_some_and(|id| connected.contains_key(&id) || banned.contains_key(&id))
                    {
                        continue;
                    }
                    let _ = swarm.dial(addr.clone());
                }
                // One side dials a discovered pair. Simultaneous connections can
                // otherwise race the one-connection-per-peer limit at both ends.
                let discovered: Vec<_> = swarm
                    .behaviour()
                    .discovery
                    .as_ref()
                    .into_iter()
                    .flat_map(|mdns| mdns.discovered_nodes().copied())
                    .filter(|id| {
                        *id > *swarm.local_peer_id()
                            && !connected.contains_key(id)
                            && !banned.contains_key(id)
                    })
                    .take(16)
                    .collect();
                for peer in discovered {
                    let _ = swarm.dial(DialOpts::peer_id(peer).build());
                }
                reconnect = Instant::now();
            }
            for (&peer, node) in &mut connected {
                if banned.contains_key(&peer) {
                    continue;
                }
                if !node.active_block {
                    let cursor = node.cursor.clone();
                    if let Ok(locator) = service.call(move |l| Ok(locator(&l.chain, cursor))).await
                    {
                        queue(&mut swarm, &mut inflight, peer, Query::Next { locator });
                        node.active_block = true;
                    }
                }
                if !node.active_tx {
                    queue(
                        &mut swarm,
                        &mut inflight,
                        peer,
                        Query::Pending {
                            after: node.after.clone(),
                        },
                    );
                    node.active_tx = true;
                }
            }
            continue;
        };
        match event {
            SwarmEvent::NewListenAddr { address, .. } => {
                eprintln!("P2P listening on {address}/p2p/{}", swarm.local_peer_id())
            }
            SwarmEvent::ListenerError { error, .. } => eprintln!("P2P listener error: {error}"),
            SwarmEvent::ListenerClosed { reason, .. } => {
                return Err(anyhow::anyhow!("P2P listener closed: {reason:?}"))
            }
            SwarmEvent::ConnectionEstablished { peer_id, .. } => {
                if banned.contains_key(&peer_id) {
                    let _ = swarm.disconnect_peer_id(peer_id);
                    continue;
                }
                connected.entry(peer_id).or_default();
                update_peers(&peers, &connected);
            }
            SwarmEvent::ConnectionClosed {
                peer_id,
                num_established: 0,
                ..
            } => {
                connected.remove(&peer_id);
                inflight.retain(|_, (p, _)| *p != peer_id);
                update_peers(&peers, &connected);
            }
            SwarmEvent::Behaviour(BehaviourEvent::Discovery(mdns::Event::Discovered(list))) => {
                for (id, addr) in list {
                    if !connected.contains_key(&id)
                        && !banned.contains_key(&id)
                        && id > *swarm.local_peer_id()
                    {
                        if let Ok(remote) = addr.with_p2p(id) {
                            let _ = swarm.dial(remote);
                        }
                    }
                }
            }
            SwarmEvent::Behaviour(BehaviourEvent::Exchange(event)) => {
                let peer = match &event {
                    rr::Event::Message { peer, .. }
                    | rr::Event::InboundFailure { peer, .. }
                    | rr::Event::OutboundFailure { peer, .. }
                    | rr::Event::ResponseSent { peer, .. } => *peer,
                };
                let Some(node) = connected.get_mut(&peer) else {
                    continue;
                };
                if banned.contains_key(&peer) {
                    continue;
                }
                match event {
                    rr::Event::Message {
                        message:
                            Message::Request {
                                request, channel, ..
                            },
                        ..
                    } => {
                        if node.allow() {
                            if let Ok(reply) =
                                service.call(move |l| Ok(answer(&l.chain, request))).await
                            {
                                let _ =
                                    swarm.behaviour_mut().exchange.send_response(channel, reply);
                            }
                        } else {
                            node.strikes = 3;
                        }
                    }
                    rr::Event::Message {
                        message:
                            Message::Response {
                                response,
                                request_id,
                            },
                        ..
                    } => {
                        if let Some((_, query)) = inflight.remove(&request_id) {
                            clear_flag(node, &query);
                            if receive(&service, node, query, response).await.is_err() {
                                node.strikes += 1;
                            }
                        }
                    }
                    rr::Event::OutboundFailure {
                        request_id, error, ..
                    } => {
                        if let Some((_, query)) = inflight.remove(&request_id) {
                            clear_flag(node, &query);
                        }
                        match error {
                            rr::OutboundFailure::UnsupportedProtocols => node.strikes = 3,
                            rr::OutboundFailure::Io(ref e)
                                if e.kind() == std::io::ErrorKind::InvalidData =>
                            {
                                node.strikes += 1
                            }
                            _ => {}
                        }
                    }
                    rr::Event::InboundFailure {
                        error: rr::InboundFailure::Io(_),
                        ..
                    } => node.strikes += 1,
                    _ => {}
                }
                if node.strikes >= 3 {
                    if banned.len() >= 1024 {
                        if let Some(old) = banned.iter().min_by_key(|(_, t)| *t).map(|(id, _)| *id)
                        {
                            banned.remove(&old);
                        }
                    }
                    banned.insert(peer, Instant::now());
                    let _ = swarm.disconnect_peer_id(peer);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_request_bursts() {
        let mut peer = PeerState::default();
        for _ in 0..80 {
            assert!(peer.allow());
        }
        assert!(!peer.allow());
        peer.window -= Duration::from_secs(10);
        assert!(peer.allow());
    }
    #[test]
    fn locator_contains_genesis_and_cursor() {
        let c = Chain::new();
        let cursor = "f".repeat(64);
        assert_eq!(
            locator(&c, Some(cursor.clone())),
            vec![cursor, c.tip().id()]
        );
    }
}
