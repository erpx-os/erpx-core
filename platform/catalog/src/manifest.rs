use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::Error;

pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProductId(String);

impl ProductId {
    pub fn new(value: impl Into<String>) -> Result<Self, Error> {
        let value = value.into();
        check_product_id(&value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProductId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl TryFrom<String> for ProductId {
    type Error = Error;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<ProductId> for String {
    fn from(value: ProductId) -> Self {
        value.0
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    pub fn parse(value: &str) -> Result<Self, Error> {
        let invalid = || Error::InvalidManifest(format!("invalid version: {value}"));
        let mut parts = value.split('.');
        let major = parse_part(parts.next(), &invalid)?;
        let minor = parse_part(parts.next(), &invalid)?;
        let patch = parse_part(parts.next(), &invalid)?;
        if parts.next().is_some() {
            return Err(invalid());
        }
        Ok(Self {
            major,
            minor,
            patch,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl TryFrom<String> for Version {
    type Error = Error;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Version> for String {
    fn from(value: Version) -> Self {
        value.to_string()
    }
}

fn parse_part(part: Option<&str>, invalid: &dyn Fn() -> Error) -> Result<u32, Error> {
    let part = part.ok_or_else(invalid)?;
    if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
        return Err(invalid());
    }
    part.parse::<u32>().map_err(|_| invalid())
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    Standalone,
    Shell,
    Window,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    pub module: String,
    pub min_version: Version,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Migration {
    pub id: String,
    pub reversible: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub product_id: ProductId,
    pub owner: String,
    pub publisher: String,
    pub version: Version,
    pub digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    pub provides_api_major: u32,
    pub requires_api_major_min: u32,
    pub surfaces: Vec<Surface>,
    pub permissions: Vec<String>,
    pub routes: Vec<String>,
    pub entrypoint: String,
    pub depends_on: Vec<Dependency>,
    pub companies: Vec<String>,
    pub migration: Migration,
}

impl Manifest {
    pub fn from_json(text: &str) -> Result<Self, Error> {
        let manifest: Self = serde_json::from_str(text)
            .map_err(|error| Error::InvalidManifest(error.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn to_json(&self) -> Result<String, Error> {
        serde_json::to_string(self).map_err(|error| Error::InvalidManifest(error.to_string()))
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.schema != SCHEMA {
            return Err(Error::UnsupportedSchema(self.schema));
        }
        check_product_id(self.product_id.as_str())?;
        check_text(&self.owner, "owner")?;
        check_text(&self.publisher, "publisher")?;
        check_digest(&self.digest)?;
        if let Some(signature) = &self.signature {
            check_text(signature, "signature")?;
        }
        if self.provides_api_major == 0 || self.requires_api_major_min == 0 {
            return Err(Error::InvalidManifest(
                "API majors must be positive".to_string(),
            ));
        }
        if self.surfaces.is_empty() {
            return Err(Error::InvalidManifest(
                "at least one opening surface is required".to_string(),
            ));
        }
        if self.surfaces.iter().copied().collect::<BTreeSet<_>>().len() != self.surfaces.len() {
            return Err(Error::InvalidManifest(
                "duplicate opening surface".to_string(),
            ));
        }
        check_names(&self.permissions, "permission")?;
        if self.routes.is_empty() {
            return Err(Error::InvalidManifest(
                "at least one route is required".to_string(),
            ));
        }
        for route in &self.routes {
            check_route(route)?;
        }
        check_route(&self.entrypoint)?;
        if !self.routes.iter().any(|route| route == &self.entrypoint) {
            return Err(Error::InvalidManifest(
                "entrypoint must be one of the declared routes".to_string(),
            ));
        }
        let mut modules: BTreeSet<&str> = BTreeSet::new();
        for dependency in &self.depends_on {
            check_name(&dependency.module, "dependency module")?;
            if !modules.insert(dependency.module.as_str()) {
                return Err(Error::InvalidManifest(format!(
                    "duplicate dependency module: {}",
                    dependency.module
                )));
            }
        }
        check_names(&self.companies, "company")?;
        check_name(&self.migration.id, "migration id")
    }
}

fn check_product_id(value: &str) -> Result<(), Error> {
    let valid = !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'))
        && value
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && value
            .as_bytes()
            .last()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && !value.contains("..");
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidManifest(format!(
            "invalid product id: {value}"
        )))
    }
}

pub(crate) fn check_name(value: &str, what: &str) -> Result<(), Error> {
    let valid = !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidManifest(format!("invalid {what}: {value}")))
    }
}

fn check_names(values: &[String], what: &str) -> Result<(), Error> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for value in values {
        check_name(value, what)?;
        if !seen.insert(value.as_str()) {
            return Err(Error::InvalidManifest(format!("duplicate {what}: {value}")));
        }
    }
    Ok(())
}

fn check_text(value: &str, what: &str) -> Result<(), Error> {
    let valid =
        !value.is_empty() && value.chars().count() <= 512 && !value.chars().any(char::is_control);
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidManifest(format!("invalid {what}")))
    }
}

fn check_digest(value: &str) -> Result<(), Error> {
    let valid = value.len() == 64
        && value
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidManifest(
            "digest must be 64 lowercase hexadecimal characters".to_string(),
        ))
    }
}

fn check_route(route: &str) -> Result<(), Error> {
    let lowered = route.to_ascii_lowercase();
    let unsafe_route = route.is_empty()
        || !route.starts_with('/')
        || route.starts_with("//")
        || route.contains("://")
        || route.contains('\\')
        || route.contains('?')
        || route.contains('#')
        || route.chars().any(|c| c.is_control() || c.is_whitespace())
        || route.split('/').any(|segment| segment == "..")
        || lowered.contains("%2e")
        || lowered.contains("%2f")
        || lowered.contains("%5c");
    if unsafe_route {
        Err(Error::UnsafeRoute(route.to_string()))
    } else {
        Ok(())
    }
}
