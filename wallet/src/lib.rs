pub mod vault;

use anyhow::{anyhow, bail, ensure, Context, Result};
use orvethium_core::{
    address_from_seed, sign_transaction, validate_address, Input, OutPoint, Output, Transaction,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io::Read, net::SocketAddr, path::Path, time::Duration};

pub const DEFAULT_NODE: &str = "http://127.0.0.1:18731";
use orvethium_core::{COIN as UNIT, MAX_SUPPLY as LIMIT};

pub fn parse_amount(value: &str) -> Result<u64> {
    let (whole, fraction) = value.trim().split_once('.').unwrap_or((value.trim(), ""));
    ensure!(
        !whole.is_empty()
            && whole.bytes().all(|b| b.is_ascii_digit())
            && fraction.len() <= 8
            && fraction.bytes().all(|b| b.is_ascii_digit()),
        "enter an ORVM amount with up to eight decimal places"
    );
    let fraction = format!("{fraction:0<8}").parse::<u64>()?;
    let veth = whole
        .parse::<u64>()?
        .checked_mul(UNIT)
        .and_then(|v| v.checked_add(fraction))
        .context("amount exceeds monetary range")?;
    ensure!(
        veth > 0 && veth <= LIMIT,
        "amount is outside the monetary range"
    );
    Ok(veth)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Utxo {
    pub txid: String,
    pub index: u32,
    pub value_veth: u64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Entry {
    pub txid: String,
    pub height: Option<u64>,
    pub confirmations: u64,
    pub incoming_veth: u64,
    pub outgoing_veth: u64,
    pub kind: String,
    pub timestamp: Option<u64>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Account {
    pub address: String,
    pub balance_veth: u64,
    pub available_veth: u64,
    pub pending_in_veth: u64,
    pub pending_out_veth: u64,
    pub utxos: Vec<Utxo>,
    pub transactions: Vec<Entry>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Quote {
    pub amount_veth: u64,
    pub fee_veth: u64,
    pub change_veth: u64,
    pub inputs: usize,
}

pub struct Node {
    url: String,
    http: ureq::Agent,
}

fn read_reply<T: for<'a> Deserialize<'a>>(
    result: std::result::Result<ureq::Response, ureq::Error>,
) -> Result<T> {
    let response = match result {
        Ok(response) => response,
        Err(ureq::Error::Status(status, response)) => {
            let mut body = Vec::new();
            response.into_reader().take(4096).read_to_end(&mut body)?;
            let message = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("error")?.as_str().map(str::to_owned))
                .unwrap_or_else(|| "request rejected".into());
            bail!("node returned HTTP {status}: {message}");
        }
        Err(err) => return Err(anyhow!(err).context("connect to local node")),
    };
    ensure!(
        response.status() == 200 || response.status() == 201 || response.status() == 202,
        "unexpected node response"
    );
    const MAX: u64 = 8 * 1024 * 1024;
    let mut body = Vec::new();
    response
        .into_reader()
        .take(MAX + 1)
        .read_to_end(&mut body)?;
    ensure!(
        body.len() <= MAX as usize,
        "node response exceeded size limit"
    );
    serde_json::from_slice(&body).context("decode node response")
}

impl Node {
    pub fn new(url: &str) -> Result<Self> {
        let address: SocketAddr = url
            .trim_end_matches('/')
            .strip_prefix("http://")
            .context("node must be an HTTP loopback socket address")?
            .parse()
            .context("use a numeric IP and port")?;
        ensure!(
            address.ip().is_loopback(),
            "node address must be on loopback"
        );
        Ok(Self {
            url: format!("http://{address}"),
            http: ureq::AgentBuilder::new()
                .redirects(0)
                .timeout(Duration::from_secs(20))
                .build(),
        })
    }

    pub fn account(&self, address: &str) -> Result<Account> {
        ensure!(validate_address(address), "invalid testnet address");
        let account: Account = read_reply(
            self.http
                .get(&format!("{}/api/address/{address}", self.url))
                .call(),
        )?;
        ensure!(
            account.address == address,
            "node returned a different address"
        );
        Ok(account)
    }

    pub fn estimate(&self, sender: &str, to: &str, amount: &str) -> Result<Quote> {
        let (_, quote) = payment(
            sender,
            to,
            parse_amount(amount)?,
            self.account(sender)?.utxos,
        )?;
        Ok(quote)
    }

    pub fn send(
        &self,
        path: &Path,
        password: &[u8],
        to: &str,
        amount: &str,
        max_fee: Option<u64>,
    ) -> Result<String> {
        let seed = vault::unlock(path, password)?;
        let from = address_from_seed(&seed);
        let (mut tx, quote) =
            payment(&from, to, parse_amount(amount)?, self.account(&from)?.utxos)?;
        if let Some(maximum) = max_fee {
            ensure!(
                quote.fee_veth <= maximum,
                "funding changed, review the updated fee"
            );
        }
        sign_transaction(&mut tx, &seed)?;
        drop(seed);
        let expected = tx.id();
        #[derive(Deserialize)]
        struct Receipt {
            txid: String,
        }
        let receipt: Receipt = read_reply(
            self.http
                .post(&format!("{}/api/transaction", self.url))
                .set("Content-Type", "application/json")
                .send_bytes(&serde_json::to_vec(&tx)?),
        )?;
        ensure!(
            receipt.txid == expected,
            "node returned an unexpected transaction ID"
        );
        Ok(expected)
    }
}

fn payment(
    from: &str,
    to: &str,
    amount: u64,
    mut coins: Vec<Utxo>,
) -> Result<(Transaction, Quote)> {
    ensure!(
        validate_address(from) && validate_address(to),
        "invalid testnet address"
    );
    ensure!(amount > 0 && amount <= LIMIT, "invalid payment amount");
    coins.sort_by(|a, b| {
        b.value_veth
            .cmp(&a.value_veth)
            .then_with(|| a.txid.cmp(&b.txid))
            .then_with(|| a.index.cmp(&b.index))
    });
    let mut seen = HashSet::new();
    let mut total = 0u64;
    let mut tx = Transaction {
        inputs: vec![],
        outputs: vec![Output {
            address: to.into(),
            value: amount,
        }],
    };
    for coin in coins {
        ensure!(
            coin.txid.len() == 64
                && coin
                    .txid
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && seen.insert((coin.txid.clone(), coin.index))
                && coin.value_veth > 0,
            "invalid funding data from node"
        );
        total = total
            .checked_add(coin.value_veth)
            .filter(|v| *v <= LIMIT)
            .context("funding exceeds monetary range")?;
        tx.inputs.push(Input {
            previous: OutPoint {
                txid: coin.txid,
                index: coin.index,
            },
            signature: String::new(),
        });
        if total <= amount {
            continue;
        }
        let excess = total - amount;
        if excess < tx.minimum_fee()? {
            continue;
        }
        tx.outputs.push(Output {
            address: from.into(),
            value: 1,
        });
        let change_fee = tx.minimum_fee()?;
        let (fee, change) = if excess > change_fee {
            let change = excess - change_fee;
            tx.outputs[1].value = change;
            (change_fee, change)
        } else {
            tx.outputs.pop();
            (excess, 0)
        };
        let quote = Quote {
            amount_veth: amount,
            fee_veth: fee,
            change_veth: change,
            inputs: tx.inputs.len(),
        };
        return Ok((tx, quote));
    }
    bail!("insufficient available funds for amount and network fee")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn coin(n: u64, v: u64) -> Utxo {
        Utxo {
            txid: format!("{n:064x}"),
            index: 0,
            value_veth: v,
        }
    }

    #[test]
    fn decimal_parser_and_loopback_constraints() {
        assert_eq!(parse_amount("0.00000001").unwrap(), 1);
        assert_eq!(parse_amount("21000000.0").unwrap(), LIMIT);
        for s in [
            "-1",
            "0",
            "21000000.00000001",
            "42.000000001",
            "1e3",
            "18446744073709551615",
            "NaN",
        ] {
            assert!(parse_amount(s).is_err());
        }
        for url in [
            "http://192.0.2.1:18731",
            "http://localhost.evil",
            "https://127.0.0.1:123",
            "http://127.0.0.1:123/foo",
        ] {
            assert!(Node::new(url).is_err());
        }
        assert!(Node::new(DEFAULT_NODE).is_ok());
    }

    #[test]
    fn coin_selection_accounts_for_exact_signed_size_and_dust() {
        let from = address_from_seed(&[3; 32]);
        let to = address_from_seed(&[4; 32]);
        let (mut tx, q) = payment(&from, &to, 3000, vec![coin(1, 2000), coin(2, 2000)]).unwrap();
        assert_eq!(q.inputs, 2);
        assert_eq!(q.change_veth + q.fee_veth, 1000);
        sign_transaction(&mut tx, &[3; 32]).unwrap();
        assert_eq!(q.fee_veth, tx.minimum_fee().unwrap());
        tx.outputs.pop();
        let exact = tx.minimum_fee().unwrap();
        let (no_change, dust) =
            payment(&from, &to, 3000, vec![coin(1, 2000), coin(2, 1000 + exact)]).unwrap();
        assert_eq!(no_change.outputs.len(), 1);
        assert_eq!(dust.fee_veth, exact);
        assert!(payment(&from, &to, 3000, vec![coin(1, 2000), coin(1, 2000)]).is_err());
    }
}
