use std::fs;
use std::path::Path;

use keyring::Entry;
use zeroize::Zeroizing;

use crate::config::GitRemoteConfig;
use crate::sync::SyncError;

const KEYRING_SERVICE: &str = "mwaune-git-sync";

pub fn keyring_account_key(remote_url: &str) -> String {
    let normalized: String = remote_url
        .trim()
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .to_ascii_lowercase();
    let digest: blake3::Hash = blake3::hash(normalized.as_bytes());
    format!("vault-{}", &digest.to_hex()[..16])
}

pub fn read_password_file(path: &Path) -> Result<Zeroizing<String>, SyncError> {
    let raw: String =
        fs::read_to_string(path).map_err(|e: std::io::Error| -> SyncError {
            SyncError::MissingSecret(format!(
                "Failed reading password_file {}: {e}",
                path.display()
            ))
        })?;

    let trimmed: String = raw
        .trim_end_matches(|c: char| -> bool { c == '\n' || c == '\r' })
        .to_string();

    if trimmed.is_empty() {
        return Err(SyncError::MissingSecret(format!(
            "password_file {} is empty",
            path.display()
        )));
    }

    Ok(Zeroizing::new(trimmed))
}

pub fn load_keyring_password(
    remote_url: &str,
) -> Result<Zeroizing<String>, SyncError> {
    let account: String = keyring_account_key(remote_url);
    let entry: Entry = Entry::new(KEYRING_SERVICE, &account).map_err(
        |e: keyring::Error| -> SyncError {
            SyncError::Keyring(format!("Keyring initialization failed: {e}"))
        },
    )?;

    let secret: String =
        entry
            .get_password()
            .map_err(|e: keyring::Error| -> SyncError {
                SyncError::MissingSecret(format!(
                    "No keyring password found for {remote_url}: {e}"
                ))
            })?;

    Ok(Zeroizing::new(secret))
}

pub fn store_keyring_password(
    remote_url: &str,
    password: &str,
) -> Result<(), SyncError> {
    if password.is_empty() {
        return Err(SyncError::MissingSecret(
            "Password cannot be empty".to_string(),
        ));
    }

    let account: String = keyring_account_key(remote_url);
    let entry: Entry = Entry::new(KEYRING_SERVICE, &account).map_err(
        |e: keyring::Error| -> SyncError {
            SyncError::Keyring(format!("Keyring initialization failed: {e}"))
        },
    )?;

    entry
        .set_password(password)
        .map_err(|e: keyring::Error| -> SyncError {
            SyncError::Keyring(format!(
                "Failed storing password in keyring: {e}"
            ))
        })
}

pub fn delete_keyring_password(remote_url: &str) -> Result<(), SyncError> {
    let account: String = keyring_account_key(remote_url);
    let entry: Entry = Entry::new(KEYRING_SERVICE, &account).map_err(
        |e: keyring::Error| -> SyncError {
            SyncError::Keyring(format!("Keyring initialization failed: {e}"))
        },
    )?;

    match entry.delete_credential() {
        | Ok(()) => Ok(()),
        | Err(keyring::Error::NoEntry) => Ok(()),
        | Err(e) => Err(SyncError::Keyring(format!(
            "Failed deleting keyring credential: {e}"
        ))),
    }
}

pub fn resolve_vault_password(
    remote: &GitRemoteConfig,
) -> Result<Zeroizing<String>, SyncError> {
    if let Some(ref file_path) = remote.password_file {
        return read_password_file(file_path);
    }

    load_keyring_password(&remote.url)
}

pub fn has_configured_secret(remote: &GitRemoteConfig) -> bool {
    if let Some(ref file_path) = remote.password_file {
        return file_path.is_file();
    }

    load_keyring_password(&remote.url).is_ok()
}
