//! Fixed-length authenticated testnet vault. Version 1 fixes the Argon2id parameters.
use anyhow::{anyhow, ensure, Context, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use orvethium_core::address_from_seed;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"ORVTKEY1";
const HEADER: usize = 8 + 16 + 24;
const LENGTH: usize = HEADER + 32 + 16;

fn cipher(password: &[u8], salt: &[u8]) -> Result<XChaCha20Poly1305> {
    let mut key = Zeroizing::new([0u8; 32]);
    let params =
        Params::new(65536, 3, 1, Some(32)).map_err(|_| anyhow!("invalid KDF parameters"))?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, key.as_mut())
        .map_err(|_| anyhow!("password derivation failed"))?;
    Ok(XChaCha20Poly1305::new((&*key).into()))
}

fn entropy(buffer: &mut [u8]) -> Result<()> {
    getrandom::getrandom(buffer).map_err(|_| anyhow!("operating system random source unavailable"))
}

fn read_vault(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .context("open wallet file")?
        .take((LENGTH + 1) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() == LENGTH && bytes.starts_with(MAGIC),
        "unrecognized or damaged wallet file"
    );
    Ok(bytes)
}

fn save_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp =
        NamedTempFile::new_in(dir).context("create wallet file in destination directory")?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(path)
        .context("save new wallet file (destination must be unused)")?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

fn decrypt(bytes: &[u8], password: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let key = cipher(password, &bytes[8..24])?;
    let plain = Zeroizing::new(
        key.decrypt(
            XNonce::from_slice(&bytes[24..HEADER]),
            Payload {
                msg: &bytes[HEADER..],
                aad: &bytes[..HEADER],
            },
        )
        .map_err(|_| anyhow!("incorrect password or damaged wallet file"))?,
    );
    let mut seed = Zeroizing::new([0; 32]);
    seed.copy_from_slice(&plain);
    Ok(seed)
}

pub(crate) fn unlock(path: &Path, password: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    decrypt(&read_vault(path)?, password)
}

pub fn create(path: &Path, password: &[u8]) -> Result<String> {
    ensure!(
        password.len() >= 12,
        "use a passphrase of at least 12 bytes"
    );
    let mut seed = Zeroizing::new([0u8; 32]);
    entropy(seed.as_mut())?;
    let mut bytes = vec![0u8; HEADER];
    bytes[..8].copy_from_slice(MAGIC);
    entropy(&mut bytes[8..])?;
    let ciphertext = cipher(password, &bytes[8..24])?
        .encrypt(
            XNonce::from_slice(&bytes[24..HEADER]),
            Payload {
                msg: seed.as_ref(),
                aad: &bytes,
            },
        )
        .map_err(|_| anyhow!("wallet encryption failed"))?;
    bytes.extend(ciphertext);
    save_new(path, &bytes)?;
    Ok(address_from_seed(&seed))
}

pub fn address(path: &Path, password: &[u8]) -> Result<String> {
    let seed = unlock(path, password)?;
    Ok(address_from_seed(&seed))
}

/// Verify the password and the authenticated ciphertext before copying the encrypted file.
pub fn copy_verified(from: &Path, to: &Path, password: &[u8]) -> Result<String> {
    let bytes = read_vault(from)?;
    let seed = decrypt(&bytes, password)?;
    save_new(to, &bytes)?;
    Ok(address_from_seed(&seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_authenticates_and_restores_without_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("wallet.orvw");
        let backup = dir.path().join("backup.orvw");
        let restored = dir.path().join("restored.orvw");
        let pass = b"a long test-only passphrase";
        let addr = create(&live, pass).unwrap();
        assert!(address(&live, b"different password").is_err());
        assert_eq!(copy_verified(&live, &backup, pass).unwrap(), addr);
        assert_eq!(copy_verified(&backup, &restored, pass).unwrap(), addr);
        assert!(copy_verified(&backup, &live, pass).is_err());
        assert_eq!(address(&restored, pass).unwrap(), addr);
        let mut corrupt = std::fs::read(&live).unwrap();
        corrupt[HEADER] ^= 1;
        std::fs::write(&live, corrupt).unwrap();
        assert!(address(&live, pass).is_err());
        assert!(create(&live, b"short").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&backup).unwrap().permissions().mode() & 0o077,
                0
            );
        }
    }
}
