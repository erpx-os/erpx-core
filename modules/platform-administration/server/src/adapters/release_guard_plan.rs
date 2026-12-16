//! Native-owned release guard-plan registry for Platform Administration's
//! caller-unit command assertions.
//!
//! The exact boolean guard conditions formerly rendered by the retained
//! `release-predicate.ts` string generators now live in this owner's JSON
//! contract. Rust binds the contract with `include_str!`; the TypeScript
//! bridge imports the same file, selects one allow-listed kind and packages
//! it through the unchanged Workflow assertion writer, so binds, lock order
//! and transaction scope stay unchanged. The two PMS reviewers templates
//! carry one `{softwareVersion}` token: the bridge substitutes the compiled
//! artifact literal (or the `FALSE` unbuilt arm) exactly as the retired
//! generator did. Unknown kinds fail closed and no caller-supplied SQL is
//! accepted.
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
/// PMS feature-reviewers guard template at `(company_id)`.
pub const PL_GUARD_PMS_FEATURE_REVIEWERS: &str = "pl_guard_pms_feature_reviewers";
/// PMS legal feature-reviewers guard template at `(company_id)`.
pub const PL_GUARD_PMS_LEGAL_FEATURE_REVIEWERS: &str = "pl_guard_pms_legal_feature_reviewers";

/// Token the TypeScript bridge substitutes with the quoted compiled-artifact
/// literal in the two reviewers templates.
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
            (PL_GUARD_PMS_FEATURE_REVIEWERS, "", 4177, "b16ce1f0e216ad19aab323c93d1191768d7e2e9371df185deaaffc3ae838519e"),
            (PL_GUARD_PMS_LEGAL_FEATURE_REVIEWERS, "", 2140, "eb3190d5479e9e46f81c4be712354861cd870424c1cf9214ebba059c25d428df"),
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
            (PL_GUARD_PMS_FEATURE_REVIEWERS, 1),
            (PL_GUARD_PMS_LEGAL_FEATURE_REVIEWERS, 1),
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
            assert_eq!(template.matches(SOFTWARE_VERSION_TOKEN).count(), 1, "{kind}");
            for artifact in ["release-x", "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "o'brien"] {
                let filled = template.replace(SOFTWARE_VERSION_TOKEN, &format!("'{}'", artifact.replace('\'', "''")));
                assert_eq!(filled, accepted_release_predicate_with_artifact("?", scope, artifact), "{kind} {artifact}");
            }
        }
    }

    #[test]
    fn contract_is_pinned_and_contains_only_guards() {
        assert_eq!(
            sha(RELEASE_GUARD_PLAN_SOURCES_JSON),
            "9d8bb3d34c6c19c66aa71ebb3d03f2c9f840e9f451c73f86c0ff19953696f206"
        );
        for condition in guards().values() {
            assert!(!condition.contains(';'), "{condition}");
            assert!(!condition.contains("INSERT INTO"), "{condition}");
            assert!(!condition.contains("DELETE FROM"), "{condition}");
            assert!(!condition.contains("UPDATE "), "{condition}");
        }
    }
}
