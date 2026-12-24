use anyhow::{Context, Result, ensure};
use russh::keys::{
    Algorithm, PrivateKey,
    ssh_key::{
        LineEnding,
        private::{Ed25519Keypair, KeypairData},
    },
};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

/// Publish a newly generated host key atomically. Never replace a key that is
/// unreadable or damaged, since that would silently change its fingerprint.
pub fn load(data: &Path) -> Result<PrivateKey> {
    fs::create_dir_all(data)?;
    let path = data.join("ssh_host_ed25519_key");
    if !path.try_exists()? {
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).map_err(|e| anyhow::anyhow!("host key random source: {e}"))?;
        let key = PrivateKey::new(
            KeypairData::Ed25519(Ed25519Keypair::from_seed(&seed)),
            "quackword",
        )?;
        let pem = key.to_openssh(LineEnding::LF)?;
        let mut temp = tempfile::NamedTempFile::new_in(data)?;
        temp.write_all(pem.as_bytes())?;
        temp.as_file().sync_all()?;
        if let Err(e) = temp.persist_noclobber(&path)
            && e.error.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e.error.into());
        }
        #[cfg(unix)]
        fs::File::open(data)?.sync_all()?;
    }
    let metadata = fs::symlink_metadata(&path)?;
    ensure!(
        metadata.is_file() && metadata.len() < 4096,
        "invalid host key file"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            metadata.permissions().mode() & 0o077 == 0,
            "host key must be private (mode 0600)"
        );
    }
    let key = PrivateKey::read_openssh_file(path).context("read SSH host key")?;
    ensure!(
        !key.is_encrypted() && key.algorithm() == Algorithm::Ed25519,
        "expected a private Ed25519 host key"
    );
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_across_restarts_and_damaged_keys_are_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let first = load(dir.path()).unwrap();
        assert_eq!(first.public_key(), load(dir.path()).unwrap().public_key());
        let file = dir.path().join("ssh_host_ed25519_key");
        fs::write(&file, b"damaged").unwrap();
        assert!(load(dir.path()).is_err());
        assert_eq!(fs::read(file).unwrap(), b"damaged");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_group_or_world_accessible_key() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        load(dir.path()).unwrap();
        let file = dir.path().join("ssh_host_ed25519_key");
        fs::set_permissions(file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(load(dir.path()).is_err());
    }
}
