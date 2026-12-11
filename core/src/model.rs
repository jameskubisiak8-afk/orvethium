use anyhow::{ensure, Context, Result};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub type Hash = String;
pub type Address = String;
pub(crate) const MAX_IO: usize = 128;
pub(crate) const TX_TAG: &[u8] = b"ORVT/testnet/tx/1\0";

#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutPoint {
    pub txid: Hash,
    pub index: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub previous: OutPoint,
    pub signature: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub address: Address,
    pub value: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transaction {
    pub inputs: Vec<Input>,
    pub outputs: Vec<Output>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub version: u32,
    pub height: u64,
    pub previous: Hash,
    pub merkle_root: Hash,
    pub pow_key: Hash,
    pub timestamp: u64,
    pub difficulty: u64,
    pub nonce: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub header: Header,
    pub miner: Address,
    pub reward: u64,
    pub transactions: Vec<Transaction>,
}

// All variable fields carry an unsigned 64-bit byte/count prefix. On supported
// platforms a slice's length fits into u64, including prior to validation.
fn put_len(bytes: &mut Vec<u8>, len: usize) {
    bytes.extend((len as u64).to_le_bytes());
}
fn put_text(bytes: &mut Vec<u8>, value: &str) {
    put_len(bytes, value.len());
    bytes.extend(value.as_bytes());
}

pub(crate) fn hex_field(value: &str, bytes: usize) -> bool {
    value.len() == bytes * 2
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn verify_key(address: &str) -> Result<VerifyingKey> {
    let key = address
        .strip_prefix("orvt1")
        .context("wrong address prefix")?;
    ensure!(hex_field(key, 32), "incorrect address encoding");
    let mut bytes = [0; 32];
    hex::decode_to_slice(key, &mut bytes)?;
    let key = VerifyingKey::from_bytes(&bytes)?;
    ensure!(!key.is_weak(), "weak public key");
    Ok(key)
}

pub fn validate_address(address: &str) -> bool {
    verify_key(address).is_ok()
}

pub fn address_from_seed(seed: &[u8; 32]) -> Address {
    let pubkey = SigningKey::from_bytes(seed).verifying_key();
    format!("orvt1{}", hex::encode(pubkey.as_bytes()))
}

pub fn sign_transaction(tx: &mut Transaction, seed: &[u8; 32]) -> Result<()> {
    tx.check_structure()?;
    let key = SigningKey::from_bytes(seed);
    let digest = tx.signing_digest();
    for (index, input) in tx.inputs.iter_mut().enumerate() {
        input.signature = hex::encode(key.sign(&signing_message(&digest, index)).to_bytes());
    }
    Ok(())
}

fn signing_message(digest: &[u8; 32], index: usize) -> Vec<u8> {
    let mut message = b"ORVT/testnet/input/1\0".to_vec();
    message.extend(digest);
    message.extend((index as u64).to_le_bytes());
    message
}

pub(crate) fn verify_input(
    address: &str,
    signature: &str,
    digest: &[u8; 32],
    index: usize,
) -> Result<()> {
    ensure!(hex_field(signature, 64), "invalid signature encoding");
    let signature = Signature::from_slice(&hex::decode(signature)?)?;
    verify_key(address)?.verify_strict(&signing_message(digest, index), &signature)?;
    Ok(())
}

impl Transaction {
    fn encode(&self, signed: bool) -> Vec<u8> {
        let mut bytes = TX_TAG.to_vec();
        put_len(&mut bytes, self.inputs.len());
        for input in &self.inputs {
            put_text(&mut bytes, &input.previous.txid);
            bytes.extend(input.previous.index.to_le_bytes());
            if signed {
                put_text(&mut bytes, &input.signature);
            }
        }
        put_len(&mut bytes, self.outputs.len());
        for output in &self.outputs {
            put_text(&mut bytes, &output.address);
            bytes.extend(output.value.to_le_bytes());
        }
        bytes
    }

    pub fn canonical_bytes(&self) -> Vec<u8> {
        self.encode(true)
    }
    pub fn id(&self) -> Hash {
        hex::encode(Sha256::digest(self.canonical_bytes()))
    }
    pub(crate) fn signing_digest(&self) -> [u8; 32] {
        Sha256::digest(self.encode(false)).into()
    }
    pub(crate) fn check_structure(&self) -> Result<()> {
        ensure!(
            (1..=MAX_IO).contains(&self.inputs.len()),
            "invalid input count"
        );
        ensure!(
            (1..=MAX_IO).contains(&self.outputs.len()),
            "invalid output count"
        );
        for input in &self.inputs {
            ensure!(hex_field(&input.previous.txid, 32), "invalid outpoint ID");
        }
        for output in &self.outputs {
            ensure!(
                output.value > 0 && output.value <= crate::MAX_SUPPLY,
                "invalid output amount"
            );
            ensure!(validate_address(&output.address), "invalid output address");
        }
        Ok(())
    }
    /// Project the exact signed byte length, including space for signatures.
    pub fn minimum_fee(&self) -> Result<u64> {
        ensure!(
            (1..=MAX_IO).contains(&self.inputs.len()),
            "invalid input count"
        );
        ensure!(
            (1..=MAX_IO).contains(&self.outputs.len()),
            "invalid output count"
        );
        // Header + input count + output count. An input contains its outpoint
        // and signature, an output its address and amount.
        Ok((TX_TAG.len()
            + 16
            + self.inputs.len() * (8 + 64 + 4 + 8 + 128)
            + self.outputs.len() * (8 + 69 + 8)) as u64)
    }
}

impl Header {
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut bytes = b"ORVT/testnet/header/1\0".to_vec();
        bytes.extend(self.version.to_le_bytes());
        bytes.extend(self.height.to_le_bytes());
        put_text(&mut bytes, &self.previous);
        put_text(&mut bytes, &self.merkle_root);
        put_text(&mut bytes, &self.pow_key);
        bytes.extend(self.timestamp.to_le_bytes());
        bytes.extend(self.difficulty.to_le_bytes());
        bytes.extend(self.nonce.to_le_bytes());
        bytes
    }
}

impl Block {
    pub fn genesis() -> Self {
        Self {
            header: Header {
                version: 1,
                height: 0,
                previous: "0".repeat(64),
                merkle_root: hex::encode(Sha256::digest(b"ORVT/testnet/empty/1")),
                pow_key: "0".repeat(64),
                timestamp: 1_704_067_200,
                difficulty: 0,
                nonce: 0,
            },
            miner: String::new(),
            reward: 0,
            transactions: Vec::new(),
        }
    }
    pub fn id(&self) -> Hash {
        hex::encode(Sha256::digest(self.header.canonical_bytes()))
    }
    fn coinbase_bytes(&self) -> Vec<u8> {
        let mut bytes = b"ORVT/testnet/coinbase/1\0".to_vec();
        bytes.extend(self.header.height.to_le_bytes());
        put_text(&mut bytes, &self.header.previous);
        put_text(&mut bytes, &self.miner);
        bytes.extend(self.reward.to_le_bytes());
        bytes
    }
    pub fn coinbase_id(&self) -> Hash {
        hex::encode(Sha256::digest(self.coinbase_bytes()))
    }
    pub fn merkle_root(&self) -> Hash {
        if self.header.height == 0 {
            return Block::genesis().header.merkle_root;
        }
        let mut level: Vec<[u8; 32]> = vec![Sha256::digest(self.coinbase_bytes()).into()];
        for tx in &self.transactions {
            level.push(Sha256::digest(tx.canonical_bytes()).into());
        }
        while level.len() > 1 {
            let mut parents = Vec::with_capacity(level.len().div_ceil(2));
            for pair in level.chunks(2) {
                let mut digest = Sha256::new();
                digest.update(b"ORVT/testnet/merkle/1\0");
                digest.update(pair[0]);
                digest.update(pair.get(1).unwrap_or(&pair[0]));
                parents.push(digest.finalize().into());
            }
            level = parents;
        }
        hex::encode(level[0])
    }
    pub(crate) fn base_size(&self) -> usize {
        self.header.canonical_bytes().len() + self.coinbase_bytes().len() + 8
    }
}
