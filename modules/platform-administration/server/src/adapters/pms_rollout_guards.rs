//! Rust port of the retained TypeScript `pms-rollout-guards.ts`
//! `pmsRolloutReleaseGuards` plan.
//!
//! The TS function returns, for a non-null PMS rollout release, two
//! native lock-plan statements plus two workflow assertions on the
//! caller's unit: `feature-release` (the release row exists at the
//! scope revision with the compiled software version) and
//! `feature-release-reviewers` (the accepted-release predicate). This
//! module renders that exact plan — lock kinds, assertion SQL and
//! binds in TS order — without executing anything; the PMS caller
//! keeps its own locks, binds and transaction, exactly as retained.
//! A null release renders no plan (TS `[]`).

use crate::adapters::release_predicate::{
    ReleaseScopeVersion, accepted_release_predicate_with_artifact, current_artifact_version,
    release_revision_table, release_table_exists_sql_with_gap,
};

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
