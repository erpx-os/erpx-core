//! Native-owned release guard-plan registry for Platform Administration's
//! caller-unit command assertions.
//!
//! The exact boolean guard conditions formerly rendered by the retained
//! `release-predicate.ts` string generators now live in this owner's JSON
//! contract. Rust binds the contract with `include_str!`; the TypeScript
//! bridge imports the same file, selects one allow-listed kind and packages
//! it through the unchanged Workflow assertion writer, so binds, lock order
//! and transaction scope stay unchanged. The two PMS reviewers templates
//! bind `software_version` canonically: callers pass the company bind and
//! the payload appends the compiled artifact version (or the `FALSE`
//! unbuilt arm with zero binds). Unknown kinds fail closed and no
//! caller-supplied SQL is accepted.
use crate::adapters::native_lock_plan::{bind_placeholder_count, bind_values, positional_sql};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Row};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Native-owned release guard-plan SQL contract.
pub const RELEASE_GUARD_PLAN_SOURCES_JSON: &str = include_str!("release-guard-plan-sources.json");

/// Attachment-owner release existence guard `(id, company_id, version)`.
pub const PL_GUARD_ATTACHMENT_OWNER_VERSION: &str = "pl_guard_attachment_owner_version";
/// Release-row version guard (unrevoked) at `(company_id, id, version)`.
pub const PL_GUARD_RELEASE_VERSION: &str = "pl_guard_release_version";
/// Latest-unrevoked-release guard at `(company_id, id, company_id, scope)`.
pub const PL_GUARD_RELEASE_LATEST: &str = "pl_guard_release_latest";
/// Production revision-configuration guard at `(company_id, revision)`.
pub const PL_GUARD_RELEASE_CONFIGURATION: &str = "pl_guard_release_configuration";
/// Legal revision-configuration guard at `(company_id, revision)`.
pub const PL_GUARD_LEGAL_RELEASE_CONFIGURATION: &str = "pl_guard_legal_release_configuration";
/// Accepted Company-setup guard at `(company_id, setupVersion)`.
pub const PL_GUARD_RELEASE_SETUP: &str = "pl_guard_release_setup";
/// Exactly-one-active-branch guard at `(company_id)`.
pub const PL_GUARD_RELEASE_ESTABLISHMENT: &str = "pl_guard_release_establishment";
/// THB-currency compatibility guard at `(company_id)`.
pub const PL_GUARD_RELEASE_CURRENCY: &str = "pl_guard_release_currency";
/// PMS feature-release guard at `(id, company_id, version, scope, software)`.
pub const PL_GUARD_PMS_FEATURE_RELEASE: &str = "pl_guard_pms_feature_release";
/// PMS legal feature-release guard at `(id, company_id, version, scope, software)`.
pub const PL_GUARD_PMS_LEGAL_FEATURE_RELEASE: &str = "pl_guard_pms_legal_feature_release";
/// PMS feature-reviewers guard at `(company_id, software_version)` built, `FALSE` unbuilt.
pub const PL_GUARD_PMS_FEATURE_REVIEWERS: &str = "pl_guard_pms_feature_reviewers";
/// PMS legal feature-reviewers guard at `(company_id, software_version)` built, `FALSE` unbuilt.
pub const PL_GUARD_PMS_LEGAL_FEATURE_REVIEWERS: &str = "pl_guard_pms_legal_feature_reviewers";

/// Legacy reviewers-template token. The contract now binds
/// `software_version` canonically, so no template carries this token.
pub const SOFTWARE_VERSION_TOKEN: &str = "{softwareVersion}";

static GUARDS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

fn guards() -> &'static BTreeMap<String, String> {
    GUARDS.get_or_init(|| {
        serde_json::from_str(RELEASE_GUARD_PLAN_SOURCES_JSON)
            .expect("platform administration release guard-plan SQL contract must be valid JSON")
    })
}

/// Resolve one allow-listed guard kind to its exact owner condition.
pub fn release_guard_plan_sql(kind: &str) -> Option<&'static str> {
    guards().get(kind).map(String::as_str)
}

/// Every registry kind in stable sorted order.
pub fn release_guard_plan_kinds() -> impl Iterator<Item = &'static str> {
    guards().keys().map(String::as_str)
}

pub fn release_guard_plan_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PLATFORM_RELEASE_GUARD_PLAN_INVALID",
        "Use one allow-listed Platform release guard with its exact binds.",
    )
}

pub fn release_guard_plan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_RELEASE_GUARD_PLAN_UNAVAILABLE",
        "The native Platform release guard could not be executed.",
    )
}

fn is_reviewers_kind(kind: &str) -> bool {
    matches!(
        kind,
        PL_GUARD_PMS_FEATURE_REVIEWERS | PL_GUARD_PMS_LEGAL_FEATURE_REVIEWERS
    )
}

pub fn filled_guard_sql(kind: &str, artifact_version: &str) -> Result<String, BusinessError> {
    let condition = release_guard_plan_sql(kind).ok_or_else(release_guard_plan_invalid)?;
    if is_reviewers_kind(kind) && artifact_version == "unbuilt" {
        return Ok("FALSE".to_owned());
    }
    Ok(condition.to_owned())
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuardPlanPayload {
    pub kind: String,
    pub sql: String,
    pub values: Vec<Value>,
}

pub fn guard_plan_payload(
    kind: &str,
    values: &[Value],
    artifact_version: &str,
) -> Result<GuardPlanPayload, BusinessError> {
    let template = release_guard_plan_sql(kind).ok_or_else(release_guard_plan_invalid)?;
    if is_reviewers_kind(kind) {
        if values.len() != 1 {
            return Err(release_guard_plan_invalid());
        }
        if artifact_version == "unbuilt" {
            return Ok(GuardPlanPayload {
                kind: kind.to_owned(),
                sql: "FALSE".to_owned(),
                values: Vec::new(),
            });
        }
        if bind_placeholder_count(template) != 2 {
            return Err(release_guard_plan_invalid());
        }
        let mut bound = values.to_vec();
        bound.push(Value::String(artifact_version.to_owned()));
        return Ok(GuardPlanPayload {
            kind: kind.to_owned(),
            sql: template.to_owned(),
            values: bound,
        });
    }
    if bind_placeholder_count(template) != values.len() {
        return Err(release_guard_plan_invalid());
    }
    let sql = filled_guard_sql(kind, artifact_version)?;
    if sql != "FALSE" && bind_placeholder_count(&sql) != values.len() {
        return Err(release_guard_plan_invalid());
    }
    Ok(GuardPlanPayload {
        kind: kind.to_owned(),
        sql,
        values: values.to_vec(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseGuardExecution {
    pub kind: String,
    pub sql: String,
    pub values: Vec<Value>,
    pub holds: bool,
}

pub async fn execute_release_guard(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
    artifact_version: &str,
) -> Result<ReleaseGuardExecution, BusinessError> {
    let payload = guard_plan_payload(kind, values, artifact_version)?;
    let sql = format!("SELECT ({})", positional_sql(&payload.sql));
    let arguments = if payload.sql == "FALSE" {
        bind_values(&[])
    } else {
        bind_values(&payload.values)
    }
    .map_err(|_| release_guard_plan_invalid())?;
    let row = sqlx::query_with(AssertSqlSafe(sql), arguments)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| release_guard_plan_unavailable())?;
    let holds: bool = row
        .try_get(0)
        .map_err(|_| release_guard_plan_unavailable())?;
    Ok(ReleaseGuardExecution {
        kind: payload.kind,
        sql: payload.sql,
        values: payload.values,
        holds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::release_predicate::{
        ReleaseScopeVersion, accepted_release_predicate_with_artifact,
    };
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    fn sql(kind: &str) -> &'static str {
        release_guard_plan_sql(kind).unwrap_or_else(|| panic!("closed kind {kind}"))
    }

    #[test]
    fn every_kind_resolves_to_its_exact_guard_condition() {
        for (kind, expected, len, digest) in [
            (PL_GUARD_ATTACHMENT_OWNER_VERSION, "EXISTS(SELECT 1 FROM company_release_acceptances WHERE id=? AND company_id=? AND version=?)", 91, "fde374f27683a8bad1f37e77e79da57ef3a05b31f52ce4f0f443b15531bff1d6"),
            (PL_GUARD_RELEASE_VERSION, "EXISTS(SELECT 1 FROM company_release_acceptances WHERE company_id=? AND id=? AND version=? AND revoked_at IS NULL)", 114, "affab71ad72bbc3b03cdcd6100a36057c85e20316606a69e6ea483361ff6460d"),
            (PL_GUARD_RELEASE_LATEST, "", 251, "3e40eda036229f50e975c4d94dde63300b51f3fa311d2a48dd2ee96d91da3962"),
            (PL_GUARD_RELEASE_CONFIGURATION, "EXISTS(SELECT 1 FROM company_release_revisions WHERE company_id=? AND revision=?)", 81, "4182b724e32bd41ac65569251c061845db539793080e53fec2a8958a4b2209af"),
            (PL_GUARD_LEGAL_RELEASE_CONFIGURATION, "EXISTS(SELECT 1 FROM company_legal_release_revisions WHERE company_id=? AND revision=?)", 87, "875c5f2496d50f8bfbfe4492fb789b0c7f72c0405c36fcb0283a943a38dcdf53"),
            (PL_GUARD_RELEASE_SETUP, "EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"status\",\"version\" FROM company_business_acceptance) company_business_acceptance WHERE company_id=? AND status='accepted' AND version=?)", 178, "8c2a72291113d1438b51f1d48d3a1f675cb01cdebd246a2fbcaf6ca4797abce6"),
            (PL_GUARD_RELEASE_ESTABLISHMENT, "(SELECT count(*) FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE company_id=? AND kind='branch' AND status='active')=1", 234, "7dd92686a3a95c024ccca7024911c3896cbc58f0e87232d7ce50dd63e95014e8"),
            (PL_GUARD_RELEASE_CURRENCY, "", 1496, "9b9e3737571b7393fc4a01d4f097705ce78de5a2f5146d17a338657de9422847"),
            (PL_GUARD_PMS_FEATURE_RELEASE, "", 293, "bf2a2264a95eb59c775a451be84c2bbde17033f0604151e359e3af38bb80dd31"),
            (PL_GUARD_PMS_LEGAL_FEATURE_RELEASE, "", 299, "a16b9c39fa37f3e8286d7671258041ac6390e8d840859ed5bcfbc8267c8a8bbb"),
            (PL_GUARD_PMS_FEATURE_REVIEWERS, "", 4161, "4ce5952f6b906cf94733a5745a9951d6084a89fa628046b1f04fc6cc3f0df9a1"),
            (PL_GUARD_PMS_LEGAL_FEATURE_REVIEWERS, "", 2124, "90b60a30b1192ddab178b6ef40583753a0bb0b01f9fd2171b75770c55455b02c"),
        ] {
            let condition = sql(kind);
            if !expected.is_empty() {
                assert_eq!(condition, expected, "{kind}");
            }
            assert_eq!(condition.len(), len, "{kind}");
            assert_eq!(sha(condition), digest, "{kind}");
        }
        assert_eq!(release_guard_plan_sql("pl_guard_unknown"), None);
        assert_eq!(release_guard_plan_kinds().count(), 12);
    }

    #[test]
    fn template_placeholder_counts_match_the_retained_binds() {
        for (kind, binds) in [
            (PL_GUARD_ATTACHMENT_OWNER_VERSION, 3),
            (PL_GUARD_RELEASE_VERSION, 3),
            (PL_GUARD_RELEASE_LATEST, 4),
            (PL_GUARD_RELEASE_CONFIGURATION, 2),
            (PL_GUARD_LEGAL_RELEASE_CONFIGURATION, 2),
            (PL_GUARD_RELEASE_SETUP, 2),
            (PL_GUARD_RELEASE_ESTABLISHMENT, 1),
            (PL_GUARD_RELEASE_CURRENCY, 1),
            (PL_GUARD_PMS_FEATURE_RELEASE, 5),
            (PL_GUARD_PMS_LEGAL_FEATURE_RELEASE, 5),
            (PL_GUARD_PMS_FEATURE_REVIEWERS, 2),
            (PL_GUARD_PMS_LEGAL_FEATURE_REVIEWERS, 2),
        ] {
            assert_eq!(sql(kind).matches('?').count(), binds, "{kind}");
        }
    }

    #[test]
    fn reviewers_templates_fill_to_the_retained_predicate() {
        for (kind, scope) in [
            (PL_GUARD_PMS_FEATURE_REVIEWERS, ReleaseScopeVersion::Production),
            (PL_GUARD_PMS_LEGAL_FEATURE_REVIEWERS, ReleaseScopeVersion::Legal),
        ] {
            let template = sql(kind);
            assert_eq!(template.matches("release.software_version=?").count(), 1, "{kind}");
            assert_eq!(template.matches('?').count(), 2, "{kind}");
            for artifact in ["release-x", "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "o'brien"] {
                let literal = format!("'{}'", artifact.replace('\'', "''"));
                let canonical = accepted_release_predicate_with_artifact("?", scope, artifact)
                    .replace(&literal, "?");
                assert_eq!(*template, canonical, "{kind} {artifact}");
            }
        }
    }

    #[test]
    fn filled_sql_matches_the_bridge_arms() {
        assert_eq!(
            filled_guard_sql(PL_GUARD_PMS_FEATURE_REVIEWERS, "unbuilt").unwrap(),
            "FALSE"
        );
        assert_eq!(
            filled_guard_sql(PL_GUARD_PMS_LEGAL_FEATURE_REVIEWERS, "unbuilt").unwrap(),
            "FALSE"
        );
        let filled = filled_guard_sql(PL_GUARD_PMS_FEATURE_REVIEWERS, "o'brien").unwrap();
        assert_eq!(filled, sql(PL_GUARD_PMS_FEATURE_REVIEWERS));
        assert!(filled.contains("release.software_version=?"), "{filled}");
        assert_eq!(
            filled_guard_sql(PL_GUARD_RELEASE_VERSION, "unbuilt").unwrap(),
            sql(PL_GUARD_RELEASE_VERSION)
        );
        assert!(filled_guard_sql("pl_guard_unknown", "release-x").is_err());
    }

    #[test]
    fn payload_fails_closed_on_unknown_kind_and_arity() {
        let payload = guard_plan_payload(
            PL_GUARD_RELEASE_VERSION,
            &[
                serde_json::json!("company-1"),
                serde_json::json!("release-1"),
                serde_json::json!(2),
            ],
            "unbuilt",
        )
        .unwrap();
        assert_eq!(payload.kind, PL_GUARD_RELEASE_VERSION);
        assert_eq!(payload.sql, sql(PL_GUARD_RELEASE_VERSION));
        assert_eq!(payload.values.len(), 3);
        assert!(
            guard_plan_payload(PL_GUARD_RELEASE_VERSION, &[serde_json::json!(1)], "unbuilt")
                .is_err()
        );
        assert!(guard_plan_payload("pl_guard_unknown", &[], "unbuilt").is_err());
        let reviewers = guard_plan_payload(
            PL_GUARD_PMS_FEATURE_REVIEWERS,
            &[serde_json::json!("company-1")],
            "unbuilt",
        )
        .unwrap();
        assert_eq!(reviewers.sql, "FALSE");
        assert_eq!(reviewers.values, Vec::<serde_json::Value>::new());
        assert!(
            guard_plan_payload(PL_GUARD_PMS_FEATURE_REVIEWERS, &[], "unbuilt").is_err()
        );
        assert!(
            guard_plan_payload(
                PL_GUARD_PMS_FEATURE_REVIEWERS,
                &[serde_json::json!("company-1"), serde_json::json!("extra")],
                "unbuilt",
            )
            .is_err()
        );
        let built = guard_plan_payload(
            PL_GUARD_PMS_FEATURE_REVIEWERS,
            &[serde_json::json!("company-1")],
            "release-x",
        )
        .unwrap();
        assert_eq!(built.sql, sql(PL_GUARD_PMS_FEATURE_REVIEWERS));
        assert_eq!(
            built.values,
            vec![serde_json::json!("company-1"), serde_json::json!("release-x")]
        );
        assert_eq!(
            built.sql,
            accepted_release_predicate_with_artifact(
                "?",
                ReleaseScopeVersion::Production,
                "release-x",
            )
            .replace("'release-x'", "?")
        );
    }

    #[test]
    fn contract_is_pinned_and_contains_only_guards() {
        assert_eq!(
            sha(RELEASE_GUARD_PLAN_SOURCES_JSON),
            "f45fd94ab3521579249143f139db6d899f8d2aeb34916a20d245be03362f5353"
        );
        for condition in guards().values() {
            assert!(!condition.contains(';'), "{condition}");
            assert!(!condition.contains("INSERT INTO"), "{condition}");
            assert!(!condition.contains("DELETE FROM"), "{condition}");
            assert!(!condition.contains("UPDATE "), "{condition}");
        }
    }
}
