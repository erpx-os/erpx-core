//! Finance PMS money-snapshot capture port on migrated PostgreSQL: the
//! retained `captureMoneySnapshots` batch leg on the caller's
//! serializable unit — in-order quote rows, Company scope, duplicate and
//! replay denial, and the empty/unit/lock fences.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_finance_server::public::money_snapshot::{MoneySnapshotInput, lock_money_snapshot_sources};
use erpx_finance_server::public::pms_money_capture::{
    FinancePmsMoneyCaptureRepository, PgFinancePmsMoneyCapture,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, TimestampMillis};
use sqlx::PgConnection;

const NOW: i64 = 1_800_000_000_000;

struct TestClock;
impl Clock for TestClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(NOW)
    }
}

fn company() -> CompanyId {
    CompanyId::new("company").unwrap()
}
fn other_company() -> CompanyId {
    CompanyId::new("other").unwrap()
}

async fn setup(pool: &DatabasePool) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
         VALUES('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('other','company','other','Other',NULL,'other',NULL,'active',1);\
         INSERT INTO company_currency_scales(company_id,currency,scale,configured_by,configured_at) \
         VALUES('company','THB',2,'fixture',0),('other','THB',2,'fixture',0);\
         INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) \
         VALUES('company-old','company','THB','2026-01-01',30,'fixture',10,'old'),\
         ('company-new','company','THB','2026-06-01',40,'fixture',20,'new'),\
         ('other-rate','other','THB','2026-01-01',10,'fixture',1,'other');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn serial(c: &mut PgConnection) {
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(c)
        .await
        .unwrap();
}

fn quote(
    source_type: &str,
    source_id: &str,
    amount_kind: &str,
    amount_units: i64,
) -> MoneySnapshotInput {
    MoneySnapshotInput {
        source_type: source_type.into(),
        source_id: source_id.into(),
        amount_kind: amount_kind.into(),
        transaction_date: "2026-07-15".into(),
        currency: "THB".into(),
        currency_scale: Some(2),
        amount_units,
    }
}

fn batch() -> Vec<MoneySnapshotInput> {
    vec![
        quote("pms_stay_price", "stay-1:2", "2026-07-15", 100_000),
        quote("pms_rate", "rate-1:1", "price", 50_000),
        quote("pms_rate", "rate-1:1", "child_band:0", 0),
        quote("pms_entry", "entry-1", "total", 100_000),
    ]
}

fn denied<T>(result: Result<T, PgTransactionError<BusinessError>>, code: &str) {
    match result {
        Err(PgTransactionError::Business(error)) => assert_eq!(error.code, code),
        _ => panic!("expected {code}"),
    }
}

fn persistence_denied<T>(result: Result<T, PgTransactionError<BusinessError>>, code: &str) {
    match result {
        Err(PgTransactionError::Persistence(error)) => assert_eq!(error.code, code),
        _ => panic!("expected persistence {code}"),
    }
}

async fn money_count(c: &mut PgConnection) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company'")
        .fetch_one(c)
        .await
        .unwrap()
}

#[tokio::test]
async fn capture_writes_pms_quotes_in_order_scoped_to_the_company() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping pms_money_capture_postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        lock_money_snapshot_sources(&mut tx).await.unwrap();
        let inputs = batch();
        let evidence = PgFinancePmsMoneyCapture::new(&mut tx, TestClock)
            .capture_money_snapshots(&company(), &inputs)
            .await
            .unwrap();
        // Evidence comes back in the retained collection order, each row
        // quoted at the 2026-06-01 Company rate (40 THB/USD).
        let keys: Vec<(&str, &str, &str)> = evidence
            .iter()
            .map(|row| (row.source_type.as_str(), row.source_id.as_str(), row.amount_kind.as_str()))
            .collect();
        assert_eq!(
            keys,
            [
                ("pms_stay_price", "stay-1:2", "2026-07-15"),
                ("pms_rate", "rate-1:1", "price"),
                ("pms_rate", "rate-1:1", "child_band:0"),
                ("pms_entry", "entry-1", "total"),
            ]
        );
        assert_eq!(evidence[0].usd_units, "2500");
        assert_eq!(evidence[1].usd_units, "1250");
        assert_eq!(evidence[2].usd_units, "0");
        assert_eq!(evidence[3].usd_units, "2500");
        assert!(evidence.iter().all(|row| row.rate_id.as_deref() == Some("company-new")));
        assert!(evidence.iter().all(|row| row.captured_at == NOW));
        let stored: Vec<(String, String, String, String, String)> = sqlx::query_as(
            "SELECT source_type,source_id,amount_kind,amount_units::text,usd_units::text \
             FROM public.money_transaction_snapshots WHERE company_id='company' \
             ORDER BY source_type,source_id,amount_kind",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            stored,
            [
                ("pms_entry".into(), "entry-1".into(), "total".into(), "100000".into(), "2500".into()),
                ("pms_rate".into(), "rate-1:1".into(), "child_band:0".into(), "0".into(), "0".into()),
                ("pms_rate".into(), "rate-1:1".into(), "price".into(), "50000".into(), "1250".into()),
                ("pms_stay_price".into(), "stay-1:2".into(), "2026-07-15".into(), "100000".into(), "2500".into()),
            ]
        );
        // The same immutable source key under another Company quotes that
        // Company's own rate row and stays scoped to it.
        let foreign = PgFinancePmsMoneyCapture::new(&mut tx, TestClock)
            .capture_money_snapshots(
                &other_company(),
                &[quote("pms_stay_price", "stay-1:2", "2026-07-15", 100_000)],
            )
            .await
            .unwrap();
        assert_eq!(foreign[0].rate_id.as_deref(), Some("other-rate"));
        assert_eq!(foreign[0].usd_units, "10000");
        assert_eq!(money_count(&mut tx).await, 4);
        denied(
            PgFinancePmsMoneyCapture::new(&mut tx, TestClock)
                .capture_money_snapshots(
                    &other_company(),
                    &[quote("pms_stay_price", "stay-1:2", "2026-07-15", 999)],
                )
                .await,
            "MONEY_SNAPSHOT_CHANGED",
        );
        let scoped: Vec<(String, String, String, String, String)> = sqlx::query_as(
            "SELECT company_id,source_type,amount_units::text,usd_units::text,fx_rate_id \
             FROM public.money_transaction_snapshots \
             WHERE source_type='pms_stay_price' AND source_id='stay-1:2' AND amount_kind='2026-07-15' \
             ORDER BY company_id",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            scoped,
            [
                ("company".into(), "pms_stay_price".into(), "100000".into(), "2500".into(), "company-new".into()),
                ("other".into(), "pms_stay_price".into(), "100000".into(), "10000".into(), "other-rate".into()),
            ]
        );
        assert_eq!(money_count(&mut tx).await, 4);
        tx.rollback().await.unwrap();
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM public.money_transaction_snapshots")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(count, 0);
    })
    .await;
}

#[tokio::test]
async fn capture_denies_duplicates_invalid_scope_and_missing_fences() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping pms_money_capture_postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        // An empty batch captures nothing and needs no unit or fences.
        let mut raw = pool.raw().acquire().await.unwrap();
        let empty = PgFinancePmsMoneyCapture::new(&mut raw, TestClock)
            .capture_money_snapshots(&company(), &[])
            .await
            .unwrap();
        assert!(empty.is_empty());
        // A non-empty batch outside the caller's transaction is denied.
        persistence_denied(
            PgFinancePmsMoneyCapture::new(&mut raw, TestClock)
                .capture_money_snapshots(&company(), &batch())
                .await,
            "FINANCE_PMS_MONEY_CAPTURE_TRANSACTION_REQUIRED",
        );
        drop(raw);

        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        lock_money_snapshot_sources(&mut tx).await.unwrap();
        // A duplicate immutable key denies the whole batch before the
        // first quote, so no prefix is written.
        let mut duplicated = batch();
        duplicated.push(quote("pms_rate", "rate-1:1", "price", 51_000));
        denied(
            PgFinancePmsMoneyCapture::new(&mut tx, TestClock)
                .capture_money_snapshots(&company(), &duplicated)
                .await,
            "MONEY_SNAPSHOT_CHANGED",
        );
        // A malformed row denies the batch the same way.
        let mut malformed = batch();
        malformed[0].currency = "thb".into();
        denied(
            PgFinancePmsMoneyCapture::new(&mut tx, TestClock)
                .capture_money_snapshots(&company(), &malformed)
                .await,
            "MONEY_SNAPSHOT_INVALID",
        );
        // A currency with no confirmed Company quote fails closed.
        let mut unquoted = batch();
        unquoted[0].currency = "EUR".into();
        unquoted[0].currency_scale = None;
        denied(
            PgFinancePmsMoneyCapture::new(&mut tx, TestClock)
                .capture_money_snapshots(&company(), &unquoted)
                .await,
            "MANUAL_RATE_REQUIRED",
        );
        assert_eq!(money_count(&mut tx).await, 0);
        tx.rollback().await.unwrap();

        // Without the Finance money fences on the unit the producer plan
        // itself refuses to quote.
        let mut unfenced = pool.raw().begin().await.unwrap();
        serial(&mut unfenced).await;
        persistence_denied(
            PgFinancePmsMoneyCapture::new(&mut unfenced, TestClock)
                .capture_money_snapshots(&company(), &batch())
                .await,
            "MONEY_SNAPSHOT_LOCKS_REQUIRED",
        );
        unfenced.rollback().await.unwrap();

        // A committed row cannot be captured again in a later unit: the
        // producer's absent-source witness denies the replay.
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        lock_money_snapshot_sources(&mut tx).await.unwrap();
        PgFinancePmsMoneyCapture::new(&mut tx, TestClock)
            .capture_money_snapshots(&company(), &batch())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut replay = pool.raw().begin().await.unwrap();
        serial(&mut replay).await;
        lock_money_snapshot_sources(&mut replay).await.unwrap();
        denied(
            PgFinancePmsMoneyCapture::new(&mut replay, TestClock)
                .capture_money_snapshots(&company(), &batch())
                .await,
            "MONEY_SNAPSHOT_CHANGED",
        );
        assert_eq!(money_count(&mut replay).await, 4);
        replay.rollback().await.unwrap();
    })
    .await;
}
