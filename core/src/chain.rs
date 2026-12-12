use crate::model::{hex_field, verify_input};
use crate::*;
use anyhow::{ensure, Context, Result};
use im::{HashMap, HashSet, OrdMap};
use std::cell::RefCell;
use std::collections::HashSet as LocalSet;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const RETARGET: u64 = 16;
const INITIAL_DIFFICULTY: u64 = 4;
const MAX_DIFFICULTY: u64 = u32::MAX as u64;
const MAX_POOL: usize = 512;

type Utxos = HashMap<OutPoint, Output>;

thread_local! {
    static VALIDATOR: RefCell<Pow> = RefCell::new(Pow::default());
}

#[derive(Clone)]
struct Entry {
    block: Block,
    coins: Utxos,
    supply: u64,
    work: u128,
    // The epoch anchor inherited by the next header, advanced at its delayed boundary.
    key: Hash,
}

#[derive(Clone)]
pub struct Chain {
    blocks: HashMap<Hash, Arc<Entry>>,
    tip: Hash,
    pool: OrdMap<Hash, Transaction>,
    reserved: HashSet<OutPoint>,
}

fn checked_money(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b)
        .filter(|n| *n <= MAX_SUPPLY)
        .context("monetary sum exceeds supply limit")
}

fn add_subsidy(issued: u64, height: u64) -> Result<u64> {
    checked_money(issued, subsidy(height))
}

fn verify_spend(tx: &Transaction, coins: &Utxos, spent: &mut LocalSet<OutPoint>) -> Result<u64> {
    tx.check_structure()?;
    let mut inputs = 0;
    let digest = tx.signing_digest();
    for (i, input) in tx.inputs.iter().enumerate() {
        ensure!(spent.insert(input.previous.clone()), "duplicate spend");
        let coin = coins
            .get(&input.previous)
            .context("missing or spent input")?;
        verify_input(&coin.address, &input.signature, &digest, i)?;
        inputs = checked_money(inputs, coin.value)?;
    }
    let outputs = tx
        .outputs
        .iter()
        .try_fold(0, |sum, out| checked_money(sum, out.value))?;
    let fee = inputs
        .checked_sub(outputs)
        .context("outputs exceed inputs")?;
    ensure!(fee >= tx.minimum_fee()?, "fee below size minimum");
    Ok(fee)
}

impl Default for Chain {
    fn default() -> Self {
        Self::new()
    }
}

impl Chain {
    pub fn new() -> Self {
        let genesis = Block::genesis();
        let tip = genesis.id();
        let entry = Entry {
            block: genesis,
            coins: Utxos::new(),
            supply: 0,
            work: 0,
            key: tip.clone(),
        };
        Self {
            blocks: HashMap::unit(tip.clone(), Arc::new(entry)),
            tip,
            pool: OrdMap::new(),
            reserved: HashSet::new(),
        }
    }

    fn head(&self) -> &Entry {
        &self.blocks[&self.tip]
    }
    pub fn tip(&self) -> &Block {
        &self.head().block
    }
    pub fn get(&self, id: &str) -> Option<&Block> {
        self.blocks.get(id).map(|entry| &entry.block)
    }
    pub fn supply(&self) -> u64 {
        self.head().supply
    }
    pub fn cumulative_work(&self) -> u128 {
        self.head().work
    }
    pub fn active_blocks(&self) -> Vec<&Block> {
        let mut blocks = Vec::new();
        let mut entry = self.head();
        loop {
            blocks.push(&entry.block);
            if entry.block.header.height == 0 {
                break;
            }
            entry = &self.blocks[&entry.block.header.previous];
        }
        blocks.reverse();
        blocks
    }
    pub fn mempool(&self) -> Vec<Transaction> {
        self.pool.values().cloned().collect()
    }
    pub fn utxos(&self, address: &str) -> Vec<(OutPoint, Output)> {
        let mut coins: Vec<_> = self
            .head()
            .coins
            .iter()
            .filter(|(_, o)| o.address == address)
            .map(|(point, output)| (point.clone(), output.clone()))
            .collect();
        coins.sort_by(|a, b| a.0.cmp(&b.0));
        coins
    }

    fn back<'a>(&'a self, mut entry: &'a Entry, steps: u64) -> &'a Entry {
        for _ in 0..steps {
            entry = &self.blocks[&entry.block.header.previous];
        }
        entry
    }

    fn difficulty_after(&self, parent: &Entry) -> u64 {
        let header = &parent.block.header;
        if header.height == 0 {
            return INITIAL_DIFFICULTY;
        }
        if !header.height.is_multiple_of(RETARGET) {
            return header.difficulty;
        }
        let first = self.back(parent, RETARGET - 1);
        let elapsed = header.timestamp - first.block.header.timestamp;
        let expected = (RETARGET - 1) * TARGET_SECONDS;
        let adjusted = u128::from(header.difficulty) * u128::from(expected)
            / u128::from(elapsed.clamp(expected / 4, expected * 4));
        adjusted.clamp(1, u128::from(MAX_DIFFICULTY)) as u64
    }
    pub fn next_difficulty(&self) -> u64 {
        self.difficulty_after(self.head())
    }

    fn key_after(&self, parent: &Entry) -> Hash {
        // The epoch key switches 64 blocks after its 2048-block anchor.
        if parent.block.header.height % 2048 == 63 {
            self.back(parent, 63).block.id()
        } else {
            parent.key.clone()
        }
    }

    pub fn submit(&mut self, tx: Transaction) -> Result<Hash> {
        ensure!(self.pool.len() < MAX_POOL, "mempool full");
        ensure!(
            tx.inputs
                .iter()
                .all(|i| !self.reserved.contains(&i.previous)),
            "input reserved by mempool"
        );
        verify_spend(&tx, &self.head().coins, &mut LocalSet::new())?;
        let id = tx.id();
        for input in &tx.inputs {
            self.reserved.insert(input.previous.clone());
        }
        self.pool.insert(id.clone(), tx);
        Ok(id)
    }

    pub fn template(&self, address: &str, timestamp: u64) -> Result<Block> {
        ensure!(validate_address(address), "invalid miner address");
        let parent = self.head();
        let height = parent
            .block
            .header
            .height
            .checked_add(1)
            .context("height overflow")?;
        let earliest = parent
            .block
            .header
            .timestamp
            .checked_add(1)
            .context("timestamp overflow")?;
        let mut block = Block {
            header: Header {
                version: 1,
                height,
                previous: self.tip.clone(),
                merkle_root: "0".repeat(64),
                pow_key: self.key_after(parent),
                timestamp: timestamp.max(earliest),
                difficulty: self.difficulty_after(parent),
                nonce: 0,
            },
            miner: address.to_owned(),
            reward: subsidy(height),
            transactions: Vec::new(),
        };
        let mut bytes = block.base_size();
        for tx in self.pool.values() {
            if block.transactions.len() == MAX_BLOCK_TXS {
                break;
            }
            let size = tx.minimum_fee()? as usize;
            if bytes + size > MAX_BLOCK_BYTES {
                continue;
            }
            // Pool entries have already passed signature checks on this exact tip.
            let total_in = tx.inputs.iter().try_fold(0, |sum, i| {
                checked_money(sum, parent.coins[&i.previous].value)
            })?;
            let total_out: u64 = tx.outputs.iter().map(|o| o.value).sum();
            block.reward = checked_money(block.reward, total_in - total_out)?;
            bytes += size;
            block.transactions.push(tx.clone());
        }
        block.header.merkle_root = block.merkle_root();
        Ok(block)
    }

    pub fn add_block(&mut self, block: Block) -> Result<bool> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        self.add_block_at(block, now)
    }

    fn add_block_at(&mut self, block: Block, now: u64) -> Result<bool> {
        let h = &block.header;
        ensure!(
            h.version == 1 && h.height != 0,
            "unsupported header or genesis"
        );
        ensure!(
            hex_field(&h.previous, 32) && hex_field(&h.merkle_root, 32),
            "invalid hash encoding"
        );
        let parent = self.blocks.get(&h.previous).context("unknown parent")?;
        ensure!(
            parent.block.header.height.checked_add(1) == Some(h.height),
            "incorrect height"
        );
        ensure!(
            h.timestamp > parent.block.header.timestamp,
            "timestamp must increase"
        );
        ensure!(
            h.timestamp <= now.saturating_add(7200),
            "block too far in future"
        );
        ensure!(
            h.difficulty == self.difficulty_after(parent),
            "incorrect difficulty"
        );
        ensure!(
            h.pow_key == self.key_after(parent),
            "incorrect RandomX epoch key"
        );
        ensure!(validate_address(&block.miner), "invalid miner address");
        ensure!(
            block.transactions.len() <= MAX_BLOCK_TXS,
            "too many transactions"
        );
        let mut size = block.base_size();
        for tx in &block.transactions {
            let n = tx.minimum_fee()? as usize;
            size = size.checked_add(n).context("block size overflow")?;
            ensure!(size <= MAX_BLOCK_BYTES, "block too large");
            // Validate text widths before hashing or accepting a txid.
            ensure!(
                tx.inputs
                    .iter()
                    .all(|i| hex_field(&i.previous.txid, 32) && hex_field(&i.signature, 64)),
                "invalid input encoding"
            );
            ensure!(
                tx.outputs.iter().all(|o| o.address.len() == 69),
                "invalid address length"
            );
        }
        ensure!(h.merkle_root == block.merkle_root(), "invalid Merkle root");
        let id = block.id();
        if let Some(known) = self.blocks.get(&id) {
            ensure!(known.block == block, "conflicting body for known header");
            return Ok(false);
        }
        ensure!(
            VALIDATOR.with(|v| v.borrow_mut().check(h))?,
            "invalid proof of work"
        );
        let mut coins = parent.coins.clone();
        let mut spent = LocalSet::new();
        let mut fees = 0;
        let mut previous_txid = String::new();
        for tx in &block.transactions {
            let txid = tx.id();
            ensure!(
                txid > previous_txid,
                "transactions out of order or duplicated"
            );
            previous_txid = txid.clone();
            fees = checked_money(fees, verify_spend(tx, &parent.coins, &mut spent)?)?;
            for input in &tx.inputs {
                coins.remove(&input.previous);
            }
            for (i, output) in tx.outputs.iter().enumerate() {
                let point = OutPoint {
                    txid: txid.clone(),
                    index: i as u32,
                };
                ensure!(
                    coins.insert(point, output.clone()).is_none(),
                    "duplicate outpoint"
                );
            }
        }
        let supply = add_subsidy(parent.supply, h.height)?;
        ensure!(
            block.reward == checked_money(subsidy(h.height), fees)?,
            "wrong miner reward"
        );
        if block.reward > 0 {
            let point = OutPoint {
                txid: block.coinbase_id(),
                index: 0,
            };
            let coin = Output {
                address: block.miner.clone(),
                value: block.reward,
            };
            ensure!(coins.insert(point, coin).is_none(), "duplicate coinbase");
        }
        let work = parent
            .work
            .checked_add(u128::from(h.difficulty))
            .context("chainwork overflow")?;
        let key = h.pow_key.clone();
        let better =
            work > self.cumulative_work() || (work == self.cumulative_work() && id < self.tip);
        self.blocks.insert(
            id.clone(),
            Arc::new(Entry {
                block,
                coins,
                supply,
                work,
                key,
            }),
        );
        if better {
            self.activate(id);
        }
        Ok(better)
    }

    fn activate(&mut self, id: Hash) {
        let mut old = self.tip();
        let mut new = &self.blocks[&id].block;
        let mut detached = Vec::new();
        while old.header != new.header {
            if old.header.height >= new.header.height {
                detached.extend(old.transactions.iter().cloned());
                old = &self.blocks[&old.header.previous].block;
            } else {
                new = &self.blocks[&new.header.previous].block;
            }
        }
        self.tip = id;
        let old_pool = std::mem::take(&mut self.pool);
        self.reserved.clear();
        // Priority goes to prior pending payments, then newly detached payments.
        for tx in old_pool.into_iter().map(|(_, tx)| tx).chain(detached) {
            let _ = self.submit(tx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_randomx_keys_follow_each_branch() {
        // Isolate header ancestry from proof generation and ledger state.
        let mut chain = Chain::new();
        let genesis = chain.tip().id();
        for nonce in [1, 2] {
            let mut parent = genesis.clone();
            let mut expected = genesis.clone();
            let mut anchor = genesis.clone();
            for height in 1..=4161 {
                let mut entry = chain.blocks[&parent].as_ref().clone();
                if matches!(height, 64 | 2112 | 4160) {
                    expected = anchor.clone();
                }
                let key = chain.key_after(&entry);
                assert_eq!(key, expected, "branch {nonce}, height {height}");
                entry.block.header.height = height;
                entry.block.header.previous = parent;
                entry.block.header.nonce = nonce;
                entry.block.header.pow_key = key.clone();
                entry.key = key;
                parent = entry.block.id();
                if matches!(height, 2048 | 4096) {
                    anchor = parent.clone();
                }
                chain.blocks.insert(parent.clone(), Arc::new(entry));
            }
            // The second traversal must use its own ancestors with this tip active.
            chain.tip = parent;
        }
    }

    #[test]
    fn emission_and_overflow() {
        assert_eq!(subsidy(0), 0);
        assert_eq!(subsidy(1), 10 * COIN);
        assert_eq!(subsidy(HALVING_INTERVAL), 10 * COIN);
        assert_eq!(subsidy(HALVING_INTERVAL + 1), 5 * COIN);
        assert_eq!(subsidy(u64::MAX), 0);
        assert!(checked_money(u64::MAX, 1).is_err());
        assert!(add_subsidy(MAX_SUPPLY, 1).is_err());
        let supply: u64 = (0..64)
            .map(|e| subsidy(1 + HALVING_INTERVAL * e) * HALVING_INTERVAL)
            .sum();
        assert_eq!(supply, 2_099_999_986_350_000);
        assert!(supply <= MAX_SUPPLY);
    }
}

#[cfg(test)]
mod property_tests;
