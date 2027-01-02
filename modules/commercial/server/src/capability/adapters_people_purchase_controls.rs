//! Pg-backed People purchase controls: the Commercial facts behind the
//! retained TS `peoplePurchaseControls(actor)`
//! (`modules/people-payroll/server/src/adapters/people-purchases.ts:94-99`).
//!
//! TS resolution, mirrored exactly:
//! - mode from `ERPX_PEOPLE_PACKAGE_ENFORCEMENT` (`peoplePackageEnforcementMode`,
//!   `development-package-enforcement.ts:8-14,20`), default `disabled`;
//!   invalid values and non-local enablement fail closed `503`;
//! - when the mode is not `disabled`, `current(actor, ...)` runs the
//!   no-permission current-authority read
//!   (`people_payroll_rd_people_current_allowed`, retained SQL in
//!   `modules/people-payroll/server/src/adapters/native_read_sql.rs:6019`):
//!   binds `[assignmentId, userId, role, companyId, branchId, departmentId]`,
//!   a miss is `403 PEOPLE_ACCESS_CHANGED`. The guard-write batch TS runs
//!   after that read (`workContextGuards`/`iamMutationGuards`/
//!   `clearWorkflowCommandAssertions` via `runPpEffects`) has no native
//!   writer and is read-equivalent-skipped, the same posture as the
//!   collaboration calendar port (`require_people_current_on`);
//! - `readPurchasedAccesses` over
//!   `["people.directory", "people.lifecycle", "foundation.identity"]`
//!   sharing one Company purchase/history snapshot, via the existing
//!   [`PgCapabilityDecisionReader::accesses`] (disabled reads no facts and
//!   returns revision `"disabled"`; shadow allows all and observes codes);
//! - output is the minimal presentation object only:
//!   `{directory, lifecycle, identity}`, each
//!   `{newWork, settleExisting, history, revision}` (codes dropped exactly
//!   as the TS `minimal()` projection).
//!
//! Dependency direction: this crate does not depend on the people-payroll
//! server crate, so no `PurchaseControlsPort` impl lives here. Composition
//! (which depends on both crates) supplies a trait adapter delegating to
//! [`PgPeoplePurchaseControls`]; see `.scratch/dev/lanes/r11w11/REPORT.md`
//! and `.scratch/dev/lanes/r11w14/REPORT.md`. Two entries mirror the two
//! trait shapes: `purchase_controls(company, user)` stays fail-closed
//! outside disabled mode (no actor binds), while the actor-bound
//! `purchase_controls_for_actor(actor, now)` is exact in every mode.

use crate::adapters::capability_decision_postgres::PgCapabilityDecisionReader;
use crate::adapters::native_lane_37::domain::valid_id;
use crate::adapters::package_catalogue::current_package_catalogue;
use crate::application::capability_decision::{PurchasedAccess, purchased_accesses};
use crate::application::purchases::CompanyPurchaseFacts;
use crate::domain::packages::{CommercialCatalogue, PackageEnforcementMode};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::Arc,
};

pub type PeoplePurchaseControlsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

/// Capabilities in TS `peoplePurchaseControls` order.
pub const PEOPLE_PURCHASE_CAPABILITIES: [&str; 3] = [
    "people.directory",
    "people.lifecycle",
    "foundation.identity",
];
const KEYS: [&str; 3] = ["directory", "lifecycle", "identity"];

/// Retained `people_payroll_rd_people_current_allowed` SQL, `?` translated
/// to `$1..$6` in bind order `[assignment_id, user_id, role, company_id,
/// branch_id, department_id]` (NULLs fail closed to a miss).
pub const SQL_PEOPLE_CURRENT_ALLOWED_PG: &str = "SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.id=$1 AND a.user_id=$2 AND a.role=$3 AND a.company_id=people_owner_scope.company_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=a.role AND role.company_id IN ('*',a.company_id) AND role.status='active') AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=people_owner_scope.branch_id OR a.scope_kind='department' AND a.scope_node_id=people_owner_scope.department_id)) allowed FROM (SELECT $4::text company_id,$5::text branch_id,$6::text department_id) people_owner_scope";

/// The `WorkContext` fields TS `current()` binds. `None` binds SQL NULL and
/// fails closed to a miss, exactly as a NULL bind does in TS.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PeopleControlsActor {
    pub assignment_id: Option<String>,
    pub user_id: String,
    pub role: Option<String>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCIAL_PEOPLE_PURCHASE_CONTROLS_INVALID",
        "Use one bounded People purchase-controls selection.",
    )
}

fn unavailable(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        code,
        "The People purchase controls are unavailable.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PEOPLE_ACCESS_CHANGED",
        "Choose a current authorized People work role.",
    )
}

/// `ERPX_PEOPLE_PACKAGE_ENFORCEMENT` resolution mirroring TS
/// `peoplePackageEnforcementMode`
/// (`development-package-enforcement.ts:8-14,20`): disabled unless
/// explicitly set; a non-disabled mode is honored only in the local
/// environment; anything else fails closed.
pub fn people_enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    people_enforcement_mode_from(
        std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT").ok().as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

fn people_enforcement_mode_from(
    raw: Option<&str>,
    environment: Option<&str>,
) -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match raw.unwrap_or("disabled") {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => return Err(unavailable("PACKAGE_ENFORCEMENT_CONFIGURATION")),
    };
    if mode != PackageEnforcementMode::Disabled && environment != Some("local") {
        return Err(unavailable("PACKAGE_ENFORCEMENT_ENVIRONMENT"));
    }
    Ok(mode)
}

/// TS `minimal()`: only the four presentation fields, never codes, grants
/// or history bodies.
fn minimal(access: &PurchasedAccess) -> Value {
    json!({
        "newWork": access.new_work,
        "settleExisting": access.settle_existing,
        "history": access.history,
        "revision": access.revision,
    })
}

/// `{directory, lifecycle, identity}` in TS order. A missing capability is
/// an unmatched branch and fails closed; TS would destructure `undefined`
/// there, which no caller may turn into a fabricated control.
fn controls_value(accesses: &BTreeMap<String, PurchasedAccess>) -> Result<Value, BusinessError> {
    let mut object = Map::new();
    for (capability, key) in PEOPLE_PURCHASE_CAPABILITIES.iter().zip(KEYS) {
        let Some(access) = accesses.get(*capability) else {
            return Err(unavailable(
                "COMMERCIAL_PEOPLE_PURCHASE_CONTROLS_UNAVAILABLE",
            ));
        };
        object.insert(key.to_owned(), minimal(access));
    }
    Ok(Value::Object(object))
}

/// Pure mode core of the actor-bound entry: one already-read purchase
/// snapshot shaped per mode, exactly as TS `readPurchasedAccesses`
/// (`purchase-boundary-client.ts:70-83`). Disabled reads no facts (the
/// snapshot is ignored, never validated) and returns the disabled
/// contract; shadow allows all purposes over the observed decisions;
/// enforced returns the per-purpose decisions as flags (the TS read path
/// never throws on a denial — only `checkPurchasedCapability` does). All
/// three capabilities share the one snapshot revision.
fn actor_controls_from_facts(
    mode: PackageEnforcementMode,
    company: &str,
    catalogue: &CommercialCatalogue,
    facts: &CompanyPurchaseFacts,
    now: TimestampMillis,
) -> Result<Value, BusinessError> {
    if mode == PackageEnforcementMode::Disabled {
        return disabled_controls(catalogue, company);
    }
    let accesses = purchased_accesses(
        catalogue,
        facts,
        company,
        &PEOPLE_PURCHASE_CAPABILITIES.map(str::to_owned),
        mode,
        now,
    )?;
    controls_value(&accesses)
}

/// Disabled-mode controls: no facts are read (`purchased_accesses` returns
/// the explicit disabled contract before touching the catalogue facts).
fn disabled_controls(
    catalogue: &CommercialCatalogue,
    company: &str,
) -> Result<Value, BusinessError> {
    let accesses = purchased_accesses(
        catalogue,
        &CompanyPurchaseFacts {
            grants: Vec::new(),
            history: Vec::new(),
        },
        company,
        &PEOPLE_PURCHASE_CAPABILITIES.map(str::to_owned),
        PackageEnforcementMode::Disabled,
        TimestampMillis::new(0),
    )?;
    controls_value(&accesses)
}

/// Trait-shaped branch (`PurchaseControlsPort::purchase_controls(company,
/// user)` in people-payroll). The trait carries no actor binds, so the
/// retained current-authority check cannot be reproduced from
/// `(company, user)` alone: disabled mode is served exactly (TS reads no
/// facts and skips `current()` there), and every other mode fails closed
/// instead of inventing an assignment. Composition must widen the trait
/// or call [`PgPeoplePurchaseControls::people_purchase_controls`] with the
/// request actor for shadow/enforced.
fn trait_mode_controls(
    mode: PackageEnforcementMode,
    company: &str,
    user: &str,
    catalogue: &CommercialCatalogue,
) -> Result<Value, BusinessError> {
    if !valid_id(company) || !valid_id(user) {
        return Err(invalid());
    }
    match mode {
        PackageEnforcementMode::Disabled => disabled_controls(catalogue, company),
        _ => Err(unavailable(
            "COMMERCIAL_PEOPLE_PURCHASE_CONTROLS_ACTOR_REQUIRED",
        )),
    }
}

/// Pg-backed `peoplePurchaseControls` over one Holding pool. Reads run in
/// the shared unit of work (read-only statements only); no transaction,
/// writer fence or guard write is minted here.
pub struct PgPeoplePurchaseControls {
    pool: DatabasePool,
    catalogue: Arc<CommercialCatalogue>,
}

impl PgPeoplePurchaseControls {
    pub fn new(pool: DatabasePool, catalogue: CommercialCatalogue) -> Self {
        Self {
            pool,
            catalogue: Arc::new(catalogue),
        }
    }

    pub fn with_current_catalogue(pool: DatabasePool) -> Result<Self, BusinessError> {
        Ok(Self::new(pool, current_package_catalogue()?))
    }

    /// Full TS semantics with the request actor: mode resolution, the
    /// current-authority read when not disabled, then one shared purchase
    /// snapshot shaped to the minimal controls object.
    pub async fn people_purchase_controls(
        &self,
        actor: &PeopleControlsActor,
        now: TimestampMillis,
    ) -> Result<Value, BusinessError> {
        if !valid_id(&actor.company_id) || !valid_id(&actor.user_id) {
            return Err(invalid());
        }
        let mode = people_enforcement_mode()?;
        if mode == PackageEnforcementMode::Disabled {
            return disabled_controls(&self.catalogue, &actor.company_id);
        }
        let company = CompanyId::new(actor.company_id.clone()).map_err(|_| invalid())?;
        let actor = actor.clone();
        let catalogue = self.catalogue.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            let catalogue = catalogue.clone();
            let actor = actor.clone();
            Box::pin(async move {
                let allowed = sqlx::query_scalar::<_, bool>(SQL_PEOPLE_CURRENT_ALLOWED_PG)
                    .bind(actor.assignment_id.as_deref())
                    .bind(&actor.user_id)
                    .bind(actor.role.as_deref())
                    .bind(&actor.company_id)
                    .bind(actor.branch_id.as_deref())
                    .bind(actor.department_id.as_deref())
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| {
                        PgTransactionError::Business(unavailable(
                            "COMMERCIAL_PEOPLE_PURCHASE_CONTROLS_UNAVAILABLE",
                        ))
                    })?
                    .unwrap_or(false);
                if !allowed {
                    return Err(PgTransactionError::Business(access_changed()));
                }
                let facts = PgCapabilityDecisionReader::new(company, connection, &catalogue)
                    .facts()
                    .await?;
                actor_controls_from_facts(mode, &actor.company_id, &catalogue, &facts, now)
                    .map_err(PgTransactionError::Business)
            })
        })
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => {
                unavailable("COMMERCIAL_PEOPLE_PURCHASE_CONTROLS_UNAVAILABLE")
            }
        })
    }

    /// Actor-bound entry in the trait's future-returning shape: the exact
    /// counterpart of [`Self::people_purchase_controls`] for a widened
    /// `PurchaseControlsPort` whose method carries the request actor binds
    /// (`assignment_id`, `user_id`, `role`, `company_id`, `branch_id`,
    /// `department_id` — precisely the six TS `current()` binds, no
    /// session or permission fact, since `peoplePurchaseControls` calls
    /// `current()` without a permission). Delegates unchanged, so disabled
    /// reads no facts, shadow observes and allows all, and enforced
    /// returns the per-purpose purchase flags over one shared snapshot.
    pub fn purchase_controls_for_actor<'a>(
        &'a self,
        actor: &'a PeopleControlsActor,
        now: TimestampMillis,
    ) -> PeoplePurchaseControlsFuture<'a> {
        let actor = actor.clone();
        Box::pin(async move { self.people_purchase_controls(&actor, now).await })
    }

    /// Trait-mirroring entry (`PurchaseControlsPort::purchase_controls`).
    /// Serves disabled mode exactly and fails closed otherwise; see
    /// `trait_mode_controls` for the actor-bind gap composition must close.
    pub fn purchase_controls<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
    ) -> PeoplePurchaseControlsFuture<'a> {
        let company = company.to_owned();
        let user = user.to_owned();
        let catalogue = self.catalogue.clone();
        Box::pin(async move {
            trait_mode_controls(people_enforcement_mode()?, &company, &user, &catalogue)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::capability_decision::PurchasedAccessCodes;
    use crate::domain::packages::PackageDecisionCode;
    use erpx_platform_shared_server::public::FailureKind;

    fn access(new_work: bool, settle_existing: bool, history: bool, revision: &str) -> PurchasedAccess {
        PurchasedAccess {
            new_work,
            settle_existing,
            history,
            revision: revision.to_owned(),
            codes: PurchasedAccessCodes {
                new_work: PackageDecisionCode::Granted,
                settle_existing: PackageDecisionCode::PackageRequired,
                history: PackageDecisionCode::PackageDraining,
            },
        }
    }

    fn code(error: &BusinessError) -> &'static str {
        error.code
    }

    #[test]
    fn disabled_controls_match_ts_disabled_contract() {
        let catalogue = current_package_catalogue().expect("catalogue");
        let value = disabled_controls(&catalogue, "acme-co").expect("disabled controls");
        let minimal = json!({
            "newWork": true,
            "settleExisting": true,
            "history": true,
            "revision": "disabled",
        });
        assert_eq!(
            value,
            json!({
                "directory": minimal,
                "lifecycle": minimal,
                "identity": minimal,
            })
        );
    }

    #[test]
    fn controls_value_maps_capabilities_and_drops_codes() {
        let accesses: BTreeMap<String, PurchasedAccess> = [
            ("people.directory", access(true, false, true, "rev-directory")),
            ("people.lifecycle", access(false, true, false, "rev-lifecycle")),
            (
                "foundation.identity",
                access(false, false, false, "rev-identity"),
            ),
        ]
        .into_iter()
        .map(|(capability, access)| (capability.to_owned(), access))
        .collect();
        let value = controls_value(&accesses).expect("controls");
        assert_eq!(
            value,
            json!({
                "directory": {"newWork": true, "settleExisting": false, "history": true, "revision": "rev-directory"},
                "lifecycle": {"newWork": false, "settleExisting": true, "history": false, "revision": "rev-lifecycle"},
                "identity": {"newWork": false, "settleExisting": false, "history": false, "revision": "rev-identity"},
            })
        );
    }

    #[test]
    fn controls_value_missing_capability_fails_closed() {
        let accesses: BTreeMap<String, PurchasedAccess> = [(
            "people.directory".to_owned(),
            access(true, true, true, "rev"),
        )]
        .into_iter()
        .collect();
        let error = controls_value(&accesses).expect_err("missing capability");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            code(&error),
            "COMMERCIAL_PEOPLE_PURCHASE_CONTROLS_UNAVAILABLE"
        );
    }

    #[test]
    fn trait_mode_controls_disabled_and_actor_gap() {
        let catalogue = current_package_catalogue().expect("catalogue");
        let value = trait_mode_controls(
            PackageEnforcementMode::Disabled,
            "acme-co",
            "usr-1",
            &catalogue,
        )
        .expect("disabled trait controls");
        assert_eq!(value["directory"]["revision"], json!("disabled"));
        for mode in [PackageEnforcementMode::Shadow, PackageEnforcementMode::Enforced] {
            let error = trait_mode_controls(mode, "acme-co", "usr-1", &catalogue)
                .expect_err("non-disabled trait controls need actor binds");
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(
                code(&error),
                "COMMERCIAL_PEOPLE_PURCHASE_CONTROLS_ACTOR_REQUIRED"
            );
        }
        let error = trait_mode_controls(
            PackageEnforcementMode::Disabled,
            "bad id!",
            "usr-1",
            &catalogue,
        )
        .expect_err("invalid company");
        assert_eq!(
            code(&error),
            "COMMERCIAL_PEOPLE_PURCHASE_CONTROLS_INVALID"
        );
    }

    #[test]
    fn enforcement_mode_from_matches_ts_rollout() {
        assert_eq!(
            people_enforcement_mode_from(None, None),
            Ok(PackageEnforcementMode::Disabled)
        );
        assert_eq!(
            people_enforcement_mode_from(Some("disabled"), Some("production")),
            Ok(PackageEnforcementMode::Disabled)
        );
        assert_eq!(
            people_enforcement_mode_from(Some("shadow"), Some("local")),
            Ok(PackageEnforcementMode::Shadow)
        );
        assert_eq!(
            people_enforcement_mode_from(Some("enforced"), Some("local")),
            Ok(PackageEnforcementMode::Enforced)
        );
        let error = people_enforcement_mode_from(Some("bogus"), Some("local")).unwrap_err();
        assert_eq!(code(&error), "PACKAGE_ENFORCEMENT_CONFIGURATION");
        let error = people_enforcement_mode_from(Some("shadow"), Some("production")).unwrap_err();
        assert_eq!(code(&error), "PACKAGE_ENFORCEMENT_ENVIRONMENT");
        let error = people_enforcement_mode_from(Some("enforced"), None).unwrap_err();
        assert_eq!(code(&error), "PACKAGE_ENFORCEMENT_ENVIRONMENT");
    }

    fn grant(company_id: &str) -> crate::domain::packages::CompanyPackageGrant {
        crate::domain::packages::CompanyPackageGrant {
            company_id: company_id.to_owned(),
            package_id: "people-core".to_owned(),
            package_version: 1,
            state: "active".to_owned(),
            starts_at: 0,
            ends_at: None,
            version: 1,
            reason: String::new(),
            evidence: String::new(),
        }
    }

    fn now() -> TimestampMillis {
        TimestampMillis::new(1_700_000_000_000)
    }

    #[test]
    fn actor_controls_disabled_contract_reads_no_facts() {
        let catalogue = current_package_catalogue().expect("catalogue");
        // A snapshot that would fail validation in any other mode: the
        // disabled branch must ignore it entirely (TS reads no facts).
        let facts = CompanyPurchaseFacts {
            grants: vec![grant("other-co")],
            history: Vec::new(),
        };
        let value = actor_controls_from_facts(
            PackageEnforcementMode::Disabled,
            "acme-co",
            &catalogue,
            &facts,
            now(),
        )
        .expect("disabled actor controls");
        let minimal = json!({
            "newWork": true,
            "settleExisting": true,
            "history": true,
            "revision": "disabled",
        });
        assert_eq!(
            value,
            json!({
                "directory": minimal,
                "lifecycle": minimal,
                "identity": minimal,
            })
        );
    }

    #[test]
    fn actor_controls_shadow_allows_all_over_shared_snapshot() {
        let catalogue = current_package_catalogue().expect("catalogue");
        // No grants: every enforced decision would deny, so shadow's
        // allow-all observe semantics are decisive here.
        let facts = CompanyPurchaseFacts {
            grants: Vec::new(),
            history: Vec::new(),
        };
        let value = actor_controls_from_facts(
            PackageEnforcementMode::Shadow,
            "acme-co",
            &catalogue,
            &facts,
            now(),
        )
        .expect("shadow actor controls");
        for key in KEYS {
            let access = &value[key];
            assert_eq!(access["newWork"], json!(true), "{key}");
            assert_eq!(access["settleExisting"], json!(true), "{key}");
            assert_eq!(access["history"], json!(true), "{key}");
            // Minimal projection: codes never reach the browser shape.
            assert_eq!(access.as_object().expect("access").len(), 4, "{key}");
            assert_ne!(access["revision"], json!("disabled"), "{key}");
        }
        // One shared Company snapshot: a single revision for all three.
        assert_eq!(value["directory"]["revision"], value["lifecycle"]["revision"]);
        assert_eq!(value["lifecycle"]["revision"], value["identity"]["revision"]);
    }

    #[test]
    fn actor_controls_enforced_returns_flags_and_validates_facts() {
        let catalogue = current_package_catalogue().expect("catalogue");
        let facts = CompanyPurchaseFacts {
            grants: Vec::new(),
            history: Vec::new(),
        };
        // The read path returns denied flags; it never throws on denial
        // (only `checkPurchasedCapability` refuses in enforced mode).
        let value = actor_controls_from_facts(
            PackageEnforcementMode::Enforced,
            "acme-co",
            &catalogue,
            &facts,
            now(),
        )
        .expect("enforced actor controls");
        for key in KEYS {
            let access = &value[key];
            assert_eq!(access["newWork"], json!(false), "{key}");
            assert_eq!(access["settleExisting"], json!(false), "{key}");
            assert_eq!(access["history"], json!(false), "{key}");
            assert_eq!(access.as_object().expect("access").len(), 4, "{key}");
        }
        assert_eq!(value["directory"]["revision"], value["identity"]["revision"]);
        assert_ne!(value["directory"]["revision"], json!("disabled"));

        // Malformed persisted facts fail closed instead of shaping flags.
        let malformed = CompanyPurchaseFacts {
            grants: vec![grant("other-co")],
            history: Vec::new(),
        };
        let error = actor_controls_from_facts(
            PackageEnforcementMode::Enforced,
            "acme-co",
            &catalogue,
            &malformed,
            now(),
        )
        .expect_err("malformed facts");
        assert_eq!(code(&error), "COMMERCIAL_PURCHASE_FACTS_INVALID");
    }

    #[test]
    fn current_sql_binds_actor_in_ts_order() {
        // Bind order is the retained plan contract; the statement must keep
        // assignment, user, role then company, branch, department.
        let positions: Vec<usize> = ["$1", "$2", "$3", "$4", "$5", "$6"]
            .iter()
            .map(|bind| SQL_PEOPLE_CURRENT_ALLOWED_PG.find(bind).expect("bind"))
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(SQL_PEOPLE_CURRENT_ALLOWED_PG.contains("iam_assignment_active"));
        assert!(SQL_PEOPLE_CURRENT_ALLOWED_PG.contains("iam_principal_active"));
    }
}
