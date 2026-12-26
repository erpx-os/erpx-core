//! Real-Postgres pins for `PgPlanningPackageObligationsTx`: one serializable
//! unit must fence the closed purchase-source tables with
//! `lock_planning_package_obligation_sources` before `read_package_obligations`
//! reads the registered `package.obligations` snapshot, and a source failure
//! must surface `SOURCE_REQUIRED` with the unit rolled back.
//!
//! Owner-local harness note: this crate carries no fixture module of its
//! own under `server/tests/`; the only support is the shared leased-database
//! fixture at repo-root `tests/support/rust-postgres.rs`, included read-only
//! via `#[path]` exactly as the peer planning suites do. Like those suites,
//! the test skips when `ERPX_TEST_ADMIN_URL` is absent.
#![allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_planning_server::public::package_obligations::{
    lock_planning_package_obligation_sources, PackageObligationInput, PgPlanningPackageObligations,
    PgPlanningPackageObligationsTx, PlanningPackageObligationsTx, SOURCE_CODE,
};
use sqlx::{AssertSqlSafe, Connection};

const COMPANY: &str = "company";

/// Minimal relations the obligations UNION reads plus the two lock-only
/// tables (`planning_scenario_events`, `production_resources`,
/// `production_resource_calendar`) the SHARE lock must fence.
const DDL: &str = "\
CREATE TABLE planning_scenarios(id text primary key,company_id text,branch_id text,warehouse_id text,specification_id text,specification_version bigint,context_json text,status text,version bigint,updated_at bigint);\
CREATE TABLE planning_recommendations(id text primary key,scenario_id text,status text);\
CREATE TABLE planning_resource_allocations(id text primary key,scenario_id text,released_at bigint);\
CREATE TABLE planning_scenario_events(id text primary key);\
CREATE TABLE production_resources(id text primary key);\
CREATE TABLE production_resource_calendar(resource_id text);\
INSERT INTO planning_scenarios VALUES \
 ('s1','company','branch','warehouse','spec',2,'{}','calculated',3,300),\
 ('f1','foreign','branch','warehouse','spec',2,'{}','calculated',1,100);\
INSERT INTO planning_recommendations VALUES ('r1','s1','proposed');\
INSERT INTO planning_resource_allocations VALUES ('a1','s1',NULL),('a1-released','s1',200);";

fn input(company_id: &str, package_id: &str) -> PackageObligationInput {
    PackageObligationInput {
        company_id: company_id.into(),
        package_id: package_id.into(),
        package_version: 1,
        module_id: "planning".into(),
        now: 99,
    }
}

async fn seed(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
    sqlx::raw_sql(AssertSqlSafe(DDL.to_owned()))
        .execute(pool.raw())
        .await
        .unwrap();
}

fn admin_absent() -> bool {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Planning package-obligations Postgres: ERPX_TEST_ADMIN_URL absent");
        true
    } else {
        false
    }
}

#[tokio::test]
async fn pg_tx_serializable_lock_then_read_end_to_end() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let tx = PgPlanningPackageObligationsTx::new(pool.clone());

        // Full selector: open scenario + proposed recommendation + unreleased
        // allocation; the released allocation and the foreign scenario are out.
        let report = tx
            .obligations(input(COMPANY, "manufacturing"))
            .await
            .expect("full obligations");
        assert_eq!(report.company_id, COMPANY);
        assert_eq!(report.package_id, "manufacturing");
        assert_eq!(report.module_id, "planning");
        assert_eq!(report.observed_at, 99);
        assert_eq!(report.outstanding, 3);
        assert_eq!(report.revision.len(), 64);

        // Deterministic: the same snapshot digests identically on a re-read.
        let again = tx
            .obligations(input(COMPANY, "manufacturing"))
            .await
            .expect("full obligations again");
        assert_eq!(again.revision, report.revision);

        // Advanced selector (`full=false`): the plain fixture scenario is
        // filtered out of the snapshot, and its children with it.
        let mrp = tx
            .obligations(input(COMPANY, "manufacturing-mrp"))
            .await
            .expect("mrp obligations");
        assert_eq!(mrp.outstanding, 0);
        assert_ne!(mrp.revision, report.revision);

        // Company isolation on the same snapshot: foreign sees only its row.
        let foreign = tx
            .obligations(input("foreign", "manufacturing"))
            .await
            .expect("foreign obligations");
        assert_eq!(foreign.outstanding, 1);
    })
    .await;
}

/// The lock-only table `planning_scenario_events` is never read by the
/// obligations UNION, so a failure here proves the closed SHARE lock runs
/// (and gates) before the read: without the lock step this call would
/// return the seeded snapshot instead of `SOURCE_REQUIRED`. The failed
/// unit rolls back, leaving the seeded rows untouched.
#[tokio::test]
async fn pg_tx_source_required_when_a_lock_source_is_missing() {
    if admin_absent() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        sqlx::raw_sql(AssertSqlSafe(DDL.replace(
            "CREATE TABLE planning_scenario_events(id text primary key);",
            "",
        )))
        .execute(pool.raw())
        .await
        .unwrap();
        let tx = PgPlanningPackageObligationsTx::new(pool.clone());
        let error = tx
            .obligations(input(COMPANY, "manufacturing"))
            .await
            .unwrap_err();
        assert_eq!(error.code, SOURCE_CODE);
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::Unavailable
        );
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM planning_scenarios WHERE company_id='company'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(count, 1, "rollback leaves the seeded snapshot untouched");
    })
    .await;
}

/// Caller-owned unit: the adapter refuses a non-transactional connection and
/// a read-committed transaction, accepts the serializable unit after
/// locking, sees its own uncommitted write, and loses it on rollback.
#[tokio::test]
async fn caller_tx_lock_read_and_rollback() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;

        // No transaction: the serializable guard fails closed.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut repository = PgPlanningPackageObligations::new(&mut conn);
            let error = repository.facts(COMPANY, true).await.unwrap_err();
            assert_eq!(error.code, SOURCE_CODE);
        }

        // Read-committed transaction: still not the serializable unit.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn.begin().await.unwrap();
            let error = lock_planning_package_obligation_sources(&mut tx)
                .await
                .unwrap_err();
            assert_eq!(error.code, SOURCE_CODE);
            tx.rollback().await.unwrap();
        }

        // Serializable caller unit: lock, write, read back uncommitted, roll back.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_planning_package_obligation_sources(&mut tx)
                .await
                .expect("lock inside serializable unit");
            sqlx::query(
                "INSERT INTO planning_scenarios VALUES ('s2','company','branch','warehouse','spec',2,'{}','calculated',1,400)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let facts = {
                let mut repository = PgPlanningPackageObligations::new(&mut tx);
                repository.facts(COMPANY, true).await.expect("facts")
            };
            assert_eq!(facts.len(), 4, "uncommitted write visible on its own unit");
            tx.rollback().await.unwrap();
        }

        // After rollback the production runner sees only the seeded snapshot.
        let runner = PgPlanningPackageObligationsTx::new(pool.clone());
        let report = runner
            .obligations(input(COMPANY, "manufacturing"))
            .await
            .expect("obligations after rollback");
        assert_eq!(report.outstanding, 3);
    })
    .await;
}
