//! Leased-Postgres pins for `PgLegalDestructionFence` bound with the real
//! owner-local ports (`PgLegalDestructionIamPort`, `PgScheduledLegalReader`,
//! `PgCompanyPurchaseReader`) on caller-owned serializable units: empty-bind,
//! owner-scope and missing queued-authority denials, plus the manifest allow
//! path under an accepted test release stamp with an active Commercial grant
//! (followed by purchase-missing and release-missing denials).
//!
//! Skip contract: every test returns immediately when
//! `ERPX_TEST_ADMIN_URL` is absent. The shared leased-database fixture at
//! repo-root `tests/support/rust-postgres.rs` is included read-only via
//! `#[path]`, exactly as the collaboration push-session suite does.
//!
//! Registration note: this crate sets `autotests = false`, so Cargo does not
//! autodiscover this file. The lead registers it with an explicit `[[test]]`
//! entry (`name = "legal_destruction_fence_postgres"`,
//! `path = "tests/legal_destruction_fence_postgres.test.rs"`).
//!
//! Engineering-form note: the attestation types behind
//! `PgScheduledLegalReader`'s engineering form
//! (`LegalEngineeringAttestation`, `LegalEngineeringIdentity`,
//! `LegalRosterEntry`) are not re-exported from `public`, so an external
//! integration test cannot construct that form yet. This suite therefore
//! uses the same reader's built form with a validated test stamp
//! (`release-<64 lowercase hex>`) and a seeded accepted-release chain.
//! Swap the `reader()` helper to
//! `PgScheduledLegalReader::new(true, Some(stamp), Some(attestation))`
//! once the attestation types are exported.
#![allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_legal_server::public::record_policy::LegalCommercialMode;
use erpx_legal_server::public::{
    PgCompanyPurchaseReader, PgLegalDestructionExternalFence, PgLegalDestructionFence,
    PgLegalDestructionIamPort, PgScheduledLegalReader,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::{AssertSqlSafe, PgConnection};

type Error = PgTransactionError<BusinessError>;
type Fence = PgLegalDestructionFence<
    PgLegalDestructionIamPort,
    PgScheduledLegalReader,
    PgCompanyPurchaseReader,
>;

const COMPANY: &str = "company";
const OTHER: &str = "other-company";
const ITEM: &str = "item-1";
const NOW: i64 = 1_700_000_000_000;

/// Minimal relations for the fence reads: queued-authority capture joins,
/// item kind, the accepted-release chain, and Commercial grants/history.
/// `iam_*` helpers are permissive stubs for the seeded holding reviewer;
/// production schemas provide the real functions.
const DDL: &str = r#"
CREATE TABLE legal_items(
 id TEXT PRIMARY KEY,company_id TEXT NOT NULL,version BIGINT NOT NULL DEFAULT 1,
 branch_id TEXT,department_id TEXT,kind TEXT NOT NULL,
 classification TEXT NOT NULL DEFAULT 'internal',state TEXT NOT NULL DEFAULT 'active');
CREATE TABLE legal_destructions(
 id TEXT PRIMARY KEY,item_id TEXT NOT NULL,policy_id TEXT NOT NULL,
 policy_version BIGINT NOT NULL DEFAULT 1,requested_by TEXT NOT NULL,
 approved_by TEXT,manifest JSONB NOT NULL DEFAULT '[]'::jsonb);
CREATE TABLE legal_retention_policies(id TEXT PRIMARY KEY,company_id TEXT NOT NULL);
CREATE TABLE legal_retention_execution_authorizations(
 destruction_id TEXT NOT NULL,command_id TEXT NOT NULL,item_id TEXT NOT NULL,
 company_id TEXT NOT NULL,actor_id TEXT NOT NULL,assignment_id TEXT NOT NULL,
 authority_json TEXT NOT NULL,source_hash TEXT NOT NULL,item_version BIGINT NOT NULL,
 created_at BIGINT NOT NULL DEFAULT 0);
CREATE TABLE company_feature_rollouts(
 company_id TEXT NOT NULL,module_id TEXT NOT NULL,rollout_state TEXT NOT NULL,
 PRIMARY KEY(company_id,module_id));
CREATE TABLE company_release_acceptances(
 id TEXT PRIMARY KEY,company_id TEXT NOT NULL,revoked_at BIGINT,
 scope_version TEXT NOT NULL,software_version TEXT NOT NULL,
 configuration_revision TEXT NOT NULL,setup_version TEXT NOT NULL,
 requested_by TEXT NOT NULL,created_at BIGINT NOT NULL DEFAULT 0);
CREATE TABLE company_legal_release_revisions(
 company_id TEXT PRIMARY KEY,revision TEXT NOT NULL);
CREATE TABLE company_business_acceptance(
 company_id TEXT PRIMARY KEY,status TEXT NOT NULL,version TEXT NOT NULL);
CREATE TABLE company_release_gate_reviews(
 company_id TEXT NOT NULL,release_id TEXT NOT NULL,criterion_id TEXT NOT NULL,
 state TEXT NOT NULL,permission TEXT NOT NULL,reviewer_id TEXT NOT NULL,
 assignment_id TEXT NOT NULL);
CREATE TABLE assignments(
 id TEXT PRIMARY KEY,user_id TEXT NOT NULL,company_id TEXT NOT NULL,
 scope_kind TEXT NOT NULL,role TEXT NOT NULL);
CREATE TABLE company_package_grants(
 company_id TEXT NOT NULL,package_id TEXT NOT NULL,package_version INTEGER NOT NULL,
 state TEXT NOT NULL,starts_at BIGINT NOT NULL,ends_at BIGINT,
 version INTEGER NOT NULL DEFAULT 1,reason TEXT,evidence TEXT);
CREATE TABLE company_package_history_rights(
 company_id TEXT NOT NULL,package_id TEXT NOT NULL,package_version INTEGER NOT NULL,
 source_grant_version INTEGER NOT NULL,source_event_id TEXT NOT NULL,
 retained_at BIGINT NOT NULL);
CREATE FUNCTION iam_same_person(TEXT,TEXT,TEXT) RETURNS BOOLEAN
 LANGUAGE sql AS $$SELECT false$$;
CREATE FUNCTION iam_assignment_active(TEXT,BIGINT) RETURNS BOOLEAN
 LANGUAGE sql AS $$SELECT true$$;
CREATE FUNCTION iam_principal_active(TEXT,TEXT,BIGINT) RETURNS BOOLEAN
 LANGUAGE sql AS $$SELECT true$$;
CREATE FUNCTION iam_role_allows(TEXT,TEXT,TEXT) RETURNS BOOLEAN
 LANGUAGE sql AS $$SELECT true$$;
"#;

fn stamp() -> String {
    format!("release-{}", "f".repeat(64))
}

fn reader() -> PgScheduledLegalReader {
    PgScheduledLegalReader::new(true, Some(stamp()), None).expect("test stamp must validate")
}

fn fence() -> Fence {
    PgLegalDestructionFence::new(
        CompanyId::new(COMPANY).unwrap(),
        NOW,
        LegalCommercialMode::Enforced,
        PgLegalDestructionIamPort,
        reader(),
        PgCompanyPurchaseReader,
    )
}

fn admin_absent() -> bool {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping legal-destruction-fence Postgres: ERPX_TEST_ADMIN_URL absent");
        true
    } else {
        false
    }
}

fn code(error: &Error) -> String {
    match error {
        Error::Business(e) => e.code.to_owned(),
        Error::Persistence(e) => e.code.to_owned(),
    }
}

async fn seed_schema(pool: &DatabasePool) {
    sqlx::raw_sql(AssertSqlSafe(DDL.to_owned()))
        .execute(pool.raw())
        .await
        .unwrap();
}

/// Item + accepted pilot release for the test stamp (all seven catalogue
/// gates passed by one holding reviewer) + active `legal` v1 grant.
async fn seed_allow(pool: &DatabasePool) {
    sqlx::query("INSERT INTO legal_items(id,company_id,kind) VALUES($1,$2,'contract')")
        .bind(ITEM)
        .bind(COMPANY)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO company_feature_rollouts(company_id,module_id,rollout_state) VALUES($1,'legal','pilot')",
    )
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_legal_release_revisions(company_id,revision) VALUES($1,'cfg-rev-1')",
    )
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_business_acceptance(company_id,status,version) VALUES($1,'accepted','setup-1')",
    )
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_release_acceptances(id,company_id,revoked_at,scope_version,software_version,configuration_revision,setup_version,requested_by,created_at) VALUES('release-1',$1,NULL,'legal-th-operations-v1',$2,'cfg-rev-1','setup-1','requester-1',100)",
    )
    .bind(COMPANY)
    .bind(stamp())
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO assignments(id,user_id,company_id,scope_kind,role) VALUES('reviewer-assignment','reviewer-1',$1,'holding','manager')",
    )
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
    for (criterion, permission) in [
        ("legal_workflows", "legal.manage"),
        ("legal_content", "legal.manage"),
        ("legal_access", "organization.manage"),
        ("legal_documents", "legal.manage"),
        ("legal_ai", "legal.manage"),
        ("legal_release", "organization.manage"),
        ("legal_operations", "organization.manage"),
    ] {
        sqlx::query(
            "INSERT INTO company_release_gate_reviews(company_id,release_id,criterion_id,state,permission,reviewer_id,assignment_id) VALUES($1,'release-1',$2,'passed',$3,'reviewer-1','reviewer-assignment')",
        )
        .bind(COMPANY)
        .bind(criterion)
        .bind(permission)
        .execute(pool.raw())
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version) VALUES($1,'legal',1,'active',0,NULL,1)",
    )
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn assert_destruction(
    pool: &DatabasePool,
    company: &str,
    destruction: &str,
) -> Result<(), Error> {
    let company = company.to_owned();
    let destruction = destruction.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(
            TransactionOptions::default(),
            move |c: &mut PgConnection| {
                let company = company.clone();
                let destruction = destruction.clone();
                Box::pin(async move {
                    let mut fence = fence();
                    fence.assert_destruction(c, &company, &destruction).await
                })
            },
        )
        .await
}

async fn assert_manifest(pool: &DatabasePool, company: &str, item: &str) -> Result<(), Error> {
    let company = company.to_owned();
    let item = item.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(
            TransactionOptions::default(),
            move |c: &mut PgConnection| {
                let company = company.clone();
                let item = item.clone();
                Box::pin(async move {
                    let mut fence = fence();
                    fence.assert_manifest(c, &company, &item).await
                })
            },
        )
        .await
}

/// Deny paths: malformed binds and another company's scope refuse before
/// any source read; a missing destruction row has no queued authority to
/// revalidate; a missing manifest item is an unavailable source. A hostile
/// release stamp never constructs a reader.
#[tokio::test]
async fn fence_denies_missing_authority_scope_and_source() {
    assert!(PgScheduledLegalReader::new(true, Some("release-not-hex".to_owned()), None).is_none());
    if admin_absent() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        seed_schema(&pool).await;

        let error = assert_destruction(&pool, "", "destruction-1")
            .await
            .unwrap_err();
        assert_eq!(code(&error), "LEGAL_DESTRUCTION_FENCE_INVALID");

        let error = assert_manifest(&pool, COMPANY, "").await.unwrap_err();
        assert_eq!(code(&error), "LEGAL_DESTRUCTION_FENCE_INVALID");

        let error = assert_destruction(&pool, OTHER, "destruction-1")
            .await
            .unwrap_err();
        assert_eq!(code(&error), "LEGAL_OWNER_SCOPE_CHANGED");

        let error = assert_destruction(&pool, COMPANY, "missing-destruction")
            .await
            .unwrap_err();
        assert_eq!(code(&error), "LEGAL_RETENTION_SOURCE_CHANGED");

        let error = assert_manifest(&pool, COMPANY, "missing-item")
            .await
            .unwrap_err();
        assert_eq!(code(&error), "LEGAL_SOURCE_UNAVAILABLE");
    })
    .await;
}

/// Allow-shaped read path: the manifest fence passes with the real IAM,
/// scheduled-release (test stamp) and purchase ports when the release is
/// accepted and the grant is active. Removing the grant then the rollout
/// flips the same fence to the purchase and release denials.
#[tokio::test]
async fn fence_allows_manifest_with_accepted_stamp_and_active_grant() {
    if admin_absent() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        seed_schema(&pool).await;
        seed_allow(&pool).await;

        assert_manifest(&pool, COMPANY, ITEM).await.unwrap();

        sqlx::query("DELETE FROM company_package_grants")
            .execute(pool.raw())
            .await
            .unwrap();
        let error = assert_manifest(&pool, COMPANY, ITEM).await.unwrap_err();
        assert_eq!(code(&error), "PACKAGE_REQUIRED");

        sqlx::query("DELETE FROM company_feature_rollouts")
            .execute(pool.raw())
            .await
            .unwrap();
        let error = assert_manifest(&pool, COMPANY, ITEM).await.unwrap_err();
        assert_eq!(code(&error), "LEGAL_DESTRUCTION_RELEASE_DENIED");
    })
    .await;
}
