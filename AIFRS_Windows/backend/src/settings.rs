//! Which provider and model write reports, and the keys for them.

use crate::db::{Db, DbError};
use crate::llm::{Llm, Provider};
use crate::secrets::Vault;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// What one provider is set to.
#[derive(Debug, serde::Serialize)]
pub struct ProviderSettings {
    pub id: &'static str,
    pub name: &'static str,
    /// Empty for "Automatic".
    pub model: String,
    pub base_url: String,
    pub has_key: bool,
    /// The key could not be protected for disk and goes when the app closes.
    pub key_temporary: bool,
    /// Whether it has all it needs to be asked.
    pub ready: bool,
}

#[derive(Debug, PartialEq)]
pub enum SettingsError {
    BadBaseUrl,
    Database(String),
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadBaseUrl => f.write_str(
                "The address must start with https://, or http:// for a service on this PC",
            ),
            Self::Database(e) => write!(f, "database: {e}"),
        }
    }
}

impl From<DbError> for SettingsError {
    fn from(e: DbError) -> Self {
        Self::Database(e.0)
    }
}

pub struct Settings {
    db: Arc<Db>,
    vault: Box<dyn Vault>,
    /// Keys that could not be protected for disk; gone when the app closes.
    unsaved: Mutex<HashMap<Provider, String>>,
    /// Replaces every provider's standard address (tests).
    stand_in: Option<String>,
}

/// Plain HTTP would put the key on the network, so only this PC may use it.
fn acceptable(address: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(address) else {
        return false;
    };
    let local = crate::llm::is_this_pc(address);
    url.username().is_empty()
        && url.password().is_none()
        && (url.scheme() == "https" || (url.scheme() == "http" && local))
}

impl Settings {
    /// Encrypts for this Windows user; `None` where the system cannot.
    pub fn seal(&self, plain: &[u8]) -> Option<Vec<u8>> {
        self.vault.protect(plain)
    }

    pub fn unseal(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        self.vault.unprotect(sealed)
    }

    pub fn new(db: Arc<Db>, vault: Box<dyn Vault>, stand_in: Option<String>) -> Self {
        Self {
            db,
            vault,
            unsaved: Mutex::default(),
            stand_in,
        }
    }

    fn text(&self, key: &str) -> Result<String, SettingsError> {
        let value = self.db.setting(key)?.unwrap_or_default();
        Ok(String::from_utf8_lossy(&value).into_owned())
    }

    /// The chosen provider, or none: reports then come without commentary.
    pub fn provider(&self) -> Result<Option<Provider>, SettingsError> {
        Ok(Provider::from_id(&self.text("provider")?))
    }

    pub fn choose(&self, provider: Option<Provider>) -> Result<(), SettingsError> {
        let id = provider.map_or("", Provider::id);
        Ok(self.db.set_setting("provider", id.as_bytes())?)
    }

    pub fn base_url(&self, provider: Provider) -> Result<String, SettingsError> {
        let stored = self.text(&format!("{}.base_url", provider.id()))?;
        Ok(if !stored.is_empty() {
            stored
        } else if let Some(stand_in) = &self.stand_in {
            format!("{stand_in}/{}", provider.id())
        } else {
            provider.default_base_url().to_string()
        })
    }

    /// Changing the address forgets the key, so a key is only ever sent to the
    /// address it was entered for. Empty restores the standard address.
    pub fn set_base_url(&self, provider: Provider, address: &str) -> Result<(), SettingsError> {
        let address = address.trim().trim_end_matches('/');
        if !address.is_empty() && !acceptable(address) {
            return Err(SettingsError::BadBaseUrl);
        }
        let name = format!("{}.base_url", provider.id());
        let new = if address == provider.default_base_url() {
            ""
        } else {
            address
        };
        if self.text(&name)? != new {
            self.set_key(provider, "")?;
            self.db.set_setting(&name, new.as_bytes())?;
        }
        Ok(())
    }

    pub fn set_model(&self, provider: Provider, model: &str) -> Result<(), SettingsError> {
        let name = format!("{}.model", provider.id());
        Ok(self.db.set_setting(&name, model.trim().as_bytes())?)
    }

    pub fn model(&self, provider: Provider) -> Result<String, SettingsError> {
        self.text(&format!("{}.model", provider.id()))
    }

    /// Stores a key; an empty one removes it.
    pub fn set_key(&self, provider: Provider, key: &str) -> Result<(), SettingsError> {
        let name = format!("{}.key", provider.id());
        let key = key.trim();
        let mut unsaved = self.unsaved.lock().unwrap_or_else(|p| p.into_inner());
        unsaved.remove(&provider);
        match (!key.is_empty())
            .then(|| self.vault.protect(key.as_bytes()))
            .flatten()
        {
            Some(sealed) => self.db.set_setting(&name, &sealed)?,
            None => {
                self.db.set_setting(&name, &[])?;
                if !key.is_empty() {
                    unsaved.insert(provider, key.to_string());
                }
            }
        }
        Ok(())
    }

    pub fn key(&self, provider: Provider) -> Result<Option<String>, SettingsError> {
        let unsaved = self.unsaved.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(key) = unsaved.get(&provider) {
            return Ok(Some(key.clone()));
        }
        let sealed = self
            .db
            .setting(&format!("{}.key", provider.id()))?
            .filter(|s| !s.is_empty());
        // A database copied from another account cannot be opened: no key.
        Ok(sealed
            .and_then(|s| self.vault.unprotect(&s))
            .and_then(|plain| String::from_utf8(plain).ok()))
    }

    pub fn describe(&self, provider: Provider) -> Result<ProviderSettings, SettingsError> {
        let base_url = self.base_url(provider)?;
        let model = self.model(provider)?;
        let has_key = self.key(provider)?.is_some();
        let key_temporary = self
            .unsaved
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains_key(&provider);
        // A service on this PC may need no key.
        let ready = match provider {
            Provider::Custom => !base_url.is_empty() && !model.is_empty(),
            _ => has_key,
        };
        Ok(ProviderSettings {
            id: provider.id(),
            name: provider.name(),
            model,
            base_url,
            has_key,
            key_temporary,
            ready,
        })
    }

    /// A client for `provider` with its stored address and key.
    pub fn llm(&self, provider: Provider) -> Result<Llm, SettingsError> {
        Ok(Llm::new(
            provider,
            &self.base_url(provider)?,
            &self.key(provider)?.unwrap_or_default(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoProtection;

    impl Vault for NoProtection {
        fn protect(&self, _: &[u8]) -> Option<Vec<u8>> {
            None
        }

        fn unprotect(&self, _: &[u8]) -> Option<Vec<u8>> {
            None
        }
    }

    #[test]
    fn a_key_that_cannot_be_protected_is_said_to_be_temporary() {
        let db = Arc::new(Db::in_memory().unwrap());
        let settings = Settings::new(db, Box::new(NoProtection), None);
        settings.set_key(Provider::Claude, "k").unwrap();
        let described = settings.describe(Provider::Claude).unwrap();
        assert!(described.has_key && described.key_temporary);
        settings.set_key(Provider::Claude, "").unwrap();
        let described = settings.describe(Provider::Claude).unwrap();
        assert!(!described.has_key && !described.key_temporary);
    }
}
