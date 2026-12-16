//! Owner-local guard port for invoice payment evidence: exact Rust
//! port of retained TS `invoiceEvidenceGuard`
//! (`adapters/invoice-payment-evidence.ts:27`) on the caller's
//! already-open connection.
//!
//! Order is verbatim TypeScript: the expense-authority snapshot is
//! captured **before** the invoice owner read (both inside the
//! caller's unit, so the snapshot image the authority guard later
//! compares is the one seen at guard-build time), then
//! `invoice_payment_owner(editable=true)` runs its marker/history/
//! permission/snapshot/payable/treasury gates, and two guard
//! assertions are returned for the caller to stage in its
//! committing batch, in retained order:
//! 1. `invoice-payment-authority` — the people-payroll
//!    `pp_guard_expense_authority_snapshot` condition
//!    (`(snapshot_sql)=?::jsonb`, 7 company binds + snapshot image)
//!    rendered by the bound authority port;
//! 2. `invoice-payment-version` — the finance
//!    `finance_guard_invoice_payment_version` condition
//!    (`EXISTS(... id=? AND company_id=? AND version=? AND
//!    status IN ('posted','partially_paid'))`, binds
//!    `[id, company_id, invoice.version]` from the registered
//!    finance guard plan.
//!
//! The snapshot read and its condition are people-payroll-owned
//! (`expense_authority_snapshot`, public in
//! `erpx_people_payroll_server::public::assistant_quota_sql`); this
//! crate does not depend on that crate, so composition binds them
//! through [`InvoiceEvidenceAuthorityPort`] (1:1 field mapping from
//! people-payroll's `ExpenseAuthoritySnapshot{snapshot, condition,
//! args}`), exactly as the invoice owner facade binds its three
//! companion gates. The default port implementation fails loud.
//! TS `policyRead` request-local memoization is composition-side
//! bookkeeping: this port reads once per call on the caller's
//! connection, in the caller's transaction, as retained.
//!
//! Guards are returned as planned statements
//! (`INSERT INTO command_assertions(command_id,step,ok) VALUES($1,$2,
//! CASE WHEN ({condition}) THEN 1 ELSE 0 END)` with `$n` binds),
//! never executed here: the caller stages them in its committing
//! batch exactly as the TS descriptors were staged. This module
//! grants nothing beyond the owner facade's own gates.
use crate::adapters::invoice_payment_owner::{
    InvoicePaymentActor, InvoicePaymentFacts, InvoicePaymentOwnerPorts, invoice_payment_owner,
};
use crate::adapters::native_finance_read_sql::{
    FINANCE_GUARD_INVOICE_PAYMENT_VERSION, guard_statement,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// People-payroll guard kind the authority capture renders
/// (`pp_guard_expense_authority_snapshot` in that crate's guard
/// registry; the condition text itself arrives via the capture).
pub const EXPENSE_AUTHORITY_GUARD_KIND: &str = "pp_guard_expense_authority_snapshot";

/// Retained guard step labels (TS `authority.guard(key,
/// "invoice-payment-authority")` and version guard step).
pub const INVOICE_PAYMENT_AUTHORITY_STEP: &str = "invoice-payment-authority";
pub const INVOICE_PAYMENT_VERSION_STEP: &str = "invoice-payment-version";

/// People-payroll expense-authority capture, mirrored 1:1 from
/// `ExpenseAuthoritySnapshot` (snapshot image text, equality
/// condition, and the 7 company binds the snapshot SQL takes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseAuthorityCapture {
    pub snapshot: String,
    pub condition: String,
    pub args: Vec<String>,
}

/// Expense-authority snapshot port bound by composition over the
/// people-payroll owner read. The default fails loud so an unbound
/// guard can never pass or fabricate a snapshot.
pub trait InvoiceEvidenceAuthorityPort: Sync {
    fn expense_authority_snapshot<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, ExpenseAuthorityCapture, BusinessError> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "INVOICE_EVIDENCE_GUARD_UNAVAILABLE",
                "The invoice evidence authority snapshot is unavailable.",
            )
            .into())
        })
    }
}

/// One planned guard assertion for the caller's committing batch:
/// the rendered INSERT (numbered `$n` binds) plus ordered values
/// `[key, step, ...condition_binds]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedGuardAssertion {
    pub kind: &'static str,
    pub step: &'static str,
    pub sql: String,
    pub values: Vec<Value>,
}

/// Retained `invoiceEvidenceGuard` result: the owned invoice facts
/// plus the two staged guards in TS order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceEvidenceGuard {
    pub invoice: InvoicePaymentFacts,
    pub guards: [PlannedGuardAssertion; 2],
}

fn renumber(condition: &str, offset: usize) -> String {
    let mut out = String::with_capacity(condition.len() + 8);
    let mut index = offset;
    for ch in condition.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Render one guard assertion exactly as the retained native
/// planners do (`command_assertions` insert, condition binds
/// numbered after key/step).
fn render_guard(
    kind: &'static str,
    key: &str,
    step: &'static str,
    condition: &str,
    binds: Vec<Value>,
) -> PlannedGuardAssertion {
    assert_eq!(
        condition.matches('?').count(),
        binds.len(),
        "{kind} guard bind count drift"
    );
    let sql = format!(
        "INSERT INTO command_assertions(command_id,step,ok) VALUES($1,$2,CASE WHEN ({}) THEN 1 ELSE 0 END)",
        renumber(condition, 2)
    );
    let mut values = vec![
        Value::String(key.to_owned()),
        Value::String(step.to_owned()),
    ];
    values.extend(binds);
    PlannedGuardAssertion {
        kind,
        step,
        sql,
        values,
    }
}

/// Retained `invoiceEvidenceGuard(db, actor, id, key)` port:
/// snapshot first, editable invoice owner second, then the two
/// planned guards in retained order. Errors propagate unchanged.
pub async fn invoice_evidence_guard<
    P: InvoicePaymentOwnerPorts,
    A: InvoiceEvidenceAuthorityPort,
>(
    c: &mut PgConnection,
    owner_ports: &P,
    authority: &A,
    actor: &InvoicePaymentActor,
    id: &str,
    key: &str,
) -> TxResult<InvoiceEvidenceGuard> {
    let capture = authority
        .expense_authority_snapshot(c, &actor.company_id)
        .await?;
    let invoice = invoice_payment_owner(c, owner_ports, actor, id, true).await?;

    let mut authority_binds: Vec<Value> = capture
        .args
        .iter()
        .map(|arg| Value::String(arg.clone()))
        .collect();
    authority_binds.push(Value::String(capture.snapshot.clone()));
    let authority_guard = render_guard(
        EXPENSE_AUTHORITY_GUARD_KIND,
        key,
        INVOICE_PAYMENT_AUTHORITY_STEP,
        &capture.condition,
        authority_binds,
    );

    let version_plan = guard_statement(FINANCE_GUARD_INVOICE_PAYMENT_VERSION)
        .expect("invoice payment version guard must be registered");
    assert_eq!(version_plan.bind_count, 3);
    let version_guard = render_guard(
        FINANCE_GUARD_INVOICE_PAYMENT_VERSION,
        key,
        INVOICE_PAYMENT_VERSION_STEP,
        version_plan.condition,
        vec![
            Value::String(id.to_owned()),
            Value::String(actor.company_id.clone()),
            Value::Number(invoice.version.into()),
        ],
    );

    Ok(InvoiceEvidenceGuard {
        invoice,
        guards: [authority_guard, version_guard],
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::invoice_payment_owner::InvoiceFlowOutcome;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct StubPorts {
        flow: Option<InvoiceFlowOutcome>,
        order: Arc<Mutex<Vec<String>>>,
    }

    impl InvoicePaymentOwnerPorts for StubPorts {
        fn require_document_history<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a InvoicePaymentActor,
            _id: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.order.lock().unwrap().push("history".into());
                Ok(())
            })
        }

        fn invoice_flow_outcome<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a InvoicePaymentActor,
            _id: &'a str,
        ) -> PgWorkFuture<'a, InvoiceFlowOutcome, BusinessError> {
            Box::pin(async move {
                self.order.lock().unwrap().push("flow".into());
                Ok(self.flow.clone().expect("flow stub"))
            })
        }
    }

    struct StubAuthority {
        order: Arc<Mutex<Vec<String>>>,
        snapshot: String,
    }

    impl InvoiceEvidenceAuthorityPort for StubAuthority {
        fn expense_authority_snapshot<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            company_id: &'a str,
        ) -> PgWorkFuture<'a, ExpenseAuthorityCapture, BusinessError> {
            Box::pin(async move {
                self.order.lock().unwrap().push("snapshot".into());
                Ok(ExpenseAuthorityCapture {
                    snapshot: self.snapshot.clone(),
                    // 7 company binds then the snapshot image bind, mirroring
                    // the people-payroll condition arity (snapshot SQL has
                    // 7 company placeholders; the 8th compares the image).
                    condition: "(?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND (SELECT jsonb_build_object('x',1))=?::jsonb)".into(),
                    args: vec![company_id.to_owned(); 7],
                })
            })
        }
    }

    struct DefaultAuthority;

    impl InvoiceEvidenceAuthorityPort for DefaultAuthority {}

    fn actor() -> InvoicePaymentActor {
        InvoicePaymentActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            permissions: vec!["finance.read".into()],
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    async fn execute_guard(tx: &mut PgConnection, guard: &PlannedGuardAssertion) {
        let mut query = sqlx::query(sqlx::AssertSqlSafe(guard.sql.clone()));
        for value in &guard.values {
            query = match value {
                Value::String(text) => query.bind(text.clone()),
                Value::Number(number) => query.bind(number.as_i64().unwrap()),
                other => panic!("unexpected guard bind {other}"),
            };
        }
        query.execute(&mut *tx).await.unwrap();
    }

    /// A denied guard computes ok=0, and the command_assertions
    /// trigger raises 23514 at insert — the retained in-unit denial.
    async fn assert_denied(tx: &mut PgConnection, guard: &PlannedGuardAssertion) {
        let mut query = sqlx::query(sqlx::AssertSqlSafe(guard.sql.clone()));
        for value in &guard.values {
            query = match value {
                Value::String(text) => query.bind(text.clone()),
                Value::Number(number) => query.bind(number.as_i64().unwrap()),
                other => panic!("unexpected guard bind {other}"),
            };
        }
        match query.execute(&mut *tx).await {
            Err(sqlx::Error::Database(db)) => {
                assert_eq!(db.code().as_deref(), Some("23514"), "{db}");
            }
            other => panic!("denied guard must raise 23514, got {other:?}"),
        }
    }

    async fn assertion_ok(tx: &mut PgConnection, key: &str, step: &str) -> i64 {
        sqlx::query_scalar::<_, i64>(
            "SELECT ok FROM command_assertions WHERE command_id=$1 AND step=$2",
        )
        .bind(key)
        .bind(step)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    }

    #[test]
    fn guard_rendering_matches_native_planner_shape() {
        let guard = render_guard(
            FINANCE_GUARD_INVOICE_PAYMENT_VERSION,
            "key-1",
            INVOICE_PAYMENT_VERSION_STEP,
            "EXISTS(SELECT 1 FROM finance_invoices WHERE id=? AND company_id=? AND version=?)",
            vec![
                Value::String("inv-1".into()),
                Value::String("company".into()),
                Value::Number(7.into()),
            ],
        );
        assert_eq!(
            guard.sql,
            "INSERT INTO command_assertions(command_id,step,ok) VALUES($1,$2,CASE WHEN (EXISTS(SELECT 1 FROM finance_invoices WHERE id=$3 AND company_id=$4 AND version=$5)) THEN 1 ELSE 0 END)"
        );
        assert_eq!(guard.values.len(), 5);
        assert_eq!(guard.values[0], Value::String("key-1".into()));
        assert_eq!(
            guard.values[1],
            Value::String(INVOICE_PAYMENT_VERSION_STEP.into())
        );
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','system',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES \
             ('acct-rev','chart-1','company','4000','Revenue','revenue','THB',0,0),\
             ('acct-cash','chart-1','company','1000','Cash','asset','THB',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','customer','C-1','Customer One','THB',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,source_id,status,version,created_by,created_at,updated_at) VALUES \
             ('invoice-payable-posted','company','party-1','payable','INV-1','2026-01-10','2026-02-10','THB',10000,10000,0,'acct-rev','acct-cash',NULL,NULL,'posted',7,'creator-user',1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn guard_pass_stale_version_and_authority_mismatch_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let order = Arc::new(Mutex::new(Vec::new()));
            let ports = StubPorts {
                flow: Some(InvoiceFlowOutcome {
                    can_act: true,
                    blocker: None,
                }),
                order: order.clone(),
            };
            let authority = StubAuthority {
                order: order.clone(),
                snapshot: "{\"x\":1}".into(),
            };

            // Pass: snapshot captured first, then owner gates run;
            // both staged guards evaluate ok=1.
            let guard = invoice_evidence_guard(
                &mut tx,
                &ports,
                &authority,
                &actor(),
                "invoice-payable-posted",
                "guard-key-1",
            )
            .await
            .unwrap();
            assert_eq!(
                order.lock().unwrap().as_slice(),
                ["snapshot", "history", "flow"]
            );
            assert_eq!(guard.invoice.version, 7);
            assert_eq!(guard.guards[0].step, INVOICE_PAYMENT_AUTHORITY_STEP);
            assert_eq!(guard.guards[1].step, INVOICE_PAYMENT_VERSION_STEP);
            assert_eq!(guard.guards[0].values.len(), 10);
            assert_eq!(guard.guards[1].values.len(), 5);
            for planned in &guard.guards {
                execute_guard(&mut tx, planned).await;
                assert_eq!(
                    assertion_ok(&mut tx, "guard-key-1", planned.step).await,
                    1,
                    "{}",
                    planned.step
                );
            }

            tx.rollback().await.unwrap();

            // Stale version: bump the invoice version in-unit, then
            // restage the captured version guard — the
            // command_assertions trigger raises (23514) on ok=0, which
            // is the retained denial mechanism inside the unit.
            let mut tx = connection.begin().await.unwrap();
            sqlx::query("UPDATE finance_invoices SET version=8 WHERE id='invoice-payable-posted'")
                .execute(&mut *tx)
                .await
                .unwrap();
            assert_denied(&mut tx, &guard.guards[1]).await;
            tx.rollback().await.unwrap();

            // Authority mismatch: a capture whose snapshot no longer
            // equals the probe image flips only the authority guard
            // (denied at insert); the version guard still passes.
            let mut tx = connection.begin().await.unwrap();
            let stale_authority = StubAuthority {
                order: order.clone(),
                snapshot: "{\"x\":2}".into(),
            };
            let guard = invoice_evidence_guard(
                &mut tx,
                &ports,
                &stale_authority,
                &actor(),
                "invoice-payable-posted",
                "guard-key-2",
            )
            .await
            .unwrap();
            assert_denied(&mut tx, &guard.guards[0]).await;
            tx.rollback().await.unwrap();

            let mut tx = connection.begin().await.unwrap();
            execute_guard(&mut tx, &guard.guards[1]).await;
            assert_eq!(
                assertion_ok(&mut tx, "guard-key-2", INVOICE_PAYMENT_VERSION_STEP).await,
                1
            );
            tx.rollback().await.unwrap();

            let mut tx = connection.begin().await.unwrap();

            // Owner gate failure short-circuits before any guard is
            // staged: flow cannot act -> TREASURY_REQUIRED.
            let denied_ports = StubPorts {
                flow: Some(InvoiceFlowOutcome {
                    can_act: false,
                    blocker: None,
                }),
                order: order.clone(),
            };
            let error = business(
                invoice_evidence_guard(
                    &mut tx,
                    &denied_ports,
                    &authority,
                    &actor(),
                    "invoice-payable-posted",
                    "guard-key-3",
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "TREASURY_REQUIRED");

            // Unbound authority port fails loud, never fabricates.
            let error = business(
                invoice_evidence_guard(
                    &mut tx,
                    &ports,
                    &DefaultAuthority,
                    &actor(),
                    "invoice-payable-posted",
                    "guard-key-4",
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "INVOICE_EVIDENCE_GUARD_UNAVAILABLE");

            tx.rollback().await.unwrap();
        })
        .await;
    }
}
