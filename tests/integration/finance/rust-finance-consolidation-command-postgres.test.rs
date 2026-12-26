#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_finance_server::public::finance_consolidation_command::{
    ConsolidationCommandActor, ConsolidationCommandFacts, ConsolidationEliminationInput,
    ConsolidationEliminationResult, create_consolidation_elimination,
    lock_finance_consolidation_command_sources,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock as _, CommandKey};
use sqlx::Connection as _;

const RUN: &str = "consolidation-run-1";
const KEY: &str = "cons-elim-0001";
const OP: &str = "finance.consolidation.elimination.propose";

fn lease() {
    assert!(
        std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|url| !url.trim().is_empty()),
        "leased PostgreSQL required: ERPX_TEST_ADMIN_URL must be set"
    );
}

fn actor() -> ConsolidationCommandActor {
    ConsolidationCommandActor {
        user_id: "fixture-a".to_owned(),
        assignment_id: "finance-fixture-a".to_owned(),
        role: "custom_finance_review".to_owned(),
        authority: None,
        iam: None,
        holding_id: "h001".to_owned(),
        company_id: "company".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn facts() -> ConsolidationCommandFacts {
    ConsolidationCommandFacts {
        has_write_permission: true,
        has_approve_permission: true,
        holding_scoped: true,
        purchased: true,
        history_purchased: true,
        enforcement_disabled: false,
        history_enforced: false,
    }
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status)VALUES('company-2','company','company-2','Consolidation target','company-2','active');\
         INSERT INTO finance_group_entities(id,holding_id,company_id,reporting_name,functional_currency,status,created_at)VALUES('entity-company','h001','company','Source company','THB','active',1),('entity-company-2','h001','company-2','Target company','THB','active',1);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,close_version,closed_by,closed_at,created_at)VALUES('cons-period-1','company','Source January','2026-01-01','2026-01-31','closed',2,'fixture-a',0,0),('cons-period-2','company-2','Target January','2026-01-01','2026-01-31','closed',2,'fixture-a',0,0);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES('elim-chart','company','Group chart','THB','fixture-a',0,0);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,currency,status,category,control_kind,created_at,updated_at)VALUES('elim-debit','company','elim-chart','6100','Intercompany expense','THB','active','expense','none',0,0),('elim-credit','company','elim-chart','4100','Intercompany revenue','THB','active','revenue','none',0,0);\
         INSERT INTO finance_intercompany_transactions(id,holding_id,source_company_id,target_company_id,reference,currency,amount_minor,status,version,created_by,created_at)VALUES('ic-cons-1','h001','company','company-2','IC-CONS-1','THB',12550,'settled',3,'fixture-a',0);\
         INSERT INTO finance_consolidation_runs(id,holding_id,presentation_currency,as_of_date,status,source_snapshot_json,source_hash,version,created_by,created_at,updated_at)VALUES('consolidation-run-1','h001','THB','2026-01-31','draft','{\"asOfDate\":\"2026-01-31\",\"presentationCurrency\":\"THB\",\"translationRates\":{},\"companies\":[{\"companyId\":\"company\",\"reportingName\":\"Source company\",\"functionalCurrency\":\"THB\",\"periodId\":\"cons-period-1\",\"periodName\":\"Source January\",\"endDate\":\"2026-01-31\",\"closeVersion\":2,\"translationRateMicros\":1000000,\"accounts\":[]},{\"companyId\":\"company-2\",\"reportingName\":\"Target company\",\"functionalCurrency\":\"THB\",\"periodId\":\"cons-period-2\",\"periodName\":\"Target January\",\"endDate\":\"2026-01-31\",\"closeVersion\":2,\"translationRateMicros\":1000000,\"accounts\":[]}],\"intercompany\":[{\"id\":\"ic-cons-1\",\"source_company_id\":\"company\",\"target_company_id\":\"company-2\",\"reference\":\"IC-CONS-1\",\"currency\":\"THB\",\"amount_minor\":12550,\"status\":\"settled\",\"version\":3}]}',repeat('a',64),1,'fixture-a',0,0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn input(amount: &str) -> ConsolidationEliminationInput {
    ConsolidationEliminationInput {
        source_transaction_id: "ic-cons-1".to_owned(),
        debit_account_id: "elim-debit".to_owned(),
        credit_account_id: "elim-credit".to_owned(),
        amount: amount.to_owned(),
        description: "Eliminate intercompany balance".to_owned(),
    }
}

type CmdResult<T> = Result<T, PgTransactionError<BusinessError>>;

async fn elim(
    p: &review::Prepared,
    pack: &ConsolidationEliminationInput,
) -> CmdResult<ConsolidationEliminationResult> {
    let mut connection = p.pool.raw().acquire().await.unwrap();
    let mut tx = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_consolidation_command_sources(&mut *tx).await.unwrap();
    let result = create_consolidation_elimination(
        &mut *tx,
        &actor(),
        &facts(),
        &CommandKey::new(KEY).unwrap(),
        RUN,
        pack,
        p.system.scenario.clock.now().get(),
    )
    .await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

fn denied<T>(result: &CmdResult<T>, code: &str) {
    match result {
        Err(PgTransactionError::Business(error)) => assert_eq!(error.code, code),
        _ => panic!("expected {code}"),
    }
}

async fn count(p: &review::Prepared, sql: &'static str, key: &str) -> i64 {
    sqlx::query_scalar(sql)
        .bind(key)
        .fetch_one(p.pool.raw())
        .await
        .unwrap()
}

async fn once(p: &review::Prepared, id: &str) {
    assert_eq!(
        count(
            p,
            "SELECT count(*) FROM finance_consolidation_eliminations WHERE run_id=$1",
            RUN
        )
        .await,
        1
    );
    assert_eq!(
        count(
            p,
            "SELECT count(*) FROM finance_consolidation_elimination_events WHERE elimination_id=$1",
            id
        )
        .await,
        1
    );
    assert_eq!(
        count(p, "SELECT count(*) FROM command_receipts WHERE command_id=$1", KEY).await,
        1
    );
    assert_eq!(
        count(p, "SELECT count(*) FROM audit_events WHERE command_id=$1", KEY).await,
        1
    );
    let outbox: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type=$2",
    )
    .bind(KEY)
    .bind(OP)
    .fetch_one(p.pool.raw())
    .await
    .unwrap();
    assert_eq!(outbox, 1);
}

async fn check_receipt(p: &review::Prepared, record_id: &str) {
    let pool = p.pool.raw();
    let receipt: (String, String, String) = sqlx::query_as(
        "SELECT operation,actor_id,record_id FROM command_receipts WHERE command_id=$1",
    )
    .bind(KEY)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        receipt,
        (OP.to_owned(), "fixture-a".to_owned(), record_id.to_owned())
    );
    let audit: (String, String, String, String) = sqlx::query_as(
        "SELECT actor_id,assignment_id,action,record_id FROM audit_events WHERE command_id=$1",
    )
    .bind(KEY)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        audit,
        (
            "fixture-a".to_owned(),
            "finance-fixture-a".to_owned(),
            OP.to_owned(),
            record_id.to_owned()
        )
    );
    let outbox: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type=$2",
    )
    .bind(KEY)
    .bind(OP)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(outbox, 1);
}

#[tokio::test]
async fn consolidation_elimination_propose_replays_without_duplicates() {
    lease();
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        seed(&p.pool).await;

        let created = elim(&p, &input("125.50")).await.unwrap();
        assert_eq!(created.id, "elimination-cons-elim-0001");
        assert_eq!(created.run_id, RUN);
        assert_eq!(created.status, "proposed");
        assert_eq!(created.version, 1);
        assert_eq!(created.amount_minor, 12550);
        let row: (String, String, String, String, i64, String, i64, String, String) =
            sqlx::query_as(
                "SELECT run_id,description,debit_account_id,credit_account_id,amount_minor,status,version,source_transaction_id,created_by FROM finance_consolidation_eliminations WHERE id=$1",
            )
            .bind(&created.id)
            .fetch_one(p.pool.raw())
            .await
            .unwrap();
        assert_eq!(
            row,
            (
                RUN.to_owned(),
                "Eliminate intercompany balance".to_owned(),
                "elim-debit".to_owned(),
                "elim-credit".to_owned(),
                12550,
                "proposed".to_owned(),
                1,
                "ic-cons-1".to_owned(),
                "fixture-a".to_owned()
            )
        );
        let evidence: String = sqlx::query_scalar(
            "SELECT evidence_json FROM finance_consolidation_eliminations WHERE id=$1",
        )
        .bind(&created.id)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert!(evidence.contains("\"sourceStatus\":\"settled\""), "{evidence}");
        assert!(evidence.contains("\"sourceAmountMinor\":12550"), "{evidence}");
        assert!(evidence.contains("\"debitAccount\":\"6100\""), "{evidence}");
        assert!(evidence.contains("\"creditAccount\":\"4100\""), "{evidence}");
        let event: (String, Option<String>, String, String, i64, String) = sqlx::query_as(
            "SELECT action,from_status,to_status,actor_id,version,holding_id FROM finance_consolidation_elimination_events WHERE elimination_id=$1",
        )
        .bind(&created.id)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(
            event,
            (
                "proposed".to_owned(),
                None,
                "proposed".to_owned(),
                "fixture-a".to_owned(),
                1,
                "h001".to_owned()
            )
        );
        check_receipt(&p, &created.id).await;
        once(&p, &created.id).await;

        let replayed = elim(&p, &input("125.50")).await.unwrap();
        assert_eq!(replayed, created);
        once(&p, &created.id).await;

        let conflict = elim(&p, &input("126.50")).await;
        denied(&conflict, "IDEMPOTENCY_CONFLICT");
        once(&p, &created.id).await;
    })
    .await;
}
