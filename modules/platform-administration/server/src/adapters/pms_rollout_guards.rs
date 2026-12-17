//! Rust port of the retained TypeScript `pms-rollout-guards.ts`
//! `pmsRolloutReleaseGuards` plan.
//!
//! The TS function returns, for a non-null PMS rollout release, two
//! native lock-plan statements plus two workflow assertions on the
//! caller's unit: `feature-release` (the release row exists at the
//! scope revision with the compiled software version) and
//! `feature-release-reviewers` (the accepted-release predicate). This
//! module renders that exact plan — lock kinds, assertion SQL and
//! binds in TS order — and executes it on the caller's connection in
//! the same order, failing closed when any assertion does not hold.
//! A null release renders no plan (TS `[]`).

use crate::adapters::native_lock_plan::{
    bind_placeholder_count, bind_values, execute_lock_plan, positional_sql, LockExecution,
};
use crate::adapters::release_predicate::{
    ReleaseScopeVersion, accepted_release_predicate_with_artifact, current_artifact_version,
    release_revision_table, release_table_exists_sql_with_gap,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Row};

/// Assertion names, in TS order, as passed to the workflow
/// `assertion(db, key, name, sql, binds)` helper.
pub const FEATURE_RELEASE_ASSERTION: &str = "feature-release";
pub const FEATURE_RELEASE_REVIEWERS_ASSERTION: &str = "feature-release-reviewers";

/// Native lock-plan kinds (`lock-plan-sources.json`) in TS order.
pub const LOCK_RELEASE_REVISION_SHARE: &str = "pl_lock_release_revision_share";
pub const LOCK_LEGAL_RELEASE_REVISION_SHARE: &str = "pl_lock_legal_release_revision_share";
pub const LOCK_RELEASE_ACCEPTANCE_SHARE: &str = "pl_lock_release_acceptance_share";

/// One positional bind of a guard assertion, in TS bind order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PmsRolloutGuardBind {
    Text(String),
    Int(i64),
}

/// The release facts the TS guards read (`release.release`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsRolloutReleaseRef {
    pub id: String,
    pub version: i64,
}

/// One rendered assertion: name, SQL and binds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsRolloutAssertion {
    pub name: &'static str,
    pub sql: String,
    pub binds: Vec<PmsRolloutGuardBind>,
}

/// The full guard plan for one rollout release: the two lock-plan
/// kinds with their binds, then the two assertions in TS order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsRolloutGuardPlan {
    /// `(kind, binds)` of the revision share lock; binds `[companyId]`.
    pub revision_lock: (&'static str, Vec<PmsRolloutGuardBind>),
    /// `(kind, binds)` of the acceptance share lock; binds `[releaseId]`.
    pub acceptance_lock: (&'static str, Vec<PmsRolloutGuardBind>),
    pub assertions: Vec<PmsRolloutAssertion>,
}

/// `releaseTableExistsSql(from, where, gap)` WHERE of the
/// `feature-release` assertion, byte-identical to the TS template
/// (newline plus ten spaces before the scope clause).
const FEATURE_RELEASE_WHERE: &str = "r.id=? AND r.company_id=? AND r.version=? AND r.revoked_at IS NULL AND r.configuration_revision=c.revision\n          AND r.scope_version=? AND r.software_version=?";
const FEATURE_RELEASE_GAP: &str = "\n          ";

/// `pmsRolloutReleaseGuards(...)` with the compiled artifact version.
pub fn pms_rollout_release_guards(
    company_id: &str,
    release: Option<&PmsRolloutReleaseRef>,
    scope: ReleaseScopeVersion,
) -> Option<PmsRolloutGuardPlan> {
    pms_rollout_release_guards_with_artifact(
        company_id,
        release,
        scope,
        current_artifact_version(),
    )
}

/// Explicit-artifact core of `pms_rollout_release_guards`.
pub fn pms_rollout_release_guards_with_artifact(
    company_id: &str,
    release: Option<&PmsRolloutReleaseRef>,
    scope: ReleaseScopeVersion,
    artifact_version: &str,
) -> Option<PmsRolloutGuardPlan> {
    let release = release?;
    let revision_lock_kind = if scope == ReleaseScopeVersion::Legal {
        LOCK_LEGAL_RELEASE_REVISION_SHARE
    } else {
        LOCK_RELEASE_REVISION_SHARE
    };
    let from = format!(
        "company_release_acceptances r JOIN {} c ON c.company_id=r.company_id",
        release_revision_table(scope)
    );
    Some(PmsRolloutGuardPlan {
        revision_lock: (
            revision_lock_kind,
            vec![PmsRolloutGuardBind::Text(company_id.to_owned())],
        ),
        acceptance_lock: (
            LOCK_RELEASE_ACCEPTANCE_SHARE,
            vec![PmsRolloutGuardBind::Text(release.id.clone())],
        ),
        assertions: vec![
            PmsRolloutAssertion {
                name: FEATURE_RELEASE_ASSERTION,
                sql: release_table_exists_sql_with_gap(&from, FEATURE_RELEASE_WHERE, FEATURE_RELEASE_GAP),
                binds: vec![
                    PmsRolloutGuardBind::Text(release.id.clone()),
                    PmsRolloutGuardBind::Text(company_id.to_owned()),
                    PmsRolloutGuardBind::Int(release.version),
                    PmsRolloutGuardBind::Text(scope.version().to_owned()),
                    PmsRolloutGuardBind::Text(artifact_version.to_owned()),
                ],
            },
            PmsRolloutAssertion {
                name: FEATURE_RELEASE_REVIEWERS_ASSERTION,
                sql: accepted_release_predicate_with_artifact("?", scope, artifact_version),
                binds: vec![PmsRolloutGuardBind::Text(company_id.to_owned())],
            },
        ],
    })
}

pub fn pms_rollout_guard_failed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_ROLLOUT_GUARD_FAILED",
        "The release rollout guard does not hold.",
    )
}

pub fn pms_rollout_guard_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_ROLLOUT_GUARD_UNAVAILABLE",
        "The native PMS rollout guards could not be executed.",
    )
}

fn bind_value(bind: &PmsRolloutGuardBind) -> Value {
    match bind {
        PmsRolloutGuardBind::Text(text) => Value::String(text.clone()),
        PmsRolloutGuardBind::Int(number) => Value::from(*number),
    }
}

fn lock_values(binds: &[PmsRolloutGuardBind]) -> Vec<Value> {
    binds.iter().map(bind_value).collect()
}

pub(crate) fn assertion_select_sql(assertion: &PmsRolloutAssertion) -> Result<String, BusinessError> {
    if assertion.sql != "FALSE"
        && bind_placeholder_count(&assertion.sql) != assertion.binds.len()
    {
        return Err(crate::adapters::native_lock_plan::lock_plan_invalid());
    }
    Ok(format!("SELECT ({})", positional_sql(&assertion.sql)))
}

#[derive(Clone, Debug, PartialEq)]
pub struct PmsRolloutAssertionExecution {
    pub name: &'static str,
    pub sql: String,
    pub binds: Vec<PmsRolloutGuardBind>,
    pub holds: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PmsRolloutExecution {
    pub revision_lock: LockExecution,
    pub acceptance_lock: LockExecution,
    pub assertions: Vec<PmsRolloutAssertionExecution>,
}

pub async fn execute_pms_rollout_guards(
    connection: &mut PgConnection,
    plan: &PmsRolloutGuardPlan,
) -> Result<PmsRolloutExecution, BusinessError> {
    let revision_lock = execute_lock_plan(
        connection,
        plan.revision_lock.0,
        &lock_values(&plan.revision_lock.1),
    )
    .await?;
    let acceptance_lock = execute_lock_plan(
        connection,
        plan.acceptance_lock.0,
        &lock_values(&plan.acceptance_lock.1),
    )
    .await?;
    let mut assertions = Vec::with_capacity(plan.assertions.len());
    for assertion in &plan.assertions {
        let sql = assertion_select_sql(assertion)?;
        let values = lock_values(&assertion.binds);
        let arguments = if assertion.sql == "FALSE" {
            bind_values(&[])
        } else {
            bind_values(&values)
        }
        .map_err(|_| crate::adapters::native_lock_plan::lock_plan_invalid())?;
        let row = sqlx::query_with(AssertSqlSafe(sql), arguments)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| pms_rollout_guard_unavailable())?;
        let holds: bool = row
            .try_get(0)
            .map_err(|_| pms_rollout_guard_unavailable())?;
        if !holds {
            return Err(pms_rollout_guard_failed());
        }
        assertions.push(PmsRolloutAssertionExecution {
            name: assertion.name,
            sql: assertion.sql.clone(),
            binds: assertion.binds.clone(),
            holds,
        });
    }
    Ok(PmsRolloutExecution {
        revision_lock,
        acceptance_lock,
        assertions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    fn release() -> PmsRolloutReleaseRef {
        PmsRolloutReleaseRef { id: "rel-1".into(), version: 3 }
    }

    #[test]
    fn null_release_renders_no_plan() {
        assert_eq!(
            pms_rollout_release_guards_with_artifact(
                "co-1",
                None,
                ReleaseScopeVersion::Production,
                "release-x",
            ),
            None
        );
        assert_eq!(pms_rollout_release_guards("co-1", None, ReleaseScopeVersion::Legal), None);
    }

    #[test]
    fn production_plan_matches_typescript_order_binds_and_sql() {
        // Feature-release SQL oracle rendered from the retained TS
        // template (revision table + newline gap) on 2026-12-11.
        let plan = pms_rollout_release_guards_with_artifact(
            "co-1",
            Some(&release()),
            ReleaseScopeVersion::Production,
            "release-x",
        )
        .unwrap();
        assert_eq!(plan.revision_lock.0, "pl_lock_release_revision_share");
        assert_eq!(plan.revision_lock.1, vec![PmsRolloutGuardBind::Text("co-1".into())]);
        assert_eq!(plan.acceptance_lock.0, "pl_lock_release_acceptance_share");
        assert_eq!(plan.acceptance_lock.1, vec![PmsRolloutGuardBind::Text("rel-1".into())]);
        assert_eq!(plan.assertions.len(), 2);

        let feature = &plan.assertions[0];
        assert_eq!(feature.name, "feature-release");
        assert_eq!(feature.sql.len(), 293);
        assert_eq!(
            sha(&feature.sql),
            "bf2a2264a95eb59c775a451be84c2bbde17033f0604151e359e3af38bb80dd31"
        );
        assert_eq!(
            feature.binds,
            vec![
                PmsRolloutGuardBind::Text("rel-1".into()),
                PmsRolloutGuardBind::Text("co-1".into()),
                PmsRolloutGuardBind::Int(3),
                PmsRolloutGuardBind::Text("thai-hotel-v1-crm-analytics".into()),
                PmsRolloutGuardBind::Text("release-x".into()),
            ]
        );

        let reviewers = &plan.assertions[1];
        assert_eq!(reviewers.name, "feature-release-reviewers");
        assert_eq!(
            reviewers.sql,
            accepted_release_predicate_with_artifact(
                "?",
                ReleaseScopeVersion::Production,
                "release-x",
            )
        );
        assert_eq!(reviewers.binds, vec![PmsRolloutGuardBind::Text("co-1".into())]);
    }

    #[test]
    fn legal_plan_uses_legal_lock_table_and_scope_bind() {
        let plan = pms_rollout_release_guards_with_artifact(
            "co-1",
            Some(&release()),
            ReleaseScopeVersion::Legal,
            "release-x",
        )
        .unwrap();
        assert_eq!(plan.revision_lock.0, "pl_lock_legal_release_revision_share");
        let feature = &plan.assertions[0];
        assert_eq!(feature.sql.len(), 299);
        assert_eq!(
            sha(&feature.sql),
            "a16b9c39fa37f3e8286d7671258041ac6390e8d840859ed5bcfbc8267c8a8bbb"
        );
        assert_eq!(
            feature.binds[3],
            PmsRolloutGuardBind::Text("legal-th-operations-v1".into())
        );
        // Lock kinds stay inside the frozen native lock-plan registry.
        let registry = include_str!("lock-plan-sources.json");
        for kind in [plan.revision_lock.0, plan.acceptance_lock.0] {
            assert!(registry.contains(kind), "{kind}");
        }
    }

    #[test]
    fn assertion_select_wraps_full_payload_with_positional_binds() {
        let plan = pms_rollout_release_guards_with_artifact(
            "co-1",
            Some(&release()),
            ReleaseScopeVersion::Production,
            "release-x",
        )
        .unwrap();
        let feature = assertion_select_sql(&plan.assertions[0]).unwrap();
        assert!(feature.starts_with("SELECT (EXISTS(SELECT 1 FROM"), "{feature}");
        assert!(feature.contains("r.id=$1"), "{feature}");
        assert!(feature.contains("r.software_version=$5"), "{feature}");
        assert!(!feature.contains('?'), "{feature}");
        let reviewers = assertion_select_sql(&plan.assertions[1]).unwrap();
        assert!(reviewers.starts_with("SELECT (EXISTS("), "{reviewers}");
        assert_eq!(lock_values(&plan.revision_lock.1), vec![serde_json::json!("co-1")]);
        assert_eq!(
            lock_values(&plan.assertions[0].binds),
            vec![
                serde_json::json!("rel-1"),
                serde_json::json!("co-1"),
                serde_json::json!(3),
                serde_json::json!("thai-hotel-v1-crm-analytics"),
                serde_json::json!("release-x"),
            ]
        );
    }

    #[test]
    fn assertion_select_fails_closed_on_arity() {
        let mut broken = PmsRolloutAssertion {
            name: FEATURE_RELEASE_ASSERTION,
            sql: "EXISTS(SELECT 1 FROM t WHERE id=?)".into(),
            binds: vec![],
        };
        assert!(assertion_select_sql(&broken).is_err());
        broken.binds = vec![PmsRolloutGuardBind::Text("x".into())];
        assert_eq!(
            assertion_select_sql(&broken).unwrap(),
            "SELECT (EXISTS(SELECT 1 FROM t WHERE id=$1))"
        );
        let unbuilt = PmsRolloutAssertion {
            name: FEATURE_RELEASE_REVIEWERS_ASSERTION,
            sql: "FALSE".into(),
            binds: vec![PmsRolloutGuardBind::Text("co-1".into())],
        };
        assert_eq!(assertion_select_sql(&unbuilt).unwrap(), "SELECT (FALSE)");
    }

    #[test]
    fn compiled_wrapper_uses_current_artifact() {
        // This checkout's compiled artifact is `unbuilt`, so the
        // reviewers assertion collapses to FALSE like the TS guard.
        let plan = pms_rollout_release_guards("co-1", Some(&release()), ReleaseScopeVersion::Production)
            .unwrap();
        assert_eq!(plan.assertions[1].sql, "FALSE");
        assert_eq!(
            plan.assertions[0].binds[4],
            PmsRolloutGuardBind::Text("unbuilt".into())
        );
    }
}
