# Running an Orvethium testnet node

Build the node with `cargo build --locked -p orvethium-node`. Each instance uses its own SQLite database, peer identity, TCP listen port and HTTP port.

```sh
target/debug/orvethium-node --db node-a.sqlite --http 127.0.0.1:18731 --listen /ip4/0.0.0.0/tcp/18732
```

The node prints its peer ID and listen addresses. Supply a reachable address and the printed peer ID when bootstrapping another computer. For two processes on the same machine, the second instance can use the following arguments after substituting the first node’s actual ID.

```sh
target/debug/orvethium-node --db node-b.sqlite --http 127.0.0.1:18733 --listen /ip4/127.0.0.1/tcp/18734 --bootstrap /ip4/127.0.0.1/tcp/18732/p2p/PEER_ID
```

Local-network peers discover each other over mDNS. Use `--no-mdns` for a bootstrap-only experiment. Additional bootstrap addresses can be supplied by repeating `--bootstrap`. Public peers require a reachable TCP listener. There are no project-operated public seed nodes.

The local API binds to loopback. Read-only requests support cross-origin explorer clients. Native wallets and miners submit signed transactions and mined blocks through JSON POST requests. The node starts with mining disabled. Its only RandomX work is checking proofs received from elsewhere or replaying storage.

## HTTP API

| Method and path | Returned data |
| --- | --- |
| GET /api/status | Active height and tip, current mining difficulty, issued Veth, local peer count, pending count, estimated hash rate and next halving |
| GET /api/blocks | Latest 50 active blocks, newest first, including genesis when in range |
| GET /api/transactions | Up to 50 pending and recent confirmed transfers and coinbase payments |
| GET /api/peers | Connected libp2p peer IDs observed by this node |
| GET /api/address/{address} | Confirmed balance, available balance, pending incoming and outgoing Veth, available outputs and address history |
| GET /api/search/{identifier} | Block, transaction, or address details. Unknown identifiers return HTTP 404 |
| GET /api/template/{address} | Candidate block paying its coinbase to the supplied testnet address |
| POST /api/transaction | A signed transaction as the JSON body. Returns its txid on acceptance |
| POST /api/block | A complete mined block as the JSON body. Returns its hash and current active-chain membership on acceptance |

All monetary fields use integer Veth. Transaction totals include change. Per-address `incoming_veth` is the value of outputs paid to that address, including change, and `outgoing_veth` is the value of its consumed outputs. Subtract outgoing from incoming to compute the net effect. The available balance excludes confirmed outputs reserved by the mempool. Fees return to the miner and do not increase issued supply.

Hash rate divides cumulative expected work by elapsed header time across up to 120 intervals between mined blocks. It is unavailable until two mined blocks exist. Halving time multiplies the remaining block count by the 60-second target. The reported peer count covers direct connections to this node only.

## Wire protocol and persistence

The node uses libp2p TCP, Noise authentication and Yamux streams. Peers negotiate `/orvethium/testnet/sync/1`. Once per second each node requests the next active block after a list of known hashes, and one pending transaction in hash order. The list includes the peer-specific sync cursor, recent block hashes, progressively older ancestors and genesis. This lets nodes receive an entire competing branch even while the local chain still has more cumulative work. Each received block passes the consensus validator before the cursor advances. Pending transactions are revalidated locally.

Request bodies are limited to 8 KiB, response and local submission bodies to 512 KiB, locators to 80 IDs, and concurrent request streams to four per connection. A node permits up to 24 peer connections and a single connection per peer. It disconnects peers after three invalid block or protocol responses, or more than 80 inbound requests in ten seconds. Temporary exclusions last two minutes and are bounded to 1,024 identities.

The `.peer-key` file beside the chain database stores this node’s private libp2p identity. Keep it private. A live node has exclusive use of its SQLite database. Validated blocks from all branches and active-tip metadata commit atomically. Startup verifies SQLite integrity and replays the stored block history, checks every identifier and consensus rule, and checks the reconstructed tip. Stop the node before copying the database and include any SQLite journal files. Unconfirmed transactions stay in memory and can be relearned from peers.

## Three-process integration test

```sh
cargo build --locked -p orvethium-node -p orvethium-wallet -p orvethium-miner
python3 scripts/three-node-test.py --mine
```

The flag explicitly enables two blocks of test mining on one CPU worker. The test creates two encrypted wallets and three isolated loopback nodes linked in a line. It verifies the first coinbase, a signed payment of 1.25 ORVM, mempool propagation, confirmed balances on all three nodes, explorer queries, restart replay and rejection of a damaged ledger. It cleans up its processes, keys and temporary databases. To preserve just the verified public chain, append `--export-ledger PATH` and use a new destination file.

The experimental node keeps branch states in memory and derives explorer views from the active chain. Database replay and query costs grow with the chain. This version is intended for small test networks.

For CI, build only `orvethium-node` and run `python3 scripts/three-node-test.py --replay`. This exercises the same three-process relay, confirmation and persistence checks using a previously mined pair of public blocks and their signed transaction from `tests/fixtures/three-node-blocks.json`. Every node checks both recorded RandomX proofs.
