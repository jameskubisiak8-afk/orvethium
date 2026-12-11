# Orvethium Wallet

The CLI and desktop application use the same Rust library to create encrypted wallets, select unspent outputs, calculate size-based fees and sign payments. Both work with the experimental Orvethium testnet. ORVM has no guaranteed monetary value.

## Command line

From the repository root, run `cargo build --locked -p orvethium-wallet`. Create a wallet in a directory you own. Each command prompts for the passphrase in the terminal.

```sh
target/debug/orvethium-wallet --file savings.orvw create
target/debug/orvethium-wallet --file savings.orvw address
target/debug/orvethium-wallet --file savings.orvw balance
target/debug/orvethium-wallet --file savings.orvw backup offline-backup.orvw
target/debug/orvethium-wallet --file recovered.orvw restore offline-backup.orvw
```

Use `estimate RECIPIENT AMOUNT_ORVM` to review a payment. The estimate reports the fee, change, and transfer amount in integer Veth. Use the returned fee in `send RECIPIENT AMOUNT_ORVM --max-fee-veth FEE`. The node’s receipt contains the transaction ID. Confirmation counts increase when blocks on the selected chain include the payment.

The default node is `http://127.0.0.1:18731`. Set `--node http://127.0.0.1:PORT` before the subcommand to use another local instance. Automated test harnesses can pipe one passphrase line through standard input with the global `--password-stdin` flag. The passphrase prompt avoids command-line arguments and shell history.

## Desktop

Install Rust, Node.js 22.12 or newer, npm and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/). On Linux the native webview uses GTK 3 and WebKitGTK 4.1. From the repository root, run the following commands.

```sh
cd wallet/desktop
npm ci
npm run tauri dev
```

For a release binary, run `npm run tauri build -- --no-bundle` in that directory. The executable is under `src-tauri/target/release/` unless `CARGO_TARGET_DIR` selects another location. On supported systems, `npm run tauri build` also invokes native packaging.

Select **Create encrypted wallet** on first use or **Restore from backup** to open a verified backup as a new local wallet. **Receive** shows a payment QR containing the receiving address. In **Send**, enter the recipient and amount, review the fee, then enter the passphrase to authorize the payment. **Backup** verifies the passphrase and ciphertext before writing an encrypted copy at a new path. A running node supplies balances and history, including pending transactions and confirmation counts. Both receiving and backup work offline.

## Wallet files

Each wallet contains one independently generated Ed25519 seed. Version 1 uses Argon2id v1.3 (64 MiB, three passes, one lane) with a random 16-byte salt to derive a 256-bit encryption key. XChaCha20-Poly1305 authenticates the seed and file header using a fresh 24-byte nonce. The seed stays in the Rust process. The node receives public addresses and signed transactions. The passphrase is needed to recover a wallet from backup.

The desktop file is `testnet.orvw` in the operating system’s app-data directory for `org.orvethium.testnet.wallet`. To use a CLI wallet on a fresh desktop installation, select **Restore from backup** and choose its encrypted file. Wallet creation, export and restore require an unused destination. Store a copy off-device and verify you can recover its address before relying on the backup.
