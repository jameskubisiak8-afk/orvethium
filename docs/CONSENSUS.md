# Orvethium experimental testnet v1

Nodes share a genesis block, transaction format, issuance schedule and RandomX rules. A change to these rules requires explicit protocol coordination. Testnet ORVM has no guaranteed monetary value.

## Genesis and units

Genesis has height, difficulty, nonce and reward zero, version one, Unix timestamp 1704067200, and empty miner and transaction fields. Its previous ID and proof key contain 64 ASCII zeroes. Its Merkle root is the lowercase hexadecimal SHA-256 of the ASCII bytes `ORVT/testnet/empty/1`. Genesis is built in and creates no UTXO. Its ID is `92807ac79a09d82953a84a4b683bd0bb84cc01f6dcda46c5539b3b9ee57560f1`.

One ORVM equals 100,000,000 Veth. Every monetary value is an unsigned 64-bit integer in Veth. The maximum issued supply is 2,100,000,000,000,000 Veth. Heights 1 through 1,050,000 award 1,000,000,000 Veth each. For height h ≥ 1, the subsidy is that initial value shifted right by floor((h − 1) / 1,050,000) bits, becoming zero once there are no whole Veth left. Integer rounding gives a lifetime issuance of 20,999,999.86350000 ORVM. Nodes reject any addition of newly issued Veth that would exceed the cap. Founder allocation and premine both equal zero.

## Binary representation

JSON is a transport representation. Its spacing and field order have no effect on consensus. Every domain tag below consists of its ASCII spelling followed by a single zero byte, except the genesis empty-root tag described above. All integer fields are unsigned little-endian. A text field consists of its u64 byte length and its UTF-8 bytes. All hashes, signatures and public keys in text fields use lowercase hex. A list starts with a u64 item count. Byte strings labeled raw have no length prefix.

| Object | Fields in binary order |
| --- | --- |
| Header | Tag `ORVT/testnet/header/1`, u32 version, u64 height, text previous ID, text Merkle root, text RandomX key, u64 Unix timestamp, u64 difficulty, u64 nonce |
| Signed transaction | Tag `ORVT/testnet/tx/1`, input list, output list |
| Signed input | Text previous transaction ID, u32 output index, text signature |
| Output | Text address, u64 amount |
| Coinbase | Tag `ORVT/testnet/coinbase/1`, u64 height, text previous block ID, text miner address, u64 reward |

SHA-256 of the canonical signed transaction yields its ID. SHA-256 of the canonical header yields the block ID. SHA-256 of the canonical coinbase yields the coinbase ID. Block-size accounting sums the header length, coinbase length, eight bytes for the ordinary transaction count, and the lengths of all canonical signed transactions.

## Signatures and ownership

Addresses consist of the prefix `orvt1` and a 32-byte hex Ed25519 public key. Validation requires a decodable Ed25519 key and rejects small-order keys. A spend authorizes each input separately. Hash the transaction with SHA-256 after omitting every signature field, including its length. For input i, sign the concatenation of tag `ORVT/testnet/input/1`, this raw 32-byte digest and i as a u64. Use regular Ed25519 and strict signature verification against the key from the referenced UTXO. A signature occupies 64 bytes or 128 hex characters. Input and output order is significant.

A transaction contains 1–128 inputs and 1–128 positive-valued outputs. Every input must reference an unspent output on the parent block's branch. Within a block each outpoint may be spent once. New transaction outputs and coinbase outputs become spendable in the next block. Output indices are zero-based. Consensus rejects spending unknown outputs, signatures that fail verification, output sums above input sums, sums beyond the monetary cap, and arithmetic overflow. The fee equals total inputs minus total outputs. The minimum fee in Veth equals the number of bytes in the canonical signed transaction. A transaction with one input and two outputs occupies 416 bytes.

## Blocks and commitments

Each non-genesis header has version 1, a known parent, height exactly one above its parent, and a timestamp strictly greater than the parent's timestamp. Nodes defer acceptance of timestamps over 7,200 seconds ahead of their current Unix time. A block first seen too far in the future may pass admission later. This clock check is the only time-dependent input to validation.

Blocks may contain up to 256 ordinary transactions and 131,072 canonical bytes. Transactions must appear in strictly ascending order of transaction ID. The Merkle leaves are the raw 32-byte coinbase ID followed by the raw transaction IDs in block order. Pair adjacent leaves, duplicating an unpaired final leaf at each level. Each parent is a SHA-256 digest of tag `ORVT/testnet/merkle/1` followed by the two raw child digests. If only one leaf exists, its ID is the root.

The miner's reward must equal the subsidy plus the sum of transaction fees. Only the subsidy increases supply. A positive reward creates one UTXO at the coinbase ID, output index zero, payable to the miner address. A zero reward creates no UTXO. No transaction can insert an already-existing outpoint.

## RandomX and difficulty

Run standard RandomX on the canonical header, keyed with the raw bytes of the header's epoch key. Initially the key is the genesis ID. At heights 64, 2112, 4160 and every 2048 heights thereafter, select the ID of the ancestor 64 heights behind the candidate. Use that key until the next boundary. Key selection and difficulty follow the candidate's own ancestry. The implementation uses the upstream algorithm through Tari's Rust bindings. [RandomX](https://github.com/tevador/RandomX) · [randomx-rs](https://github.com/tari-project/randomx-rs)

Interpret the first eight bytes of the RandomX digest as an unsigned **big-endian** integer. Require that integer to be strictly less than floor(2⁶⁴ / difficulty). The first difficulty is 4. The target interval is 60 seconds. Retarget immediately after each completed group of 16 blocks. For example, height 17 uses timestamps from blocks 1 and 16. Let elapsed be the last timestamp minus the first timestamp in the group, clamped to [225, 3600] seconds. The next difficulty equals floor(previous difficulty × 900 / elapsed), clamped to [1, 4294967295]. Other heights inherit their parent's difficulty.

## Chain selection and pending transactions

A block contributes its validated difficulty to its branch's u128 cumulative work. Genesis contributes zero. Select the greatest cumulative work. If work ties, select the lexicographically smaller tip ID. Branch state includes the UTXO set and issued supply. When the active tip changes, the active state comes from the newly selected branch.

Local mempool policy accepts up to 512 valid transactions against confirmed UTXOs. Earlier admitted transactions reserve their inputs. When switching tips, revalidate prior pending transactions and then transactions from detached blocks. A transaction survives only if its inputs remain available and the current pool can admit it. This policy permits independent nodes to have different mempools.

## Interoperability vector

Take height 1, timestamp 1704067260, difficulty 4 and nonce 0, with no ordinary transactions. Use miner address `orvt1d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a`. The expected reward is 1,000,000,000 Veth.

| Result | Hex |
| --- | --- |
| Coinbase ID and Merkle root | `15e2d5c72fbda1642004eefb4129e6bce3a813f32dfa1c6c8595d29f12d65167` |
| Header ID | `55da1ad1685f86a0a34dcd9c04f99b3f4dad888e9b8f6a33404b98a8981b55c6` |
| RandomX digest | `ef6bae76a5f140f19d971bae8c46645a5aa1c4937b26f877a38eb20ce49760ed` |

The nonce fails the target because the prefix of the digest is at least 2⁶². The core tests check this vector and independently mine valid blocks to exercise branch validation.
