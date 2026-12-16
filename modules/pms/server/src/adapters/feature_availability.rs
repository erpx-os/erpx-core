//! Rust port of the retained TypeScript `feature-availability.ts`
//! scheduled predicates (`scheduledFeaturePredicate`,
//! `activeRolloutPredicate`, `isReleaseModule`), the
//! `productionFeatureGuard` lock/guard statement dispatch, and the
//! `createFeatureAvailability` route/module decision logic
//! (`assertProductionFeatureRoute`, `assertProductionModuleEnabled`,
//! `enabledProductionModules`, including the adapter's Oasis sales
//! demo branch).
//!
//! `scheduled_feature_predicate` mirrors the TS dispatch exactly:
//! outside production it is `TRUE`; in production the engineering
//! predicate (only for module-registry ids) decides between the plain
//! rollout EXISTS, `FALSE`, and the `(SELECT (accepted OR engineering)
//! FROM engineering_subject)` wrapper. `NODE_ENV` and the engineering
//! context (process env + sealed attestation) are read at call time
//! inside these generators, as in TS; the binding supplies only the
//! company expression and module id. This module only renders
//! strings; consumers keep their own binds and transactions.
//!
//! The production guard builders execute the registered plans
//! verbatim: the lock SQL comes from `lock_statement`, the fixed
//! unbuilt guard condition from `guard_statement`, and the
//! built/engineering conditions are rendered from the same active
//! rollout predicate the dynamic planner substitutes (with the
//! engineering fragment re-validated identity-exact by the dynamic
//! planner's validator). They return plain statements for the
//! caller's open unit; execution and transaction ownership stay with
//! the caller, exactly as the TS descriptors did. The route/module
//! decisions are pure: callers perform the engineering/enabled/active
//! reads (in TS order) and pass the results in.

use crate::adapters::native_read_dynamic::{release_version, validate_eng_predicate};
use crate::adapters::native_read_sql::{
    PMS_GUARD_FEATURE_ROLLOUT, PMS_LOCK_FEATURE_ROLLOUT, guard_statement, lock_statement,
};
use erpx_platform_administration_server::public::engineering_verification::engineering_verification_predicate;
use erpx_platform_administration_server::public::release_predicate::{
    ReleaseScopeVersion, accepted_release_predicate_for_scope,
    accepted_release_predicate_with_artifact,
};
use serde_json::Value;
use std::sync::OnceLock;

/// Production pilot modules (`productionScope.modules` in
/// `platform/catalogue/src/production-scope.ts`).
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

/// Module registry ids (`platform/catalogue/src/module-registry.json`),
/// in registry order. A drift test pins this list to the JSON file.
const MODULE_REGISTRY_IDS: &[&str] = &[
    "brand",
    "commercial",
    "identity_access",
    "organization",
    "platform_administration",
    "customer_360",
    "customer_authority",
    "support",
    "finance",
    "pos",
    "sales",
    "assets",
    "inventory",
    "maintenance",
    "operations",
    "procurement",
    "quality",
    "legal",
    "people_payroll",
    "crm",
    "marketing",
    "manufacturing",
    "planning",
    "projects",
    "ecommerce",
    "benefits",
    "learning",
    "talent",
    "field_service",
    "agent",
    "collaboration",
    "pms",
    "manage_erpx",
];

/// `isPilotModule(moduleId)` from the TS hospitality-rollout helper.
pub fn is_pilot_module(module_id: &str) -> bool {
    PILOT_MODULE_IDS.contains(&module_id)
}

/// `isReleaseModule(moduleId)`: pilot modules plus `legal`.
pub fn is_release_module(module_id: &str) -> bool {
    is_pilot_module(module_id) || module_id == "legal"
}

pub fn is_registered_module(module_id: &str) -> bool {
    MODULE_REGISTRY_IDS.contains(&module_id)
}

/// Section ids flagged `capability: true` in the module registry
/// (`moduleRegistry[].sections[]`), parsed once from the same
/// catalogue JSON the TS `moduleRegistry` loads.
fn capability_section_ids() -> &'static [String] {
    static IDS: OnceLock<Vec<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        let value: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/module-registry.json"
        ))
        .expect("module registry JSON must be valid");
        let mut ids = Vec::new();
        if let Some(modules) = value.as_array() {
            for module in modules {
                if let Some(sections) = module.get("sections").and_then(Value::as_array) {
                    for section in sections {
                        if section.get("capability").and_then(Value::as_bool) == Some(true) {
                            if let Some(id) = section.get("id").and_then(Value::as_str) {
                                ids.push(id.to_owned());
                            }
                        }
                    }
                }
            }
        }
        ids
    })
}

/// `moduleRegistry.some(m => m.sections.some(s => s.id === moduleId && s.capability))`.
pub fn is_registered_engineering_feature(module_id: &str) -> bool {
    capability_section_ids()
        .iter()
        .any(|section| section == module_id)
}

/// Whether the engineering bypass may apply to `module_id` in
/// `assertProductionModuleEnabled`: a registry module id or a
/// registered capability section.
pub fn engineering_applies(module_id: &str) -> bool {
    is_registered_module(module_id) || is_registered_engineering_feature(module_id)
}

/// Structured mirror of the TS adapter's `ApiError(status, code, message)`
/// decisions. Callers map it onto their own error surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FeatureAvailabilityError {
    pub status: u16,
    pub code: &'static str,
    pub message: &'static str,
}

impl FeatureAvailabilityError {
    pub const OUTSIDE_RELEASE_SCOPES: Self = Self {
        status: 403,
        code: "FEATURE_COMING_SOON",
        message: "This feature is outside the approved release scopes",
    };
    pub const ADVANCED_FINANCE: Self = Self {
        status: 403,
        code: "FEATURE_COMING_SOON",
        message: "Advanced Finance is not in this hotel pilot",
    };
    pub const STATUTORY_PAYROLL: Self = Self {
        status: 403,
        code: "FEATURE_COMING_SOON",
        message: "Statutory payroll and payment batches need separate acceptance",
    };
    pub const OUTSIDE_PILOT_COMMAND: Self = Self {
        status: 403,
        code: "FEATURE_COMING_SOON",
        message: "This command is outside the approved hotel pilot",
    };
    pub const NOT_ACTIVATED: Self = Self {
        status: 403,
        code: "FEATURE_COMING_SOON",
        message: "This company has not activated this workflow for the pilot",
    };
    pub const SALES_DEMO_PILOT: Self = Self {
        status: 403,
        code: "FEATURE_COMING_SOON",
        message: "This Company has not activated the Sales demo pilot",
    };
    /// The TS native-bridge failure when a planned guard fragment does
    /// not re-validate (`PMS_NATIVE_READ_UNAVAILABLE`, 503).
    pub const UNAVAILABLE: Self = Self {
        status: 503,
        code: "PMS_NATIVE_READ_UNAVAILABLE",
        message: "The native PMS read service is unavailable.",
    };
}

impl std::fmt::Display for FeatureAvailabilityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}: {}", self.status, self.code, self.message)
    }
}

impl std::error::Error for FeatureAvailabilityError {}

/// `oasisDemoStagingEnabled(env)` from `platform/contracts/src/holding-hosts.ts`.
pub fn oasis_demo_staging_enabled_with(get: &dyn Fn(&str) -> Option<String>) -> bool {
    get("ERPX_OASIS_DEMO_STAGING").as_deref() == Some("1")
        && get("ERPX_ENVIRONMENT").as_deref() == Some("staging")
        && get("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("staging")
}

/// `oasisDemoStagingEnabled(process.env)` with the process environment
/// read at call time.
pub fn oasis_demo_staging_enabled() -> bool {
    oasis_demo_staging_enabled_with(&|name| std::env::var(name).ok())
}

/// One planned statement for the caller's open unit: exact SQL bytes
/// and positional binds, mirroring the TS `SqlStatement`/guard
/// descriptors returned by `productionFeatureGuard`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductionFeatureStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

fn assertion_insert(condition: &str, values: Vec<Value>) -> ProductionFeatureStatement {
    ProductionFeatureStatement {
        sql: format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({condition}) THEN 1 ELSE 0 END)"
        ),
        values,
    }
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// Pure core of `productionFeatureGuard(db, key, companyId, moduleId)`
/// with production mode, the raw engineering predicate for the `?`
/// company expression (`engineeringVerificationPredicate('?')` output
/// or `FALSE`) and the release artifact supplied by the caller. The
/// registry gate is applied here exactly as in TS: an engineering
/// predicate for an unregistered module id counts as `FALSE`.
///
/// Returns the lock/guard statements in TS order for release modules,
/// the single isolated-engineering guard for non-release modules with
/// a valid attestation predicate, no statements outside production,
/// `OUTSIDE_RELEASE_SCOPES` for non-release modules without one, and
/// `UNAVAILABLE` when an engineering fragment fails the dynamic
/// planner's identity-exact re-validation.
pub fn production_feature_guard_with(
    key: &str,
    company_id: &str,
    module_id: &str,
    production: bool,
    engineering: &str,
    artifact: &str,
) -> Result<Vec<ProductionFeatureStatement>, FeatureAvailabilityError> {
    if !production {
        return Ok(Vec::new());
    }
    let engineering = if is_registered_module(module_id) {
        engineering
    } else {
        "FALSE"
    };
    if !is_release_module(module_id) {
        if engineering == "FALSE" {
            return Err(FeatureAvailabilityError::OUTSIDE_RELEASE_SCOPES);
        }
        if !validate_eng_predicate(engineering, artifact) {
            return Err(FeatureAvailabilityError::UNAVAILABLE);
        }
        return Ok(vec![assertion_insert(
            engineering,
            vec![text(key), text("isolated-engineering"), text(company_id)],
        )]);
    }
    let lock =
        lock_statement(PMS_LOCK_FEATURE_ROLLOUT).expect("feature rollout lock must be registered");
    let mut statements = vec![ProductionFeatureStatement {
        sql: lock.sql.to_owned(),
        values: vec![text(company_id), text(module_id)],
    }];
    if engineering == "FALSE" {
        if artifact == "unbuilt" {
            let guard = guard_statement(PMS_GUARD_FEATURE_ROLLOUT)
                .expect("fixed feature rollout guard must be registered");
            statements.push(assertion_insert(
                guard.condition,
                vec![
                    text(key),
                    text("feature-rollout"),
                    text(company_id),
                    text(module_id),
                ],
            ));
        } else {
            let condition = format!(
                "(EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND {}) OR FALSE)",
                active_rollout_predicate_with_artifact("f", artifact)
            );
            statements.push(assertion_insert(
                &condition,
                vec![
                    text(key),
                    text("feature-rollout"),
                    text(company_id),
                    text(module_id),
                ],
            ));
        }
        return Ok(statements);
    }
    if !validate_eng_predicate(engineering, artifact) {
        return Err(FeatureAvailabilityError::UNAVAILABLE);
    }
    let condition = format!(
        "(EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND {}) OR {engineering})",
        active_rollout_predicate_with_artifact("f", artifact)
    );
    statements.push(assertion_insert(
        &condition,
        vec![
            text(key),
            text("feature-rollout"),
            text(company_id),
            text(module_id),
            text(company_id),
        ],
    ));
    Ok(statements)
}

/// `productionFeatureGuard(key, companyId, moduleId)` with `NODE_ENV`,
/// the sealed engineering context and the compiled release artifact
/// read at call time. Planning only; the caller runs the returned
/// statements on its own open unit.
pub fn production_feature_guard(
    key: &str,
    company_id: &str,
    module_id: &str,
) -> Result<Vec<ProductionFeatureStatement>, FeatureAvailabilityError> {
    if std::env::var("NODE_ENV").ok().as_deref() != Some("production") {
        return Ok(Vec::new());
    }
    let engineering = if is_registered_module(module_id) {
        engineering_verification_predicate("?")
    } else {
        "FALSE".to_owned()
    };
    production_feature_guard_with(
        key,
        company_id,
        module_id,
        true,
        &engineering,
        release_version(),
    )
}

/// Destination-root to release-module table from
/// `assertProductionFeatureRoute` (`routes`), before the TS
/// `isReleaseModule` filter.
const ROUTE_MODULES: &[(&str, &[&str])] = &[
    ("pos", &["pos"]),
    ("pms", &["pms"]),
    ("finance", &["finance"]),
    ("hospitality-tax-documents", &["pos", "pms"]),
    ("commerce", &["procurement", "inventory"]),
    ("stock-counts", &["inventory"]),
    ("stock-transfers", &["inventory"]),
    ("stock-transit", &["inventory"]),
    ("procurement-rfqs", &["procurement"]),
    ("supplier-bills", &["procurement"]),
    ("supplier-promises", &["procurement"]),
    ("staff", &["people_payroll"]),
    ("self-service", &["people_payroll"]),
    ("leave", &["people_payroll"]),
    ("leave-requests", &["people_payroll"]),
    ("overtime-requests", &["people_payroll"]),
    ("iam", &["identity_access"]),
    ("assignments", &["identity_access"]),
    ("technology", &["identity_access"]),
    ("approvals", &["operations"]),
    ("work", &["operations"]),
    ("requests", &["operations"]),
    ("staff-tasks", &["operations"]),
    ("routine-templates", &["operations"]),
    ("routine-schedules", &["operations"]),
    ("routing-attention", &["operations"]),
    ("calendar", &["operations"]),
    ("flows", &["operations"]),
    ("collaboration", &["collaboration"]),
    ("messaging", &["collaboration"]),
    ("attachments", &["collaboration"]),
    ("uploads", &["collaboration"]),
    ("crm", &["crm"]),
    ("customers", &["customer_360"]),
    ("customer-followups", &["crm"]),
    ("customer-access", &["customer_authority"]),
    ("customer-duplicates", &["customer_authority"]),
    ("customer-identity", &["customer_authority"]),
    ("customer-notes", &["customer_360"]),
    ("support", &["support"]),
    ("marketing", &["marketing"]),
    ("projects", &["projects"]),
    ("field-service", &["field_service"]),
    ("assets", &["assets"]),
    ("maintenance", &["maintenance"]),
    ("quality", &["quality"]),
    ("planning", &["planning"]),
    ("manufacturing", &["manufacturing"]),
    ("talent", &["talent"]),
    ("learning", &["learning"]),
    ("benefits", &["benefits"]),
    ("ecommerce", &["ecommerce"]),
    ("legal", &["legal"]),
    ("agents", &["agent"]),
    ("executive", &["executive"]),
    ("branding", &["brand"]),
    ("feed", &["feed"]),
    ("posts", &["feed"]),
    ("stories", &["feed"]),
    ("billing", &["commercial"]),
    ("expenses", &["people_payroll"]),
    ("production", &["manufacturing"]),
    ("landed-costs", &["inventory"]),
    ("service-teams", &["field_service"]),
    ("records", &["records"]),
    ("beta", &["beta"]),
];

const PAYROLL_SECONDS: &[&str] = &["payroll", "pay-groups", "country-packs", "payments"];
const NO_MODULE_EXEMPT_ROOTS: &[&str] = &[
    "ai-providers",
    "assistant",
    "business-readiness",
    "companies",
    "navigation",
    "page-layouts",
];

/// Outcome of the production route gate before the enabled-rollout
/// read: either allowed outright, or the release-filtered modules the
/// caller must find enabled for the company.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProductionRouteGate {
    Allowed,
    NeedsEnabledModules(Vec<&'static str>),
}

/// Pure core of `assertProductionFeatureRoute` up to (but not
/// including) the enabled read. `environment`/`deployment` are the TS
/// `NODE_ENV`/`ERPX_ENVIRONMENT` values; `engineering` is the
/// caller's `engineering(companyId)` result, which TS only reads
/// after the environment/method early return — callers must preserve
/// that short-circuit (see `assert_production_feature_route_with`).
pub fn production_route_gate(
    environment: Option<&str>,
    deployment: Option<&str>,
    method: &str,
    destination: &str,
    engineering: bool,
) -> Result<ProductionRouteGate, FeatureAvailabilityError> {
    if environment != Some("production") || matches!(method, "GET" | "HEAD" | "OPTIONS") {
        return Ok(ProductionRouteGate::Allowed);
    }
    if engineering {
        return Ok(ProductionRouteGate::Allowed);
    }
    let mut segments = destination.split('/');
    let root = segments.next().unwrap_or_default();
    let second = segments.next().unwrap_or_default();
    if deployment == Some("staging") && root == "people" && PAYROLL_SECONDS.contains(&second) {
        return Ok(ProductionRouteGate::Allowed);
    }
    if root == "feature-catalogue"
        || root == "legal"
        || destination == "pos/sale/reverse_room_charge"
    {
        return Ok(ProductionRouteGate::Allowed);
    }
    if root == "finance" && matches!(second, "engines" | "group") {
        return Err(FeatureAvailabilityError::ADVANCED_FINANCE);
    }
    if root == "people" && PAYROLL_SECONDS.contains(&second) {
        return Err(FeatureAvailabilityError::STATUTORY_PAYROLL);
    }
    let mapped: Vec<&'static str> = if root == "people" {
        let owner = if matches!(second, "organization" | "templates") {
            Some("organization")
        } else if matches!(second, "directory" | "directory-operations" | "access") {
            Some("identity_access")
        } else if matches!(
            second,
            "lifecycle" | "people" | "engagements" | "compensation" | "time-entries" | "roster"
        ) {
            Some("people_payroll")
        } else {
            None
        };
        owner.into_iter().collect()
    } else {
        ROUTE_MODULES
            .iter()
            .find(|(route, _)| *route == root)
            .map(|(_, modules)| modules.to_vec())
            .unwrap_or_default()
    };
    let modules: Vec<&'static str> = mapped
        .into_iter()
        .filter(|module| is_release_module(module))
        .collect();
    if modules.is_empty() {
        if NO_MODULE_EXEMPT_ROOTS.contains(&root) {
            return Ok(ProductionRouteGate::Allowed);
        }
        return Err(FeatureAvailabilityError::OUTSIDE_PILOT_COMMAND);
    }
    Ok(ProductionRouteGate::NeedsEnabledModules(modules))
}

/// `assertProductionFeatureRoute` with the engineering and enabled
/// reads precomputed. TS reads engineering only past the
/// environment/method check and enabled only when the gate needs it;
/// callers doing live reads should sequence
/// [`production_route_gate`] reads in the same order.
pub fn assert_production_feature_route_with(
    environment: Option<&str>,
    deployment: Option<&str>,
    method: &str,
    destination: &str,
    engineering: bool,
    enabled_nonempty: bool,
) -> Result<(), FeatureAvailabilityError> {
    match production_route_gate(environment, deployment, method, destination, engineering)? {
        ProductionRouteGate::Allowed => Ok(()),
        ProductionRouteGate::NeedsEnabledModules(_) if enabled_nonempty => Ok(()),
        ProductionRouteGate::NeedsEnabledModules(_) => Err(FeatureAvailabilityError::NOT_ACTIVATED),
    }
}

/// Pure core of `assertProductionModuleEnabled`. `engineering` is the
/// caller's read result; TS only reads it when
/// [`engineering_applies`] holds, and callers doing live reads must
/// preserve that short-circuit.
pub fn assert_production_module_enabled_with(
    environment: Option<&str>,
    module_id: &str,
    engineering: bool,
    active: bool,
) -> Result<(), FeatureAvailabilityError> {
    if environment != Some("production") {
        return Ok(());
    }
    if engineering_applies(module_id) && engineering {
        return Ok(());
    }
    if !is_release_module(module_id) {
        return Err(FeatureAvailabilityError::OUTSIDE_RELEASE_SCOPES);
    }
    if !active {
        return Err(FeatureAvailabilityError::NOT_ACTIVATED);
    }
    Ok(())
}

/// Adapter core of `assertProductionModuleEnabled` including the
/// Oasis sales-demo branch: for `sales` under
/// [`oasis_demo_staging_enabled_with`] only the active rollout row is
/// consulted (before any production check), exactly as in
/// `adapters/feature-availability.ts`.
pub fn assert_production_module_enabled_with_oasis(
    environment: Option<&str>,
    module_id: &str,
    oasis_enabled: bool,
    engineering: bool,
    active: bool,
) -> Result<(), FeatureAvailabilityError> {
    if module_id == "sales" && oasis_enabled {
        if !active {
            return Err(FeatureAvailabilityError::SALES_DEMO_PILOT);
        }
        return Ok(());
    }
    assert_production_module_enabled_with(environment, module_id, engineering, active)
}

/// Pure core of `enabledProductionModules`: engineering companies see
/// every registry module; otherwise the enabled rollout ids filtered
/// to release modules, deduplicated in first-occurrence order (the TS
/// `Set` semantics).
pub fn enabled_production_modules_with(engineering: bool, enabled_ids: &[&str]) -> Vec<String> {
    if engineering {
        return MODULE_REGISTRY_IDS
            .iter()
            .map(|module| (*module).to_owned())
            .collect();
    }
    let mut modules: Vec<String> = Vec::new();
    for module in enabled_ids {
        if is_release_module(module) && !modules.iter().any(|seen| seen == module) {
            modules.push((*module).to_owned());
        }
    }
    modules
}

/// `activeRolloutPredicate(alias)` with the compiled artifact version.
pub fn active_rollout_predicate(alias: &str) -> String {
    active_rollout_with(alias, &|company, scope| {
        accepted_release_predicate_for_scope(company, scope)
    })
}

/// Explicit-artifact core of `activeRolloutPredicate`.
pub fn active_rollout_predicate_with_artifact(alias: &str, artifact: &str) -> String {
    active_rollout_with(alias, &|company, scope| {
        accepted_release_predicate_with_artifact(company, scope, artifact)
    })
}

fn active_rollout_with(
    alias: &str,
    accepted: &dyn Fn(&str, ReleaseScopeVersion) -> String,
) -> String {
    let company = format!("{alias}.company_id");
    format!(
        "(CASE WHEN {alias}.module_id='legal' THEN {alias}.rollout_state IN ('pilot','available') AND {legal} ELSE ({alias}.rollout_state='pilot' OR ({alias}.rollout_state='available' AND {prod})) END)",
        legal = accepted(&company, ReleaseScopeVersion::Legal),
        prod = accepted(&company, ReleaseScopeVersion::Production),
    )
}

/// `scheduledFeaturePredicate(companyExpression, moduleId)` with
/// `NODE_ENV` and the engineering context read at call time.
pub fn scheduled_feature_predicate(company_expression: &str, module_id: &str) -> String {
    if std::env::var("NODE_ENV").ok().as_deref() != Some("production") {
        return "TRUE".to_owned();
    }
    let engineering = if is_registered_module(module_id) {
        engineering_verification_predicate("engineering_subject.company_id")
    } else {
        "FALSE".to_owned()
    };
    scheduled_feature_with(company_expression, module_id, true, &engineering, &|| {
        active_rollout_predicate("f")
    })
}

/// Pure core of `scheduledFeaturePredicate` with the production flag,
/// engineering predicate and active-rollout predicate supplied by the
/// caller (the public generator computes the last two from env).
pub(crate) fn scheduled_feature_with(
    company_expression: &str,
    module_id: &str,
    production: bool,
    engineering: &str,
    active_rollout: &dyn Fn() -> String,
) -> String {
    if !production {
        return "TRUE".to_owned();
    }
    if engineering == "FALSE" {
        if !is_release_module(module_id) {
            return "FALSE".to_owned();
        }
        return format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company_expression} AND f.module_id='{module_id}' AND {})",
            active_rollout()
        );
    }
    let accepted = if is_release_module(module_id) {
        format!(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='{module_id}' AND {})",
            active_rollout()
        )
    } else {
        "FALSE".to_owned()
    };
    format!(
        "(SELECT ({accepted} OR {engineering}) FROM (SELECT {company_expression}::text company_id) engineering_subject)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    const BUILT: &str = "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    // TS `engineeringVerificationPredicate('engineering_subject.company_id')`
    // for the sealed plain fixture (run 0123456789ab), oracle 2026-12-10.
    const ENG_SUBJECT: &str = "(current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.software_version='release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' AND engineering.release_manifest_sha256='0ea201a8391a8e229ccc1db7bc7b862eefec9db85012b0e4e992448e669b584c' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))";

    fn active(artifact: &str) -> String {
        active_rollout_predicate_with_artifact("f", artifact)
    }

    #[test]
    fn non_production_is_true_for_every_module() {
        for module in ["legal", "collaboration", "agent", "nope"] {
            assert_eq!(
                scheduled_feature_with("c.id", module, false, "FALSE", &|| active("unbuilt")),
                "TRUE",
                "{module}"
            );
            // Even a present engineering predicate is not consulted.
            assert_eq!(
                scheduled_feature_with("c.id", module, false, ENG_SUBJECT, &|| active(BUILT)),
                "TRUE",
                "{module}"
            );
        }
    }

    #[test]
    fn production_without_engineering_uses_plain_rollout_or_false() {
        // Unbuilt artifact: accepted predicates collapse to FALSE
        // inside the retained active-rollout CASE (TS oracle string).
        assert_eq!(
            scheduled_feature_with("c.id", "legal", true, "FALSE", &|| active("unbuilt")),
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=c.id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))"
        );
        assert_eq!(
            scheduled_feature_with("worker_company.id", "collaboration", true, "FALSE", &|| {
                active("unbuilt")
            }),
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=worker_company.id AND f.module_id='collaboration' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))"
        );
        // Registered non-release and unregistered modules are FALSE.
        for module in ["agent", "ecommerce", "nope"] {
            assert_eq!(
                scheduled_feature_with("c.id", module, true, "FALSE", &|| active("unbuilt")),
                "FALSE",
                "{module}"
            );
        }
        // Built artifact: legal/collaboration carry the full guard.
        let legal = scheduled_feature_with("c.id", "legal", true, "FALSE", &|| active(BUILT));
        assert_eq!(legal.len(), 6709);
        assert_eq!(
            sha(&legal),
            // TS scheduledFeaturePredicate('c.id','legal') built oracle.
            "b73babcf627786339d9338a2f9fa362b6a514a7f512daaa514aebb3801aae40e"
        );
    }

    #[test]
    fn production_with_engineering_wraps_subject() {
        let legal = scheduled_feature_with("c.id", "legal", true, ENG_SUBJECT, &|| active(BUILT));
        assert!(legal.starts_with("(SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='legal' AND "));
        assert!(legal.ends_with("FROM (SELECT c.id::text company_id) engineering_subject)"));
        assert_eq!(legal.len(), 7535);
        assert_eq!(
            sha(&legal),
            "1a58b4b9b0ebcf35b06ffa53f06224598d5d381b56ffe923c6d8ba3fb5233464"
        );

        // Non-release registered module: accepted arm is FALSE.
        let agent = scheduled_feature_with("c.id", "agent", true, ENG_SUBJECT, &|| active(BUILT));
        assert_eq!(
            agent,
            format!(
                "(SELECT (FALSE OR {ENG_SUBJECT}) FROM (SELECT c.id::text company_id) engineering_subject)"
            )
        );
        assert_eq!(agent.len(), 805);
        assert_eq!(
            sha(&agent),
            "886c08d1d8c068d041fd405e8c715190b5e3c505dda825a3051056ba0f74eb45"
        );
    }

    #[test]
    fn active_rollout_matches_existing_pms_template() {
        use crate::adapters::native_read_dynamic_sql::{ROLLOUT_ACTIVE, ROLLOUT_ACTIVE_UNBUILT};
        assert_eq!(active("unbuilt"), ROLLOUT_ACTIVE_UNBUILT);
        assert_eq!(
            active(BUILT),
            ROLLOUT_ACTIVE.replace("__PMS_RELEASE__", BUILT)
        );
        assert_eq!(active(BUILT).len(), 6608);
        assert_eq!(
            sha(&active(BUILT)),
            "c46afe358b1b4b795dd76060c858ffbdc23b9ee89c4e2844637c6791402a13d8"
        );
    }

    #[test]
    fn release_and_registry_membership() {
        for module in [
            "legal",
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
        ] {
            assert!(is_release_module(module), "{module}");
            assert!(is_registered_module(module), "{module}");
        }
        assert!(!is_pilot_module("legal"));
        for module in ["agent", "ecommerce", "sales", "projects", "nope", ""] {
            assert!(!is_release_module(module), "{module}");
        }
        assert!(is_registered_module("agent"));
        assert!(is_registered_module("legal"));
        assert!(!is_registered_module("nope"));
    }

    #[test]
    fn registry_ids_match_the_catalogue_json() {
        let value: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/module-registry.json"
        ))
        .unwrap();
        let ids: Vec<&str> = value
            .as_array()
            .unwrap()
            .iter()
            .map(|module| module["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.as_slice(), MODULE_REGISTRY_IDS);
    }

    #[test]
    fn env_wrapper_reads_node_env_at_call_time() {
        // No env mutation (parallel-safe): whatever the runner env
        // holds, the wrapper must agree with the core over that env.
        let production = std::env::var("NODE_ENV").ok().as_deref() == Some("production");
        let rendered = scheduled_feature_predicate("c.id", "legal");
        if !production {
            assert_eq!(rendered, "TRUE");
        } else {
            assert!(
                rendered.starts_with("EXISTS(SELECT 1 FROM company_feature_rollouts")
                    || rendered.starts_with("(SELECT (EXISTS("),
                "{rendered}"
            );
        }
    }

    // TS `engineeringVerificationPredicate('?')` for the sealed plain
    // fixture: run 0123456789ab, fingerprint a*64, built artifact.
    fn eng_q() -> String {
        format!(
            "(current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=? AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{}' AND engineering.software_version='{}' AND engineering.release_manifest_sha256='0ea201a8391a8e229ccc1db7bc7b862eefec9db85012b0e4e992448e669b584c' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))",
            "a".repeat(64),
            BUILT
        )
    }

    fn lock_sql() -> String {
        crate::adapters::native_read_sql::lock_statement(PMS_LOCK_FEATURE_ROLLOUT)
            .expect("lock")
            .sql
            .to_owned()
    }

    fn insert_sql(condition: &str) -> String {
        format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({condition}) THEN 1 ELSE 0 END)"
        )
    }

    #[test]
    fn guard_non_production_is_empty_for_every_module() {
        for module in ["legal", "agent", "nope"] {
            assert!(
                production_feature_guard_with("key", "company", module, false, "FALSE", "unbuilt")
                    .expect("empty")
                    .is_empty(),
                "{module}"
            );
            // Even a valid engineering predicate stays unconsulted.
            assert!(
                production_feature_guard_with("key", "company", module, false, &eng_q(), BUILT)
                    .expect("empty")
                    .is_empty(),
                "{module}"
            );
        }
    }

    #[test]
    fn guard_non_release_without_engineering_is_outside_scopes() {
        let error = FeatureAvailabilityError::OUTSIDE_RELEASE_SCOPES;
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "FEATURE_COMING_SOON");
        assert_eq!(
            error.message,
            "This feature is outside the approved release scopes"
        );
        for module in ["agent", "ecommerce", "sales"] {
            assert_eq!(
                production_feature_guard_with("key", "company", module, true, "FALSE", BUILT),
                Err(error),
                "{module}"
            );
        }
        // Unregistered ids ignore any supplied predicate (TS registry gate).
        assert_eq!(
            production_feature_guard_with("key", "company", "nope", true, &eng_q(), BUILT),
            Err(error)
        );
    }

    #[test]
    fn guard_non_release_with_engineering_is_isolated_insert() {
        let fragment = eng_q();
        let statements =
            production_feature_guard_with("cmd-1", "company", "agent", true, &fragment, BUILT)
                .expect("isolated guard");
        assert_eq!(statements.len(), 1);
        assert_eq!(statements[0].sql, insert_sql(&fragment));
        assert_eq!(
            statements[0].values,
            vec![text("cmd-1"), text("isolated-engineering"), text("company")]
        );
        // A fragment sealed for another artifact fails closed.
        assert_eq!(
            production_feature_guard_with("cmd-1", "company", "agent", true, &fragment, "unbuilt"),
            Err(FeatureAvailabilityError::UNAVAILABLE)
        );
        let tampered = format!("{fragment} OR TRUE");
        assert_eq!(
            production_feature_guard_with("cmd-1", "company", "agent", true, &tampered, BUILT),
            Err(FeatureAvailabilityError::UNAVAILABLE)
        );
    }

    #[test]
    fn guard_release_unbuilt_is_lock_then_fixed_guard() {
        for module in ["legal", "pms", "collaboration"] {
            let statements =
                production_feature_guard_with("cmd-2", "company", module, true, "FALSE", "unbuilt")
                    .expect("unbuilt guard");
            assert_eq!(statements.len(), 2, "{module}");
            assert_eq!(statements[0].sql, lock_sql());
            assert_eq!(statements[0].values, vec![text("company"), text(module)]);
            let condition =
                crate::adapters::native_read_sql::guard_statement(PMS_GUARD_FEATURE_ROLLOUT)
                    .expect("guard")
                    .condition;
            assert_eq!(statements[1].sql, insert_sql(condition));
            assert_eq!(
                statements[1].values,
                vec![
                    text("cmd-2"),
                    text("feature-rollout"),
                    text("company"),
                    text(module)
                ]
            );
        }
    }

    #[test]
    fn guard_release_built_and_engineering_shapes() {
        let active = active_rollout_predicate_with_artifact("f", BUILT);
        let built = production_feature_guard_with(
            "cmd-3",
            "company",
            "collaboration",
            true,
            "FALSE",
            BUILT,
        )
        .expect("built guard");
        assert_eq!(built.len(), 2);
        assert_eq!(built[0].sql, lock_sql());
        assert_eq!(
            built[1].sql,
            insert_sql(&format!(
                "(EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND {active}) OR FALSE)"
            ))
        );
        assert_eq!(
            built[1].values,
            vec![
                text("cmd-3"),
                text("feature-rollout"),
                text("company"),
                text("collaboration")
            ]
        );

        let fragment = eng_q();
        let eng =
            production_feature_guard_with("cmd-4", "company", "legal", true, &fragment, BUILT)
                .expect("engineering guard");
        assert_eq!(eng.len(), 2);
        assert_eq!(
            eng[1].sql,
            insert_sql(&format!(
                "(EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND {active}) OR {fragment})"
            ))
        );
        assert_eq!(
            eng[1].values,
            vec![
                text("cmd-4"),
                text("feature-rollout"),
                text("company"),
                text("legal"),
                text("company")
            ]
        );
        // Tampered fragment on the release path also fails closed.
        assert_eq!(
            production_feature_guard_with("cmd-4", "company", "legal", true, "TRUE", BUILT),
            Err(FeatureAvailabilityError::UNAVAILABLE)
        );
    }

    #[test]
    fn route_gate_env_method_and_engineering_short_circuits() {
        for (environment, method) in [
            (None, "POST"),
            (Some("development"), "POST"),
            (Some("production"), "GET"),
            (Some("production"), "HEAD"),
            (Some("production"), "OPTIONS"),
        ] {
            assert_eq!(
                production_route_gate(environment, None, method, "finance/engines", false),
                Ok(ProductionRouteGate::Allowed),
                "{environment:?} {method}"
            );
        }
        // Method matching is exact-case in TS: lowercase get proceeds.
        assert_eq!(
            production_route_gate(Some("production"), None, "get", "pos", false),
            Ok(ProductionRouteGate::NeedsEnabledModules(vec!["pos"]))
        );
        // Engineering bypasses every destination rule.
        assert_eq!(
            production_route_gate(Some("production"), None, "POST", "finance/engines", true),
            Ok(ProductionRouteGate::Allowed)
        );
        assert_eq!(
            production_route_gate(Some("production"), None, "POST", "people/payroll", true),
            Ok(ProductionRouteGate::Allowed)
        );
    }

    #[test]
    fn route_gate_destination_matrix() {
        let prod = Some("production");
        // Staging payroll sandbox bypass (deployment-gated, people only).
        assert_eq!(
            production_route_gate(prod, Some("staging"), "POST", "people/payroll", false),
            Ok(ProductionRouteGate::Allowed)
        );
        assert_eq!(
            production_route_gate(prod, Some("production"), "POST", "people/payroll", false),
            Err(FeatureAvailabilityError::STATUTORY_PAYROLL)
        );
        assert_eq!(
            production_route_gate(prod, None, "POST", "people/pay-groups", false),
            Err(FeatureAvailabilityError::STATUTORY_PAYROLL)
        );
        assert_eq!(
            production_route_gate(prod, Some("staging"), "POST", "people/engagements", false),
            Ok(ProductionRouteGate::NeedsEnabledModules(vec![
                "people_payroll"
            ]))
        );
        for destination in [
            "feature-catalogue",
            "legal",
            "legal/anything",
            "pos/sale/reverse_room_charge",
        ] {
            assert_eq!(
                production_route_gate(prod, None, "POST", destination, false),
                Ok(ProductionRouteGate::Allowed),
                "{destination}"
            );
        }
        assert_eq!(
            production_route_gate(prod, None, "POST", "pos/sale/other", false),
            Ok(ProductionRouteGate::NeedsEnabledModules(vec!["pos"]))
        );
        for destination in ["finance/engines", "finance/group"] {
            assert_eq!(
                production_route_gate(prod, None, "POST", destination, false),
                Err(FeatureAvailabilityError::ADVANCED_FINANCE),
                "{destination}"
            );
        }
        assert_eq!(
            production_route_gate(prod, None, "POST", "finance", false),
            Ok(ProductionRouteGate::NeedsEnabledModules(vec!["finance"]))
        );
        // People sub-owner routing.
        for (second, owner) in [
            ("organization", "organization"),
            ("templates", "organization"),
            ("directory", "identity_access"),
            ("directory-operations", "identity_access"),
            ("access", "identity_access"),
            ("lifecycle", "people_payroll"),
            ("people", "people_payroll"),
            ("compensation", "people_payroll"),
            ("time-entries", "people_payroll"),
            ("roster", "people_payroll"),
        ] {
            assert_eq!(
                production_route_gate(prod, None, "POST", &format!("people/{second}"), false),
                Ok(ProductionRouteGate::NeedsEnabledModules(vec![owner])),
                "{second}"
            );
        }
        // Unknown people sub-route and unknown roots are outside the pilot.
        for destination in [
            "people",
            "people/unknown",
            "support",
            "projects",
            "nope/x",
            "",
        ] {
            assert_eq!(
                production_route_gate(prod, None, "POST", destination, false),
                Err(FeatureAvailabilityError::OUTSIDE_PILOT_COMMAND),
                "{destination:?}"
            );
        }
        // No-module exempt roots pass without an enabled read.
        for root in [
            "ai-providers",
            "assistant",
            "business-readiness",
            "companies",
            "navigation",
            "page-layouts",
        ] {
            assert_eq!(
                production_route_gate(prod, None, "POST", root, false),
                Ok(ProductionRouteGate::Allowed),
                "{root}"
            );
        }
        // Multi-module and release-filtered mappings.
        assert_eq!(
            production_route_gate(prod, None, "POST", "hospitality-tax-documents", false),
            Ok(ProductionRouteGate::NeedsEnabledModules(vec!["pos", "pms"]))
        );
        assert_eq!(
            production_route_gate(prod, None, "POST", "commerce", false),
            Ok(ProductionRouteGate::NeedsEnabledModules(vec![
                "procurement",
                "inventory"
            ]))
        );
        assert_eq!(
            production_route_gate(prod, None, "POST", "customers", false),
            Err(FeatureAvailabilityError::OUTSIDE_PILOT_COMMAND)
        );
    }

    #[test]
    fn route_assert_requires_an_enabled_row() {
        assert_eq!(
            assert_production_feature_route_with(
                Some("production"),
                None,
                "POST",
                "pos",
                false,
                true
            ),
            Ok(())
        );
        assert_eq!(
            assert_production_feature_route_with(
                Some("production"),
                None,
                "POST",
                "pos",
                false,
                false
            ),
            Err(FeatureAvailabilityError::NOT_ACTIVATED)
        );
        assert_eq!(
            FeatureAvailabilityError::NOT_ACTIVATED.message,
            "This company has not activated this workflow for the pilot"
        );
    }

    #[test]
    fn module_enabled_matrix_and_oasis_branch() {
        let prod = Some("production");
        // Non-production always passes (non-oasis path).
        assert_eq!(
            assert_production_module_enabled_with(None, "agent", false, false),
            Ok(())
        );
        // Engineering bypass needs applies(): registry module or capability section.
        assert_eq!(
            assert_production_module_enabled_with(prod, "agent", true, false),
            Ok(())
        );
        assert_eq!(
            assert_production_module_enabled_with(prod, "invoices", true, false),
            Ok(())
        );
        assert_eq!(
            assert_production_module_enabled_with(prod, "invoices", false, false),
            Err(FeatureAvailabilityError::OUTSIDE_RELEASE_SCOPES)
        );
        assert_eq!(
            assert_production_module_enabled_with(prod, "agent", false, true),
            Err(FeatureAvailabilityError::OUTSIDE_RELEASE_SCOPES)
        );
        assert_eq!(
            assert_production_module_enabled_with(prod, "legal", false, true),
            Ok(())
        );
        assert_eq!(
            assert_production_module_enabled_with(prod, "legal", false, false),
            Err(FeatureAvailabilityError::NOT_ACTIVATED)
        );
        // Oasis sales branch precedes the production check and ignores engineering.
        assert_eq!(
            assert_production_module_enabled_with_oasis(None, "sales", true, false, true),
            Ok(())
        );
        assert_eq!(
            assert_production_module_enabled_with_oasis(prod, "sales", true, true, false),
            Err(FeatureAvailabilityError::SALES_DEMO_PILOT)
        );
        assert_eq!(
            FeatureAvailabilityError::SALES_DEMO_PILOT.message,
            "This Company has not activated the Sales demo pilot"
        );
        // Without oasis, sales is a non-release module.
        assert_eq!(
            assert_production_module_enabled_with_oasis(prod, "sales", false, false, true),
            Err(FeatureAvailabilityError::OUTSIDE_RELEASE_SCOPES)
        );
    }

    #[test]
    fn oasis_env_matrix() {
        let env = |pairs: &[(&str, &str)]| {
            let owned: Vec<(String, String)> = pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect();
            move |name: &str| {
                owned
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
            }
        };
        let staging = [
            ("ERPX_OASIS_DEMO_STAGING", "1"),
            ("ERPX_ENVIRONMENT", "staging"),
            ("ERPX_PRODUCT_ENVIRONMENT", "staging"),
        ];
        assert!(oasis_demo_staging_enabled_with(&env(&staging)));
        for missing in 0..staging.len() {
            let partial: Vec<(&str, &str)> = staging
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != missing)
                .map(|(_, pair)| *pair)
                .collect();
            assert!(
                !oasis_demo_staging_enabled_with(&env(&partial)),
                "missing {}",
                staging[missing].0
            );
        }
        assert!(!oasis_demo_staging_enabled_with(&env(&[])));
    }

    #[test]
    fn enabled_modules_engineering_and_filtering() {
        let all = enabled_production_modules_with(true, &[]);
        assert_eq!(all.len(), MODULE_REGISTRY_IDS.len());
        assert_eq!(all.first().map(String::as_str), Some("brand"));
        assert_eq!(all.last().map(String::as_str), Some("manage_erpx"));
        // Non-engineering: release filter, dedup, first-occurrence order.
        assert_eq!(
            enabled_production_modules_with(
                false,
                &["pms", "agent", "legal", "pms", "nope", "finance", "legal"]
            ),
            vec!["pms", "legal", "finance"]
        );
        assert!(enabled_production_modules_with(false, &[]).is_empty());
    }

    #[test]
    fn capability_section_membership() {
        // Capability sections from module-registry.json (brand drafts vs
        // feature sections; invoices is a capability section id).
        assert!(is_registered_engineering_feature("feature-draft-workspace"));
        assert!(is_registered_engineering_feature("invoices"));
        assert!(!is_registered_engineering_feature("drafts"));
        assert!(!is_registered_engineering_feature("nope"));
        assert!(engineering_applies("invoices"));
        assert!(engineering_applies("pms"));
        assert!(!engineering_applies("nope"));
    }
}
