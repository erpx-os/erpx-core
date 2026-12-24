//! Real connection-bound implementations of the six account-switcher
//! launcher ports declared in `account_switcher_launcher`, mirroring the
//! retained TS wiring (`adapters/product-launcher.ts`,
//! `adapters/admin-launcher.ts`) over owner authorities:
//!
//! - Purchase facts: Commercial `readCompanyPurchaseFacts` snapshot
//!   (owner-planned `purchase.facts` SELECT, executed here verbatim)
//!   plus the pure `purchasedCapability` rules from commercial
//!   `domain/packages.ts` ported below.
//! - Module access: identity `accountWorkModuleAccess` — the
//!   `loadIamAuthority` re-read through the identity control-read plan
//!   (`pc_iam_authority_company`/`_platform`), `effectiveWorkModules`
//!   via the identity work-module catalogue, `betaAccess` via
//!   `pc_beta_access_policy`, and the legacy-module compatibility
//!   presentation additions.
//! - Readiness: PMS `assertProductionModuleEnabled` order (oasis sales
//!   pilot → engineering attestation → release scope → active rollout
//!   row) with the PMS-planned rollout predicate.
//! - Startup entries: each TS `*ProductEntry` gate sequence — scope
//!   gates, the IAM load, purchased-history capabilities, the owner
//!   planned row (Finance kinds through the finance read registry;
//!   people/inventory/manufacturing/pos rows as the equivalent current
//!   -assignment segment on this connection), and the TS presentation
//!   predicates. Scheduled-feature segments embedded in the owner
//!   planned SQL are not repeated here: `choose_landing` already gates
//!   every startup landing on the readiness port for the same modules.
//! - Admin availability: identity `adminWorkspaceAvailabilityReader`
//!   re-derived inside the Holding unit (actor-scope plan, company
//!   authority plan, administration destinations with per-owner
//!   readiness). The management leg's platform-context user check is
//!   covered by the unit's verified Control session for the same user.
//! - Product catalogue: platform product definitions, work-projection
//!   `productOfficeLanding` over the destination registry, commercial
//!   `productEntryCapability`, startup landing constants, development
//!   admission deferral, and `holdingFrontUiUrl` (public profile).
//!
//! Every port runs on the caller's Holding connection inside its
//! transaction; none opens a pool or transaction of its own.
use super::account_switcher_launcher::{
    LauncherAdminContext, LauncherAssignmentRef, LauncherLandingContext, LauncherModuleAccess,
    LauncherProductDefinition, LauncherPurchaseFacts, LauncherStartupFact, LauncherStartupScope,
    StartupEntryKind, SwitcherAdminAvailabilityPort, SwitcherLauncherProductsPort,
    SwitcherModuleAccessPort, SwitcherPurchaseFactsPort, SwitcherReadinessPort,
    SwitcherStartupEntriesPort, plan_args, positional_sql,
};
use crate::domain::account_switcher::{
    AdminWorkspaceKind, AdminWorkspaceTarget, admin_target_allowed, form_encode,
};
use erpx_identity_access_server::public::control_read_plan::plan as identity_plan;
use erpx_identity_access_server::public::effective_authority::effective_authority_permissions;
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, permission_catalog, permission_for_roles,
};
use erpx_identity_access_server::public::work_admission::work_module_catalog;
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

fn persistence() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_SWITCHER_UNAVAILABLE",
        "The account switcher is temporarily unavailable.",
    )
}

fn text_of<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

fn int_of(value: &Value, field: &str) -> Option<i64> {
    value.get(field).and_then(Value::as_i64)
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(encoded)) => {
            serde_json::from_str::<Vec<String>>(encoded).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Execute one identity control-read plan on this connection.
async fn planned_first(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Option<sqlx::postgres::PgRow>, BusinessError> {
    let planned = identity_plan(kind, values)?;
    sqlx::query_with(
        sqlx::AssertSqlSafe(positional_sql(planned.sql)),
        plan_args(&planned.values)?,
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| persistence())
}

/// Execute owner planned `?` SQL (Finance read registry) if registered;
/// an unregistered kind is a persistence failure, never a silent miss.
async fn finance_row_exists(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<bool, BusinessError> {
    let Some(statement) = erpx_finance_server::public::native_finance_read::read_statement(kind)
    else {
        return Err(persistence());
    };
    if statement.bind_count != values.len() {
        return Err(persistence());
    }
    let row = sqlx::query_with(
        sqlx::AssertSqlSafe(positional_sql(statement.sql)),
        plan_args(values)?,
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| persistence())?;
    Ok(row.is_some())
}

/// The `loadIamAuthority` snapshot the TS entry/access ports consume.
/// `Ok(None)` is the TS 401/403 denial (assignment skipped / entry
/// absent); structural failures propagate as persistence errors.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct IamAuthorityFacts {
    pub permissions: Vec<String>,
    pub role_revision: i64,
    pub identity_version: i64,
    pub hr_appointment_version: Option<i64>,
    pub emergency_until: Option<i64>,
}

pub(crate) async fn load_iam_authority(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    role: &str,
    session_id: Option<&str>,
    now: i64,
) -> Result<Option<IamAuthorityFacts>, BusinessError> {
    let kind = if company_id == "platform" {
        "pc_iam_authority_platform"
    } else {
        "pc_iam_authority_company"
    };
    let values = [
        json!(company_id),
        json!(user_id),
        json!(role),
        session_id.map(Value::from).unwrap_or(Value::Null),
        json!(now),
    ];
    let Some(row) = planned_first(connection, kind, &values).await? else {
        return Err(persistence());
    };
    let role_json: Option<Value> = row.try_get("role").map_err(|_| persistence())?;
    let member: Option<Value> = row.try_get("member").map_err(|_| persistence())?;
    let emergency: Option<Value> = row.try_get("emergency").map_err(|_| persistence())?;
    let hr_appointment: Option<Value> = row.try_get("hr_appointment").map_err(|_| persistence())?;
    // createIamAuthority denials, in retained order (403 -> skipped).
    let Some(role_json) = role_json.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    if let Some(member) = &member {
        if text_of(member, "status") != Some("active") {
            return Ok(None);
        }
        if text_of(member, "login_policy") == Some("directory")
            && (member.get("enabled").and_then(Value::as_bool) != Some(true)
                || text_of(member, "connection_status") != Some("active")
                || int_of(member, "observed_at").is_none_or(|observed| observed <= now - 300_000))
        {
            return Ok(None);
        }
    }
    let mut emergency_until = None;
    if member
        .as_ref()
        .is_some_and(|m| text_of(m, "login_policy") == Some("emergency"))
    {
        let elevation = emergency
            .as_ref()
            .filter(|value| !value.is_null())
            .and_then(|value| int_of(value, "expires_at"))
            .filter(|expires_at| *expires_at > now);
        let Some(expires_at) = elevation else {
            return Ok(None);
        };
        emergency_until = Some(expires_at);
    }
    let hr_version = if company_id == "platform" {
        None
    } else {
        hr_appointment
            .as_ref()
            .filter(|value| !value.is_null())
            .and_then(|value| int_of(value, "version"))
    };
    Ok(Some(IamAuthorityFacts {
        permissions: effective_authority_permissions(
            role,
            &string_list(role_json.get("permissions")),
            hr_version.is_some(),
        ),
        role_revision: int_of(&role_json, "revision").unwrap_or(0),
        identity_version: member
            .as_ref()
            .and_then(|m| int_of(m, "version"))
            .unwrap_or(0),
        hr_appointment_version: hr_version,
        emergency_until,
    }))
}

/// TS `betaAccess(write, companyId, empty headers)`: the header-driven
/// destination refusal cannot fire, so this is the policy row probe.
pub(crate) async fn beta_enabled(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<bool, BusinessError> {
    Ok(
        planned_first(connection, "pc_beta_access_policy", &[json!(company_id)])
            .await?
            .is_some(),
    )
}

/// TS `hasPermission` over the identity permission catalogue.
pub(crate) fn has_permission(
    permissions: &[String],
    scope: Option<&str>,
    identity_present: bool,
    permission: &str,
) -> bool {
    let Ok(catalogue) = permission_catalog() else {
        return false;
    };
    let Some(definition) = catalogue.definition(permission) else {
        return false;
    };
    if definition.availability != PermissionAvailability::Live {
        return false;
    }
    if let Some(scope) = scope.filter(|value| !value.is_empty())
        && let Some(permitted) = &definition.permitted_scopes
        && !permitted.iter().any(|allowed| allowed == scope)
    {
        return false;
    }
    if definition.identity_based {
        return identity_present;
    }
    permissions.iter().any(|granted| granted == permission)
}

fn has_any(
    permissions: &[String],
    scope: Option<&str>,
    identity_present: bool,
    wanted: &[&str],
) -> bool {
    wanted
        .iter()
        .any(|permission| has_permission(permissions, scope, identity_present, permission))
}

// ---------------------------------------------------------------------------
// Commercial purchase facts (domain/packages.ts port)
// ---------------------------------------------------------------------------

/// Exact retired `readCompanyPurchaseFacts` snapshot SELECT (commercial
/// owner-read `purchase.facts`); the owner plans the bytes, this caller
/// executes them on its own Holding unit.
const SQL_PURCHASE_FACTS: &str = concat!(
    "SELECT COALESCE((SELECT jsonb_agg(to_jsonb(g) ORDER BY package_id) FROM company_package_grants g WHERE company_id=?),'[]'::jsonb) grants, ",
    "COALESCE((SELECT jsonb_agg(to_jsonb(h) ORDER BY package_id,package_version) FROM company_package_history_rights h WHERE company_id=?),'[]'::jsonb) history"
);

const FOUNDATION: &[&str] = &[
    "foundation.identity",
    "foundation.organization",
    "foundation.files",
    "foundation.audit",
    "foundation.approvals",
    "foundation.notifications",
];

/// `(product_id, visible, included)` base packages, commercial
/// `domain/packages.ts` order.
const BASE_PACKAGES: &[(&str, &[&str], &[&str])] = &[
    (
        "apps",
        &[
            "work.today",
            "work.actions",
            "work.calendar",
            "work.handbook",
        ],
        &[],
    ),
    (
        "pos",
        &["pos.sales", "pos.payments", "pos.refunds", "pos.shifts"],
        &["inventory.stock-core", "finance.pos-posting"],
    ),
    (
        "pms",
        &[
            "pms.reservations",
            "pms.front-desk",
            "pms.rooms",
            "pms.housekeeping",
            "pms.guest-accounts",
            "pms.night-audit",
        ],
        &["inventory.stock-core", "finance.hotel-posting"],
    ),
    (
        "finance",
        &[
            "finance.accounting",
            "finance.receivables",
            "finance.payables",
            "finance.banking",
            "finance.tax",
            "finance.close",
        ],
        &[],
    ),
    ("people", &["people.directory", "people.lifecycle"], &[]),
    (
        "sales",
        &[
            "sales.crm",
            "sales.customers",
            "sales.quotes",
            "sales.orders",
        ],
        &["inventory.stock-core", "finance.sales-posting"],
    ),
    (
        "supply",
        &[
            "supply.purchasing",
            "supply.receiving",
            "supply.stock",
            "supply.transfers",
            "supply.counts",
        ],
        &["finance.inventory-valuation"],
    ),
    (
        "assets",
        &[
            "assets.register",
            "assets.custody",
            "assets.maintenance",
            "assets.downtime",
        ],
        &["finance.asset-recognition", "finance.asset-disposal"],
    ),
    (
        "projects",
        &[
            "projects.wbs",
            "projects.tasks",
            "projects.board",
            "projects.time",
            "projects.handover",
        ],
        &["people.worker-reference"],
    ),
    (
        "recruit",
        &[
            "recruit.positions",
            "recruit.candidates",
            "recruit.applications",
            "recruit.offers",
        ],
        &[],
    ),
    (
        "learn",
        &[
            "learn.courses",
            "learn.assignments",
            "learn.results",
            "learn.certificates",
        ],
        &["people.learner-reference"],
    ),
    (
        "support",
        &[
            "support.tickets",
            "support.sla",
            "support.incidents",
            "support.evidence",
        ],
        &[],
    ),
    (
        "service",
        &[
            "service.agreements",
            "service.orders",
            "service.dispatch",
            "service.visits",
            "service.billing",
        ],
        &["support.source-ticket", "finance.service-invoice"],
    ),
    (
        "legal",
        &[
            "legal.contracts",
            "legal.documents",
            "legal.matters",
            "legal.obligations",
            "legal.access",
        ],
        &[],
    ),
    (
        "manufacturing",
        &[
            "manufacturing.bom",
            "manufacturing.materials",
            "manufacturing.execution",
            "manufacturing.quality",
            "manufacturing.costs",
        ],
        &[
            "planning.basic",
            "quality.production",
            "inventory.stock-core",
            "finance.production-costing",
        ],
    ),
];

/// `(package_id, product_id, visible)` addon packages.
const ADDON_PACKAGES: &[(&str, &str, &[&str])] = &[
    ("work-social", "apps", &["work.social"]),
    ("work-messages", "apps", &["work.messages"]),
    ("work-routines", "apps", &["work.advanced-routines"]),
    ("pos-restaurant", "pos", &["pos.restaurant", "pos.kitchen"]),
    ("pos-hotel-charge", "pos", &["pos.hotel-charge"]),
    ("pms-minibar-linen", "pms", &["pms.minibar", "pms.linen"]),
    ("finance-advanced", "finance", &["finance.advanced"]),
    ("people-workforce", "people", &["people.workforce"]),
    ("people-payroll", "people", &["people.payroll"]),
    ("people-expenses", "people", &["people.expenses"]),
    ("people-performance", "people", &["people.performance"]),
    ("people-benefits", "people", &["people.benefits"]),
    ("sales-marketing", "sales", &["sales.marketing"]),
    ("sales-ecommerce", "sales", &["sales.ecommerce"]),
    ("sales-portal", "sales", &["sales.portal"]),
    ("supply-quality", "supply", &["supply.quality"]),
    ("supply-advanced", "supply", &["supply.advanced-inventory"]),
    ("assets-preventive", "assets", &["assets.preventive"]),
    ("assets-parts-costs", "assets", &["assets.parts-costs"]),
    ("projects-costs", "projects", &["projects.costs"]),
    ("support-portal", "support", &["support.portal"]),
    ("service-parts-assets", "service", &["service.parts-assets"]),
    (
        "manufacturing-mrp",
        "manufacturing",
        &["planning.advanced-mrp"],
    ),
];

#[derive(Clone, Debug, Eq, PartialEq)]
struct PackageDefinition {
    visible: &'static [&'static str],
    included: Vec<&'static str>,
    dependencies: Vec<&'static str>,
}

fn package_definition(id: &str, version: i64) -> Option<PackageDefinition> {
    if version != 1 {
        return None;
    }
    for (product_id, visible, included) in BASE_PACKAGES {
        let package_id = if *product_id == "apps" {
            "work"
        } else {
            product_id
        };
        if package_id == id {
            let mut all_included: Vec<&'static str> = FOUNDATION.to_vec();
            all_included.extend(included.iter().copied());
            return Some(PackageDefinition {
                visible,
                included: all_included,
                dependencies: Vec::new(),
            });
        }
    }
    for (package_id, product_id, visible) in ADDON_PACKAGES {
        if *package_id == id {
            return Some(PackageDefinition {
                visible,
                included: Vec::new(),
                dependencies: vec![if *product_id == "apps" {
                    "work"
                } else {
                    product_id
                }],
            });
        }
    }
    None
}

fn known_capabilities() -> BTreeSet<&'static str> {
    let mut caps = BTreeSet::new();
    for (_, visible, included) in BASE_PACKAGES {
        caps.extend(visible.iter().copied());
        caps.extend(included.iter().copied());
    }
    caps.extend(FOUNDATION.iter().copied());
    for (_, _, visible) in ADDON_PACKAGES {
        caps.extend(visible.iter().copied());
    }
    caps
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PurchaseGrant {
    package_id: String,
    package_version: i64,
    state: String,
    starts_at: i64,
    ends_at: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PurchaseHistoryRight {
    package_id: String,
    package_version: i64,
    source_grant_version: i64,
    source_event_id: String,
    retained_at: i64,
}

fn definition_has(definition: &PackageDefinition, capability: &str) -> bool {
    definition.visible.contains(&capability) || definition.included.contains(&capability)
}

/// TS `purchasedCapability(...).allowed` for one purpose.
fn purchased_capability_allowed(
    grants: &[PurchaseGrant],
    history: &[PurchaseHistoryRight],
    capability: &str,
    purpose: &str,
    now: i64,
) -> bool {
    let scoped: Vec<&PurchaseGrant> = grants
        .iter()
        .filter(|grant| grant.starts_at <= now)
        .collect();
    if purpose == "history" {
        let retained: Vec<&PurchaseHistoryRight> = history
            .iter()
            .filter(|right| {
                right.retained_at <= now
                    && (0..=9_007_199_254_740_991).contains(&right.retained_at)
                    && right.source_grant_version > 0
                    && !right.source_event_id.is_empty()
            })
            .collect();
        let has_definition =
            |package_id: &str, version: i64| package_definition(package_id, version).is_some();
        let parent_present = |dependency: &str| {
            scoped
                .iter()
                .filter(|grant| grant.state != "inactive")
                .any(|grant| {
                    grant.package_id == dependency
                        && has_definition(&grant.package_id, grant.package_version)
                })
                || retained.iter().any(|right| {
                    right.package_id == dependency
                        && has_definition(&right.package_id, right.package_version)
                })
        };
        let mut sources: Vec<(&str, i64)> = scoped
            .iter()
            .filter(|grant| grant.state != "inactive")
            .map(|grant| (grant.package_id.as_str(), grant.package_version))
            .collect();
        sources.extend(
            retained
                .iter()
                .map(|right| (right.package_id.as_str(), right.package_version)),
        );
        return sources.iter().any(|(package_id, version)| {
            let Some(definition) = package_definition(package_id, *version) else {
                return false;
            };
            definition_has(&definition, capability)
                && definition
                    .dependencies
                    .iter()
                    .all(|dep| parent_present(dep))
        });
    }
    let usable = |grant: &PurchaseGrant| {
        grant.state == "active" && grant.ends_at.is_none_or(|ends_at| ends_at > now)
    };
    scoped
        .iter()
        .filter(|grant| {
            package_definition(&grant.package_id, grant.package_version)
                .is_some_and(|definition| definition_has(&definition, capability))
        })
        .any(|grant| {
            if purpose == "new-work" && !usable(grant) {
                return false;
            }
            if grant.state == "inactive" {
                return false;
            }
            let definition = package_definition(&grant.package_id, grant.package_version)
                .expect("filtered above");
            definition.dependencies.iter().all(|dependency| {
                scoped.iter().any(|parent| {
                    parent.package_id == *dependency
                        && package_definition(&parent.package_id, parent.package_version).is_some()
                        && (if purpose == "new-work" {
                            usable(parent)
                        } else {
                            parent.state != "inactive"
                        })
                })
            })
        })
}

async fn read_purchase_rows(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<(Vec<PurchaseGrant>, Vec<PurchaseHistoryRight>), BusinessError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(positional_sql(SQL_PURCHASE_FACTS)))
        .bind(company_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| persistence())
        .and_then(|row| row.ok_or_else(persistence))?;
    let grants_json: Value = row.try_get("grants").map_err(|_| persistence())?;
    let history_json: Value = row.try_get("history").map_err(|_| persistence())?;
    let mut grants = Vec::new();
    for item in grants_json.as_array().cloned().unwrap_or_default() {
        if item.get("company_id").and_then(Value::as_str) != Some(company_id) {
            continue;
        }
        grants.push(PurchaseGrant {
            package_id: item
                .get("package_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            package_version: item
                .get("package_version")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            state: item
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            starts_at: item.get("starts_at").and_then(Value::as_i64).unwrap_or(0),
            ends_at: item.get("ends_at").and_then(Value::as_i64),
        });
    }
    let mut history = Vec::new();
    for item in history_json.as_array().cloned().unwrap_or_default() {
        if item.get("company_id").and_then(Value::as_str) != Some(company_id) {
            continue;
        }
        history.push(PurchaseHistoryRight {
            package_id: item
                .get("package_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            package_version: item
                .get("package_version")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            source_grant_version: item
                .get("source_grant_version")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            source_event_id: item
                .get("source_event_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            retained_at: item.get("retained_at").and_then(Value::as_i64).unwrap_or(0),
        });
    }
    Ok((grants, history))
}

fn launcher_purchase_facts(
    grants: &[PurchaseGrant],
    history: &[PurchaseHistoryRight],
    now: i64,
) -> LauncherPurchaseFacts {
    let mut visible_products = Vec::new();
    for (product_id, visible, _) in BASE_PACKAGES {
        if visible.iter().any(|capability| {
            purchased_capability_allowed(grants, history, capability, "history", now)
        }) {
            visible_products.push((*product_id).to_owned());
        }
    }
    let mut capability_purposes = BTreeMap::new();
    for capability in known_capabilities() {
        for purpose in ["new-work", "settle-existing", "history"] {
            if purchased_capability_allowed(grants, history, capability, purpose, now) {
                capability_purposes.insert(capability.to_owned(), purpose.to_owned());
                break;
            }
        }
    }
    LauncherPurchaseFacts {
        visible_products,
        capability_purposes,
    }
}

/// Real purchase-facts read: Commercial snapshot + pure purpose rules.
pub struct PgSwitcherPurchaseFactsPort;

impl SwitcherPurchaseFactsPort for PgSwitcherPurchaseFactsPort {
    fn purchase_facts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _holding_id: &'a str,
        company_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, LauncherPurchaseFacts, BusinessError> {
        Box::pin(async move {
            let (grants, history) = read_purchase_rows(connection, company_id).await?;
            Ok(launcher_purchase_facts(&grants, &history, now))
        })
    }
}

async fn purchased_history(
    connection: &mut PgConnection,
    company_id: &str,
    capabilities: &[&str],
    now: i64,
) -> Result<bool, BusinessError> {
    let (grants, history) = read_purchase_rows(connection, company_id).await?;
    Ok(capabilities.iter().all(|capability| {
        purchased_capability_allowed(&grants, &history, capability, "history", now)
    }))
}

// ---------------------------------------------------------------------------
// Module access (identity accountWorkModuleAccess port)
// ---------------------------------------------------------------------------

/// TS `legacyModuleCompatibility` presentation additions for one actor.
fn legacy_compatibility_modules(
    permissions: &[String],
    assignment_scope: &str,
    effective_modules: &[String],
) -> Vec<String> {
    let can =
        |permission: &str| has_permission(permissions, Some(assignment_scope), true, permission);
    let mut extra = Vec::new();
    let mut record = |label: &str, owners: &[&str]| {
        if effective_modules.iter().any(|module| module == label) && !owners.is_empty() {
            extra.extend(owners.iter().map(|owner| (*owner).to_owned()));
        }
    };
    record(
        "iam",
        if can("iam.read") {
            &["identity_access"]
        } else {
            &[][..]
        },
    );
    record(
        "people",
        if can("module.people_payroll.read") {
            &["people_payroll"]
        } else {
            &[][..]
        },
    );
    if effective_modules.iter().any(|module| module == "commerce") && can("commerce.read") {
        let mut owners: Vec<&str> = Vec::new();
        if can("module.sales.read") && can("commerce.sales") {
            owners.push("sales");
        }
        if can("module.procurement.read") && can("commerce.purchase") {
            owners.push("procurement");
        }
        if can("module.inventory.read") && can("inventory.read") {
            owners.push("inventory");
        }
        extra.extend(owners.iter().map(|owner| (*owner).to_owned()));
    }
    extra
}

/// Real module-access read: IAM authority load + effective modules +
/// legacy presentation compatibility + beta policy.
pub struct PgSwitcherModuleAccessPort;

impl SwitcherModuleAccessPort for PgSwitcherModuleAccessPort {
    fn module_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _holding_id: &'a str,
        company_id: &'a str,
        assignment: &'a LauncherAssignmentRef,
        user_id: &'a str,
        session_id: Option<&'a str>,
        now: i64,
    ) -> PgWorkFuture<'a, Option<LauncherModuleAccess>, BusinessError> {
        Box::pin(async move {
            let Some(authority) = load_iam_authority(
                connection,
                company_id,
                user_id,
                &assignment.role,
                session_id,
                now,
            )
            .await?
            else {
                return Ok(None);
            };
            let beta = beta_enabled(connection, company_id).await?;
            let catalogue = work_module_catalog().map_err(|_| persistence())?;
            let effective = catalogue.effective_modules(
                &assignment.role,
                &assignment.modules,
                &authority.permissions,
                beta,
            );
            let mut presentation = effective.clone();
            if !beta {
                for module in legacy_compatibility_modules(
                    &authority.permissions,
                    &assignment.scope_kind,
                    &effective,
                ) {
                    if !presentation.contains(&module) {
                        presentation.push(module);
                    }
                }
            }
            Ok(Some(LauncherModuleAccess {
                presentation_modules: presentation,
                permissions: Some(authority.permissions),
                beta,
            }))
        })
    }
}

// ---------------------------------------------------------------------------
// Production readiness (PMS assertProductionModuleEnabled port)
// ---------------------------------------------------------------------------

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
    "catalogue",
];

fn is_release_module(module_id: &str) -> bool {
    PILOT_MODULE_IDS.contains(&module_id) || module_id == "legal"
}

fn capability_section_ids() -> &'static [String] {
    static IDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        let value: Value = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/module-registry.json"
        ))
        .expect("module registry JSON must be valid");
        let mut ids = Vec::new();
        if let Some(modules) = value.as_array() {
            for module in modules {
                if let Some(sections) = module.get("sections").and_then(Value::as_array) {
                    for section in sections {
                        if section.get("capability").and_then(Value::as_bool) == Some(true)
                            && let Some(id) = section.get("id").and_then(Value::as_str)
                        {
                            ids.push(id.to_owned());
                        }
                    }
                }
            }
        }
        ids
    })
}

fn engineering_applies(module_id: &str) -> bool {
    MODULE_REGISTRY_IDS.contains(&module_id)
        || capability_section_ids().iter().any(|id| id == module_id)
}

fn release_artifact_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| {
                value
                    .get("softwareVersion")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn oasis_demo_staging_enabled() -> bool {
    env("ERPX_OASIS_DEMO_STAGING").as_deref() == Some("1")
        && env("ERPX_ENVIRONMENT").as_deref() == Some("staging")
        && env("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("staging")
}

/// Isolated-engineering attestation probe. The full TS predicate also
/// binds the captured attestation fingerprint/version/manifest from
/// the gateway-local seal; the native service process carries no such
/// seal, so outside the exact simulation profile this is `FALSE`,
/// and inside it the enabled attestation row for the run decides.
async fn engineering_verified(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<bool, BusinessError> {
    let Some(run) = env("ERPX_ENGINEERING_VERIFICATION_RUN") else {
        return Ok(false);
    };
    let profile = run.chars().count() == 12
        && run.bytes().all(|byte| byte.is_ascii_hexdigit())
        && env("ERPX_ENVIRONMENT").as_deref() == Some("local")
        && env("ERPX_BROWSER_SIMULATION_PORT").as_deref() == Some("3104")
        && (env("PORT").as_deref() == Some("3104")
            || (env("NODE_ENV").as_deref() == Some("production")
                && env("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("development")
                && env("PORT").as_deref() == Some("3213")
                && env("ERPX_APP_ID").as_deref() == Some("service")
                && env("ERPX_APP_PORT").as_deref() == Some("3213")
                && env("HOSTNAME").as_deref() == Some("127.0.0.1")));
    if !profile {
        return Ok(false);
    }
    let row = sqlx::query(
        "SELECT 1 FROM engineering_verification_contexts WHERE company_id=$1 AND run_id=$2 \
         AND enabled AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
    )
    .bind(company_id)
    .bind(&run)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| persistence())?;
    Ok(row.is_some())
}

async fn rollout_module_active(
    connection: &mut PgConnection,
    company_id: &str,
    module_id: &str,
) -> Result<bool, BusinessError> {
    let predicate = if release_artifact_version() == "unbuilt" {
        ROLLOUT_ACTIVE_UNBUILT.to_owned()
    } else {
        ROLLOUT_ACTIVE.replace("__PMS_RELEASE__", release_artifact_version())
    };
    let sql = format!(
        "SELECT 1 FROM company_feature_rollouts f WHERE company_id=$1 AND module_id=$2 AND {predicate}"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company_id)
        .bind(module_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| persistence())?;
    Ok(row.is_some())
}

/// TS `assertProductionModuleEnabled` mapped to the launcher's
/// boolean port: `FEATURE_COMING_SOON` decisions are `false`.
pub(crate) async fn production_module_enabled(
    connection: &mut PgConnection,
    company_id: &str,
    module_id: &str,
) -> Result<bool, BusinessError> {
    if module_id == "sales" && oasis_demo_staging_enabled() {
        return rollout_module_active(connection, company_id, module_id).await;
    }
    if env("NODE_ENV").as_deref() != Some("production") {
        return Ok(true);
    }
    if engineering_applies(module_id) && engineering_verified(connection, company_id).await? {
        return Ok(true);
    }
    if !is_release_module(module_id) {
        return Ok(false);
    }
    rollout_module_active(connection, company_id, module_id).await
}

/// PMS-planned rollout-active predicates (native_read_dynamic_sql),
/// executed verbatim on the caller connection.
const ROLLOUT_ACTIVE: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)"#;
const ROLLOUT_ACTIVE_UNBUILT: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)"#;

/// Real production-readiness read (PMS feature availability order).
pub struct PgSwitcherReadinessPort;

impl SwitcherReadinessPort for PgSwitcherReadinessPort {
    fn module_ready<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _holding_id: &'a str,
        company_id: &'a str,
        module_id: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            production_module_enabled(connection, company_id, module_id)
                .await
                .map_err(erpx_platform_runtime_server::public::postgres::PgTransactionError::from)
        })
    }
}

// ---------------------------------------------------------------------------
// Startup entries (*ProductEntry ports)
// ---------------------------------------------------------------------------

fn history_fact() -> Option<LauncherStartupFact> {
    Some(LauncherStartupFact {
        purchase_purpose: "history".to_owned(),
    })
}

fn effective_modules(
    assignment: &LauncherAssignmentRef,
    permissions: &[String],
    beta: bool,
) -> Result<Vec<String>, BusinessError> {
    Ok(work_module_catalog()
        .map_err(|_| persistence())?
        .effective_modules(&assignment.role, &assignment.modules, permissions, beta))
}

/// Current exact assignment on this connection (the assignment segment
/// of the owner planned entry reads, without their scheduled-feature
/// fragments; the launcher's readiness gate covers those modules).
async fn current_assignment_exists(
    connection: &mut PgConnection,
    company_id: &str,
    assignment: &LauncherAssignmentRef,
    scope: &LauncherStartupScope,
) -> Result<bool, BusinessError> {
    let row = sqlx::query(
        "SELECT 1 FROM assignments a WHERE a.id=$1 AND a.user_id=$2 AND a.role=$3 \
         AND a.company_id=$4 AND a.version=$5 \
         AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=$6 \
           OR a.scope_kind='department' AND a.scope_node_id=$7)",
    )
    .bind(&assignment.id)
    .bind(&scope.user_id)
    .bind(&assignment.role)
    .bind(company_id)
    .bind(assignment.version)
    .bind(&scope.branch_id)
    .bind(&scope.department_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| persistence())?;
    Ok(row.is_some())
}

/// TS `assignmentReadSql` segment: current assignment also allowing
/// one named permission through its published role.
async fn assignment_permission_exists(
    connection: &mut PgConnection,
    company_id: &str,
    assignment: &LauncherAssignmentRef,
    scope: &LauncherStartupScope,
    permission: &str,
) -> Result<bool, BusinessError> {
    let row = sqlx::query(
        "SELECT 1 FROM assignments a WHERE a.id=$1 AND a.user_id=$2 AND a.role=$3 \
         AND a.company_id=$4 \
         AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND iam_role_allows(a.role,a.company_id,$5) \
         AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=$6 \
           OR a.scope_kind='department' AND a.scope_node_id=$7)",
    )
    .bind(&assignment.id)
    .bind(&scope.user_id)
    .bind(&assignment.role)
    .bind(company_id)
    .bind(permission)
    .bind(&scope.branch_id)
    .bind(&scope.department_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| persistence())?;
    Ok(row.is_some())
}

fn finance_entry_values(
    company_id: &str,
    assignment: &LauncherAssignmentRef,
    scope: &LauncherStartupScope,
    targets: &[Value],
) -> Vec<Value> {
    let session = scope
        .session_id
        .as_deref()
        .map(Value::from)
        .unwrap_or(Value::Null);
    let mut values = vec![
        json!(company_id),
        json!(assignment.id),
        json!(scope.user_id),
        json!(assignment.role),
        json!(assignment.version),
        json!(assignment.id),
        json!(scope.user_id),
        json!(assignment.role),
        session,
    ];
    values.extend(targets.iter().cloned());
    values
}

fn assets_entry_values(
    company_id: &str,
    assignment: &LauncherAssignmentRef,
    scope: &LauncherStartupScope,
) -> Vec<Value> {
    vec![
        json!(company_id),
        json!(assignment.id),
        json!(scope.user_id),
        json!(assignment.role),
        json!(assignment.version),
        json!(assignment.id),
        json!(scope.user_id),
        json!(assignment.role),
        Value::Null,
        Value::Null,
    ]
}

fn expense_presentation_allowed(modules: &[String], permissions: &[String]) -> bool {
    modules.iter().any(|module| module == "finance")
        && permissions
            .iter()
            .any(|permission| permission == "finance.read")
        && has_any(
            permissions,
            None,
            true,
            &["finance.write", "finance.approve"],
        )
}

fn payroll_presentation_allowed(modules: &[String], permissions: &[String]) -> bool {
    modules.iter().any(|module| module == "finance")
        && permissions
            .iter()
            .any(|permission| permission == "finance.approve")
}

fn people_financial_presentation_allowed(
    modules: &[String],
    permissions: &[String],
    expense: bool,
) -> bool {
    if !modules.iter().any(|module| module == "finance") {
        return false;
    }
    if expense {
        permissions
            .iter()
            .any(|permission| permission == "expense.pay")
            || (permissions
                .iter()
                .any(|permission| permission == "expense.read")
                && has_any(
                    permissions,
                    None,
                    true,
                    &["expense.prepare", "expense.approve"],
                ))
    } else {
        permissions
            .iter()
            .any(|permission| permission == "finance.pay")
            && permissions
                .iter()
                .any(|permission| permission == "payroll.payment.read")
    }
}

async fn startup_fact(
    connection: &mut PgConnection,
    company_id: &str,
    kind: StartupEntryKind,
    assignment: &LauncherAssignmentRef,
    scope: &LauncherStartupScope,
    now: i64,
) -> Result<Option<LauncherStartupFact>, BusinessError> {
    use StartupEntryKind as Kind;
    if assignment.version < 1 || scope.session_id.is_none() {
        return Ok(None);
    }
    let holding_only = matches!(
        kind,
        Kind::ExpensePostingPrerequisites
            | Kind::PayrollPostingPrerequisites
            | Kind::PeopleFinancialExpense
            | Kind::PeopleFinancialPayroll
            | Kind::AssetsFinancial
            | Kind::LearningWorkerStartup
            | Kind::ProjectWorkerStartup
            | Kind::ManufacturingPostingSetup
    );
    if holding_only && (scope.branch_id.is_some() || scope.department_id.is_some()) {
        return Ok(None);
    }
    if matches!(
        kind,
        Kind::PosStartup
            | Kind::ManufacturingInitialPhysicalStockCount
            | Kind::InitialPhysicalStockCount
    ) && scope.department_id.is_some()
    {
        return Ok(None);
    }
    let beta_checked = !matches!(
        kind,
        Kind::ManufacturingInitialPhysicalStockCount | Kind::InitialPhysicalStockCount
    );
    if beta_checked && beta_enabled(connection, company_id).await? {
        return Ok(None);
    }
    let Some(authority) = load_iam_authority(
        connection,
        company_id,
        &scope.user_id,
        &assignment.role,
        scope.session_id.as_deref(),
        now,
    )
    .await?
    else {
        return Ok(None);
    };
    let permissions = &authority.permissions;
    let present = match kind {
        Kind::ExpensePostingPrerequisites => {
            purchased_history(
                connection,
                company_id,
                &["people.directory", "people.expenses"],
                now,
            )
            .await?
                && finance_row_exists(
                    connection,
                    "finance_rd_expense_posting_prerequisites_product_entry",
                    &finance_entry_values(company_id, assignment, scope, &[]),
                )
                .await?
                && {
                    let modules = effective_modules(assignment, permissions, false)?;
                    expense_presentation_allowed(&modules, permissions)
                }
        }
        Kind::PayrollPostingPrerequisites => {
            purchased_history(
                connection,
                company_id,
                &["people.directory", "people.payroll"],
                now,
            )
            .await?
                && finance_row_exists(
                    connection,
                    "finance_rd_payroll_posting_prerequisites_product_entry",
                    &finance_entry_values(company_id, assignment, scope, &[]),
                )
                .await?
                && {
                    let modules = effective_modules(assignment, permissions, false)?;
                    payroll_presentation_allowed(&modules, permissions)
                }
        }
        Kind::PeopleFinancialExpense | Kind::PeopleFinancialPayroll => {
            let expense = kind == Kind::PeopleFinancialExpense;
            let capability = if expense {
                "people.expenses"
            } else {
                "people.payroll"
            };
            purchased_history(connection, company_id, &[capability], now).await?
                && {
                    let modules = effective_modules(assignment, permissions, false)?;
                    people_financial_presentation_allowed(&modules, permissions, expense)
                }
                && current_assignment_exists(connection, company_id, assignment, scope).await?
        }
        Kind::AssetsFinancial => {
            let (grants, history) = read_purchase_rows(connection, company_id).await?;
            let register =
                purchased_capability_allowed(&grants, &history, "assets.register", "history", now);
            let recognition = purchased_capability_allowed(
                &grants,
                &history,
                "finance.asset-recognition",
                "history",
                now,
            );
            let disposal = purchased_capability_allowed(
                &grants,
                &history,
                "finance.asset-disposal",
                "history",
                now,
            );
            register
                && (recognition || disposal)
                && finance_row_exists(
                    connection,
                    "finance_rd_assets_financial_product_entry",
                    &assets_entry_values(company_id, assignment, scope),
                )
                .await?
                && permissions
                    .iter()
                    .any(|permission| permission == "finance.read")
        }
        Kind::LearningWorkerStartup | Kind::ProjectWorkerStartup => {
            let capabilities: &[&str] = if kind == Kind::LearningWorkerStartup {
                &["learn.assignments", "people.learner-reference"]
            } else {
                &["projects.wbs", "people.worker-reference"]
            };
            permissions
                .iter()
                .any(|permission| permission == "people.manage")
                && permissions
                    .iter()
                    .any(|permission| permission == "organization.manage")
                && purchased_history(connection, company_id, capabilities, now).await?
                && current_assignment_exists(connection, company_id, assignment, scope).await?
        }
        Kind::PosStartup => {
            let presentation = scope.scope_kind != "department"
                && ((scope.scope_kind == "holding"
                    && permissions
                        .iter()
                        .any(|permission| permission == "finance.read")
                    && has_any(
                        permissions,
                        None,
                        true,
                        &["finance.write", "finance.approve"],
                    ))
                    || (permissions
                        .iter()
                        .any(|permission| permission == "inventory.read")
                        && permissions
                            .iter()
                            .any(|permission| permission == "inventory.prepare")));
            presentation
                && purchased_history(
                    connection,
                    company_id,
                    &["pos.sales", "inventory.stock-core", "finance.pos-posting"],
                    now,
                )
                .await?
                && (scope.branch_id.is_some()
                    || (assignment_permission_exists(
                        connection,
                        company_id,
                        assignment,
                        scope,
                        "finance.read",
                    )
                    .await?
                        && (assignment_permission_exists(
                            connection,
                            company_id,
                            assignment,
                            scope,
                            "finance.write",
                        )
                        .await?
                            || assignment_permission_exists(
                                connection,
                                company_id,
                                assignment,
                                scope,
                                "finance.approve",
                            )
                            .await?)))
                && assignment_permission_exists(
                    connection,
                    company_id,
                    assignment,
                    scope,
                    "inventory.read",
                )
                .await?
                && assignment_permission_exists(
                    connection,
                    company_id,
                    assignment,
                    scope,
                    "inventory.prepare",
                )
                .await?
        }
        Kind::ManufacturingPostingSetup => {
            purchased_history(
                connection,
                company_id,
                &[
                    "manufacturing.materials",
                    "manufacturing.costs",
                    "inventory.stock-core",
                    "finance.production-costing",
                ],
                now,
            )
            .await?
                && current_assignment_exists(connection, company_id, assignment, scope).await?
        }
        Kind::ManufacturingInitialPhysicalStockCount | Kind::InitialPhysicalStockCount => {
            current_assignment_exists(connection, company_id, assignment, scope).await?
        }
    };
    Ok(if present { history_fact() } else { None })
}

/// Real startup-entry reads: TS `*ProductEntry` gate sequences on the
/// caller's Holding connection.
pub struct PgSwitcherStartupEntriesPort;

impl SwitcherStartupEntriesPort for PgSwitcherStartupEntriesPort {
    fn startup_entry<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _holding_id: &'a str,
        company_id: &'a str,
        kind: StartupEntryKind,
        assignment: &'a LauncherAssignmentRef,
        scope: &'a LauncherStartupScope,
        now: i64,
    ) -> PgWorkFuture<'a, Option<LauncherStartupFact>, BusinessError> {
        Box::pin(async move {
            startup_fact(connection, company_id, kind, assignment, scope, now)
                .await
                .map_err(erpx_platform_runtime_server::public::postgres::PgTransactionError::from)
        })
    }
}

// ---------------------------------------------------------------------------
// Destination registry + availability (work-projection-ui ports)
// ---------------------------------------------------------------------------

/// One `destination-registry.ts` row. Labels are presentation-only in
/// TS and no launcher/admin predicate consumes them, so they are not
/// carried here.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Destination {
    source: String,
    path: String,
    selection: BTreeMap<String, String>,
}

fn selection(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn destinations() -> Vec<Destination> {
    fn add(
        rows: &mut Vec<Destination>,
        source: &str,
        path: String,
        selection: BTreeMap<String, String>,
    ) {
        rows.push(Destination {
            source: source.to_owned(),
            path,
            selection,
        });
    }
    fn views(
        rows: &mut Vec<Destination>,
        source: &str,
        parent: &str,
        key: &str,
        entries: &[&str],
        defaults: &[(&str, &str)],
    ) {
        for id in entries {
            let mut sel = selection(defaults);
            sel.insert(key.to_owned(), (*id).to_owned());
            add(rows, source, format!("{parent}/{id}"), sel);
        }
    }
    let mut rows: Vec<Destination> = Vec::new();
    views(
        &mut rows,
        "work",
        "work",
        "view",
        &[
            "actions",
            "approvals",
            "tracking",
            "team",
            "for-me",
            "completed",
            "waiting",
            "requests",
            "all",
        ],
        &[],
    );
    add(
        &mut rows,
        "work/routing",
        "work/routing".into(),
        BTreeMap::new(),
    );
    add(
        &mut rows,
        "work/reports",
        "work/reports".into(),
        BTreeMap::new(),
    );
    views(
        &mut rows,
        "calendar",
        "calendar",
        "mode",
        &["mine", "team"],
        &[],
    );
    add(
        &mut rows,
        "calendar",
        "calendar/coverage".into(),
        selection(&[("mode", "team"), ("preset", "coverage")]),
    );
    for (id, tab) in [
        ("messages", "chats"),
        ("teams", "teams"),
        ("notifications", "updates"),
    ] {
        add(
            &mut rows,
            "inbox",
            format!("inbox/{id}"),
            selection(&[("tab", tab)]),
        );
    }
    let people = "people-organization/people";
    add(
        &mut rows,
        "people",
        format!("{people}/directory/current"),
        selection(&[("view", "internal"), ("status", "current")]),
    );
    add(
        &mut rows,
        "people",
        format!("{people}/directory/archived"),
        selection(&[("view", "internal"), ("status", "archived")]),
    );
    add(
        &mut rows,
        "people/organization",
        format!("{people}/organization"),
        BTreeMap::new(),
    );
    add(
        &mut rows,
        "people/roster",
        format!("{people}/roster"),
        BTreeMap::new(),
    );
    views(
        &mut rows,
        "people",
        &format!("{people}/external"),
        "section",
        &["users", "organizations", "teams"],
        &[("view", "external")],
    );
    add(
        &mut rows,
        "people",
        format!("{people}/unclassified"),
        selection(&[("view", "unclassified")]),
    );
    views(
        &mut rows,
        "people/settings",
        &format!("{people}/hr-settings"),
        "section",
        &[
            "levels",
            "leave",
            "calendars",
            "pay-groups",
            "templates",
            "lifecycle",
        ],
        &[],
    );
    views(
        &mut rows,
        "people/evaluation",
        &format!("{people}/evaluation"),
        "view",
        &["table", "graph", "individual", "cycles", "criteria"],
        &[],
    );
    add(
        &mut rows,
        "people/payroll",
        format!("{people}/payroll/dashboard"),
        BTreeMap::new(),
    );
    for id in ["history", "advances", "recoveries", "settings"] {
        add(
            &mut rows,
            &format!("people/payroll/{id}"),
            format!("{people}/payroll/{id}"),
            BTreeMap::new(),
        );
    }
    add(
        &mut rows,
        "people/payroll/settings/posting",
        format!("{people}/payroll/settings/posting"),
        BTreeMap::new(),
    );
    add(
        &mut rows,
        "people/payslips",
        format!("{people}/payslips"),
        BTreeMap::new(),
    );
    views(
        &mut rows,
        "benefits",
        "people-organization/benefits",
        "view",
        &["plans", "enrollments", "mine"],
        &[],
    );
    let sales = "customers-sales/sales";
    let customers = "customers-sales/customers";
    views(
        &mut rows,
        "sales",
        sales,
        "view",
        &["today", "pipeline", "reports"],
        &[],
    );
    add(
        &mut rows,
        "sales",
        format!("{sales}/documents/quote"),
        selection(&[("view", "documents"), ("type", "quote")]),
    );
    add(
        &mut rows,
        "sales",
        format!("{sales}/documents/sales"),
        selection(&[("view", "documents"), ("type", "sales")]),
    );
    add(
        &mut rows,
        "sales",
        format!("{sales}/settings/posting"),
        selection(&[("view", "settings"), ("setup", "posting")]),
    );
    add(
        &mut rows,
        "sales",
        format!("{sales}/followups"),
        selection(&[("view", "today"), ("kind", "followups")]),
    );
    add(
        &mut rows,
        "commerce",
        format!("{sales}/pricing"),
        selection(&[("view", "pricing")]),
    );
    views(
        &mut rows,
        "customers",
        customers,
        "view",
        &["directory", "contacts"],
        &[],
    );
    add(
        &mut rows,
        "customers",
        format!("{customers}/prospects"),
        selection(&[("view", "contacts"), ("kind", "prospect")]),
    );
    for review in ["identity", "duplicates", "access"] {
        add(
            &mut rows,
            "customers",
            format!("{customers}/reviews/{review}"),
            selection(&[("view", "reviews"), ("review", review)]),
        );
    }
    add(
        &mut rows,
        "customers",
        format!("{customers}/service/cases"),
        selection(&[("view", "support")]),
    );
    add(
        &mut rows,
        "support/incidents",
        format!("{customers}/service/incidents"),
        BTreeMap::new(),
    );
    add(
        &mut rows,
        "support/sla",
        format!("{customers}/service/sla"),
        BTreeMap::new(),
    );
    add(
        &mut rows,
        "support/sessions",
        format!("{customers}/service/sessions"),
        BTreeMap::new(),
    );
    add(
        &mut rows,
        "support/ticket-portal",
        format!("{customers}/service/portal"),
        BTreeMap::new(),
    );
    for (view, path) in [
        ("purchase", "purchasing/orders"),
        ("parties", "purchasing/suppliers"),
        ("stock", "inventory-quality/stock"),
        ("products", "inventory-quality/products"),
        ("warehouses", "inventory-quality/warehouses"),
    ] {
        let mut sel = selection(&[("view", view)]);
        if view == "parties" {
            sel.insert("kind".into(), "supplier".into());
        }
        add(&mut rows, "commerce", path.into(), sel);
    }
    add(
        &mut rows,
        "commerce",
        "purchasing/setup/posting".into(),
        selection(&[("view", "purchase"), ("setup", "posting")]),
    );
    for (source, path) in [
        ("procurement-rfqs", "purchasing/rfqs"),
        ("supplier-bills", "purchasing/supplier-bills"),
        ("stock-counts", "inventory-quality/counts"),
        ("stock-transfers", "inventory-quality/transfers"),
        ("stock-transit", "inventory-quality/transit"),
        ("quality", "inventory-quality/quality"),
        ("projects", "projects-routines/projects"),
        ("staff-tasks", "projects-routines/tasks"),
        ("routine-templates", "projects-routines/routines"),
        ("operations", "projects-routines/operations"),
        ("field-service", "services/field-service"),
        ("requests", "services/desk"),
    ] {
        add(&mut rows, source, path.into(), BTreeMap::new());
    }
    add(
        &mut rows,
        "projects",
        "projects-routines/projects/settings/workers".into(),
        selection(&[("view", "worker-preparation")]),
    );
    add(
        &mut rows,
        "field-service",
        "services/field-service/settings/parts".into(),
        selection(&[("view", "parts-setup")]),
    );
    add(
        &mut rows,
        "field-service",
        "services/field-service/settings/initial-stock".into(),
        selection(&[("view", "initial-stock")]),
    );
    views(
        &mut rows,
        "assets",
        "services/assets",
        "view",
        &["register", "accounting", "maintenance", "plans"],
        &[],
    );
    views(
        &mut rows,
        "legal",
        "services/legal",
        "kind",
        &[
            "request",
            "matter",
            "contract",
            "obligation",
            "compliance",
            "license",
            "corporate",
            "ip",
            "privacy",
            "counsel",
            "template",
            "rule",
        ],
        &[],
    );
    views(
        &mut rows,
        "legal",
        "services/legal",
        "workView",
        &["mine", "deadlines"],
        &[],
    );
    views(
        &mut rows,
        "legal",
        "services/legal",
        "tool",
        &["reports", "knowledge", "thailand", "laws", "release"],
        &[],
    );
    add(
        &mut rows,
        "learn",
        "knowledge/guides".into(),
        BTreeMap::new(),
    );
    add(
        &mut rows,
        "settings",
        "knowledge/help".into(),
        selection(&[("section", "feedback")]),
    );
    add(
        &mut rows,
        "future-features",
        "knowledge/roadmap".into(),
        BTreeMap::new(),
    );
    views(
        &mut rows,
        "knowledge",
        "knowledge/handbook",
        "section",
        &["published", "drafts", "editors"],
        &[("view", "handbook")],
    );
    add(
        &mut rows,
        "knowledge",
        "knowledge/learning/settings/learners".into(),
        selection(&[("view", "worker-preparation")]),
    );
    views(
        &mut rows,
        "knowledge",
        "knowledge/learning",
        "section",
        &["courses", "assignments", "mine"],
        &[("view", "learning")],
    );
    add(
        &mut rows,
        "executive",
        "insights/executive".into(),
        BTreeMap::new(),
    );
    add(
        &mut rows,
        "technology",
        "administration/technology/organization".into(),
        selection(&[("view", "organization")]),
    );
    for (view, sections) in [
        (
            "resources",
            &["packages", "accounts", "groups", "policies", "tasks"][..],
        ),
        (
            "directory",
            &["objects", "connections", "mappings", "work"][..],
        ),
        (
            "settings",
            &["attributes", "roles", "matrix", "groups", "reviews"][..],
        ),
    ] {
        views(
            &mut rows,
            "technology",
            &format!("administration/technology/{view}"),
            "section",
            sections,
            &[("view", view)],
        );
    }
    views(
        &mut rows,
        "settings",
        "administration/approvals",
        "tab",
        &["templates", "issues", "history"],
        &[("section", "approvals")],
    );
    views(
        &mut rows,
        "settings",
        "administration/brand",
        "tab",
        &["identity", "media", "history"],
        &[("section", "brand")],
    );
    add(
        &mut rows,
        "settings",
        "administration/ai".into(),
        selection(&[("section", "ai")]),
    );
    add(
        &mut rows,
        "settings",
        "administration/usage".into(),
        selection(&[("section", "usage")]),
    );
    for (source, path) in [
        (
            "settings/business-readiness",
            "administration/business-readiness",
        ),
        ("agents", "administration/agents"),
        ("settings/pilot-features", "administration/pilot-features"),
        ("settings/notifications", "administration/notifications"),
        ("settings/stripe", "administration/stripe"),
    ] {
        add(&mut rows, source, path.into(), BTreeMap::new());
    }
    views(
        &mut rows,
        "finance",
        "finance/today",
        "view",
        &["actions", "waiting", "team"],
        &[],
    );
    for (id, tab) in [
        ("quote", "quotations"),
        ("sales", "orders"),
        ("invoices", "invoices"),
        ("receipts", "receipts"),
    ] {
        add(
            &mut rows,
            "finance/sales",
            format!("finance/documents/sales/{id}"),
            selection(&[("tab", tab)]),
        );
    }
    for id in ["receivable", "payable"] {
        add(
            &mut rows,
            "finance/invoices",
            format!("finance/documents/{id}"),
            selection(&[("kind", id)]),
        );
    }
    for (source, path) in [
        ("expenses", "finance/documents/expenses"),
        ("finance/contracts", "finance/documents/contracts"),
        ("finance/due-drafts", "finance/documents/due-drafts"),
        ("finance/sales/settings", "finance/documents/sales/settings"),
        ("finance/payments", "finance/cash/payments"),
        ("finance/bank", "finance/cash/bank"),
        ("finance/supplier-batches", "finance/cash/supplier-batches"),
        ("finance/refunds", "finance/cash/refunds"),
        ("finance/collections", "finance/cash/collections"),
        ("finance/accounting", "finance/accounting/journals"),
        ("finance/tax", "finance/accounting/tax"),
        ("finance/close", "finance/accounting/close"),
        ("finance/hotels", "finance/accounting/hotels"),
        ("finance/restaurants", "finance/accounting/restaurants"),
        ("finance/engines", "finance/accounting/engines"),
        ("finance/assets", "finance/accounting/assets"),
        ("finance/instruments", "finance/accounting/instruments"),
        (
            "finance/book-adjustments",
            "finance/accounting/book-adjustments",
        ),
        ("finance/reports", "finance/reports/company"),
        ("finance/group", "finance/reports/group"),
        ("finance/group-editions", "finance/reports/group-editions"),
        (
            "finance/hospitality-settings",
            "finance/setup/hospitality-settings",
        ),
        ("finance/hotel-import", "finance/setup/hotel-import"),
        ("finance/asset-policies", "finance/setup/asset-policies"),
        ("finance/thai-tax", "finance/setup/thai-tax"),
    ] {
        add(&mut rows, source, path.into(), BTreeMap::new());
    }
    add(
        &mut rows,
        "finance/setup/expenses",
        "finance/setup/expenses".into(),
        BTreeMap::new(),
    );
    views(
        &mut rows,
        "finance/setup",
        "finance/setup",
        "step",
        &[
            "checklist",
            "chart",
            "profile",
            "opening",
            "books",
            "tools",
            "policy",
            "ai",
        ],
        &[],
    );
    add(
        &mut rows,
        "pos",
        "pos/approvals".into(),
        selection(&[("tab", "history"), ("queue", "approval")]),
    );
    add(
        &mut rows,
        "pos",
        "pos/receipts".into(),
        selection(&[("tab", "history")]),
    );
    add(
        &mut rows,
        "pos",
        "pos/approvals/shifts".into(),
        selection(&[("tab", "shifts"), ("queue", "approval")]),
    );
    add(
        &mut rows,
        "pos",
        "pos/settings/startup".into(),
        selection(&[("tab", "settings"), ("setup", "startup")]),
    );
    add(
        &mut rows,
        "pos",
        "pos/settings/initial-stock".into(),
        selection(&[("tab", "settings"), ("setup", "initial-stock")]),
    );
    views(
        &mut rows,
        "pos",
        "pos",
        "tab",
        &["reports", "settings"],
        &[],
    );
    add(
        &mut rows,
        "pms/guest-accounts",
        "pms/approvals".into(),
        selection(&[("queue", "approval")]),
    );
    add(
        &mut rows,
        "manage-erpx",
        "erpx-management".into(),
        BTreeMap::new(),
    );
    views(
        &mut rows,
        "manage-erpx/billing",
        "erpx-management/billing",
        "tab",
        &[
            "target", "overview", "plans", "invoices", "payment", "history",
        ],
        &[],
    );
    add(
        &mut rows,
        "manage-erpx/billing/usage",
        "erpx-management/usage".into(),
        BTreeMap::new(),
    );
    for id in [
        "overview",
        "users",
        "roles",
        "groups",
        "matrix",
        "connections",
        "reviews",
        "my-access",
    ] {
        add(
            &mut rows,
            &format!("manage-erpx/iam/{id}"),
            format!("erpx-management/iam/{id}"),
            BTreeMap::new(),
        );
    }
    add(
        &mut rows,
        "manage-erpx/executive",
        "erpx-management/executive".into(),
        BTreeMap::new(),
    );
    for (source, path) in [
        ("home", "home"),
        ("talent", "people-organization/talent"),
        ("marketing", "customers-sales/marketing"),
        ("ecommerce", "customers-sales/ecommerce"),
        ("planning", "production/planning"),
        ("manufacturing", "production/manufacturing"),
        ("hospitality/setup", "pms/setup"),
        ("pms/import", "pms/import"),
    ] {
        add(&mut rows, source, path.into(), BTreeMap::new());
    }
    add(
        &mut rows,
        "manufacturing",
        "production/manufacturing/settings/posting".into(),
        selection(&[("setup", "posting")]),
    );
    add(
        &mut rows,
        "manufacturing",
        "production/manufacturing/settings/initial-stock".into(),
        selection(&[("setup", "initial-stock")]),
    );
    for id in [
        "dashboard",
        "reservations",
        "front-desk",
        "rooms",
        "housekeeping",
        "guest-accounts",
        "cashier",
        "night-audit",
        "minibar",
        "guests",
        "reports",
        "settings",
    ] {
        add(
            &mut rows,
            &format!("pms/{id}"),
            format!("pms/{id}"),
            BTreeMap::new(),
        );
    }
    rows
}

/// Navigation context subset `destinationAvailable` reads. Optional TS
/// fields stay `None` exactly where the launcher/admin contexts leave
/// them undefined.
#[derive(Clone, Debug, Default)]
struct NavigationFacts<'a> {
    permissions: &'a [String],
    scope_kind: &'a str,
    modules: &'a [String],
    beta: bool,
    available_app_ids: Option<&'a [String]>,
    admin_sections: Option<&'a [String]>,
    can_manage_approvals: bool,
}

fn sales_customer_access(
    permissions: &[String],
    scope_kind: &str,
    branch_present: bool,
    apps: Option<&[String]>,
) -> BTreeMap<&'static str, bool> {
    let enabled = |id: &str| apps.is_none_or(|list| list.iter().any(|entry| entry == id));
    let can = |permission: &str| has_permission(permissions, Some(scope_kind), true, permission);
    let read = can("commerce.read");
    let crm = read && enabled("crm");
    let sales = read && enabled("sales");
    BTreeMap::from([
        ("today", crm || sales),
        ("pipeline", crm),
        ("documents", sales),
        ("pricing", sales && can("commerce.sales") && !branch_present),
        ("reports", crm),
        (
            "directory",
            read && (enabled("crm") || enabled("sales") || enabled("customer_360")),
        ),
        ("contacts", crm),
        (
            "support",
            enabled("support") && (can("support.read") || can("records.read")),
        ),
        (
            "reviews",
            enabled("customer_authority") && read && can("commerce.sales"),
        ),
    ])
}

/// TS `destinationAvailable` port.
fn destination_available(context: &NavigationFacts<'_>, item: &Destination) -> bool {
    let source = item.source.as_str();
    let sel = |key: &str| item.selection.get(key).map(String::as_str).unwrap_or("");
    let can = |permission: &str| {
        has_permission(
            context.permissions,
            Some(context.scope_kind),
            true,
            permission,
        )
    };
    let holding = context.scope_kind == "holding";
    if (source == "assets" && sel("view") == "accounting")
        || (source == "field-service" && ["parts-setup", "initial-stock"].contains(&sel("view")))
        || (["projects", "knowledge"].contains(&source) && sel("view") == "worker-preparation")
    {
        return false;
    }
    if ["home", "inbox", "calendar"].contains(&source) {
        return true;
    }
    if source.starts_with("work") {
        return true;
    }
    if context.beta {
        return source == "learn"
            || (source == "settings" && sel("section") == "feedback")
            || (source == "people" && sel("view") == "internal")
            || (source == "knowledge" && sel("section") == "published");
    }
    let rollout: &[(&str, &str)] = &[
        ("people", "people"),
        ("people/organization", "people"),
        ("people/roster", "people"),
        ("people/settings", "people"),
        ("people/evaluation", "people"),
        ("people/payroll", "people"),
        ("people/payslips", "people"),
        ("technology", "technology"),
        ("sales", "sales"),
        ("customers", "crm"),
        ("assets", "assets"),
        ("benefits", "benefits"),
        ("talent", "talent"),
        ("marketing", "marketing"),
        ("ecommerce", "ecommerce"),
        ("legal", "legal"),
        ("planning", "planning"),
        ("manufacturing", "manufacturing"),
        ("quality", "quality"),
        ("executive", "executive"),
        ("projects", "projects"),
        ("staff-tasks", "projects"),
        ("routine-templates", "projects"),
        ("operations", "operations"),
    ];
    let feature: Option<&str> = if ["sales", "customers"].contains(&source) {
        None
    } else if source == "commerce" {
        Some(match sel("view") {
            "purchase" | "parties" => "procurement",
            "stock" | "products" | "warehouses" => "inventory",
            _ => "sales",
        })
    } else {
        rollout
            .iter()
            .find(|(key, _)| *key == source)
            .map(|(_, value)| *value)
    };
    if let Some(feature) = feature
        && let Some(available) = context.available_app_ids
    {
        let listed = available.iter().any(|entry| entry == feature);
        let customers_ok = source == "customers"
            && available.iter().any(|entry| {
                ["sales", "support", "customer_authority", "customer_360"].contains(&entry.as_str())
            });
        let assets_ok = source == "assets" && available.iter().any(|entry| entry == "maintenance");
        if !listed && !customers_ok && !assets_ok {
            return false;
        }
    }
    if source == "people" {
        return if ["external", "unclassified"].contains(&sel("view")) {
            holding && can("people.relationships.read")
        } else if sel("view") == "users" {
            holding && can("iam.read")
        } else if sel("status") == "archived" {
            can("people.manage")
        } else {
            has_any(
                context.permissions,
                Some(context.scope_kind),
                true,
                &[
                    "people.read",
                    "people.manage",
                    "iam.read",
                    "organization.manage",
                ],
            )
        };
    }
    if source == "people/settings" {
        return holding
            && (if sel("section") == "pay-groups" {
                can("people.payroll.details")
            } else if ["leave", "calendars"].contains(&sel("section")) {
                can("leave.policy.manage")
            } else {
                can("people.manage") && can("organization.manage")
            });
    }
    if source == "people/organization" {
        return has_any(
            context.permissions,
            Some(context.scope_kind),
            true,
            &[
                "people.read",
                "people.manage",
                "iam.read",
                "organization.manage",
            ],
        );
    }
    if source == "people/roster" {
        return can("roster.read");
    }
    if source == "people/evaluation" {
        return can("people.read");
    }
    if source.starts_with("people/payroll") {
        return holding && (can("payroll.read") || can("payroll.payment.read"));
    }
    if source == "people/payslips" {
        return can("payroll.read") || can("people.read");
    }
    if source == "technology" {
        return if sel("view") == "organization" {
            has_any(
                context.permissions,
                Some(context.scope_kind),
                true,
                &[
                    "people.read",
                    "people.manage",
                    "iam.read",
                    "organization.manage",
                ],
            )
        } else {
            can("iam.read") && (sel("view") != "directory" || holding)
        };
    }
    if source == "sales" || source == "customers" {
        let access = sales_customer_access(
            context.permissions,
            context.scope_kind,
            !holding,
            context.available_app_ids,
        );
        return access.get(sel("view")).copied().unwrap_or(false);
    }
    if source == "manufacturing" && sel("setup") == "initial-stock" {
        return context.scope_kind != "department"
            && can("inventory.read")
            && can("inventory.prepare");
    }
    if source == "manufacturing" && sel("setup") == "posting" {
        return holding
            && can("finance.read")
            && has_any(
                context.permissions,
                Some(context.scope_kind),
                true,
                &["finance.write", "finance.approve"],
            );
    }
    if source == "commerce" {
        return can("commerce.read")
            && (sel("view") != "pricing" || (holding && can("commerce.sales")));
    }
    if source == "settings" {
        return context
            .admin_sections
            .is_some_and(|sections| sections.iter().any(|section| section == sel("section")))
            && (sel("section") != "brand"
                || sel("tab") != "media"
                || context.can_manage_approvals);
    }
    if source.starts_with("settings/") || source == "agents" {
        return if source == "settings/notifications" {
            true
        } else if source == "settings/stripe" {
            holding
                && has_any(
                    context.permissions,
                    Some(context.scope_kind),
                    true,
                    &[
                        "pos.configure",
                        "pos.payments.configure",
                        "pms.configure",
                        "pms.accounting.prepare",
                        "pms.accounting.approve",
                    ],
                )
        } else if source == "agents" {
            context.modules.iter().any(|module| module == "agent") && can("records.read")
        } else {
            holding && can("organization.manage")
        };
    }
    if context.available_app_ids.is_some() && ["finance/engines", "finance/group"].contains(&source)
    {
        return false;
    }
    if source.starts_with("finance") || source == "expenses" {
        return can("finance.read")
            && (source != "expenses" || can("expense.read") || can("expense.review.read"))
            && (!source.contains("hotel")
                || (context.scope_kind != "department" && can("pms.reports")));
    }
    if source == "pos" {
        return if sel("tab") == "reports" {
            can("pos.reports")
        } else if sel("tab") == "settings" {
            can("pos.configure") || can("pos.payments.configure")
        } else {
            can("pos.approve")
        };
    }
    if source.starts_with("pms") {
        let required: &[&str] = match source.split('/').nth(1) {
            Some("approvals") => &["pms.approve"],
            Some("reports") => &["pms.reports"],
            Some("settings") => &[
                "pms.configure",
                "pms.accounting.prepare",
                "pms.accounting.approve",
            ],
            Some("reservations") => &["pms.reservations"],
            Some("front-desk") => &["pms.frontdesk"],
            Some("rooms") => &["pms.housekeeping", "pms.maintenance"],
            Some("housekeeping") => &["pms.housekeeping", "pms.inspect"],
            Some("guest-accounts") => &["pms.cashier"],
            Some("cashier") => &["pms.cashier"],
            Some("night-audit") => &["pms.audit"],
            _ => &["pms.read"],
        };
        return context.scope_kind != "department"
            && has_any(
                context.permissions,
                Some(context.scope_kind),
                true,
                required,
            );
    }
    if source.starts_with("manage-erpx") {
        return false;
    }
    if source == "legal" {
        return can("legal.read");
    }
    if source == "executive" {
        return can("executive.access");
    }
    if source == "knowledge" {
        return if sel("view") == "handbook" {
            sel("section") == "published"
        } else {
            context.modules.iter().any(|module| module == "learning") && can("records.read")
        };
    }
    if ["learn", "future-features"].contains(&source) {
        return true;
    }
    if source.starts_with("support") {
        return can("support.read");
    }
    if source.starts_with("stock") {
        return context.scope_kind != "department" && can("inventory.read");
    }
    if ["procurement-rfqs", "supplier-bills"].contains(&source) {
        return can("commerce.read");
    }
    if ["projects", "staff-tasks", "routine-templates", "requests"].contains(&source) {
        return true;
    }
    let module_for: Option<&str> = match source {
        "field-service" => Some("field_service"),
        "assets" => Some(if sel("view") == "register" {
            "assets"
        } else {
            "maintenance"
        }),
        "benefits" => Some("benefits"),
        "talent" => Some("talent"),
        "marketing" => Some("marketing"),
        "ecommerce" => Some("ecommerce"),
        "planning" => Some("planning"),
        "manufacturing" => Some("manufacturing"),
        "operations" => Some("operations"),
        "quality" => Some("quality"),
        _ => None,
    };
    module_for.is_some_and(|module| {
        context.modules.iter().any(|entry| entry == module)
            && can(match source {
                "ecommerce" => "commerce.read",
                "quality" => "quality.read",
                _ => "records.read",
            })
    })
}

// ---------------------------------------------------------------------------
// Product catalogue (platform registry + commercial entry capability +
// work-projection office landings)
// ---------------------------------------------------------------------------

/// `(id, en label, shell_front, landing, destinations, modules)` —
/// platform-contracts product registry presentation rows.
type ProductRow = (
    &'static str,
    &'static str,
    bool,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

const PRODUCT_DEFINITIONS: &[ProductRow] = &[
    (
        "apps",
        "Apps",
        false,
        "home",
        &[
            "work",
            "calendar",
            "knowledge",
            "home",
            "inbox",
            "insights/executive",
            "projects-routines/tasks",
            "projects-routines/routines",
            "projects-routines/operations",
        ],
        &["operations", "collaboration"],
    ),
    (
        "pos",
        "POS",
        true,
        "sale",
        &["pos", "sale", "kitchen", "history", "shifts"],
        &["pos"],
    ),
    (
        "pms",
        "Hotel",
        true,
        "front-desk",
        &[
            "pms",
            "front-desk",
            "reservations",
            "rooms",
            "housekeeping",
            "guest-accounts",
            "cashier",
            "night-audit",
        ],
        &["pms"],
    ),
    (
        "finance",
        "Finance",
        false,
        "finance/documents",
        &["finance"],
        &["finance"],
    ),
    (
        "people",
        "People",
        false,
        "people-organization/people/directory/current",
        &["people-organization/people", "people-organization/benefits"],
        &["people_payroll", "benefits"],
    ),
    (
        "sales",
        "Sales",
        false,
        "customers-sales/sales/pipeline",
        &[
            "customers-sales/sales",
            "customers-sales/customers/directory",
            "customers-sales/customers/contacts",
            "customers-sales/customers/prospects",
            "customers-sales/customers/reviews",
            "customers-sales/marketing",
            "customers-sales/ecommerce",
        ],
        &[
            "crm",
            "sales",
            "marketing",
            "ecommerce",
            "customer_360",
            "customer_authority",
        ],
    ),
    (
        "supply",
        "Supply",
        false,
        "purchasing/orders",
        &["purchasing", "inventory-quality"],
        &["procurement", "inventory", "quality"],
    ),
    (
        "assets",
        "Assets & Maintenance",
        false,
        "services/assets/register",
        &["services/assets"],
        &["assets", "maintenance"],
    ),
    (
        "projects",
        "Projects",
        false,
        "projects-routines/projects",
        &["projects-routines"],
        &["projects"],
    ),
    (
        "recruit",
        "Recruitment",
        false,
        "people-organization/talent",
        &["people-organization/talent"],
        &["talent"],
    ),
    (
        "learn",
        "Learning",
        false,
        "knowledge/learning",
        &["knowledge/learning"],
        &["learning"],
    ),
    (
        "support",
        "Helpdesk",
        false,
        "customers-sales/customers/service/cases",
        &["customers-sales/customers/service", "services/desk"],
        &["support"],
    ),
    (
        "service",
        "Field Service",
        false,
        "services/field-service",
        &["services/field-service"],
        &["field_service"],
    ),
    (
        "legal",
        "Legal",
        false,
        "services/legal/mine",
        &["services/legal"],
        &["legal"],
    ),
    (
        "manufacturing",
        "Manufacturing",
        false,
        "production/manufacturing",
        &["production"],
        &["manufacturing", "planning"],
    ),
];

#[cfg(test)]
fn product_definition(id: &str) -> Option<LauncherProductDefinition> {
    PRODUCT_DEFINITIONS
        .iter()
        .find(|(entry_id, _, _, _, _, _)| *entry_id == id)
        .map(
            |(entry_id, label, shell_front, landing, _, modules)| LauncherProductDefinition {
                id: (*entry_id).to_owned(),
                label: (*label).to_owned(),
                shell_front: *shell_front,
                landing: Some((*landing).to_owned()),
                modules: modules.iter().map(|module| (*module).to_owned()).collect(),
            },
        )
}

fn segment_clean(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.contains(['\\', '/', '?', '#', '%'])
        && !segment.chars().any(|ch| ch.is_control())
        && !matches!(segment, "." | "..")
}

/// TS `socialPostSourceEntry` boolean: `posts/{id}`.
fn social_post_source_entry(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("posts/") else {
        return false;
    };
    !rest.contains('/') && segment_clean(rest) && rest != "new"
}

/// TS `workforceSelfServiceEntry` boolean.
fn workforce_self_service_entry(path: &str) -> bool {
    if ["leave", "leave/new", "overtime", "overtime/new"].contains(&path) {
        return true;
    }
    for prefix in ["tasks/people_payroll/", "overtime/"] {
        if let Some(rest) = path.strip_prefix(prefix) {
            let id = rest.strip_suffix("/overview").unwrap_or(rest);
            if !id.contains('/') && segment_clean(id) && id != "new" {
                return true;
            }
        }
    }
    false
}

/// TS `peopleFinancialEntry(destination).kind`.
fn people_financial_kind(path: &str) -> Option<bool> {
    // Some(true) = expense, Some(false) = payroll.
    if path == "finance/documents/expenses" {
        return Some(true);
    }
    if path == "people-organization/people/payroll/dashboard" {
        return Some(false);
    }
    for (prefix, expense) in [
        ("finance/documents/expenses/", true),
        ("people-organization/people/payroll/runs/", false),
    ] {
        if let Some(rest) = path.strip_prefix(prefix) {
            let id = rest.strip_suffix("/overview").unwrap_or(rest);
            if !id.is_empty()
                && !id.contains(['\\', '/', '%', '?', '#'])
                && !id.chars().any(|ch| ch.is_control())
                && ![".", "..", "new", "settings"].contains(&id)
            {
                return Some(expense);
            }
        }
    }
    None
}

fn worker_startup_entry(path: &str, landing: &str) -> bool {
    if path == landing {
        return true;
    }
    let Some(rest) = path.strip_prefix(&format!("{landing}/")) else {
        return false;
    };
    // TS decodeURIComponent failure rejects; percent escapes are
    // rejected by the character screen after decoding, so any raw
    // escape that would decode into a forbidden character is refused
    // here by refusing escapes outright (conservative, fail-closed).
    !rest.is_empty()
        && rest.chars().count() <= 180
        && !rest.contains(['\\', '/', '?', '#', '%'])
        && !rest.chars().any(|ch| ch.is_control())
        && ![".", "..", "new"].contains(&rest)
}

fn stock_count_entry(path: &str, landing: &str) -> bool {
    let candidate = path.strip_prefix('/').unwrap_or(path);
    if candidate == landing {
        return true;
    }
    let Some(rest) = candidate.strip_prefix(&format!("{landing}/")) else {
        return false;
    };
    if rest.contains(['\\', '/']) || rest.chars().any(|ch| ch.is_control()) {
        return false;
    }
    let Some(id) = rest.strip_prefix("count-") else {
        return false;
    };
    !id.is_empty()
        && id.chars().count() <= 190
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "._:-".contains(ch))
}

fn support_ticket_portal_entry(path: &str) -> bool {
    const LANDING: &str = "customers-sales/customers/service/portal";
    if path == LANDING {
        return true;
    }
    let Some(rest) = path.strip_prefix(&format!("{LANDING}/")) else {
        return false;
    };
    !rest.is_empty()
        && rest.chars().count() <= 200
        && !rest.contains(['\\', '/', '?', '#', '%'])
        && !rest.chars().any(|ch| ch.is_control())
        && ![".", "..", "new"].contains(&rest)
}

/// TS `destinationProduct`: longest destination-prefix owner wins.
fn destination_product(destination: &str) -> Option<&'static str> {
    if social_post_source_entry(destination) || workforce_self_service_entry(destination) {
        return Some("apps");
    }
    let mut best: Option<(&str, usize)> = None;
    for (id, _, _, _, prefixes, _) in PRODUCT_DEFINITIONS {
        for prefix in *prefixes {
            if (destination == *prefix || destination.starts_with(&format!("{prefix}/")))
                && best.is_none_or(|(_, length)| prefix.len() > length)
            {
                best = Some((id, prefix.len()));
            }
        }
    }
    best.map(|(id, _)| id)
}

/// TS `productEntryCapability` port (commercial
/// `domain/product-entry-capability.ts`).
fn product_entry_capability(id: &str, path: &str) -> Option<String> {
    if destination_product(path) != Some(id) {
        return None;
    }
    let capability: &str = match id {
        "apps" => {
            if social_post_source_entry(path) {
                "work.social"
            } else if workforce_self_service_entry(path) {
                "people.workforce"
            } else if path.starts_with("projects-routines/routines")
                || path.starts_with("projects-routines/operations")
            {
                "work.advanced-routines"
            } else if path.starts_with("inbox/messages") || path.starts_with("inbox/teams") {
                "work.messages"
            } else if path.starts_with("calendar") {
                "work.calendar"
            } else if path.starts_with("knowledge") {
                "work.handbook"
            } else if path.starts_with("work") || path.starts_with("projects-routines/tasks") {
                "work.actions"
            } else {
                "work.today"
            }
        }
        "finance" => {
            if people_financial_kind(path) == Some(true) {
                "people.expenses"
            } else if [
                "finance/accounting/engines",
                "finance/accounting/instruments",
                "finance/accounting/book-adjustments",
                "finance/reports/group",
                "finance/reports/group-editions",
            ]
            .iter()
            .any(|prefix| path == *prefix || path.starts_with(&format!("{prefix}/")))
            {
                "finance.advanced"
            } else {
                "finance.accounting"
            }
        }
        "people" => {
            if path.starts_with("people-organization/benefits") {
                "people.benefits"
            } else if path.contains("/people/payroll/") || path.contains("/people/payslips/") {
                "people.payroll"
            } else if path.contains("/people/roster") {
                "people.workforce"
            } else if path.contains("/people/evaluation") {
                "people.performance"
            } else {
                "people.directory"
            }
        }
        "sales" => {
            if path.starts_with("customers-sales/marketing") {
                "sales.marketing"
            } else if path.starts_with("customers-sales/ecommerce") {
                "sales.ecommerce"
            } else if path.starts_with("customers-sales/customers/reviews/access") {
                "sales.portal"
            } else if path.starts_with("customers-sales/customers") {
                "sales.customers"
            } else if path.starts_with("customers-sales/sales/pipeline")
                || path.starts_with("customers-sales/sales/reports")
            {
                "sales.crm"
            } else if path.starts_with("customers-sales/sales/documents/quote") {
                "sales.quotes"
            } else {
                "sales.orders"
            }
        }
        "supply" => {
            if path.starts_with("inventory-quality/quality") {
                "supply.quality"
            } else if path.starts_with("purchasing/landed-costs") {
                "supply.advanced-inventory"
            } else if path.starts_with("purchasing") {
                "supply.purchasing"
            } else if path.starts_with("inventory-quality/transfers") {
                "supply.transfers"
            } else if path.starts_with("inventory-quality/counts") {
                "supply.counts"
            } else {
                "supply.stock"
            }
        }
        "assets" => {
            if path.starts_with("services/assets/plans") {
                "assets.preventive"
            } else if path.starts_with("services/assets/maintenance/")
                && path
                    .strip_prefix("services/assets/maintenance/")
                    .is_some_and(|rest| {
                        rest.split('/')
                            .nth(1)
                            .is_some_and(|part| ["parts", "costs"].contains(&part))
                    })
            {
                "assets.parts-costs"
            } else if path.starts_with("services/assets/maintenance") {
                "assets.maintenance"
            } else {
                "assets.register"
            }
        }
        "projects" => {
            let segments: Vec<&str> = path.split('/').collect();
            let project_costs = segments.windows(3).any(|window| {
                window[0] == "projects"
                    && !window[1].is_empty()
                    && ["costs", "costing"].contains(&window[2])
            });
            if worker_startup_entry(path, "projects-routines/projects/settings/workers") {
                "people.worker-reference"
            } else if project_costs {
                "projects.costs"
            } else {
                "projects.wbs"
            }
        }
        "recruit" => "recruit.positions",
        "learn" => {
            if worker_startup_entry(path, "knowledge/learning/settings/learners") {
                "people.learner-reference"
            } else {
                "learn.assignments"
            }
        }
        "support" => {
            if support_ticket_portal_entry(path) {
                "support.portal"
            } else if path.starts_with("customers-sales/customers/service/portal/") {
                return None;
            } else {
                "support.tickets"
            }
        }
        "service" => {
            if path == "services/field-service/settings/parts"
                || path == "services/field-service/settings/initial-stock"
                || path.starts_with("services/field-service/settings/initial-stock/")
            {
                "service.parts-assets"
            } else {
                "service.orders"
            }
        }
        "legal" => "legal.matters",
        "manufacturing" => {
            if stock_count_entry(path, "production/manufacturing/settings/initial-stock") {
                "inventory.stock-core"
            } else if path == "production/manufacturing/settings/posting" {
                "manufacturing.costs"
            } else if path.starts_with("production/planning/mrp") {
                "planning.advanced-mrp"
            } else if path.starts_with("production/planning") {
                "planning.basic"
            } else {
                "manufacturing.execution"
            }
        }
        "pos" => "pos.sales",
        "pms" => {
            if path == "pms/minibar" || path.starts_with("pms/minibar/") {
                "pms.minibar"
            } else {
                "pms.front-desk"
            }
        }
        _ => return None,
    };
    Some(capability.to_owned())
}

fn assets_financial_entry(path: &str) -> bool {
    const LANDING: &str = "services/assets/accounting";
    if path == LANDING {
        return true;
    }
    let Some(rest) = path.strip_prefix(&format!("{LANDING}/")) else {
        return false;
    };
    !rest.is_empty()
        && !rest.contains(['\\', '/', '%', '?', '#'])
        && !rest.chars().any(|ch| ch.is_control())
        && ![".", ".."].contains(&rest)
}

fn available_navigation_app_ids(ready_modules: &[String]) -> Vec<String> {
    let mut apps: Vec<String> = ready_modules.to_vec();
    if ["organization", "identity_access", "people_payroll"]
        .iter()
        .any(|id| apps.iter().any(|entry| entry == id))
    {
        apps.push("people".to_owned());
    }
    if apps.iter().any(|entry| entry == "identity_access") {
        apps.push("technology".to_owned());
    }
    apps
}

fn feed_available(context: &LauncherLandingContext) -> bool {
    context
        .ready_modules
        .iter()
        .any(|module| module == "collaboration")
        && (context.commercial_admission_deferred
            || context
                .capabilities
                .iter()
                .any(|capability| capability == "work.social"))
}

fn routines_destination(path: &str) -> bool {
    // ^projects-routines/routines(?:/(?!new(/|$))[A-Za-z0-9_-]+(?:/overview)?)?$
    let Some(rest) = path.strip_prefix("projects-routines/routines") else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    let Some(segment) = rest.strip_prefix('/') else {
        return false;
    };
    let (id, tail) = match segment.split_once('/') {
        Some((id, tail)) => (id, Some(tail)),
        None => (segment, None),
    };
    if id.is_empty()
        || id == "new"
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return false;
    }
    tail.is_none_or(|tail| tail == "overview")
}

/// TS `productDestinationAvailable` port (work-projection
/// `domain/product-landings.ts`).
fn product_destination_available(
    id: &str,
    path: &str,
    context: &LauncherLandingContext,
    rows: &[Destination],
) -> bool {
    if destination_product(path) != Some(id) {
        return false;
    }
    if id == "apps" && path == "home" && context.capabilities.iter().any(|c| c == "work.social") {
        return feed_available(context);
    }
    if id == "assets" && assets_financial_entry(path) {
        return false;
    }
    if id == "learn" && worker_startup_entry(path, "knowledge/learning/settings/learners") {
        return false;
    }
    if id == "projects" && worker_startup_entry(path, "projects-routines/projects/settings/workers")
    {
        return false;
    }
    if id == "service"
        && (path == "services/field-service/settings/parts"
            || stock_count_entry(path, "services/field-service/settings/initial-stock"))
    {
        return false;
    }
    let Some(capability) = product_entry_capability(id, path) else {
        return false;
    };
    if !context.commercial_admission_deferred
        && !context
            .capabilities
            .iter()
            .any(|entry| entry == &capability)
    {
        return false;
    }
    if id == "apps"
        && (path == "projects-routines/routines" || path.starts_with("projects-routines/routines/"))
    {
        return routines_destination(path)
            && !context.beta
            && context
                .ready_modules
                .iter()
                .any(|module| module == "operations")
            && has_permission(&context.permissions, None, false, "records.read");
    }
    if id == "apps" && social_post_source_entry(path) {
        return context
            .ready_modules
            .iter()
            .any(|module| module == "collaboration");
    }
    if id == "apps" && workforce_self_service_entry(path) {
        return context
            .ready_modules
            .iter()
            .any(|module| module == "people_payroll");
    }
    let available_app_ids = available_navigation_app_ids(&context.ready_modules);
    let navigation = NavigationFacts {
        permissions: &context.permissions,
        scope_kind: &context.scope_kind,
        modules: &context.modules,
        beta: context.beta,
        available_app_ids: Some(&available_app_ids),
        admin_sections: None,
        can_manage_approvals: false,
    };
    let allowed = |item: &Destination| {
        let Some(required) = product_entry_capability(id, &item.path) else {
            return false;
        };
        (context.commercial_admission_deferred
            || context.capabilities.iter().any(|entry| entry == &required))
            && !(context.scope_kind == "department"
                && item.source == "commerce"
                && item.selection.get("view").map(String::as_str) == Some("stock"))
            && destination_available(&navigation, item)
    };
    let current_person = id == "people" && {
        let segments: Vec<&str> = path.split('/').collect();
        segments.len() >= 5
            && segments[0] == "people-organization"
            && segments[1] == "people"
            && segments[2] == "directory"
            && segments[3] == "person"
            && segments.get(5).is_none_or(|tail| {
                [
                    "profile",
                    "employment",
                    "compensation",
                    "history",
                    "working-time",
                ]
                .contains(tail)
                    && segments.len() == 6
            })
    };
    let collection_path = if current_person {
        "people-organization/people/directory/current"
    } else {
        path
    };
    if let Some(exact) = rows.iter().find(|item| item.path == collection_path) {
        return allowed(exact);
    }
    let prefix = format!("{path}/");
    let children: Vec<&Destination> = rows
        .iter()
        .filter(|item| {
            item.path.starts_with(&prefix) && destination_product(&item.path) == Some(id)
        })
        .collect();
    if !children.is_empty() {
        return children.iter().any(|item| allowed(item));
    }
    let collection = rows
        .iter()
        .filter(|item| path.starts_with(&format!("{}/", item.path)))
        .max_by_key(|item| item.path.len());
    collection.is_some_and(allowed)
}

/// TS `productOfficeLanding` port.
fn office_landing(
    definition: &LauncherProductDefinition,
    context: &LauncherLandingContext,
    rows: &[Destination],
) -> Option<String> {
    let landing = definition.landing.clone()?;
    if definition.id == "apps" {
        if feed_available(context) {
            return Some(landing);
        }
        if context.capabilities.iter().any(|c| c == "work.social")
            && !context.commercial_admission_deferred
            && !context.modules.is_empty()
        {
            return None;
        }
        return (context
            .ready_modules
            .iter()
            .any(|module| module == "operations")
            && (context.commercial_admission_deferred
                || context.capabilities.iter().any(|c| c == "work.today")))
        .then_some(landing);
    }
    if !definition
        .modules
        .iter()
        .any(|module| context.modules.contains(module) && context.ready_modules.contains(module))
    {
        return None;
    }
    if product_destination_available(&definition.id, &landing, context, rows) {
        return Some(landing);
    }
    rows.iter()
        .find(|item| {
            destination_product(&item.path) == Some(definition.id.as_str())
                && product_destination_available(&definition.id, &item.path, context, rows)
        })
        .map(|item| item.path.clone())
}

fn startup_landing_path(kind: StartupEntryKind) -> Option<String> {
    use StartupEntryKind as Kind;
    Some(
        match kind {
            Kind::ExpensePostingPrerequisites => "finance/setup/expenses",
            Kind::PayrollPostingPrerequisites => {
                "people-organization/people/payroll/settings/posting"
            }
            Kind::PeopleFinancialExpense => "finance/documents/expenses",
            Kind::PeopleFinancialPayroll => "people-organization/people/payroll/dashboard",
            Kind::AssetsFinancial => "services/assets/accounting",
            Kind::LearningWorkerStartup => "knowledge/learning/settings/learners",
            Kind::ProjectWorkerStartup => "projects-routines/projects/settings/workers",
            Kind::PosStartup => "pos/settings/startup",
            Kind::ManufacturingPostingSetup => "production/manufacturing/settings/posting",
            Kind::ManufacturingInitialPhysicalStockCount => {
                "production/manufacturing/settings/initial-stock"
            }
            Kind::InitialPhysicalStockCount => "customers-sales/sales/settings/initial-stock",
        }
        .to_owned(),
    )
}

const ENFORCEMENT_OWNERS: &[(&str, &str)] = &[
    ("apps", "APPS"),
    ("pos", "POS"),
    ("pms", "PMS"),
    ("finance", "FINANCE"),
    ("people", "PEOPLE"),
    ("sales", "COMMERCE"),
    ("supply", "COMMERCE"),
    ("assets", "ASSETS"),
    ("projects", "PROJECTS"),
    ("recruit", "TALENT"),
    ("learn", "LEARNING"),
    ("support", "SUPPORT"),
    ("service", "SERVICE"),
    ("legal", "LEGAL"),
    ("manufacturing", "MANUFACTURING"),
];

/// TS `developmentModuleAdmissionDeferred(id, process.env)`.
fn development_admission_deferred(product_id: &str) -> bool {
    let Some(owner) = ENFORCEMENT_OWNERS
        .iter()
        .find(|(id, _)| *id == product_id)
        .map(|(_, owner)| *owner)
    else {
        return false;
    };
    let origin = env("ERPX_PUBLIC_ORIGIN").unwrap_or_default();
    let exact_origin = origin == "https://console-dev-erpx.jesadakorn.com"
        || origin == "https://console-dev-erpx.jesadakorn.com/";
    exact_origin
        && env("ERPX_CONSOLE_RETIRED").as_deref() == Some("enabled")
        && env("ERPX_ENVIRONMENT").as_deref() == Some("local")
        && env("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("development")
        && env("ERPX_PRODUCT_ROUTING").as_deref() == Some("enabled")
        && env("ERPX_PRODUCT_SSO").as_deref() == Some("enabled")
        && env(&format!("ERPX_{owner}_PACKAGE_ENFORCEMENT"))
            .as_deref()
            .unwrap_or("disabled")
            == "disabled"
}

/// TS `holdingRoutingEnabled(process.env)`.
pub fn holding_routing_enabled() -> bool {
    env("ERPX_HOLDING_ROUTING").as_deref() == Some("enabled")
        && (oasis_demo_staging_enabled()
            || (env("ERPX_BUILD_DIR").as_deref() == Some(".build")
                && env("NEXT_PUBLIC_ERPX_OASIS_DEMO_ASSETS").as_deref() == Some("1")
                && env("ERPX_ENVIRONMENT").as_deref() == Some("staging")
                && env("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("staging"))
            || (env("ERPX_ENVIRONMENT").as_deref() == Some("local")
                && env("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("development")))
}

/// Public-profile holding hostnames (`holdingHosts` in
/// platform-contracts holding-hosts).
fn holding_origin(slug: &str) -> Option<&'static str> {
    match slug {
        "acme" => Some("https://acme.jesadakorn.com"),
        "northstar" => Some("https://northstar.jesadakorn.com"),
        "erpx" => Some("https://admin.jesadakorn.com"),
        "ezze" => Some("https://ezze-dev.jesadakorn.com"),
        _ => None,
    }
}

/// TS `holdingFrontUiUrl(value, app)` (public profile) port.
fn holding_front_url(value: &str, app: &str) -> Option<String> {
    let (path_part, suffix) = match value.find(['?', '#']) {
        Some(index) => (&value[..index], &value[index..]),
        None => (value, ""),
    };
    let mut segments: Vec<&str> = path_part
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.first() == Some(&"front") {
        segments.remove(0);
    }
    if segments.len() < 3 {
        return None;
    }
    let holding = segments[0];
    let company = segments[1];
    let origin = holding_origin(holding)?;
    let mut rest = &segments[2..];
    if matches!(rest.first(), Some(&"pos") | Some(&"pms")) {
        rest = &rest[1..];
    }
    if rest.is_empty() {
        return None;
    }
    let (mut branch, mut department, direct_department, tail_start) = match rest[0] {
        "holding" => (None, None, false, 1),
        "branches" => {
            let branch = *rest.get(1)?;
            if rest.get(2) == Some(&"departments") {
                let department = *rest.get(3)?;
                (Some(branch), Some(department), false, 4)
            } else {
                (Some(branch), None, false, 2)
            }
        }
        "departments" => {
            let department = *rest.get(1)?;
            (None, Some(department), true, 2)
        }
        _ => return None,
    };
    let tail: Vec<&str> = rest.iter().skip(tail_start).copied().collect();
    let mut parts: Vec<&str> = Vec::new();
    if let Some(branch) = branch.take() {
        parts.push(branch);
    } else if direct_department {
        parts.push("departments");
    }
    if let Some(department) = department.take() {
        parts.push(department);
    }
    parts.push(app);
    parts.extend(tail.iter().copied());
    let mut result = format!("{origin}/{}", parts.join("/"));
    if rest[0] == "holding" {
        match suffix.strip_prefix('?') {
            Some(query) => {
                let kept: Vec<&str> = query
                    .split('&')
                    .filter(|pair| !pair.is_empty() && !pair.starts_with("company="))
                    .collect();
                let mut merged = kept.join("&");
                if !merged.is_empty() {
                    merged.push('&');
                }
                merged.push_str(&format!("company={company}"));
                result.push('?');
                result.push_str(&merged);
            }
            None => {
                result.push_str(&format!("?company={company}{suffix}"));
                return Some(result);
            }
        }
        return Some(result);
    }
    result.push_str(suffix);
    Some(result)
}

pub fn company_address_routing(holding_slug: &str) -> bool {
    matches!(env("ERPX_COMPANY_ADDRESS_ROUTING").as_deref(), Some("enabled"))
        || env("ERPX_COMPANY_ADDRESS_ROUTING").as_deref() == Some(holding_slug)
}

pub fn holding_slug_for_host(host: &str) -> Option<&'static str> {
    match host {
        "acme.jesadakorn.com" => Some("acme"),
        "northstar.jesadakorn.com" => Some("northstar"),
        "admin.jesadakorn.com" => Some("erpx"),
        "ezze-dev.jesadakorn.com" => Some("ezze"),
        "acme.erpxbrowser.test:3102" => Some("acme"),
        "northstar.erpxbrowser.test:3102" => Some("northstar"),
        "admin.erpxbrowser.test:3102" => Some("erpx"),
        _ => None,
    }
}

const APP_KEYS: &[&str] = &[
    "apps", "pos", "pms", "finance", "people", "sales", "supply", "assets", "projects", "recruit",
    "learn", "support", "service", "legal", "manufacturing", "admin", "booking", "portal",
    "legal-portal", "forms",
];

fn app_key(value: &str) -> bool {
    APP_KEYS.contains(&value)
}

fn owner_root(app: &str) -> &'static str {
    match app {
        "finance" => "finance",
        "people" => "people-organization",
        "sales" => "customers-sales",
        "assets" => "services/assets",
        "projects" => "projects-routines",
        "recruit" => "people-organization/talent",
        "learn" => "knowledge/learning",
        "support" => "customers-sales/customers/service",
        "service" => "services/field-service",
        "legal" => "services/legal",
        "manufacturing" => "production",
        "admin" => "administration",
        "pos" => "pos",
        "pms" => "pms",
        _ => "",
    }
}

fn product_landing(app: &str) -> Option<&'static str> {
    PRODUCT_DEFINITIONS
        .iter()
        .find(|(id, _, _, _, _, _)| *id == app)
        .map(|(_, _, _, landing, _, _)| *landing)
}

fn owner_destination(app: &str, tail: &[&str]) -> String {
    if tail.is_empty() {
        return product_landing(app)
            .unwrap_or(if app == "admin" {
                "administration/technology/organization"
            } else {
                ""
            })
            .to_owned();
    }
    if app == "admin" && tail[0] == "erpx-management" {
        return tail.join("/");
    }
    let root = owner_root(app);
    let mut parts: Vec<&str> = Vec::new();
    if !root.is_empty() {
        parts.push(root);
    }
    parts.extend(tail.iter().copied());
    parts.join("/")
}

fn valid_segment_name(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(byte) if byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && bytes.all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
}

fn reserved_workspace_slug(slug: &str) -> bool {
    app_key(slug)
        || matches!(
            slug,
            "book"
                | "customer-portal"
                | "legal-portal"
                | "forms"
                | "departments"
                | "sso"
                | "api"
                | "_next"
                | "__erpx"
                | "login"
                | "logout"
                | "launch"
                | "choose-work-role"
                | "applications"
                | "account"
                | "provider"
                | "platform"
                | "robots.txt"
                | "manifest.webmanifest"
                | "brand"
                | "fonts"
                | "vendor"
        )
}

fn internal_workspace_base_holding(
    holding_slug: &str,
    branch_slug: Option<&str>,
    department_slug: Option<&str>,
) -> String {
    let mut base = format!("/holdings/{holding_slug}");
    if let Some(branch) = branch_slug {
        base.push_str(&format!("/branches/{branch}"));
    }
    if let Some(department) = department_slug {
        base.push_str(&format!("/departments/{department}"));
    }
    base
}

fn slug_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()))
}

struct CompanyAddressParts {
    branch: Option<String>,
    department: Option<String>,
    destination: String,
    tail: Vec<String>,
}

fn parse_company_address(segments: &[&str]) -> Option<CompanyAddressParts> {
    let company = segments.first()?;
    let is_workspace = |value: &str| slug_name(value) && !reserved_workspace_slug(value);
    if !is_workspace(company) {
        return None;
    }
    let product_index = segments.iter().skip(1).position(|value| app_key(value)).map(|index| index + 1);
    let index = product_index.unwrap_or(segments.len() - 1);
    let destination = segments[index];
    if index < 1 || index > 3 || destination.is_empty() {
        return None;
    }
    if product_index.is_none() && !is_workspace(destination) {
        return None;
    }
    let scope = &segments[1..index];
    if !scope.iter().all(|value| is_workspace(value)) {
        return None;
    }
    let (branch, department) = match scope.len() {
        2 => (Some(scope[0].to_owned()), Some(scope[1].to_owned())),
        _ => (None, None),
    };
    Some(CompanyAddressParts {
        branch,
        department,
        destination: destination.to_owned(),
        tail: segments[index + 1..].iter().map(|part| part.to_string()).collect(),
    })
}

fn company_address_path(
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    destination: &str,
    tail: &str,
) -> String {
    let mut parts: Vec<&str> = vec![company];
    if let Some(branch) = branch {
        parts.push(branch);
    }
    if let Some(department) = department {
        parts.push(department);
    }
    parts.push(destination);
    if !tail.is_empty() {
        parts.push(tail);
    }
    format!("/{}", parts.join("/"))
}

fn holding_path_matches(holding_slug: &str, pathname: &str) -> bool {
    if pathname == "/customer-portal/tickets" || pathname == "/customer-portal/tickets/" {
        return true;
    }
    let parts: Vec<&str> = pathname.split('/').filter(|part| !part.is_empty()).collect();
    let group = if parts.first() == Some(&"holdings") {
        parts.get(1).copied()
    } else if parts.len() >= 3 && parts[0] == "api" && matches!(parts[1], "v1" | "public") && parts[2] == "holdings" {
        parts.get(3).copied()
    } else if parts.first() == Some(&"front") {
        parts.get(1).copied()
    } else if parts.len() >= 3 && parts[0] == "api" && parts[1] == "v1" && parts[2] == "front" {
        parts.get(3).copied()
    } else if matches!(parts.first(), Some(&"book") | Some(&"customer-portal") | Some(&"legal-portal") | Some(&"forms")) {
        parts.get(1).copied()
    } else if parts.len() >= 4 && parts[0] == "api" && parts[1] == "public" && matches!(parts[2], "booking" | "marketing") {
        parts.get(3).copied()
    } else if parts.len() >= 3 && parts[0] == "api" && matches!(parts[1], "customer-portal" | "legal-portal") {
        parts.get(2).copied()
    } else {
        None
    };
    group.is_none_or(|slug| slug == holding_slug)
}

pub fn parse_holding_route_internal(
    holding_slug: &str,
    pathname: &str,
    company_in_path: bool,
) -> Option<String> {
    if holding_origin(holding_slug).is_none()
        || pathname.bytes().any(|byte| byte == b'\\' || (byte < 0x20) || byte == 0x7f)
    {
        return None;
    }
    let lowered = pathname.to_ascii_lowercase();
    if lowered.contains("%2f") || lowered.contains("%5c") || lowered.contains("%00") {
        return None;
    }
    let parts: Vec<&str> = pathname.split('/').filter(|part| !part.is_empty()).collect();
    if parts.iter().any(|part| matches!(*part, "." | "..")) {
        return None;
    }
    if parts.first() == Some(&"__erpx") {
        if parts.len() == 3 && app_key(parts[1]) && parts[2] == "erpx-push-sw.js" {
            return Some("/erpx-push-sw.js".into());
        }
        if parts.len() == 6
            && matches!(parts[1], "pos" | "pms")
            && parts[2] == "front"
            && parts[3] == holding_slug
            && valid_segment_name(parts[4])
            && parts[5] == "logo"
        {
            return Some(format!("/front/{holding_slug}/{}/{}/logo", parts[4], parts[1]));
        }
        if !app_key(parts.get(1).copied().unwrap_or_default())
            || !matches!(parts.get(2), Some(&"api") | Some(&"_next"))
        {
            return None;
        }
        let internal = format!("/{}", parts[2..].join("/"));
        return holding_path_matches(holding_slug, &internal).then_some(internal);
    }
    if parts.is_empty() {
        return Some("/product-entry".into());
    }
    let system_file = parts[0].starts_with("favicon.")
        || parts[0].starts_with("icon.")
        || parts[0].starts_with("icon-")
        || parts[0].starts_with("apple-icon.")
        || parts[0].starts_with("manifest.")
        || parts[0].starts_with("robots.");
    if matches!(parts[0], "api" | "_next" | "brand" | "fonts" | "vendor" | "erpx-push-sw.js")
        || system_file
    {
        return holding_path_matches(holding_slug, pathname).then(|| pathname.to_owned());
    }
    if matches!(parts[0], "sso" | "login" | "account" | "launch" | "choose-work-role" | "applications") {
        return Some(pathname.to_owned());
    }
    if parts[0] == "provider" {
        return (holding_slug == "erpx").then(|| pathname.to_owned());
    }
    if parts[0] == "admin" && matches!(parts.get(1), Some(&"launch") | Some(&"choose-work-role")) {
        return Some(pathname.to_owned());
    }
    if pathname == "/public/launch" {
        return Some(pathname.to_owned());
    }
    let ticket_core = pathname.strip_suffix('/').unwrap_or(pathname);
    let ticket_parts: Vec<&str> = ticket_core.split('/').filter(|part| !part.is_empty()).collect();
    let scoped_tickets = ticket_parts.len() == 3
        && ticket_parts[0] == "customer-portal"
        && ticket_parts[2] == "tickets";
    let public_tickets = ticket_parts.len() == 2
        && ticket_parts[0] == "customer-portal"
        && ticket_parts[1] == "tickets";
    if scoped_tickets || public_tickets {
        if scoped_tickets && ticket_parts[1] != holding_slug {
            return None;
        }
        return Some(format!("/customer-portal/{holding_slug}/tickets"));
    }
    if matches!(parts[0], "book" | "customer-portal" | "legal-portal" | "forms") {
        let rest = if parts.len() > 1 {
            format!("/{}", parts[1..].join("/"))
        } else {
            String::new()
        };
        return Some(format!("/{}/{holding_slug}{rest}", parts[0]));
    }
    if parts[0] == "holdings" {
        if !holding_path_matches(holding_slug, pathname) {
            return None;
        }
        let mut dest: &[&str] = if parts.len() > 2 { &parts[2..] } else { &[] };
        if dest.first() == Some(&"branches") {
            dest = if dest.len() > 2 { &dest[2..] } else { &[] };
        }
        if dest.first() == Some(&"departments") {
            dest = if dest.len() > 2 { &dest[2..] } else { &[] };
        }
        let app = if matches!(dest.first(), Some(&"administration") | Some(&"erpx-management")) {
            Some("admin")
        } else {
            destination_product(&dest.join("/"))
        };
        return app.map(|_| pathname.to_owned());
    }
    let company = parse_company_address(&parts);
    if company_in_path {
        if let Some(address) = &company {
            if app_key(&address.destination) {
                if matches!(address.destination.as_str(), "booking" | "portal" | "forms" | "legal-portal") {
                    return None;
                }
                if address.destination == "sales"
                    && address.tail.first().map(String::as_str) == Some("sales")
                {
                    return None;
                }
                let mut owner_tail: Vec<&str> = vec![];
                if address.destination == "sales"
                    && !address.tail.is_empty()
                    && !matches!(address.tail[0].as_str(), "customers" | "marketing" | "ecommerce")
                {
                    owner_tail.push("sales");
                }
                owner_tail.extend(address.tail.iter().map(String::as_str));
                return Some(format!(
                    "{}/{}",
                    internal_workspace_base_holding(holding_slug, address.branch.as_deref(), address.department.as_deref()),
                    owner_destination(&address.destination, &owner_tail)
                ));
            }
            let destination = address.destination.as_str();
            let plugin_ok = !destination.is_empty()
                && destination.len() <= 60
                && destination.as_bytes()[0].is_ascii_lowercase()
                && destination.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
            if plugin_ok {
                return Some(format!(
                    "{}/home",
                    internal_workspace_base_holding(holding_slug, address.branch.as_deref(), address.department.as_deref())
                ));
            }
        }
    }
    let (mut branch_slug, mut department_slug, mut offset) = (None, None, 0usize);
    if parts[0] == "departments" {
        department_slug = parts.get(1).copied();
        offset = 2;
    } else if !app_key(parts[0]) {
        branch_slug = Some(parts[0]);
        offset = 1;
        if !app_key(parts.get(offset).copied().unwrap_or_default()) {
            department_slug = parts.get(offset).copied();
            offset += 1;
        }
    }
    if branch_slug.is_some_and(|value| !valid_segment_name(value) || reserved_workspace_slug(value))
        || department_slug
            .is_some_and(|value| !valid_segment_name(value) || reserved_workspace_slug(value))
    {
        return None;
    }
    let app = parts.get(offset).copied()?;
    if !app_key(app) || matches!(app, "booking" | "portal" | "forms" | "legal-portal") {
        return None;
    }
    if branch_slug.is_none() && department_slug.is_none() && parts.len() == 1 {
        return Some("/product-entry".into());
    }
    let tail: Vec<&str> = if parts.len() > offset + 1 { parts[offset + 1..].to_vec() } else { Vec::new() };
    Some(format!(
        "{}/{}",
        internal_workspace_base_holding(holding_slug, branch_slug, department_slug),
        owner_destination(app, &tail)
    ))
}

fn split_value_url(value: &str) -> (String, String, String) {
    let hash_at = value.find('#');
    let (before_hash, hash) = match hash_at {
        Some(index) => (&value[..index], &value[index..]),
        None => (value, ""),
    };
    let (path_and_search, search) = match before_hash.find('?') {
        Some(index) => (&before_hash[..index], &before_hash[index..]),
        None => (before_hash, ""),
    };
    let pathname = match path_and_search.split_once("://") {
        Some((_, rest)) => match rest.find('/') {
            Some(index) => &rest[index..],
            None => "/",
        },
        None => path_and_search,
    };
    (pathname.to_owned(), search.to_owned(), hash.to_owned())
}

fn search_pairs(search: &str) -> Vec<String> {
    let query = search.strip_prefix('?').unwrap_or(search);
    if query.is_empty() {
        Vec::new()
    } else {
        query.split('&').filter(|pair| !pair.is_empty()).map(str::to_owned).collect()
    }
}

fn search_render(pairs: &[String]) -> String {
    if pairs.is_empty() {
        String::new()
    } else {
        format!("?{}", pairs.join("&"))
    }
}

fn search_set(search: &str, name: &str, value: &str) -> String {
    let mut pairs: Vec<String> = search_pairs(search)
        .into_iter()
        .filter(|pair| pair.split('=').next() != Some(name))
        .collect();
    pairs.push(format!("{name}={}", form_encode(value)));
    search_render(&pairs)
}

fn search_delete(search: &str, names: &[&str]) -> String {
    let pairs: Vec<String> = search_pairs(search)
        .into_iter()
        .filter(|pair| !names.contains(&pair.split('=').next().unwrap_or_default()))
        .collect();
    search_render(&pairs)
}

pub fn holding_ui_url(value: &str, company: Option<&str>, company_in_path: bool) -> Option<String> {
    let (pathname, search, hash) = split_value_url(value);
    let segments: Vec<&str> = pathname.split('/').collect();
    if segments.get(1) != Some(&"holdings") {
        return None;
    }
    let holding = segments.get(2).copied()?;
    let origin = holding_origin(holding)?;
    let mut index = 3;
    let branch = if segments.get(index) == Some(&"branches")
        && segments.get(index + 1).is_some_and(|part| !part.is_empty())
    {
        let value = segments.get(index + 1).copied();
        index += 2;
        value
    } else {
        None
    };
    let department = if segments.get(index) == Some(&"departments")
        && segments.get(index + 1).is_some_and(|part| !part.is_empty())
    {
        let value = segments.get(index + 1).copied();
        index += 2;
        value
    } else {
        None
    };
    let destination = if segments.len() > index {
        segments[index..].join("/")
    } else {
        "home".to_owned()
    };
    let destination = destination.trim_matches('/');
    let app: &str = if destination == "administration"
        || destination.starts_with("administration/")
        || destination == "erpx-management"
        || destination.starts_with("erpx-management/")
    {
        "admin"
    } else {
        destination_product(destination)?
    };
    let root = owner_root(app);
    let landing = product_landing(app);
    if company_in_path && company.is_some() {
        let company = company.unwrap();
        let tail: String = if Some(destination) == landing {
            String::new()
        } else if !root.is_empty() && (destination == root || destination.starts_with(&format!("{root}/"))) {
            destination[root.len()..].trim_start_matches('/').to_owned()
        } else {
            destination.to_owned()
        };
        let tail = if app == "sales" {
            tail.strip_prefix("sales/")
                .or_else(|| (tail == "sales").then_some(""))
                .unwrap_or(&tail)
                .to_owned()
        } else {
            tail
        };
        let cleaned = search_delete(&search, &["company", "companyId"]);
        return Some(format!(
            "{origin}{}{cleaned}{hash}",
            company_address_path(company, branch, department, app, &tail)
        ));
    }
    if app == "admin" {
        let rendered = if branch.is_none() && department.is_none() && company.is_some() {
            search_set(&search, "company", company.unwrap())
        } else {
            search
        };
        return Some(format!("{origin}{pathname}{rendered}{hash}"));
    }
    let feed = app == "apps" && destination == "home" && branch.is_none() && department.is_none();
    let tail: String = if landing == Some(destination) && !feed {
        String::new()
    } else if !root.is_empty() && (destination == root || destination.starts_with(&format!("{root}/"))) {
        destination[root.len()..].trim_start_matches('/').to_owned()
    } else {
        destination.to_owned()
    };
    let mut presentation: Vec<&str> = Vec::new();
    if let Some(branch) = branch {
        presentation.push(branch);
    } else if department.is_some() {
        presentation.push("departments");
    }
    if let Some(department) = department {
        presentation.push(department);
    }
    presentation.push(app);
    if !tail.is_empty() {
        presentation.push(&tail);
    }
    let rendered = if branch.is_none() && department.is_none() && company.is_some() {
        search_set(&search, "company", company.unwrap())
    } else {
        search
    };
    Some(format!("{origin}/{}{rendered}{hash}", presentation.join("/")))
}

pub fn holding_front_ui_url(value: &str, app: &str, company_in_path: bool) -> Option<String> {
    let (pathname, search, hash) = split_value_url(value);
    let mut segments: Vec<&str> = pathname.split('/').filter(|part| !part.is_empty()).collect();
    if segments.first() == Some(&"front") {
        segments.remove(0);
    }
    if segments.len() < 3 {
        return None;
    }
    let holding = segments[0];
    let company = segments[1];
    let origin = holding_origin(holding)?;
    let mut rest = &segments[2..];
    if matches!(rest.first(), Some(&"pos") | Some(&"pms")) {
        rest = &rest[1..];
    }
    if rest.is_empty() {
        return None;
    }
    let (branch, department, direct_department, tail_start) = match rest[0] {
        "holding" => (None, None, false, 1),
        "branches" => {
            let branch = *rest.get(1)?;
            if rest.get(2) == Some(&"departments") {
                let department = *rest.get(3)?;
                (Some(branch), Some(department), false, 4)
            } else {
                (Some(branch), None, false, 2)
            }
        }
        "departments" => {
            let department = *rest.get(1)?;
            (None, Some(department), true, 2)
        }
        _ => return None,
    };
    let tail = rest[tail_start.min(rest.len())..].join("/");
    if company_in_path {
        let cleaned = search_delete(&search, &["company", "companyId"]);
        return Some(format!(
            "{origin}{}{cleaned}{hash}",
            company_address_path(company, branch, department, app, &tail)
        ));
    }
    let mut parts: Vec<&str> = Vec::new();
    if let Some(branch) = branch {
        parts.push(branch);
    } else if direct_department {
        parts.push("departments");
    }
    if let Some(department) = department {
        parts.push(department);
    }
    parts.push(app);
    if !tail.is_empty() {
        parts.push(&tail);
    }
    let rendered = if rest[0] == "holding" {
        search_set(&search, "company", company)
    } else {
        search
    };
    Some(format!("{origin}/{}{rendered}{hash}", parts.join("/")))
}

/// Real product catalogue: platform definitions, office landings,
/// startup landings, entry capabilities, deferral, front URLs.
pub struct CatalogueSwitcherLauncherProductsPort;

impl SwitcherLauncherProductsPort for CatalogueSwitcherLauncherProductsPort {
    fn products(&self) -> Vec<LauncherProductDefinition> {
        PRODUCT_DEFINITIONS
            .iter()
            .map(
                |(entry_id, label, shell_front, landing, _, modules)| LauncherProductDefinition {
                    id: (*entry_id).to_owned(),
                    label: (*label).to_owned(),
                    shell_front: *shell_front,
                    landing: Some((*landing).to_owned()),
                    modules: modules.iter().map(|module| (*module).to_owned()).collect(),
                },
            )
            .collect()
    }

    fn deferred(&self, product_id: &str) -> bool {
        development_admission_deferred(product_id)
    }

    fn office_landing(
        &self,
        definition: &LauncherProductDefinition,
        context: &LauncherLandingContext,
    ) -> Option<String> {
        office_landing(definition, context, &destinations())
    }

    fn startup_landing(&self, kind: StartupEntryKind) -> Option<String> {
        startup_landing_path(kind)
    }

    fn entry_capability(&self, product_id: &str, landing: &str) -> Option<String> {
        product_entry_capability(product_id, landing)
    }

    fn holding_front_url(&self, target: &str, app: &str) -> Option<String> {
        holding_front_url(target, app)
    }
}

// ---------------------------------------------------------------------------
// Admin availability (identity adminWorkspaceAvailabilityReader port)
// ---------------------------------------------------------------------------

async fn company_authority(
    connection: &mut PgConnection,
    company_id: &str,
    assignment: &LauncherAssignmentRef,
    permission: &str,
    now: i64,
) -> Result<bool, BusinessError> {
    let values = [
        json!(assignment.id),
        json!(company_id),
        json!(permission),
        json!(now),
        json!(now),
    ];
    Ok(
        planned_first(connection, "pc_staff_company_authority", &values)
            .await?
            .is_some(),
    )
}

/// TS `companyAuthority(actor, roles)` permission resolution.
fn company_authority_permission(roles: &[&str]) -> String {
    if roles.contains(&"it_admin") {
        "ai.manage".to_owned()
    } else if roles.len() == 2 && roles.contains(&"hr_admin") {
        "organization.manage".to_owned()
    } else {
        permission_for_roles(roles)
    }
}

async fn actor_scope_current(
    connection: &mut PgConnection,
    company_id: &str,
    assignment: &LauncherAssignmentRef,
    user_id: &str,
    authority: &IamAuthorityFacts,
    context: &LauncherAdminContext,
) -> Result<bool, BusinessError> {
    let optional_int = |value: Option<i64>| value.map(Value::from).unwrap_or(Value::Null);
    let mut values = vec![
        json!(company_id),
        context
            .branch_id
            .as_deref()
            .map(Value::from)
            .unwrap_or(Value::Null),
        context
            .department_id
            .as_deref()
            .map(Value::from)
            .unwrap_or(Value::Null),
        json!(assignment.id),
        json!(user_id),
        json!(assignment.role),
        Value::Null,
        Value::Null,
        json!(authority.role_revision),
        json!(authority.role_revision),
        Value::Null,
        json!(company_id),
        json!(user_id),
        json!(authority.identity_version),
        json!(company_id),
        json!(user_id),
        json!(authority.identity_version),
        optional_int(authority.emergency_until),
        optional_int(authority.emergency_until),
    ];
    let kind = if let Some(hr_version) = authority.hr_appointment_version {
        values.extend([
            json!(company_id),
            json!(company_id),
            json!(hr_version),
            json!(user_id),
        ]);
        "pc_admin_workspace_actor_scope_hr"
    } else {
        "pc_admin_workspace_actor_scope"
    };
    values.extend([
        json!(assignment.id),
        json!(company_id),
        json!(assignment.version),
    ]);
    Ok(planned_first(connection, kind, &values).await?.is_some())
}

fn admin_owner_module(source: &str, section: &str, iam_read: bool) -> &'static str {
    if source == "technology" {
        if iam_read {
            "identity_access"
        } else {
            "organization"
        }
    } else if source == "agents" {
        "agent"
    } else if section == "brand" {
        "brand"
    } else if section == "approvals" {
        "operations"
    } else if section == "usage" || section == "ai" {
        "identity_access"
    } else if source == "settings/notifications" {
        "collaboration"
    } else {
        "identity_access"
    }
}

/// Real admin availability: per-assignment actor scope, administration
/// sections, ready administration destinations intersecting the target.
pub struct PgSwitcherAdminAvailabilityPort;

impl SwitcherAdminAvailabilityPort for PgSwitcherAdminAvailabilityPort {
    fn admin_available<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding_id: &'a str,
        target: &'a AdminWorkspaceTarget,
        context: &'a LauncherAdminContext,
        now: i64,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let identity_present = !context.user_id.is_empty();
            if target.kind == AdminWorkspaceKind::Management {
                if holding_id != "h003" || context.scope_kind != "holding" {
                    return Ok(false);
                }
                for assignment in &context.assignments {
                    if assignment.version < 1 {
                        continue;
                    }
                    let Some(authority) = load_iam_authority(
                        connection,
                        &target.company_id,
                        &context.user_id,
                        &assignment.role,
                        context.session_id.as_deref(),
                        now,
                    )
                    .await?
                    else {
                        continue;
                    };
                    if has_permission(
                        &authority.permissions,
                        Some(&assignment.scope_kind),
                        identity_present,
                        "manage_erpx.access",
                    ) {
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            let beta = beta_enabled(connection, &target.company_id).await?;
            let rows = destinations();
            for assignment in &context.assignments {
                if assignment.version < 1 {
                    continue;
                }
                let Some(authority) = load_iam_authority(
                    connection,
                    &target.company_id,
                    &context.user_id,
                    &assignment.role,
                    context.session_id.as_deref(),
                    now,
                )
                .await?
                else {
                    continue;
                };
                if !actor_scope_current(
                    connection,
                    &target.company_id,
                    assignment,
                    &context.user_id,
                    &authority,
                    context,
                )
                .await?
                {
                    continue;
                }
                let owner = company_authority(
                    connection,
                    &target.company_id,
                    assignment,
                    &company_authority_permission(&["holding_owner"]),
                    now,
                )
                .await?;
                let company_manager = company_authority(
                    connection,
                    &target.company_id,
                    assignment,
                    "organization.manage",
                    now,
                )
                .await?;
                let manage_ai = company_authority(
                    connection,
                    &target.company_id,
                    assignment,
                    &company_authority_permission(&["holding_owner", "it_admin"]),
                    now,
                )
                .await?;
                let manage_people = if beta {
                    owner
                } else {
                    has_permission(
                        &authority.permissions,
                        Some(&assignment.scope_kind),
                        identity_present,
                        "people.manage",
                    )
                };
                let holding_workspace = context.scope_kind == "holding";
                let mut sections: Vec<String> = Vec::new();
                if manage_people {
                    sections.push("people".to_owned());
                }
                if company_manager || (beta && owner) {
                    sections.push("organization".to_owned());
                }
                if holding_workspace && (!beta || company_manager) {
                    sections.push("approvals".to_owned());
                }
                if holding_workspace && owner {
                    sections.push("usage".to_owned());
                }
                if holding_workspace && manage_ai {
                    if owner {
                        sections.push("ai".to_owned());
                    } else {
                        sections.insert(0, "ai".to_owned());
                    }
                }
                let modules = effective_modules(assignment, &authority.permissions, beta)?;
                if modules.iter().any(|module| module == "brand")
                    && has_permission(
                        &authority.permissions,
                        Some(&assignment.scope_kind),
                        identity_present,
                        "records.read",
                    )
                {
                    sections.push("brand".to_owned());
                }
                sections.push("feedback".to_owned());
                let iam_read = has_permission(
                    &authority.permissions,
                    Some(&assignment.scope_kind),
                    identity_present,
                    "iam.read",
                );
                let navigation = NavigationFacts {
                    permissions: &authority.permissions,
                    scope_kind: &context.scope_kind,
                    modules: &modules,
                    beta,
                    available_app_ids: None,
                    admin_sections: Some(&sections),
                    can_manage_approvals: company_manager,
                };
                let mut paths: Vec<String> = Vec::new();
                for item in rows
                    .iter()
                    .filter(|item| item.path.starts_with("administration/"))
                {
                    if !destination_available(&navigation, item) {
                        continue;
                    }
                    let section = item
                        .selection
                        .get("section")
                        .map(String::as_str)
                        .unwrap_or("");
                    let owner_module = admin_owner_module(&item.source, section, iam_read);
                    if production_module_enabled(connection, &target.company_id, owner_module)
                        .await?
                    {
                        paths.push(item.path.clone());
                    }
                }
                let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                if admin_target_allowed(target, &path_refs) {
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(package: &str, state: &str, starts_at: i64, ends_at: Option<i64>) -> PurchaseGrant {
        PurchaseGrant {
            package_id: package.to_owned(),
            package_version: 1,
            state: state.to_owned(),
            starts_at,
            ends_at,
        }
    }

    fn landing_context(
        modules: &[&str],
        ready: &[&str],
        capabilities: &[&str],
        permissions: &[&str],
    ) -> LauncherLandingContext {
        LauncherLandingContext {
            role: "employee".into(),
            permissions: permissions
                .iter()
                .map(|entry| (*entry).to_owned())
                .collect(),
            scope_kind: "holding".into(),
            modules: modules.iter().map(|entry| (*entry).to_owned()).collect(),
            ready_modules: ready.iter().map(|entry| (*entry).to_owned()).collect(),
            beta: false,
            commercial_admission_deferred: false,
            capabilities: capabilities
                .iter()
                .map(|entry| (*entry).to_owned())
                .collect(),
        }
    }

    #[test]
    fn finance_entry_values_match_registered_bind_counts() {
        let assignment = LauncherAssignmentRef {
            id: "a1".into(),
            role: "auditor".into(),
            version: 2,
            modules: vec!["finance".into()],
            scope_kind: "holding".into(),
        };
        let scope = LauncherStartupScope {
            scope_kind: "holding".into(),
            branch_id: None,
            department_id: None,
            user_id: "u1".into(),
            session_id: Some("s1".into()),
        };
        let cases = [
            (
                "finance_rd_expense_posting_prerequisites_product_entry",
                finance_entry_values("c1", &assignment, &scope, &[]),
            ),
            (
                "finance_rd_payroll_posting_prerequisites_product_entry",
                finance_entry_values("c1", &assignment, &scope, &[]),
            ),
            (
                "finance_rd_assets_financial_product_entry",
                assets_entry_values("c1", &assignment, &scope),
            ),
        ];
        for (kind, values) in cases {
            assert_eq!(
                values.len(),
                erpx_finance_server::public::native_finance_read::read_statement(kind)
                    .expect(kind)
                    .bind_count,
                "{kind}"
            );
        }
        let assets = assets_entry_values("c1", &assignment, &scope);
        assert!(assets[8].is_null() && assets[9].is_null());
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
    fn purchase_purposes_follow_ts_rules() {
        let now = 1_000;
        let active = vec![grant("finance", "active", 100, None)];
        let facts = launcher_purchase_facts(&active, &[], now);
        assert_eq!(facts.visible_products, vec!["finance"]);
        assert_eq!(facts.purpose("finance.accounting"), Some("new-work"));
        assert_eq!(facts.purpose("foundation.identity"), Some("new-work"));

        // Expired (draining) grant: no new-work, history retains the right.
        let expired = vec![grant("finance", "active", 100, Some(500))];
        let facts = launcher_purchase_facts(&expired, &[], now);
        assert_eq!(facts.purpose("finance.accounting"), Some("settle-existing"));
        assert!(facts.visible_products.contains(&"finance".to_owned()));

        // Inactive grant proves nothing, even for history.
        let inactive = vec![grant("finance", "inactive", 100, None)];
        let facts = launcher_purchase_facts(&inactive, &[], now);
        assert_eq!(facts.purpose("finance.accounting"), None);
        assert!(facts.visible_products.is_empty());

        // Addon without its base package dependency is denied.
        let addon_only = vec![grant("people-payroll", "active", 100, None)];
        let facts = launcher_purchase_facts(&addon_only, &[], now);
        assert_eq!(facts.purpose("people.payroll"), None);

        let with_base = vec![
            grant("people", "active", 100, None),
            grant("people-payroll", "active", 100, None),
        ];
        let facts = launcher_purchase_facts(&with_base, &[], now);
        assert_eq!(facts.purpose("people.payroll"), Some("new-work"));

        // Retained history right survives an inactive current grant.
        let retained = vec![PurchaseHistoryRight {
            package_id: "finance".into(),
            package_version: 1,
            source_grant_version: 3,
            source_event_id: "evt-1".into(),
            retained_at: 900,
        }];
        let facts = launcher_purchase_facts(&inactive, &retained, now);
        assert_eq!(facts.purpose("finance.accounting"), Some("history"));
        assert_eq!(facts.visible_products, vec!["finance"]);
    }

    #[test]
    fn entry_capability_matches_ts_switch() {
        let cases: &[(&str, &str, Option<&str>)] = &[
            (
                "finance",
                "finance/documents/expenses",
                Some("people.expenses"),
            ),
            (
                "finance",
                "finance/documents/sales/invoices",
                Some("finance.accounting"),
            ),
            (
                "finance",
                "finance/accounting/engines",
                Some("finance.advanced"),
            ),
            ("apps", "posts/post-1", Some("work.social")),
            ("apps", "leave", Some("people.workforce")),
            ("apps", "inbox/messages", Some("work.messages")),
            ("apps", "calendar/mine", Some("work.calendar")),
            (
                "people",
                "people-organization/people/payroll/dashboard",
                Some("people.payroll"),
            ),
            (
                "sales",
                "customers-sales/sales/documents/quote",
                Some("sales.quotes"),
            ),
            (
                "manufacturing",
                "production/manufacturing/settings/posting",
                Some("manufacturing.costs"),
            ),
            (
                "manufacturing",
                "production/manufacturing/settings/initial-stock",
                Some("inventory.stock-core"),
            ),
            ("pos", "sale", Some("pos.sales")),
            ("pms", "pms/minibar", Some("pms.minibar")),
            ("finance", "purchasing/orders", None),
        ];
        for (id, path, expected) in cases {
            assert_eq!(
                product_entry_capability(id, path).as_deref(),
                *expected,
                "{id} {path}"
            );
        }
    }

    #[test]
    fn holding_front_url_rewrites_front_targets() {
        assert_eq!(
            holding_front_url("/acme/comp-a/holding/", "pos").as_deref(),
            Some("https://acme.jesadakorn.com/pos?company=comp-a")
        );
        assert_eq!(
            holding_front_url("/acme/comp-a/branches/main/", "pms").as_deref(),
            Some("https://acme.jesadakorn.com/main/pms")
        );
        assert_eq!(
            holding_front_url(
                "/northstar/comp-a/branches/main/departments/ops/sale",
                "pos"
            )
            .as_deref(),
            Some("https://northstar.jesadakorn.com/main/ops/pos/sale")
        );
        assert_eq!(holding_front_url("/unknown/comp-a/holding/", "pos"), None);
    }

    #[test]
    fn holding_route_and_ui_ports_follow_ts_public_profile() {
        assert_eq!(holding_slug_for_host("acme.jesadakorn.com"), Some("acme"));
        assert_eq!(holding_slug_for_host("admin.jesadakorn.com"), Some("erpx"));
        assert_eq!(holding_slug_for_host("unknown.test"), None);
        assert_eq!(
            holding_slug_for_host("acme.erpxbrowser.test:3102"),
            Some("acme")
        );
        assert_eq!(
            holding_slug_for_host("northstar.erpxbrowser.test:3102"),
            Some("northstar")
        );
        assert_eq!(holding_slug_for_host("admin.erpxbrowser.test:3102"), Some("erpx"));
        assert_eq!(holding_slug_for_host("acme.erpxbrowser.test"), None);
        assert_eq!(holding_slug_for_host("acme.erpxbrowser.test:3103"), None);
        assert_eq!(holding_slug_for_host("account.erpxbrowser.test:3102"), None);
        assert_eq!(holding_slug_for_host("ezze-dev.erpxbrowser.test:3102"), None);

        assert_eq!(
            parse_holding_route_internal("acme", "/production/manufacturing", false).as_deref(),
            Some("/holdings/acme/branches/production/production/manufacturing")
        );
        assert_eq!(
            parse_holding_route_internal("acme", "/manufacturing/orders", false).as_deref(),
            Some("/holdings/acme/production/orders")
        );
        assert_eq!(
            parse_holding_route_internal("acme", "/bangkok/finance", false).as_deref(),
            Some("/holdings/acme/branches/bangkok/finance/documents")
        );
        assert_eq!(
            parse_holding_route_internal("acme", "/sales/orders", false).as_deref(),
            Some("/holdings/acme/customers-sales/orders")
        );
        assert_eq!(
            parse_holding_route_internal("acme", "/holdings/acme/production/orders", false).as_deref(),
            Some("/holdings/acme/production/orders")
        );
        assert_eq!(
            parse_holding_route_internal("acme", "/holdings/northstar/production/orders", false),
            None
        );
        assert_eq!(
            parse_holding_route_internal("acme", "/", false).as_deref(),
            Some("/product-entry")
        );
        assert_eq!(
            parse_holding_route_internal("acme", "/account/continue", false).as_deref(),
            Some("/account/continue")
        );
        assert_eq!(
            parse_holding_route_internal("acme", "/unknownslug/manufacturing/orders", false).as_deref(),
            Some("/holdings/acme/branches/unknownslug/production/orders")
        );
        assert_eq!(
            parse_holding_route_internal("acme", "/comp-a/manufacturing/orders", true).as_deref(),
            Some("/holdings/acme/production/orders")
        );
        assert_eq!(parse_holding_route_internal("unknown", "/sales", false), None);

        assert_eq!(
            holding_ui_url("/holdings/acme/production/orders/123", None, false).as_deref(),
            Some("https://acme.jesadakorn.com/manufacturing/orders/123")
        );
        assert_eq!(
            holding_ui_url("/holdings/acme/production/manufacturing", None, false).as_deref(),
            Some("https://acme.jesadakorn.com/manufacturing")
        );
        assert_eq!(
            holding_ui_url("/holdings/acme/administration/users", Some("c1"), false).as_deref(),
            Some("https://acme.jesadakorn.com/holdings/acme/administration/users?company=c1")
        );
        assert_eq!(
            holding_ui_url("/holdings/acme/home", None, false).as_deref(),
            Some("https://acme.jesadakorn.com/apps/home")
        );
        assert_eq!(holding_ui_url("/other", None, false), None);
        assert_eq!(holding_ui_url("/holdings/unknown/production/orders", None, false), None);
        assert_eq!(
            holding_ui_url("/holdings/acme/production/orders?companyId=c1&x=1", Some("comp-a"), true)
                .as_deref(),
            Some("https://acme.jesadakorn.com/comp-a/manufacturing/orders?x=1")
        );
        assert_eq!(
            holding_ui_url("/holdings/acme/finance/documents", Some("acme-co"), false).as_deref(),
            Some("https://acme.jesadakorn.com/finance?company=acme-co")
        );
        assert_eq!(
            holding_ui_url(
                "/holdings/acme/branches/bangkok/departments/accounting/finance/reports/company?tag=a&tag=b#totals",
                None,
                false
            )
            .as_deref(),
            Some("https://acme.jesadakorn.com/bangkok/accounting/finance/reports/company?tag=a&tag=b#totals")
        );

        assert_eq!(
            holding_front_ui_url("/acme/comp-a/holding/", "pos", false).as_deref(),
            Some("https://acme.jesadakorn.com/pos?company=comp-a")
        );
        assert_eq!(
            holding_front_ui_url("https://acme.jesadakorn.com/acme/comp-a/holding/", "pos", false)
                .as_deref(),
            Some("https://acme.jesadakorn.com/pos?company=comp-a")
        );
        assert_eq!(
            holding_front_ui_url("/acme/comp-a/holding/sale?companyId=x", "pos", true).as_deref(),
            Some("https://acme.jesadakorn.com/comp-a/pos/sale")
        );
    }

    #[test]
    fn office_landings_follow_ts_rules() {
        let rows = destinations();
        assert!(rows.len() > 150, "registry rows: {}", rows.len());
        let catalogue = CatalogueSwitcherLauncherProductsPort;
        let apps = product_definition("apps").expect("apps definition");
        let work = landing_context(&["operations"], &["operations"], &["work.today"], &[]);
        assert_eq!(
            catalogue.office_landing(&apps, &work).as_deref(),
            Some("home")
        );
        let feed = landing_context(
            &["collaboration"],
            &["collaboration"],
            &["work.social"],
            &[],
        );
        assert_eq!(
            catalogue.office_landing(&apps, &feed).as_deref(),
            Some("home")
        );

        let finance = product_definition("finance").expect("finance definition");
        let finance_context = landing_context(
            &["finance"],
            &["finance"],
            &["finance.accounting"],
            &["finance.read"],
        );
        assert_eq!(
            catalogue
                .office_landing(&finance, &finance_context)
                .as_deref(),
            Some("finance/documents")
        );
        let no_ready = landing_context(
            &["finance"],
            &[],
            &["finance.accounting"],
            &["finance.read"],
        );
        assert_eq!(catalogue.office_landing(&finance, &no_ready), None);
    }

    #[test]
    fn startup_presentation_predicates_match_ts() {
        let perms = |values: &[&str]| {
            values
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<String>>()
        };
        assert!(expense_presentation_allowed(
            &["finance".into()],
            &perms(&["finance.read", "finance.write"])
        ));
        assert!(!expense_presentation_allowed(
            &["finance".into()],
            &perms(&["finance.read"])
        ));
        assert!(payroll_presentation_allowed(
            &["finance".into()],
            &perms(&["finance.approve"])
        ));
        assert!(people_financial_presentation_allowed(
            &["finance".into()],
            &perms(&["expense.read", "expense.prepare"]),
            true
        ));
        assert!(!people_financial_presentation_allowed(
            &["finance".into()],
            &perms(&["expense.read"]),
            true
        ));
        assert!(people_financial_presentation_allowed(
            &["finance".into()],
            &perms(&["finance.pay", "payroll.payment.read"]),
            false
        ));
    }

    #[test]
    fn catalogue_covers_every_product_and_startup_kind() {
        let catalogue = CatalogueSwitcherLauncherProductsPort;
        for (id, _, _, _, _, _) in PRODUCT_DEFINITIONS {
            assert!(product_definition(id).is_some(), "{id}");
        }
        assert_eq!(catalogue.products().len(), PRODUCT_DEFINITIONS.len());
        for kind in super::super::account_switcher_launcher::STARTUP_ENTRY_KINDS {
            assert!(catalogue.startup_landing(kind).is_some(), "{kind:?}");
        }
        assert_eq!(
            company_authority_permission(&["holding_owner", "it_admin"]),
            "ai.manage"
        );
        assert_eq!(
            admin_owner_module("technology", "", true),
            "identity_access"
        );
        assert_eq!(admin_owner_module("technology", "", false), "organization");
        assert_eq!(
            admin_owner_module("settings", "usage", false),
            "identity_access"
        );
    }

    #[test]
    fn entry_path_bounds_count_unicode_scalars() {
        let landing = "projects-routines/projects/settings/workers";
        assert!(worker_startup_entry(
            &format!("{landing}/{}", "é".repeat(180)),
            landing
        ));
        assert!(!worker_startup_entry(
            &format!("{landing}/{}", "é".repeat(181)),
            landing
        ));
        assert!(worker_startup_entry(
            &format!("{landing}/{}", "😀".repeat(180)),
            landing
        ));
        let portal = "customers-sales/customers/service/portal";
        assert!(support_ticket_portal_entry(&format!(
            "{portal}/{}",
            "ก".repeat(200)
        )));
        assert!(!support_ticket_portal_entry(&format!(
            "{portal}/{}",
            "ก".repeat(201)
        )));
        let stock = "production/manufacturing/settings/initial-stock";
        assert!(stock_count_entry(
            &format!("{stock}/count-{}", "a".repeat(190)),
            stock
        ));
        assert!(!stock_count_entry(
            &format!("{stock}/count-{}", "a".repeat(191)),
            stock
        ));
    }

    #[test]
    fn legacy_compatibility_gates_on_published_permissions() {
        let perms: Vec<String> = ["iam.read"]
            .iter()
            .map(|entry| (*entry).to_owned())
            .collect();
        assert_eq!(
            legacy_compatibility_modules(&perms, "holding", &["iam".into()]),
            vec!["identity_access"]
        );
        assert!(legacy_compatibility_modules(&perms, "holding", &["finance".into()]).is_empty());
    }
}
