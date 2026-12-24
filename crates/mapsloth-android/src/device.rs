//! What the Android device keeps for MapSloth: secrets, encrypted with a key
//! in its Keystore, and the certificates it trusts (ADR-0111).

use std::sync::Arc;

use mapsloth_session::app::{Kept, Secret, SecretError, SecretStore};

/// The device, as the app reaches it. Called from any thread, also while
/// the session is locked: it must not call back into it.
#[uniffi::export(with_foreign)]
pub trait Device: Send + Sync {
    /// Secret `name`, if one is kept.
    fn secret(&self, name: String) -> Result<Option<String>, DeviceError>;
    /// Keeps `value` as secret `name`, replacing it.
    fn keep_secret(&self, name: String, value: String) -> Result<(), DeviceError>;
    /// Removes secret `name` (no error if there is none).
    fn forget_secret(&self, name: String) -> Result<(), DeviceError>;
    /// The certificates (DER) the device trusts, the user's own included.
    fn trusted_roots(&self) -> Vec<Vec<u8>>;
}

/// Why the device could not read, keep or remove a secret.
#[derive(Debug, uniffi::Error)]
pub enum DeviceError {
    /// The device refused.
    Failed {
        /// What went wrong (never the secret).
        reason: String,
    },
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for DeviceError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for DeviceError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { reason: e.reason }
    }
}

/// The session's secrets, kept by the device.
pub(crate) struct DeviceSecretStore(pub(crate) Arc<dyn Device>);

fn refused(e: DeviceError) -> SecretError {
    SecretError(e.to_string())
}

impl SecretStore for DeviceSecretStore {
    fn get(&self, name: &str) -> Result<Option<Secret>, SecretError> {
        let value = self.0.secret(name.into()).map_err(refused)?;
        Ok(value.map(|value| Secret {
            value,
            kept: Kept::Encrypted,
        }))
    }

    fn set(&self, name: &str, value: &str) -> Result<Kept, SecretError> {
        self.0
            .keep_secret(name.into(), value.into())
            .map_err(refused)?;
        Ok(Kept::Encrypted)
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        self.0.forget_secret(name.into()).map_err(refused)
    }
}
