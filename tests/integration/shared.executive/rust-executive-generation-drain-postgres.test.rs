//! Owner-local native Executive generation drain on disposable PostgreSQL:
//! one bounded claim per drain, same-token resume, live-lease contention,
//! the native-only interruption sweep, prepare-failure pass-through, and
//! lease-guarded settlement (ready, failed, and lease-changed).
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::executive_generation::{
    ExecutiveGenerationDrainOutcome, ExecutiveGenerationDrainPort, ExecutiveGenerationLease,
    ExecutiveGenerationTerminal, PgExecutiveGeneration, QueuedExecutiveGeneration,
    drain_executive_generation,
};
use erpx_platform_runtime_server::public::native_command::FeaturePredicateConfig;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId};
use sqlx::{Connection, PgConnection};
use std::{
    future::Future,
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

const NOW: i64 = 1_800_000_000_000;
const NATIVE_ACTOR: &str = r#"{"version":1,"userId":"u1"}"#;
const LEGACY_ACTOR: &str = r#"{"userId":"u1"}"#;
const INTERRUPTED: &str =
    "Generation was interrupted. Your saved report is unchanged; retry to start a new attempt.";
const GENERIC: &str = "AI could not produce a valid English report. Your saved report is unchanged. Try a simpler request.";

fn policy() -> FeaturePredicateConfig {
    FeaturePredicateConfig {
        production: false,
        rollout_active_sql: String::new(),
        engineering_sql: None,
        engineering_modules: Vec::new(),
        release_modules: Vec::new(),
    }
}

#[derive(Clone)]
enum Behavior {
    Ready,
    FailTerminal,
    ErrBusiness,
    StealLeaseThenReady,
    ExpireLeaseThenReady,
}

#[derive(Clone)]
struct FakePort {
    behavior: Behavior,
    calls: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<(String, String, String)>>>,
}

impl FakePort {
    fn new(behavior: Behavior) -> Self {
        Self {
            behavior,
            calls: Arc::new(AtomicUsize::new(0)),
            seen: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl ExecutiveGenerationDrainPort for FakePort {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        lease: &'a ExecutiveGenerationLease,
        job: &'a QueuedExecutiveGeneration,
    ) -> Pin<Box<dyn Future<Output = Result<ExecutiveGenerationTerminal, BusinessError>> + Send + 'a>>
    {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().unwrap().push((
            lease.job_id.as_str().to_owned(),
            job.company_id.clone(),
            job.question.clone(),
        ));
        let behavior = self.behavior.clone();
        Box::pin(async move {
            match behavior {
                Behavior::Ready => Ok(ExecutiveGenerationTerminal::Ready {
                    proposal_json: r#"{"message":"ok"}"#.to_owned(),
                }),
                Behavior::FailTerminal => {
                    Ok(ExecutiveGenerationTerminal::Failed { message: GENERIC })
                }
                Behavior::ErrBusiness => Err(BusinessError::new(
                    FailureKind::Conflict,
                    "REPORT_CHANGED",
                    "The report changed. Retry with its current design.",
                )),
                Behavior::StealLeaseThenReady => {
                    sqlx::query(
                        "UPDATE executive_generation_jobs SET lease_token='stolen-token' WHERE id=$1",
                    )
                    .bind(lease.job_id.as_str())
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| {
                        BusinessError::new(
                            FailureKind::Unavailable,
                            "EXECUTIVE_GENERATION_PORT_SQL_FAILED",
                            "The generation port could not update the leased job.",
                        )
                    })?;
                    Ok(ExecutiveGenerationTerminal::Ready {
                        proposal_json: r#"{"message":"late"}"#.to_owned(),
                    })
                }
                Behavior::ExpireLeaseThenReady => {
                    sqlx::query("UPDATE executive_generation_jobs SET lease_until=$2 WHERE id=$1")
                        .bind(lease.job_id.as_str())
                        .bind(NOW - 1)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "EXECUTIVE_GENERATION_PORT_SQL_FAILED",
                                "The generation port could not update the leased job.",
                            )
                        })?;
                    Ok(ExecutiveGenerationTerminal::Ready {
                        proposal_json: r#"{"message":"late"}"#.to_owned(),
                    })
                }
            }
        })
    }
}

async fn seed_job(
    pool: &DatabasePool,
    id: &str,
    company: &str,
    actor_json: &str,
    state: &str,
    lease_token: Option<&str>,
    lease_until: Option<i64>,
    created_at: i64,
) {
    sqlx::query(
        "INSERT INTO executive_generation_jobs(id,report_id,company_id,user_id,assignment_id,scope_key,question,\
         input_json,actor_json,provider_json,state,proposal_json,error,lease_token,lease_until,attempts,created_at,updated_at) \
         VALUES($1,'report-1',$2,'u1','assignment-u1','[]','Summarize revenue','{}',$3,'{}',$4,NULL,NULL,$5,$6,0,$7,$7)",
    )
    .bind(id)
    .bind(company)
    .bind(actor_json)
    .bind(state)
    .bind(lease_token)
    .bind(lease_until)
    .bind(created_at)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn job_row(
    pool: &DatabasePool,
    id: &str,
) -> (String, Option<String>, Option<String>, Option<String>, i64) {
    sqlx::query_as(
        "SELECT state,proposal_json,error,lease_token,attempts FROM executive_generation_jobs WHERE id=$1",
    )
    .bind(id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn run_drain(
    pool: &DatabasePool,
    token: &str,
    port: &FakePort,
) -> ExecutiveGenerationDrainOutcome {
    let policy = policy();
    let token = token.to_owned();
    match PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let policy = policy.clone();
            let token = token.clone();
            let port = port.clone();
            Box::pin(async move {
                drain_executive_generation(
                    connection,
                    &policy,
                    CompanyId::new("company")?,
                    RecordId::new(token.as_str())?,
                    NOW,
                    &port,
                )
                .await
            })
        })
        .await
    {
        Ok(outcome) => outcome,
        Err(error) => panic!("expected a drain outcome, got {error:?}"),
    }
}

async fn claim_token(pool: &DatabasePool, token: &str) -> RecordId {
    let policy = policy();
    let token = token.to_owned();
    match PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let policy = policy.clone();
            let token = token.clone();
            Box::pin(async move {
                PgExecutiveGeneration::new(connection)
                    .claim_native(
                        &policy,
                        CompanyId::new("company")?,
                        RecordId::new(token.as_str())?,
                        NOW,
                    )
                    .await
                    .map(|lease| lease.unwrap().job_id)
            })
        })
        .await
    {
        Ok(job_id) => job_id,
        Err(error) => panic!("expected a direct claim, got {error:?}"),
    }
}

#[tokio::test]
async fn drain_claims_one_native_job_and_settles_under_the_lease() {
    fixture::with_database(2, |holding| async move {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite).await.unwrap();
        migrate_database(&holding, MigrationTrack::HoldingWrite, &files).await.unwrap();
        sqlx::query(
            "INSERT INTO executive_reports(id,company_id,owner_id,definition_json,filters_json,version,created_at,updated_at) \
             VALUES('report-1','company','u1','{}','{}',1,0,0)",
        )
        .execute(holding.raw())
        .await
        .unwrap();

        // Empty queue: sweep runs, no claim, no port call (retained `false`).
        let ready_port = FakePort::new(Behavior::Ready);
        assert_eq!(
            run_drain(&holding, "token-empty", &ready_port).await,
            ExecutiveGenerationDrainOutcome::Empty
        );
        assert_eq!(ready_port.calls(), 0);

        // Interruption sweep is native-lane and Company-bound: the expired
        // native job fails with the retained message; the equally expired
        // legacy job is untouched by this lane.
        seed_job(&holding, "job-expired", "company", NATIVE_ACTOR, "running", Some("old-token"), Some(NOW - 1), 1).await;
        seed_job(&holding, "job-expired-legacy", "company", LEGACY_ACTOR, "running", Some("old-token"), Some(NOW - 1), 2).await;
        assert_eq!(
            run_drain(&holding, "token-sweep", &ready_port).await,
            ExecutiveGenerationDrainOutcome::Empty
        );
        assert_eq!(ready_port.calls(), 0);
        assert_eq!(
            job_row(&holding, "job-expired").await,
            ("failed".into(), None, Some(INTERRUPTED.into()), Some("old-token".into()), 0)
        );
        assert_eq!(job_row(&holding, "job-expired-legacy").await.0, "running");

        // One bounded claim per drain, oldest queued native job first; the
        // older legacy and foreign-company rows are never claimed here.
        seed_job(&holding, "job-legacy-first", "company", LEGACY_ACTOR, "queued", None, None, 3).await;
        seed_job(&holding, "job-foreign", "elsewhere", NATIVE_ACTOR, "queued", None, None, 4).await;
        seed_job(&holding, "job-ready", "company", NATIVE_ACTOR, "queued", None, None, 5).await;
        seed_job(&holding, "job-next", "company", NATIVE_ACTOR, "queued", None, None, 6).await;
        assert_eq!(
            run_drain(&holding, "token-ready", &ready_port).await,
            ExecutiveGenerationDrainOutcome::Ready {
                job_id: RecordId::new("job-ready").unwrap(),
            }
        );
        assert_eq!(ready_port.calls(), 1);
        assert_eq!(
            ready_port.seen.lock().unwrap().as_slice(),
            [("job-ready".into(), "company".into(), "Summarize revenue".into())]
        );
        assert_eq!(
            job_row(&holding, "job-ready").await,
            (
                "ready".into(),
                Some(r#"{"message":"ok"}"#.into()),
                None,
                Some("token-ready".into()),
                1,
            )
        );
        assert_eq!(job_row(&holding, "job-next").await.0, "queued");
        assert_eq!(job_row(&holding, "job-legacy-first").await.0, "queued");
        assert_eq!(job_row(&holding, "job-foreign").await.0, "queued");

        // Claim contention: a live lease under another token blocks this
        // drain without a port call; the owning token resumes the same job.
        seed_job(&holding, "job-contended", "company", NATIVE_ACTOR, "queued", None, None, 7).await;
        // The direct claim takes the oldest queued native row for this
        // Company: job-next (created 6), not job-contended. Same-token drain
        // resumes and settles it; a second direct claim then leases
        // job-contended for the contention checks below.
        assert_eq!(
            claim_token(&holding, "token-next").await.as_str(),
            "job-next"
        );
        assert_eq!(job_row(&holding, "job-next").await.0, "running");
        assert_eq!(
            run_drain(&holding, "token-next", &ready_port).await,
            ExecutiveGenerationDrainOutcome::Ready {
                job_id: RecordId::new("job-next").unwrap(),
            }
        );
        assert_eq!(
            claim_token(&holding, "token-owner").await.as_str(),
            "job-contended"
        );
        assert_eq!(job_row(&holding, "job-contended").await.0, "running");
        let calls_before = ready_port.calls();
        assert_eq!(
            run_drain(&holding, "token-stranger", &ready_port).await,
            ExecutiveGenerationDrainOutcome::Empty
        );
        assert_eq!(ready_port.calls(), calls_before);
        assert_eq!(
            job_row(&holding, "job-contended").await.3,
            Some("token-owner".into())
        );
        assert_eq!(
            run_drain(&holding, "token-owner", &ready_port).await,
            ExecutiveGenerationDrainOutcome::Ready {
                job_id: RecordId::new("job-contended").unwrap(),
            }
        );

        // Prepare business failures settle `failed` with the message verbatim.
        seed_job(&holding, "job-prepare-fails", "company", NATIVE_ACTOR, "queued", None, None, 8).await;
        let err_port = FakePort::new(Behavior::ErrBusiness);
        assert_eq!(
            run_drain(&holding, "token-err", &err_port).await,
            ExecutiveGenerationDrainOutcome::Failed {
                job_id: RecordId::new("job-prepare-fails").unwrap(),
                message: "The report changed. Retry with its current design.",
            }
        );
        assert_eq!(
            job_row(&holding, "job-prepare-fails").await,
            (
                "failed".into(),
                None,
                Some("The report changed. Retry with its current design.".into()),
                Some("token-err".into()),
                1,
            )
        );

        // A port terminal failure settles with its message unchanged.
        seed_job(&holding, "job-terminal-fails", "company", NATIVE_ACTOR, "queued", None, None, 9).await;
        let fail_port = FakePort::new(Behavior::FailTerminal);
        assert_eq!(
            run_drain(&holding, "token-fail", &fail_port).await,
            ExecutiveGenerationDrainOutcome::Failed {
                job_id: RecordId::new("job-terminal-fails").unwrap(),
                message: GENERIC,
            }
        );
        assert_eq!(job_row(&holding, "job-terminal-fails").await.2, Some(GENERIC.into()));

        // Lease changed or expired during prepare: settlement refuses and the
        // drain reports LeaseLost; the job is not settled ready.
        for (id, behavior, token, created) in [
            ("job-stolen", Behavior::StealLeaseThenReady, "token-stolen", 10),
            ("job-expired-late", Behavior::ExpireLeaseThenReady, "token-late", 11),
        ] {
            seed_job(&holding, id, "company", NATIVE_ACTOR, "queued", None, None, created).await;
            let port = FakePort::new(behavior);
            assert_eq!(
                run_drain(&holding, token, &port).await,
                ExecutiveGenerationDrainOutcome::LeaseLost {
                    job_id: RecordId::new(id).unwrap(),
                },
                "{id}"
            );
            let (state, proposal, _, lease_token, _) = job_row(&holding, id).await;
            assert_eq!(state, "running", "{id}");
            assert_eq!(proposal, None, "{id}");
            if id == "job-stolen" {
                assert_eq!(lease_token.as_deref(), Some("stolen-token"), "{id}");
            }
        }

        // The drain requires the caller's serializable transaction (the
        // settlement loader's guard), and refuses before the port runs.
        seed_job(&holding, "job-plain-tx", "company", NATIVE_ACTOR, "queued", None, None, 12).await;
        let plain_port = FakePort::new(Behavior::Ready);
        let mut connection = holding.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let error = drain_executive_generation(
            &mut tx,
            &policy(),
            CompanyId::new("company").unwrap(),
            RecordId::new("token-plain").unwrap(),
            NOW,
            &plain_port,
        )
        .await
        .unwrap_err();
        match error {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "EXECUTIVE_GENERATION_SERIALIZABLE_REQUIRED");
            }
            PgTransactionError::Business(error) => {
                panic!("expected the serializable guard, got business {error:?}")
            }
        }
        tx.rollback().await.unwrap();
        assert_eq!(plain_port.calls(), 0);
        assert_eq!(job_row(&holding, "job-plain-tx").await.0, "queued");
    })
    .await;
}
