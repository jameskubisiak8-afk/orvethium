//! The consensus implementation for the Orvethium experimental testnet.
#![forbid(unsafe_code)]

mod chain;
mod model;
mod pow;

pub use chain::*;
pub use model::*;
pub use pow::Pow;

pub const COIN: u64 = 100_000_000;
pub const MAX_SUPPLY: u64 = 21_000_000 * COIN;
pub const HALVING_INTERVAL: u64 = 1_050_000;
pub const TARGET_SECONDS: u64 = 60;
pub const MAX_BLOCK_BYTES: usize = 131_072;
pub const MAX_BLOCK_TXS: usize = 256;

/// Subsidy in Veth. Height one is the first paid block.
pub fn subsidy(height: u64) -> u64 {
    if height == 0 {
        return 0;
    }
    let era = (height - 1) / HALVING_INTERVAL;
    if era >= 64 {
        0
    } else {
        (10 * COIN) >> era
    }
}
