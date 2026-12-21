use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::{Error, TrustError};
use crate::manifest::{
    ChangeDecision, ChangeRejection, Manifest, ProductId, Surface, Version, WorkflowRef,
    check_name,
};

pub trait TrustPort {
    fn verify(&self, manifest: &Manifest) -> Result<String, crate::error::TrustError>;
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Receipt {
    pub command_id: String,
    pub product_id: ProductId,
    pub version: Version,
    pub digest: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenGrant {
    pub product_id: ProductId,
    pub version: Version,
    pub route: String,
    pub surface: Surface,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UninstallReceipt {
    pub product_id: ProductId,
    pub version: Version,
    pub keep_data: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Seal {
    version: Version,
    digest: String,
    signer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default_workflow: Option<WorkflowRef>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Record {
    staged: Manifest,
    active: Option<Manifest>,
    history: Vec<Manifest>,
    #[serde(default)]
    staged_seal: Option<Seal>,
    #[serde(default)]
    active_seal: Option<Seal>,
    #[serde(default)]
    last_active: Option<Manifest>,
    #[serde(default)]
    last_active_seal: Option<Seal>,
    #[serde(default)]
    history_seals: Vec<Option<Seal>>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Registry {
    host_api_major: u32,
    modules: BTreeMap<String, Version>,
    permissions: BTreeSet<String>,
    products: BTreeMap<ProductId, Record>,
    commands: BTreeMap<String, (Manifest, Receipt)>,
    #[serde(default)]
    generation: u64,
}

pub fn supported(host_api_major: u32, major: u32) -> bool {
    major >= 1 && (major == host_api_major || (host_api_major > 1 && major == host_api_major - 1))
}

pub fn compatible(host_api_major: u32, consumer_major: u32, provider_major: u32) -> bool {
    supported(host_api_major, consumer_major)
        && supported(host_api_major, provider_major)
        && (consumer_major == provider_major
            || (provider_major == host_api_major && consumer_major + 1 == host_api_major))
}

impl Registry {
    pub fn new(host_api_major: u32) -> Self {
        Self {
            host_api_major,
            modules: BTreeMap::new(),
            permissions: BTreeSet::new(),
            products: BTreeMap::new(),
            commands: BTreeMap::new(),
            generation: 0,
        }
    }

    pub fn host_api_major(&self) -> u32 {
        self.host_api_major
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn set_generation(&mut self, generation: u64) {
        self.generation = generation;
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        for module in self.modules.keys() {
            check_name(module, "dependency module")?;
        }
        for permission in &self.permissions {
            check_name(permission, "permission")?;
        }
        for (product, record) in &self.products {
            record.staged.validate()?;
            check_product(product, &record.staged)?;
            if let Some(seal) = &record.staged_seal {
                check_seal(seal, &record.staged)?;
            }
            if record.active.is_none() && record.active_seal.is_some() {
                return Err(Error::InvalidManifest(format!(
                    "snapshot seal without active product {product}"
                )));
            }
            if record.last_active.is_none() && record.last_active_seal.is_some() {
                return Err(Error::InvalidManifest(format!(
                    "snapshot seal without last active product {product}"
                )));
            }
            if let Some(active) = &record.active {
                active.validate()?;
                check_product(product, active)?;
                if let Some(seal) = &record.active_seal {
                    check_seal(seal, active)?;
                }
            }
            if let Some(last_active) = &record.last_active {
                last_active.validate()?;
                check_product(product, last_active)?;
                if let Some(seal) = &record.last_active_seal {
                    check_seal(seal, last_active)?;
                }
            }
            if record.history_seals.len() > record.history.len() {
                return Err(Error::InvalidManifest(format!(
                    "snapshot seal history does not match product {product}"
                )));
            }
            for (index, previous) in record.history.iter().enumerate() {
                previous.validate()?;
                check_product(product, previous)?;
                if let Some(Some(seal)) = record.history_seals.get(index) {
                    check_seal(seal, previous)?;
                }
            }
        }
        for (command_id, (manifest, receipt)) in &self.commands {
            check_command_id(command_id)?;
            manifest.validate()?;
            if receipt.command_id != *command_id
                || receipt.product_id != manifest.product_id
                || receipt.version != manifest.version
                || receipt.digest != manifest.digest
            {
                return Err(Error::InvalidManifest(format!(
                    "snapshot receipt does not match command {command_id}"
                )));
            }
        }
        Ok(())
    }

    pub fn add_module(&mut self, module: impl Into<String>, version: Version) -> Result<(), Error> {
        let module = module.into();
        check_name(&module, "dependency module")?;
        self.modules.insert(module, version);
        Ok(())
    }

    pub fn allow_permission(&mut self, name: impl Into<String>) -> Result<(), Error> {
        let name = name.into();
        check_name(&name, "permission")?;
        self.permissions.insert(name);
        Ok(())
    }

    pub fn install(
        &mut self,
        trust: &dyn TrustPort,
        command_id: &str,
        manifest: Manifest,
    ) -> Result<Receipt, Error> {
        check_command_id(command_id)?;
        if let Some((original, receipt)) = self.commands.get(command_id) {
            if original == &manifest {
                let signer = trust.verify(&manifest).map_err(Error::Trust)?;
                let receipt = receipt.clone();
                let seal = seal_for(&manifest, signer);
                if let Some(record) = self.products.get_mut(&manifest.product_id) {
                    if record.staged == manifest {
                        record.staged_seal = Some(seal.clone());
                    }
                    if record.active.as_ref() == Some(&manifest) {
                        record.active_seal = Some(seal.clone());
                    }
                    if record.last_active.as_ref() == Some(&manifest) {
                        record.last_active_seal = Some(seal);
                    }
                }
                return Ok(receipt);
            }
            return Err(Error::CommandConflict(command_id.to_string()));
        }
        manifest.validate()?;
        self.check_identity(&manifest)?;
        let signer = self.check(trust, &manifest)?;
        self.gate_install(&manifest)?;
        let seal = seal_for(&manifest, signer);
        let receipt = Receipt {
            command_id: command_id.to_string(),
            product_id: manifest.product_id.clone(),
            version: manifest.version,
            digest: manifest.digest.clone(),
        };
        self.commands
            .insert(command_id.to_string(), (manifest.clone(), receipt.clone()));
        match self.products.get_mut(&manifest.product_id) {
            Some(record) => {
                record.staged = manifest;
                record.staged_seal = Some(seal);
            }
            None => {
                self.products.insert(
                    manifest.product_id.clone(),
                    Record {
                        staged: manifest,
                        active: None,
                        history: Vec::new(),
                        staged_seal: Some(seal),
                        active_seal: None,
                        last_active: None,
                        last_active_seal: None,
                        history_seals: Vec::new(),
                    },
                );
            }
        }
        Ok(receipt)
    }

    pub fn enable(
        &mut self,
        trust: &dyn TrustPort,
        product_id: &ProductId,
    ) -> Result<Manifest, Error> {
        let staged = self
            .products
            .get(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?
            .staged
            .clone();
        let signer = self.check(trust, &staged)?;
        let seal = seal_for(&staged, signer);
        self.gate_enable(product_id, &staged)?;
        let predecessor = match self.products.get(product_id) {
            Some(record) if record.active.is_none() => record
                .last_active
                .clone()
                .filter(|manifest| manifest != &staged)
                .map(|manifest| (manifest, record.last_active_seal.clone())),
            _ => None,
        };
        let record = self
            .products
            .get_mut(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        if record.active.as_ref() == Some(&staged) {
            record.staged_seal = Some(seal.clone());
            record.active_seal = Some(seal);
            record.last_active = None;
            record.last_active_seal = None;
            return Ok(staged);
        }
        normalize_history_seals(record);
        record.staged_seal = Some(seal.clone());
        let active_seal = record.active_seal.take();
        if let Some(previous) = record.active.take() {
            record.history.push(previous);
            record.history_seals.push(active_seal);
        } else if let Some((previous, previous_seal)) = predecessor {
            record.history.push(previous);
            record.history_seals.push(previous_seal);
        }
        record.last_active = None;
        record.last_active_seal = None;
        record.active = Some(staged.clone());
        record.active_seal = Some(seal);
        Ok(staged)
    }

    pub fn disable(&mut self, product_id: &ProductId) -> Result<(), Error> {
        let record = self
            .products
            .get_mut(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        if record.active.is_some() {
            record.last_active = record.active.take();
            record.last_active_seal = record.active_seal.take();
        }
        Ok(())
    }

    pub fn revalidate(
        &mut self,
        trust: &dyn TrustPort,
        product_id: &ProductId,
    ) -> Result<Manifest, Error> {
        let active = self
            .products
            .get(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?
            .active
            .clone()
            .ok_or_else(|| Error::NotEnabled(product_id.clone()))?;
        let signer = match self.check(trust, &active) {
            Ok(signer) => signer,
            Err(error) => {
                if let Some(record) = self.products.get_mut(product_id) {
                    if record.active.is_some() {
                        record.last_active = record.active.take();
                        record.last_active_seal = record.active_seal.take();
                    }
                }
                return Err(error);
            }
        };
        let seal = seal_for(&active, signer);
        let record = self
            .products
            .get_mut(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        record.active_seal = Some(seal.clone());
        if record.staged == active {
            record.staged_seal = Some(seal);
        }
        Ok(active)
    }

    pub fn revalidate_all(&mut self, trust: &dyn TrustPort) -> Vec<ProductId> {
        let mut failed = Vec::new();
        for product_id in self.products.keys().cloned().collect::<Vec<_>>() {
            if self
                .products
                .get(&product_id)
                .is_some_and(|record| record.active.is_some())
                && self.revalidate(trust, &product_id).is_err()
            {
                failed.push(product_id);
            }
        }
        failed
    }

    pub fn launch(
        &mut self,
        trust: &dyn TrustPort,
        product_id: &ProductId,
        surface: Surface,
        granted: &BTreeSet<String>,
        company: Option<&str>,
    ) -> Result<OpenGrant, Error> {
        self.revalidate(trust, product_id)?;
        self.open(product_id, surface, granted, company)
    }

    pub fn rollback(
        &mut self,
        trust: &dyn TrustPort,
        product_id: &ProductId,
    ) -> Result<Manifest, Error> {
        let previous = self
            .products
            .get(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?
            .history
            .last()
            .ok_or_else(|| Error::NothingToRollBack(product_id.clone()))?
            .clone();
        let signer = self.check(trust, &previous)?;
        let seal = seal_for(&previous, signer);
        self.gate_rollback(product_id, &previous)?;
        let record = self
            .products
            .get_mut(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        normalize_history_seals(record);
        let enabled = record.active.is_some();
        record.history.pop();
        record.history_seals.pop();
        record.staged = previous.clone();
        record.staged_seal = Some(seal.clone());
        if enabled {
            record.active = Some(previous.clone());
            record.active_seal = Some(seal);
            record.last_active = None;
            record.last_active_seal = None;
        } else {
            record.active_seal = None;
            record.last_active = Some(previous.clone());
            record.last_active_seal = Some(seal);
        }
        Ok(previous)
    }

    pub fn uninstall(
        &mut self,
        product_id: &ProductId,
        keep_data: bool,
    ) -> Result<UninstallReceipt, Error> {
        let record = self
            .products
            .remove(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        self.commands
            .retain(|_, (_, receipt)| receipt.product_id != *product_id);
        Ok(UninstallReceipt {
            product_id: product_id.clone(),
            version: record.active.as_ref().unwrap_or(&record.staged).version,
            keep_data,
        })
    }

    pub fn open(
        &self,
        product_id: &ProductId,
        surface: Surface,
        granted: &BTreeSet<String>,
        company: Option<&str>,
    ) -> Result<OpenGrant, Error> {
        let active = self.active(product_id)?;
        if !self.is_sealed(product_id, active) {
            return Err(Error::Trust(TrustError::UnknownSigner(
                active.publisher.clone(),
            )));
        }
        self.check_core(active)?;
        if !active.surfaces.contains(&surface) {
            return Err(Error::AccessDenied {
                product: product_id.clone(),
                reason: "surface_not_declared",
            });
        }
        self.check_open_access(product_id, active, granted, company)?;
        Ok(OpenGrant {
            product_id: product_id.clone(),
            version: active.version,
            route: active.entrypoint.clone(),
            surface,
        })
    }

    pub fn visible(
        &self,
        product_id: &ProductId,
        granted: &BTreeSet<String>,
        company: Option<&str>,
    ) -> bool {
        match self.active(product_id) {
            Ok(active) => {
                self.is_sealed(product_id, active)
                    && self.check_core(active).is_ok()
                    && self
                        .check_open_access(product_id, active, granted, company)
                        .is_ok()
            }
            Err(_) => false,
        }
    }

    pub fn active_version(&self, product_id: &ProductId) -> Option<Version> {
        let active = self.products.get(product_id)?.active.as_ref()?;
        self.is_sealed(product_id, active).then_some(active.version)
    }

    pub fn staged_version(&self, product_id: &ProductId) -> Option<Version> {
        self.products
            .get(product_id)
            .map(|record| record.staged.version)
    }

    fn is_sealed(&self, product_id: &ProductId, active: &Manifest) -> bool {
        self.products
            .get(product_id)
            .and_then(|record| record.active_seal.as_ref())
            .is_some_and(|seal| seal_matches(seal, active))
    }

    fn active(&self, product_id: &ProductId) -> Result<&Manifest, Error> {
        let record = self
            .products
            .get(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        record
            .active
            .as_ref()
            .ok_or_else(|| Error::NotEnabled(product_id.clone()))
    }

    fn check_open_access(
        &self,
        product_id: &ProductId,
        active: &Manifest,
        granted: &BTreeSet<String>,
        company: Option<&str>,
    ) -> Result<(), Error> {
        if !active.companies.is_empty()
            && !company.is_some_and(|company| active.companies.iter().any(|c| c == company))
        {
            return Err(Error::AccessDenied {
                product: product_id.clone(),
                reason: "company_not_allowed",
            });
        }
        for permission in &active.permissions {
            if !granted.contains(permission) {
                return Err(Error::AccessDenied {
                    product: product_id.clone(),
                    reason: "missing_permission",
                });
            }
        }
        Ok(())
    }

    fn gate_install(&self, manifest: &Manifest) -> Result<(), Error> {
        let decision = match self.products.get(&manifest.product_id) {
            Some(record) => match &record.active {
                Some(active) => manifest.decide_change(active, self.host_api_major, false),
                None => manifest.decide_change(&record.staged, self.host_api_major, false),
            },
            None => manifest.decide_install(self.host_api_major),
        };
        gate(decision)
    }

    fn gate_enable(&self, product_id: &ProductId, staged: &Manifest) -> Result<(), Error> {
        let record = self
            .products
            .get(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        let decision = match &record.active {
            Some(active) => staged.decide_change(active, self.host_api_major, false),
            None => match &record.last_active {
                Some(previous) => staged.decide_change(previous, self.host_api_major, false),
                None => match record.history.last() {
                    Some(previous) => staged.decide_change(previous, self.host_api_major, false),
                    None => staged.decide_install(self.host_api_major),
                },
            },
        };
        gate(decision)
    }

    fn gate_rollback(&self, product_id: &ProductId, previous: &Manifest) -> Result<(), Error> {
        let record = self
            .products
            .get(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        let decision = match &record.active {
            Some(active) => previous.decide_change(active, self.host_api_major, true),
            None => {
                let predecessor = record.last_active.as_ref().unwrap_or(&record.staged);
                previous.decide_change(predecessor, self.host_api_major, true)
            }
        };
        gate(decision)
    }

    fn check_identity(&self, manifest: &Manifest) -> Result<(), Error> {
        let Some(record) = self.products.get(&manifest.product_id) else {
            return Ok(());
        };
        let mut known: Vec<&Manifest> = record.history.iter().collect();
        if let Some(active) = &record.active {
            known.push(active);
        }
        if let Some(last_active) = &record.last_active {
            known.push(last_active);
        }
        known.push(&record.staged);
        for existing in known {
            if existing.version == manifest.version {
                if existing == manifest {
                    return Err(Error::DuplicateInstall {
                        product: manifest.product_id.clone(),
                        version: manifest.version,
                    });
                }
                return Err(Error::IdentityConflict {
                    product: manifest.product_id.clone(),
                    version: manifest.version,
                });
            }
        }
        Ok(())
    }

    fn check_core(&self, manifest: &Manifest) -> Result<(), Error> {
        if !supported(self.host_api_major, manifest.provides_api_major) {
            return Err(Error::UnsupportedApiMajor {
                field: "provides_api_major",
                major: manifest.provides_api_major,
            });
        }
        if !supported(self.host_api_major, manifest.requires_api_major_min) {
            return Err(Error::UnsupportedApiMajor {
                field: "requires_api_major_min",
                major: manifest.requires_api_major_min,
            });
        }
        for permission in &manifest.permissions {
            if !self.permissions.contains(permission) {
                return Err(Error::UnknownPermission(permission.clone()));
            }
        }
        for dependency in &manifest.depends_on {
            let found = self.modules.get(&dependency.module).copied();
            if !found.is_some_and(|version| version >= dependency.min_version) {
                return Err(Error::MissingDependency {
                    module: dependency.module.clone(),
                    required: dependency.min_version,
                    found,
                });
            }
        }
        Ok(())
    }

    fn check(&self, trust: &dyn TrustPort, manifest: &Manifest) -> Result<String, Error> {
        self.check_core(manifest)?;
        trust.verify(manifest).map_err(Error::Trust)
    }
}

fn gate(decision: ChangeDecision) -> Result<(), Error> {
    match decision {
        ChangeDecision::Denied(rejection) => Err(change_error(rejection)),
        _ => Ok(()),
    }
}

fn change_error(rejection: ChangeRejection) -> Error {
    match rejection {
        ChangeRejection::UnsupportedProvidesApiMajor { major, .. } => Error::UnsupportedApiMajor {
            field: "provides_api_major",
            major,
        },
        ChangeRejection::UnsupportedRequiresApiMajor { major, .. } => Error::UnsupportedApiMajor {
            field: "requires_api_major_min",
            major,
        },
        other => Error::ChangeDenied(other),
    }
}

fn seal_for(manifest: &Manifest, signer: String) -> Seal {
    Seal {
        version: manifest.version,
        digest: manifest.digest.clone(),
        signer,
        default_workflow: manifest.default_workflow.clone(),
    }
}

fn seal_matches(seal: &Seal, manifest: &Manifest) -> bool {
    !seal.signer.is_empty()
        && seal.version == manifest.version
        && seal.digest == manifest.digest
        && seal.default_workflow == manifest.default_workflow
}

fn check_seal(seal: &Seal, manifest: &Manifest) -> Result<(), Error> {
    if !seal_matches(seal, manifest) {
        return Err(Error::InvalidManifest(format!(
            "snapshot trust seal does not match product {} version {}",
            manifest.product_id, manifest.version
        )));
    }
    Ok(())
}

fn normalize_history_seals(record: &mut Record) {
    while record.history_seals.len() < record.history.len() {
        record.history_seals.push(None);
    }
}

fn check_product(product: &ProductId, manifest: &Manifest) -> Result<(), Error> {
    if manifest.product_id != *product {
        return Err(Error::InvalidManifest(format!(
            "snapshot product {product} does not match manifest {}",
            manifest.product_id
        )));
    }
    Ok(())
}

fn check_command_id(command_id: &str) -> Result<(), Error> {
    let valid = !command_id.is_empty()
        && command_id.chars().count() <= 200
        && !command_id
            .chars()
            .any(|c| c.is_control() || c.is_whitespace());
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidManifest(format!(
            "invalid command id: {command_id}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Migration;

    struct AnyTrust;

    impl TrustPort for AnyTrust {
        fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
            match manifest.signature.as_deref() {
                Some(signature) if signature.starts_with("sig:") => Ok(signature[4..].to_string()),
                _ => Err(TrustError::Unsigned),
            }
        }
    }

    fn manifest(version: Version, provides: u32, reversible: bool, fill: char) -> Manifest {
        Manifest {
            schema: 1,
            product_id: ProductId::new("external.example.kitchen").unwrap(),
            owner: "kitchen-team".to_string(),
            publisher: "Example Kitchen Ltd".to_string(),
            version,
            digest: fill.to_string().repeat(64),
            signature: Some("sig:test".to_string()),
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

    fn product() -> ProductId {
        ProductId::new("external.example.kitchen").unwrap()
    }

    fn enabled(registry: &mut Registry, command_id: &str, manifest: Manifest) {
        let id = manifest.product_id.clone();
        registry.install(&AnyTrust, command_id, manifest).unwrap();
        registry.enable(&AnyTrust, &id).unwrap();
    }

    #[test]
    fn downgrade_install_is_denied_and_preserves_state() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 5, 0), 3, true, 'a'),
        );
        assert_eq!(
            registry.install(
                &AnyTrust,
                "install-2",
                manifest(Version::new(1, 4, 0), 3, true, 'b'),
            ),
            Err(Error::ChangeDenied(
                ChangeRejection::DowngradeNotConfirmed {
                    installed: Version::new(1, 5, 0),
                    candidate: Version::new(1, 4, 0),
                }
            ))
        );
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 5, 0))
        );
        assert_eq!(
            registry.staged_version(&product()),
            Some(Version::new(1, 5, 0))
        );
    }

    #[test]
    fn downgrade_staging_without_active_is_denied() {
        let mut registry = Registry::new(3);
        registry
            .install(
                &AnyTrust,
                "install-1",
                manifest(Version::new(1, 5, 0), 3, true, 'a'),
            )
            .unwrap();
        assert_eq!(
            registry.install(
                &AnyTrust,
                "install-2",
                manifest(Version::new(1, 4, 0), 3, true, 'b'),
            ),
            Err(Error::ChangeDenied(
                ChangeRejection::DowngradeNotConfirmed {
                    installed: Version::new(1, 5, 0),
                    candidate: Version::new(1, 4, 0),
                }
            ))
        );
        assert_eq!(
            registry.staged_version(&product()),
            Some(Version::new(1, 5, 0))
        );
    }

    #[test]
    fn incompatible_upgrade_install_is_denied_and_preserves_state() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 3, true, 'a'),
        );
        assert_eq!(
            registry.install(
                &AnyTrust,
                "install-2",
                manifest(Version::new(1, 5, 0), 2, true, 'b'),
            ),
            Err(Error::ChangeDenied(
                ChangeRejection::IncompatibleApiMajors {
                    host_api_major: 3,
                    consumer: 3,
                    provider: 2,
                }
            ))
        );
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(
            registry.staged_version(&product()),
            Some(Version::new(1, 4, 0))
        );
    }

    #[test]
    fn enable_gate_denies_staged_release_that_no_longer_fits_active() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 5, 0), 3, true, 'a'),
        );
        registry.products.get_mut(&product()).unwrap().staged =
            manifest(Version::new(1, 6, 0), 2, true, 'b');
        assert_eq!(
            registry.enable(&AnyTrust, &product()),
            Err(Error::ChangeDenied(
                ChangeRejection::IncompatibleApiMajors {
                    host_api_major: 3,
                    consumer: 3,
                    provider: 2,
                }
            ))
        );
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 5, 0))
        );
        assert_eq!(
            registry.staged_version(&product()),
            Some(Version::new(1, 6, 0))
        );
    }

    #[test]
    fn upgrade_and_confirmed_rollback_still_work() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 3, true, 'a'),
        );
        enabled(
            &mut registry,
            "install-2",
            manifest(Version::new(1, 5, 0), 3, true, 'b'),
        );
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 5, 0))
        );
        let rolled_back = registry.rollback(&AnyTrust, &product()).unwrap();
        assert_eq!(rolled_back.version, Version::new(1, 4, 0));
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
    }

    #[test]
    fn irreversible_rollback_is_denied_and_keeps_history() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 3, true, 'a'),
        );
        enabled(
            &mut registry,
            "install-2",
            manifest(Version::new(1, 5, 0), 3, false, 'b'),
        );
        assert_eq!(
            registry.rollback(&AnyTrust, &product()),
            Err(Error::ChangeDenied(
                ChangeRejection::IrreversibleDowngrade {
                    installed: Version::new(1, 5, 0),
                    candidate: Version::new(1, 4, 0),
                }
            ))
        );
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 5, 0))
        );
        assert_eq!(
            registry.rollback(&AnyTrust, &product()),
            Err(Error::ChangeDenied(
                ChangeRejection::IrreversibleDowngrade {
                    installed: Version::new(1, 5, 0),
                    candidate: Version::new(1, 4, 0),
                }
            ))
        );
    }

    #[test]
    fn open_denies_when_core_major_leaves_provides_behind() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 2, true, 'a'),
        );
        assert!(
            registry
                .open(&product(), Surface::Standalone, &BTreeSet::new(), None)
                .is_ok()
        );
        registry.host_api_major = 4;
        assert_eq!(
            registry.open(&product(), Surface::Standalone, &BTreeSet::new(), None),
            Err(Error::UnsupportedApiMajor {
                field: "provides_api_major",
                major: 2,
            })
        );
        assert!(!registry.visible(&product(), &BTreeSet::new(), None));
    }

    #[test]
    fn open_denies_when_core_major_leaves_requires_behind() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 3, true, 'a'),
        );
        registry.host_api_major = 4;
        assert_eq!(
            registry.open(&product(), Surface::Standalone, &BTreeSet::new(), None),
            Err(Error::UnsupportedApiMajor {
                field: "requires_api_major_min",
                major: 2,
            })
        );
        assert!(!registry.visible(&product(), &BTreeSet::new(), None));
    }

    #[test]
    fn open_still_grants_previous_major_after_core_bump() {
        let mut registry = Registry::new(3);
        let mut current = manifest(Version::new(1, 4, 0), 3, true, 'a');
        current.requires_api_major_min = 3;
        enabled(&mut registry, "install-1", current);
        registry.host_api_major = 4;
        assert!(
            registry
                .open(&product(), Surface::Standalone, &BTreeSet::new(), None)
                .is_ok()
        );
        assert!(registry.visible(&product(), &BTreeSet::new(), None));
    }

    #[test]
    fn open_denies_when_core_module_falls_below_requirement() {
        let mut registry = Registry::new(3);
        registry
            .add_module("external.example.kitchen.core", Version::new(2, 0, 0))
            .unwrap();
        let mut with_dep = manifest(Version::new(1, 4, 0), 3, true, 'a');
        with_dep.depends_on = vec![crate::manifest::Dependency {
            module: "external.example.kitchen.core".to_string(),
            min_version: Version::new(2, 0, 0),
        }];
        enabled(&mut registry, "install-1", with_dep);
        assert!(
            registry
                .open(&product(), Surface::Standalone, &BTreeSet::new(), None)
                .is_ok()
        );
        registry
            .add_module("external.example.kitchen.core", Version::new(1, 0, 0))
            .unwrap();
        assert_eq!(
            registry.open(&product(), Surface::Standalone, &BTreeSet::new(), None),
            Err(Error::MissingDependency {
                module: "external.example.kitchen.core".to_string(),
                required: Version::new(2, 0, 0),
                found: Some(Version::new(1, 0, 0)),
            })
        );
        assert!(!registry.visible(&product(), &BTreeSet::new(), None));
    }

    #[test]
    fn open_denies_when_core_permission_is_no_longer_known() {
        let mut registry = Registry::new(3);
        registry.allow_permission("kitchen.write").unwrap();
        let mut guarded = manifest(Version::new(1, 4, 0), 3, true, 'a');
        guarded.permissions = vec!["kitchen.write".to_string()];
        enabled(&mut registry, "install-1", guarded);
        let granted: BTreeSet<String> = ["kitchen.write".to_string()].into_iter().collect();
        assert!(
            registry
                .open(&product(), Surface::Standalone, &granted, None)
                .is_ok()
        );
        registry.permissions.remove("kitchen.write");
        assert_eq!(
            registry.open(&product(), Surface::Standalone, &granted, None),
            Err(Error::UnknownPermission("kitchen.write".to_string()))
        );
        assert!(!registry.visible(&product(), &granted, None));
    }

    #[test]
    fn rollback_restores_predecessor_after_disable_and_staged_upgrade() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 3, true, 'a'),
        );
        registry.disable(&product()).unwrap();
        enabled(
            &mut registry,
            "install-2",
            manifest(Version::new(1, 5, 0), 3, true, 'b'),
        );
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 5, 0))
        );
        let rolled_back = registry.rollback(&AnyTrust, &product()).unwrap();
        assert_eq!(rolled_back.version, Version::new(1, 4, 0));
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
    }

    #[test]
    fn staged_activation_after_disable_denies_incompatible_predecessor() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 3, true, 'a'),
        );
        registry.disable(&product()).unwrap();
        registry.products.get_mut(&product()).unwrap().staged =
            manifest(Version::new(1, 5, 0), 2, true, 'b');
        assert_eq!(
            registry.enable(&AnyTrust, &product()),
            Err(Error::ChangeDenied(
                ChangeRejection::IncompatibleApiMajors {
                    host_api_major: 3,
                    consumer: 3,
                    provider: 2,
                }
            ))
        );
        assert_eq!(registry.active_version(&product()), None);
        registry.products.get_mut(&product()).unwrap().staged =
            manifest(Version::new(1, 6, 0), 3, true, 'c');
        registry.enable(&AnyTrust, &product()).unwrap();
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 6, 0))
        );
        let rolled_back = registry.rollback(&AnyTrust, &product()).unwrap();
        assert_eq!(rolled_back.version, Version::new(1, 4, 0));
    }

    #[test]
    fn rollback_while_disabled_denies_downgrade_across_api_major() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 2, true, 'a'),
        );
        enabled(
            &mut registry,
            "install-2",
            manifest(Version::new(1, 5, 0), 3, true, 'b'),
        );
        registry.disable(&product()).unwrap();
        assert_eq!(
            registry.rollback(&AnyTrust, &product()),
            Err(Error::ChangeDenied(
                ChangeRejection::DowngradeAcrossApiMajor {
                    installed: 3,
                    candidate: 2,
                }
            ))
        );
        assert_eq!(
            registry.staged_version(&product()),
            Some(Version::new(1, 5, 0))
        );
        registry.enable(&AnyTrust, &product()).unwrap();
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 5, 0))
        );
        assert_eq!(
            registry.rollback(&AnyTrust, &product()),
            Err(Error::ChangeDenied(
                ChangeRejection::DowngradeAcrossApiMajor {
                    installed: 3,
                    candidate: 2,
                }
            ))
        );
    }

    #[test]
    fn reactivation_after_disable_keeps_existing_rollback_chain() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 3, true, 'a'),
        );
        enabled(
            &mut registry,
            "install-2",
            manifest(Version::new(1, 5, 0), 3, true, 'b'),
        );
        registry.disable(&product()).unwrap();
        registry.enable(&AnyTrust, &product()).unwrap();
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 5, 0))
        );
        let rolled_back = registry.rollback(&AnyTrust, &product()).unwrap();
        assert_eq!(rolled_back.version, Version::new(1, 4, 0));
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(
            registry.rollback(&AnyTrust, &product()),
            Err(Error::NothingToRollBack(product()))
        );
    }

    #[test]
    fn rollback_while_disabled_steps_back_and_reactivates_previous_release() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 4, 0), 3, true, 'a'),
        );
        enabled(
            &mut registry,
            "install-2",
            manifest(Version::new(1, 5, 0), 3, true, 'b'),
        );
        registry.disable(&product()).unwrap();
        let stepped = registry.rollback(&AnyTrust, &product()).unwrap();
        assert_eq!(stepped.version, Version::new(1, 4, 0));
        assert_eq!(registry.active_version(&product()), None);
        assert_eq!(
            registry.staged_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        registry.enable(&AnyTrust, &product()).unwrap();
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        assert_eq!(
            registry.rollback(&AnyTrust, &product()),
            Err(Error::NothingToRollBack(product()))
        );
    }

    #[test]
    fn activation_after_disabled_rollback_denies_downgrade_below_stepped_back_release() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 3, 0), 3, true, 'a'),
        );
        enabled(
            &mut registry,
            "install-2",
            manifest(Version::new(1, 4, 0), 3, true, 'b'),
        );
        enabled(
            &mut registry,
            "install-3",
            manifest(Version::new(1, 5, 0), 3, true, 'c'),
        );
        registry.disable(&product()).unwrap();
        let stepped = registry.rollback(&AnyTrust, &product()).unwrap();
        assert_eq!(stepped.version, Version::new(1, 4, 0));
        registry.products.get_mut(&product()).unwrap().staged =
            manifest(Version::new(1, 3, 5), 3, true, 'd');
        assert_eq!(
            registry.enable(&AnyTrust, &product()),
            Err(Error::ChangeDenied(
                ChangeRejection::DowngradeNotConfirmed {
                    installed: Version::new(1, 4, 0),
                    candidate: Version::new(1, 3, 5),
                }
            ))
        );
        assert_eq!(registry.active_version(&product()), None);
    }

    #[test]
    fn staged_upgrade_after_disabled_rollback_keeps_rollback_chain() {
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 3, 0), 3, true, 'a'),
        );
        enabled(
            &mut registry,
            "install-2",
            manifest(Version::new(1, 4, 0), 3, true, 'b'),
        );
        enabled(
            &mut registry,
            "install-3",
            manifest(Version::new(1, 5, 0), 3, true, 'c'),
        );
        registry.disable(&product()).unwrap();
        registry.rollback(&AnyTrust, &product()).unwrap();
        enabled(
            &mut registry,
            "install-4",
            manifest(Version::new(1, 4, 5), 3, true, 'd'),
        );
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 5))
        );
        let first = registry.rollback(&AnyTrust, &product()).unwrap();
        assert_eq!(first.version, Version::new(1, 4, 0));
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        let second = registry.rollback(&AnyTrust, &product()).unwrap();
        assert_eq!(second.version, Version::new(1, 3, 0));
    }

    #[test]
    fn activation_after_revalidate_failure_denies_downgrade_below_failed_release() {
        struct Revoke15;
        impl TrustPort for Revoke15 {
            fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
                if manifest.version == Version::new(1, 5, 0) {
                    return Err(TrustError::Revoked);
                }
                AnyTrust.verify(manifest)
            }
        }
        let mut registry = Registry::new(3);
        enabled(
            &mut registry,
            "install-1",
            manifest(Version::new(1, 3, 0), 3, true, 'a'),
        );
        enabled(
            &mut registry,
            "install-2",
            manifest(Version::new(1, 4, 0), 3, true, 'b'),
        );
        enabled(
            &mut registry,
            "install-3",
            manifest(Version::new(1, 5, 0), 3, true, 'c'),
        );
        assert_eq!(
            registry.revalidate(&Revoke15, &product()),
            Err(Error::Trust(TrustError::Revoked))
        );
        assert_eq!(registry.active_version(&product()), None);
        registry.products.get_mut(&product()).unwrap().staged =
            manifest(Version::new(1, 4, 5), 3, true, 'd');
        assert_eq!(
            registry.enable(&AnyTrust, &product()),
            Err(Error::ChangeDenied(
                ChangeRejection::DowngradeNotConfirmed {
                    installed: Version::new(1, 5, 0),
                    candidate: Version::new(1, 4, 5),
                }
            ))
        );
        assert_eq!(registry.active_version(&product()), None);
        registry.products.get_mut(&product()).unwrap().staged =
            manifest(Version::new(1, 5, 0), 3, true, 'c');
        assert_eq!(
            registry.enable(&Revoke15, &product()),
            Err(Error::Trust(TrustError::Revoked))
        );
    }

    #[test]
    fn stored_workflow_ref_change_is_unsealed_until_revalidated() {
        let mut registry = Registry::new(3);
        let mut with_ref = manifest(Version::new(1, 4, 0), 3, true, 'a');
        with_ref.default_workflow = Some(WorkflowRef::new("kitchen-flow", 2).unwrap());
        enabled(&mut registry, "install-1", with_ref);
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        let record = registry.products.get_mut(&product()).unwrap();
        record
            .active
            .as_mut()
            .unwrap()
            .default_workflow
            .as_mut()
            .unwrap()
            .version = 3;
        assert_eq!(registry.active_version(&product()), None);
        assert!(!registry.visible(&product(), &BTreeSet::new(), None));
        assert!(
            registry
                .open(&product(), Surface::Standalone, &BTreeSet::new(), None)
                .is_err()
        );
        registry.revalidate(&AnyTrust, &product()).unwrap();
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
        let record = registry.products.get_mut(&product()).unwrap();
        record.active.as_mut().unwrap().default_workflow = None;
        assert_eq!(registry.active_version(&product()), None);
        registry.revalidate(&AnyTrust, &product()).unwrap();
        assert_eq!(
            registry.active_version(&product()),
            Some(Version::new(1, 4, 0))
        );
    }
}
