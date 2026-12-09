//! Secrets in the system's password store (ADR-0078), through `keyring`:
//! the Secret Service (KWallet, GNOME Keyring) on Linux, the Credential
//! Manager on Windows. Where none answers, a file only the user can read
//! (`<dir>/<name>-key`, as ADR-0073 kept keys); such a file is moved into
//! the password store once one answers.

use std::{
    fmt, fs,
    path::{Path, PathBuf},
};

use mapsloth_application::secrets::{Kept, Secret, SecretError, SecretStore};

/// The password store's service name for MapSloth's entries.
const SERVICE: &str = "MapSloth";

/// The system's password store, with files as fallback.
pub struct SystemSecretStore {
    dir: PathBuf,
    vault: Box<dyn Vault>,
}

impl fmt::Debug for SystemSecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemSecretStore")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl SystemSecretStore {
    /// Secrets of the configuration in `dir` (fallback files go there).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self::with_vault(dir, Box::new(KeyringVault))
    }

    fn with_vault(dir: impl Into<PathBuf>, vault: Box<dyn Vault>) -> Self {
        Self {
            dir: dir.into(),
            vault,
        }
    }

    /// The entry's name in the password store: the configuration's
    /// directory and the secret's name, so separate configurations
    /// (`MAPSLOTH_CONFIG_DIR`) keep separate secrets.
    fn entry(&self, name: &str) -> String {
        format!("{}/{name}", self.dir.display())
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}-key"))
    }
}

impl SecretStore for SystemSecretStore {
    fn get(&self, name: &str) -> Result<Option<Secret>, SecretError> {
        let file = self.file(name);
        match self.vault.get(&self.entry(name)) {
            Ok(Some(value)) => Ok(Some(Secret {
                value,
                kept: Kept::PasswordStore,
            })),
            Ok(None) => {
                let Some(value) = read_file(&file) else {
                    return Ok(None);
                };
                // A key from before ADR-0078 (or kept while no store
                // answered): moved into the password store.
                let kept = if self.vault.set(&self.entry(name), &value).is_ok() {
                    let _ = fs::remove_file(&file);
                    Kept::PasswordStore
                } else {
                    Kept::File
                };
                Ok(Some(Secret { value, kept }))
            }
            Err(_) => Ok(read_file(&file).map(|value| Secret {
                value,
                kept: Kept::File,
            })),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<Kept, SecretError> {
        let file = self.file(name);
        if self.vault.set(&self.entry(name), value).is_ok() {
            remove_file(&file)?;
            return Ok(Kept::PasswordStore);
        }
        write_file(&file, value).map_err(|e| SecretError(e.to_string()))?;
        Ok(Kept::File)
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        let vault = self.vault.delete(&self.entry(name));
        remove_file(&self.file(name))?;
        vault.map_err(SecretError)
    }
}

/// A password store's entries of MapSloth.
trait Vault: Send + Sync {
    /// `Ok(None)`: no such entry; `Err`: the store didn't answer.
    fn get(&self, entry: &str) -> Result<Option<String>, String>;
    fn set(&self, entry: &str, value: &str) -> Result<(), String>;
    /// No error if there is no such entry or no store.
    fn delete(&self, entry: &str) -> Result<(), String>;
}

/// The system's password store.
struct KeyringVault;

impl Vault for KeyringVault {
    fn get(&self, entry: &str) -> Result<Option<String>, String> {
        let e = keyring::Entry::new(SERVICE, entry).map_err(|e| e.to_string())?;
        match e.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn set(&self, entry: &str, value: &str) -> Result<(), String> {
        keyring::Entry::new(SERVICE, entry)
            .and_then(|e| e.set_password(value))
            .map_err(|e| e.to_string())
    }

    fn delete(&self, entry: &str) -> Result<(), String> {
        let Ok(e) = keyring::Entry::new(SERVICE, entry) else {
            return Ok(());
        };
        match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry | keyring::Error::NoDefaultStore) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// The value in `file`, if there is one (trimmed).
fn read_file(file: &Path) -> Option<String> {
    let value = fs::read_to_string(file).ok()?.trim().to_string();
    (!value.is_empty()).then_some(value)
}

/// Writes `value` to `file`, readable by its owner only.
fn write_file(file: &Path, value: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    std::io::Write::write_all(&mut f, value.as_bytes())
}

/// Removes `file`; none there is fine.
fn remove_file(file: &Path) -> Result<(), SecretError> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(SecretError(e.to_string())),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        sync::{Arc, Mutex},
    };

    use super::*;

    /// A password store in memory, or none answering (`None`).
    #[derive(Clone, Default)]
    struct FakeVault(Arc<Mutex<Option<BTreeMap<String, String>>>>);

    impl FakeVault {
        fn running() -> Self {
            Self(Arc::new(Mutex::new(Some(BTreeMap::new()))))
        }
    }

    impl Vault for FakeVault {
        fn get(&self, entry: &str) -> Result<Option<String>, String> {
            let store = self.0.lock().unwrap();
            let store = store.as_ref().ok_or("no password store")?;
            Ok(store.get(entry).cloned())
        }
        fn set(&self, entry: &str, value: &str) -> Result<(), String> {
            let mut store = self.0.lock().unwrap();
            let store = store.as_mut().ok_or("no password store")?;
            store.insert(entry.into(), value.into());
            Ok(())
        }
        fn delete(&self, entry: &str) -> Result<(), String> {
            if let Some(store) = self.0.lock().unwrap().as_mut() {
                store.remove(entry);
            }
            Ok(())
        }
    }

    #[test]
    fn keys_go_into_the_password_store_and_old_files_move_there() {
        let dir = tempfile::tempdir().unwrap();
        // A key file from before ADR-0078.
        write_file(&dir.path().join("foundry-key"), "old secret\n").unwrap();
        let vault = FakeVault::running();
        let store = SystemSecretStore::with_vault(dir.path(), Box::new(vault.clone()));
        let secret = store.get("foundry").unwrap().unwrap();
        assert_eq!(secret.value, "old secret");
        assert_eq!(secret.kept, Kept::PasswordStore);
        assert!(!dir.path().join("foundry-key").exists(), "moved");
        let entry = format!("{}/foundry", dir.path().display());
        assert_eq!(
            vault
                .0
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .get(&entry)
                .cloned(),
            Some("old secret".to_string())
        );
        assert_eq!(store.set("friend", "new").unwrap(), Kept::PasswordStore);
        assert!(!dir.path().join("friend-key").exists());
        store.delete("foundry").unwrap();
        assert_eq!(store.get("foundry").unwrap(), None);
    }

    #[test]
    fn without_a_password_store_keys_stay_in_owner_only_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = SystemSecretStore::with_vault(dir.path(), Box::new(FakeVault::default()));
        assert_eq!(store.set("foundry", "secret").unwrap(), Kept::File);
        let secret = store.get("foundry").unwrap().unwrap();
        assert_eq!((secret.value.as_str(), secret.kept), ("secret", Kept::File));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = dir.path().join("foundry-key");
            let mode = fs::metadata(file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        store.delete("foundry").unwrap();
        assert_eq!(store.get("foundry").unwrap(), None);
    }

    #[test]
    fn a_password_store_that_answers_later_takes_the_file_over() {
        let dir = tempfile::tempdir().unwrap();
        let vault = FakeVault::default();
        let store = SystemSecretStore::with_vault(dir.path(), Box::new(vault.clone()));
        store.set("foundry", "secret").unwrap();
        *vault.0.lock().unwrap() = Some(BTreeMap::new());
        assert_eq!(
            store.get("foundry").unwrap().unwrap().kept,
            Kept::PasswordStore
        );
        assert!(!dir.path().join("foundry-key").exists());
    }

    /// The real password store: run with `cargo test -p
    /// mapsloth-adapter-file -- --ignored` in a desktop session (it may
    /// ask to unlock it). Its entry is removed again.
    #[test]
    #[ignore = "uses the system's password store"]
    fn the_system_password_store_keeps_a_secret() {
        let dir = tempfile::tempdir().unwrap();
        let store = SystemSecretStore::new(dir.path());
        assert_eq!(store.set("probe", "s3cret").unwrap(), Kept::PasswordStore);
        let secret = store.get("probe").unwrap().unwrap();
        store.delete("probe").unwrap();
        assert_eq!(secret.value, "s3cret");
        assert_eq!(store.get("probe").unwrap(), None);
    }
}
