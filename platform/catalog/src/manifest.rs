use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::registry::{compatible, supported};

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

    pub fn relation_to(&self, other: &Self) -> VersionRelation {
        match self.cmp(other) {
            std::cmp::Ordering::Greater => VersionRelation::Upgrade,
            std::cmp::Ordering::Less => VersionRelation::Downgrade,
            std::cmp::Ordering::Equal => VersionRelation::Same,
        }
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

pub const MAX_VERSION: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowRef {
    pub id: String,
    pub version: i64,
}

impl WorkflowRef {
    pub fn new(id: impl Into<String>, version: i64) -> Result<Self, Error> {
        let workflow = Self {
            id: id.into(),
            version,
        };
        workflow.validate()?;
        Ok(workflow)
    }

    pub fn validate(&self) -> Result<(), Error> {
        check_name(&self.id, "default workflow")?;
        if !(1..=MAX_VERSION).contains(&self.version) {
            return Err(Error::InvalidManifest(
                "default workflow version out of range".to_string(),
            ));
        }
        Ok(())
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_workflow: Option<WorkflowRef>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum VersionRelation {
    Downgrade,
    Same,
    Upgrade,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChangeRejection {
    InvalidInstalled(String),
    InvalidCandidate(String),
    DifferentProduct {
        installed: ProductId,
        candidate: ProductId,
    },
    UnsupportedProvidesApiMajor {
        host_api_major: u32,
        major: u32,
    },
    UnsupportedRequiresApiMajor {
        host_api_major: u32,
        major: u32,
    },
    IncompatibleApiMajors {
        host_api_major: u32,
        consumer: u32,
        provider: u32,
    },
    SameVersionDifferentRelease {
        version: Version,
    },
    DowngradeNotConfirmed {
        installed: Version,
        candidate: Version,
    },
    DowngradeAcrossApiMajor {
        installed: u32,
        candidate: u32,
    },
    IrreversibleDowngrade {
        installed: Version,
        candidate: Version,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChangeDecision {
    Install,
    NoOp,
    Upgrade { from: Version, to: Version },
    Downgrade { from: Version, to: Version },
    Denied(ChangeRejection),
}

impl ChangeDecision {
    pub fn is_allowed(&self) -> bool {
        !matches!(self, Self::Denied(_))
    }

    pub fn relation(&self) -> Option<VersionRelation> {
        match self {
            Self::Install => None,
            Self::NoOp => Some(VersionRelation::Same),
            Self::Upgrade { .. } => Some(VersionRelation::Upgrade),
            Self::Downgrade { .. } => Some(VersionRelation::Downgrade),
            Self::Denied(_) => None,
        }
    }
}

impl fmt::Display for ChangeRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInstalled(message) => {
                write!(formatter, "installed manifest is invalid: {message}")
            }
            Self::InvalidCandidate(message) => {
                write!(formatter, "candidate manifest is invalid: {message}")
            }
            Self::DifferentProduct {
                installed,
                candidate,
            } => write!(
                formatter,
                "installed product {installed} does not match candidate {candidate}"
            ),
            Self::UnsupportedProvidesApiMajor {
                host_api_major,
                major,
            } => write!(
                formatter,
                "provides API major {major} is not supported by host API major {host_api_major}"
            ),
            Self::UnsupportedRequiresApiMajor {
                host_api_major,
                major,
            } => write!(
                formatter,
                "requires API major {major} is not supported by host API major {host_api_major}"
            ),
            Self::IncompatibleApiMajors {
                host_api_major,
                consumer,
                provider,
            } => write!(
                formatter,
                "API majors {consumer} and {provider} are incompatible on host API major {host_api_major}"
            ),
            Self::SameVersionDifferentRelease { version } => write!(
                formatter,
                "version {version} is already installed with a different release"
            ),
            Self::DowngradeNotConfirmed {
                installed,
                candidate,
            } => write!(
                formatter,
                "downgrade from {installed} to {candidate} is not confirmed"
            ),
            Self::DowngradeAcrossApiMajor {
                installed,
                candidate,
            } => write!(
                formatter,
                "downgrade across API majors {installed} to {candidate} is not allowed"
            ),
            Self::IrreversibleDowngrade {
                installed,
                candidate,
            } => write!(
                formatter,
                "downgrade from {installed} to {candidate} is irreversible"
            ),
        }
    }
}

impl std::error::Error for ChangeRejection {}

fn api_rejection(manifest: &Manifest, host_api_major: u32) -> Option<ChangeRejection> {
    if !supported(host_api_major, manifest.provides_api_major) {
        return Some(ChangeRejection::UnsupportedProvidesApiMajor {
            host_api_major,
            major: manifest.provides_api_major,
        });
    }
    if !supported(host_api_major, manifest.requires_api_major_min) {
        return Some(ChangeRejection::UnsupportedRequiresApiMajor {
            host_api_major,
            major: manifest.requires_api_major_min,
        });
    }
    None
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
        check_name(&self.migration.id, "migration id")?;
        if let Some(workflow) = &self.default_workflow {
            workflow.validate()?;
        }
        Ok(())
    }

    pub fn decide_install(&self, host_api_major: u32) -> ChangeDecision {
        if let Err(error) = self.validate() {
            return ChangeDecision::Denied(ChangeRejection::InvalidCandidate(error.to_string()));
        }
        if let Some(rejection) = api_rejection(self, host_api_major) {
            return ChangeDecision::Denied(rejection);
        }
        ChangeDecision::Install
    }

    pub fn decide_change(
        &self,
        installed: &Manifest,
        host_api_major: u32,
        downgrade_confirmed: bool,
    ) -> ChangeDecision {
        if let Err(error) = installed.validate() {
            return ChangeDecision::Denied(ChangeRejection::InvalidInstalled(error.to_string()));
        }
        if let Err(error) = self.validate() {
            return ChangeDecision::Denied(ChangeRejection::InvalidCandidate(error.to_string()));
        }
        if installed.product_id != self.product_id {
            return ChangeDecision::Denied(ChangeRejection::DifferentProduct {
                installed: installed.product_id.clone(),
                candidate: self.product_id.clone(),
            });
        }
        if let Some(rejection) = api_rejection(self, host_api_major) {
            return ChangeDecision::Denied(rejection);
        }
        match self.version.relation_to(&installed.version) {
            VersionRelation::Same => {
                if self == installed {
                    ChangeDecision::NoOp
                } else {
                    ChangeDecision::Denied(ChangeRejection::SameVersionDifferentRelease {
                        version: self.version,
                    })
                }
            }
            VersionRelation::Upgrade => {
                if supported(host_api_major, installed.provides_api_major)
                    && !compatible(
                        host_api_major,
                        installed.provides_api_major,
                        self.provides_api_major,
                    )
                {
                    return ChangeDecision::Denied(ChangeRejection::IncompatibleApiMajors {
                        host_api_major,
                        consumer: installed.provides_api_major,
                        provider: self.provides_api_major,
                    });
                }
                ChangeDecision::Upgrade {
                    from: installed.version,
                    to: self.version,
                }
            }
            VersionRelation::Downgrade => {
                if !downgrade_confirmed {
                    return ChangeDecision::Denied(ChangeRejection::DowngradeNotConfirmed {
                        installed: installed.version,
                        candidate: self.version,
                    });
                }
                if self.provides_api_major != installed.provides_api_major {
                    return ChangeDecision::Denied(ChangeRejection::DowngradeAcrossApiMajor {
                        installed: installed.provides_api_major,
                        candidate: self.provides_api_major,
                    });
                }
                if !installed.migration.reversible {
                    return ChangeDecision::Denied(ChangeRejection::IrreversibleDowngrade {
                        installed: installed.version,
                        candidate: self.version,
                    });
                }
                ChangeDecision::Downgrade {
                    from: installed.version,
                    to: self.version,
                }
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(version: Version, provides: u32, reversible: bool, digest: &str) -> Manifest {
        Manifest {
            schema: SCHEMA,
            product_id: ProductId::new("external.example.kitchen").unwrap(),
            owner: "kitchen-team".to_string(),
            publisher: "example".to_string(),
            version,
            digest: digest.to_string(),
            signature: None,
            provides_api_major: provides,
            requires_api_major_min: 2,
            surfaces: vec![Surface::Standalone],
            permissions: Vec::new(),
            routes: vec!["/kitchen".to_string()],
            entrypoint: "/kitchen".to_string(),
            depends_on: Vec::new(),
            companies: Vec::new(),
            migration: Migration {
                id: "m1".to_string(),
                reversible,
            },
            default_workflow: None,
        }
    }

    const D1: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const D2: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    #[test]
    fn fresh_install_requires_valid_supported_candidate() {
        let ok = manifest(Version::new(1, 0, 0), 3, true, D1);
        assert_eq!(ok.decide_install(3), ChangeDecision::Install);
        let old = manifest(Version::new(1, 0, 0), 1, true, D1);
        assert_eq!(
            old.decide_install(3),
            ChangeDecision::Denied(ChangeRejection::UnsupportedProvidesApiMajor {
                host_api_major: 3,
                major: 1,
            })
        );
        let mut bad = manifest(Version::new(1, 0, 0), 3, true, D1);
        bad.schema = 2;
        assert!(matches!(
            bad.decide_install(3),
            ChangeDecision::Denied(ChangeRejection::InvalidCandidate(_))
        ));
    }

    #[test]
    fn upgrade_allows_same_api_and_n_minus_1_to_n() {
        let installed = manifest(Version::new(1, 4, 0), 2, true, D1);
        let same_api = manifest(Version::new(1, 5, 0), 2, true, D1);
        assert_eq!(
            same_api.decide_change(&installed, 3, false),
            ChangeDecision::Upgrade {
                from: Version::new(1, 4, 0),
                to: Version::new(1, 5, 0),
            }
        );
        let next_api = manifest(Version::new(2, 0, 0), 3, true, D1);
        assert!(matches!(
            next_api.decide_change(&installed, 3, false),
            ChangeDecision::Upgrade { .. }
        ));
        let dropped = manifest(Version::new(2, 0, 0), 2, true, D1);
        let current = manifest(Version::new(1, 4, 0), 3, true, D1);
        assert_eq!(
            dropped.decide_change(&current, 3, false),
            ChangeDecision::Denied(ChangeRejection::IncompatibleApiMajors {
                host_api_major: 3,
                consumer: 3,
                provider: 2,
            })
        );
    }

    #[test]
    fn downgrade_requires_confirmation_reversible_and_same_api() {
        let installed = manifest(Version::new(1, 5, 0), 3, true, D1);
        let candidate = manifest(Version::new(1, 4, 0), 3, true, D2);
        assert_eq!(
            candidate.decide_change(&installed, 3, false),
            ChangeDecision::Denied(ChangeRejection::DowngradeNotConfirmed {
                installed: Version::new(1, 5, 0),
                candidate: Version::new(1, 4, 0),
            })
        );
        assert_eq!(
            candidate.decide_change(&installed, 3, true),
            ChangeDecision::Downgrade {
                from: Version::new(1, 5, 0),
                to: Version::new(1, 4, 0),
            }
        );
        let locked = manifest(Version::new(1, 5, 0), 3, false, D1);
        assert!(matches!(
            candidate.decide_change(&locked, 3, true),
            ChangeDecision::Denied(ChangeRejection::IrreversibleDowngrade { .. })
        ));
        let across = manifest(Version::new(1, 4, 0), 2, true, D2);
        assert_eq!(
            across.decide_change(&installed, 3, true),
            ChangeDecision::Denied(ChangeRejection::DowngradeAcrossApiMajor {
                installed: 3,
                candidate: 2,
            })
        );
    }

    #[test]
    fn same_version_and_product_guards() {
        let installed = manifest(Version::new(1, 4, 0), 3, true, D1);
        assert_eq!(
            installed.clone().decide_change(&installed, 3, true),
            ChangeDecision::NoOp
        );
        let other = manifest(Version::new(1, 4, 0), 3, true, D2);
        assert_eq!(
            other.decide_change(&installed, 3, true),
            ChangeDecision::Denied(ChangeRejection::SameVersionDifferentRelease {
                version: Version::new(1, 4, 0),
            })
        );
        let mut stranger = manifest(Version::new(1, 5, 0), 3, true, D1);
        stranger.product_id = ProductId::new("external.example.other").unwrap();
        assert!(matches!(
            stranger.decide_change(&installed, 3, true),
            ChangeDecision::Denied(ChangeRejection::DifferentProduct { .. })
        ));
        assert_eq!(
            Version::new(1, 5, 0).relation_to(&Version::new(1, 4, 0)),
            VersionRelation::Upgrade
        );
        assert_eq!(
            Version::new(1, 4, 0).relation_to(&Version::new(1, 4, 0)),
            VersionRelation::Same
        );
    }
}
