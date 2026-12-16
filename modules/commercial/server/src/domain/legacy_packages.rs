//! Rust port of the TypeScript `legacyPackagePreview` coverage computation
//! (domain/legacy-packages.ts). Byte-identical outputs are pinned against
//! the TS oracle in tests; the IAM lease snapshot that feeds it stays in
//! TypeScript for the routes slice.
use crate::domain::{
    collation::package_id_collator,
    packages::{CapabilityPurpose, CommercialCatalogue, CompanyPackageGrant, js_trim},
};
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegacyModuleCompatibility {
    pub label: String,
    pub modules: Vec<String>,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegacyRoutineAccess {
    pub source: String,
    pub active_staff: bool,
    pub retained_templates: i64,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegacyModuleWitness {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub role_id: String,
    pub role_revision: i64,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub modules: Vec<String>,
    pub valid_until: i64,
    pub identity_version: i64,
    pub hr_appointment_version: Option<i64>,
    pub compatibility: Vec<LegacyModuleCompatibility>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine_access: Option<LegacyRoutineAccess>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegacyCompanyModuleAccess {
    pub company_id: String,
    pub beta: bool,
    pub observed_at: i64,
    pub revision: String,
    pub witnesses: Vec<LegacyModuleWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegacyPackageChange {
    pub expected_version: i64,
    pub grant: CompanyPackageGrant,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegacyPackageBlocker {
    pub package_id: String,
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegacyRolePreview {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub role_id: String,
    pub role_revision: i64,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub modules_before: Vec<String>,
    pub modules_after: Vec<String>,
    pub compatibility_labels: Vec<String>,
    pub purchase_coverage_modules: Vec<String>,
    pub compatibility_evidence: Vec<LegacyModuleCompatibility>,
    pub missing_purchased_coverage: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegacyPackagePreview {
    pub company_id: String,
    pub authority_revision: String,
    pub legacy_modules: Vec<String>,
    pub redundant_legacy_labels: Vec<String>,
    pub resolved_legacy_labels: Vec<String>,
    pub beta: bool,
    pub required_packages: Vec<String>,
    pub before: Vec<CompanyPackageGrant>,
    pub after: Vec<CompanyPackageGrant>,
    pub changes: Vec<LegacyPackageChange>,
    pub blockers: Vec<LegacyPackageBlocker>,
    pub roles: Vec<LegacyRolePreview>,
    pub authority_changes: Vec<serde_json::Value>,
    pub rollout_changes: Vec<serde_json::Value>,
    pub pricing_changes: Vec<serde_json::Value>,
    pub acceptance: &'static str,
}

pub struct LegacyPackagePreviewInput {
    pub starts_at: i64,
    pub now: i64,
    pub reason: String,
    pub evidence: String,
}

/// Explicit old-module coverage. Dependencies include foundations, never
/// user/provider authority. Mirror of the TS `legacyModulePackages` table.
fn legacy_module_packages(module_id: &str) -> Option<&'static [&'static str]> {
    Some(match module_id {
        "brand"
        | "commercial"
        | "identity_access"
        | "organization"
        | "platform_administration"
        | "manage_erpx" => &[],
        "customer_360" => &["sales"],
        "customer_authority" => &["sales", "sales-portal"],
        "operations" => &["work", "work-routines"],
        "collaboration" => &["work", "work-social", "work-messages"],
        "agent" => &["work"],
        "pos" => &["pos", "pos-restaurant", "pos-hotel-charge"],
        "pms" => &["pms", "pms-minibar-linen"],
        "finance" => &["finance", "finance-advanced"],
        "people_payroll" => &[
            "people",
            "people-workforce",
            "people-payroll",
            "people-expenses",
            "people-performance",
        ],
        "benefits" => &["people", "people-benefits"],
        "crm" | "sales" => &["sales"],
        "marketing" => &["sales", "sales-marketing"],
        "ecommerce" => &["sales", "sales-ecommerce"],
        "procurement" => &["supply"],
        "inventory" => &["supply", "supply-advanced"],
        "quality" => &["supply", "supply-quality"],
        "assets" => &["assets"],
        "maintenance" => &["assets", "assets-preventive", "assets-parts-costs"],
        "projects" => &["projects", "projects-costs"],
        "talent" => &["recruit"],
        "learning" => &["learn"],
        "support" => &["support", "support-portal"],
        "field_service" => &["service", "service-parts-assets"],
        "legal" => &["legal"],
        "manufacturing" => &["manufacturing"],
        "planning" => &["manufacturing", "manufacturing-mrp"],
        _ => return None,
    })
}

fn redundant_labels(label: &str) -> Option<&'static [&'static str]> {
    Some(match label {
        "iam" => &["identity_access"],
        "people" => &["people_payroll"],
        "commerce" => &["sales", "procurement", "inventory"],
        _ => return None,
    })
}

fn evidence_error(message: &'static str) -> BusinessError {
    BusinessError::invalid(message, message)
}

/// Byte-identical port of TS `legacyPackagePreview`.
pub fn legacy_package_preview(
    catalogue: &CommercialCatalogue,
    facts: &LegacyCompanyModuleAccess,
    existing: &[CompanyPackageGrant],
    input: &LegacyPackagePreviewInput,
) -> Result<LegacyPackagePreview, BusinessError> {
    let safe = |value: i64| (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&value);
    if facts.company_id.is_empty()
        || js_trim(&input.reason).is_empty()
        || js_trim(&input.evidence).is_empty()
    {
        return Err(evidence_error("GRANT_EVIDENCE_REQUIRED"));
    }
    if !safe(input.starts_at)
        || input.starts_at < 0
        || input.starts_at > input.now
        || facts.observed_at > input.now
        || input.now - facts.observed_at > 30_000
    {
        return Err(evidence_error("STALE_LEGACY_PREVIEW"));
    }
    let observed_modules: BTreeSet<String> = facts
        .witnesses
        .iter()
        .flat_map(|witness| witness.modules.iter().cloned())
        .collect();
    let proven: Vec<Vec<LegacyModuleCompatibility>> = facts
        .witnesses
        .iter()
        .map(|witness| {
            witness
                .compatibility
                .iter()
                .filter(|proof| {
                    proof.source == "published-permission-policy/v1"
                        && witness.modules.contains(&proof.label)
                        && redundant_labels(&proof.label).is_some()
                })
                .cloned()
                .collect()
        })
        .collect();
    let mut coverage: BTreeSet<String> = observed_modules.clone();
    for proofs in &proven {
        for proof in proofs {
            if let Some(owners) = redundant_labels(&proof.label) {
                for module_id in &proof.modules {
                    if owners.contains(&module_id.as_str()) {
                        coverage.insert(module_id.clone());
                    }
                }
            }
        }
    }
    let normalized: Vec<Vec<String>> = facts
        .witnesses
        .iter()
        .map(|witness| {
            witness
                .modules
                .iter()
                .filter(|module_id| {
                    !redundant_labels(module_id)
                        .is_some_and(|owners| owners.iter().all(|owner| coverage.contains(*owner)))
                })
                .cloned()
                .collect()
        })
        .collect();
    let mut resolved_set: BTreeSet<String> = BTreeSet::new();
    for (index, witness) in facts.witnesses.iter().enumerate() {
        for module_id in &witness.modules {
            if !normalized[index].contains(module_id) {
                resolved_set.insert(module_id.clone());
            }
        }
    }
    let resolved_legacy_labels: Vec<String> = resolved_set.iter().cloned().collect();
    let redundant_legacy_labels: Vec<String> = resolved_legacy_labels
        .iter()
        .filter(|label| {
            redundant_labels(label)
                .is_some_and(|owners| owners.iter().all(|owner| observed_modules.contains(*owner)))
        })
        .cloned()
        .collect();
    let mut module_set: BTreeSet<String> = normalized
        .iter()
        .flat_map(|modules| modules.iter().cloned())
        .collect();
    for label in &resolved_legacy_labels {
        if let Some(owners) = redundant_labels(label) {
            module_set.extend(owners.iter().map(|owner| (*owner).to_owned()));
        }
    }
    let modules: Vec<String> = module_set.iter().cloned().collect();
    let unknown: Vec<String> = modules
        .iter()
        .filter(|id| legacy_module_packages(id).is_none())
        .cloned()
        .collect();
    if !unknown.is_empty() {
        // TS throws `UNMAPPED_LEGACY_MODULE:<joined>` and the provider maps
        // that prefix to this 409 code/message; the port returns the mapped
        // shape directly (the unknown list stays in the TS oracle tests).
        let _ = unknown;
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "LEGACY_MODULE_REVIEW_REQUIRED",
            "Legacy module labels do not match the registry. Review the Company baseline before migration.",
        ));
    }
    let mut required: BTreeSet<String> = BTreeSet::new();
    if !facts.witnesses.is_empty() {
        required.extend(
            ["work", "work-messages", "work-social"]
                .iter()
                .map(|id| (*id).to_owned()),
        );
    }
    let routine_coverage: Vec<bool> = facts
        .witnesses
        .iter()
        .map(|witness| {
            !facts.beta
                && witness.routine_access.as_ref().is_some_and(|access| {
                    access.source == "operations/original-routines/v1"
                        && (access.active_staff || access.retained_templates > 0)
                })
        })
        .collect();
    if routine_coverage.iter().any(|covered| *covered) {
        required.insert("work-routines".to_owned());
    }
    if facts.beta && !facts.witnesses.is_empty() {
        required.extend(
            ["work-social", "work-messages", "people", "people-expenses"]
                .iter()
                .map(|id| (*id).to_owned()),
        );
    } else {
        for id in &modules {
            if let Some(packages) = legacy_module_packages(id) {
                required.extend(packages.iter().map(|package| (*package).to_owned()));
            }
        }
    }
    let required_snapshot: Vec<String> = required.iter().cloned().collect();
    for id in &required_snapshot {
        if let Some(definition) = catalogue.definition(id, 1) {
            for dependency in &definition.dependencies {
                required.insert(dependency.clone());
            }
        }
    }
    let collator = package_id_collator()?;
    let mut before: Vec<CompanyPackageGrant> = existing
        .iter()
        .filter(|grant| grant.company_id == facts.company_id)
        .cloned()
        .collect();
    before.sort_by(|a, b| collator.compare(&a.package_id, &b.package_id));
    let mut after: BTreeMap<String, CompanyPackageGrant> = before
        .iter()
        .map(|grant| (grant.package_id.clone(), grant.clone()))
        .collect();
    // TS Map preserves insertion (sorted-before) order; BTreeMap key order is
    // only used where the TS code sorts again below.
    let mut changes: Vec<LegacyPackageChange> = Vec::new();
    let mut blockers: Vec<LegacyPackageBlocker> = Vec::new();
    let required_sorted: Vec<String> = required.iter().cloned().collect();
    for id in &required_sorted {
        if let Some(current) = after.get(id).cloned() {
            if catalogue
                .definition(&current.package_id, current.package_version)
                .is_none()
                || current.state != "active"
                || current.starts_at > input.now
                || current.ends_at.is_some_and(|end| end <= input.now)
            {
                blockers.push(LegacyPackageBlocker {
                    package_id: id.clone(),
                    code: "EXISTING_GRANT_REQUIRES_REVIEW".to_owned(),
                });
            }
            continue;
        }
        let dependency_ends: Vec<i64> = catalogue
            .definition(id, 1)
            .map(|definition| {
                definition
                    .dependencies
                    .iter()
                    .filter_map(|dependency| {
                        before
                            .iter()
                            .find(|grant| grant.package_id == *dependency)
                            .and_then(|grant| grant.ends_at)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let grant = CompanyPackageGrant {
            company_id: facts.company_id.clone(),
            package_id: id.clone(),
            package_version: 1,
            state: "active".to_owned(),
            starts_at: input.starts_at,
            ends_at: dependency_ends.iter().min().copied(),
            version: 1,
            reason: input.reason.clone(),
            evidence: input.evidence.clone(),
        };
        changes.push(LegacyPackageChange {
            expected_version: 0,
            grant: grant.clone(),
        });
        after.insert(id.clone(), grant);
    }
    let mut all: Vec<CompanyPackageGrant> = after.into_values().collect();
    all.sort_by(|a, b| collator.compare(&a.package_id, &b.package_id));
    let roles: Vec<LegacyRolePreview> = facts
        .witnesses
        .iter()
        .enumerate()
        .map(|(index, witness)| {
            let compatibility_labels: Vec<String> = witness
                .modules
                .iter()
                .filter(|module_id| !normalized[index].contains(*module_id))
                .cloned()
                .collect();
            let mut coverage_set: BTreeSet<String> = normalized[index].iter().cloned().collect();
            for label in &compatibility_labels {
                if let Some(owners) = redundant_labels(label) {
                    coverage_set.extend(owners.iter().map(|owner| (*owner).to_owned()));
                }
            }
            let purchase_coverage_modules: Vec<String> = coverage_set.iter().cloned().collect();
            let own_packages: Vec<String> = if facts.beta {
                required_sorted.clone()
            } else {
                let mut set: BTreeSet<String> = ["work", "work-messages", "work-social"]
                    .iter()
                    .map(|id| (*id).to_owned())
                    .collect();
                if routine_coverage[index] {
                    set.insert("work-routines".to_owned());
                }
                for module_id in &purchase_coverage_modules {
                    if let Some(packages) = legacy_module_packages(module_id) {
                        set.extend(packages.iter().map(|package| (*package).to_owned()));
                    }
                }
                // TS ownPackages preserves insertion order, but only set
                // membership feeds capabilities below; sorting is invisible.
                set.iter().cloned().collect()
            };
            let mut capabilities: Vec<String> = Vec::new();
            for definition in catalogue.definitions() {
                if own_packages.contains(&definition.id) {
                    for capability in definition
                        .visible_capabilities
                        .iter()
                        .chain(definition.included_capabilities.iter())
                    {
                        if !capabilities.contains(capability) {
                            capabilities.push(capability.clone());
                        }
                    }
                }
            }
            let missing_purchased_coverage: Vec<String> = capabilities
                .iter()
                .filter(|capability| {
                    !catalogue
                        .purchased_capability(
                            &all,
                            &facts.company_id,
                            capability,
                            CapabilityPurpose::NewWork,
                            input.now,
                            &[],
                        )
                        .allowed
                })
                .cloned()
                .collect();
            LegacyRolePreview {
                assignment_id: witness.assignment_id.clone(),
                assignment_version: witness.assignment_version,
                role_id: witness.role_id.clone(),
                role_revision: witness.role_revision,
                scope_kind: witness.scope_kind.clone(),
                scope_node_id: witness.scope_node_id.clone(),
                modules_before: witness.modules.clone(),
                modules_after: witness.modules.clone(),
                compatibility_labels,
                purchase_coverage_modules,
                compatibility_evidence: proven[index].clone(),
                missing_purchased_coverage,
            }
        })
        .collect();
    Ok(LegacyPackagePreview {
        company_id: facts.company_id.clone(),
        authority_revision: facts.revision.clone(),
        legacy_modules: modules,
        redundant_legacy_labels,
        resolved_legacy_labels,
        beta: facts.beta,
        required_packages: required_sorted,
        before,
        after: all,
        changes,
        blockers,
        roles,
        authority_changes: Vec::new(),
        rollout_changes: Vec::new(),
        pricing_changes: Vec::new(),
        acceptance: "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::package_catalogue::current_package_catalogue;

    fn grant_from(v: &serde_json::Value) -> CompanyPackageGrant {
        CompanyPackageGrant {
            company_id: v["companyId"].as_str().unwrap().to_owned(),
            package_id: v["packageId"].as_str().unwrap().to_owned(),
            package_version: v["packageVersion"].as_i64().unwrap(),
            state: v["state"].as_str().unwrap().to_owned(),
            starts_at: v["startsAt"].as_i64().unwrap(),
            ends_at: v["endsAt"].as_i64(),
            version: v["version"].as_i64().unwrap(),
            reason: v["reason"].as_str().unwrap_or("").to_owned(),
            evidence: v["evidence"].as_str().unwrap_or("").to_owned(),
        }
    }

    /// Oracle values generated by executing the real TS
    /// `legacyPackagePreview` over fabricated facts (bun harness,
    /// .scratch/dev/render/g5-legacy-oracle.ts). Preview JSON compared as
    /// serde Values; error cases compare the mapped Rust code/message.
    #[test]
    fn legacy_package_preview_matches_typescript_oracle() {
        let catalogue = current_package_catalogue().expect("catalogue");
        let cases: [(&str, &str, &str, &str, &str); 12] = [
            (
                "standard",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["sales"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": []}]}"##,
                r##"[]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": true, "preview": {"companyId": "company-1", "authorityRevision": "rev-1", "legacyModules": ["sales"], "redundantLegacyLabels": [], "resolvedLegacyLabels": [], "beta": false, "requiredPackages": ["sales", "work", "work-messages", "work-social"], "before": [], "after": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}], "changes": [{"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}], "blockers": [], "roles": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modulesBefore": ["sales"], "modulesAfter": ["sales"], "compatibilityLabels": [], "purchaseCoverageModules": ["sales"], "compatibilityEvidence": [], "missingPurchasedCoverage": []}], "authorityChanges": [], "rolloutChanges": [], "pricingChanges": [], "acceptance": "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required"}}"##,
            ),
            (
                "redundant-iam",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["iam"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": [{"label": "iam", "modules": ["identity_access"], "source": "published-permission-policy/v1"}]}]}"##,
                r##"[]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": true, "preview": {"companyId": "company-1", "authorityRevision": "rev-1", "legacyModules": ["identity_access"], "redundantLegacyLabels": [], "resolvedLegacyLabels": ["iam"], "beta": false, "requiredPackages": ["work", "work-messages", "work-social"], "before": [], "after": [{"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}], "changes": [{"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}], "blockers": [], "roles": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modulesBefore": ["iam"], "modulesAfter": ["iam"], "compatibilityLabels": ["iam"], "purchaseCoverageModules": ["identity_access"], "compatibilityEvidence": [{"label": "iam", "modules": ["identity_access"], "source": "published-permission-policy/v1"}], "missingPurchasedCoverage": []}], "authorityChanges": [], "rolloutChanges": [], "pricingChanges": [], "acceptance": "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required"}}"##,
            ),
            (
                "redundant-commerce-partial",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["commerce"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": [{"label": "commerce", "modules": ["sales"], "source": "published-permission-policy/v1"}]}]}"##,
                r##"[{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": 1735689699999, "version": 1, "reason": "seed", "evidence": "seed-ev"}]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": false, "error": "UNMAPPED_LEGACY_MODULE:commerce"}"##,
            ),
            (
                "unknown-module",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["nope-module"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": []}]}"##,
                r##"[]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": false, "error": "UNMAPPED_LEGACY_MODULE:nope-module"}"##,
            ),
            (
                "beta",
                r##"{"companyId": "company-1", "beta": true, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["sales"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": []}]}"##,
                r##"[]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": true, "preview": {"companyId": "company-1", "authorityRevision": "rev-1", "legacyModules": ["sales"], "redundantLegacyLabels": [], "resolvedLegacyLabels": [], "beta": true, "requiredPackages": ["people", "people-expenses", "work", "work-messages", "work-social"], "before": [], "after": [{"companyId": "company-1", "packageId": "people", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "people-expenses", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}], "changes": [{"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "people", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "people-expenses", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}], "blockers": [], "roles": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modulesBefore": ["sales"], "modulesAfter": ["sales"], "compatibilityLabels": [], "purchaseCoverageModules": ["sales"], "compatibilityEvidence": [], "missingPurchasedCoverage": []}], "authorityChanges": [], "rolloutChanges": [], "pricingChanges": [], "acceptance": "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required"}}"##,
            ),
            (
                "routine",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["sales"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": [], "routineAccess": {"source": "operations/original-routines/v1", "activeStaff": true, "retainedTemplates": 0, "revision": "rr-1"}}]}"##,
                r##"[]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": true, "preview": {"companyId": "company-1", "authorityRevision": "rev-1", "legacyModules": ["sales"], "redundantLegacyLabels": [], "resolvedLegacyLabels": [], "beta": false, "requiredPackages": ["sales", "work", "work-messages", "work-routines", "work-social"], "before": [], "after": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-routines", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}], "changes": [{"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-routines", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}], "blockers": [], "roles": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modulesBefore": ["sales"], "modulesAfter": ["sales"], "compatibilityLabels": [], "purchaseCoverageModules": ["sales"], "compatibilityEvidence": [], "missingPurchasedCoverage": []}], "authorityChanges": [], "rolloutChanges": [], "pricingChanges": [], "acceptance": "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required"}}"##,
            ),
            (
                "existing-current",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["sales"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": []}]}"##,
                r##"[{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": null, "version": 1, "reason": "seed", "evidence": "seed-ev"}]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": true, "preview": {"companyId": "company-1", "authorityRevision": "rev-1", "legacyModules": ["sales"], "redundantLegacyLabels": [], "resolvedLegacyLabels": [], "beta": false, "requiredPackages": ["sales", "work", "work-messages", "work-social"], "before": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": null, "version": 1, "reason": "seed", "evidence": "seed-ev"}], "after": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": null, "version": 1, "reason": "seed", "evidence": "seed-ev"}, {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}], "changes": [{"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}], "blockers": [], "roles": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modulesBefore": ["sales"], "modulesAfter": ["sales"], "compatibilityLabels": [], "purchaseCoverageModules": ["sales"], "compatibilityEvidence": [], "missingPurchasedCoverage": []}], "authorityChanges": [], "rolloutChanges": [], "pricingChanges": [], "acceptance": "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required"}}"##,
            ),
            (
                "existing-expired-blocker",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["sales"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": []}]}"##,
                r##"[{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": 1735689599999, "version": 1, "reason": "seed", "evidence": "seed-ev"}]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": true, "preview": {"companyId": "company-1", "authorityRevision": "rev-1", "legacyModules": ["sales"], "redundantLegacyLabels": [], "resolvedLegacyLabels": [], "beta": false, "requiredPackages": ["sales", "work", "work-messages", "work-social"], "before": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": 1735689599999, "version": 1, "reason": "seed", "evidence": "seed-ev"}], "after": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": 1735689599999, "version": 1, "reason": "seed", "evidence": "seed-ev"}, {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}], "changes": [{"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}], "blockers": [{"packageId": "sales", "code": "EXISTING_GRANT_REQUIRES_REVIEW"}], "roles": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modulesBefore": ["sales"], "modulesAfter": ["sales"], "compatibilityLabels": [], "purchaseCoverageModules": ["sales"], "compatibilityEvidence": [], "missingPurchasedCoverage": ["sales.crm", "sales.customers", "sales.quotes", "sales.orders", "inventory.stock-core", "finance.sales-posting"]}], "authorityChanges": [], "rolloutChanges": [], "pricingChanges": [], "acceptance": "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required"}}"##,
            ),
            (
                "existing-future-blocker",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["sales"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": []}]}"##,
                r##"[{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689605000, "endsAt": null, "version": 1, "reason": "seed", "evidence": "seed-ev"}]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": true, "preview": {"companyId": "company-1", "authorityRevision": "rev-1", "legacyModules": ["sales"], "redundantLegacyLabels": [], "resolvedLegacyLabels": [], "beta": false, "requiredPackages": ["sales", "work", "work-messages", "work-social"], "before": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689605000, "endsAt": null, "version": 1, "reason": "seed", "evidence": "seed-ev"}], "after": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689605000, "endsAt": null, "version": 1, "reason": "seed", "evidence": "seed-ev"}, {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}], "changes": [{"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}], "blockers": [{"packageId": "sales", "code": "EXISTING_GRANT_REQUIRES_REVIEW"}], "roles": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modulesBefore": ["sales"], "modulesAfter": ["sales"], "compatibilityLabels": [], "purchaseCoverageModules": ["sales"], "compatibilityEvidence": [], "missingPurchasedCoverage": ["sales.crm", "sales.customers", "sales.quotes", "sales.orders", "inventory.stock-core", "finance.sales-posting"]}], "authorityChanges": [], "rolloutChanges": [], "pricingChanges": [], "acceptance": "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required"}}"##,
            ),
            (
                "stale-facts",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689569000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["sales"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": []}]}"##,
                r##"[]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": false, "error": "STALE_LEGACY_PREVIEW"}"##,
            ),
            (
                "no-witnesses",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": []}"##,
                r##"[]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": true, "preview": {"companyId": "company-1", "authorityRevision": "rev-1", "legacyModules": [], "redundantLegacyLabels": [], "resolvedLegacyLabels": [], "beta": false, "requiredPackages": [], "before": [], "after": [], "changes": [], "blockers": [], "roles": [], "authorityChanges": [], "rolloutChanges": [], "pricingChanges": [], "acceptance": "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required"}}"##,
            ),
            (
                "dep-ends propagation",
                r##"{"companyId": "company-1", "beta": false, "observedAt": 1735689595000, "revision": "rev-1", "witnesses": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modules": ["customer_authority"], "validUntil": 1735689660000, "identityVersion": 7, "hrAppointmentVersion": null, "compatibility": []}]}"##,
                r##"[{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": 1735689607777, "version": 1, "reason": "seed", "evidence": "seed-ev"}]"##,
                r##"{"startsAt": 1735689600000, "now": 1735689600000, "reason": "migrate coverage", "evidence": "evidence-1"}"##,
                r##"{"ok": true, "preview": {"companyId": "company-1", "authorityRevision": "rev-1", "legacyModules": ["customer_authority"], "redundantLegacyLabels": [], "resolvedLegacyLabels": [], "beta": false, "requiredPackages": ["sales", "sales-portal", "work", "work-messages", "work-social"], "before": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": 1735689607777, "version": 1, "reason": "seed", "evidence": "seed-ev"}], "after": [{"companyId": "company-1", "packageId": "sales", "packageVersion": 1, "state": "active", "startsAt": 1735689590000, "endsAt": 1735689607777, "version": 1, "reason": "seed", "evidence": "seed-ev"}, {"companyId": "company-1", "packageId": "sales-portal", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": 1735689607777, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}, {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}], "changes": [{"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "sales-portal", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": 1735689607777, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-messages", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}, {"expectedVersion": 0, "grant": {"companyId": "company-1", "packageId": "work-social", "packageVersion": 1, "state": "active", "startsAt": 1735689600000, "endsAt": null, "version": 1, "reason": "migrate coverage", "evidence": "evidence-1"}}], "blockers": [], "roles": [{"assignmentId": "asg-1", "assignmentVersion": 2, "roleId": "sales-role", "roleRevision": 5, "scopeKind": "holding", "scopeNodeId": null, "modulesBefore": ["customer_authority"], "modulesAfter": ["customer_authority"], "compatibilityLabels": [], "purchaseCoverageModules": ["customer_authority"], "compatibilityEvidence": [], "missingPurchasedCoverage": []}], "authorityChanges": [], "rolloutChanges": [], "pricingChanges": [], "acceptance": "purchase-gate-coverage-only; owner workflow/shadow acceptance remains required"}}"##,
            ),
        ];
        for (name, facts_json, existing_json, input_json, expected) in cases {
            let facts: LegacyCompanyModuleAccess = serde_json::from_str(facts_json).expect("facts");
            let existing_raw: serde_json::Value =
                serde_json::from_str(existing_json).expect("existing");
            let existing: Vec<CompanyPackageGrant> = existing_raw
                .as_array()
                .unwrap()
                .iter()
                .map(grant_from)
                .collect();
            let input_raw: serde_json::Value = serde_json::from_str(input_json).expect("input");
            let input = LegacyPackagePreviewInput {
                starts_at: input_raw["startsAt"].as_i64().unwrap(),
                now: input_raw["now"].as_i64().unwrap(),
                reason: input_raw["reason"].as_str().unwrap().to_owned(),
                evidence: input_raw["evidence"].as_str().unwrap().to_owned(),
            };
            let expected_value: serde_json::Value =
                serde_json::from_str(expected).expect("expected");
            match legacy_package_preview(&catalogue, &facts, &existing, &input) {
                Ok(preview) => {
                    assert_eq!(
                        expected_value["ok"].as_bool(),
                        Some(true),
                        "{name}: expected error, got preview"
                    );
                    assert_eq!(
                        serde_json::to_value(&preview).unwrap(),
                        expected_value["preview"],
                        "{name}"
                    );
                }
                Err(error) => {
                    assert_eq!(
                        expected_value["ok"].as_bool(),
                        Some(false),
                        "{name}: expected preview, got error"
                    );
                    let oracle_error = expected_value["error"].as_str().unwrap_or("");
                    if oracle_error.starts_with("UNMAPPED_LEGACY_MODULE:") {
                        assert_eq!(error.code, "LEGACY_MODULE_REVIEW_REQUIRED", "{name}");
                    } else {
                        assert_eq!(error.code, oracle_error, "{name}");
                        assert_eq!(error.message, oracle_error, "{name}");
                    }
                }
            }
        }
    }
}
