//! Owner-local PG facade for the invoice-payment evidence owner
//! read: exact Rust port of `invoicePaymentOwner(actor, id,
//! editable)` (`adapters/invoice-payment-evidence.ts`) on the
//! caller's already-open connection.
//!
//! Order is verbatim TypeScript: the `field_service` source marker
//! (`finance_rd_invoice_payment_native_marker`, binds `[id]`)
//! chooses the runtime and grants nothing — a missing marker row
//! is `503 INVOICE_OWNER_UNAVAILABLE`, and `native == true` routes
//! to the native-service rejection (never a success here). The
//! legacy path then runs the document-history gate, the
//! `finance.read` permission check, and the gated invoice snapshot
//! (`finance_rd_invoice2_invoice_snapshot`, binds `[id,
//! company_id]`; missing is `404 INVOICE_NOT_FOUND`), rejects
//! non-`payable` kinds (`422 PAYABLE_REQUIRED`), and only when
//! `editable` resolves the invoice workflow flow and requires
//! `posted`/`partially_paid` plus `canAct` (else
//! `403 TREASURY_REQUIRED`).
//!
//! The three companion gates this crate does not own as landed
//! Rust facades yet — document-history/package authority, the
//! native field-service rejection transport, and the workflow
//! flow outcome — arrive through [`InvoicePaymentOwnerPorts`],
//! whose default implementations fail loud (never silently pass,
//! never invent an outcome). Composition binds the real gates.
//! All SQL is the crate's registered native read plans
//! (`native_finance_read_sql`), renumbered `?` -> `$n`; no
//! statement text is retyped here. This module never touches
//! `invoice_flow` (the flow facade slice owns those files).
use crate::adapters::native_finance_read_sql::{
    FINANCE_RD_INVOICE_PAYMENT_NATIVE_MARKER, RD_INVOICE2_INVOICE_SNAPSHOT, read_statement,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::flow_resolution::{
    BLOCKER_INELIGIBLE_PRIMARY, BLOCKER_NO_ELIGIBLE, BLOCKER_REPAIR, BLOCKER_SELECT_PRIMARY,
};
use sqlx::{PgConnection, Row};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Actor projection the owner read consumes (TypeScript
/// `WorkContext` narrowed to what this facade reads): the Company
/// the snapshot binds, and the current effective permission list
/// the `finance.read` gate checks. Composition maps its retained
/// selected-work actor onto this projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoicePaymentActor {
    pub user_id: String,
    pub company_id: String,
    pub permissions: Vec<String>,
}

impl InvoicePaymentActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Invoice row facts the owner returns (the TypeScript invoice
/// projection fields this facade and its consumers read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoicePaymentFacts {
    pub company_id: String,
    pub kind: String,
    pub status: String,
    pub version: i64,
}

/// Workflow flow outcome for the editable gate (TypeScript
/// `invoiceFlow(...).canAct/blocker`). Produced by the bound flow
/// facade; never invented here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceFlowOutcome {
    pub can_act: bool,
    pub blocker: Option<String>,
}

fn owner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVOICE_OWNER_UNAVAILABLE",
        "The invoice owner could not be verified.",
    )
}

/// Companion gates bound by composition. Every default fails loud:
/// an unbound gate can never pass, skip, or fabricate an outcome.
pub trait InvoicePaymentOwnerPorts: Sync {
    /// `requireFinanceDocumentHistory(actor, "invoice", id)`:
    /// package-capability/document-history authority. Errors
    /// propagate unchanged.
    fn require_document_history<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a InvoicePaymentActor,
        _id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(owner_unavailable().into()) })
    }

    /// Native field-service rejection (`native == true`): the
    /// TypeScript callee never returns success. Implementations
    /// must always err (native-service reply codes or the
    /// fail-closed unavailable codes); the default fails loud as
    /// unavailable.
    fn reject_native_service_invoice<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a InvoicePaymentActor,
        _id: &'a str,
    ) -> PgWorkFuture<'a, InvoicePaymentFacts, BusinessError> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_SERVICE_INVOICE_TARGET_UNAVAILABLE",
                "The native invoice evidence admission is unavailable.",
            )
            .into())
        })
    }

    /// Invoice workflow flow resolution (`invoiceFlow(db, actor,
    /// id)`): `canAct` plus the view blocker. Errors propagate
    /// unchanged; the default fails loud as owner-unavailable.
    fn invoice_flow_outcome<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a InvoicePaymentActor,
        _id: &'a str,
    ) -> PgWorkFuture<'a, InvoiceFlowOutcome, BusinessError> {
        Box::pin(async move { Err(owner_unavailable().into()) })
    }
}

fn plan_sql(kind: &str) -> String {
    let statement =
        read_statement(kind).expect("invoice payment owner read statement must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    let mut out = String::with_capacity(statement.sql.len() + 8);
    let mut index = 0_usize;
    for ch in statement.sql.chars() {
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

fn text_of(row: &sqlx::postgres::PgRow, name: &str) -> String {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(name) {
        return value;
    }
    if let Ok(Some(value)) = row.try_get::<Option<serde_json::Value>, _>(name) {
        return match value {
            serde_json::Value::String(text) => text,
            other => other.to_string(),
        };
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return value.to_string();
    }
    String::new()
}

fn int_of(row: &sqlx::postgres::PgRow, name: &str) -> i64 {
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return value;
    }
    text_of(row, name).parse().unwrap_or(0)
}

/// Marker decision (TypeScript: missing row or non-boolean marker
/// is owner-unavailable). The registered plan always yields a
/// boolean in PostgreSQL, so the `None` arm is the defensive
/// mirror of the TypeScript missing-row branch.
fn marker_native(marker: Option<bool>) -> Result<bool, BusinessError> {
    marker.ok_or_else(owner_unavailable)
}

/// Payable-kind decision (`422` maps to `InvalidInput`, the
/// platform's 422 `FailureKind`).
fn payable_error(kind: &str) -> Option<BusinessError> {
    (kind != "payable").then(|| {
        BusinessError::new(
            FailureKind::InvalidInput,
            "PAYABLE_REQUIRED",
            "Payment slips belong to supplier bills.",
        )
    })
}

/// Editable treasury gate decision (`flow.blocker ?? default`).
/// `BusinessError` messages are `&'static str`, so a blocker equal
/// to a known workflow blocker constant keeps that constant and
/// any other (dynamic) blocker text collapses to the default
/// message — the code and kind stay exact either way.
fn treasury_error(status: &str, flow: &InvoiceFlowOutcome) -> Option<BusinessError> {
    if matches!(status, "posted" | "partially_paid") && flow.can_act {
        return None;
    }
    let message: &'static str = match flow.blocker.as_deref() {
        Some(BLOCKER_REPAIR) => BLOCKER_REPAIR,
        Some(BLOCKER_NO_ELIGIBLE) => BLOCKER_NO_ELIGIBLE,
        Some(BLOCKER_SELECT_PRIMARY) => BLOCKER_SELECT_PRIMARY,
        Some(BLOCKER_INELIGIBLE_PRIMARY) => BLOCKER_INELIGIBLE_PRIMARY,
        _ => "The independent assigned Finance payer must attach payment evidence.",
    };
    Some(BusinessError::new(
        FailureKind::Forbidden,
        "TREASURY_REQUIRED",
        message,
    ))
}

/// Authorize/read the invoice-payment owner row in exact
/// TypeScript `invoicePaymentOwner` order on the caller's
/// connection. Owner/gate errors propagate unchanged (business
/// errors stay business; SQL failures stay persistence).
pub async fn invoice_payment_owner<P: InvoicePaymentOwnerPorts>(
    c: &mut PgConnection,
    ports: &P,
    actor: &InvoicePaymentActor,
    id: &str,
    editable: bool,
) -> TxResult<InvoicePaymentFacts> {
    let marker: Option<bool> = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(plan_sql(
        FINANCE_RD_INVOICE_PAYMENT_NATIVE_MARKER,
    )))
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    if marker_native(marker)? {
        return ports.reject_native_service_invoice(c, actor, id).await;
    }
    ports.require_document_history(c, actor, id).await?;
    if !actor.has_permission("finance.read") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )
        .into());
    }
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(plan_sql(RD_INVOICE2_INVOICE_SNAPSHOT)))
        .bind(id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?
    else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "INVOICE_NOT_FOUND",
            "Invoice not found in this company.",
        )
        .into());
    };
    let facts = InvoicePaymentFacts {
        company_id: text_of(&row, "company_id"),
        kind: text_of(&row, "kind"),
        status: text_of(&row, "status"),
        version: int_of(&row, "version"),
    };
    if let Some(error) = payable_error(&facts.kind) {
        return Err(error.into());
    }
    if editable {
        let flow = ports.invoice_flow_outcome(c, actor, id).await?;
        if let Some(error) = treasury_error(&facts.status, &flow) {
            return Err(error.into());
        }
    }
    Ok(facts)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct StubPorts {
        history_error: Option<BusinessError>,
        flow: Option<InvoiceFlowOutcome>,
        history_calls: AtomicUsize,
        native_calls: AtomicUsize,
        flow_calls: AtomicUsize,
    }

    impl InvoicePaymentOwnerPorts for StubPorts {
        fn require_document_history<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a InvoicePaymentActor,
            _id: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.history_calls.fetch_add(1, Ordering::SeqCst);
                match &self.history_error {
                    Some(error) => Err(error.clone().into()),
                    None => Ok(()),
                }
            })
        }

        fn reject_native_service_invoice<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a InvoicePaymentActor,
            _id: &'a str,
        ) -> PgWorkFuture<'a, InvoicePaymentFacts, BusinessError> {
            Box::pin(async move {
                self.native_calls.fetch_add(1, Ordering::SeqCst);
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "NATIVE_SERVICE_INVOICE_TARGET_UNAVAILABLE",
                    "The native invoice evidence admission is unavailable.",
                )
                .into())
            })
        }

        fn invoice_flow_outcome<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a InvoicePaymentActor,
            _id: &'a str,
        ) -> PgWorkFuture<'a, InvoiceFlowOutcome, BusinessError> {
            Box::pin(async move {
                self.flow_calls.fetch_add(1, Ordering::SeqCst);
                match &self.flow {
                    Some(flow) => Ok(flow.clone()),
                    None => Err(owner_unavailable().into()),
                }
            })
        }
    }

    struct DefaultPorts;

    impl InvoicePaymentOwnerPorts for DefaultPorts {}

    fn actor(permissions: &[&str]) -> InvoicePaymentActor {
        InvoicePaymentActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn flow(can_act: bool, blocker: Option<&str>) -> InvoiceFlowOutcome {
        InvoiceFlowOutcome {
            can_act,
            blocker: blocker.map(str::to_owned),
        }
    }

    fn stub(flow: InvoiceFlowOutcome) -> StubPorts {
        StubPorts {
            flow: Some(flow),
            ..Default::default()
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[test]
    fn marker_payable_and_treasury_decisions_match_typescript() {
        // Missing marker row is owner-unavailable; booleans pass through.
        let error = marker_native(None).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "INVOICE_OWNER_UNAVAILABLE");
        assert_eq!(error.message, "The invoice owner could not be verified.");
        assert_eq!(marker_native(Some(false)), Ok(false));
        assert_eq!(marker_native(Some(true)), Ok(true));

        assert!(payable_error("payable").is_none());
        let error = payable_error("receivable").unwrap();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "PAYABLE_REQUIRED");
        assert_eq!(error.message, "Payment slips belong to supplier bills.");

        // Editable gate: posted/partially_paid + canAct passes.
        assert!(treasury_error("posted", &flow(true, None)).is_none());
        assert!(treasury_error("partially_paid", &flow(true, Some(BLOCKER_REPAIR))).is_none());
        // Wrong status or cannot act forbids; default message without blocker.
        for (status, outcome) in [
            ("draft", flow(true, None)),
            ("posted", flow(false, None)),
            ("partially_paid", flow(false, None)),
        ] {
            let error = treasury_error(status, &outcome).unwrap();
            assert_eq!(error.kind, FailureKind::Forbidden, "{status}");
            assert_eq!(error.code, "TREASURY_REQUIRED");
            assert_eq!(
                error.message,
                "The independent assigned Finance payer must attach payment evidence."
            );
        }
        // Known workflow blockers keep their exact static message.
        let error = treasury_error("posted", &flow(false, Some(BLOCKER_REPAIR))).unwrap();
        assert_eq!(error.message, BLOCKER_REPAIR);
        // Dynamic blocker text collapses to the default (static-message
        // platform constraint); code/kind stay exact.
        let error = treasury_error("posted", &flow(false, Some("Blocked: vendor hold."))).unwrap();
        assert_eq!(error.code, "TREASURY_REQUIRED");
        assert_eq!(
            error.message,
            "The independent assigned Finance payer must attach payment evidence."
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
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','customer','C-1','Customer One','THB',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,created_at,updated_at) VALUES \
             ('acct-ar','chart-1','company','1100','Receivables','asset',NULL,'THB',0,0),\
             ('acct-rev','chart-1','company','4000','Revenue','revenue',NULL,'THB',0,0),\
             ('acct-cash','chart-1','company','1000','Cash','asset',NULL,'THB',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,source_id,status,version,created_by,created_at,updated_at) VALUES \
             ('invoice-payable-posted','company','party-1','payable','INV-1','2026-01-10','2026-02-10','THB',10000,10000,0,'acct-rev','acct-cash',NULL,NULL,'posted',7,'creator-user',1,1),\
             ('invoice-payable-draft','company','party-1','payable','INV-2','2026-01-10','2026-02-10','THB',5000,5000,5000,'acct-rev','acct-cash',NULL,NULL,'draft',2,'creator-user',1,1),\
             ('invoice-payable-partial','company','party-1','payable','INV-3','2026-01-10','2026-02-10','THB',5000,5000,2500,'acct-rev','acct-cash',NULL,NULL,'partially_paid',4,'creator-user',1,1),\
             ('invoice-receivable','company','party-1','receivable','INV-4','2026-01-10','2026-02-10','THB',10000,10000,10000,'acct-ar','acct-rev',NULL,NULL,'posted',3,'creator-user',1,1),\
             ('invoice-field','company','party-1','payable','INV-5','2026-01-10','2026-02-10','THB',10000,10000,10000,'acct-rev','acct-cash','field_service','order-9','posted',1,'creator-user',1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn invoice_payment_owner_order_and_gates_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let reader = actor(&["finance.read"]);

            // Native (field_service) marker routes to the native
            // rejection before any history/permission work.
            let ports = stub(flow(true, None));
            let error = business(
                invoice_payment_owner(&mut tx, &ports, &reader, "invoice-field", false)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "NATIVE_SERVICE_INVOICE_TARGET_UNAVAILABLE");
            assert_eq!(ports.native_calls.load(Ordering::SeqCst), 1);
            assert_eq!(ports.history_calls.load(Ordering::SeqCst), 0);

            // Default ports fail loud on the native path too.
            let error = business(
                invoice_payment_owner(&mut tx, &DefaultPorts, &reader, "invoice-field", false)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "NATIVE_SERVICE_INVOICE_TARGET_UNAVAILABLE");

            // History gate runs before finance.read: its error wins
            // even for a permissionless actor.
            let ports = StubPorts {
                history_error: Some(BusinessError::new(
                    FailureKind::Forbidden,
                    "HISTORY_DENIED",
                    "History denied.",
                )),
                ..Default::default()
            };
            let error = business(
                invoice_payment_owner(
                    &mut tx,
                    &ports,
                    &actor(&[]),
                    "invoice-payable-posted",
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "HISTORY_DENIED");
            assert_eq!(ports.history_calls.load(Ordering::SeqCst), 1);

            // Default history gate fails loud (never silently passes).
            let error = business(
                invoice_payment_owner(
                    &mut tx,
                    &DefaultPorts,
                    &reader,
                    "invoice-payable-posted",
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "INVOICE_OWNER_UNAVAILABLE");

            // finance.read gate after history, before the snapshot.
            let ports = stub(flow(true, None));
            let error = business(
                invoice_payment_owner(
                    &mut tx,
                    &ports,
                    &actor(&[]),
                    "invoice-payable-posted",
                    false,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "PERMISSION_REQUIRED");
            assert_eq!(
                error.message,
                "Your selected role does not grant this permission."
            );
            assert_eq!(ports.history_calls.load(Ordering::SeqCst), 1);

            // Missing invoice (marker exists=false, snapshot empty) is 404.
            let error = business(
                invoice_payment_owner(&mut tx, &ports, &reader, "invoice-missing", false)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "INVOICE_NOT_FOUND");
            assert_eq!(error.message, "Invoice not found in this company.");

            // Non-payable kind is 422 PAYABLE_REQUIRED.
            let error = business(
                invoice_payment_owner(&mut tx, &ports, &reader, "invoice-receivable", false)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "PAYABLE_REQUIRED");
            assert_eq!(ports.flow_calls.load(Ordering::SeqCst), 0);

            // Read (editable=false): no flow call, draft payable passes.
            let facts =
                invoice_payment_owner(&mut tx, &ports, &reader, "invoice-payable-draft", false)
                    .await
                    .unwrap();
            assert_eq!(facts.kind, "payable");
            assert_eq!(facts.status, "draft");
            assert_eq!(facts.version, 2);
            assert_eq!(ports.flow_calls.load(Ordering::SeqCst), 0);

            // Editable happy paths: posted and partially_paid with canAct.
            for id in ["invoice-payable-posted", "invoice-payable-partial"] {
                let facts = invoice_payment_owner(&mut tx, &ports, &reader, id, true)
                    .await
                    .unwrap();
                assert_eq!(facts.company_id, "company", "{id}");
            }
            assert_eq!(ports.flow_calls.load(Ordering::SeqCst), 2);

            // Editable gate: flow cannot act (default message), and
            // wrong status forbids even when the flow can act — the
            // flow is still consulted first, exactly as in TS.
            let ports = stub(flow(false, None));
            let error = business(
                invoice_payment_owner(&mut tx, &ports, &reader, "invoice-payable-posted", true)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "TREASURY_REQUIRED");
            assert_eq!(
                error.message,
                "The independent assigned Finance payer must attach payment evidence."
            );
            let ports = stub(flow(true, None));
            let error = business(
                invoice_payment_owner(&mut tx, &ports, &reader, "invoice-payable-draft", true)
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "TREASURY_REQUIRED");
            assert_eq!(ports.flow_calls.load(Ordering::SeqCst), 1);

            tx.rollback().await.unwrap();
        })
        .await;
    }
}
