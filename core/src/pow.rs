use crate::{model::hex_field, Header};
use anyhow::{ensure, Result};
use randomx_rs::{RandomXCache, RandomXFlag, RandomXVM};

/// A light-mode RandomX VM. Keep it on its owning thread between nonces.
#[derive(Default)]
pub struct Pow {
    vm: Option<(String, RandomXVM)>,
}

impl Pow {
    pub fn new() -> Result<Self> {
        Ok(Self::default())
    }

    fn digest(&mut self, header: &Header) -> Result<Vec<u8>> {
        ensure!(hex_field(&header.pow_key, 32), "invalid RandomX key");
        if self.vm.as_ref().map(|entry| &entry.0) != Some(&header.pow_key) {
            // Drop the old epoch's 256 MiB cache before allocating a new one.
            self.vm = None;
            let mut flags = RandomXFlag::get_recommended_flags();
            if flags.contains(RandomXFlag::FLAG_JIT) {
                flags.insert(RandomXFlag::FLAG_SECURE);
            }
            let cache = RandomXCache::new(flags, &hex::decode(&header.pow_key)?)?;
            let vm = RandomXVM::new(flags, Some(cache), None)?;
            self.vm = Some((header.pow_key.clone(), vm));
        }
        let vm = &self.vm.as_ref().expect("VM initialized").1;
        Ok(vm.calculate_hash(&header.canonical_bytes())?)
    }

    pub fn check(&mut self, header: &Header) -> Result<bool> {
        ensure!(header.difficulty != 0, "zero difficulty");
        let digest = self.digest(header)?;
        let prefix = u64::from_be_bytes(digest[..8].try_into()?);
        let threshold = (1u128 << 64) / u128::from(header.difficulty);
        Ok(u128::from(prefix) < threshold)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Chain;

    #[test]
    fn randomx_reference_vector() {
        let miner = "orvt1d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let b = Chain::new().template(miner, 1_704_067_260).unwrap();
        assert_eq!(
            b.coinbase_id(),
            "15e2d5c72fbda1642004eefb4129e6bce3a813f32dfa1c6c8595d29f12d65167"
        );
        assert_eq!(
            b.id(),
            "55da1ad1685f86a0a34dcd9c04f99b3f4dad888e9b8f6a33404b98a8981b55c6"
        );
        // Computed independently with Python struct.pack and the RandomX C API.
        let mut pow = Pow::new().unwrap();
        assert_eq!(
            hex::encode(pow.digest(&b.header).unwrap()),
            "ef6bae76a5f140f19d971bae8c46645a5aa1c4937b26f877a38eb20ce49760ed"
        );
        assert!(!pow.check(&b.header).unwrap());
    }
}
