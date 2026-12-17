use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::manifest::{Manifest, ProductId, Surface, Version, check_name};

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

#[derive(Deserialize, Serialize)]
struct Record {
    staged: Manifest,
    active: Option<Manifest>,
    history: Vec<Manifest>,
}

#[derive(Deserialize, Serialize)]
pub struct Registry {
    host_api_major: u32,
    modules: BTreeMap<String, Version>,
    permissions: BTreeSet<String>,
    products: BTreeMap<ProductId, Record>,
    commands: BTreeMap<String, (Manifest, Receipt)>,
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
        }
    }

    pub fn host_api_major(&self) -> u32 {
        self.host_api_major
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
            if let Some(active) = &record.active {
                active.validate()?;
                check_product(product, active)?;
            }
            for previous in &record.history {
                previous.validate()?;
                check_product(product, previous)?;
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
                trust.verify(&manifest).map_err(Error::Trust)?;
                return Ok(receipt.clone());
            }
            return Err(Error::CommandConflict(command_id.to_string()));
        }
        manifest.validate()?;
        self.check_identity(&manifest)?;
        self.check(trust, &manifest)?;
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
            }
            None => {
                self.products.insert(
                    manifest.product_id.clone(),
                    Record {
                        staged: manifest,
                        active: None,
                        history: Vec::new(),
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
        self.check(trust, &staged)?;
        let record = self
            .products
            .get_mut(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        if record.active.as_ref() == Some(&staged) {
            return Ok(staged);
        }
        if let Some(previous) = record.active.take() {
            record.history.push(previous);
        }
        record.active = Some(staged.clone());
        Ok(staged)
    }

    pub fn disable(&mut self, product_id: &ProductId) -> Result<(), Error> {
        let record = self
            .products
            .get_mut(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        record.active = None;
        Ok(())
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
        self.check(trust, &previous)?;
        let record = self
            .products
            .get_mut(product_id)
            .ok_or_else(|| Error::NotFound(product_id.clone()))?;
        record.history.pop();
        record.staged = previous.clone();
        record.active = Some(previous.clone());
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
            version: record.staged.version,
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
            Ok(active) => self
                .check_open_access(product_id, active, granted, company)
                .is_ok(),
            Err(_) => false,
        }
    }

    pub fn active_version(&self, product_id: &ProductId) -> Option<Version> {
        self.products
            .get(product_id)
            .and_then(|record| record.active.as_ref().map(|m| m.version))
    }

    pub fn staged_version(&self, product_id: &ProductId) -> Option<Version> {
        self.products
            .get(product_id)
            .map(|record| record.staged.version)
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

    fn check_identity(&self, manifest: &Manifest) -> Result<(), Error> {
        let Some(record) = self.products.get(&manifest.product_id) else {
            return Ok(());
        };
        let mut known: Vec<&Manifest> = record.history.iter().collect();
        if let Some(active) = &record.active {
            known.push(active);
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

    fn check(&self, trust: &dyn TrustPort, manifest: &Manifest) -> Result<(), Error> {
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
        trust.verify(manifest).map_err(Error::Trust)?;
        Ok(())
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
