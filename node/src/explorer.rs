use anyhow::{ensure, Result};
use orvethium_core::{
    validate_address, Block, Chain, Transaction, HALVING_INTERVAL, TARGET_SECONDS,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const RECENT: usize = 50;
type Outputs = HashMap<(String, u32), (String, u64)>;
pub fn status(chain: &Chain, peers: usize, peer_id: &str) -> Value {
    let blocks = chain.active_blocks();
    let tip = chain.tip();
    let height = tip.header.height;
    let next_halving_height =
        (height.saturating_sub(1) / HALVING_INTERVAL + 1) * HALVING_INTERVAL + 1;
    let measured = &blocks[blocks.len().saturating_sub(121).max(1).min(blocks.len())..];
    let hashrate = if measured.len() >= 2 {
        let elapsed = tip
            .header
            .timestamp
            .saturating_sub(measured[0].header.timestamp);
        let work: u128 = measured[1..]
            .iter()
            .map(|b| b.header.difficulty as u128)
            .sum();
        (elapsed > 0).then(|| work as f64 / elapsed as f64)
    } else {
        None
    };
    json!({"network":"Orvethium Experimental Testnet","height":height,"tip_hash":tip.id(),
        "difficulty":chain.next_difficulty(),"circulating_veth":chain.supply(),"hashrate_hs":hashrate,
        "connected_peers":peers,"mempool_count":chain.mempool().len(),"peer_id":peer_id,
        "next_halving_height":next_halving_height,"estimated_halving_seconds":(next_halving_height-height)*TARGET_SECONDS})
}

fn block_summary(b: &Block) -> Value {
    json!({"height":b.header.height,"hash":b.id(),"previous":b.header.previous,"merkle_root":b.header.merkle_root,
        "timestamp":b.header.timestamp,"difficulty":b.header.difficulty,"transaction_count":b.transactions.len()+usize::from(b.reward>0),
        "reward_veth":b.reward,"miner":b.miner})
}

pub fn blocks(chain: &Chain) -> Value {
    Value::Array(
        chain
            .active_blocks()
            .into_iter()
            .rev()
            .take(RECENT)
            .map(block_summary)
            .collect(),
    )
}

fn tx_summary(txid: String, block: Option<&Block>, tip: u64, amount: u64, kind: &str) -> Value {
    json!({"txid":txid,"height":block.map(|b| b.header.height),"confirmations":block.map_or(0, |b| tip-b.header.height+1),
            "timestamp":block.map(|b| b.header.timestamp),"amount_veth":amount,"kind":kind})
}

fn amount(tx: &Transaction) -> u64 {
    tx.outputs.iter().map(|o| o.value).sum()
}

pub fn transactions(chain: &Chain) -> Value {
    let tip = chain.tip().header.height;
    let mut recent: Vec<Value> = chain
        .mempool()
        .iter()
        .take(RECENT)
        .map(|tx| tx_summary(tx.id(), None, tip, amount(tx), "transfer"))
        .collect();
    for b in chain.active_blocks().into_iter().rev() {
        if recent.len() == RECENT {
            break;
        }
        recent.extend(
            b.transactions
                .iter()
                .rev()
                .take(RECENT - recent.len())
                .map(|tx| tx_summary(tx.id(), Some(b), tip, amount(tx), "transfer")),
        );
        if b.reward > 0 && recent.len() < RECENT {
            recent.push(tx_summary(
                b.coinbase_id(),
                Some(b),
                tip,
                b.reward,
                "coinbase",
            ));
        }
    }
    Value::Array(recent)
}

fn address_tx(
    tx: &Transaction,
    prevouts: &Outputs,
    address: &str,
    block: Option<&Block>,
    tip: u64,
) -> Option<Value> {
    let incoming: u64 = tx
        .outputs
        .iter()
        .filter(|o| o.address == address)
        .map(|o| o.value)
        .sum();
    let outgoing: u64 = tx
        .inputs
        .iter()
        .filter_map(|i| prevouts.get(&(i.previous.txid.clone(), i.previous.index)))
        .filter(|(owner, _)| owner == address)
        .map(|(_, v)| *v)
        .sum();
    if incoming == 0 && outgoing == 0 {
        return None;
    }
    let mut row = tx_summary(tx.id(), block, tip, amount(tx), "transfer");
    row["incoming_veth"] = json!(incoming);
    row["outgoing_veth"] = json!(outgoing);
    Some(row)
}

pub fn address(chain: &Chain, addr: &str) -> Result<Value> {
    ensure!(validate_address(addr), "invalid testnet address");
    let mut outputs = Outputs::new();
    let mut history = Vec::new();
    let tip = chain.tip().header.height;
    for b in chain.active_blocks() {
        if b.reward > 0 && b.miner == addr {
            let id = b.coinbase_id();
            let mut row = tx_summary(id.clone(), Some(b), tip, b.reward, "coinbase");
            row["incoming_veth"] = json!(b.reward);
            row["outgoing_veth"] = json!(0);
            history.push(row);
            outputs.insert((id, 0), (addr.into(), b.reward));
        }
        for tx in &b.transactions {
            if let Some(row) = address_tx(tx, &outputs, addr, Some(b), tip) {
                history.push(row);
            }
            let id = tx.id();
            for (i, o) in tx
                .outputs
                .iter()
                .enumerate()
                .filter(|(_, o)| o.address == addr)
            {
                outputs.insert((id.clone(), i as u32), (addr.into(), o.value));
            }
        }
    }
    let mut reserved = HashSet::new();
    let mut pending_in = 0u64;
    let mut pending_out = 0u64;
    for tx in chain.mempool() {
        if let Some(row) = address_tx(&tx, &outputs, addr, None, tip) {
            pending_in += row["incoming_veth"].as_u64().unwrap();
            pending_out += row["outgoing_veth"].as_u64().unwrap();
            history.push(row);
        }
        for i in tx.inputs {
            reserved.insert((i.previous.txid, i.previous.index));
        }
    }
    let mut balance = 0;
    let mut available = 0;
    let mut utxos = Vec::new();
    for (outpoint, out) in chain.utxos(addr) {
        balance += out.value;
        if !reserved.contains(&(outpoint.txid.clone(), outpoint.index)) {
            available += out.value;
            utxos.push(json!({"txid":outpoint.txid,"index":outpoint.index,"value_veth":out.value}));
        }
    }
    history.reverse();
    Ok(
        json!({"address":addr,"balance_veth":balance,"available_veth":available,"pending_in_veth":pending_in,
        "pending_out_veth":pending_out,"utxos":utxos,"transactions":history}),
    )
}

pub fn search(chain: &Chain, key: &str) -> Option<Value> {
    if validate_address(key) {
        return Some(json!({"kind":"address","data":address(chain,key).ok()?}));
    }
    if key.len() != 64 {
        return None;
    }
    if let Some(block) = chain.get(key) {
        let mut data = block_summary(block);
        data["transactions"] = json!(block
            .transactions
            .iter()
            .map(|tx| tx.id())
            .collect::<Vec<_>>());
        data["coinbase_id"] = if block.reward > 0 {
            json!(block.coinbase_id())
        } else {
            Value::Null
        };
        data["on_active_chain"] = json!(chain.active_blocks().iter().any(|b| b.id() == key));
        return Some(json!({"kind":"block","data":data}));
    }
    let tip = chain.tip().header.height;
    let details = |tx: &Transaction, b: Option<&Block>| {
        let mut data = tx_summary(tx.id(), b, tip, amount(tx), "transfer");
        data["inputs"] = json!(tx.inputs);
        data["outputs"] = json!(tx.outputs);
        json!({"kind":"transaction","data":data})
    };
    for tx in chain.mempool() {
        if tx.id() == key {
            return Some(details(&tx, None));
        }
    }
    for b in chain.active_blocks().into_iter().rev() {
        if b.reward > 0 && b.coinbase_id() == key {
            let mut data = tx_summary(key.into(), Some(b), tip, b.reward, "coinbase");
            data["outputs"] = json!([{"address":b.miner,"value":b.reward}]);
            return Some(json!({"kind":"transaction","data":data}));
        }
        if let Some(tx) = b.transactions.iter().find(|tx| tx.id() == key) {
            return Some(details(tx, Some(b)));
        }
    }
    None
}
