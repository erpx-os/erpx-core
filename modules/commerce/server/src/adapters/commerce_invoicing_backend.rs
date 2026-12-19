use crate::adapters::commerce_invoicing::{SettleInvoice, invoice_fulfillment, settle_invoice};
use crate::adapters::commerce_invoicing_http::{
    CommerceInvoicingHttpBackend, CommerceInvoicingHttpFuture, CommerceInvoicingHttpRequest,
};
use crate::domain::commerce_invoicing::{INVOICE_OPERATION, SETTLE_OPERATION};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type CommerceInvoicingBackendFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_INVOICING_SESSION_REQUIRED",
        "Use a current Commerce work session.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_INVOICING_UNAVAILABLE",
        "The Commerce invoicing service is unavailable.",
    )
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn permission_required() -> BusinessError {
    forbidden(
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn order_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ORDER_NOT_FOUND",
        "Order not found in this workspace.",
    )
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceInvoicingActor {
    pub user_id: String,
    pub person_user_ids: Vec<String>,
    pub company_id: String,
    pub holding_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub finance_write: bool,
    pub finance_pay: bool,
}

impl CommerceInvoicingActor {
    fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id || self.person_user_ids.iter().any(|id| id == user_id)
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_actor(actor: &CommerceInvoicingActor) -> bool {
    valid_id(&actor.user_id)
        && valid_id(&actor.company_id)
        && valid_id(&actor.holding_id)
        && valid_id(&actor.assignment_id)
}

fn in_scope(
    actor: &CommerceInvoicingActor,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> bool {
    actor
        .branch_id
        .as_deref()
        .is_none_or(|branch| Some(branch) == branch_id)
        && actor
            .department_id
            .as_deref()
            .is_none_or(|department| Some(department) == department_id)
}

pub trait CommerceInvoicingSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        _request: CommerceInvoicingHttpRequest<'a>,
    ) -> CommerceInvoicingBackendFuture<'a, CommerceInvoicingActor> {
        Box::pin(async { Err(session_required()) })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceInvoicingSession;

impl CommerceInvoicingSessionPort for DenyCommerceInvoicingSession {}

pub trait CommerceInvoicingInvoicePort: Send + Sync {
    fn prepare_invoice<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a CommerceInvoicingActor,
        _fulfillment_id: &'a str,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceInvoicingBackendFuture<'a, ()> {
        Box::pin(async { Err(unavailable()) })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceInvoicingInvoice;

impl CommerceInvoicingInvoicePort for DenyCommerceInvoicingInvoice {}

pub trait CommerceInvoicingPaymentPort: Send + Sync {
    fn prepare_payment<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a CommerceInvoicingActor,
        _invoice_id: &'a str,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceInvoicingBackendFuture<'a, String> {
        Box::pin(async { Err(unavailable()) })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceInvoicingPayment;

impl CommerceInvoicingPaymentPort for DenyCommerceInvoicingPayment {}

pub trait CommerceInvoicingTx: Send + Sync {
    fn invoice_fulfillment<'a>(
        &'a self,
        actor: &'a CommerceInvoicingActor,
        fulfillment_id: &'a str,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceInvoicingBackendFuture<'a, Value>;
    fn settle_invoice<'a>(
        &'a self,
        actor: &'a CommerceInvoicingActor,
        invoice_id: &'a str,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceInvoicingBackendFuture<'a, Value>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceInvoicingTx;

impl CommerceInvoicingTx for DenyCommerceInvoicingTx {
    fn invoice_fulfillment<'a>(
        &'a self,
        _actor: &'a CommerceInvoicingActor,
        _fulfillment_id: &'a str,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceInvoicingBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
    fn settle_invoice<'a>(
        &'a self,
        _actor: &'a CommerceInvoicingActor,
        _invoice_id: &'a str,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceInvoicingBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

type Scope = (Option<String>, Option<String>);

async fn fulfillment_order_scope(
    c: &mut PgConnection,
    actor: &CommerceInvoicingActor,
    fulfillment_id: &str,
) -> Result<Option<Scope>, PgTransactionError<BusinessError>> {
    let row = sqlx::query(
        "SELECT o.branch_id,o.department_id FROM commerce_fulfillments f \
         JOIN commerce_orders o ON o.id=f.order_id \
         WHERE f.id=$1 AND o.company_id=$2",
    )
    .bind(fulfillment_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.map(|r| {
        (
            r.try_get::<Option<String>, _>("branch_id").unwrap_or(None),
            r.try_get::<Option<String>, _>("department_id")
                .unwrap_or(None),
        )
    }))
}

async fn require_invoice_scope(
    c: &mut PgConnection,
    actor: &CommerceInvoicingActor,
    fulfillment_id: &str,
) -> Result<(), PgTransactionError<BusinessError>> {
    if let Some((branch_id, department_id)) =
        fulfillment_order_scope(c, actor, fulfillment_id).await?
        && !in_scope(actor, branch_id.as_deref(), department_id.as_deref())
    {
        return Err(order_not_found().into());
    }
    Ok(())
}

struct SettleFacts {
    kind: String,
    created_by: String,
    source_type: Option<String>,
    source_id: Option<String>,
}

async fn require_settle_scope(
    c: &mut PgConnection,
    actor: &CommerceInvoicingActor,
    invoice_id: &str,
) -> Result<Option<SettleFacts>, PgTransactionError<BusinessError>> {
    let row = sqlx::query(
        "SELECT kind,created_by,source_type,source_id FROM finance_invoices \
         WHERE id=$1 AND company_id=$2",
    )
    .bind(invoice_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let facts = SettleFacts {
        kind: row.try_get("kind").unwrap_or_default(),
        created_by: row.try_get("created_by").unwrap_or_default(),
        source_type: row.try_get("source_type").ok(),
        source_id: row.try_get("source_id").ok(),
    };
    let mut linked = false;
    if facts.source_type.as_deref() == Some("commerce_fulfillment")
        && let Some(source_id) = facts.source_id.as_deref()
        && let Some((branch_id, department_id)) =
            fulfillment_order_scope(c, actor, source_id).await?
    {
        linked = true;
        if !in_scope(actor, branch_id.as_deref(), department_id.as_deref()) {
            return Err(order_not_found().into());
        }
    }
    if !linked && (actor.branch_id.is_some() || actor.department_id.is_some()) {
        return Err(forbidden(
            "COMPANY_SCOPE_REQUIRED",
            "Standalone invoices require a holding-level finance assignment.",
        )
        .into());
    }
    if facts.kind == "payable" && (!actor.finance_pay || actor.same_person(&facts.created_by)) {
        return Err(forbidden(
            "PAYMENT_APPROVER_REQUIRED",
            "A different finance approver or treasury operator must record the supplier payment.",
        )
        .into());
    }
    Ok(Some(facts))
}

async fn replay_exists(
    c: &mut PgConnection,
    actor: &CommerceInvoicingActor,
    key: &str,
    operation: &str,
    record_id: &str,
) -> Result<bool, PgTransactionError<BusinessError>> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 \
         AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5)",
    )
    .bind(key)
    .bind(operation)
    .bind(record_id)
    .bind(&actor.user_id)
    .bind(&actor.company_id)
    .fetch_one(&mut *c)
    .await?)
}

pub struct PgCommerceInvoicingTx {
    pool: DatabasePool,
    invoice_port: Arc<dyn CommerceInvoicingInvoicePort>,
    payment_port: Arc<dyn CommerceInvoicingPaymentPort>,
}

impl PgCommerceInvoicingTx {
    pub fn new(
        pool: DatabasePool,
        invoice_port: Arc<dyn CommerceInvoicingInvoicePort>,
        payment_port: Arc<dyn CommerceInvoicingPaymentPort>,
    ) -> Self {
        Self {
            pool,
            invoice_port,
            payment_port,
        }
    }
}

impl CommerceInvoicingTx for PgCommerceInvoicingTx {
    fn invoice_fulfillment<'a>(
        &'a self,
        actor: &'a CommerceInvoicingActor,
        fulfillment_id: &'a str,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceInvoicingBackendFuture<'a, Value> {
        let actor = actor.clone();
        let fulfillment_id = fulfillment_id.to_owned();
        let body = body.clone();
        let key = key.to_owned();
        let invoice_port = self.invoice_port.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let fulfillment_id = fulfillment_id.clone();
                let body = body.clone();
                let key = key.clone();
                let invoice_port = invoice_port.clone();
                Box::pin(async move {
                    let replayed = replay_exists(
                        &mut *connection,
                        &actor,
                        &key,
                        INVOICE_OPERATION,
                        &fulfillment_id,
                    )
                    .await?;
                    if !replayed {
                        require_invoice_scope(&mut *connection, &actor, &fulfillment_id).await?;
                        invoice_port
                            .prepare_invoice(
                                &mut *connection,
                                &actor,
                                &fulfillment_id,
                                &body,
                                &key,
                                now,
                            )
                            .await
                            .map_err(PgTransactionError::Business)?;
                    }
                    invoice_fulfillment(
                        &mut *connection,
                        &actor.company_id,
                        &actor.user_id,
                        &fulfillment_id,
                        &body,
                        &key,
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
        })
    }

    fn settle_invoice<'a>(
        &'a self,
        actor: &'a CommerceInvoicingActor,
        invoice_id: &'a str,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceInvoicingBackendFuture<'a, Value> {
        let actor = actor.clone();
        let invoice_id = invoice_id.to_owned();
        let body = body.clone();
        let key = key.to_owned();
        let payment_port = self.payment_port.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let invoice_id = invoice_id.clone();
                let body = body.clone();
                let key = key.clone();
                let payment_port = payment_port.clone();
                Box::pin(async move {
                    let replayed = replay_exists(
                        &mut *connection,
                        &actor,
                        &key,
                        SETTLE_OPERATION,
                        &invoice_id,
                    )
                    .await?;
                    let payment_id = if replayed {
                        String::new()
                    } else if require_settle_scope(&mut *connection, &actor, &invoice_id)
                        .await?
                        .is_some()
                    {
                        payment_port
                            .prepare_payment(&mut *connection, &actor, &invoice_id, &body, &key, now)
                            .await
                            .map_err(PgTransactionError::Business)?
                    } else {
                        String::new()
                    };
                    settle_invoice(
                        &mut *connection,
                        SettleInvoice {
                            company_id: &actor.company_id,
                            actor_id: &actor.user_id,
                            invoice_id: &invoice_id,
                            raw: &body,
                            key: &key,
                            now,
                            payment_id: &payment_id,
                        },
                    )
                    .await
                })
            })
            .await
            .map_err(business)
        })
    }
}

pub struct CommerceInvoicingBackend {
    tx: Arc<dyn CommerceInvoicingTx>,
    session: Arc<dyn CommerceInvoicingSessionPort>,
}

impl CommerceInvoicingBackend {
    pub fn new(
        pool: DatabasePool,
        session: Arc<dyn CommerceInvoicingSessionPort>,
        invoice_port: Arc<dyn CommerceInvoicingInvoicePort>,
        payment_port: Arc<dyn CommerceInvoicingPaymentPort>,
    ) -> Self {
        Self::with_tx(
            Arc::new(PgCommerceInvoicingTx::new(pool, invoice_port, payment_port)),
            session,
        )
    }

    pub fn with_tx(
        tx: Arc<dyn CommerceInvoicingTx>,
        session: Arc<dyn CommerceInvoicingSessionPort>,
    ) -> Self {
        Self { tx, session }
    }

    pub fn fail_closed() -> Self {
        Self::with_tx(
            Arc::new(DenyCommerceInvoicingTx),
            Arc::new(DenyCommerceInvoicingSession),
        )
    }

    async fn resolve_actor(
        &self,
        request: CommerceInvoicingHttpRequest<'_>,
    ) -> Result<CommerceInvoicingActor, BusinessError> {
        let actor = self.session.resolve(request).await?;
        if !valid_actor(&actor) {
            return Err(session_required());
        }
        if !actor.finance_write {
            return Err(permission_required());
        }
        Ok(actor)
    }
}

fn request_key(request: &CommerceInvoicingHttpRequest<'_>) -> Result<String, BusinessError> {
    request.key.map(|k| k.as_str().to_owned()).ok_or_else(|| {
        BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )
    })
}

fn request_body(request: &CommerceInvoicingHttpRequest<'_>) -> Result<Value, BusinessError> {
    request.body.cloned().ok_or_else(|| {
        BusinessError::invalid(
            "COMMERCE_INVOICING_REQUEST_INVALID",
            "Use one bounded Commerce invoicing request.",
        )
    })
}

impl CommerceInvoicingHttpBackend for CommerceInvoicingBackend {
    fn invoice_fulfillment<'a>(
        &'a self,
        request: CommerceInvoicingHttpRequest<'a>,
    ) -> CommerceInvoicingHttpFuture<'a, Value> {
        Box::pin(async move {
            let key = request_key(&request)?;
            let body = request_body(&request)?;
            let id = request.id;
            let actor = self.resolve_actor(request).await?;
            self.tx
                .invoice_fulfillment(&actor, id, &body, &key, now_millis())
                .await
        })
    }

    fn settle_invoice<'a>(
        &'a self,
        request: CommerceInvoicingHttpRequest<'a>,
    ) -> CommerceInvoicingHttpFuture<'a, Value> {
        Box::pin(async move {
            let key = request_key(&request)?;
            let body = request_body(&request)?;
            let id = request.id;
            let actor = self.resolve_actor(request).await?;
            self.tx
                .settle_invoice(&actor, id, &body, &key, now_millis())
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_shared_server::public::CommandKey;
    use std::sync::Mutex;

    fn actor() -> CommerceInvoicingActor {
        CommerceInvoicingActor {
            user_id: "user-1".into(),
            person_user_ids: Vec::new(),
            company_id: "company-1".into(),
            holding_id: "holding-1".into(),
            assignment_id: "assignment-1".into(),
            branch_id: None,
            department_id: None,
            finance_write: true,
            finance_pay: true,
        }
    }

    struct FakeSession {
        actor: Result<CommerceInvoicingActor, BusinessError>,
    }

    impl CommerceInvoicingSessionPort for FakeSession {
        fn resolve<'a>(
            &'a self,
            _request: CommerceInvoicingHttpRequest<'a>,
        ) -> CommerceInvoicingBackendFuture<'a, CommerceInvoicingActor> {
            let actor = self.actor.clone();
            Box::pin(async move { actor })
        }
    }

    struct RecordingTx {
        seen: Arc<Mutex<Vec<(String, String, String, String)>>>,
    }

    impl RecordingTx {
        fn record(&self, op: &str, actor: &CommerceInvoicingActor, id: &str, key: &str) {
            self.seen.lock().unwrap().push((
                op.to_owned(),
                actor.user_id.clone(),
                id.to_owned(),
                key.to_owned(),
            ));
        }
    }

    impl CommerceInvoicingTx for RecordingTx {
        fn invoice_fulfillment<'a>(
            &'a self,
            actor: &'a CommerceInvoicingActor,
            fulfillment_id: &'a str,
            _body: &'a Value,
            key: &'a str,
            _now: i64,
        ) -> CommerceInvoicingBackendFuture<'a, Value> {
            self.record("invoice", actor, fulfillment_id, key);
            Box::pin(async move {
                Ok(serde_json::json!({"id":"order-1","invoiceId":"invoice-key-0001"}))
            })
        }
        fn settle_invoice<'a>(
            &'a self,
            actor: &'a CommerceInvoicingActor,
            invoice_id: &'a str,
            _body: &'a Value,
            key: &'a str,
            _now: i64,
        ) -> CommerceInvoicingBackendFuture<'a, Value> {
            self.record("settle", actor, invoice_id, key);
            Box::pin(async move {
                Ok(serde_json::json!({"id":"invoice-1","paymentId":"payment-key-0002","outstandingMinor":0}))
            })
        }
    }

    fn request<'a>(
        headers: &'a HeaderMap,
        key: &'a CommandKey,
        body: &'a Value,
        id: &'a str,
    ) -> CommerceInvoicingHttpRequest<'a> {
        CommerceInvoicingHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            body: Some(body),
            key: Some(key),
            id,
        }
    }

    fn backend(
        seen: Arc<Mutex<Vec<(String, String, String, String)>>>,
        actor: CommerceInvoicingActor,
    ) -> CommerceInvoicingBackend {
        CommerceInvoicingBackend::with_tx(
            Arc::new(RecordingTx { seen }),
            Arc::new(FakeSession { actor: Ok(actor) }),
        )
    }

    #[tokio::test]
    async fn invoicing_backend_delegates_both_ops_with_actor_id_and_key() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(seen.clone(), actor());
        let headers = HeaderMap::new();
        let body = serde_json::json!({"expectedVersion": 1});
        let key = CommandKey::new("invoice-key-0001").unwrap();
        let value = backend
            .invoice_fulfillment(request(&headers, &key, &body, "ful-1"))
            .await
            .unwrap();
        assert_eq!(
            value,
            serde_json::json!({"id":"order-1","invoiceId":"invoice-key-0001"})
        );
        let key = CommandKey::new("settle-key-0002").unwrap();
        let value = backend
            .settle_invoice(request(&headers, &key, &body, "inv-1"))
            .await
            .unwrap();
        assert_eq!(value["paymentId"], "payment-key-0002");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                (
                    "invoice".to_owned(),
                    "user-1".to_owned(),
                    "ful-1".to_owned(),
                    "invoice-key-0001".to_owned()
                ),
                (
                    "settle".to_owned(),
                    "user-1".to_owned(),
                    "inv-1".to_owned(),
                    "settle-key-0002".to_owned()
                ),
            ]
        );
    }

    #[tokio::test]
    async fn invoicing_backend_without_finance_write_never_reaches_tx() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut denied = actor();
        denied.finance_write = false;
        let backend = backend(seen.clone(), denied);
        let headers = HeaderMap::new();
        let body = serde_json::json!({"expectedVersion": 1});
        let key = CommandKey::new("invoice-key-0001").unwrap();
        let error = backend
            .invoice_fulfillment(request(&headers, &key, &body, "ful-1"))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        let error = backend
            .settle_invoice(request(&headers, &key, &body, "inv-1"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn invoicing_backend_invalid_actor_and_fail_closed_require_session() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut bad = actor();
        bad.company_id = String::new();
        let backend = backend(seen.clone(), bad);
        let headers = HeaderMap::new();
        let body = serde_json::json!({"expectedVersion": 1});
        let key = CommandKey::new("invoice-key-0001").unwrap();
        let error = backend
            .invoice_fulfillment(request(&headers, &key, &body, "ful-1"))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "COMMERCE_INVOICING_SESSION_REQUIRED");
        assert!(seen.lock().unwrap().is_empty());

        let denied = CommerceInvoicingBackend::fail_closed();
        let error = denied
            .settle_invoice(request(&headers, &key, &body, "inv-1"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMMERCE_INVOICING_SESSION_REQUIRED");
    }

    #[test]
    fn invoicing_actor_scope_and_person_helpers() {
        let mut scoped = actor();
        scoped.branch_id = Some("branch-1".into());
        scoped.department_id = Some("dept-1".into());
        assert!(in_scope(&scoped, Some("branch-1"), Some("dept-1")));
        assert!(!in_scope(&scoped, Some("branch-2"), Some("dept-1")));
        assert!(!in_scope(&scoped, None, Some("dept-1")));
        assert!(!in_scope(&scoped, Some("branch-1"), None));
        assert!(in_scope(&actor(), Some("any-branch"), None));
        assert!(in_scope(&actor(), None, None));

        let mut aliased = actor();
        aliased.person_user_ids = vec!["person-1".into()];
        assert!(aliased.same_person("user-1"));
        assert!(aliased.same_person("person-1"));
        assert!(!aliased.same_person("user-2"));
    }
}
