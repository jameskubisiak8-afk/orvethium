# Orvethium

## An independent proof-of-work testnet

Orvethium is a Layer 1 cryptocurrency with its own genesis block, peer protocol, UTXO ledger and issuance schedule. Nodes arrive at a common history by verifying signatures, balances, rewards and proof of work. ORVM is the proposed ticker. An ORVM contains 100,000,000 Veth.

## Issuance

Genesis creates no outputs. Paid blocks start at height one, with a subsidy of 1,000,000,000 Veth. A subsidy era spans 1,050,000 blocks. Each new era halves the previous reward with integer rounding down. Summed across all eras, the schedule issues 20,999,999.8635 ORVM. A separate consensus check caps cumulative issuance at 21,000,000 ORVM. Founder allocation is zero.

Fees move existing coins from spenders to the miner. Consensus requires a fee of at least one Veth per signed transaction byte. A valid coinbase pays exactly the subsidy plus included fees.

## Ownership and settlement

An address identifies an Ed25519 public key. A payment references previously unspent outputs by transaction ID and index. Each input signs a domain-separated digest committing to the entire payment and its input position. Change is an explicit output. Nodes reject duplicate inputs, invalid signatures, unsupported encodings, and amounts outside the monetary range.

The wallet encrypts the signing seed locally. The node supplies public outputs and balances and receives signed transactions. A pending transaction earns its first confirmation when it enters the active chain. A competing branch can reverse confirmations.

## Mining and chain selection

Miners search header nonces with RandomX. Headers commit to the parent block, timestamp, Merkle root, height, epoch key, and difficulty. Nodes reproduce the hash using the protocol epoch key and verify the target before accepting the block. Difficulty adjusts every 16 paid blocks toward a 60-second interval.

The valid branch with the greatest sum of per-block difficulties wins. Equal-work branches use the lexicographically smaller tip hash. A node keeps branch-specific UTXO state so it can switch branches and reconsider detached payments.

## Network operation

Nodes discover neighbors via local mDNS or explicit bootstrap multiaddresses. libp2p authenticates and encrypts peer connections. Nodes independently verify received chain data and persist accepted blocks to SQLite. The explorer reads a node's active ledger and mempool. Its hash-rate estimate uses observed chainwork over elapsed block time, and its peer count describes that node's immediate connections.

## Experimental scope

New, low-hash-rate networks can be reorganized with little work. This software has no guaranteed monetary value. The implementation retains branch state in memory and replays stored blocks on startup. Scaling that design and independently reviewing consensus, monetary invariants and key handling are future work. Production launch requires independent security review, legal review and explicit project approval.
