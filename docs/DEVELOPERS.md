# Developer documentation

## Build the testnet tools

Install stable Rust and Cargo, a C/C++ compiler, CMake, make, pkg-config, and Git. Use Node.js 22.12 or later with npm for the interfaces. The desktop wallet also uses the native Tauri 2 system libraries.

```sh
git clone https://github.com/jameskubisiak8-afk/orvethium.git
cd orvethium
cargo build --workspace --locked
cargo test --workspace --locked
```

## Run a node

```sh
cargo run -p orvethium-node -- --db orvethium-testnet.sqlite
```

The default local HTTP endpoint is 127.0.0.1:18731. Peers listen on TCP 18732. Each node needs its own database and peer identity. Computers on the same LAN can discover each other with mDNS. To connect routed networks, pass the reachable address printed by your bootstrap peer via `--bootstrap`. Replace any wildcard listen address with the peer's reachable IP. No public seed service is required.

## Create and back up a wallet

```sh
cargo run -p orvethium-wallet -- --file alice.orvw create
cargo run -p orvethium-wallet -- --file alice.orvw backup alice-backup.orvw
cargo run -p orvethium-wallet -- --file restored.orvw restore alice-backup.orvw
```

Create a second wallet with a different file name. Save the encrypted backup and its password separately. An address can be shared publicly. Keep wallet files, passphrases, and the node's peer-key file private.

## Mine and transfer

Copy the receiving address printed at wallet creation into the miner command. Run the miner in a separate terminal. This bounded session uses one worker and exits after one accepted block.

```sh
cargo run -p orvethium-miner -- start --address YOUR_ADDRESS --threads 1 --cpu-percent 50 --blocks 1
cargo run -p orvethium-wallet -- --file alice.orvw estimate RECIPIENT_ADDRESS 1.25
cargo run -p orvethium-wallet -- --file alice.orvw send RECIPIENT_ADDRESS 1.25
cargo run -p orvethium-wallet -- --file alice.orvw balance
```

Run the bounded miner again to confirm the payment. Use the miner's `history --address YOUR_ADDRESS` command to see active-chain rewards. Continuous foreground mining stops on Ctrl+C. The CLI provides optional memory and CPU temperature limits.

## Mining dashboard

Start the local node, build the miner, and serve the bundled React controls from the repository.

```sh
cargo build --locked -p orvethium-miner
cd miner/dashboard
npm ci && npm run build && npm start
```

Open the printed local URL, set an address and resource limits, then start the miner explicitly. Stop the session from the dashboard or shut down the foreground server.

## Run Orvethium Scan

```sh
cd website
npm ci
npm run dev
```

Open the displayed local URL and choose Explorer. The development and preview servers proxy /api to the local node. The public GitHub Pages site starts with a labeled capture of the verified two-block session. Select **My local node** to request live read-only data from 127.0.0.1:18731. Other static deployments can proxy a read-only explorer API at the same origin. Keep the full node RPC on loopback.

## Desktop wallet

Install the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform. On Ubuntu 24.04 the Linux build uses WebKitGTK 4.1, GTK 3, a C/C++ toolchain and the development packages listed in the repository workflow. Start a local node and open a separate terminal.

```sh
cd wallet/desktop
npm ci
npm run tauri dev
```

To build a Linux Debian package, run `npm run tauri build -- --bundles deb`. Use the packaged desktop app or the CLI with the same encrypted vault format.

From `wallet/desktop`, use `npm ci` and then `npm run tauri build -- --bundles msi -- --locked` on Windows or `npm run tauri build -- --bundles app -- --locked` on macOS. The output is under `src-tauri/target/release/bundle/`. The manual **Native testnet verification** workflow checks these packages with the `desktop` option. The `cli` option verifies signed testnet block replay on both platforms.

## Integration test

From the repository root, run the following with Python 3 and the debug binaries built above. The flag explicitly enables two foreground, single-thread test blocks. The three nodes, temporary wallets and miner sessions are cleaned up when the test exits.

```sh
python3 scripts/three-node-test.py --mine
```

The [node API reference](https://github.com/jameskubisiak8-afk/orvethium/blob/main/docs/NODE.md) lists the HTTP routes, peer protocol and operational limits. See the [consensus specification](https://github.com/jameskubisiak8-afk/orvethium/blob/main/docs/CONSENSUS.md) for byte encodings and validation rules.
