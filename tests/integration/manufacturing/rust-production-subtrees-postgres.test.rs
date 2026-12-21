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
use erpx_platform_shared_server::public::{BusinessError, Clock, TimestampMillis};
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

struct FakePurchases;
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
                        history: true,
                        new_work: true,
                        settle_existing: true,
                    },
                )
            })
            .collect();
        Box::pin(async move { Ok(values) })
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
            Arc::new(FakePurchases),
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
        assert_eq!(chart_replay["id"], chart_id);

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

        let confirm_body = json!({
            "expectedVersion": 0,
            "contextKey": existing_key,
            "reason": "Confirm the existing mapping",
        });
        let confirmed = backend
            .confirm_existing(request(&headers), confirm_body.clone(), "confirm667key01")
            .await
            .unwrap();
        assert_eq!(confirmed["id"], "company-667");
        assert_eq!(confirmed["status"], "confirmed-existing");
        assert_eq!(confirmed["version"], 1);
        let confirmed_replay = backend
            .confirm_existing(request(&headers), confirm_body, "confirm667key01")
            .await
            .unwrap();
        assert_eq!(confirmed_replay["id"], "company-667");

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

        let draft = backend
            .accounting_profile(
                request(&headers),
                None,
                &json!({
                    "chartId": chart_id,
                    "inventoryAccountId": inventory_id,
                    "wipAccountId": wip_id,
                    "laborAccountId": labor_id,
                    "overheadAccountId": overhead_id,
                    "scrapAccountId": scrap_id,
                }),
                "profile667key01",
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(draft["status"], "draft");
        assert_eq!(draft["version"], 1);

        let profiles = backend.profiles(request(&headers)).await.unwrap();
        assert_eq!(profiles["chartId"], chart_id);
        assert_eq!(profiles["currency"], "THB");
        assert_eq!(profiles["unavailableReason"], Value::Null);
        assert_eq!(profiles["profiles"].as_array().unwrap().len(), 1);
        assert_eq!(
            profiles["profiles"][0]["id"],
            draft["id"]
        );
    })
    .await;
}
