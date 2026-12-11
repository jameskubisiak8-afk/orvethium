//! Bounded, fixed-seed properties for the same spend verifier used by blocks and the pool.
use super::*;
use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestRunner};
use serde_json::{json, Value};

fn runner(seed: u64) -> TestRunner {
    TestRunner::new(ProptestConfig {
        cases: 160,
        rng_seed: RngSeed::Fixed(seed),
        max_shrink_iters: 256,
        failure_persistence: None,
        ..ProptestConfig::default()
    })
}

fn money() -> impl Strategy<Value = u64> {
    prop_oneof![
        2 => any::<u64>(),
        2 => 0..=MAX_SUPPLY,
        1 => 0u64..=1024,
        2 => MAX_SUPPLY - 1024..=MAX_SUPPLY + 1024,
        1 => u64::MAX - 1024..=u64::MAX,
    ]
}

#[test]
fn checked_amounts_agree_with_wide_integer_arithmetic() {
    let heights = prop_oneof![
        any::<u64>(),
        Just(0u64),
        1..=32 * HALVING_INTERVAL,
        (0..=33u64, 0..=2u64).prop_map(|(era, offset)| era * HALVING_INTERVAL + offset)
    ];
    runner(0x4f525601)
        .run(&(money(), money(), heights), |(a, b, height)| {
            let exact = u128::from(a) + u128::from(b);
            let expected = (exact <= u128::from(MAX_SUPPLY)).then_some(exact as u64);
            prop_assert_eq!(checked_money(a, b).ok(), expected);
            let era = height.saturating_sub(1) / HALVING_INTERVAL;
            let reward = if height == 0 || era >= 128 {
                0
            } else {
                u128::from(10 * COIN) / (1u128 << era)
            };
            prop_assert_eq!(u128::from(subsidy(height)), reward);
            let exact_issuance = u128::from(a) + reward;
            let expected =
                (exact_issuance <= u128::from(MAX_SUPPLY)).then_some(exact_issuance as u64);
            prop_assert_eq!(add_subsidy(a, height).ok(), expected);
            Ok(())
        })
        .unwrap();
}

/// Private test state stands in for one already-verified spendable output.
/// The extreme values needed to test the cap would take decades to issue.
fn funding() -> ([u8; 32], Utxos, OutPoint, Address) {
    let mut seed = [0; 32];
    getrandom::getrandom(&mut seed).unwrap();
    let address = address_from_seed(&seed);
    let point = OutPoint {
        txid: "ad".repeat(32),
        index: 1,
    };
    let coins = Utxos::unit(
        point.clone(),
        Output {
            address: address.clone(),
            value: MAX_SUPPLY,
        },
    );
    (seed, coins, point, address)
}

fn payment(point: &OutPoint, address: &str, amounts: &[u64]) -> Transaction {
    Transaction {
        inputs: vec![Input {
            previous: point.clone(),
            signature: String::new(),
        }],
        outputs: amounts
            .iter()
            .map(|value| Output {
                address: address.into(),
                value: *value,
            })
            .collect(),
    }
}

#[test]
fn signed_output_sums_and_size_fee_match_the_reference() {
    let (seed, coins, point, address) = funding();
    // Concentrate half of the generated spends within two Veth of the exact fee.
    let near_fee = (1..MAX_SUPPLY - 420, 414..=418_u64)
        .prop_map(|(first, fee)| (first, MAX_SUPPLY - first - fee));
    let amounts = prop_oneof![near_fee, (money(), money())];
    runner(0x4f525602)
        .run(&amounts, |(a, b)| {
            let mut tx = payment(&point, &address, &[a, b]);
            let signed = sign_transaction(&mut tx, &seed).is_ok();
            let representable = a > 0 && a <= MAX_SUPPLY && b > 0 && b <= MAX_SUPPLY;
            prop_assert_eq!(signed, representable);
            let total = u128::from(a) + u128::from(b);
            // 416 bytes is the independently specified one-input/two-output wire length.
            let expected = representable && total + 416 <= u128::from(MAX_SUPPLY);
            let result = verify_spend(&tx, &coins, &mut LocalSet::new());
            prop_assert_eq!(result.is_ok(), expected);
            if let Ok(fee) = result {
                prop_assert_eq!(u128::from(fee) + total, u128::from(MAX_SUPPLY));
                prop_assert_eq!(tx.canonical_bytes().len(), 416);
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn mutated_wire_payments_preserve_signed_intent_or_fail_verification() {
    let (seed, coins, point, address) = funding();
    let mut tx = payment(&point, &address, &[1_200_000, 900_000]);
    sign_transaction(&mut tx, &seed).unwrap();
    let original = serde_json::to_vec(&tx).unwrap();
    let canonical = tx.canonical_bytes();
    let signature = tx.inputs[0].signature.clone();
    let mutation = (
        0..10u8,
        any::<u16>(),
        prop::collection::vec(any::<u8>(), 0..=16),
        money(),
    );
    runner(0x4f525603)
        .run(&mutation, |(mode, position, fragment, value)| {
            let mut json = serde_json::to_value(&tx).unwrap();
            let position = usize::from(position) % original.len();
            let wire = match mode {
                0 => {
                    // A non-canonical transport spelling of exactly the same transaction.
                    let pretty = serde_json::to_string_pretty(&json)
                        .unwrap()
                        .replace("orvt1", "orv\\u00741");
                    pretty.into_bytes()
                }
                1 => {
                    let mut bytes = original.clone();
                    bytes.splice(position..position + 1, fragment);
                    bytes
                }
                2 => original[..position].to_vec(),
                3 => {
                    json["outputs"][0]["value"] = Value::from(value);
                    serde_json::to_vec(&json).unwrap()
                }
                4 => {
                    json["inputs"][0]["signature"] = Value::from(signature.to_uppercase());
                    serde_json::to_vec(&json).unwrap()
                }
                5 => {
                    json["inputs"][0]["previous"]["index"] = Value::from(value);
                    serde_json::to_vec(&json).unwrap()
                }
                6 => {
                    json["outputs"][0]["value"] = Value::String(value.to_string());
                    serde_json::to_vec(&json).unwrap()
                }
                7 => {
                    json["inputs"][0]["unexpected"] = json!(value);
                    serde_json::to_vec(&json).unwrap()
                }
                8 => {
                    json["inputs"] = json!([tx.inputs[0], tx.inputs[0]]);
                    serde_json::to_vec(&json).unwrap()
                }
                _ => {
                    json["outputs"].as_array_mut().unwrap().reverse();
                    serde_json::to_vec(&json).unwrap()
                }
            };
            match serde_json::from_slice::<Transaction>(&wire) {
                Ok(decoded) => {
                    let valid = verify_spend(&decoded, &coins, &mut LocalSet::new()).is_ok();
                    prop_assert_eq!(valid, decoded == tx);
                    if valid {
                        prop_assert_eq!(decoded.canonical_bytes(), &canonical[..]);
                        prop_assert_eq!(decoded.id(), tx.id());
                    }
                }
                Err(_) => prop_assert_ne!(mode, 0),
            }
            Ok(())
        })
        .unwrap();
}
