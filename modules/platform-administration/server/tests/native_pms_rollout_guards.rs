//! Native PMS rollout guards + release-predicate generators:
//! public-surface parity with the retained TypeScript
//! `pms-rollout-guards.ts` and `release-predicate.ts` string
//! generators (byte-exact SQL, lock kinds and bind order).
#![allow(dead_code)]

use erpx_platform_administration_server::public::engineering_verification::is_engineering_verification_origin;
use erpx_platform_administration_server::public::pms_rollout_guards::*;
use erpx_platform_administration_server::public::release_predicate::*;
use sha2::{Digest, Sha256};

fn sha(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

#[test]
fn public_generators_match_typescript_oracles() {
    assert_eq!(
        sha(&release_acceptance_version_guard_sql()),
        "fde374f27683a8bad1f37e77e79da57ef3a05b31f52ce4f0f443b15531bff1d6"
    );
    assert_eq!(
        sha(&business_acceptance_setup_sql(
            "?",
            BusinessAcceptanceSetupOptions { columns: None, accepted_version: Some("?") },
        )),
        "ea7245f3cd1a9d182bdbbf54b407b6827dc4d660b1b2889ff0768f7110c92ce0"
    );
    assert_eq!(
        sha(&latest_release_row_sql("id,name", "id=?")),
        "27e7beb4a8cf349ae2415644bb07b297b2b0ac23c5f810ba1a1dfbd59227a5f2"
    );
    assert_eq!(
        release_revision_read_sql(ReleaseScopeVersion::Legal, ""),
        "SELECT revision FROM company_legal_release_revisions WHERE company_id=?"
    );
}

#[test]
fn public_pms_plan_matches_typescript() {
    let release = PmsRolloutReleaseRef { id: "rel-9".into(), version: 2 };
    let plan = pms_rollout_release_guards_with_artifact(
        "co-9",
        Some(&release),
        ReleaseScopeVersion::Production,
        "release-z",
    )
    .unwrap();
    assert_eq!(plan.revision_lock.0, LOCK_RELEASE_REVISION_SHARE);
    assert_eq!(plan.acceptance_lock.0, LOCK_RELEASE_ACCEPTANCE_SHARE);
    assert_eq!(plan.assertions[0].name, FEATURE_RELEASE_ASSERTION);
    assert_eq!(plan.assertions[0].sql.len(), 293);
    assert_eq!(
        sha(&plan.assertions[0].sql),
        "bf2a2264a95eb59c775a451be84c2bbde17033f0604151e359e3af38bb80dd31"
    );
    assert_eq!(plan.assertions[1].name, FEATURE_RELEASE_REVIEWERS_ASSERTION);
    assert_eq!(
        plan.assertions[0].binds,
        vec![
            PmsRolloutGuardBind::Text("rel-9".into()),
            PmsRolloutGuardBind::Text("co-9".into()),
            PmsRolloutGuardBind::Int(2),
            PmsRolloutGuardBind::Text("thai-hotel-v1-crm-analytics".into()),
            PmsRolloutGuardBind::Text("release-z".into()),
        ]
    );
    assert!(pms_rollout_release_guards_with_artifact(
        "co-9",
        None,
        ReleaseScopeVersion::Legal,
        "release-z",
    )
    .is_none());
}

#[test]
fn public_origin_check_matches_typescript_domain() {
    assert!(is_engineering_verification_origin("http://dev-x.localhost:3104/", true));
    assert!(!is_engineering_verification_origin("http://dev-x.localhost:3104/", false));
    assert!(!is_engineering_verification_origin("https://dev-x.localhost:3104/", true));
    assert!(!is_engineering_verification_origin("http://dev-x.localhost:9999/", true));
}
