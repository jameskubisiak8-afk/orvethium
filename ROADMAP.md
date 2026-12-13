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

The observation window ended at 2026-12-12T22:10:45.811+00:00 after 24.00 wall-clock hours. The monitor recorded 54 of 289 scheduled samples. 235 scheduled samples were missed and 0 recorded samples reported errors.

| Guest | Final height | Live SQLite at start | Live SQLite at end | Change |
| --- | ---: | ---: | ---: | ---: |
| A | 48 | 73,728 bytes | 288,000 bytes | +214,272 bytes |
| B | 48 | 73,728 bytes | 288,000 bytes | +214,272 bytes |

The sampled window was incomplete or interrupted. The two peers agreed at the final sample. Peer loss occurred in 0 observed samples and tip divergence in 0.
Both nodes reported block `ac748255f444cc0d284f786f5b240831dff13863011c353d407f7be8281bda2f` and an issued supply of 48,000,000,000 Veth.

### Block 48 verification · December 12

After the restart, A received the last four previously mined blocks early. B obtained them from A over the private peer link. Both retained their original peer identities, reported 480 ORVM issued, and matched the fixture's block 48 hash `ac748255f444cc0d284f786f5b240831dff13863011c353d407f7be8281bda2f`. The original monitoring window remains on its December 12 schedule.

| Live SQLite bytes per node | A | B |
| --- | ---: | ---: |
| Height 32, after checkpoint | 73,728 | 73,728 |
| Height 48 | 288,000 | 288,000 |
| Growth over 16 blocks | +214,272 | +214,272 |

At height 48 each node held 40,960 bytes in the main database, 214,272 in the write-ahead log and 32,768 in shared memory. Checkpoint timing affects these totals. [Timestamped measurements on both VMs](docs/soaks/2026-12-12/height-48.json)

On each VM, a checksum-verified copy of the live database and write-ahead log passed SQLite's integrity check and reopened at the expected block 48. After checkpointing the copies, each main database measured **49,152 bytes (48 KiB)**, up **8,192 bytes** from height 32 and **28,672 bytes** from genesis. The 48 stored block bodies occupied **23,366 bytes**. Both live nodes stayed online. [Measurements from the checkpointed copies](docs/soaks/2026-12-12/checkpointed-copies.json)

### Fresh 24-hour run at block 48

The same two peers started a separate observation window at **9:44:30 a.m. Central on December 12**, scheduled to end **9:44:30 a.m. Central on December 13**. The controller samples both nodes every five minutes. At fixed height 48 it checks the fixture hash, issued supply, peer identities, connectivity and live database sizes. Mining is off. Hosting and services cost $0. The first sample showed both peers connected and matching. [Opening sample](docs/soaks/2026-12-12/fresh-run-start.json)

At **11:14 a.m. Central on December 12**, both VMs matched at block 48 in all 19 scheduled checks so far, including the period when the separate GitHub runner connected. The monitor recorded no missing samples or errors over these first 90 minutes.

**Interruption and recovery.** On December 12, the last sample before the gap was at **11:54:31 a.m. Central**. The workstation and both VM guests rebooted. At **3:46:03 p.m. Central** monitoring resumed on the original schedule, with 45 five-minute samples missing. Both nodes recovered their original peer identities and matched the expected block-48 hash with one peer and 288,000 live SQLite bytes each. This window can measure recovery and final storage, but it cannot establish uninterrupted 24-hour operation.

The observation window ended at 2026-12-13T19:11:57.660+00:00 after 27.46 wall-clock hours. The monitor recorded 80 of 289 scheduled samples. 209 scheduled samples were missed and 0 recorded samples reported errors.

| Guest | Final height | Live SQLite at start | Live SQLite at end | Change |
| --- | ---: | ---: | ---: | ---: |
| A | 48 | 288,000 bytes | 288,000 bytes | +0 bytes |
| B | 48 | 288,000 bytes | 288,000 bytes | +0 bytes |

The sampled window was incomplete or interrupted. The two peers agreed at the final sample. Peer loss occurred in 0 observed samples and tip divergence in 0.
Both nodes reported block `ac748255f444cc0d284f786f5b240831dff13863011c353d407f7be8281bda2f` and an issued supply of 48,000,000,000 Veth.

### Competing-branch recovery · December 12

Two additional isolated node processes on the same VMs replayed previously mined branches from genesis. A reached three blocks while B independently confirmed a payment of 1.25 ORVM on a two-block branch. When B connected to A, it adopted A's higher-work branch. Both then showed zero for the losing recipient, 1.25 ORVM for the winning recipient, 30 ORVM issued and an empty pending pool. B retained those results after restarting with its peer disconnected. The block-48 nodes continued running on separate databases and ports. [Before, after and restart measurements](docs/soaks/2026-12-12/competing-branches.json)

### Six successive network partitions · December 12

Two additional test nodes stayed running across six cuts of their private peer link on the same VMs. At the first cut they built different branches from genesis using public signed blocks. On reconnection A switched to B's two-block branch. During the next cut A extended the other branch to three blocks. On reconnect B switched to A's branch, reversed a payment of 1.25 ORVM and credited the winning branch's recipient with 1.25 ORVM. Both pending transaction pools were empty.

| Reconnection | Agreed height | Seconds from restoring the link to observing agreement |
| ---: | ---: | ---: |
| 1 | 2 | 15.239 |
| 2 | 3 | 13.912 |
| 3 | 8 | 15.177 |
| 4 | 16 | 16.502 |
| 5 | 32 | 18.934 |
| 6 | 48 | 27.505 |

For the last four cuts, the nodes alternated accepting existing blocks while disconnected. No test node restarted. At every recovery both retained the original peer identities, agreed on the tip, reported the expected issued supply and showed matching recipient balances. At height 48 the winning recipient held 6.25 ORVM. This test took about two minutes on one physical workstation. [Per-round measurements](docs/soaks/2026-12-12/repeated-partitions.json)

### Native CLI and consensus checks · December 12

Windows Server 2022 x64 and macOS 15 on Apple silicon both built the three release command-line tools. On each platform the encrypted wallet tests passed, the RandomX digest matched the reference vector, and three nodes replayed a signed payment. The nodes also recovered after restart, rejected a damaged test ledger and adopted the higher-work branch. The checks used previously mined blocks. [Native test logs](https://github.com/jameskubisiak8-afk/orvethium/actions/runs/48994073409)

A local consensus test verified delayed RandomX key changes for two competing header histories through height 4,161. It checked the first three rotation boundaries and the surrounding heights on each branch. This test uses header fixtures. The live VM ledger is at block 48.

The desktop wallet also built as a Windows x64 MSI and a macOS Apple silicon application bundle. On Windows the test extracted the MSI and launched its wallet window. It created an encrypted wallet, displayed its receiving address and QR code, locked and unlocked it, then backed up and restored the same address using a preselected file path. The Linux package passed the same wallet interaction checks. On macOS the bundle metadata passed validation and the wallet process stayed running through its ten-second launch check. [Windows wallet and macOS startup logs](https://github.com/jameskubisiak8-afk/orvethium/actions/runs/48995614563)

### Cross-network peer check

The test uses a fresh node on a standard public-repository GitHub runner and a separate block-48 source on the workstation. Only the Orvethium peer connection crosses the private Tailscale network. The runner starts at genesis, checks the block hash, issued supply and recipient balance after syncing, interrupts the peer link, and verifies the ledger again after reconnecting. Both original 24-hour observation jobs keep their own data and schedules.

On December 12 the local rehearsal reached block 48, confirmed the 6.25 ORVM recipient balance, and reconnected in 13.036 seconds. The subsequent GitHub run used a newly authorized peer. [Runner workflow](.github/workflows/wan-test.yml)

The GitHub-hosted Ubuntu follower synced from empty genesis to block 48 in 48.300 s. After 8.002 s of observed isolation it reconnected in 14.056 s. Both nodes agreed on `ac748255f444cc0d284f786f5b240831dff13863011c353d407f7be8281bda2f`, 480 ORVM issued and a 6.25 ORVM test-recipient balance. The source sampling did not independently capture all three connection transitions. The peers used a private Tailscale connection between the workstation and GitHub. The run used existing signed blocks and a free standard runner. [GitHub Actions run](https://github.com/jameskubisiak8-afk/orvethium/actions/runs/49002250224)

## Next engineering milestone

The workstation and GitHub runner have verified cross-network sync and reconnection. Next, review the completed observation windows for missed samples, tip agreement and storage changes. Independent wallet and node security review, macOS wallet interaction tests, and distribution of signed desktop installers remain open. Production launch requires independent security review, legal review and explicit approval.
