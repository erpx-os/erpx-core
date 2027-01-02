use super::PersistenceError;
use serde::Deserialize;
use sqlx::postgres::PgConnectOptions;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    str::FromStr,
};

#[derive(Clone)]
pub struct DatabaseConfig {
    pub(crate) options: PgConnectOptions,
}
impl std::fmt::Debug for DatabaseConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DatabaseConfig([REDACTED])")
    }
}
impl DatabaseConfig {
    pub fn from_url(url: &str) -> Result<Self, PersistenceError> {
        if !(url.starts_with("postgres://") || url.starts_with("postgresql://")) {
            return Err(PersistenceError::new("INVALID_DATABASE_URL"));
        }
        let options = PgConnectOptions::from_str(url)
            .map_err(|_| PersistenceError::new("INVALID_DATABASE_URL"))?;
        Self::from_options(options)
    }
    pub fn from_options(options: PgConnectOptions) -> Result<Self, PersistenceError> {
        if options.get_database().is_none_or(str::is_empty) {
            return Err(PersistenceError::new("DATABASE_NAME_REQUIRED"));
        }
        Ok(Self { options })
    }
    /// Exact configured database identity for read-only worker attestation.
    pub fn database_name(&self) -> Option<&str> {
        self.options.get_database()
    }
    /// A distinct process identity permits diagnostics and cancellation without
    /// changing the configured endpoint or credentials.
    pub fn with_application_name(&self, application: &str) -> Result<Self, PersistenceError> {
        if application.is_empty()
            || application.len() > 63
            || !application
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'/'))
        {
            return Err(PersistenceError::new("DATABASE_WORKER_IDENTITY_INVALID"));
        }
        Ok(Self {
            options: self.options.clone().application_name(application),
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DatabaseBinding {
    ControlWrite,
    ControlRead,
    HoldingWrite(String),
    HoldingRead(String),
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceSlot {
    id: String,
    write: String,
    read: String,
    files: String,
    #[serde(default)]
    beta: bool,
    #[serde(default, rename = "internal")]
    _internal: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestDocument {
    version: u32,
    databases: BTreeMap<String, String>,
    slots: Vec<ResourceSlot>,
}
/// A validated configuration. Deserialization is confined to the private document.
#[derive(Clone)]
pub struct DatabaseManifest {
    version: u32,
    databases: BTreeMap<String, String>,
    slots: Vec<ResourceSlot>,
}
impl std::fmt::Debug for DatabaseManifest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DatabaseManifest([REDACTED])")
    }
}
fn binding_name(value: &str) -> bool {
    (3..=61).contains(&value.len())
        && value.as_bytes()[0].is_ascii_uppercase()
        && value
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}
impl DatabaseManifest {
    pub fn parse(json: &str) -> Result<Self, PersistenceError> {
        let document: ManifestDocument = serde_json::from_str(json)
            .map_err(|_| PersistenceError::new("INVALID_DATABASE_MANIFEST"))?;
        let manifest = Self {
            version: document.version,
            databases: document.databases,
            slots: document.slots,
        };
        if manifest.version != 1
            || manifest.slots.len() > 22
            || manifest.slots.iter().filter(|s| s.beta).count() > 20
        {
            return Err(PersistenceError::new("INVALID_DATABASE_MANIFEST"));
        }
        let mut unique = BTreeSet::new();
        unique.insert("CONTROL_DB");
        unique.insert("CONTROL_READ_DB");
        for slot in &manifest.slots {
            if !(3..=24).contains(&slot.id.len())
                || !slot
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                || !unique.insert(slot.id.as_str())
            {
                return Err(PersistenceError::new("INVALID_DATABASE_MANIFEST"));
            }
            for name in [&slot.write, &slot.read, &slot.files] {
                if !binding_name(name) || !unique.insert(name) {
                    return Err(PersistenceError::new("INVALID_DATABASE_MANIFEST"));
                }
            }
            if !manifest.databases.contains_key(&slot.write)
                || !manifest.databases.contains_key(&slot.read)
            {
                return Err(PersistenceError::new("DATABASE_BINDING_REQUIRED"));
            }
        }
        let mut resolved: BTreeMap<String, String> = BTreeMap::new();
        for (name, url) in &manifest.databases {
            if !binding_name(name) {
                return Err(PersistenceError::new("INVALID_DATABASE_MANIFEST"));
            }
            let config = DatabaseConfig::from_url(url)?;
            resolved.insert(
                name.clone(),
                config.database_name().unwrap_or_default().to_owned(),
            );
        }
        if !manifest.databases.contains_key("CONTROL_DB")
            || !manifest.databases.contains_key("CONTROL_READ_DB")
        {
            return Err(PersistenceError::new("CONTROL_DATABASE_REQUIRED"));
        }
        let mut owners: BTreeMap<String, String> = BTreeMap::new();
        for slot in &manifest.slots {
            owners.insert(slot.write.clone(), slot.id.clone());
            owners.insert(slot.read.clone(), slot.id.clone());
        }
        owners.insert("CONTROL_READ_DB".to_owned(), "CONTROL_DB".to_owned());
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        for (name, database) in &resolved {
            let owner = owners.get(name).unwrap_or(name);
            if let Some(existing) = seen.get(database) {
                if existing != owner {
                    return Err(PersistenceError::new("DUPLICATE_DATABASE_BINDING"));
                }
            } else {
                seen.insert(database.clone(), owner.clone());
            }
        }
        Ok(manifest)
    }
    pub async fn load(path: impl AsRef<Path>) -> Result<Self, PersistenceError> {
        if !path.as_ref().is_absolute() {
            return Err(PersistenceError::new("ABSOLUTE_DATABASE_MANIFEST_REQUIRED"));
        }
        let json = tokio::fs::read_to_string(path)
            .await
            .map_err(|_| PersistenceError::new("DATABASE_MANIFEST_UNAVAILABLE"))?;
        Self::parse(&json)
    }
    /// Reviewed Holding slot ids in manifest order. Callers resolve each
    /// explicit write/read binding through [`Self::database`]; nothing is
    /// derived from the id.
    pub fn holdings(&self) -> impl Iterator<Item = &str> {
        self.slots.iter().map(|slot| slot.id.as_str())
    }
    /// Beta slots keep the retained active-slot gate for delivery workers.
    pub fn holding_is_beta(&self, holding_id: &str) -> bool {
        self.slots
            .iter()
            .find(|slot| slot.id == holding_id)
            .is_some_and(|slot| slot.beta)
    }
    pub fn database(&self, binding: DatabaseBinding) -> Result<DatabaseConfig, PersistenceError> {
        let name = match binding {
            DatabaseBinding::ControlWrite => "CONTROL_DB",
            DatabaseBinding::ControlRead => "CONTROL_READ_DB",
            DatabaseBinding::HoldingWrite(ref id) => {
                &self
                    .slots
                    .iter()
                    .find(|s| &s.id == id)
                    .ok_or_else(|| PersistenceError::new("RESOURCE_SLOT_UNKNOWN"))?
                    .write
            }
            DatabaseBinding::HoldingRead(ref id) => {
                &self
                    .slots
                    .iter()
                    .find(|s| &s.id == id)
                    .ok_or_else(|| PersistenceError::new("RESOURCE_SLOT_UNKNOWN"))?
                    .read
            }
        };
        DatabaseConfig::from_url(
            self.databases
                .get(name)
                .ok_or_else(|| PersistenceError::new("DATABASE_BINDING_REQUIRED"))?,
        )
    }
}
