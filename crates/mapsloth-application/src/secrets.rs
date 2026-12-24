//! Secrets such as a VTT connection's API key (ADR-0078), kept by a
//! [`SecretStore`]: the system's password store where there is one, else
//! a file only the user can read.

use std::{collections::BTreeMap, fmt, sync::Mutex};

/// Where a secret is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// In the system's password store (KWallet, GNOME Keyring, Windows
    /// Credential Manager, …).
    PasswordStore,
    /// Encrypted, with a key the system keeps (Android's Keystore).
    Encrypted,
    /// In a file only the user can read (no password store available).
    File,
}

/// A secret and where it is kept.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret {
    /// The secret itself (never shown or logged).
    pub value: String,
    /// Where it is kept.
    pub kept: Kept,
}

// The value never shows in debug output.
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Secret")
            .field("value", &"…")
            .field("kept", &self.kept)
            .finish()
    }
}

/// Why a secret could not be read, kept or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretError(
    /// What went wrong.
    pub String,
);

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SecretError {}

/// Keeps secrets by name (implemented by `mapsloth-adapter-file`).
pub trait SecretStore: Send + Sync {
    /// Secret `name`, if one is kept.
    fn get(&self, name: &str) -> Result<Option<Secret>, SecretError>;

    /// Keeps `value` as secret `name` (replacing it); says where.
    fn set(&self, name: &str, value: &str) -> Result<Kept, SecretError>;

    /// Removes secret `name` (no error if there is none).
    fn delete(&self, name: &str) -> Result<(), SecretError>;
}

/// Secrets in memory, for tests and hosts without storage.
#[derive(Debug, Default)]
pub struct MemorySecretStore(Mutex<BTreeMap<String, String>>);

impl SecretStore for MemorySecretStore {
    fn get(&self, name: &str) -> Result<Option<Secret>, SecretError> {
        let secrets = self.0.lock().map_err(|e| SecretError(e.to_string()))?;
        Ok(secrets.get(name).map(|value| Secret {
            value: value.clone(),
            kept: Kept::PasswordStore,
        }))
    }

    fn set(&self, name: &str, value: &str) -> Result<Kept, SecretError> {
        let mut secrets = self.0.lock().map_err(|e| SecretError(e.to_string()))?;
        secrets.insert(name.into(), value.into());
        Ok(Kept::PasswordStore)
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        let mut secrets = self.0.lock().map_err(|e| SecretError(e.to_string()))?;
        secrets.remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_kept_replaced_and_removed() {
        let store = MemorySecretStore::default();
        assert_eq!(store.get("a").unwrap(), None);
        store.set("a", "one").unwrap();
        store.set("a", "two").unwrap();
        assert_eq!(store.get("a").unwrap().unwrap().value, "two");
        assert!(!format!("{:?}", store.get("a").unwrap()).contains("two"));
        store.delete("a").unwrap();
        store.delete("a").unwrap();
        assert_eq!(store.get("a").unwrap(), None);
    }
}
