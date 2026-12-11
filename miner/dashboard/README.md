# Orvethium Miner dashboard

This local React interface starts idle. An explicit **Start mining** action launches the Rust RandomX miner as a child of the foreground dashboard server. The worker count, per-worker CPU duty cycle, memory budget and optional temperature limit apply to that session. Use **Stop mining** before changing settings.

## Start the dashboard

Build the Rust binaries and start a local testnet node from the repository root.

```sh
cargo build --workspace --locked
target/debug/orvethium-node
```

In another terminal, install the dashboard dependencies with Node.js 22.12 or later and serve the production build.

```sh
cd miner/dashboard
npm ci
npm run build
npm start
```

Open [the local dashboard](http://127.0.0.1:18740). Enter a testnet wallet's public receiving address. The session shows the worker's measured hash rate, current difficulty, blocks accepted on the active chain and CPU temperature when a supported Linux sensor is available. **Refresh rewards** reads confirmed coinbase payments and their current confirmation counts from the node. A reorganization can change this history.

The controller binds to IPv4 loopback. It checks the HTTP Host and Origin and requires a per-run action token. The controlling tab sends a heartbeat. Closing it requests shutdown, and losing the heartbeat stops the child after twenty seconds. A heavily throttled background tab may also expire. Closing the server closes the child's input pipe and signals its workers to stop. There is no automatic restart.

Set `ORV_NODE_PORT` to use a local node on a different port. `ORV_DASHBOARD_PORT` changes the dashboard port. The controller looks for a release binary followed by a debug binary under Cargo's target directory. Select a specific executable with an absolute `ORV_MINER_BIN` path in the server's environment.

## Tests

```sh
npm test
```

The server test checks the idle state and local session controls. To exercise a real mining session in Chromium, first build the workspace debug binaries as above, then run the following from this directory.

```sh
npx playwright install chromium
npm run test:browser -- --mine
```

The explicit mining test starts an isolated temporary node and one worker, observes a confirmed 10 ORVM reward, tests stopping from the browser, and closes a second session's tab to verify shutdown. It removes its temporary ledger and stops all test processes. Set `ORV_BIN_DIR` when testing a different binary directory.
