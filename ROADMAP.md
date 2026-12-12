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

## Two-host testnet soak · December 11, 2026

**Recovery passed.** Two Ubuntu 24.04.5 KVM guests ran the released Linux node on one physical workstation. Each guest had its own kernel, peer identity and SQLite disk. The guests communicated over a private Ethernet link. Hosting and service charges were **$0**. Local electricity was unmetered.

| Recovery observation | Measured result |
| --- | --- |
| Before disconnect | Both peers connected at height 8 |
| During disconnect | Both processes stayed up with zero peers. A reached height 24 while B held height 8. The link was down for 117.713 s. |
| After link restoration | Peers rediscovered each other in 15.760 s via the configured bootstrap address. B recovered all 16 missing blocks within 31.311 s of restoration. |
| Ledger proof | Both reported tip `397b0ac51b8c1f93b767c9b5cd6cc966b9b156e8ad2b83c97d050c3c24e4a66b`, 240 ORVM issued, a 3.75 ORVM recipient balance, and one confirmation for the payment included at height 24. |
| Restart check | After eight more blocks, both databases passed SQLite integrity checks. Both nodes restarted with their original peer IDs and agreed at height 32. |

**Storage per VM, genesis to height 32.** These are logical file sizes in bytes. The figures were identical on A and B. The checkpointed main file grew **20 KiB** (640 bytes per block over this sample). The live footprint also includes the write-ahead log and shared-memory file.

| Measurement | Genesis | Height 32 | Growth |
| --- | ---: | ---: | ---: |
| Checkpointed SQLite main file | 20,480 | 40,960 | +20,480 |
| Live main file + WAL + SHM | 53,248 | 485,880 | +432,632 |
| Serialized block bodies in SQLite | 0 | 15,418 | +15,418 |

At height 32, the live WAL accounted for 432,632 bytes and the live SHM file for 32,768 bytes. After checkpointing, the WAL held zero bytes and a 32,768-byte SHM file remained on both guests. VM images, logs and peer keys are outside these figures.

The approved local miner generated **48 real blocks and five signed transfers** with one worker capped at 50% CPU, then stopped. Headers were assigned 60-second intervals for reproducibility. During the experiment only A received block submissions. B obtained the blocks from A over libp2p. [Public workload and hashes](tests/fixtures/soak-v1/metadata.json) · [Recovery measurements](docs/soaks/2026-12-11/recovery.json) · [Timestamped observations](docs/soaks/2026-12-11/recovery-observations.jsonl)

### 24-hour observation window

Started December 11 at **4:10:45 p.m. Central**, with both nodes connected at height 32. The scheduled endpoint is December 12 at **4:10:45 p.m. Central**. The monitor samples both VMs every five minutes and releases the remaining 16 previously mined blocks to A over the window. It checks peer identity, connectivity, tip, height, supply and live storage. [Initial monitor sample and settings](docs/soaks/2026-12-11/monitor-start.json)

On the test workstation, samples are under `.build/soak/results/24h/samples/`. At the end of the window the controller writes `summary.json` and records the measured outcome below in the local checkout. Both node services can stay online afterward. The workstation must stay awake with the project drive mounted. Local shutdown and resume commands are in `.build/soak/README-run.txt`.

**December 12 recovery update.** Both nodes agreed in the first 19 five-minute samples, ending at 5:40 p.m. Central on December 11 at height 33. The next 190 scheduled samples are missing. Both VMs restarted from their existing disks and reconnected at height 33. Monitoring resumed at 9:40 a.m. Central on December 12. A then accepted the 11 scheduled blocks through height 44, and a direct check found both peers connected with the same block hash. This gap leaves uninterrupted 24-hour operation unverified.

<!-- orvethium-soak-pending:20261211T221045Z -->

## Next engineering milestone

Review the completed observation window, including any missed samples and the height-48 storage delta. A multi-machine WAN test and a competing-branch reorganization soak remain open. Independent wallet and node threat-model review and Windows and macOS release packaging also remain open. Production launch requires independent security review, legal review and explicit approval.
