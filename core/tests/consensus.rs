use anyhow::{ensure, Result};
use orvethium_core::*;

fn fresh_seed() -> [u8; 32] {
    let mut seed = [0; 32];
    getrandom::getrandom(&mut seed).unwrap();
    seed
}

fn mine(pow: &mut Pow, mut b: Block) -> Result<Block> {
    b.header.merkle_root = b.merkle_root();
    while !pow.check(&b.header)? {
        b.header.nonce += 1;
    }
    Ok(b)
}

fn pay(seed: &[u8; 32], coin: &Block, recipient: &str) -> Result<Transaction> {
    let mut tx = Transaction {
        inputs: vec![Input {
            previous: OutPoint {
                txid: coin.coinbase_id(),
                index: 0,
            },
            signature: String::new(),
        }],
        outputs: vec![Output {
            address: recipient.to_owned(),
            value: coin.reward,
        }],
    };
    tx.outputs[0].value -= tx.minimum_fee()?;
    sign_transaction(&mut tx, seed)?;
    Ok(tx)
}

#[test]
fn genesis_and_address_encoding() {
    let genesis = Block::genesis();
    assert_eq!(
        genesis.id(),
        "92807ac79a09d82953a84a4b683bd0bb84cc01f6dcda46c5539b3b9ee57560f1"
    );
    assert_eq!(Chain::new().supply(), 0);
    let address = address_from_seed(&fresh_seed());
    assert!(validate_address(&address));
    assert!(!validate_address(&address.to_ascii_uppercase()));
    assert!(!validate_address(&format!("orvt1{}", "0".repeat(64))));
    let mut data = serde_json::to_value(genesis).unwrap();
    data["header"]["extra"] = serde_json::json!(7);
    assert!(serde_json::from_value::<Block>(data).is_err());
}

#[test]
fn ownership_mining_and_reorg() -> Result<()> {
    let alice = fresh_seed();
    let bob = fresh_seed();
    let a = address_from_seed(&alice);
    let b = address_from_seed(&bob);
    let mut chain = Chain::new();
    let mut pow = Pow::new()?;
    let start = chain.tip().header.timestamp + 60;
    let coin = mine(&mut pow, chain.template(&a, start)?)?;
    let mut bad_pow = coin.clone();
    while pow.check(&bad_pow.header)? {
        bad_pow.header.nonce += 1;
    }
    ensure!(chain
        .add_block(bad_pow)
        .unwrap_err()
        .to_string()
        .contains("proof of work"));
    let mut excess_reward = coin.clone();
    excess_reward.reward += 1;
    let invalid = mine(&mut pow, excess_reward)?;
    ensure!(chain
        .add_block(invalid)
        .unwrap_err()
        .to_string()
        .contains("miner reward"));
    let mut corrupt = coin.clone();
    corrupt.header.merkle_root = "0".repeat(64);
    assert!(chain.add_block(corrupt).is_err());
    let mut wrong_diff = coin.clone();
    wrong_diff.header.difficulty = 1;
    assert!(chain.add_block(wrong_diff).is_err());
    let mut wrong_key = coin.clone();
    wrong_key.header.pow_key = "0".repeat(64);
    assert!(chain.add_block(wrong_key).is_err());
    let mut wrong_time = coin.clone();
    wrong_time.header.timestamp = start - 60;
    assert!(chain.add_block(wrong_time).is_err());
    assert!(chain.add_block(coin.clone())?);
    let mut fork = chain.clone();
    let tx = pay(&alice, &coin, &b)?;
    assert_eq!(tx.minimum_fee()?, tx.canonical_bytes().len() as u64);
    let mut forged = tx.clone();
    sign_transaction(&mut forged, &bob)?;
    assert!(chain.submit(forged).is_err());
    let mut altered = tx.clone();
    altered.outputs[0].value -= 1;
    assert!(chain.submit(altered).is_err());
    let mut mint = tx.clone();
    mint.outputs[0].value = coin.reward + 1;
    sign_transaction(&mut mint, &alice)?;
    assert!(chain.submit(mint).is_err());
    let mut underpaid = tx.clone();
    underpaid.outputs[0].value += 1;
    sign_transaction(&mut underpaid, &alice)?;
    assert!(chain.submit(underpaid).is_err());
    let mut duplicate = tx.clone();
    duplicate.inputs.push(duplicate.inputs[0].clone());
    sign_transaction(&mut duplicate, &alice)?;
    assert!(chain.submit(duplicate).is_err());
    assert_eq!(chain.submit(tx.clone())?, tx.id());
    assert!(chain.submit(pay(&alice, &coin, &a)?).is_err());
    let payment = mine(&mut pow, chain.template(&a, start + 60)?)?;
    assert_eq!(payment.reward, 10 * COIN + tx.minimum_fee()?);
    assert!(chain.add_block(payment)?);
    assert_eq!(chain.utxos(&b)[0].1, tx.outputs[0]);
    assert_eq!(chain.supply(), 20 * COIN);
    assert!(chain.mempool().is_empty());
    assert!(chain.submit(tx.clone()).is_err());

    let fork_two = mine(&mut pow, fork.template(&a, start + 62)?)?;
    fork.add_block(fork_two.clone())?;
    let fork_three = mine(&mut pow, fork.template(&a, start + 123)?)?;
    chain.add_block(fork_two)?;
    chain.add_block(fork_three.clone())?;
    assert_eq!(chain.tip().id(), fork_three.id());
    assert!(chain.utxos(&b).is_empty());
    assert_eq!(chain.mempool(), vec![tx.clone()]);
    assert_eq!(chain.supply(), 30 * COIN);
    let replay = mine(&mut pow, chain.template(&a, start + 180)?)?;
    chain.add_block(replay)?;
    assert_eq!(chain.utxos(&b)[0].1.value, tx.outputs[0].value);
    assert!(chain.mempool().is_empty());
    Ok(())
}

#[test]
fn retarget_selects_shorter_heavier_branch() -> Result<()> {
    let miner = address_from_seed(&fresh_seed());
    let mut fast = Chain::new();
    let mut slow = fast.clone();
    let mut pow = Pow::new()?;
    let start = fast.tip().header.timestamp;
    let mut speedy = Vec::new();
    for height in 1..=17 {
        let b = mine(&mut pow, fast.template(&miner, start + height)?)?;
        fast.add_block(b.clone())?;
        speedy.push(b);
    }
    assert_eq!(fast.tip().header.difficulty, 16);
    for height in 1..=18 {
        let b = mine(&mut pow, slow.template(&miner, start + 240 * height)?)?;
        slow.add_block(b)?;
    }
    assert_eq!(slow.tip().header.difficulty, 1);
    assert!(slow.cumulative_work() < fast.cumulative_work());
    for b in speedy {
        slow.add_block(b)?;
    }
    assert_eq!(slow.tip().id(), fast.tip().id());
    assert_eq!(slow.tip().header.height, 17);
    Ok(())
}
