//! Native PMS feature-catalogue domain.
//!
//! Ports retained TS `companyFeatureCatalogue` /
//! `changeCompanyFeatureRollout` (`application/hospitality-rollout.ts` +
//! `domain/hospitality-rollout.ts`): the catalogue projection over the
//! module registry and `company_feature_rollouts` rows, the
//! `resolveFeatureState` decision, the `moduleAvailability` delivery
//! decision, and every rollout-change gate (company workspace,
//! registered module, release-module future gate, release acceptance).
//! Cross-owner facts (setup readiness, release acceptance, isolated
//! engineering, inventory acceptance) arrive as explicit values; this
//! module mints none of them and executes no SQL.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;

pub const PRODUCTION_SCOPE_VERSION: &str = "thai-hotel-v1-crm-analytics";
pub const LEGAL_SCOPE_VERSION: &str = "legal-th-operations-v1";
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// Production pilot modules (`productionScope.modules`) plus `legal`
/// form the release modules (`isReleaseModule`).
const PILOT_MODULE_IDS: &[&str] = &[
    "organization",
    "identity_access",
    "people_payroll",
    "operations",
    "procurement",
    "inventory",
    "finance",
    "pos",
    "pms",
    "crm",
    "marketing",
    "collaboration",
];

pub fn is_release_module(module_id: &str) -> bool {
    PILOT_MODULE_IDS.contains(&module_id) || module_id == "legal"
}

/// One `company_feature_rollouts` row (`pms_rd_rollout_list`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureRolloutRow {
    pub module_id: String,
    pub rollout_state: String,
    pub version: i64,
    pub reason: String,
    pub changed_at: i64,
}

/// One module-registry entry as supplied by the catalogue owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureRegistryEntry {
    pub id: String,
    pub name: String,
    pub section_ids: Vec<String>,
}

/// Cross-owner facts the catalogue projection reads but does not own:
/// setup readiness by module id, release acceptance per scope, the
/// isolated-engineering verdict and inventory-accepted module ids.
/// Composition binds the retained owner reads; absent readiness keys
/// mean `setupChecked=false` exactly as in TS.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeatureCatalogueExternalFacts {
    pub readiness: BTreeMap<String, bool>,
    pub production_accepted: bool,
    pub legal_accepted: bool,
    pub engineering: bool,
    pub inventory_accepted: Vec<String>,
}

/// Retained `changeSchema` bounds (zod): moduleId 1..80, state enum,
/// expectedVersion int >= 0, reason trimmed 3..1000.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureRolloutChangeInput {
    pub module_id: String,
    pub state: String,
    pub expected_version: i64,
    pub reason: String,
}

impl FeatureRolloutChangeInput {
    /// Workflow command id `feature:{companyId}:{moduleId}`.
    pub fn command_id(&self, company_id: &str) -> String {
        format!("feature:{company_id}:{}", self.module_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FeatureRolloutChangeResult {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureCatalogueView {
    pub id: String,
    pub name: String,
    pub state: String,
    pub delivery: &'static str,
    pub rollout: String,
    pub version: i64,
    pub setup_ready: bool,
    pub setup_checked: bool,
    pub production_accepted: bool,
    pub business_accepted: bool,
    pub inventory_accepted: bool,
    pub scope_version: &'static str,
    pub environment: &'static str,
    pub permitted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<i64>,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "FEATURE_ROLLOUT_REQUEST_INVALID",
        "Review the feature rollout request.",
    )
}

pub fn permission_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn company_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "FEATURE_COMPANY_REQUIRED",
        "Manage rollout from the company workspace",
    )
}

pub fn feature_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "FEATURE_NOT_FOUND",
        "Feature not found",
    )
}

pub fn future_gate() -> BusinessError {
    err(
        FailureKind::Conflict,
        "FEATURE_FUTURE_GATE",
        "This feature needs a separate approved release cut",
    )
}

pub fn acceptance_required() -> BusinessError {
    err(
        FailureKind::Conflict,
        "FEATURE_ACCEPTANCE_REQUIRED",
        "All criteria for this Company, scope, build and configuration require independent release acceptance",
    )
}

pub fn idempotency_conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

pub fn version_conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "FEATURE_ROLLOUT_VERSION_CONFLICT",
        "This feature rollout changed. Review and retry.",
    )
}

/// Validate and normalize one change input (zod `changeSchema`): the
/// reason is trimmed before both bounds and the committed write.
pub fn normalize_change(
    input: &FeatureRolloutChangeInput,
) -> Result<FeatureRolloutChangeInput, BusinessError> {
    let reason = input.reason.trim();
    let module_chars = input.module_id.chars().count();
    let reason_chars = reason.chars().count();
    if module_chars == 0
        || module_chars > 80
        || input.module_id.chars().any(char::is_control)
        || !matches!(input.state.as_str(), "off" | "pilot" | "available")
        || !(0..=MAX_SAFE_INTEGER).contains(&input.expected_version)
        || !(3..=1000).contains(&reason_chars)
    {
        return Err(request_invalid());
    }
    Ok(FeatureRolloutChangeInput {
        module_id: input.module_id.clone(),
        state: input.state.clone(),
        expected_version: input.expected_version,
        reason: reason.to_owned(),
    })
}

/// Whether `state=available`, or legal `pilot` in production, requires
/// passed release acceptance (TS `needsAcceptance`).
pub fn needs_acceptance(input: &FeatureRolloutChangeInput, production: bool) -> bool {
    input.state == "available"
        || (input.module_id == "legal" && input.state == "pilot" && production)
}

/// `resolveFeatureState` from the retained hospitality-rollout helper.
pub fn resolve_feature_state(
    module_id: &str,
    production: bool,
    rollout: Option<&str>,
    setup_ready: bool,
    production_accepted: bool,
    business_accepted: bool,
) -> &'static str {
    if matches!(module_id, "agent" | "ecommerce") && production && rollout.is_none() {
        return "Prototype";
    }
    if production && rollout.is_none() {
        return "Coming Soon";
    }
    if rollout == Some("off") {
        return "Coming Soon";
    }
    if !is_release_module(module_id) {
        return "Coming Soon";
    }
    if module_id == "legal" && production && (!production_accepted || !business_accepted) {
        return "Coming Soon";
    }
    if rollout == Some("available") && (!production_accepted || !business_accepted) {
        return "Coming Soon";
    }
    if !setup_ready {
        return "Setup required";
    }
    if rollout == Some("available") && production_accepted && business_accepted {
        return "Available";
    }
    "Pilot"
}

/// Boolean core of `liveDestination(moduleId, sectionId)` (no workspace
/// base): only the presence of a destination matters for availability.
/// Section sets mirror the retained routes table and special lists.
fn routed(module_id: &str, section_id: &str) -> bool {
    match module_id {
        "people_payroll" => matches!(
            section_id,
            "my-requests"
                | "team-requests"
                | "feature-leave-requests"
                | "employees"
                | "payroll-summaries"
                | "feature-payroll-runs"
                | "expenses"
                | "feature-expenses"
                | "feature-expense-claims"
        ),
        "projects" => matches!(
            section_id,
            "work-breakdown"
                | "board"
                | "progress"
                | "feature-projects-wbs"
                | "feature-handoffs"
                | "feature-attachments"
        ),
        "operations" => matches!(
            section_id,
            "exceptions"
                | "area-queues"
                | "handovers"
                | "feature-exception-queue"
                | "feature-approval-decisions"
                | "feature-resolution"
        ),
        "identity_access" => matches!(
            section_id,
            "people" | "assignments" | "feature-people-principals" | "feature-roles-permissions"
        ),
        "sales" => matches!(
            section_id,
            "quotes" | "orders" | "feature-cancellations" | "feature-revenue-handoff"
        ),
        "procurement" => matches!(
            section_id,
            "purchase-orders"
                | "goods-receipts"
                | "feature-invoice-match"
                | "feature-supplier-history"
        ),
        "inventory" => matches!(
            section_id,
            "availability"
                | "movements"
                | "feature-stock-register"
                | "feature-receipts"
                | "feature-issues-movements"
        ),
        "customer_360" => matches!(
            section_id,
            "profiles" | "feature-customer-profile" | "service-timeline" | "sales-summary"
        ),
        "customer_authority" => matches!(
            section_id,
            "duplicate-review"
                | "feature-identity-changes"
                | "feature-authority-bindings"
                | "access-history"
        ),
        "support" => matches!(
            section_id,
            "feature-attachments"
                | "feature-support-sessions"
                | "feature-capabilities"
                | "tickets"
                | "sla-watch"
                | "incidents"
        ),
        "assets" => matches!(
            section_id,
            "asset-register"
                | "condition"
                | "feature-placement"
                | "feature-maintenance-lifecycle"
                | "feature-retirement"
        ),
        "maintenance" => matches!(
            section_id,
            "work-orders"
                | "downtime"
                | "feature-blocked-work"
                | "feature-completion"
                | "feature-maintenance-history"
        ),
        "field_service" => matches!(
            section_id,
            "service-orders"
                | "feature-agreements"
                | "feature-dispatch"
                | "feature-visits"
                | "feature-exceptions"
                | "feature-billing-release"
        ),
        "collaboration" => matches!(
            section_id,
            "feature-attachments"
                | "feature-action-cards"
                | "feature-record-relations"
                | "feed"
                | "topics"
                | "following"
                | "feature-topics-feed"
                | "feature-following-reactions"
                | "feature-comments-moderation"
        ),
        "learning" => matches!(
            section_id,
            "course-catalog"
                | "feature-assignments"
                | "feature-attendance-results"
                | "feature-completion"
                | "feature-eligibility-handoff"
        ),
        "benefits" => matches!(
            section_id,
            "dependents"
                | "coverage"
                | "feature-plans"
                | "feature-enrollment-windows"
                | "feature-provider-payroll"
        ),
        "talent" => matches!(
            section_id,
            "requisitions"
                | "applications"
                | "offers"
                | "talent"
                | "feature-candidates-privacy"
                | "feature-hire-handoffs"
                | "feature-proposals"
        ),
        "agent" => matches!(
            section_id,
            "agent-catalog"
                | "versions"
                | "assignments"
                | "feature-pools-routing"
                | "feature-private-sessions"
                | "feature-invocation-evidence"
        ),
        "marketing" => matches!(
            section_id,
            "feature-forms-profiles"
                | "feature-content-previews"
                | "feature-domains"
                | "feature-provider-readiness"
                | "feature-lead-candidates"
                | "feature-engagement"
        ),
        "planning" => matches!(
            section_id,
            "scenarios"
                | "shortages"
                | "recommendations"
                | "feature-capacity"
                | "feature-plan-comparison"
        ),
        "manufacturing" => matches!(
            section_id,
            "orders"
                | "material-readiness"
                | "quality-disposition"
                | "feature-specifications"
                | "feature-labor-output"
                | "feature-costs-genealogy"
        ),
        "ecommerce" => matches!(
            section_id,
            "channels"
                | "listings"
                | "returns"
                | "feature-carts"
                | "feature-checkout"
                | "feature-fulfillment"
        ),
        "crm" => matches!(
            section_id,
            "feature-leads"
                | "feature-opportunities"
                | "activities"
                | "accounts"
                | "feature-sales-handoff"
        ),
        "finance" => matches!(
            section_id,
            "journals"
                | "receivables"
                | "payables"
                | "banking"
                | "close-checklist"
                | "feature-chart-of-accounts"
                | "feature-payments"
                | "feature-receivables-aging"
                | "feature-bank-reconciliation"
                | "feature-reports"
                | "feature-period-close"
        ),
        _ => false,
    }
}

/// `liveDestination` presence for one section: `pms` and `legal` route
/// every section, `pos` routes to itself, the rest use the table.
pub fn has_live_destination(module_id: &str, section_id: &str) -> bool {
    matches!(module_id, "pms" | "pos" | "legal") || routed(module_id, section_id)
}

/// `moduleAvailability(module)`: `"partial"` when any section is not
/// preview (`pos` sections are partial by construction), else `"preview"`.
pub fn module_delivery(entry: &FeatureRegistryEntry) -> &'static str {
    if entry
        .section_ids
        .iter()
        .any(|section| has_live_destination(&entry.id, section))
    {
        "partial"
    } else {
        "preview"
    }
}

/// The complete catalogue projection. `state` uses the engineering
/// override (`Setup required` / `Pilot`) before `resolveFeatureState`,
/// and `reason`/`changedAt` appear only for a stored rollout row.
pub fn catalogue_view(
    actor_modules: &[String],
    registry: &[FeatureRegistryEntry],
    rollouts: &[FeatureRolloutRow],
    external: &FeatureCatalogueExternalFacts,
    production: bool,
) -> Vec<FeatureCatalogueView> {
    let by_id: BTreeMap<&str, &FeatureRolloutRow> = rollouts
        .iter()
        .map(|row| (row.module_id.as_str(), row))
        .collect();
    registry
        .iter()
        .map(|module| {
            let row = by_id.get(module.id.as_str()).copied();
            let accepted = if module.id == "legal" {
                external.legal_accepted
            } else {
                external.production_accepted
            };
            let setup_checked = external.readiness.contains_key(&module.id);
            let setup_ready = external.readiness.get(&module.id).copied().unwrap_or(false);
            let state = if external.engineering {
                if setup_checked && !setup_ready {
                    "Setup required"
                } else {
                    "Pilot"
                }
            } else {
                resolve_feature_state(
                    &module.id,
                    production,
                    row.map(|r| r.rollout_state.as_str()),
                    setup_ready,
                    accepted,
                    accepted,
                )
            };
            FeatureCatalogueView {
                id: module.id.clone(),
                name: module.name.clone(),
                state: state.to_owned(),
                delivery: module_delivery(module),
                rollout: row
                    .map(|r| r.rollout_state.clone())
                    .unwrap_or_else(|| "off".to_owned()),
                version: row.map(|r| r.version).unwrap_or(0),
                setup_ready,
                setup_checked,
                production_accepted: accepted,
                business_accepted: accepted,
                inventory_accepted: external
                    .inventory_accepted
                    .iter()
                    .any(|id| id == &module.id),
                scope_version: if module.id == "legal" {
                    LEGAL_SCOPE_VERSION
                } else {
                    PRODUCTION_SCOPE_VERSION
                },
                environment: if external.engineering {
                    "isolated-engineering"
                } else if production {
                    "production"
                } else {
                    "development"
                },
                permitted: actor_modules.iter().any(|id| id == &module.id),
                reason: row.map(|r| r.reason.clone()),
                changed_at: row.map(|r| r.changed_at),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, sections: &[&str]) -> FeatureRegistryEntry {
        FeatureRegistryEntry {
            id: id.into(),
            name: id.into(),
            section_ids: sections.iter().map(|s| (*s).into()).collect(),
        }
    }

    #[test]
    fn resolve_feature_state_matrix() {
        assert_eq!(
            resolve_feature_state("agent", true, None, false, false, false),
            "Prototype"
        );
        assert_eq!(
            resolve_feature_state("ecommerce", true, None, false, false, false),
            "Prototype"
        );
        assert_eq!(
            resolve_feature_state("pms", true, None, true, true, true),
            "Coming Soon"
        );
        assert_eq!(
            resolve_feature_state("pms", false, Some("off"), true, true, true),
            "Coming Soon"
        );
        assert_eq!(
            resolve_feature_state("brand", false, Some("pilot"), true, true, true),
            "Coming Soon"
        );
        assert_eq!(
            resolve_feature_state("legal", true, Some("pilot"), true, false, false),
            "Coming Soon"
        );
        assert_eq!(
            resolve_feature_state("pms", false, Some("available"), true, false, false),
            "Coming Soon"
        );
        assert_eq!(
            resolve_feature_state("pms", false, Some("pilot"), false, true, true),
            "Setup required"
        );
        assert_eq!(
            resolve_feature_state("pms", false, Some("available"), true, true, true),
            "Available"
        );
        assert_eq!(
            resolve_feature_state("pms", false, Some("pilot"), true, true, true),
            "Pilot"
        );
        assert_eq!(
            resolve_feature_state("legal", false, Some("pilot"), true, false, false),
            "Pilot"
        );
    }

    #[test]
    fn delivery_matches_live_destination_presence() {
        assert_eq!(module_delivery(&entry("pos", &["sale"])), "partial");
        assert_eq!(module_delivery(&entry("pms", &["anything"])), "partial");
        assert_eq!(module_delivery(&entry("legal", &["anything"])), "partial");
        assert_eq!(
            module_delivery(&entry("agent", &["agent-catalog"])),
            "partial"
        );
        assert_eq!(module_delivery(&entry("agent", &["nope"])), "preview");
        assert_eq!(
            module_delivery(&entry("brand", &["drafts", "records"])),
            "preview"
        );
        assert_eq!(module_delivery(&entry("finance", &["journals"])), "partial");
        assert_eq!(module_delivery(&entry("finance", &["nope"])), "preview");
        assert_eq!(
            module_delivery(&entry("collaboration", &["feed"])),
            "partial"
        );
    }

    #[test]
    fn catalogue_view_pins_fields_and_skips_absent_row() {
        let registry = vec![
            entry("pms", &["rooms"]),
            entry("legal", &["matters"]),
            entry("brand", &["drafts"]),
        ];
        let rollouts = vec![FeatureRolloutRow {
            module_id: "pms".into(),
            rollout_state: "available".into(),
            version: 3,
            reason: "Hotel pilot".into(),
            changed_at: 42,
        }];
        let external = FeatureCatalogueExternalFacts {
            readiness: BTreeMap::from([("pms".into(), true), ("legal".into(), false)]),
            production_accepted: true,
            legal_accepted: false,
            engineering: false,
            inventory_accepted: vec!["pms".into()],
        };
        let views = catalogue_view(&["pms".into()], &registry, &rollouts, &external, false);
        let pms = serde_json::to_value(&views[0]).unwrap();
        assert_eq!(pms["id"], "pms");
        assert_eq!(pms["state"], "Available");
        assert_eq!(pms["delivery"], "partial");
        assert_eq!(pms["rollout"], "available");
        assert_eq!(pms["version"], 3);
        assert_eq!(pms["reason"], "Hotel pilot");
        assert_eq!(pms["changedAt"], 42);
        assert_eq!(pms["setupReady"], true);
        assert_eq!(pms["setupChecked"], true);
        assert_eq!(pms["productionAccepted"], true);
        assert_eq!(pms["businessAccepted"], true);
        assert_eq!(pms["inventoryAccepted"], true);
        assert_eq!(pms["scopeVersion"], PRODUCTION_SCOPE_VERSION);
        assert_eq!(pms["environment"], "development");
        assert_eq!(pms["permitted"], true);
        let legal = serde_json::to_value(&views[1]).unwrap();
        assert_eq!(legal["state"], "Setup required");
        assert_eq!(legal["scopeVersion"], LEGAL_SCOPE_VERSION);
        assert_eq!(legal["productionAccepted"], false);
        assert_eq!(legal["permitted"], false);
        assert!(legal.get("reason").is_none(), "absent row omits reason");
        assert!(legal.get("changedAt").is_none());
        assert_eq!(legal["rollout"], "off");
        assert_eq!(legal["version"], 0);
        let brand = serde_json::to_value(&views[2]).unwrap();
        assert_eq!(brand["setupChecked"], false);
        assert_eq!(brand["delivery"], "preview");
    }

    #[test]
    fn engineering_override_and_environment() {
        let registry = vec![entry("pms", &["rooms"])];
        let external = FeatureCatalogueExternalFacts {
            readiness: BTreeMap::from([("pms".into(), false)]),
            engineering: true,
            ..Default::default()
        };
        let views = catalogue_view(&[], &registry, &[], &external, true);
        assert_eq!(views[0].state, "Setup required");
        assert_eq!(views[0].environment, "isolated-engineering");
        let ready = FeatureCatalogueExternalFacts {
            readiness: BTreeMap::from([("pms".into(), true)]),
            engineering: true,
            ..Default::default()
        };
        assert_eq!(
            catalogue_view(&[], &registry, &[], &ready, true)[0].state,
            "Pilot"
        );
    }

    #[test]
    fn change_validation_and_acceptance_gate() {
        let good = FeatureRolloutChangeInput {
            module_id: "pms".into(),
            state: "pilot".into(),
            expected_version: 0,
            reason: "  Hotel pilot starts  ".into(),
        };
        let normalized = normalize_change(&good).unwrap();
        assert_eq!(normalized.reason, "Hotel pilot starts");
        assert_eq!(normalized.command_id("company"), "feature:company:pms");
        assert!(!needs_acceptance(&normalized, true));
        let available = FeatureRolloutChangeInput {
            state: "available".into(),
            ..normalized.clone()
        };
        assert!(needs_acceptance(&available, false));
        let legal_pilot = FeatureRolloutChangeInput {
            module_id: "legal".into(),
            ..normalized.clone()
        };
        assert!(needs_acceptance(&legal_pilot, true));
        assert!(!needs_acceptance(&legal_pilot, false));
        let off = FeatureRolloutChangeInput {
            state: "off".into(),
            ..normalized.clone()
        };
        assert!(!needs_acceptance(&off, true));
        for bad in [
            FeatureRolloutChangeInput {
                module_id: String::new(),
                ..good.clone()
            },
            FeatureRolloutChangeInput {
                state: "on".into(),
                ..good.clone()
            },
            FeatureRolloutChangeInput {
                expected_version: -1,
                ..good.clone()
            },
            FeatureRolloutChangeInput {
                reason: " ab ".into(),
                ..good.clone()
            },
            FeatureRolloutChangeInput {
                reason: "x".repeat(1001),
                ..good.clone()
            },
        ] {
            assert_eq!(
                normalize_change(&bad).unwrap_err().code,
                "FEATURE_ROLLOUT_REQUEST_INVALID"
            );
        }
        assert!(
            is_release_module("legal") && is_release_module("pms") && !is_release_module("agent")
        );
    }
}
