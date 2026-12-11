# Development checklist

## Experimental testnet v0.1

- [x] Create the public MIT-licensed repository and push the source.
- [x] Build the Rust blockchain core with deterministic genesis, RandomX, retargeting, cumulative-work selection, SQLite replay and reorganization handling.
- [x] Verify UTXO ownership, Ed25519 signatures, byte-based fees and the supply ceiling.
- [x] Implement opt-in foreground CPU mining with thread, CPU and temperature limits.
- [x] Mine the first paid experimental block in a local test session.
- [x] Create two independent encrypted wallets.
- [x] Transfer 1.25000000 ORVM and confirm the payment on-chain.
- [x] Run three separate libp2p nodes, exercise sync and restart, and verify their active tip.
- [x] Build the Tauri desktop wallet and exercise its native webview.
- [x] Test the miner interface, stop behavior, accepted-block counter and reward history.
- [x] Build the live blockchain explorer and verify search against a persisted ledger.
- [x] Build the responsive website, protocol documentation and network statistics view.
- [x] Run automated consensus, storage, networking, mining and wallet security tests.
- [x] Publish the [verified experimental GitHub prerelease](https://github.com/jameskubisiak8-afk/orvethium/releases/tag/v0.1.0-testnet.1).

## Reproducible evidence

The first recorded local session mined two blocks, issued 20 ORVM, and transferred 1.25 ORVM between independently generated wallets. Three processes validated the same active tip and recipient balance. The keys were disposable. The repository distributes the two public signed blocks for deterministic replay.

| Record | Identifier |
| --- | --- |
| Genesis | `92807ac79a09d82953a84a4b683bd0bb84cc01f6dcda46c5539b3b9ee57560f1` |
| First paid block | `9de810e4dcf11f56ec2647677073003a0f74bd12a33de0dc5b2f212ddbe2fbe8` |
| Signed transfer | `46fec2d093de6ef52ba272632d4b866564dab06d3e2620b4aacdc02ebc5d09bf` |
| Confirming block | `06b8a7ba45a3fe3a6132038acfaf709a8cb4d1eef097ae7efd949d43a5c477b1` |

See the [public block fixture](tests/fixtures/three-node-blocks.json) and [integration test](scripts/three-node-test.py). The fixture is optional. A new node always starts from empty genesis.

The release commit passed all 24 Rust tests and all four [GitHub Actions jobs](https://github.com/jameskubisiak8-afk/orvethium/actions/runs/48876361124). The downloaded Linux CLI archive passed fresh mining and recorded replay tests on three nodes. The released desktop package was installed in a clean Ubuntu 24.04 amd64 container and passed native wallet creation, QR, lock, unlock, backup and restore checks.

## Next engineering milestone

Run an extended multi-host testnet soak. Measure memory and database growth during long syncs and reorganizations, exercise partitions and reconnections across machines, and review the wallet and node threat models independently. Windows and macOS release packaging remain unverified. Production launch requires independent security review, legal review and explicit approval.
