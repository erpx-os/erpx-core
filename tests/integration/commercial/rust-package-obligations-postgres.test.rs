#[path = "../../support/rust-postgres.rs"]
#[allow(dead_code)]
mod fixture;
use erpx_commercial_server::public::package_obligations::*;
use erpx_commercial_server::public::purchases::*;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, HoldingId, TimestampMillis, UserId,
};
use sqlx::{Connection, PgConnection};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

type Error = PgTransactionError<BusinessError>;

fn holding() -> HoldingId {
    HoldingId::new("holding").unwrap()
}

fn company() -> CompanyId {
    CompanyId::new("company").unwrap()
}

struct CommandClock;

impl Clock for CommandClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(2000)
    }
}

fn actor(company_id: &str) -> PackageSettlementActor {
    PackageSettlementActor {
        company_id: CompanyId::new(company_id).unwrap(),
        holding_id: holding(),
        user_id: UserId::new("synthetic-actor").unwrap(),
        assignment_id: AssignmentId::new("assignment-1").unwrap(),
    }
}

fn business(error: Error) -> (&'static str, String) {
    match error {
        Error::Business(error) => (error.code, error.message.to_owned()),
        Error::Persistence(error) => panic!("persistence error: {error:?}"),
    }
}

struct RecordingLock {
    calls: Arc<AtomicUsize>,
    companies: Arc<Mutex<Vec<String>>>,
    actors: Arc<Mutex<Vec<Option<String>>>>,
}

impl RecordingLock {
    fn new() -> (Self, Arc<AtomicUsize>, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<Option<String>>>>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let companies = Arc::new(Mutex::new(Vec::new()));
        let actors = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                calls: calls.clone(),
                companies: companies.clone(),
                actors: actors.clone(),
            },
            calls,
            companies,
            actors,
        )
    }
}

impl PackageObligationSourceLock for RecordingLock {
    fn lock_sources<'a>(
        &'a self,
        lock: &'a PackageSettlementSourceLock,
        connection: &'a mut PgConnection,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>> {
        Box::pin(async move {
            let source = package_settlement_source(lock)?;
            self.companies
                .lock()
                .unwrap()
                .push(source.company_id.to_owned());
            self.actors.lock().unwrap().push(
                source
                    .actor
                    .map(|actor| actor.company_id.as_str().to_owned()),
            );
            sqlx::query("LOCK TABLE settlement_facts IN SHARE MODE")
                .execute(&mut *connection)
                .await?;
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
}

struct FactReader;

impl PackageObligationReader for FactReader {
    fn read_obligations<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        input: &'a PackageObligationInput,
        module_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<PackageObligationObservation, Error>> + Send + 'a>>
    {
        Box::pin(async move {
            let outstanding: Option<i64> = sqlx::query_scalar(
                "SELECT sum(outstanding)::bigint FROM settlement_facts WHERE company_id=$1 AND package_id=$2",
            )
            .bind(&input.company_id)
            .bind(&input.package_id)
            .fetch_one(&mut *connection)
            .await?;
            Ok(PackageObligationObservation {
                company_id: input.company_id.clone(),
                package_id: input.package_id.clone(),
                module_id: module_id.to_owned(),
                revision: "synthetic-revision".into(),
                observed_at: input.now,
                outstanding: outstanding.unwrap_or(0),
            })
        })
    }
}

struct FactPolicy;

impl PgPackageGrantPolicy for FactPolicy {
    async fn prepare_sources(
        &mut self,
        _: &mut PgConnection,
        _: &GrantChange,
    ) -> Result<(), Error> {
        Ok(())
    }
    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        _: &HoldingId,
        _: &CompanyId,
    ) -> Result<UserId, Error> {
        UserId::new("synthetic-actor").map_err(Error::from)
    }
    async fn obligations(
        &mut self,
        connection: &mut PgConnection,
        company: &CompanyId,
        package: &str,
    ) -> Result<i64, Error> {
        let outstanding: Option<i64> = sqlx::query_scalar(
            "SELECT sum(outstanding)::bigint FROM settlement_facts WHERE company_id=$1 AND package_id=$2",
        )
        .bind(company.as_str())
        .bind(package)
        .fetch_one(&mut *connection)
        .await?;
        Ok(outstanding.unwrap_or(0))
    }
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
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("CREATE TABLE settlement_facts(company_id text NOT NULL,package_id text NOT NULL,outstanding bigint NOT NULL)")
        .execute(&mut *tx).await.unwrap();
    sqlx::query("CREATE TABLE settlement_parents(id integer PRIMARY KEY)")
        .execute(&mut *tx).await.unwrap();
    sqlx::query("CREATE TABLE settlement_children(id integer PRIMARY KEY,parent_id integer REFERENCES settlement_parents(id) DEFERRABLE INITIALLY DEFERRED)")
        .execute(&mut *tx).await.unwrap();
    for (company_id, package_id) in [
        ("company", "legal"),
        ("company", "sales"),
        ("company-b", "legal"),
    ] {
        sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES($1,$2,1,'active',0,3000,1,'Synthetic approval','PRIVATE_GRANT_EVIDENCE',1000)")
            .bind(company_id).bind(package_id)
            .execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'pkgoblig-fixture-'||company_id||'-'||package_id,company_id,package_id,'fixture-a','pkgoblig-fixture-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),1000 FROM company_package_grants WHERE company_id=$1 AND package_id=$2")
            .bind(company_id).bind(package_id)
            .execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
}

async fn grant_version(pool: &DatabasePool, company_id: &str, package_id: &str) -> i32 {
    sqlx::query_scalar("SELECT version FROM company_package_grants WHERE company_id=$1 AND package_id=$2")
        .bind(company_id)
        .bind(package_id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn settlement_lock_bytes_block_writer_and_token_scopes_to_tx() {
    fixture::with_database_scoped(2, "pkgoblig_a", |pool| async move {
        setup(&pool).await;
        assert_eq!(
            settlement_lock_sql().unwrap(),
            "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE"
        );
        let (lock, calls, companies, actors) = RecordingLock::new();
        let accepted = actor("company");
        let mut tx_a = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let locks: Vec<&dyn PackageObligationSourceLock> = vec![&lock];
        let outcome = with_package_settlement_sources(
            &mut *tx_a,
            "company",
            &locks,
            Some(&accepted),
            |_| async { Ok::<(), Error>(()) },
        )
        .await;
        outcome.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(companies.lock().unwrap().as_slice(), ["company"]);
        assert_eq!(
            actors.lock().unwrap().as_slice(),
            [Some("company".to_owned())]
        );
        let mut tx_b = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::query("SET LOCAL lock_timeout='200ms'")
            .execute(&mut *tx_b)
            .await
            .unwrap();
        let blocked = sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company-b','sales',1,'active',0,3000,1,'Synthetic approval','PRIVATE_GRANT_EVIDENCE',1000)")
            .execute(&mut *tx_b)
            .await;
        assert!(blocked.is_err(), "writer must wait behind settlement lock");
        tx_b.rollback().await.unwrap();
        tx_a.commit().await.unwrap();
        let mut tx_c = pool.raw().begin().await.unwrap();
        sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company-b','sales',1,'active',0,3000,1,'Synthetic approval','PRIVATE_GRANT_EVIDENCE',1000)")
            .execute(&mut *tx_c).await.unwrap();
        tx_c.rollback().await.unwrap();
        let mut tx_b2 = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        with_package_settlement_sources(
            &mut *tx_b2,
            "company-b",
            &locks,
            Some(&actor("company-b")),
            |_| async { Ok::<(), Error>(()) },
        )
        .await
        .unwrap();
        tx_b2.rollback().await.unwrap();
        assert_eq!(
            companies.lock().unwrap().as_slice(),
            ["company", "company-b"]
        );
    })
    .await;
}

#[tokio::test]
async fn actor_company_mismatch_rejects_before_any_lock() {
    fixture::with_database_scoped(2, "pkgoblig_b", |pool| async move {
        setup(&pool).await;
        let (lock, calls, _, _) = RecordingLock::new();
        let locks: Vec<&dyn PackageObligationSourceLock> = vec![&lock];
        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let error = with_package_settlement_sources(
            &mut *tx,
            "company",
            &locks,
            Some(&actor("company-b")),
            |_| async { Ok::<(), Error>(()) },
        )
        .await
        .unwrap_err();
        assert_eq!(
            business(error).0,
            "PACKAGE_SETTLEMENT_ACTOR_COMPANY_REQUIRED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        sqlx::query("SET LOCAL lock_timeout='200ms'")
            .execute(&mut *tx)
            .await
            .unwrap();
        let mut writer = pool.raw().begin().await.unwrap();
        sqlx::query("SET LOCAL lock_timeout='200ms'")
            .execute(&mut *writer)
            .await
            .unwrap();
        sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company-b','sales',1,'active',0,3000,1,'Synthetic approval','PRIVATE_GRANT_EVIDENCE',1000)")
            .execute(&mut *writer).await.unwrap();
        writer.rollback().await.unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(grant_version(&pool, "company", "legal").await, 1);
    })
    .await;
}

fn grant_change(state: &str, version: i64, key: &str) -> GrantChange {
    GrantChange {
        grant: CompanyPackageGrant {
            company_id: "company".into(),
            package_id: "legal".into(),
            package_version: 1,
            state: state.into(),
            starts_at: 0,
            ends_at: Some(3000),
            version,
            reason: format!("Reviewed transition to {state}"),
            evidence: "PRIVATE_GRANT_EVIDENCE".into(),
        },
        expected_version: version - 1,
        idempotency_key: key.into(),
    }
}

async fn apply_grant(pool: &DatabasePool, input: GrantChange) -> Result<(), Error> {
    let mut tx = pool
        .raw()
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await?;
    let catalogue = current_package_catalogue()?;
    let mut policy = FactPolicy;
    let clock = CommandClock;
    let result = PgPackageGrantCommands::new(
        holding(),
        company(),
        &mut *tx,
        &catalogue,
        &mut policy,
        &clock,
    )
    .apply(&input)
    .await;
    match result {
        Ok(_) => {
            tx.commit().await?;
            Ok(())
        }
        Err(error) => {
            tx.rollback().await?;
            Err(error)
        }
    }
}

#[tokio::test]
async fn legal_obligations_remain_rollback_commit_and_replay() {
    fixture::with_database_scoped(2, "pkgoblig_c", |pool| async move {
        setup(&pool).await;
        sqlx::query("INSERT INTO settlement_facts VALUES('company','legal',2)")
            .execute(pool.raw())
            .await
            .unwrap();
        apply_grant(&pool, grant_change("draining", 2, "pkgoblig-drain-0001"))
            .await
            .unwrap();
        assert_eq!(grant_version(&pool, "company", "legal").await, 2);
        let blocked = grant_change("inactive", 3, "pkgoblig-inact-0001");
        let error = apply_grant(&pool, blocked.clone()).await.unwrap_err();
        assert_eq!(business(error).0, "PACKAGE_OBLIGATIONS_REMAIN");
        assert_eq!(grant_version(&pool, "company", "legal").await, 2);
        sqlx::query("DELETE FROM settlement_facts")
            .execute(pool.raw())
            .await
            .unwrap();
        apply_grant(&pool, blocked.clone()).await.unwrap();
        assert_eq!(grant_version(&pool, "company", "legal").await, 3);
        sqlx::query("INSERT INTO settlement_facts VALUES('company','legal',5)")
            .execute(pool.raw())
            .await
            .unwrap();
        apply_grant(&pool, blocked).await.unwrap();
        assert_eq!(grant_version(&pool, "company", "legal").await, 3);
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM company_package_grant_events WHERE id='pkgoblig-inact-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(events, 1);
    })
    .await;
}

#[tokio::test]
async fn snapshot_under_locks_flush_order_and_fail_closed_legs() {
    fixture::with_database_scoped(2, "pkgoblig_d", |pool| async move {
        setup(&pool).await;
        let (lock, calls, _, _) = RecordingLock::new();
        let locks: Vec<&dyn PackageObligationSourceLock> = vec![&lock];
        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let catalogue = current_package_catalogue().unwrap();
        let reader = FactReader;
        let reader_map: BTreeMap<&str, &dyn PackageObligationReader> =
            BTreeMap::from([("legal", &reader as &dyn PackageObligationReader)]);
        let total = with_package_settlement_sources(
            &mut *tx,
            "company",
            &locks,
            None,
            |connection| {
                let catalogue = &catalogue;
                let reader_map = &reader_map;
                async move {
                    sqlx::query("INSERT INTO settlement_parents VALUES(1)")
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO settlement_children VALUES(1,1)")
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO settlement_facts VALUES('company','legal',4)")
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                        .execute(&mut *connection)
                        .await?;
                    let input = PackageObligationInput {
                        company_id: "company".into(),
                        package_id: "legal".into(),
                        package_version: 1,
                        now: 2000,
                    };
                    Ok::<i64, Error>(read_package_obligations(connection, catalogue, &input, reader_map)
                        .await?
                        .total)
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(total, 4);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        tx.commit().await.unwrap();
        let seen: i64 = sqlx::query_scalar("SELECT coalesce(sum(outstanding),0)::bigint FROM settlement_facts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(seen, 4);
        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let flushed = with_package_settlement_sources(
            &mut *tx,
            "company",
            &locks,
            None,
            |connection| {
                async move {
                    sqlx::query("INSERT INTO settlement_children VALUES(2,99)")
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                        .execute(&mut *connection)
                        .await?;
                    Ok::<(), Error>(())
                }
            },
        )
        .await;
        assert!(flushed.is_err(), "deferred FK must surface at flush");
        tx.rollback().await.unwrap();
        let children: i64 = sqlx::query_scalar("SELECT count(*) FROM settlement_children")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(children, 1);
        let mut tx = pool.raw().begin().await.unwrap();
        let empty: BTreeMap<&str, &dyn PackageObligationReader> = BTreeMap::new();
        let error = owner_package_obligations(&mut *tx, &catalogue, "company", "sales", 2000, &empty)
            .await
            .unwrap_err();
        assert_eq!(
            business(error).0,
            "PACKAGE_OBLIGATION_READER_REQUIRED:sales"
        );
        let error = owner_package_obligations(&mut *tx, &catalogue, "company", "service", 2000, &empty)
            .await
            .unwrap_err();
        assert_eq!(business(error).0, "NATIVE_SERVICE_PACKAGE_REQUIRED");
        tx.rollback().await.unwrap();
        assert_eq!(grant_version(&pool, "company", "sales").await, 1);
        for inputs in [
            vec![
                settlement_input("company", "legal", 1),
                settlement_input("company-b", "finance", 1),
            ],
            vec![
                settlement_input("company", "legal", 1),
                settlement_input("company", "legal", 1),
            ],
        ] {
            assert_eq!(
                validate_settlement_inputs(&inputs).unwrap_err().code,
                "PACKAGE_OBLIGATION_SOURCES_REQUIRED"
            );
        }
        assert_eq!(grant_version(&pool, "company", "legal").await, 1);
    })
    .await;
}

fn settlement_input(company: &str, package: &str, version: i64) -> SettlementInput {
    SettlementInput {
        company_id: company.into(),
        package_id: package.into(),
        package_version: version,
    }
}
