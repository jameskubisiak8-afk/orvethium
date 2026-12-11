# Security

Orvethium is an experimental testnet with no guaranteed monetary value. The project has not undergone independent security review. Production use requires independent security and legal review and explicit approval.

Report a security issue privately using the repository's Security tab if private reporting is enabled. Otherwise contact the maintainer through their GitHub profile to arrange a private channel. Share the affected version, component and impact. Never attach signing seeds, wallet files, passwords or access tokens.

Wallets keep encrypted keys on the local device. Back up the encrypted wallet and keep its password separately. RPC is intended for a trusted loopback host. Peer connections use a separate port and identity key. Avoid exposing writable RPC through a reverse proxy. Incoming P2P data is untrusted and follows the same consensus checks as local submissions.

Small experimental networks can experience reorganizations and eclipsing. Retaining historical forks costs memory and disk. The explorer computes several views by scanning the local chain, and local operating-system access can expose live wallet secrets. Backups, encrypted key storage, request limits and consensus checks cover different failure modes.
