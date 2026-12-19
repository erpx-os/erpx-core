use crate::adapters::supplier_payment_read::PgSupplierPaymentRead;
use crate::application::supplier_payment_read::BatchWorkspace;
use crate::domain::supplier_payment_read::{BatchRow, SupplierPaymentActor};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use std::{
    collections::BTreeMap, future::Future, pin::Pin, sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

pub type SupplierPaymentHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct SupplierPaymentHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub batch_id: Option<&'a str>,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct SupplierPaymentHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl SupplierPaymentHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait SupplierPaymentHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: SupplierPaymentHttpRequest<'a>,
    ) -> SupplierPaymentHttpFuture<'a, SupplierPaymentHttpResponse>;
}

pub struct SupplierPaymentHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn SupplierPaymentHttpBackend>,
}

struct SupplierPaymentHttpState {
    targets: BTreeMap<(String, String), SupplierPaymentHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROCUREMENT_REQUEST_INVALID",
        "Use one unambiguous supplier payment request.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

pub fn supplier_payment_http_router(
    targets: Vec<SupplierPaymentHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PROCUREMENT_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/supplier-batches",
            get(read_list),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/supplier-batches/{id}",
            get(read_one),
        )
        .with_state(Arc::new(SupplierPaymentHttpState {
            targets: configured,
        })))
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a SupplierPaymentHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SupplierPaymentHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn serve(
    state: &SupplierPaymentHttpState,
    slug: &str,
    batch_id: Option<&str>,
    headers: &HeaderMap,
    query_present: bool,
) -> Result<serde_json::Value, BusinessError> {
    if query_present {
        return Err(request_invalid());
    }
    let target = target(state, headers, slug)?;
    if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let response = target
        .backend
        .read(SupplierPaymentHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            batch_id,
            headers,
        })
        .await?;
    if !response.data.is_object() && !response.data.is_array() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "SUPPLIER_PAYMENT_INVALID",
            "The supplier payment workspace could not be read back.",
        ));
    }
    if !response.context.is_object() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "SUPPLIER_PAYMENT_INVALID",
            "The supplier payment workspace could not be read back.",
        ));
    }
    Ok(response.value())
}

async fn read_list(
    State(state): State<Arc<SupplierPaymentHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = serve(
        &state,
        &slug,
        None,
        request.headers(),
        request.uri().query().is_some(),
    )
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn read_one(
    State(state): State<Arc<SupplierPaymentHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = serve(
        &state,
        &slug,
        Some(&id),
        request.headers(),
        request.uri().query().is_some(),
    )
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

pub trait SupplierPaymentActorPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        request: SupplierPaymentHttpRequest<'a>,
    ) -> SupplierPaymentHttpFuture<'a, SupplierPaymentActor>;
}

fn now_millis() -> TimestampMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);
    TimestampMillis::new(millis)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLIER_PAYMENT_UNAVAILABLE",
        "The supplier payment workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn workspace_response(view: BatchWorkspace) -> SupplierPaymentHttpResponse {
    SupplierPaymentHttpResponse {
        data: serde_json::json!({
            "batch": view.batch,
            "items": view.items,
            "invoices": view.invoices,
            "accounts": view.accounts,
            "periods": view.periods,
            "bank": view.bank,
        }),
        context: serde_json::json!({
            "userId": view.user_id,
            "canCreate": view.can_create,
            "canApprove": view.can_approve,
            "canPay": view.can_pay,
        }),
    }
}

fn list_response(
    rows: &[BatchRow],
    actor: &SupplierPaymentActor,
) -> Result<SupplierPaymentHttpResponse, BusinessError> {
    Ok(SupplierPaymentHttpResponse {
        data: serde_json::to_value(rows).map_err(|_| unavailable())?,
        context: serde_json::json!({
            "userId": actor.user_id,
            "canCreate": actor.can_write(),
            "canApprove": actor.can_approve(),
            "canPay": actor.can_pay(),
        }),
    })
}

pub struct PgSupplierPaymentHttpBackend {
    unit: PgUnitOfWork,
    actor_port: Arc<dyn SupplierPaymentActorPort>,
}

impl PgSupplierPaymentHttpBackend {
    pub fn new(unit: PgUnitOfWork, actor_port: Arc<dyn SupplierPaymentActorPort>) -> Self {
        Self { unit, actor_port }
    }
}

impl SupplierPaymentHttpBackend for PgSupplierPaymentHttpBackend {
    fn read<'a>(
        &'a self,
        request: SupplierPaymentHttpRequest<'a>,
    ) -> SupplierPaymentHttpFuture<'a, SupplierPaymentHttpResponse> {
        Box::pin(async move {
            let batch_id = request.batch_id.map(str::to_owned);
            let mut actor = self.actor_port.resolve(request).await?;
            let now = now_millis();
            self.unit
                .run_with_context(
                    TransactionOptions::default(),
                    &mut actor,
                    move |connection, actor| {
                        let batch_id = batch_id.clone();
                        Box::pin(async move {
                            let mut repository = PgSupplierPaymentRead::new(connection);
                            match batch_id.as_deref() {
                                None => {
                                    let rows =
                                        crate::application::supplier_payment_read::list_batches(
                                            actor, &mut repository, false, false, now,
                                        )
                                        .await?;
                                    list_response(&rows, actor)
                                        .map_err(PgTransactionError::Business)
                                }
                                Some(id) => {
                                    let view =
                                        crate::application::supplier_payment_read::batch_workspace(
                                            actor,
                                            &mut repository,
                                            Some(id),
                                            None,
                                            false,
                                            now,
                                        )
                                        .await?;
                                    Ok(workspace_response(view))
                                }
                            }
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    #[test]
    fn router_requires_exact_distinct_registered_targets() {
        let target = || SupplierPaymentHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        };
        assert!(supplier_payment_http_router(vec![target()]).is_ok());
        assert!(supplier_payment_http_router(vec![target(), target()]).is_err());
        let bad_origin = SupplierPaymentHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "http://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        };
        assert!(supplier_payment_http_router(vec![bad_origin]).is_err());
    }

    #[test]
    fn unknown_target_and_mixed_case_slug_are_closed() {
        let state = SupplierPaymentHttpState {
            targets: BTreeMap::new(),
        };
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("acme.jesadakorn.com"));
        assert_eq!(
            target(&state, &headers, "acme").err().unwrap().code,
            "NOT_FOUND"
        );
        assert!(!valid_slug("Acme"));
        assert!(valid_slug("acme-dev_1"));
    }

    struct Noop;

    impl SupplierPaymentHttpBackend for Noop {
        fn read<'a>(
            &'a self,
            _: SupplierPaymentHttpRequest<'a>,
        ) -> SupplierPaymentHttpFuture<'a, SupplierPaymentHttpResponse> {
            Box::pin(async {
                Ok(SupplierPaymentHttpResponse {
                    data: json!({}),
                    context: json!({}),
                })
            })
        }
    }

    struct StubActorPort;

    impl SupplierPaymentActorPort for StubActorPort {
        fn resolve<'a>(
            &'a self,
            _: SupplierPaymentHttpRequest<'a>,
        ) -> SupplierPaymentHttpFuture<'a, SupplierPaymentActor> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "SUPPLIER_PAYMENT_UNAVAILABLE",
                    "stub actor port",
                ))
            })
        }
    }

    #[test]
    fn pg_backend_type_implements_the_trait() {
        fn assert_backend<T: SupplierPaymentHttpBackend>() {}
        assert_backend::<PgSupplierPaymentHttpBackend>();
        let _port: Arc<dyn SupplierPaymentActorPort> = Arc::new(StubActorPort);
    }

    #[test]
    fn business_errors_pass_through_unchanged() {
        let error = BusinessError::new(FailureKind::Forbidden, "PERMISSION_REQUIRED", "denied");
        let mapped = business(PgTransactionError::Business(error));
        assert_eq!(mapped.kind, FailureKind::Forbidden);
        assert_eq!(mapped.code, "PERMISSION_REQUIRED");
    }

    #[test]
    fn persistence_errors_map_to_workspace_unavailable() {
        use erpx_platform_runtime_server::public::postgres::PersistenceError;
        let mapped = business(PgTransactionError::<BusinessError>::Persistence(
            PersistenceError::new("WORKSPACE_SQL_FAILED"),
        ));
        assert_eq!(mapped.kind, FailureKind::Unavailable);
        assert_eq!(mapped.code, "SUPPLIER_PAYMENT_UNAVAILABLE");
    }

    #[test]
    fn workspace_response_splits_data_and_context() {
        use crate::domain::supplier_payment_read::BatchRow;
        let view = BatchWorkspace {
            batch: Some(BatchRow {
                id: "batch-1".into(),
                company_id: "company".into(),
                currency: "THB".into(),
                bank_account_id: "cash".into(),
                planned_date: "2026-09-03".into(),
                status: "draft".into(),
                created_by: "preparer".into(),
                approved_by: None,
                approval_reason: None,
                exported_by: None,
                export_command_id: None,
                export_hash: None,
                version: 1,
                created_at: 10,
                updated_at: 20,
                pending_count: None,
                failed_count: None,
                unknown_count: None,
            }),
            items: Vec::new(),
            invoices: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            bank: Vec::new(),
            user_id: "payer".into(),
            can_create: true,
            can_approve: false,
            can_pay: true,
        };
        let reply = workspace_response(view);
        assert_eq!(reply.data["batch"]["id"], json!("batch-1"));
        assert_eq!(reply.data["batch"]["planned_date"], json!("2026-09-03"));
        assert!(reply.data.get("userId").is_none());
        assert_eq!(reply.context["userId"], json!("payer"));
        assert_eq!(reply.context["canCreate"], json!(true));
        assert_eq!(reply.context["canApprove"], json!(false));
        assert_eq!(reply.context["canPay"], json!(true));
        assert!(reply.data.get("batch").is_some());
        assert!(reply.data.get("items").is_some());
        assert!(reply.data.get("invoices").is_some());
        assert!(reply.data.get("accounts").is_some());
        assert!(reply.data.get("periods").is_some());
        assert!(reply.data.get("bank").is_some());
        let value = reply.value();
        assert!(value["data"].is_object());
        assert!(value["context"].is_object());
    }

    fn test_actor(permissions: &[&str]) -> SupplierPaymentActor {
        use erpx_platform_shared_server::public::CompanyId;
        SupplierPaymentActor {
            user_id: "payer".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            same_person_ids: Vec::new(),
            expires_at: 1_800_000_060_000,
        }
    }

    fn counted_batch() -> BatchRow {
        BatchRow {
            id: "batch-1".into(),
            company_id: "company".into(),
            currency: "THB".into(),
            bank_account_id: "cash".into(),
            planned_date: "2026-09-03".into(),
            status: "draft".into(),
            created_by: "preparer".into(),
            approved_by: None,
            approval_reason: None,
            exported_by: None,
            export_command_id: None,
            export_hash: None,
            version: 1,
            created_at: 10,
            updated_at: 20,
            pending_count: Some(2),
            failed_count: Some(1),
            unknown_count: Some(1),
        }
    }

    #[test]
    fn list_response_returns_rows_not_workspace_shape() {
        let actor = test_actor(&["finance.read", "finance.write"]);
        let reply = list_response(&[counted_batch()], &actor).unwrap();
        assert!(reply.data.is_array());
        assert_eq!(reply.data[0]["id"], json!("batch-1"));
        assert_eq!(reply.data[0]["planned_date"], json!("2026-09-03"));
        assert_eq!(reply.data[0]["currency"], json!("THB"));
        assert_eq!(reply.data[0]["status"], json!("draft"));
        assert_eq!(reply.data[0]["pending_count"], json!(2));
        assert_eq!(reply.data[0]["failed_count"], json!(1));
        assert_eq!(reply.data[0]["unknown_count"], json!(1));
        assert!(reply.data.get("batch").is_none());
        assert!(reply.data.get("invoices").is_none());
        assert_eq!(reply.context["userId"], json!("payer"));
        assert_eq!(reply.context["canCreate"], json!(true));
        assert_eq!(reply.context["canApprove"], json!(false));
        assert_eq!(reply.context["canPay"], json!(false));
        let value = reply.value();
        assert!(value["data"].is_array());
        assert!(value["context"].is_object());
    }

    #[test]
    fn guard_denied_legs_keep_real_codes() {
        use erpx_platform_shared_server::public::RecordId;
        let now = TimestampMillis::new(1_800_000_000_000);
        let denied = test_actor(&[]).require_read(now).unwrap_err();
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        let mut expired = test_actor(&["finance.read"]);
        expired.expires_at = now.get();
        let changed = expired.require_read(now).unwrap_err();
        assert_eq!(changed.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(changed.kind, FailureKind::Conflict);
        let mut scoped = test_actor(&["finance.read"]);
        scoped.branch_id = RecordId::new("branch").ok();
        let treasury = scoped.require_company_treasury().unwrap_err();
        assert_eq!(treasury.code, "COMPANY_TREASURY_REQUIRED");
        assert_eq!(treasury.kind, FailureKind::Forbidden);
    }

    #[test]
    fn denied_and_missing_codes_pass_through_business_mapping() {
        for (kind, code) in [
            (FailureKind::Forbidden, "PERMISSION_REQUIRED"),
            (FailureKind::Forbidden, "COMPANY_TREASURY_REQUIRED"),
            (FailureKind::Conflict, "WORK_CONTEXT_CHANGED"),
            (FailureKind::NotFound, "BATCH_NOT_FOUND"),
        ] {
            let mapped = business(PgTransactionError::Business(BusinessError::new(
                kind, code, "denied",
            )));
            assert_eq!(mapped.kind, kind);
            assert_eq!(mapped.code, code);
        }
    }

    struct ListBackend;

    impl SupplierPaymentHttpBackend for ListBackend {
        fn read<'a>(
            &'a self,
            _: SupplierPaymentHttpRequest<'a>,
        ) -> SupplierPaymentHttpFuture<'a, SupplierPaymentHttpResponse> {
            Box::pin(async {
                let actor = test_actor(&["finance.read"]);
                list_response(&[counted_batch()], &actor)
            })
        }
    }

    #[tokio::test]
    async fn serve_accepts_list_array_and_rejects_bad_origin() {
        let mut targets = BTreeMap::new();
        targets.insert(
            ("acme.jesadakorn.com".to_owned(), "acme".to_owned()),
            SupplierPaymentHttpTarget {
                host: "acme.jesadakorn.com".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.jesadakorn.com".into(),
                backend: Arc::new(ListBackend),
            },
        );
        let state = SupplierPaymentHttpState { targets };
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("acme.jesadakorn.com"));
        headers.insert(
            "origin",
            HeaderValue::from_static("https://acme.jesadakorn.com"),
        );
        let value = serve(&state, "acme", None, &headers, false).await.unwrap();
        assert!(value["data"].is_array());
        assert_eq!(value["data"][0]["pending_count"], json!(2));
        let mut bad = HeaderMap::new();
        bad.insert("host", HeaderValue::from_static("acme.jesadakorn.com"));
        bad.insert(
            "origin",
            HeaderValue::from_static("https://evil.example.test"),
        );
        let error = serve(&state, "acme", None, &bad, false).await.unwrap_err();
        assert_eq!(error.code, "ORIGIN_FORBIDDEN");
        let missing = serve(&state, "other", None, &headers, false)
            .await
            .unwrap_err();
        assert_eq!(missing.code, "NOT_FOUND");
        let queried = serve(&state, "acme", None, &headers, true)
            .await
            .unwrap_err();
        assert_eq!(queried.code, "PROCUREMENT_REQUEST_INVALID");
    }
}
