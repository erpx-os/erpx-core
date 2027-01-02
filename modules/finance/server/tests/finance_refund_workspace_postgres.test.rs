#![allow(dead_code)]
#[path = "support.rs"]
mod fixture;

use erpx_collaboration_server::public::notification_statement::{
    NotificationStatement, finance_refund_notification_statement,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
use erpx_finance_server::public::finance_refund_command::{
    RefundApprovalInput, RefundApproveResult, RefundCommandActor, RefundCommandFacts,
    approve_refund_obligation, lock_finance_refund_command_sources,
};
use erpx_finance_server::public::finance_refund_workspace::{
    FinanceRefundReadFacts, RefundBankScopeFacts, RefundBankScopeInput,
    lock_finance_refund_workspace_sources, refund_bank_scope_facts,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::Connection;

type Error = PgTransactionError<BusinessError>;
type Pool = DatabasePool;

const CSV1: &str = "instruction_id,source_return,direction,date,currency,amount,company_bank_account,counterparty,counterparty_account\r\nins-1,R-1,outgoing,2026-11-05,THB,100.00,acc-cash,Beneficiary,123-456";
const CSV2: &str = "instruction_id,source_return,direction,date,currency,amount,company_bank_account,counterparty,counterparty_account\r\nins-2,R-1,outgoing,2026-11-05,THB,100.00,acc-other,Beneficiary,123-456";
const CSV3: &str = "instruction_id,source_return,direction,date,currency,amount,company_bank_account,counterparty,counterparty_account\r\nins-3,R-1,outgoing,2026-11-05,THB,100.00,acc-foreign,Beneficiary,123-456";

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn value_json(row: &Value, column: &str) -> String {
    row.get(column)
        .map_or_else(|| "null".to_owned(), Value::to_string)
}

fn num_json(row: &Value, column: &str) -> String {
    match row.get(column) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|v| v as i64))
            .map_or_else(|| "null".to_owned(), |v| v.to_string()),
        Some(Value::String(text)) => text
            .parse::<i64>()
            .map_or_else(|_| "null".to_owned(), |v| v.to_string()),
        _ => "null".to_owned(),
    }
}

fn joined_json(row: &Value, columns: &[&str]) -> String {
    let parts: Vec<String> = columns.iter().map(|c| value_json(row, c)).collect();
    format!("[{}]", parts.join(","))
}

fn statement_image(row: &Value) -> String {
    let texts = [
        "id",
        "company_id",
        "bank_account",
        "statement_number",
        "statement_date",
    ];
    let mut parts: Vec<String> = texts.iter().map(|c| value_json(row, c)).collect();
    for column in [
        "opening_minor",
        "closing_minor",
        "closing_fx_rate_micros",
        "base_closing_minor",
    ] {
        parts.push(num_json(row, column));
    }
    parts.push(value_json(row, "source_hash"));
    parts.push(value_json(row, "imported_by"));
    parts.push(num_json(row, "created_at"));
    format!("[{}]", parts.join(","))
}

fn row_image(row: &Value) -> String {
    let mut parts: Vec<String> = [
        "id",
        "statement_id",
        "company_id",
        "transaction_date",
        "external_id",
        "description",
    ]
    .iter()
    .map(|c| value_json(row, c))
    .collect();
    parts.push(num_json(row, "amount_minor"));
    parts.push(value_json(row, "currency"));
    format!("[{}]", parts.join(","))
}

fn source_fingerprint(instruction: &Value, owner: &Value, receipt: &Value) -> String {
    let instruction_part = joined_json(
        instruction,
        &[
            "id",
            "obligation_id",
            "company_id",
            "amount_minor",
            "planned_date",
            "bank_account",
            "cash_account_id",
            "fx_gain_account_id",
            "fx_loss_account_id",
            "prepared_by",
            "created_at",
            "export_hash",
            "export_command_id",
            "exported_at",
        ],
    );
    let owner_part = joined_json(
        owner,
        &[
            "id",
            "company_id",
            "branch_id",
            "department_id",
            "return_id",
            "billing_correction_id",
            "invoice_id",
            "source_credit_journal_id",
            "party_id",
            "currency",
            "chart_id",
            "balance_account_id",
            "amount_minor",
            "base_amount_minor",
            "created_by",
            "created_at",
            "approved_by",
            "approved_at",
            "beneficiary_name",
            "beneficiary_account",
            "approval_reason",
            "direction",
        ],
    );
    let receipt_columns = [
        "command_id",
        "operation",
        "actor_id",
        "request_hash",
        "record_id",
        "result_json",
        "authority_json",
        "created_at",
    ];
    let receipt_fields: Vec<String> = receipt_columns
        .iter()
        .map(|c| format!("\"{c}\":{}", value_json(receipt, c)))
        .collect();
    let receipt_part = format!("{{{}}}", receipt_fields.join(","));
    sha256_hex(&format!("[{instruction_part},{owner_part},{receipt_part}]"))
}

fn business(kind: FailureKind, code: &'static str) -> Error {
    PgTransactionError::Business(BusinessError::new(kind, code, "x"))
}

fn actor() -> RefundCommandActor {
    RefundCommandActor {
        user_id: "user-1".to_owned(),
        assignment_id: "assign-1".to_owned(),
        role: "finance_reader".to_owned(),
        authority: None,
        iam: None,
        holding_id: "acme".to_owned(),
        company_id: "co".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn facts() -> FinanceRefundReadFacts {
    FinanceRefundReadFacts {
        read: ReadFacts {
            has_permission: true,
            purchased: true,
            enforcement_disabled: false,
        },
        user_id: "user-1".to_owned(),
        branch_id: None,
        department_id: None,
        person_user_ids: Vec::new(),
        has_pay: true,
        has_approve: false,
    }
}

async fn seed(pool: &Pool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('co','company','co','Co',NULL,'co',NULL,'active',1), \
         ('br','branch','br','Br','co','co',NULL,'active',1); \
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
         ('cust-1','co','customer','C1','Customer','THB',0,0); \
         INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at) VALUES \
         ('ch-1','co','Chart','THB','active','maker',0,0), \
         ('ch-2','co','Chart2','THB','active','maker',0,0); \
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
         ('per-1','co','P1','2026-01-01','2026-12-31',0); \
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES \
         ('acc-debit','ch-1','co','110','Debit','asset','THB','none','active',0,0), \
         ('acc-credit','ch-1','co','210','Credit','liability','THB','none','active',0,0), \
         ('acc-cash','ch-1','co','100','Cash','asset','THB','none','active',0,0), \
         ('acc-other','ch-1','co','101','Other','asset','THB','none','active',0,0), \
         ('acc-foreign','ch-2','co','102','Foreign','asset','THB','none','active',0,0); \
         INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,created_by,created_at,updated_at) VALUES \
         ('inv-1','co','cust-1','receivable','INV-1','2026-11-01','2026-11-10','THB',100,0,100,100,'acc-debit','acc-credit','maker',1,1); \
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('wh-1','co','br','W1','Warehouse','active',1); \
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
         ('ord-r','co','br',NULL,'sales','S-9','cust-1','wh-1','THB','2026-11-01','2026-11-10',100,0,'maker',1,1), \
         ('ord-r2','co','br',NULL,'sales','S-10','cust-1','wh-1','THB','2026-11-01','2026-11-10',100,0,'maker',1,1); \
         INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at) VALUES \
         ('ful-1','ord-r','F-1','2026-11-02','maker',1), \
         ('ful-2','ord-r2','F-2','2026-11-02','maker',1); \
         INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,subtotal_minor,tax_minor,total_minor,requested_by,created_at,updated_at) VALUES \
         ('ret-1','co','br','ord-r','ful-1','inv-1','customer_return','R-1','2026-11-03','Defect',100,0,100,'maker',1,1), \
         ('ret-2','co','br','ord-r2','ful-2','inv-1','customer_return','R-2','2026-11-03','Defect',100,0,100,'maker',1,1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_refunds(pool: &Pool) {
    sqlx::raw_sql(
        "INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,created_at,updated_at) VALUES \
         ('ref-1','co','br',NULL,'ret-1','inv-1','cust-1','outgoing','THB','ch-1','acc-cash',10000,10000,'approved','Beneficiary','123-456','ok','maker','checker',2,1,1), \
         ('ref-2','co','br',NULL,'ret-2','inv-1','cust-1','outgoing','THB','ch-1','acc-cash',5000,5000,'approved','Beneficiary','123-456','ok','maker','checker',2,1,1); \
         INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at) VALUES \
         ('statement-bankcmd-1','co','acc-cash','S1','2026-11-06',0,10000,'imported','hash-1',1,'importer-1',2), \
         ('statement-plain-1','co','acc-cash','S2','2026-11-07',0,10000,'imported','hash-2',1,'importer-1',3); \
         INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,version) VALUES \
         ('bankrow-bankcmd-1-0','statement-bankcmd-1','co','2026-11-06','EXT-1','Refund ins-1',-10000,'THB','unmatched',1), \
         ('tx-plain-1','statement-plain-1','co','2026-11-07','EXT-2','Plain',-10000,'THB','unmatched',1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    for (id, bank, cash, command, csv) in [
        ("ins-1", "acc-cash", "acc-cash", "exp-cmd-1", CSV1),
        ("ins-2", "acc-other", "acc-cash", "exp-cmd-2", CSV2),
        ("ins-3", "acc-foreign", "acc-foreign", "exp-cmd-3", CSV3),
    ] {
        let hash = sha256_hex(csv);
        sqlx::query(
            "INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,status,export_hash,export_command_id,exported_at,prepared_by,created_at,updated_at) VALUES ($1,'ref-1','co',10000,'2026-11-05',$2,$3,'exported',$4,$5,2,'maker',1,1)",
        )
        .bind(id)
        .bind(bank)
        .bind(cash)
        .bind(&hash)
        .bind(command)
        .execute(pool.raw())
        .await
        .unwrap();
        let result = serde_json::json!({
            "id": command, "format": "csv", "confirmationRequired": true,
            "sha256": hash, "rows": 1, "content": csv,
        });
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) VALUES ($1,'finance.refund.export','maker',$2,$1,$3::jsonb,$4::jsonb,1)",
        )
        .bind(command)
        .bind(format!("req-{command}"))
        .bind(result.to_string())
        .bind(serde_json::json!({"companyId": "co", "branchId": null, "departmentId": null}).to_string())
        .execute(pool.raw())
        .await
        .unwrap();
    }
    let mut conn = pool.raw().acquire().await.unwrap();
    let instruction: Value = sqlx::query_scalar(
        "SELECT to_jsonb(i) FROM finance_refund_instructions i WHERE id='ins-1'",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let owner: Value =
        sqlx::query_scalar("SELECT to_jsonb(o) FROM finance_refund_obligations o WHERE id='ref-1'")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    let receipt: Value = sqlx::query_scalar(
        "SELECT to_jsonb(c) FROM command_receipts c WHERE command_id='exp-cmd-1'",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let statement: Value = sqlx::query_scalar(
        "SELECT to_jsonb(s) FROM finance_bank_statements s WHERE id='statement-bankcmd-1'",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let movement: Value = sqlx::query_scalar(
        "SELECT to_jsonb(t) FROM finance_bank_transactions t WHERE id='bankrow-bankcmd-1-0'",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let marker = serde_json::json!({
        "format": "refund-instruction-bank-evidence/v1",
        "companyId": "co",
        "actorId": "importer-1",
        "instructionId": "ins-1",
        "obligationId": "ref-1",
        "sourceFingerprint": source_fingerprint(&instruction, &owner, &receipt),
        "bankFingerprint": sha256_hex(&format!(
            "[{},{}]",
            statement_image(&statement),
            row_image(&movement)
        )),
    });
    let mut result = serde_json::json!({
        "id": "statement-bankcmd-1",
        "imported": 1,
        "status": "imported",
        "refundInstructionId": "ins-1",
        "refundObligationId": "ref-1",
        "bankTransactionId": "bankrow-bankcmd-1-0",
    });
    result["__refundInstructionBankEvidence"] = marker;
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) VALUES ('bankcmd-1','finance.bank.import','importer-1','req-bank','statement-bankcmd-1',$1::jsonb,$2::jsonb,3)",
    )
    .bind(result.to_string())
    .bind(serde_json::json!({"companyId": "co", "branchId": null, "departmentId": null}).to_string())
    .execute(pool.raw())
    .await
    .unwrap();
}

fn error_code(error: &Error) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(_) => "PERSISTENCE",
    }
}

async fn scope_call(
    pool: &Pool,
    id: &str,
    pay_authority: Result<(), Error>,
    history_gate: Result<&'static str, Error>,
) -> Result<RefundBankScopeFacts, Error> {
    let mut conn = pool.raw().acquire().await.unwrap();
    let mut tx = conn
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    let result = refund_bank_scope_facts(
        &mut tx,
        "co",
        id,
        &facts(),
        &actor(),
        &None,
        RefundBankScopeInput {
            settle_capability: Some("finance.banking"),
            history_gate,
            import_authority_ok: true,
            pay_authority,
        },
    )
    .await;
    tx.rollback().await.unwrap();
    result
}

#[tokio::test]
async fn refund_bank_scope_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        seed_refunds(&pool).await;
        let legacy = scope_call(&pool, "ref-1", Ok(()), Ok("finance.banking")).await.unwrap();
        assert!(legacy.bank_candidate_ids.iter().any(|id| id == "bankrow-bankcmd-1-0"));
        assert!(legacy.bank_candidate_ids.iter().any(|id| id == "tx-plain-1"));
        assert_eq!(legacy.bank_importable["ins-1"], Value::Bool(false));
        assert_eq!(legacy.bank_importable["ins-2"], Value::Bool(false));
        assert_eq!(legacy.bank_importable["ins-3"], Value::Bool(false));
        assert_eq!(legacy.bank_functional_currencies["ins-1"], Value::String("THB".to_owned()));
        let pay_denied = scope_call(
            &pool,
            "ref-1",
            Err(business(FailureKind::Forbidden, "PERMISSION_REQUIRED")),
            Ok("finance.banking"),
        )
        .await;
        assert_eq!(error_code(&pay_denied.err().unwrap()), "PERMISSION_REQUIRED");
        let unmarked_only = scope_call(
            &pool,
            "ref-2",
            Err(business(FailureKind::Forbidden, "PERMISSION_REQUIRED")),
            Ok("finance.banking"),
        )
        .await
        .unwrap();
        assert!(unmarked_only.bank_candidate_ids.iter().any(|id| id == "tx-plain-1"));
        assert!(!unmarked_only.bank_candidate_ids.iter().any(|id| id == "bankrow-bankcmd-1-0"));
        let history_denied = scope_call(
            &pool,
            "ref-1",
            Ok(()),
            Err(business(FailureKind::Forbidden, "PACKAGE_REQUIRED")),
        )
        .await;
        assert_eq!(error_code(&history_denied.err().unwrap()), "PACKAGE_REQUIRED");
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::query(
            "UPDATE command_receipts SET result_json = jsonb_set(result_json::jsonb, '{refundInstructionId}', '\"ins-x\"')::text WHERE command_id='bankcmd-1'",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let tampered = refund_bank_scope_facts(
            &mut tx,
            "co",
            "ref-1",
            &facts(),
            &actor(),
            &None,
            RefundBankScopeInput {
                settle_capability: Some("finance.banking"),
                history_gate: Ok("finance.banking"),
                import_authority_ok: true,
                pay_authority: Ok(()),
            },
        )
        .await
        .unwrap();
        assert!(!tampered.bank_candidate_ids.iter().any(|id| id == "bankrow-bankcmd-1-0"));
        assert!(tampered.bank_candidate_ids.iter().any(|id| id == "tx-plain-1"));
        tx.rollback().await.unwrap();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_workspace_sources(&mut tx).await.unwrap();
        tx.rollback().await.unwrap();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn.begin().await.unwrap();
        let relaxed = refund_bank_scope_facts(
            &mut tx,
            "co",
            "ref-1",
            &facts(),
            &actor(),
            &None,
            RefundBankScopeInput {
                settle_capability: Some("finance.banking"),
                history_gate: Ok("finance.banking"),
                import_authority_ok: true,
                pay_authority: Ok(()),
            },
        )
        .await;
        assert!(relaxed.is_err());
        tx.rollback().await.unwrap();
    })
    .await;
}

fn approver() -> RefundCommandActor {
    RefundCommandActor {
        user_id: "approver-1".to_owned(),
        assignment_id: "assign-approver-1".to_owned(),
        role: "finance_approver".to_owned(),
        authority: None,
        iam: None,
        holding_id: "acme".to_owned(),
        company_id: "co".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn command_facts() -> RefundCommandFacts {
    RefundCommandFacts {
        has_read_permission: true,
        has_pay_permission: false,
        has_write_permission: false,
        has_approve_permission: true,
        purchased: true,
        strict_purchased: false,
        authority_current: false,
        holding_scoped: false,
        enforcement_disabled: false,
    }
}

async fn exec_notification(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    statement: &NotificationStatement,
) -> sqlx::Result<sqlx::postgres::PgQueryResult> {
    let mut converted = String::with_capacity(statement.sql.len() + 8);
    let mut position = 0usize;
    for ch in statement.sql.chars() {
        if ch == '?' {
            position += 1;
            converted.push('$');
            converted.push_str(&position.to_string());
        } else {
            converted.push(ch);
        }
    }
    let mut query = sqlx::query(sqlx::AssertSqlSafe(converted.as_str()));
    for value in &statement.values {
        query = query.bind(value.as_str().unwrap_or_default().to_owned());
    }
    query.execute(&mut **tx).await
}

async fn seed_pending(pool: &Pool) {
    sqlx::query(
        "UPDATE commerce_returns SET status='approved',approved_by='checker' WHERE id='ret-1'",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,created_at,updated_at) VALUES ('ref-pending','co','br',NULL,'ret-1','inv-1','cust-1','outgoing','THB','ch-1','acc-cash',100,100,'pending',NULL,NULL,NULL,'maker',NULL,NULL,1,1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn approve_once(
    pool: &Pool,
    key: &CommandKey,
    actor: &RefundCommandActor,
    input: &RefundApprovalInput,
) -> Result<RefundApproveResult, Error> {
    let mut conn = pool.raw().acquire().await.unwrap();
    let mut tx = conn
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_refund_command_sources(&mut tx).await?;
    let result = approve_refund_obligation(
        &mut tx,
        actor,
        &command_facts(),
        key,
        "ref-pending",
        input,
        10,
    )
    .await;
    match result {
        Ok(result) => {
            tx.commit().await.unwrap();
            Ok(result)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn ledger_counts(pool: &Pool, key: &str) -> (i64, i64, i64) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let receipts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let audits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE command_id=$1")
            .bind(key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    let outbox: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE command_id=$1")
            .bind(key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    (receipts, audits, outbox)
}

fn json_field(row: &Value, column: &str) -> Value {
    match row.get(column) {
        Some(Value::String(text)) => serde_json::from_str(text).unwrap_or(Value::Null),
        Some(value) => value.clone(),
        None => Value::Null,
    }
}

#[tokio::test]
async fn refund_approve_obligation_postgres_replay() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        seed_pending(&pool).await;
        let key = CommandKey::new("refund-approve-0001").unwrap();
        let actor = approver();
        let input = RefundApprovalInput {
            expected_version: 1,
            reason: "Verified return and beneficiary".to_owned(),
            beneficiary_name: "Beneficiary".to_owned(),
            beneficiary_account: "123-456".to_owned(),
        };
        assert_eq!(ledger_counts(&pool, key.as_str()).await, (0, 0, 0));
        let result = approve_once(&pool, &key, &actor, &input).await.unwrap();
        assert_eq!(result.id, "ref-pending");
        assert_eq!(result.status, "approved");
        assert_eq!(result.version, 2);
        assert_eq!(ledger_counts(&pool, key.as_str()).await, (1, 1, 1));
        let mut conn = pool.raw().acquire().await.unwrap();
        let receipt: Value = sqlx::query_scalar(
            "SELECT to_jsonb(c) FROM command_receipts c WHERE command_id=$1",
        )
        .bind(key.as_str())
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(receipt["operation"], "finance.refund.approve");
        assert_eq!(receipt["actor_id"], "approver-1");
        assert_eq!(receipt["record_id"], "ref-pending");
        assert_eq!(receipt["created_at"].as_i64(), Some(10));
        assert_eq!(
            receipt["request_hash"].as_str().map(str::len),
            Some(64)
        );
        let stored = json_field(&receipt, "result_json");
        assert_eq!(stored["id"], "ref-pending");
        assert_eq!(stored["status"], "approved");
        assert_eq!(stored["version"], 2);
        let authority = json_field(&receipt, "authority_json");
        assert_eq!(authority["role"], "finance_approver");
        assert_eq!(authority["assignmentId"], "assign-approver-1");
        assert_eq!(authority["companyId"], "co");
        let audit: Value = sqlx::query_scalar(
            "SELECT to_jsonb(a) FROM audit_events a WHERE command_id=$1",
        )
        .bind(key.as_str())
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(audit["actor_id"], "approver-1");
        assert_eq!(audit["assignment_id"], "assign-approver-1");
        assert_eq!(audit["action"], "finance.refund.approve");
        assert_eq!(audit["record_type"], "finance_owner_write");
        assert_eq!(audit["record_id"], "ref-pending");
        let owner: Value = sqlx::query_scalar(
            "SELECT to_jsonb(o) FROM finance_refund_obligations o WHERE id='ref-pending'",
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(owner["status"], "approved");
        assert_eq!(owner["approved_by"], "approver-1");
        assert_eq!(owner["approved_at"].as_i64(), Some(10));
        assert_eq!(owner["version"].as_i64(), Some(2));
        assert_eq!(owner["updated_at"].as_i64(), Some(10));
        assert_eq!(owner["created_by"], "maker");
        assert_eq!(owner["beneficiary_name"], "Beneficiary");
        assert_eq!(owner["beneficiary_account"], "123-456");
        assert_eq!(owner["approval_reason"], "Verified return and beneficiary");
        let replayed = approve_once(&pool, &key, &actor, &input).await.unwrap();
        assert_eq!(replayed, result);
        assert_eq!(ledger_counts(&pool, key.as_str()).await, (1, 1, 1));
        let mut conn = pool.raw().acquire().await.unwrap();
        let owner: Value = sqlx::query_scalar(
            "SELECT to_jsonb(o) FROM finance_refund_obligations o WHERE id='ref-pending'",
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(owner["status"], "approved");
        assert_eq!(owner["version"].as_i64(), Some(2));
        assert_eq!(owner["updated_at"].as_i64(), Some(10));
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            sqlx::query(
                "UPDATE commerce_returns SET requested_by='comp-requester' WHERE id='ret-1'",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,created_at,updated_at) VALUES ('ref-2','co','br',NULL,'ret-2','inv-1','cust-1','outgoing','THB','ch-1','acc-cash',5000,5000,'approved','Beneficiary','123-456','ok','maker','checker',2,1,1)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::raw_sql(
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id) VALUES \
                 ('assign-comp-owner','comp-owner','holding_owner','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-comp-manager','comp-manager','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-comp-branch','comp-branch','finance_approver','[]','co','br',0,9999999999999,NULL,1,'branch','br'), \
                 ('assign-comp-maker','maker','finance_preparer','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-comp-approver','approver-1','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-comp-requester','comp-requester','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-comp-treasury','comp-treasury','treasury','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-comp-revoked','comp-revoked','finance_approver','[]','co',NULL,0,9999999999999,1,1,'holding',NULL), \
                 ('assign-comp-expired','comp-expired','finance_approver','[]','co',NULL,0,1,NULL,1,'holding',NULL), \
                 ('assign-comp-future','comp-future','finance_approver','[]','co',NULL,9999999999000,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-comp-other','comp-other','finance_approver','[]','co2',NULL,0,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-comp-dept','comp-dept','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'department','dept-1'), \
                 ('assign-comp-checker','checker','finance_preparer','[]','co',NULL,0,9999999999999,1,1,'holding',NULL);",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let prior_notifications: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_id='ref-pending'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(prior_notifications, 0);
            let company = CompanyId::new("co").unwrap();
            let approval = finance_refund_notification_statement(
                &mut tx,
                &company,
                "ref-pending",
                "comp-plan-approval-001",
                "Posted return requires independent refund approval",
                "approver-1",
                "approval",
            )
            .await
            .unwrap();
            let approval_inserted = exec_notification(&mut tx, &approval).await.unwrap();
            assert_eq!(approval_inserted.rows_affected(), 3);
            let approval_recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_id='ref-pending' AND message='Posted return requires independent refund approval' ORDER BY user_id",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                approval_recipients,
                vec![
                    "comp-branch".to_owned(),
                    "comp-manager".to_owned(),
                    "comp-owner".to_owned()
                ]
            );
            let approval_companies: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT company_id FROM staff_notifications WHERE record_id='ref-pending' AND message='Posted return requires independent refund approval' ORDER BY company_id",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(approval_companies, vec!["co".to_owned()]);
            sqlx::raw_sql("SAVEPOINT comp_approval_replay")
                .execute(&mut *tx)
                .await
                .unwrap();
            let approval_replay = finance_refund_notification_statement(
                &mut tx,
                &company,
                "ref-pending",
                "comp-plan-approval-001",
                "Posted return requires independent refund approval",
                "approver-1",
                "approval",
            )
            .await
            .unwrap();
            assert!(exec_notification(&mut tx, &approval_replay).await.is_err());
            sqlx::raw_sql("ROLLBACK TO SAVEPOINT comp_approval_replay")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::raw_sql("RELEASE SAVEPOINT comp_approval_replay")
                .execute(&mut *tx)
                .await
                .unwrap();
            let completed = finance_refund_notification_statement(
                &mut tx,
                &company,
                "ref-pending",
                "comp-plan-completed-001",
                "Refund bank evidence matched: review the remaining obligation",
                "comp-owner",
                "completed",
            )
            .await
            .unwrap();
            let completed_inserted = exec_notification(&mut tx, &completed).await.unwrap();
            assert_eq!(completed_inserted.rows_affected(), 3);
            let completed_recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_id='ref-pending' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                completed_recipients,
                vec![
                    "approver-1".to_owned(),
                    "comp-requester".to_owned(),
                    "maker".to_owned()
                ]
            );
            sqlx::raw_sql("SAVEPOINT comp_completed_replay")
                .execute(&mut *tx)
                .await
                .unwrap();
            let completed_replay = finance_refund_notification_statement(
                &mut tx,
                &company,
                "ref-pending",
                "comp-plan-completed-001",
                "Refund bank evidence matched: review the remaining obligation",
                "comp-owner",
                "completed",
            )
            .await
            .unwrap();
            assert!(exec_notification(&mut tx, &completed_replay).await.is_err());
            sqlx::raw_sql("ROLLBACK TO SAVEPOINT comp_completed_replay")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::raw_sql("RELEASE SAVEPOINT comp_completed_replay")
                .execute(&mut *tx)
                .await
                .unwrap();
            let completed_after_replay: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_id='ref-pending' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(completed_after_replay, completed_recipients);
            let second_completed = finance_refund_notification_statement(
                &mut tx,
                &company,
                "ref-2",
                "comp-plan-completed-002",
                "Refund bank evidence matched: review the remaining obligation",
                "comp-owner",
                "completed",
            )
            .await
            .unwrap();
            let second_inserted = exec_notification(&mut tx, &second_completed).await.unwrap();
            assert_eq!(second_inserted.rows_affected(), 1);
            let second_recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_id='ref-2' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(second_recipients, vec!["maker".to_owned()]);
            sqlx::raw_sql("SAVEPOINT ref2_completed_replay")
                .execute(&mut *tx)
                .await
                .unwrap();
            let second_completed_replay = finance_refund_notification_statement(
                &mut tx,
                &company,
                "ref-2",
                "comp-plan-completed-002",
                "Refund bank evidence matched: review the remaining obligation",
                "comp-owner",
                "completed",
            )
            .await
            .unwrap();
            assert!(exec_notification(&mut tx, &second_completed_replay).await.is_err());
            sqlx::raw_sql("ROLLBACK TO SAVEPOINT ref2_completed_replay")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::raw_sql("RELEASE SAVEPOINT ref2_completed_replay")
                .execute(&mut *tx)
                .await
                .unwrap();
            let second_after_replay: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_id='ref-2' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(second_after_replay, second_recipients);
            tx.rollback().await.unwrap();
        }
        assert_eq!(ledger_counts(&pool, key.as_str()).await, (1, 1, 1));
    })
    .await;
}
