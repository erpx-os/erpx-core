//! Finance PMS entry money port on migrated PostgreSQL: the retained
//! entry-phase order — refund reversals, provider/transfer/night/funding
//! carries, plain fallback — on the caller's serializable unit, with the
//! retained PMS funding/price errors, producer source errors, duplicate
//! denial and the empty/unit fences.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_finance_server::public::money_snapshot::lock_money_snapshot_sources;
use erpx_finance_server::public::pms_entry_money::{
    FinancePmsEntryMoneyRepository, PgFinancePmsEntryMoney, PmsEntryFunding, PmsEntryMoneyInput,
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
         VALUES('company','company','company','Company',NULL,'company',NULL,'active',1);\
         INSERT INTO company_currency_scales(company_id,currency,scale,configured_by,configured_at) \
         VALUES('company','THB',2,'fixture',0);\
         INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) \
         VALUES('company-old','company','THB','2026-01-01',30,'fixture',10,'old'),\
         ('company-new','company','THB','2026-06-01',40,'fixture',20,'new');\
         INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES \
         ('company','pms_booking_payment','booking-1','requested','2026-07-01','THB',2,100000,2500,'company-new',false,1),\
         ('company','pms_stripe_payment','pi-1','requested','2026-07-01','THB',2,80000,2000,'company-new',false,1),\
         ('company','pms_entry','entry-orig-1','total','2026-07-01','THB',2,50000,1250,'company-new',false,1),\
         ('company','pms_entry','entry-fund-1','total','2026-07-01','THB',2,30000,750,'company-new',false,1),\
         ('company','pms_entry','entry-fund-2','total','2026-07-01','THB',2,20000,500,'company-new',false,1),\
         ('company','pms_stay_price','stay-1:2','2026-07-15','2026-07-01','THB',2,100000,2500,'company-new',false,1);",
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

fn entry(entry_id: &str, total_units: i64) -> PmsEntryMoneyInput {
    PmsEntryMoneyInput {
        entry_id: entry_id.into(),
        transaction_date: "2026-07-15".into(),
        total_units,
        source_key: "manual".into(),
        kind: "room".into(),
        original_id: None,
        funding: vec![],
        provider_payment_offset_units: None,
        transfer_original_source_id: None,
        night_candidate_source_id: None,
        currency: "THB".into(),
        currency_scale: Some(2),
    }
}

fn funding(entry_id: &str, amount_units: i64) -> PmsEntryFunding {
    PmsEntryFunding {
        entry_id: entry_id.into(),
        amount_units,
    }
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

fn entries() -> Vec<PmsEntryMoneyInput> {
    let mut online = entry("entry-online", 40_000);
    online.source_key = "online-payment:booking-1".into();
    let mut counter = entry("entry-counter", 40_000);
    counter.source_key = "counter-payment:pi-1".into();
    counter.provider_payment_offset_units = Some(20_000);
    let mut transfer = entry("entry-transfer", 50_000);
    transfer.kind = "transfer".into();
    transfer.original_id = Some("counter-entry".into());
    transfer.transfer_original_source_id = Some("entry-orig-1".into());
    let mut night = entry("entry-night", 100_000);
    night.source_key = "night:stay-1:2026-07-15".into();
    night.night_candidate_source_id = Some("stay-1:2".into());
    let mut allocation = entry("entry-allocated", 50_000);
    allocation.funding = vec![
        funding("entry-fund-1", 30_000),
        funding("entry-fund-2", 20_000),
    ];
    let mut refund = entry("entry-refund", -50_000);
    refund.funding = vec![
        funding("entry-fund-1", 30_000),
        funding("entry-fund-2", 20_000),
    ];
    let mut single_reversal = entry("entry-single-reversal", -25_000);
    single_reversal.original_id = Some("entry-orig-1".into());
    vec![
        online,
        counter,
        transfer,
        night,
        allocation,
        refund,
        single_reversal,
        entry("entry-plain", 12_345),
    ]
}

#[tokio::test]
async fn entry_phase_writes_carry_reversal_and_plain_legs_in_order() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping pms_entry_money_postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        lock_money_snapshot_sources(&mut tx).await.unwrap();
        let evidence = PgFinancePmsEntryMoney::new(&mut tx, TestClock)
            .capture_entry_money(&company(), &entries())
            .await
            .unwrap();
        // Legs come back in retained execution order: provider carries,
        // transfer, night, two funding carries, two refund reversals, the
        // single reversal, then the plain quote.
        let keys: Vec<(&str, &str, &str)> = evidence
            .iter()
            .map(|row| (row.source_type.as_str(), row.source_id.as_str(), row.amount_kind.as_str()))
            .collect();
        assert_eq!(
            keys,
            [
                ("pms_entry", "entry-online", "total"),
                ("pms_entry", "entry-counter", "total"),
                ("pms_entry", "entry-transfer", "total"),
                ("pms_entry", "entry-night", "total"),
                ("pms_entry", "entry-allocated", "funding:entry-fund-1"),
                ("pms_entry", "entry-allocated", "funding:entry-fund-2"),
                ("pms_entry", "entry-refund", "funding:entry-fund-1"),
                ("pms_entry", "entry-refund", "funding:entry-fund-2"),
                ("pms_entry", "entry-single-reversal", "total"),
                ("pms_entry", "entry-plain", "total"),
            ]
        );
        // Carried USD is the original evidence's proportional share; the
        // counter carry spans offset 20000..60000 of an 80000/2000 source.
        assert_eq!(evidence[0].usd_units, "1000");
        assert_eq!(evidence[1].usd_units, "1000");
        assert_eq!(evidence[2].usd_units, "1250");
        assert_eq!(evidence[3].usd_units, "2500");
        assert_eq!(evidence[4].usd_units, "750");
        assert_eq!(evidence[5].amount_units, "20000");
        // Reversals return the original USD exactly (cumulative trigger).
        assert_eq!(evidence[6].amount_units, "-30000");
        assert_eq!(evidence[6].usd_units, "-750");
        assert_eq!(evidence[7].usd_units, "-500");
        assert_eq!(evidence[8].amount_units, "-25000");
        assert_eq!(evidence[8].usd_units, "-625");
        // The plain leg quotes at today's Company rate (40 THB/USD).
        assert_eq!(evidence[9].usd_units, "309");
        assert!(evidence.iter().all(|row| row.captured_at == NOW));
        let stored: Vec<(String, String, String, Option<String>, Option<String>, Option<String>)> =
            sqlx::query_as(
                "SELECT source_id,amount_kind,amount_units::text,carried_source_type,\
                 carried_source_id,original_source_type FROM public.money_transaction_snapshots \
                 WHERE company_id='company' AND source_id LIKE 'entry-%' ORDER BY source_id,amount_kind",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        assert!(stored.iter().any(|row| row.0 == "entry-online"
            && row.3.as_deref() == Some("pms_booking_payment")
            && row.4.as_deref() == Some("booking-1")));
        assert!(stored.iter().any(|row| row.0 == "entry-refund"
            && row.1 == "funding:entry-fund-1"
            && row.5.as_deref() == Some("pms_entry")));
        assert!(stored.iter().any(|row| row.0 == "entry-night"
            && row.3.as_deref() == Some("pms_stay_price")
            && row.4.as_deref() == Some("stay-1:2")));
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(count, 16);
        tx.commit().await.unwrap();

        // A committed entry leg cannot be captured again in a later unit.
        let mut replay = pool.raw().begin().await.unwrap();
        serial(&mut replay).await;
        lock_money_snapshot_sources(&mut replay).await.unwrap();
        denied(
            PgFinancePmsEntryMoney::new(&mut replay, TestClock)
                .capture_entry_money(&company(), &entries()[0..1])
                .await,
            "MONEY_SNAPSHOT_CHANGED",
        );
        replay.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn entry_phase_denies_funding_night_source_and_unit_failures() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping pms_entry_money_postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        // An empty phase captures nothing and needs no unit or fences.
        let mut raw = pool.raw().acquire().await.unwrap();
        let empty = PgFinancePmsEntryMoney::new(&mut raw, TestClock)
            .capture_entry_money(&company(), &[])
            .await
            .unwrap();
        assert!(empty.is_empty());
        persistence_denied(
            PgFinancePmsEntryMoney::new(&mut raw, TestClock)
                .capture_entry_money(&company(), &entries()[0..1])
                .await,
            "FINANCE_PMS_ENTRY_MONEY_TRANSACTION_REQUIRED",
        );
        drop(raw);

        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        lock_money_snapshot_sources(&mut tx).await.unwrap();
        // Refund funding must retain every original source.
        let mut refund = entry("entry-bad-refund", -50_000);
        refund.funding = vec![funding("entry-fund-1", 30_000)];
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[refund])
                .await,
            "PMS_REFUND_FUNDING_CHANGED",
        );
        // Allocation funding must retain its sources too.
        let mut allocation = entry("entry-bad-allocation", 50_000);
        allocation.funding = vec![funding("entry-fund-1", 30_000)];
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[allocation])
                .await,
            "PMS_ALLOCATION_FUNDING_CHANGED",
        );
        // A night charge without a reviewed price candidate is denied.
        let mut night = entry("entry-bad-night", 100_000);
        night.source_key = "night:stay-1:2026-07-15".into();
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[night])
                .await,
            "PMS_PRICE_SNAPSHOT_REQUIRED",
        );
        // A carry past its provider source is the producer's source
        // refusal (checked before any allocation arithmetic)...
        let mut too_big = entry("entry-too-big", 100_001);
        too_big.source_key = "online-payment:booking-1".into();
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[too_big])
                .await,
            "MONEY_CARRY_SOURCE_INVALID",
        );
        // ...as is a carry whose offset runs past the source end.
        let mut offset = entry("entry-offset", 40_000);
        offset.source_key = "online-payment:booking-1".into();
        offset.provider_payment_offset_units = Some(60_001);
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[offset])
                .await,
            "MONEY_CARRY_ALLOCATION_EXCEEDS_SOURCE",
        );
        // A missing carry source and a missing reversal source keep their
        // retained producer codes and messages.
        let mut missing_carry = entry("entry-missing-carry", 1_000);
        missing_carry.source_key = "online-payment:missing".into();
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[missing_carry])
                .await,
            "MONEY_CARRY_SOURCE_INVALID",
        );
        let mut missing_reversal = entry("entry-missing-reversal", -1_000);
        missing_reversal.original_id = Some("missing".into());
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[missing_reversal])
                .await,
            "MONEY_SOURCE_SNAPSHOT_NOT_FOUND",
        );
        // A reversal past the original evidence is denied before insert.
        let mut exceeds = entry("entry-exceeds", -30_001);
        exceeds.original_id = Some("entry-fund-1".into());
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[exceeds])
                .await,
            "INVALID_REVERSAL_AMOUNT",
        );
        // A duplicated funding source repeats one immutable leg key.
        let mut duplicated = entry("entry-duplicated", 50_000);
        duplicated.funding = vec![
            funding("entry-fund-1", 25_000),
            funding("entry-fund-1", 25_000),
        ];
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[duplicated])
                .await,
            "MONEY_SNAPSHOT_CHANGED",
        );
        // None of the denied classifications wrote a leg.
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.money_transaction_snapshots \
             WHERE company_id='company' AND source_id LIKE 'entry-bad%' \
             OR source_id IN ('entry-too-big','entry-offset','entry-missing-carry','entry-duplicated')",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(count, 0);
        tx.rollback().await.unwrap();

        // Without the Finance money fences the plain leg's producer plan
        // itself refuses to quote.
        let mut unfenced = pool.raw().begin().await.unwrap();
        serial(&mut unfenced).await;
        persistence_denied(
            PgFinancePmsEntryMoney::new(&mut unfenced, TestClock)
                .capture_entry_money(&company(), &[entry("entry-unfenced", 100)])
                .await,
            "MONEY_SNAPSHOT_LOCKS_REQUIRED",
        );
        unfenced.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn entry_phase_denies_foreign_company_sources_without_writing() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping pms_entry_money_postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
             VALUES('other-company','company','other-company','Other Company',NULL,'other-company',NULL,'active',1);\
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) \
             VALUES('foreign-rate','other-company','THB','2026-01-01',30,'fixture',10,'foreign');\
             INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES \
             ('other-company','pms_booking_payment','foreign-booking-1','requested','2026-07-01','THB',2,100000,2500,'foreign-rate',false,1),\
             ('other-company','pms_entry','foreign-entry-1','total','2026-07-01','THB',2,50000,1250,'foreign-rate',false,1),\
             ('other-company','pms_entry','foreign-fund-1','total','2026-07-01','THB',2,10000,250,'foreign-rate',false,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        lock_money_snapshot_sources(&mut tx).await.unwrap();
        let mut carry = entry("entry-foreign-carry", 40_000);
        carry.source_key = "online-payment:foreign-booking-1".into();
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[carry])
                .await,
            "MONEY_CARRY_SOURCE_INVALID",
        );
        let mut reversal = entry("entry-foreign-reversal", -1_000);
        reversal.original_id = Some("foreign-entry-1".into());
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[reversal])
                .await,
            "MONEY_SOURCE_SNAPSHOT_NOT_FOUND",
        );
        let mut allocation = entry("entry-foreign-funding", 10_000);
        allocation.funding = vec![funding("foreign-fund-1", 10_000)];
        denied(
            PgFinancePmsEntryMoney::new(&mut tx, TestClock)
                .capture_entry_money(&company(), &[allocation])
                .await,
            "MONEY_CARRY_SOURCE_INVALID",
        );
        let attempted: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.money_transaction_snapshots \
             WHERE source_id IN ('entry-foreign-carry','entry-foreign-reversal','entry-foreign-funding')",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(attempted, 0);
        let own: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='company'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(own, 6);
        let foreign: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.money_transaction_snapshots WHERE company_id='other-company'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(foreign, 3);
        tx.rollback().await.unwrap();
    })
    .await;
}
