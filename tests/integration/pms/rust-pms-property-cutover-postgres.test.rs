//! Native PMS property cutover-facts read over real migrated PostgreSQL.
//! Owner-local read projection, not a command or acceptance claim.
//!
//! Registration note for the lead: this file needs one `[[test]]` block in
//! `modules/pms/server/Cargo.toml` (`pms_property_cutover_postgres`), which
//! is outside the worker scope that produced it.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_pms_server::public::pms_import::{
    PartyWrite, PaymentWrite, PgPmsImportCommand, PmsImportActor, PmsImportCommandFuture,
    PmsImportCommandRepository, PmsImportFinanceOpeningError, PmsImportFinanceOpeningPort, applied,
};
use sqlx::PgConnection;
use std::sync::{Arc, Mutex};
use erpx_pms_server::public::property_cutover::*;

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

fn config(approved_by: Option<&str>) -> String {
    serde_json::json!({
        "country": "TH",
        "currency": "THB",
        "minorUnit": 2,
        "timezone": "Asia/Bangkok",
        "checkIn": "14:00",
        "checkOut": "12:00",
        "cancellationPolicy": "",
        "chartId": "chart-1",
        "accounts": {
            "cash": "cash", "bank": "bank", "edc": "edc", "receivable": "receivable",
            "advance": "advance", "deposit": "deposit", "revenue": "revenue",
            "service": "service", "tax": "tax", "prepaidTax": "prepaidTax",
            "inventory": "inventory", "consumption": "consumption",
            "commission": "commission", "cashDifference": "cashDifference"
        },
        "taxBps": 700,
        "serviceBps": 1000,
        "taxInclusive": false,
        "advanceTax": true,
        "preparedBy": "maker",
        "approvedBy": approved_by,
        "revision": 1
    })
    .to_string()
}

async fn property(pool: &DatabasePool, id: &str, company: &str, branch: &str, config: String) {
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES($1,$2,$3,'Riverside','2026-11-01','open',$4,3,'maker',1)",
    )
    .bind(id)
    .bind(company)
    .bind(branch)
    .bind(config)
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn cutover_facts_and_gate_read_the_property_row() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        property(
            &holding,
            "property-1",
            "company",
            "north",
            config(Some("reviewer")),
        )
        .await;
        property(&holding, "property-2", "company", "south", config(None)).await;
        property(
            &holding,
            "property-x",
            "other",
            "north",
            config(Some("reviewer")),
        )
        .await;

        let mut tx = holding.raw().begin().await.unwrap();
        let mut repo = PgPmsPropertyCutover::new(&mut tx);

        let facts = property_cutover_facts("company", "property-1", &mut repo)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(facts.property_version, 3);
        assert_eq!(facts.business_date, "2026-11-01");
        assert_eq!(facts.state, "open");
        assert_eq!(facts.currency.as_deref(), Some("THB"));
        // config_json minorUnit projects for the money-capture builder.
        assert_eq!(facts.currency_scale, 2);
        assert_eq!(
            facts.money_capture_facts().map(|capture| capture.currency_scale),
            Some(Some(2))
        );
        assert_eq!(facts.chart_id.as_deref(), Some("chart-1"));
        assert_eq!(facts.approved_by.as_deref(), Some("reviewer"));
        assert_eq!(facts.branch_id, "north");
        // Nightly pricing projects from the same config row for the
        // import simulation (config taxBps 700 / serviceBps 1000).
        assert_eq!(facts.pricing.tax_bps, 700);
        assert_eq!(facts.pricing.service_bps, 1_000);
        assert!(!facts.pricing.tax_inclusive);
        assert!(
            check_cutover(&facts, 3, "2026-11-01").is_ok(),
            "the seeded approved THB property passes the retained gate"
        );

        // Unapproved config reads honestly and fails the accounting gate.
        let unapproved = property_cutover_facts("company", "property-2", &mut repo)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(unapproved.approved_by, None);
        assert_eq!(
            check_cutover(&unapproved, 3, "2026-11-01")
                .unwrap_err()
                .code,
            "PMS_IMPORT_ACCOUNTING"
        );

        // Foreign and missing properties are both concealed as absence.
        assert!(
            property_cutover_facts("company", "property-x", &mut repo)
                .await
                .unwrap()
                .is_none()
        );
        match check_property_cutover("company", "property-x", 3, "2026-11-01", &mut repo)
            .await
            .unwrap_err()
        {
            PgTransactionError::Business(error) => assert_eq!(error.code, "PMS_NOT_FOUND"),
            other => panic!("unexpected error: {other:?}"),
        }
        match check_property_cutover("company", "property-1", 2, "2026-11-01", &mut repo)
            .await
            .unwrap_err()
        {
            PgTransactionError::Business(error) => assert_eq!(error.code, "PMS_IMPORT_STALE"),
            other => panic!("unexpected error: {other:?}"),
        }
    })
    .await;
}

/// The import command's stored-batch read carries the definition's
/// property/version/cutover date, and its gate delegation resolves the
/// merged cutover port on the command connection.
#[tokio::test]
async fn import_batch_facts_and_gate_delegation_read_the_stored_rows() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        sqlx::query(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','acme','Acme',NULL,'company',NULL,'active')",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        property(
            &holding,
            "property-1",
            "company",
            "north",
            config(Some("reviewer")),
        )
        .await;
        property(&holding, "property-2", "company", "south", config(None)).await;
        sqlx::query(
            "INSERT INTO pms_import_batches(id,company_id,property_id,cutover_date,property_version,definition_json,report_json,state,created_by,created_at,updated_at) VALUES('batch-1','company','property-1','2026-11-01',3,'{}','{}','preview','maker',1,1)",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pms_import_batches(id,company_id,property_id,cutover_date,property_version,definition_json,report_json,state,created_by,approved_by,version,created_at,updated_at) VALUES('batch-2','company','property-1','2026-11-01',3,'{}','{}','approved','maker','reviewer',2,1,1)",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        // Person-alias evidence for iam_same_person: maker/maker-alias share
        // person-1; reviewer is a different person.
        sqlx::query(
            "INSERT INTO iam_members(company_id,user_id,principal_id,person_id) VALUES('company','maker','principal-maker','person-1'),('company','maker-alias','principal-alias','person-1'),('company','reviewer','principal-reviewer','person-2')",
        )
        .execute(holding.raw())
        .await
        .unwrap();

        let mut tx = holding.raw().begin().await.unwrap();
        let actor = PmsImportActor::new("maker", "assignment", "company", "{}");
        let mut repo = PgPmsImportCommand::new(&mut tx, &actor);
        let company = CompanyId::new("company").unwrap();

        let batch = repo.batch(&company, "batch-1").await.unwrap().unwrap();
        assert_eq!(batch.state.as_str(), "preview");
        assert_eq!(batch.version, 1);
        assert_eq!(batch.property_id, "property-1");
        assert_eq!(batch.expected_version, 3);
        assert_eq!(batch.cutover_date, "2026-11-01");
        assert_eq!(batch.definition_json, "{}");
        assert_eq!(batch.created_by, "maker");
        assert_eq!(batch.approved_by, None);
        assert_eq!(batch.opening_journal_id, None);
        assert!(repo.batch(&company, "batch-x").await.unwrap().is_none());

        let approved = repo.batch(&company, "batch-2").await.unwrap().unwrap();
        assert_eq!(approved.state.as_str(), "approved");
        assert_eq!(approved.version, 2);
        assert_eq!(approved.created_by, "maker");
        assert_eq!(approved.approved_by.as_deref(), Some("reviewer"));
        assert_eq!(approved.opening_journal_id, None);

        // The approve independence probe is the existing iam_same_person
        // SQL function on this connection: identity and person aliases
        // match, a different person (or alias in a foreign Company) does not.
        assert!(repo.same_person("maker", "maker", "company").await.unwrap());
        assert!(
            repo.same_person("maker-alias", "maker", "company")
                .await
                .unwrap()
        );
        assert!(
            !repo
                .same_person("reviewer", "maker", "company")
                .await
                .unwrap()
        );
        assert!(
            !repo
                .same_person("maker-alias", "maker", "other-company")
                .await
                .unwrap()
        );

        repo.check_property_cutover("company", "property-1", 3, "2026-11-01")
            .await
            .unwrap();
        match repo
            .check_property_cutover("company", "property-1", 2, "2026-11-01")
            .await
            .unwrap_err()
        {
            PgTransactionError::Business(error) => assert_eq!(error.code, "PMS_IMPORT_STALE"),
            other => panic!("unexpected error: {other:?}"),
        }
        match repo
            .check_property_cutover("company", "property-2", 3, "2026-11-01")
            .await
            .unwrap_err()
        {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "PMS_IMPORT_ACCOUNTING")
            }
            other => panic!("unexpected error: {other:?}"),
        }
        match repo
            .check_property_cutover("company", "property-x", 3, "2026-11-01")
            .await
            .unwrap_err()
        {
            PgTransactionError::Business(error) => assert_eq!(error.code, "PMS_NOT_FOUND"),
            other => panic!("unexpected error: {other:?}"),
        }
    })
    .await;
}

/// The import snapshot load returns exactly the kinds the simulation
/// planners inspect for one property — on the command connection, in
/// the owner read's kind order — and nothing from another property or
/// of a kind the planners never read.
#[tokio::test]
async fn import_snapshot_records_loads_only_planner_kinds_for_the_property() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        property(
            &holding,
            "property-1",
            "company",
            "north",
            config(Some("reviewer")),
        )
        .await;
        property(
            &holding,
            "property-2",
            "company",
            "south",
            config(Some("reviewer")),
        )
        .await;
        for (id, property_id, kind) in [
            ("rt-1", "property-1", "room_type"),
            ("rm-1", "property-1", "room"),
            ("rate-1", "property-1", "rate"),
            ("g-1", "property-1", "guest"),
            ("res-1", "property-1", "reservation"),
            ("stay-1", "property-1", "stay"),
            ("block-1", "property-1", "block"),
            ("task-1", "property-1", "task"),
            // Never read by the simulation planners.
            ("entry-1", "property-1", "entry"),
            // Another property's snapshot stays out.
            ("rt-2", "property-2", "room_type"),
        ] {
            sqlx::query(
                "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,$2,$3,'{}',1,1)",
            )
            .bind(id)
            .bind(property_id)
            .bind(kind)
            .execute(holding.raw())
            .await
            .unwrap();
        }

        let mut tx = holding.raw().begin().await.unwrap();
        let actor = PmsImportActor::new("maker", "assignment", "company", "{}");
        let mut repo = PgPmsImportCommand::new(&mut tx, &actor);
        let records = repo.snapshot_records("property-1").await.unwrap();
        let ids: Vec<&str> = records.iter().map(|record| record.id.as_str()).collect();
        assert_eq!(
            ids,
            ["rt-1", "rm-1", "rate-1", "g-1", "res-1", "stay-1", "block-1", "task-1"]
        );
        assert_eq!(records[0].kind, "room_type");
        assert!(repo.snapshot_records("property-x").await.unwrap().is_empty());
    })
    .await;
}

/// The full retained apply over real PostgreSQL on the command connection:
/// the simulated record delta persists (the opening entry stamped with the
/// empty journal id), the per-link party/payment/balance/document rows are
/// written, the property version bumps, and the batch transitions to
/// applied — all in the one serializable unit, returning the retained
/// `{id, state, version, propertyId, propertyVersion}` shape.
#[tokio::test]
async fn import_applied_persists_the_simulated_delta_and_opening_rows() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        sqlx::query(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','acme','Acme',NULL,'company',NULL,'active')",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        // property-1: version 3, open business date 2026-11-01, THB approved.
        property(
            &holding,
            "property-1",
            "company",
            "north",
            config(Some("reviewer")),
        )
        .await;
        let definition = serde_json::json!({
            "propertyId": "property-1", "expectedVersion": 3, "cutoverDate": "2026-11-01",
            "source": "legacy", "currency": "THB",
            "roomTypes": [{"key": "std", "name": "Standard", "capacity": 2}],
            "rooms": [{"key": "r1", "number": "101", "typeKey": "std"}],
            "rates": [{"key": "base", "name": "Base", "typeKey": "std",
                       "from": "2026-11-01", "to": "2026-12-31", "priceMinor": 100000}],
            "guests": [{"key": "g1", "name": "Guest One"}],
            "reservations": [{"key": "res1", "guestKey": "g1", "typeKey": "std", "rateKey": "base",
                              "roomKey": "r1", "arrival": "2026-11-02", "departure": "2026-11-05",
                              "adults": 1, "state": "reserved",
                              "opening": {"due": 0, "advance": 500, "advanceTax": 0, "deposit": 0}}]
        });
        sqlx::query(
            "INSERT INTO pms_import_batches(id,company_id,property_id,cutover_date,property_version,definition_json,report_json,state,created_by,approved_by,version,created_at,updated_at) VALUES('batch-apply','company','property-1','2026-11-01',3,$1,'{}','approved','maker','reviewer',2,1,1)",
        )
        .bind(definition.to_string())
        .execute(holding.raw())
        .await
        .unwrap();

        let mut tx = holding.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let actor = PmsImportActor::new("user", "assignment", "company", "{}");
        let result = {
            let mut repo = PgPmsImportCommand::new(&mut tx, &actor);
            applied(
                &actor,
                &serde_json::json!({"now": 1, "id": "batch-apply", "expectedVersion": 2}),
                "apply-key",
                &mut repo,
            )
            .await
            .unwrap()
        };
        assert_eq!(
            result,
            serde_json::json!({"id": "batch-apply", "state": "applied", "version": 3, "propertyId": "property-1", "propertyVersion": 4})
        );

        async fn count(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, sql: &'static str) -> i64 {
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&mut **tx)
                .await
                .unwrap()
        }
        assert_eq!(
            count(&mut tx, "SELECT count(*) FROM pms_records WHERE property_id='property-1' AND kind='entry'").await,
            1,
            "the simulated opening entry persisted"
        );
        let original_id = sqlx::query_scalar::<_, String>(
            "SELECT data_json::jsonb->>'originalId' FROM pms_records WHERE property_id='property-1' AND kind='entry'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(original_id, "", "no opening journal stamps the empty string");
        assert_eq!(
            count(&mut tx, "SELECT count(*) FROM finance_parties WHERE company_id='company' AND code LIKE 'PMS-%'").await,
            1,
            "the per-link guest party persisted"
        );
        assert_eq!(
            count(&mut tx, "SELECT count(*) FROM finance_payments WHERE company_id='company'").await,
            1,
            "the advance-pocket opening payment persisted"
        );
        assert_eq!(
            count(&mut tx, "SELECT count(*) FROM pms_import_balances WHERE batch_id='batch-apply'").await,
            1,
            "the opening balance persisted"
        );
        assert_eq!(
            count(&mut tx, "SELECT count(*) FROM pms_documents WHERE property_id='property-1' AND kind='opening'").await,
            1,
            "the opening document persisted"
        );
        assert_eq!(
            count(&mut tx, "SELECT version::bigint FROM pms_properties WHERE id='property-1'").await,
            4,
            "the property bump is in the same unit"
        );
        let batch = sqlx::query_scalar::<_, String>(
            "SELECT state||':'||version::text FROM pms_import_batches WHERE id='batch-apply'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(batch, "applied:3");
        tx.rollback().await.unwrap();
    })
    .await;
}

fn apply_definition() -> serde_json::Value {
    serde_json::json!({
        "propertyId": "property-1", "expectedVersion": 3, "cutoverDate": "2026-11-01",
        "source": "legacy", "currency": "THB",
        "roomTypes": [{"key": "std", "name": "Standard", "capacity": 2}],
        "rooms": [{"key": "r1", "number": "101", "typeKey": "std"}],
        "rates": [{"key": "base", "name": "Base", "typeKey": "std",
                   "from": "2026-11-01", "to": "2026-12-31", "priceMinor": 100000}],
        "guests": [{"key": "g1", "name": "Guest One"}],
        "reservations": [{"key": "res1", "guestKey": "g1", "typeKey": "std", "rateKey": "base",
                          "roomKey": "r1", "arrival": "2026-11-02", "departure": "2026-11-05",
                          "adults": 1, "state": "reserved",
                          "opening": {"due": 0, "advance": 500, "advanceTax": 0, "deposit": 0}}]
    })
}

async fn seed_apply_batch(pool: &DatabasePool, batch_id: &str) {
    sqlx::query(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','acme','Acme',NULL,'company',NULL,'active')",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    property(pool, "property-1", "company", "north", config(Some("reviewer"))).await;
    sqlx::query(
        "INSERT INTO pms_import_batches(id,company_id,property_id,cutover_date,property_version,definition_json,report_json,state,created_by,approved_by,version,created_at,updated_at) VALUES($1,'company','property-1','2026-11-01',3,$2,'{}','approved','maker','reviewer',2,1,1)",
    )
    .bind(batch_id)
    .bind(apply_definition().to_string())
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn tx_count(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, sql: &'static str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .fetch_one(&mut **tx)
        .await
        .unwrap()
}

async fn pool_count(pool: &DatabasePool, sql: &'static str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

struct RecordingOpening {
    calls: Arc<Mutex<Vec<String>>>,
    fail_payment: bool,
}

impl PmsImportFinanceOpeningPort for RecordingOpening {
    fn ensure_opening_party<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        command: &'a PartyWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), PmsImportFinanceOpeningError> {
        Box::pin(async move {
            self.calls.lock().unwrap().push(format!(
                "party:{}:{}:{}:{}",
                command.party_id, command.company_id, command.code, command.name
            ));
            sqlx::query(
                "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) VALUES($1,$2,'customer',$3,$4,'THB','active',$5,$6) ON CONFLICT(id) DO NOTHING",
            )
            .bind(command.party_id)
            .bind(command.company_id)
            .bind(command.code)
            .bind(command.name)
            .bind(command.now)
            .bind(command.now2)
            .execute(&mut *connection)
            .await?;
            Ok(())
        })
    }

    fn create_opening_payment<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        command: &'a PaymentWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), PmsImportFinanceOpeningError> {
        Box::pin(async move {
            self.calls.lock().unwrap().push(format!(
                "payment:{}:{}:{}:{}:{}:{}:{}",
                command.payment_id,
                command.company_id,
                command.party_id,
                command.payment_number,
                command.cutover_date,
                command.total,
                command.journal_id.unwrap_or("<none>")
            ));
            if self.fail_payment {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "TEST_OPENING_PAYMENT_FAILED",
                    "Opening payment port failed.",
                )
                .into());
            }
            sqlx::query(
                "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,status,journal_id,created_by,approved_by,created_at,updated_at) VALUES($1,$2,$3,'receipt',$4,$5,'THB',$6,0,'settled',$7,$8,$9,$10,$11)",
            )
            .bind(command.payment_id)
            .bind(command.company_id)
            .bind(command.party_id)
            .bind(command.payment_number)
            .bind(command.cutover_date)
            .bind(command.total)
            .bind(command.journal_id)
            .bind(command.created_by)
            .bind(command.approved_by)
            .bind(command.now)
            .bind(command.now2)
            .execute(&mut *connection)
            .await?;
            Ok(())
        })
    }
}

#[tokio::test]
async fn import_finance_opening_port_delegation_persists_on_command_connection() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        seed_apply_batch(&holding, "batch-port-ok").await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut tx = holding.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let actor = PmsImportActor::new("user", "assignment", "company", "{}");
        let result = {
            let mut repo = PgPmsImportCommand::new_with_finance_opening_port(
                &mut tx,
                &actor,
                RecordingOpening {
                    calls: Arc::clone(&calls),
                    fail_payment: false,
                },
            );
            applied(
                &actor,
                &serde_json::json!({"now": 1, "id": "batch-port-ok", "expectedVersion": 2}),
                "apply-port-ok",
                &mut repo,
            )
            .await
            .unwrap()
        };
        assert_eq!(
            result,
            serde_json::json!({"id": "batch-port-ok", "state": "applied", "version": 3, "propertyId": "property-1", "propertyVersion": 4})
        );
        let recorded = calls.lock().unwrap().clone();
        assert_eq!(recorded.len(), 2);
        assert!(recorded[0].starts_with("party:"));
        assert!(recorded[0].contains(":company:PMS-"));
        assert!(recorded[0].ends_with(":Guest One"));
        assert!(recorded[1].starts_with("payment:"));
        assert!(recorded[1].contains(":company:"));
        assert!(recorded[1].contains(":OPENING-"));
        assert!(recorded[1].contains(":2026-11-01:500:"));
        assert!(recorded[1].ends_with(":<none>"));
        assert_eq!(
            tx_count(
                &mut tx,
                "SELECT count(*) FROM finance_parties WHERE company_id='company' AND code LIKE 'PMS-%'"
            )
            .await,
            1
        );
        assert_eq!(
            tx_count(
                &mut tx,
                "SELECT count(*) FROM finance_payments WHERE company_id='company'"
            )
            .await,
            1
        );
        let party_id = sqlx::query_scalar::<_, String>(
            "SELECT id FROM finance_parties WHERE company_id='company' AND code LIKE 'PMS-%'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let payment_party_id = sqlx::query_scalar::<_, String>(
            "SELECT party_id FROM finance_payments WHERE company_id='company'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(party_id, payment_party_id);
        assert_eq!(
            tx_count(
                &mut tx,
                "SELECT count(*) FROM pms_records WHERE property_id='property-1' AND kind='entry'"
            )
            .await,
            1
        );
        assert_eq!(
            tx_count(
                &mut tx,
                "SELECT count(*) FROM pms_import_balances WHERE batch_id='batch-port-ok'"
            )
            .await,
            1
        );
        assert_eq!(
            tx_count(
                &mut tx,
                "SELECT count(*) FROM pms_documents WHERE property_id='property-1' AND kind='opening'"
            )
            .await,
            1
        );
        assert_eq!(
            tx_count(
                &mut tx,
                "SELECT version::bigint FROM pms_properties WHERE id='property-1'"
            )
            .await,
            4
        );
        let batch = sqlx::query_scalar::<_, String>(
            "SELECT state||':'||version::text FROM pms_import_batches WHERE id='batch-port-ok'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(batch, "applied:3");
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn import_finance_opening_port_failure_rolls_back_the_apply() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        seed_apply_batch(&holding, "batch-port-fail").await;
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut tx = holding.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let actor = PmsImportActor::new("user", "assignment", "company", "{}");
        let result = {
            let mut repo = PgPmsImportCommand::new_with_finance_opening_port(
                &mut tx,
                &actor,
                RecordingOpening {
                    calls: Arc::clone(&calls),
                    fail_payment: true,
                },
            );
            applied(
                &actor,
                &serde_json::json!({"now": 1, "id": "batch-port-fail", "expectedVersion": 2}),
                "apply-port-fail",
                &mut repo,
            )
            .await
        };
        match result.unwrap_err() {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "TEST_OPENING_PAYMENT_FAILED")
            }
            other => panic!("unexpected error: {other:?}"),
        }
        let recorded = calls.lock().unwrap().clone();
        assert_eq!(recorded.len(), 2);
        assert!(recorded[0].starts_with("party:"));
        assert!(recorded[1].starts_with("payment:"));
        assert_eq!(
            tx_count(
                &mut tx,
                "SELECT count(*) FROM finance_parties WHERE company_id='company' AND code LIKE 'PMS-%'"
            )
            .await,
            1
        );
        assert_eq!(
            tx_count(
                &mut tx,
                "SELECT count(*) FROM finance_payments WHERE company_id='company'"
            )
            .await,
            0
        );
        assert_eq!(
            tx_count(
                &mut tx,
                "SELECT count(*) FROM pms_records WHERE property_id='property-1' AND kind='entry'"
            )
            .await,
            1
        );
        tx.rollback().await.unwrap();
        assert_eq!(
            pool_count(
                &holding,
                "SELECT count(*) FROM finance_parties WHERE company_id='company' AND code LIKE 'PMS-%'"
            )
            .await,
            0
        );
        assert_eq!(
            pool_count(
                &holding,
                "SELECT count(*) FROM finance_payments WHERE company_id='company'"
            )
            .await,
            0
        );
        assert_eq!(
            pool_count(
                &holding,
                "SELECT count(*) FROM pms_records WHERE property_id='property-1' AND kind='entry'"
            )
            .await,
            0
        );
        assert_eq!(
            pool_count(
                &holding,
                "SELECT count(*) FROM pms_import_balances WHERE batch_id='batch-port-fail'"
            )
            .await,
            0
        );
        assert_eq!(
            pool_count(
                &holding,
                "SELECT count(*) FROM pms_documents WHERE property_id='property-1' AND kind='opening'"
            )
            .await,
            0
        );
        assert_eq!(
            pool_count(
                &holding,
                "SELECT version::bigint FROM pms_properties WHERE id='property-1'"
            )
            .await,
            3
        );
        let batch = sqlx::query_scalar::<_, String>(
            "SELECT state||':'||version::text FROM pms_import_batches WHERE id='batch-port-fail'",
        )
        .fetch_one(holding.raw())
        .await
        .unwrap();
        assert_eq!(batch, "approved:2");
    })
    .await;
}

#[tokio::test]
async fn stale_property_binding_cannot_serve_data_after_reassignment() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        property(
            &holding,
            "property-1",
            "company",
            "north",
            config(Some("reviewer")),
        )
        .await;
        let mut tx = holding.raw().begin().await.unwrap();
        let before = {
            let mut repo = PgPmsPropertyCutover::new(&mut tx);
            check_property_cutover("company", "property-1", 3, "2026-11-01", &mut repo)
                .await
                .unwrap()
        };
        assert_eq!(before.branch_id, "north");
        assert_eq!(before.property_version, 3);
        let updated = sqlx::query(
            "UPDATE pms_properties SET company_id='other-company' WHERE id='property-1'",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let reassigned = {
            let mut repo = PgPmsPropertyCutover::new(&mut tx);
            assert!(
                property_cutover_facts("company", "property-1", &mut repo)
                    .await
                    .unwrap()
                    .is_none(),
                "the stale company binding must not serve facts after reassignment"
            );
            match check_property_cutover("company", "property-1", 3, "2026-11-01", &mut repo)
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => assert_eq!(error.code, "PMS_NOT_FOUND"),
                other => panic!("unexpected error: {other:?}"),
            }
            property_cutover_facts("other-company", "property-1", &mut repo)
                .await
                .unwrap()
                .unwrap()
        };
        assert_eq!(reassigned.branch_id, "north");
        assert_eq!(reassigned.property_version, 3);
        let actor = PmsImportActor::new("maker", "assignment", "company", "{}");
        let mut commands = PgPmsImportCommand::new(&mut tx, &actor);
        match commands
            .check_property_cutover("company", "property-1", 3, "2026-11-01")
            .await
            .unwrap_err()
        {
            PgTransactionError::Business(error) => assert_eq!(error.code, "PMS_NOT_FOUND"),
            other => panic!("unexpected error: {other:?}"),
        }
    })
    .await;
}
