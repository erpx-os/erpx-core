#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_manufacturing_server::public::posting_setup_family::{
    FamilyActor, FamilyCommandRepository, PgPostingFamilyCommand,
};
use erpx_manufacturing_server::public::production_subtrees::{
    PgPostingSubtreeBackend, PostingSubtreeBackend, PostingSubtreeHttpRequest, PurchaseFlags,
    SubtreeActor, SubtreePurchasePort, SubtreeSessionPort,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    TransactionOptions, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const HOST: &str = "h667.test";
const SLUG: &str = "h667";

struct TestClock;
impl Clock for TestClock {
    fn now(&self) -> TimestampMillis {
        NOW
    }
}

struct FakeSessions {
    actor: SubtreeActor,
}
impl SubtreeSessionPort for FakeSessions {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> Pin<Box<dyn Future<Output = Result<SubtreeActor, BusinessError>> + Send + 'a>> {
        let actor = self.actor.clone();
        Box::pin(async move { Ok(actor) })
    }
}

struct FakePurchases {
    history: bool,
    new_work: bool,
    settle_existing: bool,
}
impl SubtreePurchasePort for FakePurchases {
    fn accesses<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        capabilities: &'a [&'a str],
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, PurchaseFlags>, BusinessError> {
        let values = capabilities
            .iter()
            .map(|capability| {
                (
                    (*capability).to_owned(),
                    PurchaseFlags {
                        history: self.history,
                        new_work: self.new_work,
                        settle_existing: self.settle_existing,
                    },
                )
            })
            .collect();
        Box::pin(async move { Ok(values) })
    }
}

fn purchases(history: bool, new_work: bool, settle_existing: bool) -> FakePurchases {
    FakePurchases {
        history,
        new_work,
        settle_existing,
    }
}

struct FailingSessions;
impl SubtreeSessionPort for FailingSessions {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> Pin<Box<dyn Future<Output = Result<SubtreeActor, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "SESSION_UNRESOLVED",
                "No current session is available.",
            ))
        })
    }
}

fn actor() -> SubtreeActor {
    SubtreeActor {
        holding_id: "holding-667".to_owned(),
        company_id: "company-667".to_owned(),
        user_id: "owner-667".to_owned(),
        assignment_id: "assign-667".to_owned(),
        role: "holding_owner".to_owned(),
        branch_id: None,
        department_id: None,
        scope_kind: "holding".to_owned(),
        scope_node_id: "holding-667".to_owned(),
        session_id: "session-667".to_owned(),
        revision: 1,
        assignment_version: 1,
        authority: Some(json!({
            "sessionId": "session-667",
            "revision": 1,
            "assignmentVersion": 1,
        })),
        iam_json: json!({
            "queuedAssignmentVersion": null,
            "identityVersion": 1,
            "roleRevision": 1,
            "hrAppointmentVersion": null,
        })
        .to_string(),
        queued_assignment_version: None,
        identity_version: Some(1),
        role_revision: Some(1),
        hr_appointment_version: None,
        permissions: vec![
            "finance.read".to_owned(),
            "finance.write".to_owned(),
            "finance.approve".to_owned(),
        ],
        person_user_ids: vec!["owner-667".to_owned()],
    }
}

fn actor_with(permissions: &[&str], user_id: &str) -> SubtreeActor {
    let mut value = actor();
    value.permissions = permissions
        .iter()
        .map(|item| (*item).to_owned())
        .collect();
    value.user_id = user_id.to_owned();
    value.assignment_id = format!("assign-{user_id}");
    value.person_user_ids = vec![user_id.to_owned()];
    value
}

fn branch_actor() -> SubtreeActor {
    let mut value = actor();
    value.scope_kind = "branch".to_owned();
    value.scope_node_id = "branch-667".to_owned();
    value.branch_id = Some("branch-667".to_owned());
    value
}

fn alt_backend(
    pool: &DatabasePool,
    value: SubtreeActor,
    flags: FakePurchases,
) -> PgPostingSubtreeBackend {
    PgPostingSubtreeBackend::new(
        pool.clone(),
        Arc::new(TestClock),
        Arc::new(FakeSessions { actor: value }),
        Arc::new(flags),
    )
}

async fn count(pool: &DatabasePool, sql: &'static str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn snapshot_key(pool: &DatabasePool, family: FamilyActor) -> String {
    PgUnitOfWork::new(pool.clone())
        .run::<String, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let family = family.clone();
            Box::pin(async move {
                let mut command = PgPostingFamilyCommand::new(&mut *connection, family);
                let snapshot = command.snapshot().await?;
                Ok::<String, PgTransactionError<BusinessError>>(snapshot.state.context_key)
            })
        })
        .await
        .unwrap()
}

fn request(headers: &HeaderMap) -> PostingSubtreeHttpRequest<'_> {
    PostingSubtreeHttpRequest {
        host: HOST,
        holding_slug: SLUG,
        headers,
    }
}

async fn create_account(
    backend: &PgPostingSubtreeBackend,
    pool: &DatabasePool,
    family: &FamilyActor,
    headers: &HeaderMap,
    chart_id: &str,
    code: &str,
    name: &str,
    category: &str,
    control_kind: &str,
    key: &str,
) -> String {
    let context_key = snapshot_key(pool, family.clone()).await;
    let result = backend
        .create_account(
            request(headers),
            json!({
                "expectedVersion": 0,
                "contextKey": context_key,
                "input": {
                    "chartId": chart_id,
                    "code": code,
                    "name": name,
                    "category": category,
                    "currency": "THB",
                    "controlKind": control_kind,
                },
            }),
            key,
        )
        .await
        .unwrap();
    result["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn posting_subtree_reads_and_writes_on_migrated_postgres() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let subtree_actor = actor();
        let family = subtree_actor.family_actor(NOW);
        let backend = PgPostingSubtreeBackend::new(
            pool.clone(),
            Arc::new(TestClock),
            Arc::new(FakeSessions {
                actor: subtree_actor.clone(),
            }),
            Arc::new(purchases(true, true, true)),
        );
        let headers = HeaderMap::new();

        let profiles = backend.profiles(request(&headers)).await.unwrap();
        assert_eq!(profiles["available"], true);
        assert_eq!(profiles["chartId"], Value::Null);
        assert_eq!(profiles["unavailableReason"], "posting-mapping-required");
        assert_eq!(profiles["profiles"], json!([]));
        assert_eq!(profiles["contextKey"].as_str().unwrap().len(), 64);

        let existing = backend.existing(request(&headers)).await.unwrap();
        assert_eq!(existing["available"], true);
        assert_eq!(existing["schemaAvailable"], true);
        assert_eq!(existing["configured"], false);
        assert_eq!(existing["confirmed"], false);
        assert_eq!(existing["version"], 0);
        assert_eq!(existing["canConfirm"], false);
        assert_eq!(existing["unavailableReason"], "mapping-required");
        assert_eq!(existing["configuration"], Value::Null);
        assert_eq!(existing["contextKey"].as_str().unwrap().len(), 64);

        let read_only = alt_backend(
            &pool,
            actor_with(&["finance.read"], "owner-667"),
            purchases(true, true, true),
        );
        let write_only = alt_backend(
            &pool,
            actor_with(&["finance.write", "finance.approve"], "owner-667"),
            purchases(true, true, true),
        );
        let branch = alt_backend(&pool, branch_actor(), purchases(true, true, true));
        let no_history = alt_backend(&pool, actor(), purchases(false, true, true));
        let no_new_work = alt_backend(&pool, actor(), purchases(true, false, true));

        let denied_profiles = write_only.profiles(request(&headers)).await.unwrap();
        assert_eq!(denied_profiles["available"], false);
        assert_eq!(
            denied_profiles["unavailableReason"],
            "authority-required"
        );
        assert_eq!(denied_profiles["contextKey"], Value::Null);
        assert_eq!(denied_profiles["profiles"], json!([]));

        let branch_profiles = branch.profiles(request(&headers)).await.unwrap();
        assert_eq!(branch_profiles["available"], false);
        assert_eq!(
            branch_profiles["unavailableReason"],
            "authority-required"
        );

        let history_profiles = no_history.profiles(request(&headers)).await.unwrap();
        assert_eq!(history_profiles["available"], false);
        assert_eq!(history_profiles["unavailableReason"], "purchase-required");

        let denied_existing = read_only.existing(request(&headers)).await.unwrap();
        assert_eq!(denied_existing["available"], false);
        assert_eq!(
            denied_existing["unavailableReason"],
            "authority-required"
        );
        assert_eq!(denied_existing["contextKey"], Value::Null);
        assert_eq!(denied_existing["configured"], Value::Null);

        let branch_existing = branch.existing(request(&headers)).await.unwrap();
        assert_eq!(branch_existing["available"], false);
        assert_eq!(
            branch_existing["unavailableReason"],
            "authority-required"
        );

        let history_existing = no_history.existing(request(&headers)).await.unwrap();
        assert_eq!(history_existing["available"], false);
        assert_eq!(history_existing["unavailableReason"], "purchase-required");
        assert_eq!(history_existing["contextKey"], Value::Null);

        let failing = PgPostingSubtreeBackend::new(
            pool.clone(),
            Arc::new(TestClock),
            Arc::new(FailingSessions),
            Arc::new(purchases(true, true, true)),
        );
        let session_view = failing.profiles(request(&headers)).await.unwrap_err();
        assert_eq!(session_view.code, "SESSION_UNRESOLVED");
        let session_write = failing
            .create_chart(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {"name": "Main THB", "baseCurrency": "THB"},
                }),
                "chart667session1",
            )
            .await
            .unwrap_err();
        assert_eq!(session_write.code, "SESSION_UNRESOLVED");

        let stale_chart = backend
            .create_chart(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {"name": "Main THB", "baseCurrency": "THB"},
                }),
                "chart667stale1",
            )
            .await
            .unwrap_err();
        assert_eq!(
            stale_chart.code,
            "MANUFACTURING_POSTING_CONTEXT_CHANGED"
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_charts WHERE company_id='company-667'"
            )
            .await,
            0
        );

        let fresh_key = snapshot_key(&pool, family.clone()).await;
        let package_chart = no_new_work
            .create_chart(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": fresh_key,
                    "input": {"name": "Main THB", "baseCurrency": "THB"},
                }),
                "chart667package1",
            )
            .await
            .unwrap_err();
        assert_eq!(package_chart.code, "PACKAGE_REQUIRED");

        let denied_chart = read_only
            .create_chart(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {"name": "Main THB", "baseCurrency": "THB"},
                }),
                "chart667denied1",
            )
            .await
            .unwrap_err();
        assert_eq!(denied_chart.code, "PERMISSION_REQUIRED");
        let unwritten_chart = write_only
            .create_chart(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {"name": "Main THB", "baseCurrency": "THB"},
                }),
                "chart667denied2",
            )
            .await
            .unwrap_err();
        assert_eq!(unwritten_chart.code, "PERMISSION_REQUIRED");
        let branch_chart = branch
            .create_chart(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {"name": "Main THB", "baseCurrency": "THB"},
                }),
                "chart667denied3",
            )
            .await
            .unwrap_err();
        assert_eq!(branch_chart.code, "COMPANY_FINANCE_REQUIRED");
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_charts WHERE company_id='company-667'"
            )
            .await,
            0
        );

        let chart_key = snapshot_key(&pool, family.clone()).await;
        let chart_body = json!({
            "expectedVersion": 0,
            "contextKey": chart_key,
            "input": {"name": "Main THB", "baseCurrency": "THB"},
        });
        let chart = backend
            .create_chart(request(&headers), chart_body.clone(), "chart667key01")
            .await
            .unwrap();
        let chart_id = chart["id"].as_str().unwrap().to_owned();
        assert!(chart_id.starts_with("chart-"));
        let chart_replay = backend
            .create_chart(request(&headers), chart_body, "chart667key01")
            .await
            .unwrap();
        assert_eq!(chart_replay, chart);
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_charts WHERE company_id='company-667'"
            )
            .await,
            1
        );
        let chart_conflict = backend
            .create_chart(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {"name": "Other THB", "baseCurrency": "THB"},
                }),
                "chart667key01",
            )
            .await
            .unwrap_err();
        assert_eq!(chart_conflict.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_charts WHERE company_id='company-667'"
            )
            .await,
            1
        );

        let inventory_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "1110", "Inventory", "asset", "none", "acct667inv01",
        )
        .await;
        let wip_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "1120", "Work in progress", "asset", "none", "acct667wip01",
        )
        .await;
        let labor_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "2110", "Labor clearing", "liability", "none", "acct667lab01",
        )
        .await;
        let overhead_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "2120", "Overhead clearing", "liability", "none", "acct667ovh01",
        )
        .await;
        let scrap_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "5110", "Scrap expense", "expense", "none", "acct667scr01",
        )
        .await;
        let receivable_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "1130", "Receivable", "asset", "receivable", "acct667rec01",
        )
        .await;
        let payable_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "2130", "Payable", "liability", "payable", "acct667pay01",
        )
        .await;
        let revenue_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "4110", "Revenue", "revenue", "none", "acct667rev01",
        )
        .await;
        let clearing_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "2140", "Clearing", "liability", "none", "acct667clr01",
        )
        .await;
        let cogs_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "5120", "Cost of goods", "expense", "none", "acct667cog01",
        )
        .await;
        let input_tax_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "2150", "Input tax", "asset", "none", "acct667ita01",
        )
        .await;
        let output_tax_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "2160", "Output tax", "liability", "none", "acct667ota01",
        )
        .await;
        let cash_id = create_account(
            &backend, &pool, &family, &headers, &chart_id,
            "1140", "Cash", "asset", "bank", "acct667cas01",
        )
        .await;

        let inventory_context = snapshot_key(&pool, family.clone()).await;
        let inventory_body = json!({
            "expectedVersion": 0,
            "contextKey": inventory_context,
            "input": {
                "chartId": chart_id,
                "code": "1110",
                "name": "Inventory",
                "category": "asset",
                "currency": "THB",
                "controlKind": "none",
            },
        });
        let inventory_replay = backend
            .create_account(request(&headers), inventory_body.clone(), "acct667inv01")
            .await
            .unwrap();
        assert_eq!(inventory_replay, json!({"id": inventory_id}));
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_accounts WHERE company_id='company-667'"
            )
            .await,
            13
        );
        let mut inventory_conflict_body = inventory_body;
        inventory_conflict_body["input"]["name"] = json!("Inventory moved");
        let inventory_conflict = backend
            .create_account(request(&headers), inventory_conflict_body, "acct667inv01")
            .await
            .unwrap_err();
        assert_eq!(inventory_conflict.code, "IDEMPOTENCY_CONFLICT");
        let stale_account = backend
            .create_account(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {
                        "chartId": chart_id,
                        "code": "1150",
                        "name": "Stale account",
                        "category": "asset",
                        "currency": "THB",
                        "controlKind": "none",
                    },
                }),
                "acct667stale1",
            )
            .await
            .unwrap_err();
        assert_eq!(
            stale_account.code,
            "MANUFACTURING_POSTING_CONTEXT_CHANGED"
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_accounts WHERE company_id='company-667'"
            )
            .await,
            13
        );

        sqlx::query(
            "INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES ($1,$2,'THB',$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        )
        .bind("company-667")
        .bind(&chart_id)
        .bind(&receivable_id)
        .bind(&payable_id)
        .bind(&revenue_id)
        .bind(&inventory_id)
        .bind(&clearing_id)
        .bind(&cogs_id)
        .bind(&input_tax_id)
        .bind(&output_tax_id)
        .bind(&cash_id)
        .execute(pool.raw())
        .await
        .unwrap();

        let existing = backend.existing(request(&headers)).await.unwrap();
        assert_eq!(existing["configured"], true);
        assert_eq!(existing["confirmed"], false);
        assert_eq!(existing["canConfirm"], true);
        assert_eq!(existing["unavailableReason"], Value::Null);
        assert_eq!(existing["configuration"]["chartId"], chart_id);
        assert_eq!(
            existing["previewAccounts"].as_array().unwrap().len(),
            9
        );
        let existing_key = existing["contextKey"].as_str().unwrap().to_owned();

        let stale_confirm = backend
            .confirm_existing(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "reason": "Confirm with a stale preview",
                }),
                "confirm667stale1",
            )
            .await
            .unwrap_err();
        assert_eq!(
            stale_confirm.code,
            "MANUFACTURING_POSTING_CONTEXT_CHANGED"
        );

        let confirm_body = json!({
            "expectedVersion": 0,
            "contextKey": existing_key,
            "reason": "Confirm the existing mapping",
        });
        let package_confirm = no_new_work
            .confirm_existing(request(&headers), confirm_body.clone(), "confirm667pack01")
            .await
            .unwrap_err();
        assert_eq!(package_confirm.code, "PACKAGE_REQUIRED");
        let denied_confirm = read_only
            .confirm_existing(request(&headers), confirm_body.clone(), "confirm667denied1")
            .await
            .unwrap_err();
        assert_eq!(denied_confirm.code, "PERMISSION_REQUIRED");
        let confirmed = backend
            .confirm_existing(request(&headers), confirm_body.clone(), "confirm667key01")
            .await
            .unwrap();
        assert_eq!(confirmed["id"], "company-667");
        assert_eq!(confirmed["status"], "confirmed-existing");
        assert_eq!(confirmed["version"], 1);
        let confirmed_replay = backend
            .confirm_existing(request(&headers), confirm_body.clone(), "confirm667key01")
            .await
            .unwrap();
        assert_eq!(confirmed_replay, confirmed);
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM commerce_mfg_existing_posting_confirmations WHERE company_id='company-667'"
            )
            .await,
            1
        );
        let confirm_conflict = backend
            .confirm_existing(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "reason": "A different confirmation reason",
                }),
                "confirm667key01",
            )
            .await
            .unwrap_err();
        assert_eq!(
            confirm_conflict.code,
            "MANUFACTURING_POSTING_SOURCE_CHANGED"
        );
        let package_replay = no_history
            .confirm_existing(request(&headers), confirm_body.clone(), "confirm667key01")
            .await
            .unwrap_err();
        assert_eq!(package_replay.code, "PACKAGE_REQUIRED");
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM commerce_mfg_existing_posting_confirmations WHERE company_id='company-667'"
            )
            .await,
            1
        );

        let existing = backend.existing(request(&headers)).await.unwrap();
        assert_eq!(existing["confirmed"], true);
        assert_eq!(existing["version"], 1);
        assert_eq!(existing["canConfirm"], false);

        let stale = backend
            .confirm_existing(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "reason": "Confirm again",
                }),
                "confirm667key02",
            )
            .await
            .unwrap_err();
        assert_eq!(stale.code, "MANUFACTURING_EXISTING_POSTING_ALREADY_CONFIRMED");

        let period_context = snapshot_key(&pool, family.clone()).await;
        let period_body = json!({
            "expectedVersion": 0,
            "contextKey": period_context,
            "input": {"name": "2026", "startDate": "2026-01-01", "endDate": "2026-12-31"},
        });
        let denied_period_backend = alt_backend(
            &pool,
            actor_with(&["finance.read"], "owner-667"),
            purchases(true, true, true),
        );
        let denied_period = denied_period_backend
            .create_period(request(&headers), period_body.clone(), "period667denied1")
            .await
            .unwrap_err();
        assert_eq!(denied_period.code, "PERMISSION_REQUIRED");
        let period = backend
            .create_period(request(&headers), period_body.clone(), "period667key01")
            .await
            .unwrap();
        assert!(period["id"].as_str().is_some_and(|value| !value.is_empty()));
        let period_replay = backend
            .create_period(request(&headers), period_body.clone(), "period667key01")
            .await
            .unwrap();
        assert_eq!(period_replay, period);
        let period_conflict = backend
            .create_period(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {
                        "name": "2026",
                        "startDate": "2026-01-01",
                        "endDate": "2027-01-31",
                    },
                }),
                "period667key01",
            )
            .await
            .unwrap_err();
        assert_eq!(period_conflict.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_periods WHERE company_id='company-667'"
            )
            .await,
            1
        );

        let rate_denied_backend = alt_backend(
            &pool,
            actor_with(&["finance.read", "finance.write"], "owner-667"),
            purchases(true, true, true),
        );
        let denied_rate = rate_denied_backend
            .confirm_rate(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {
                        "currency": "EUR",
                        "effectiveDate": "2026-01-01",
                        "currencyPerUsd": "1.08",
                        "note": "Opening rate",
                    },
                }),
                "rate667denied1",
            )
            .await
            .unwrap_err();
        assert_eq!(denied_rate.code, "PERMISSION_REQUIRED");

        let rate_context = snapshot_key(&pool, family.clone()).await;
        let rate_body = json!({
            "expectedVersion": 0,
            "contextKey": rate_context,
            "input": {
                "currency": "EUR",
                "effectiveDate": "2026-01-01",
                "currencyPerUsd": "1.08",
                "note": "Opening rate",
            },
        });
        let rate = backend
            .confirm_rate(request(&headers), rate_body.clone(), "rate667key01")
            .await
            .unwrap();
        assert!(rate["id"].as_str().is_some_and(|value| !value.is_empty()));
        let rate_replay = backend
            .confirm_rate(request(&headers), rate_body.clone(), "rate667key01")
            .await
            .unwrap();
        assert_eq!(rate_replay, rate);
        let rate_conflict = backend
            .confirm_rate(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": "0".repeat(64),
                    "input": {
                        "currency": "EUR",
                        "effectiveDate": "2026-01-01",
                        "currencyPerUsd": "1.09",
                        "note": "Opening rate",
                    },
                }),
                "rate667key01",
            )
            .await
            .unwrap_err();
        assert_eq!(rate_conflict.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM company_fx_rates WHERE company_id='company-667'"
            )
            .await,
            1
        );

        let profile_body = json!({
            "chartId": chart_id,
            "inventoryAccountId": inventory_id,
            "wipAccountId": wip_id,
            "laborAccountId": labor_id,
            "overheadAccountId": overhead_id,
            "scrapAccountId": scrap_id,
        });
        let draft = backend
            .accounting_profile(request(&headers), None, &profile_body, "profile667key01")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(draft["status"], "draft");
        assert_eq!(draft["version"], 1);
        let draft_id = draft["id"].as_str().unwrap().to_owned();
        let draft_replay = backend
            .accounting_profile(request(&headers), None, &profile_body, "profile667key01")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(draft_replay, draft);
        let profile_conflict_body = json!({
            "chartId": chart_id,
            "inventoryAccountId": inventory_id,
            "wipAccountId": wip_id,
            "laborAccountId": labor_id,
            "overheadAccountId": overhead_id,
            "scrapAccountId": overhead_id,
        });
        let profile_conflict = backend
            .accounting_profile(
                request(&headers),
                None,
                &profile_conflict_body,
                "profile667key01",
            )
            .await
            .unwrap_err();
        assert_eq!(profile_conflict.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM manufacturing_accounting_profiles WHERE company_id='company-667'"
            )
            .await,
            1
        );
        let create_denied = alt_backend(
            &pool,
            actor_with(&["finance.read", "finance.approve"], "owner-667"),
            purchases(true, true, true),
        );
        let denied_create = create_denied
            .accounting_profile(request(&headers), None, &profile_body, "profile667denied1")
            .await
            .unwrap_err();
        assert_eq!(
            denied_create.code,
            "MANUFACTURING_ACCOUNTING_PERMISSION_REQUIRED"
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM manufacturing_accounting_profiles WHERE company_id='company-667'"
            )
            .await,
            1
        );

        let profiles = backend.profiles(request(&headers)).await.unwrap();
        assert_eq!(profiles["chartId"], chart_id);
        assert_eq!(profiles["currency"], "THB");
        assert_eq!(profiles["unavailableReason"], Value::Null);
        assert_eq!(profiles["profiles"].as_array().unwrap().len(), 1);
        assert_eq!(
            profiles["profiles"][0]["id"],
            draft["id"]
        );

        let review_body = json!({
            "expectedVersion": 1,
            "action": "approve",
            "reason": "Independent review of the draft profile",
        });
        let reviewer = alt_backend(
            &pool,
            actor_with(
                &["finance.read", "finance.write", "finance.approve"],
                "reviewer-667",
            ),
            purchases(true, true, true),
        );
        let review_denied = alt_backend(
            &pool,
            actor_with(&["finance.read", "finance.write"], "reviewer-667"),
            purchases(true, true, true),
        );
        let denied_review = review_denied
            .accounting_profile(
                request(&headers),
                Some(draft_id.as_str()),
                &review_body,
                "review667key01",
            )
            .await
            .unwrap_err();
        assert_eq!(
            denied_review.code,
            "MANUFACTURING_ACCOUNTING_PERMISSION_REQUIRED"
        );
        let self_review = backend
            .accounting_profile(
                request(&headers),
                Some(draft_id.as_str()),
                &review_body,
                "review667self01",
            )
            .await
            .unwrap_err();
        assert_eq!(self_review.code, "CONFLICT");
        let stale_review_body = json!({
            "expectedVersion": 99,
            "action": "approve",
            "reason": "Independent review of the draft profile",
        });
        let stale_review = reviewer
            .accounting_profile(
                request(&headers),
                Some(draft_id.as_str()),
                &stale_review_body,
                "review667stale1",
            )
            .await
            .unwrap_err();
        assert_eq!(stale_review.code, "CONFLICT");
        let reviewed = reviewer
            .accounting_profile(
                request(&headers),
                Some(draft_id.as_str()),
                &review_body,
                "review667key01",
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            reviewed,
            json!({"id": draft_id, "status": "approved", "version": 2})
        );
        let review_replay = reviewer
            .accounting_profile(
                request(&headers),
                Some(draft_id.as_str()),
                &review_body,
                "review667key01",
            )
            .await
            .unwrap_err();
        assert_eq!(review_replay.code, "CONFLICT");

        let approved_profiles = backend.profiles(request(&headers)).await.unwrap();
        assert_eq!(
            approved_profiles["profiles"].as_array().unwrap().len(),
            1
        );
        assert_eq!(approved_profiles["profiles"][0]["status"], "approved");
        assert_eq!(approved_profiles["profiles"][0]["version"], 2);

        let mut foreign_actor = actor_with(
            &["finance.read", "finance.write", "finance.approve"],
            "foreign-667",
        );
        foreign_actor.company_id = "company-foreign-667".to_owned();
        let foreign_family = foreign_actor.family_actor(NOW);
        let foreign = alt_backend(&pool, foreign_actor, purchases(true, true, true));

        let foreign_profiles = foreign.profiles(request(&headers)).await.unwrap();
        assert_eq!(foreign_profiles["companyId"], "company-foreign-667");
        assert_eq!(foreign_profiles["available"], true);
        assert_eq!(foreign_profiles["chartId"], Value::Null);
        assert_eq!(
            foreign_profiles["unavailableReason"],
            "posting-mapping-required"
        );
        assert_eq!(foreign_profiles["profiles"], json!([]));
        assert_eq!(foreign_profiles["charts"], json!([]));
        assert_eq!(foreign_profiles["accounts"], json!([]));

        let foreign_existing = foreign.existing(request(&headers)).await.unwrap();
        assert_eq!(foreign_existing["companyId"], "company-foreign-667");
        assert_eq!(foreign_existing["configured"], false);
        assert_eq!(foreign_existing["confirmed"], false);
        assert_eq!(foreign_existing["version"], 0);
        assert_eq!(foreign_existing["configuration"], Value::Null);
        assert_eq!(foreign_existing["unavailableReason"], "mapping-required");
        assert_eq!(foreign_existing["previewAccounts"], json!([]));

        let foreign_context = snapshot_key(&pool, foreign_family).await;
        let foreign_account = foreign
            .create_account(
                request(&headers),
                json!({
                    "expectedVersion": 0,
                    "contextKey": foreign_context,
                    "input": {
                        "chartId": chart_id,
                        "code": "1150",
                        "name": "Foreign account",
                        "category": "asset",
                        "currency": "THB",
                        "controlKind": "none",
                    },
                }),
                "acct667foreign1",
            )
            .await
            .unwrap_err();
        assert_eq!(foreign_account.code, "MANUFACTURING_CURRENCY_ADAPTER");

        let foreign_create = foreign
            .accounting_profile(request(&headers), None, &profile_body, "profile667foreign1")
            .await
            .unwrap_err();
        assert_eq!(foreign_create.code, "MANUFACTURING_CURRENCY_ADAPTER");

        let foreign_review = foreign
            .accounting_profile(
                request(&headers),
                Some(draft_id.as_str()),
                &review_body,
                "review667foreign1",
            )
            .await
            .unwrap_err();
        assert_eq!(foreign_review.code, "MANUFACTURING_ACCOUNTING_NOT_FOUND");

        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_accounts WHERE company_id='company-667'"
            )
            .await,
            13
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_accounts WHERE company_id='company-foreign-667'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM manufacturing_accounting_profiles WHERE company_id='company-667'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM manufacturing_accounting_profiles WHERE company_id='company-foreign-667'"
            )
            .await,
            0
        );
        let owner_profile_row = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM manufacturing_accounting_profiles WHERE id=$1 AND company_id='company-667' AND status='approved' AND version=2",
        )
        .bind(&draft_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(owner_profile_row, 1);
    })
    .await;
}
