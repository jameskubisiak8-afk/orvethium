# Orvethium Network

An independent, decentralized, open-source digital currency.

**Experimental testnet. ORVM has no guaranteed monetary value.** Orvethium runs its own proof-of-work chain. Genesis issues zero coins. There is no founder allocation or premine.

[Official website](https://jameskubisiak8-afk.github.io/orvethium/) · [Orvethium Scan](https://jameskubisiak8-afk.github.io/orvethium/#/explorer) · [Testnet releases](https://github.com/jameskubisiak8-afk/orvethium/releases) · [Build and test results](https://github.com/jameskubisiak8-afk/orvethium/actions/workflows/testnet.yml)

| Consensus parameter | Testnet v1 |
| --- | --- |
| Unit | 1 ORVM = 100,000,000 Veth |
| Maximum supply | 21,000,000 ORVM |
| Initial subsidy | 10 ORVM |
| Halving interval | 1,050,000 paid blocks |
| Target interval | 60 seconds |
| Proof of work | RandomX |
| Minimum fee | 1 Veth per signed transaction byte |

## Run the network

Install stable Rust, a C/C++ compiler, CMake, make and pkg-config. Frontend builds also use Node.js 22.12 or later with npm.

```sh
cargo build --locked --workspace
cargo test --locked --workspace
target/debug/orvethium-node
```

The node starts with an empty genesis ledger and binds the wallet API to loopback port 18731. To join another instance, use its reachable libp2p address with `--bootstrap`. The node prints its listen address and peer ID. See the [peer and API guide](docs/NODE.md).

In a separate terminal, create a wallet and copy its public receiving address. Use that address with the miner. This command authorizes one foreground block and then exits.

```sh
target/debug/orvethium-wallet --file sender.orvw create
target/debug/orvethium-miner start --address YOUR_ADDRESS --threads 1 --blocks 1
target/debug/orvethium-wallet --file sender.orvw balance
```

Create a second wallet in a different file and use its address to send a payment. Fees, change and balances are calculated in whole Veth. Mine another block to confirm the transfer. See the [wallet guide](wallet/README.md) for backup, restore and spending commands.

## Run the interfaces

| Interface | From the repository root |
| --- | --- |
| Desktop wallet | `cd wallet/desktop && npm ci && npm run tauri dev` |
| Website and live explorer | `cd website && npm ci && npm run dev` |
| Local mining dashboard | `cd miner/dashboard && npm ci && npm run build && npm start` |
| Miner status and limits | `target/debug/orvethium-miner start --help` |
| Confirmed mining rewards | `target/debug/orvethium-miner history --address YOUR_ADDRESS` |

The desktop wallet uses native [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/). Scan reads the local node through the development server. The hosted site also offers a labeled archive of the verified three-node session. Select **My local node** to see your own ledger. The project operates no always-on public seed or RPC service.

## Reproduce the three-node test

```sh
python3 scripts/three-node-test.py --replay
python3 scripts/three-node-test.py --mine
```

The first command replays published, signed test vectors and verifies real proof of work. The second explicitly enables one-worker mining, creates two encrypted wallets, signs a fresh payment, confirms it across three independent nodes, and checks restart recovery and corruption rejection. Both runs use temporary data directories and stop their processes on exit.

## Protocol and implementation

- [Whitepaper](WHITEPAPER.md) and [consensus specification](docs/CONSENSUS.md)
- [Operator and developer guide](docs/DEVELOPERS.md)
- [Security scope](SECURITY.md) and [development checklist](ROADMAP.md)
- [MIT license](LICENSE)

The Rust workspace contains the consensus library in `core/`, the libp2p and SQLite node in `node/`, the miner in `miner/`, and shared wallet logic in `wallet/`. The Tauri desktop app has its own lockfile. The website and explorer share a React and TypeScript app in `website/`.
