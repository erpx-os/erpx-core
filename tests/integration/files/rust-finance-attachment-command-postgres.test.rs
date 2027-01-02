//! Actual PostgreSQL proof of the exact function the mounted composition route
//! calls: `execute_on_unit` on the caller's serializable connection.
//!
//! The test Finance port calls the real Finance owner functions on the caller's
//! connection, exactly as `platform/composition/src/finance_attachment_binding.rs`
//! does. The set is still `draft` when the guard runs and already `bound` when
//! the version step runs, so the guard, the Files bind and the step share one
//! caller unit. One command key writes one receipt and one bound set.
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_files_server::public::finance_attachment_command::{
    BumpVersion, FinanceAttachmentActor, FinanceAttachmentCommand,
    FinanceAttachmentVersionPort,
    FinanceVersionStep, bind_finance_attachment, execute_on_unit,
};
use erpx_finance_server::public::attachment_version::{
    AttachmentVersionActor, assert_attachment_version, bump_attachment_version,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    TransactionOptions, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sqlx::{Connection, PgConnection, Row};
use std::sync::{Arc, Mutex};

type Error = PgTransactionError<BusinessError>;

const KEY: &str = "finance-attachment-0001";
const NOW: i64 = 500;

async fn setup(pool: &DatabasePool) {
    let migrations = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart','company','Main','THB','user-1',10,10);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES('period','company','2026-11','2026-11-01','2026-11-30',10);\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,memo,status,created_by,created_at,updated_at) VALUES('journal-1','company','chart','period','J-1','2026-11-23','THB','Binding','draft','user-1',10,10);\
         INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) \
           VALUES('upload-1','finance_journal','journal-1','manual','proof.pdf','application/pdf',10,'stage-1','ready','user-1',4102444800000,1000,1000),\
           ('upload-x','finance_journal','journal-1','manual','foreign.pdf','application/pdf',10,'stage-x','ready','user-1',4102444800000,1000,1000),\
           ('upload-foreign','finance_journal','journal-1','manual','other.pdf','application/pdf',10,'stage-foreign','ready','user-1',4102444800000,1000,1000),\
           ('upload-stale-proof','finance_journal','journal-1','manual','pending.pdf','application/pdf',10,'stage-stale-proof','ready','user-1',4102444800000,1000,1000);\
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) \
           VALUES('source-1','upload-1','finance_journal','journal-1','manual','object-1',1,'proof.pdf','application/pdf',10,repeat('a',64),'user-1',1000,'company','application/pdf','available',1000,1000),\
           ('source-x','upload-x','finance_journal','journal-1','manual','object-x',1,'foreign.pdf','application/pdf',10,repeat('b',64),'user-1',1000,'company','application/pdf','available',1000,1000),\
           ('source-foreign','upload-foreign','finance_journal','journal-1','manual','object-foreign',1,'other.pdf','application/pdf',10,repeat('c',64),'user-1',1000,'other-company','application/pdf','available',1000,1000),\
           ('source-stale-proof','upload-stale-proof','finance_journal','journal-1','manual','object-stale-proof',1,'pending.pdf','application/pdf',10,repeat('d',64),'user-1',1000,'company','application/pdf','scanning',NULL,NULL);\
         INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) \
           VALUES('set-1','company','finance_journal','journal-1','record','manual',1,1,'internal','{}',1,10,'draft','user-1',1000,1000),\
           ('set-x','company','finance_unknown','journal-1','record','manual',1,1,'internal','{}',1,10,'draft','user-1',1000,1000),\
           ('set-stale','company','finance_journal','journal-1','record','manual',99,1,'internal','{}',1,10,'draft','user-1',1000,1000),\
           ('set-foreign','other-company','finance_journal','journal-1','record','manual',1,1,'internal','{}',1,10,'draft','user-1',1000,1000),\
           ('set-stale-proof','company','finance_journal','journal-1','record','proof-stale',1,1,'internal','{}',1,10,'draft','user-1',1000,1000);\
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) \
           VALUES('link-1','set-1','source-1','draft','user-1',1000,4102444800000),\
           ('link-x','set-x','source-x','draft','user-1',1000,4102444800000),\
           ('link-stale','set-stale','source-1','draft','user-1',1000,4102444800000),\
           ('link-foreign','set-foreign','source-foreign','draft','user-1',1000,4102444800000),\
           ('link-stale-proof','set-stale-proof','source-stale-proof','draft','user-1',1000,4102444800000);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn test_actor() -> FinanceAttachmentActor {
    FinanceAttachmentActor {
        user_id: "user-1".into(),
        assignment_id: "grant-1".into(),
        company_id: "company".into(),
        role: "finance_writer".into(),
        scope_kind: "company".into(),
        permissions: vec!["finance.write".to_owned()],
    }
}

/// Owned command facts so a `run_once` callback can borrow a stable view while
/// the caller retains the unit. No value is leaked and no pool is opened.
#[derive(Clone)]
struct Input {
    actor: FinanceAttachmentActor,
    key: CommandKey,
    company: String,
    target_type: String,
    target_id: String,
    link_ids: Vec<String>,
    version: i64,
    now: i64,
}

impl Input {
    fn new(target_type: &str, version: i64, now: i64, key: &str) -> Self {
        let link = if target_type == "finance_journal" {
            "link-1"
        } else {
            "link-x"
        };
        Self::with_link(target_type, link, version, now, key)
    }

    fn with_link(target_type: &str, link: &str, version: i64, now: i64, key: &str) -> Self {
        Self {
            actor: test_actor(),
            key: CommandKey::new(key).unwrap(),
            company: "company".into(),
            target_type: target_type.into(),
            target_id: "journal-1".into(),
            link_ids: vec![link.to_owned()],
            version,
            now,
        }
    }

    fn view(&self) -> FinanceAttachmentCommand<'_> {
        FinanceAttachmentCommand {
            actor: &self.actor,
            command: &self.key,
            company_id: &self.company,
            target_type: &self.target_type,
            target_id: &self.target_id,
            expected_version: self.version,
            link_ids: &self.link_ids,
            now: self.now,
        }
    }
}

/// The composition-side port, implemented here against the real Finance owner
/// functions on the caller connection. It records the Files set state observed
/// at each step to prove guard-before-bind-before-bump in one transaction.
#[derive(Clone, Default)]
struct PgFinancePort {
    calls: Arc<Mutex<Vec<String>>>,
}

fn finance_actor(actor: &FinanceAttachmentActor) -> AttachmentVersionActor {
    AttachmentVersionActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        company_id: actor.company_id.clone(),
        role: actor.role.clone(),
        scope_kind: actor.scope_kind.clone(),
        permissions: actor.permissions.clone(),
    }
}

async fn observed_set_state(
    c: &mut PgConnection,
    company_id: &str,
    target_id: &str,
) -> Result<String, Error> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE((SELECT state FROM attachment_sets WHERE company_id=$1 AND target_id=$2 AND state='bound' LIMIT 1), \
         (SELECT state FROM attachment_sets WHERE company_id=$1 AND target_id=$2 LIMIT 1))",
    )
    .bind(company_id)
    .bind(target_id)
    .fetch_one(&mut *c)
    .await?)
}

impl FinanceAttachmentVersionPort for PgFinancePort {
    fn assert_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a FinanceAttachmentActor,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let state = observed_set_state(c, &actor.company_id, target_id).await?;
            self.calls
                .lock()
                .unwrap()
                .push(format!("assert:{state}:{expected_version}"));
            assert_attachment_version(
                c,
                &finance_actor(actor),
                target_type,
                target_id,
                expected_version,
            )
            .await
        })
    }

    fn bump_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a FinanceAttachmentActor,
        command_key: &'a CommandKey,
        call: BumpVersion<'a>,
    ) -> PgWorkFuture<'a, FinanceVersionStep, BusinessError> {
        let BumpVersion {
            target_type,
            target_id,
            expected_version,
            now,
        } = call;
        Box::pin(async move {
            let state = observed_set_state(c, &actor.company_id, target_id).await?;
            self.calls.lock().unwrap().push(format!(
                "bump:{state}:{}:{expected_version}",
                command_key.as_str()
            ));
            let step = bump_attachment_version(
                c,
                &finance_actor(actor),
                command_key,
                target_type,
                target_id,
                expected_version,
                now,
            )
            .await?;
            Ok(FinanceVersionStep {
                target_type: step.target_type,
                target_id: step.target_id,
                changed: step.changed,
                version: step.version,
            })
        })
    }
}

async fn run<T, F>(pool: &DatabasePool, work: F) -> Result<T, Error>
where
    T: Send + 'static,
    F: for<'a> FnOnce(&'a mut PgConnection) -> PgWorkFuture<'a, T, BusinessError> + Send,
{
    PgUnitOfWork::new(pool.clone())
        .run_once::<T, BusinessError, _>(TransactionOptions::default(), work)
        .await
}

fn denied<T: std::fmt::Debug>(result: &Result<T, Error>) -> &'static str {
    match result {
        Err(PgTransactionError::Business(error)) => error.code,
        _ => panic!("expected an owner denial, got {result:?}"),
    }
}

async fn write_counts(pool: &DatabasePool) -> [i64; 7] {
    let mut counts = [0; 7];
    for (slot, query) in counts.iter_mut().zip([
        "SELECT version FROM finance_journals WHERE id='journal-1'",
        "SELECT count(*) FROM attachment_sets WHERE state='bound'",
        "SELECT count(*) FROM attachment_links WHERE state='bound'",
        "SELECT count(*) FROM attachment_events",
        "SELECT count(*) FROM command_receipts",
        "SELECT count(*) FROM audit_events",
        "SELECT count(*) FROM outbox_events",
    ]) {
        *slot = sqlx::query_scalar(query)
            .fetch_one(pool.raw())
            .await
            .unwrap();
    }
    counts
}

#[tokio::test]
async fn guard_bind_bump_commit_and_one_command_identity() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let port = PgFinancePort::default();
        let calls = port.calls.clone();
        let input = Input::new("finance_journal", 1, NOW, KEY);
        let result = run(&pool, {
            let port = port.clone();
            let input = input.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &input.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await
        .unwrap();

        assert_eq!(result.set_id, "set-1");
        assert_eq!(result.link_ids, ["link-1"]);
        assert_eq!(result.version, 2);
        assert!(result.changed);
        assert!(!result.replay);
        assert_eq!(result.command_id, KEY);
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            [format!("assert:draft:1"), format!("bump:bound:{KEY}:1")]
        );

        let row =
            sqlx::query("SELECT version,updated_at FROM finance_journals WHERE id='journal-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(row.get::<i64, _>("version"), 2);
        assert_eq!(row.get::<i64, _>("updated_at"), NOW);
        let set = sqlx::query(
            "SELECT state,bound_at,bound_command_id FROM attachment_sets WHERE id='set-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(set.get::<String, _>("state"), "bound");
        assert_eq!(set.get::<i64, _>("bound_at"), NOW);
        assert_eq!(set.get::<String, _>("bound_command_id"), KEY);
        let link = sqlx::query(
            "SELECT state,binding_type,binding_id FROM attachment_links WHERE id='link-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(link.get::<String, _>("state"), "bound");
        assert_eq!(link.get::<String, _>("binding_type"), "record_document");
        assert_eq!(link.get::<String, _>("binding_id"), "journal-1");

        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
                .bind(KEY)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(receipts, 1);
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_events WHERE set_id='set-1' AND action='set.bound'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(events, 1);
        let audit: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE command_id=$1")
                .bind(KEY)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(audit, 1);
        let outbox: i64 =
            sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE command_id=$1")
                .bind(KEY)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(outbox, 1);
    })
    .await;
}

#[tokio::test]
async fn replay_reuses_the_one_key_and_skips_guard_and_bind() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let port = PgFinancePort::default();
        let calls = port.calls.clone();
        let first = Input::new("finance_journal", 1, NOW, KEY);
        run(&pool, {
            let port = port.clone();
            let first = first.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &first.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await
        .unwrap();
        calls.lock().unwrap().clear();

        let replay = Input::new("finance_journal", 1, NOW + 1, KEY);
        let result = run(&pool, {
            let port = port.clone();
            let replay = replay.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &replay.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await
        .unwrap();
        assert!(result.replay);
        assert_eq!(result.version, 2);
        assert_eq!(result.command_id, KEY);
        assert_eq!(
            calls.lock().unwrap().as_slice(),
            [format!("bump:bound:{KEY}:1")]
        );

        let version: i64 =
            sqlx::query_scalar("SELECT version FROM finance_journals WHERE id='journal-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 2);
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
                .bind(KEY)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(receipts, 1);
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_events WHERE set_id='set-1' AND action='set.bound'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(events, 1);
    })
    .await;
}

#[tokio::test]
async fn stale_guard_and_unsupported_target_write_nothing() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let port = PgFinancePort::default();
        let calls = port.calls.clone();
        let stale = Input::with_link("finance_journal", "link-stale", 99, NOW, KEY);
        let result = run(&pool, {
            let port = port.clone();
            let stale = stale.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &stale.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await;
        assert_eq!(denied(&result), "ATTACHMENT_TARGET_CHANGED");

        let unsupported = Input::new("finance_unknown", 1, NOW, "finance-attachment-0002");
        let result = run(&pool, {
            let port = port.clone();
            let unsupported = unsupported.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &unsupported.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await;
        assert_eq!(denied(&result), "ATTACHMENT_TARGET_UNSUPPORTED");
        assert_eq!(
            calls
                .lock()
                .unwrap()
                .iter()
                .filter(|call| call.starts_with("bump"))
                .count(),
            0
        );

        let version: i64 =
            sqlx::query_scalar("SELECT version FROM finance_journals WHERE id='journal-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 1);
        let bound: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_sets WHERE state='bound' AND company_id='company'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(bound, 0);
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(receipts, 0);
    })
    .await;
}

#[tokio::test]
async fn cross_company_link_and_stale_scan_proof_write_nothing() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let port = PgFinancePort::default();
        let calls = port.calls.clone();
        let before = write_counts(&pool).await;

        let foreign = Input::with_link(
            "finance_journal",
            "link-foreign",
            1,
            NOW,
            "finance-attachment-0003",
        );
        let result = run(&pool, {
            let port = port.clone();
            let foreign = foreign.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &foreign.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await;
        assert_eq!(denied(&result), "ATTACHMENT_SET_NOT_FOUND");
        assert_eq!(write_counts(&pool).await, before);

        let stale_proof = Input::with_link(
            "finance_journal",
            "link-stale-proof",
            1,
            NOW,
            "finance-attachment-0004",
        );
        let result = run(&pool, {
            let port = port.clone();
            let stale_proof = stale_proof.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &stale_proof.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await;
        assert_eq!(denied(&result), "ATTACHMENT_SCAN_PENDING");
        assert_eq!(write_counts(&pool).await, before);
        assert!(calls.lock().unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn caller_rollback_stages_no_files_or_finance_effect() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let port = PgFinancePort::default();
        let input = Input::new("finance_journal", 1, NOW, KEY);
        let outcome: Result<(), Error> = run(&pool, {
            let port = port.clone();
            let input = input.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &input.view())
                        .await
                        .map_err(PgTransactionError::Business)?;
                    Err(BusinessError::new(
                        FailureKind::Conflict,
                        "FORCED_ROLLBACK",
                        "Caller aborts this unit.",
                    )
                    .into())
                })
            }
        })
        .await;
        assert_eq!(denied(&outcome), "FORCED_ROLLBACK");

        let version: i64 =
            sqlx::query_scalar("SELECT version FROM finance_journals WHERE id='journal-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 1);
        let state: String =
            sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id='set-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(state, "draft");
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(receipts, 0);
        let events: i64 =
            sqlx::query_scalar("SELECT count(*) FROM attachment_events WHERE set_id='set-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(events, 0);
    })
    .await;
}

#[tokio::test]
async fn contended_set_row_lock_surfaces_bounded_unavailable() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        // Holder transaction locks the exact set row, mirroring a
        // caller/harness transaction that seeded the set and has
        // not committed. The bind unit must fail bounded (session
        // lock_timeout shortened here to keep the proof fast),
        // never block indefinitely behind the blanket table lock
        // this path used to take first.
        let mut holder = pool.raw().acquire().await.unwrap();
        let mut holder_tx = holder.begin().await.unwrap();
        sqlx::query("SELECT id FROM attachment_sets WHERE id='set-1' FOR UPDATE")
            .execute(&mut *holder_tx)
            .await
            .unwrap();

        let port = PgFinancePort::default();
        let input = Input::new("finance_journal", 1, NOW, KEY);
        let started = std::time::Instant::now();
        let outcome: Result<_, Error> = PgUnitOfWork::new(pool.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), {
                let port = port.clone();
                let input = input.clone();
                move |c| {
                    Box::pin(async move {
                        sqlx::query("SET LOCAL lock_timeout = '250ms'")
                            .execute(&mut *c)
                            .await?;
                        execute_on_unit(c, &port, &input.view())
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                }
            })
            .await;
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "contended bind must surface within the lock bound, took {:?}",
            started.elapsed()
        );
        assert_eq!(denied(&outcome), "FINANCE_ATTACHMENT_BINDING_UNAVAILABLE");
        holder_tx.rollback().await.unwrap();
        drop(holder);

        // Uncontended bind on the same seed still succeeds after
        // the holder releases (regression guard for the lock change).
        let result = run(&pool, {
            let port = PgFinancePort::default();
            let input = Input::new("finance_journal", 1, NOW, KEY);
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &input.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await
        .unwrap();
        assert_eq!(result.version, 2);
        assert!(result.changed);
    })
    .await;
}

#[tokio::test]
async fn unbounded_session_lock_timeout_is_bounded_by_the_owner_and_retryable() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        // Holder locks the exact set row and never releases within the
        // bound. The bind unit explicitly disables its session lock
        // timeout, so only the owner's own bound can stop the wait:
        // it must surface bounded (owner 10s) as the retryable typed
        // persistence error, never as an indefinite wait.
        let mut holder = pool.raw().acquire().await.unwrap();
        let mut holder_tx = holder.begin().await.unwrap();
        sqlx::query("SELECT id FROM attachment_sets WHERE id='set-1' FOR UPDATE")
            .execute(&mut *holder_tx)
            .await
            .unwrap();

        let port = PgFinancePort::default();
        let input = Input::new("finance_journal", 1, NOW, KEY);
        let started = std::time::Instant::now();
        let outcome: Result<_, Error> = PgUnitOfWork::new(pool.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), {
                let port = port.clone();
                let input = input.clone();
                move |c| {
                    Box::pin(async move {
                        sqlx::query("SET LOCAL lock_timeout = '0'")
                            .execute(&mut *c)
                            .await?;
                        bind_finance_attachment(c, &port, &input.view()).await
                    })
                }
            })
            .await;
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "owner-bounded bind must surface, took {:?}",
            started.elapsed()
        );
        assert!(
            matches!(&outcome, Err(PgTransactionError::Persistence(e))
                if e.code == "PRE_SNAPSHOT_LOCK_CONTENDED"
                    && e.sql_state() == Some("55P03")
                    && e.retryable()),
            "expected bounded retryable lock contention, got {outcome:?}"
        );
        holder_tx.rollback().await.unwrap();
        drop(holder);

        // Uncontended bind on the same seed still succeeds unchanged.
        let result = run(&pool, {
            let port = PgFinancePort::default();
            let input = Input::new("finance_journal", 1, NOW, KEY);
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &input.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await
        .unwrap();
        assert_eq!(result.version, 2);
        assert!(result.changed);
        assert!(!result.replay);
    })
    .await;
}

#[tokio::test]
async fn wrong_capability_denied_without_version_bind_or_receipt_effects() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let port = PgFinancePort::default();
        let calls = port.calls.clone();
        let before = write_counts(&pool).await;

        let mut denied_input = Input::new("finance_journal", 1, NOW, "finance-attachment-0005");
        denied_input.actor.permissions = vec!["finance.pay".to_owned()];
        let result = run(&pool, {
            let port = port.clone();
            let denied_input = denied_input.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &denied_input.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await;
        assert_eq!(denied(&result), "PERMISSION_REQUIRED");
        assert_eq!(write_counts(&pool).await, before);
        let version: i64 =
            sqlx::query_scalar("SELECT version FROM finance_journals WHERE id='journal-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 1);
        assert_eq!(
            calls
                .lock()
                .unwrap()
                .iter()
                .filter(|call| call.starts_with("bump"))
                .count(),
            0
        );

        let allowed = Input::new("finance_journal", 1, NOW, "finance-attachment-0006");
        let result = run(&pool, {
            let port = port.clone();
            let allowed = allowed.clone();
            move |c| {
                Box::pin(async move {
                    execute_on_unit(c, &port, &allowed.view())
                        .await
                        .map_err(PgTransactionError::Business)
                })
            }
        })
        .await
        .unwrap();
        assert_eq!(result.version, 2);
        assert!(result.changed);
        assert!(!result.replay);
    })
    .await;
}
