//! Native Quality HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding targets, origin,
//! idempotency, bounded JSON and error mapping. Normal Account session
//! resolution, current Company/branch/department scope, Commercial purchase
//! admission and the serializable owner unit belong to the composition
//! backend, which must implement [`QualityHttpBackend`].
use crate::application::quality::{
    QualityAlert, QualityCancellation, QualityCancellationCommand, QualityCancellationReceipt,
    QualityDetail, QualityDetailCore, QualityDisposition, QualityHold, QualityHoldProduct,
    QualityInspection, QualityLot, QualityMeasurement, QualityProduct, QualitySpecification,
    QualityStock, QualityWorkspace,
};
use crate::application::quality_alert_queue::QualityAlertQueueFuture;
use crate::application::quality_alerts::{
    QualityAlertAcknowledgeCommand, QualityAlertAcknowledgementReceipt,
    normalize_quality_alert_acknowledge,
};
use crate::domain::quality_alert_queue::QualityAlertRow;
use crate::application::quality_commands::{
    QualityDispositionCommand, QualityDispositionReceipt, QualityHoldCommand, QualityHoldReceipt,
    QualityInspectionCommand, QualityInspectionReceipt, QualityReleaseCommand,
    QualityReleaseReceipt, QualitySpecAction, QualitySpecActionCommand, QualitySpecCommand,
    QualitySpecInput, QualitySpecMetricInput, QualitySpecReceipt, normalize_quality_disposition,
    normalize_quality_hold, normalize_quality_inspection, normalize_quality_release,
    normalize_quality_spec_action, normalize_quality_spec_save,
};
use crate::domain::quality::{
    CancellationAction, InspectionResult, MAX_SAFE_INTEGER, QualityDecision, QualityMetric,
    validate_reason,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, Value,
    body::to_bytes,
    header, json,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type QualityHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct QualityHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: Option<&'a str>,
}

pub struct QualityHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
    pub body: &'a Value,
    pub key: &'a CommandKey,
}

/// A new specification draft has no path identifier; its retained record ID is
/// derived from the command key by the owner.
pub struct QualityHttpSaveSpecRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: Option<&'a str>,
    pub body: &'a Value,
    pub key: &'a CommandKey,
}

/// A hold has no path identifier before creation; the owner derives
/// `quality-{key}` from the idempotency key.
pub struct QualityHttpHoldCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a Value,
    pub key: &'a CommandKey,
}

/// The query is intentionally left unparsed until after selected Account and
/// Company authorization in the composition backend.
pub struct QualityHttpHistoryRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
    pub raw_query: Option<&'a str>,
}

/// The escalation queue read carries no path identifier or query cursor. The
/// composition backend resolves session, Company/Branch scope and purchase
/// visibility before calling the owner port.
pub struct QualityHttpAlertQueueRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct QualityHttpPlanRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
}

pub struct QualityHistoryCursor {
    pub before: Option<i64>,
    pub head: Option<i64>,
    pub revision: Option<String>,
}

pub struct QualityHttpHistoryReply {
    pub items: Vec<QualityCancellation>,
    pub next_before: Option<i64>,
    pub head_version: i64,
    pub history_revision: String,
}

pub enum QualityHttpReadReply {
    Workspace(Box<QualityWorkspace>),
    Detail(Box<QualityDetail>),
}

/// Composition-owned session, scope and owner-unit adapter. The router never
/// mints an actor, a Company or Quality permission.
pub trait QualityHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: QualityHttpReadRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityHttpReadReply>;
    fn cancel<'a>(
        &'a self,
        request: QualityHttpCommandRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityCancellationReceipt>;
    fn acknowledge<'a>(
        &'a self,
        _request: QualityHttpCommandRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityAlertAcknowledgementReceipt> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_ALERT_UNAVAILABLE",
                "Quality escalation acknowledgement is unavailable.",
            ))
        })
    }
    fn history<'a>(
        &'a self,
        _request: QualityHttpHistoryRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityHttpHistoryReply> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_HISTORY_UNAVAILABLE",
                "Quality cancellation history is unavailable.",
            ))
        })
    }
    fn alert_queue<'a>(
        &'a self,
        _request: QualityHttpAlertQueueRequest<'a>,
    ) -> QualityAlertQueueFuture<'a, Vec<QualityAlertRow>> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_ALERT_QUEUE_UNAVAILABLE",
                "The Quality escalation queue is unavailable.",
            ))
        })
    }
    fn detail_core<'a>(
        &'a self,
        _request: QualityHttpReadRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityDetailCore> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_DETAIL_UNAVAILABLE",
                "Quality detail is unavailable.",
            ))
        })
    }
    fn save_spec<'a>(
        &'a self,
        _request: QualityHttpSaveSpecRequest<'a>,
    ) -> QualityHttpFuture<'a, QualitySpecReceipt> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_SPEC_UNAVAILABLE",
                "Inspection specification writes are unavailable.",
            ))
        })
    }
    fn hold_create<'a>(
        &'a self,
        _request: QualityHttpHoldCreateRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityHoldReceipt> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_HOLD_CREATE_UNAVAILABLE",
                "Quality hold creation is unavailable.",
            ))
        })
    }
    fn transition_spec<'a>(
        &'a self,
        _request: QualityHttpCommandRequest<'a>,
    ) -> QualityHttpFuture<'a, QualitySpecReceipt> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_SPEC_UNAVAILABLE",
                "Inspection specification writes are unavailable.",
            ))
        })
    }
    fn inspect<'a>(
        &'a self,
        _request: QualityHttpCommandRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityInspectionReceipt> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_INSPECTION_UNAVAILABLE",
                "Inspection writes are unavailable.",
            ))
        })
    }
    fn release<'a>(
        &'a self,
        _request: QualityHttpCommandRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityReleaseReceipt> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_RELEASE_UNAVAILABLE",
                "Release writes are unavailable.",
            ))
        })
    }
    fn disposition<'a>(
        &'a self,
        _request: QualityHttpCommandRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityDispositionReceipt> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_DISPOSITION_UNAVAILABLE",
                "Disposition writes are unavailable.",
            ))
        })
    }
    fn execute_read_plan<'a>(
        &'a self,
        _request: QualityHttpPlanRequest<'a>,
    ) -> QualityHttpFuture<'a, Option<Vec<Value>>> {
        Box::pin(async { Ok(None) })
    }
    fn execute_lock_plan<'a>(
        &'a self,
        _request: QualityHttpPlanRequest<'a>,
    ) -> QualityHttpFuture<'a, Option<()>> {
        Box::pin(async { Ok(None) })
    }
}

pub struct QualityHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin, for example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn QualityHttpBackend>,
}

struct QualityHttpState {
    targets: BTreeMap<(String, String, String), QualityHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "QUALITY_COMMAND_REQUIRED",
        "Choose a current Quality hold and cancellation action.",
    )
}

fn read_plan_invalid() -> BusinessError {
    BusinessError::invalid("QUALITY_READ_PLAN_INVALID", "Review the Quality owner read plan.")
}

fn lock_plan_invalid() -> BusinessError {
    BusinessError::invalid("QUALITY_LOCK_PLAN_INVALID", "Review the Quality owner lock plan.")
}

fn plan_origin(headers: &HeaderMap, target: &QualityHttpTarget) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)?.is_some_and(|value| value != target.origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}

fn plan_json(headers: &HeaderMap) -> bool {
    unique_header(headers, header::CONTENT_TYPE)
        .ok()
        .flatten()
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        })
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "QUALITY_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                BusinessError::invalid("QUALITY_REQUEST_INVALID", "Use a valid request header.")
            })
        })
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
            })
    })
}

pub fn quality_router(targets: Vec<QualityHttpTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.company_id.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company_id.clone(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "QUALITY_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/quality",
            get(read_workspace).post(create_hold),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/{id}",
            get(read_detail),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/{id}/cancel",
            post(cancel),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/{id}/acknowledge",
            post(acknowledge_alert),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/{id}/cancellations",
            get(read_history),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/alerts",
            get(read_alert_queue),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/{id}/detail-core",
            get(read_detail_core),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/read-plan",
            get(public_write_only_read).post(read_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/lock-plan",
            get(public_write_only_read).post(lock_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/specifications",
            get(public_write_only_read).post(save_spec),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/specifications/{id}",
            post(transition_spec),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/{id}/inspect",
            post(inspect),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/{id}/release",
            post(release),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/quality/{id}/disposition",
            post(disposition_command),
        )
        .with_state(Arc::new(QualityHttpState {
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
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
    state: &'a QualityHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a QualityHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let requested = unique_header(
        headers,
        HeaderName::from_static("x-erpx-context-company"),
    )?;
    if let Some(company) = requested {
        if let Some(target) =
            state
                .targets
                .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
        {
            return Ok(target);
        }
    }
    let mut candidates = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h == host && s == slug);
    let (_, target) = candidates.next().ok_or_else(missing)?;
    if candidates.next().is_some() {
        return Err(if requested.is_some() {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            )
        } else {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )
        });
    }
    Ok(target)
}

/// Exact POST handler for the mounted owner read-plan route. It resolves a
/// closed Quality read kind and the caller's positional values to one fixed
/// statement; no SQL is accepted from the wire and the caller executes the
/// returned statement on its own already-open unit.
async fn read_plan(
    State(state): State<Arc<QualityHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(read_plan_invalid()),
    };
    let result = async {
        let target = target(&state, &parts.headers, &slug)?;
        plan_origin(&parts.headers, target)?;
        if !plan_json(&parts.headers) {
            return Err(read_plan_invalid());
        }
        if parts.uri.query().is_some_and(|value| !value.is_empty()) {
            return Err(read_plan_invalid());
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| read_plan_invalid())?;
        let kind = value
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(read_plan_invalid)?
            .to_owned();
        if kind.chars().count() > 120 {
            return Err(read_plan_invalid());
        }
        let values = value
            .get("values")
            .and_then(Value::as_array)
            .ok_or_else(read_plan_invalid)?;
        if values.len() > 64 {
            return Err(read_plan_invalid());
        }
        let plan = crate::adapters::native_quality_read_sql::read_plan_statement(&kind)
            .ok_or_else(read_plan_invalid)?;
        if values.len() != plan.bind_count {
            return Err(read_plan_invalid());
        }
        let values = values.clone();
        Ok(json!({"statements": [{"sql": plan.sql, "values": values}]}))
    }
    .await;
    match result {
        Ok(data) => bounded(json!({"data": data})),
        Err(error) => error_response(error),
    }
}

/// Exact POST handler for the mounted owner lock-plan route. It resolves a
/// closed Quality lock kind to one fixed statement; values are rejected because
/// every owner lock is bind-free, and the caller batches the statement on its
/// own already-open unit.
async fn lock_plan(
    State(state): State<Arc<QualityHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(lock_plan_invalid()),
    };
    let result = async {
        let target = target(&state, &parts.headers, &slug)?;
        plan_origin(&parts.headers, target)?;
        if !plan_json(&parts.headers) {
            return Err(lock_plan_invalid());
        }
        if parts.uri.query().is_some_and(|value| !value.is_empty()) {
            return Err(lock_plan_invalid());
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| lock_plan_invalid())?;
        let kind = value
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(lock_plan_invalid)?
            .to_owned();
        if kind.chars().count() > 120 {
            return Err(lock_plan_invalid());
        }
        let values = value
            .get("values")
            .and_then(Value::as_array)
            .ok_or_else(lock_plan_invalid)?;
        if !values.is_empty() {
            return Err(lock_plan_invalid());
        }
        let sql = crate::adapters::native_quality_lock_sql::lock_plan(&kind)
            .ok_or_else(lock_plan_invalid)?;
        Ok(json!({"statements": [{"sql": sql, "values": []}]}))
    }
    .await;
    match result {
        Ok(data) => bounded(json!({"data": data})),
        Err(error) => error_response(error),
    }
}

fn decision_json(value: QualityDecision) -> Value {
    json!({
        "canInspect": value.can_inspect,
        "canRelease": value.can_release,
        "canCancel": value.can_cancel,
        "canReviewCancellation": value.can_review_cancellation,
        "canDisposition": value.can_disposition,
    })
}

fn hold_json(
    hold: &QualityHold,
    product: &QualityHoldProduct,
    decision: QualityDecision,
    next_action: &str,
) -> Value {
    let mut value = json!({
        "id": hold.id,
        "companyId": hold.company_id,
        "branchId": hold.branch_id,
        "warehouseId": hold.warehouse_id,
        "productId": hold.product_id,
        "lotId": hold.lot_id,
        "reason": hold.reason,
        "dueDate": hold.due_date,
        "status": hold.status.as_str(),
        "createdBy": hold.created_by,
        "lastInspector": hold.last_inspector,
        "lastResult": hold.last_result.map(|result| result.as_str()),
        "releasedBy": hold.released_by,
        "releaseReason": hold.release_reason,
        "releasedAt": hold.released_at,
        "version": hold.version,
        "createdAt": hold.created_at,
        "updatedAt": hold.updated_at,
        "specId": hold.spec_id,
        "specVersion": hold.spec_version,
        "quantityScope": hold.quantity_scope,
        "heldQuantityMilli": hold.held_quantity_milli,
    });
    let rest = json!({
        "sourceType": hold.source_type,
        "sourceId": hold.source_id,
        "cancelRequestedBy": hold.cancel_requested_by,
        "cancelReason": hold.cancel_reason,
        "cancelledBy": hold.cancelled_by,
        "cancelledAt": hold.cancelled_at,
        "dispositionKind": hold.disposition_kind,
        "dispositionReason": hold.disposition_reason,
        "dispositionRequestedBy": hold.disposition_requested_by,
        "dispositionCountId": hold.disposition_count_id,
        "dispositionQuantityMilli": hold.disposition_quantity_milli,
        "disposedBy": hold.disposed_by,
        "disposedAt": hold.disposed_at,
        "inspectionCount": hold.inspection_count,
        "productName": product.product_name,
        "productUnit": product.product_unit,
        "trackingMode": product.tracking_mode,
        "warehouseName": product.warehouse_name,
        "lotCode": product.lot_code,
        "serialNumber": product.serial_number,
        "expiryDate": product.expiry_date,
        "eligibleCount": product.eligible_count,
        "decision": decision_json(decision),
        "nextAction": next_action,
    });
    value
        .as_object_mut()
        .expect("hold object")
        .extend(rest.as_object().expect("hold rest").clone());
    value
}

fn stock_json(value: &QualityStock) -> Value {
    json!({
        "warehouseId": value.warehouse_id,
        "productId": value.product_id,
        "quantityMilli": value.quantity_milli,
        "version": value.version,
        "productName": value.product_name,
        "trackingMode": value.tracking_mode,
        "warehouseName": value.warehouse_name,
    })
}

fn lot_json(value: &QualityLot) -> Value {
    json!({
        "id": value.id,
        "warehouseId": value.warehouse_id,
        "productId": value.product_id,
        "quantityMilli": value.quantity_milli,
        "balanceVersion": value.balance_version,
        "productName": value.product_name,
        "warehouseName": value.warehouse_name,
        "trackingMode": value.tracking_mode,
        "lotCode": value.lot_code,
        "serialNumber": value.serial_number,
        "expiryDate": value.expiry_date,
        "qualityHeld": value.quality_held,
    })
}

fn product_json(value: &QualityProduct) -> Value {
    json!({"id": value.id, "sku": value.sku, "name": value.name})
}

fn specification_json(value: &QualitySpecification) -> Value {
    json!({
        "id": value.id,
        "productId": value.product_id,
        "name": value.name,
        "status": value.status.as_str(),
        "version": value.version,
        "sku": value.sku,
        "productName": value.product_name,
    })
}

fn metric(metric: &QualityMetric, include_bound_aliases: bool) -> Value {
    let mut encoded = json!({
        "id": metric.id,
        "specId": metric.spec_id,
        "code": metric.code,
        "label": metric.label,
        "unit": metric.unit,
        "minimum": metric.minimum,
        "maximum": metric.maximum,
        "ordinal": metric.ordinal,
    });
    if include_bound_aliases {
        encoded["minimumValue"] = json!(metric.minimum);
        encoded["maximumValue"] = json!(metric.maximum);
    }
    encoded
}

#[cfg(test)]
#[test]
fn workspace_metric_preserves_canonical_bounds_and_private_aliases() {
    let row = QualityMetric {
        id: "metric".into(),
        spec_id: Some("spec".into()),
        code: "temperature".into(),
        label: "Temperature".into(),
        unit: "C".into(),
        minimum: Some("2.5".into()),
        maximum: None,
        ordinal: 1,
    };
    let public = metric(&row, false);
    assert_eq!(public["minimum"], "2.5");
    assert!(public["maximum"].is_null());
    assert!(public.get("minimumValue").is_none());
    assert!(public.get("maximumValue").is_none());
    let private = metric(&row, true);
    assert_eq!(private["minimumValue"], public["minimum"]);
    assert_eq!(private.get("maximumValue"), public.get("maximum"));
}

#[test]
fn inspection_attachment_ids_count_unicode_scalars() {
    let key = || CommandKey::new("key-0001").unwrap();
    let at_limit = json!({
        "expectedVersion": 1,
        "result": "pass",
        "evidence": "evidence recorded",
        "attachmentIds": ["ก".repeat(200)],
    });
    assert!(parse_inspection(&at_limit, "hold-1", key()).is_ok());
    let over_limit = json!({
        "expectedVersion": 1,
        "result": "pass",
        "evidence": "evidence recorded",
        "attachmentIds": ["ก".repeat(201)],
    });
    assert!(parse_inspection(&over_limit, "hold-1", key()).is_err());
}

#[cfg(test)]
struct PlanProbe {
    seen: Arc<std::sync::Mutex<Vec<String>>>,
}

#[cfg(test)]
impl QualityHttpBackend for PlanProbe {
    fn read<'a>(
        &'a self,
        _request: QualityHttpReadRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityHttpReadReply> {
        Box::pin(async move { Err(missing()) })
    }
    fn cancel<'a>(
        &'a self,
        _request: QualityHttpCommandRequest<'a>,
    ) -> QualityHttpFuture<'a, QualityCancellationReceipt> {
        Box::pin(async move { Err(missing()) })
    }
    fn execute_read_plan<'a>(
        &'a self,
        request: QualityHttpPlanRequest<'a>,
    ) -> QualityHttpFuture<'a, Option<Vec<Value>>> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "read:{}:{}:{}:{}",
                request.host,
                request.holding_slug,
                request.kind,
                serde_json::to_string(request.values).unwrap()
            ));
            Ok(Some(vec![json!({"id": "hold-1", "version": 2})]))
        })
    }
    fn execute_lock_plan<'a>(
        &'a self,
        request: QualityHttpPlanRequest<'a>,
    ) -> QualityHttpFuture<'a, Option<()>> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "lock:{}:{}:{}",
                request.host,
                request.holding_slug,
                request.kind
            ));
            Ok(Some(()))
        })
    }
}

#[cfg(test)]
async fn plan_http(
    addr: std::net::SocketAddr,
    raw: String,
) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes);
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
    )
}

#[cfg(test)]
fn plan_target() -> (Router, Arc<std::sync::Mutex<Vec<String>>>) {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let router = quality_router(vec![QualityHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        company_id: "acme-co".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(PlanProbe {
            seen: seen.clone(),
        }),
    }])
    .unwrap();
    (router, seen)
}

#[cfg(test)]
#[tokio::test]
async fn read_and_lock_plan_routes_return_planned_statements() {
    let (router, seen) = plan_target();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ =
            erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
    });
    let read_body = r#"{"kind":"quality_rd_legacy_attachment_scope","values":["hold-1"]}"#;
    let read = plan_http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/quality/read-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{read_body}",
            read_body.len()
        ),
    )
    .await;
    assert_eq!(read.0, 200);
    let expected_sql = crate::adapters::native_quality_read_sql::read_plan_statement(
        "quality_rd_legacy_attachment_scope",
    )
    .unwrap()
    .sql;
    assert_eq!(
        read.1["data"]["statements"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(read.1["data"]["statements"][0]["sql"], expected_sql);
    assert_eq!(read.1["data"]["statements"][0]["values"], json!(["hold-1"]));
    assert!(read.1["data"].get("rows").is_none());
    assert!(seen.lock().unwrap().is_empty());
    let lock_body = r#"{"kind":"quality_lock_supply_obligations","values":[]}"#;
    let lock = plan_http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/quality/lock-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{lock_body}",
            lock_body.len()
        ),
    )
    .await;
    assert_eq!(lock.0, 200);
    let lock_sql = crate::adapters::native_quality_lock_sql::lock_plan(
        "quality_lock_supply_obligations",
    )
    .unwrap();
    assert_eq!(
        lock.1["data"]["statements"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(lock.1["data"]["statements"][0]["sql"], lock_sql);
    assert!(lock_sql.contains("LOCK TABLE"));
    assert_eq!(
        lock.1["data"]["statements"][0]["values"],
        serde_json::Value::Array(Vec::new())
    );
    let missing_target = plan_http(
        addr,
        format!(
            "POST /api/v1/holdings/other/quality/read-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{read_body}",
            read_body.len()
        ),
    )
    .await;
    assert_eq!(missing_target.0, 404);
    let unknown_kind = r#"{"kind":"quality_rd_missing","values":[]}"#;
    let unknown = plan_http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/quality/read-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{unknown_kind}",
            unknown_kind.len()
        ),
    )
    .await;
    assert_eq!(unknown.0, 422);
    assert!(seen.lock().unwrap().is_empty());
    let bad_origin = plan_http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/quality/read-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{read_body}",
            read_body.len()
        ),
    )
    .await;
    assert_eq!(bad_origin.0, 403);
    let write_body = r#"{"kind":"quality_rd_customer_return_hold_insert","values":[]}"#;
    let write_kind = plan_http(
        addr,
        format!(
            "POST /api/v1/holdings/acme/quality/read-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{write_body}",
            write_body.len()
        ),
    )
    .await;
    assert_eq!(write_kind.0, 422);
    assert!(seen.lock().unwrap().is_empty());
    let _ = server.abort();
}

#[cfg(test)]
#[tokio::test]
async fn company_keyed_targets_resolve_exact_and_deny_ambiguity() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let target = |company: &str, origin: &str| QualityHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        company_id: company.into(),
        origin: origin.into(),
        backend: Arc::new(PlanProbe {
            seen: seen.clone(),
        }),
    };
    let duplicate = match quality_router(vec![
        target("acme-co", "https://acme.example.test"),
        target("acme-co", "https://acme.example.test"),
    ]) {
        Ok(_) => panic!("duplicate company target must be rejected"),
        Err(error) => error,
    };
    assert_eq!(duplicate.code, "QUALITY_CONFIGURATION_INVALID");
    let empty_company = match quality_router(vec![target("", "https://acme.example.test")]) {
        Ok(_) => panic!("empty company target must be rejected"),
        Err(error) => error,
    };
    assert_eq!(empty_company.code, "QUALITY_CONFIGURATION_INVALID");
    let router = quality_router(vec![
        target("acme-co", "https://acme.example.test"),
        target("beacon-co", "https://beacon.example.test"),
    ])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ =
            erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
    });
    let body = r#"{"kind":"quality_rd_legacy_attachment_scope","values":["hold-1"]}"#;
    let raw = |company: Option<&str>, origin: &str| {
        let company = company.map_or_else(String::new, |value| {
            format!("x-erpx-context-company: {value}\r\n")
        });
        format!(
            "POST /api/v1/holdings/acme/quality/read-plan HTTP/1.1\r\nHost: acme.example.test\r\n{company}Origin: {origin}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    };
    let beacon = plan_http(addr, raw(Some("beacon-co"), "https://beacon.example.test")).await;
    assert_eq!(beacon.0, 200);
    let acme = plan_http(addr, raw(Some("acme-co"), "https://acme.example.test")).await;
    assert_eq!(acme.0, 200);
    let wrong_origin = plan_http(addr, raw(Some("beacon-co"), "https://acme.example.test")).await;
    assert_eq!(wrong_origin.0, 403);
    assert_eq!(wrong_origin.1["error"]["code"], "ORIGIN_FORBIDDEN");
    let unselected = plan_http(addr, raw(None, "https://acme.example.test")).await;
    assert_eq!(unselected.0, 409);
    assert_eq!(unselected.1["error"]["code"], "WORK_COMPANY_REQUIRED");
    let changed = plan_http(addr, raw(Some("unknown-co"), "https://acme.example.test")).await;
    assert_eq!(changed.0, 409);
    assert_eq!(changed.1["error"]["code"], "WORK_CONTEXT_CHANGED");
    let _ = server.abort();
}

fn inspection(row: &QualityInspection) -> Value {
    json!({
        "id": row.id,
        "holdId": row.hold_id,
        "reviewedVersion": row.reviewed_version,
        "result": row.result.as_str(),
        "evidence": row.evidence,
        "inspectedBy": row.inspected_by,
        "createdAt": row.created_at,
        "specId": row.spec_id,
        "specVersion": row.spec_version,
    })
}

fn measurement(row: &QualityMeasurement) -> Value {
    json!({
        "id": row.id,
        "inspectionId": row.inspection_id,
        "metricId": row.metric_id,
        "code": row.code,
        "label": row.label,
        "unit": row.unit,
        "minimum": row.minimum,
        "maximum": row.maximum,
        "measuredValue": row.measured_value,
        "passed": row.passed,
        "ordinal": row.ordinal,
    })
}

fn cancellation(row: &QualityCancellation) -> Value {
    json!({
        "id": row.id,
        "holdId": row.hold_id,
        "version": row.version,
        "action": row.action.as_str(),
        "reason": row.reason,
        "actorId": row.actor_id,
        "createdAt": row.created_at,
    })
}

fn disposition(row: &QualityDisposition) -> Value {
    json!({
        "id": row.id,
        "holdId": row.hold_id,
        "countId": row.count_id,
        "action": row.action,
        "actorId": row.actor_id,
        "reviewedVersion": row.reviewed_version,
        "reason": row.reason,
        "createdAt": row.created_at,
    })
}

fn alert(row: &QualityAlert) -> Value {
    json!({
        "id": row.id,
        "holdId": row.hold_id,
        "phase": row.phase,
        "sourceVersion": row.source_version,
        "dueDate": row.due_date,
        "detectedAt": row.detected_at,
        "version": row.version,
        "acknowledgedBy": row.acknowledged_by,
        "acknowledgedAt": row.acknowledged_at,
        "reason": row.reason,
    })
}

/// Exact retained snake-case field names and value types of the Quality
/// workspace escalation row. No field is dropped or reshaped.
fn alert_queue_row(row: &QualityAlertRow) -> Value {
    json!({
        "id": row.id,
        "hold_id": row.hold_id,
        "phase": row.phase.as_str(),
        "source_version": row.source_version,
        "hold_version": row.hold_version,
        "due_date": row.due_date,
        "detected_at": row.detected_at,
        "version": row.version,
        "acknowledged_by": row.acknowledged_by,
        "acknowledged_at": row.acknowledged_at,
        "reason": row.reason,
        "company_id": row.company_id,
        "branch_id": row.branch_id,
        "status": row.status,
        "product_name": row.product_name,
        "warehouse_name": row.warehouse_name,
        "can_ack": row.can_ack,
        "recipients": row.recipients,
    })
}

fn workspace(value: &QualityWorkspace, public_transport: bool) -> Value {
    json!({
        "data": {
            "holds": value.holds.iter().map(|row| hold_json(&row.hold, &row.product, row.decision, row.next_action)).collect::<Vec<_>>(),
            "stock": value.stock.iter().map(stock_json).collect::<Vec<_>>(),
            "lots": value.lots.iter().map(lot_json).collect::<Vec<_>>(),
            "products": value.products.iter().map(product_json).collect::<Vec<_>>(),
            "specifications": value.specifications.iter().map(specification_json).collect::<Vec<_>>(),
            "specMetrics": value.specification_metrics.iter().map(|row| metric(row, !public_transport)).collect::<Vec<_>>(),
            "canHold": value.can_hold,
            "canManageSpecs": value.can_manage_specs,
        }
    })
}

fn detail(value: &QualityDetail, public_transport: bool) -> Value {
    json!({
        "data": {
            "hold": hold_json(&value.hold.hold, &value.hold.product, value.hold.decision, value.hold.next_action),
            "inspections": value.inspections.iter().map(inspection).collect::<Vec<_>>(),
            "measurements": value.measurements.iter().map(measurement).collect::<Vec<_>>(),
            "cancellations": value.cancellations.iter().map(cancellation).collect::<Vec<_>>(),
            "dispositions": value.dispositions.iter().map(disposition).collect::<Vec<_>>(),
            "specMetrics": value.spec_metrics.iter().map(|row| metric(row, !public_transport)).collect::<Vec<_>>(),
            "alerts": value.alerts.iter().map(alert).collect::<Vec<_>>(),
        }
    })
}

pub(crate) fn detail_core(value: &QualityDetailCore) -> Value {
    json!({"data": {
        "hold": hold_json(&value.hold.hold, &value.hold.product, value.hold.decision, value.hold.next_action),
        "inspections": value.inspections.iter().map(inspection).collect::<Vec<_>>(),
        "measurements": value.measurements.iter().map(measurement).collect::<Vec<_>>(),
        "dispositions": value.dispositions.iter().map(disposition).collect::<Vec<_>>(),
        "specMetrics": value.spec_metrics.iter().map(|row| metric(row, true)).collect::<Vec<_>>(),
        "alerts": value.alerts.iter().map(alert).collect::<Vec<_>>(),
        "cancellationHistory": "paged",
    }})
}

fn receipt_json(value: &QualityCancellationReceipt) -> Value {
    json!({
        "data": {
            "id": value.id,
            "holdId": value.hold_id,
            "cancellationId": value.cancellation_id,
            "status": value.status.as_str(),
            "version": value.version,
        }
    })
}

fn alert_acknowledgement_receipt_json(value: &QualityAlertAcknowledgementReceipt) -> Value {
    json!({
        "data": {
            "id": value.id,
            "version": value.version,
            "acknowledgedBy": value.acknowledged_by,
        }
    })
}

fn spec_receipt_json(value: &QualitySpecReceipt) -> Value {
    json!({
        "data": {
            "id": value.id,
            "status": value.status.as_str(),
            "version": value.version,
        }
    })
}

fn hold_receipt_json(value: &QualityHoldReceipt) -> Value {
    json!({
        "data": {
            "id": value.id,
            "status": value.status.as_str(),
            "version": value.version,
        }
    })
}

fn inspection_receipt_json(value: &QualityInspectionReceipt) -> Value {
    json!({
        "data": {
            "id": value.id,
            "status": value.status.as_str(),
            "result": value.result.as_str(),
            "version": value.version,
        }
    })
}

fn release_receipt_json(value: &QualityReleaseReceipt) -> Value {
    json!({
        "data": {
            "id": value.id,
            "status": value.status.as_str(),
            "version": value.version,
        }
    })
}

fn disposition_receipt_json(value: &QualityDispositionReceipt) -> Value {
    json!({
        "data": {
            "id": value.id,
            "status": value.status.as_str(),
            "version": value.version,
            "countId": value.count_id,
        }
    })
}

fn command_object(value: &Value) -> Result<&serde_json::Map<String, Value>, BusinessError> {
    value.as_object().ok_or_else(malformed)
}

fn command_text<'a>(
    object: &'a serde_json::Map<String, Value>,
    name: &str,
) -> Result<&'a str, BusinessError> {
    object
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(malformed)
}

pub fn parse_spec_save(
    value: &Value,
    id: Option<&str>,
    command_key: CommandKey,
) -> Result<QualitySpecCommand, BusinessError> {
    let object = command_object(value)?;
    let product_id = RecordId::new(command_text(object, "productId")?)?;
    let name = command_text(object, "name")?.to_owned();
    let expected_version = object
        .get("expectedVersion")
        .map(|value| {
            json_integer(value, 1).ok_or_else(|| {
                BusinessError::invalid(
                    "VERSION_REQUIRED",
                    "Refresh the draft specification before editing.",
                )
            })
        })
        .transpose()?;
    let metrics = object
        .get("metrics")
        .and_then(Value::as_array)
        .filter(|metrics| !metrics.is_empty() && metrics.len() <= 50)
        .ok_or_else(|| {
            BusinessError::invalid(
                "QUALITY_METRICS_REQUIRED",
                "Add between one and fifty measurements.",
            )
        })?;
    let metrics = metrics
        .iter()
        .map(|value| {
            let object = command_object(value)?;
            Ok(QualitySpecMetricInput {
                code: command_text(object, "code")?.to_owned(),
                label: command_text(object, "label")?.to_owned(),
                unit: command_text(object, "unit")?.to_owned(),
                minimum: Some(command_text(object, "minimum")?.to_owned()),
                maximum: Some(command_text(object, "maximum")?.to_owned()),
            })
        })
        .collect::<Result<Vec<_>, BusinessError>>()?;
    normalize_quality_spec_save(QualitySpecCommand {
        key: command_key,
        id: id.map(RecordId::new).transpose()?,
        input: QualitySpecInput {
            product_id,
            name,
            expected_version,
            metrics,
        },
    })
}

pub fn parse_spec_action(
    value: &Value,
    id: &str,
    command_key: CommandKey,
) -> Result<QualitySpecActionCommand, BusinessError> {
    let object = command_object(value)?;
    let expected_version = json_integer(
        object.get("expectedVersion").ok_or_else(|| {
            BusinessError::invalid(
                "VERSION_REQUIRED",
                "Refresh the draft specification before editing.",
            )
        })?,
        1,
    )
    .ok_or_else(|| {
        BusinessError::invalid(
            "VERSION_REQUIRED",
            "Refresh the draft specification before editing.",
        )
    })?;
    let action = object
        .get("action")
        .and_then(Value::as_str)
        .and_then(QualitySpecAction::parse)
        .ok_or_else(|| {
            BusinessError::invalid(
                "QUALITY_SPEC_ACTION",
                "Choose whether to activate or cancel the draft specification.",
            )
        })?;
    let reason = command_text(object, "reason")?.to_owned();
    normalize_quality_spec_action(QualitySpecActionCommand {
        key: command_key,
        id: RecordId::new(id)?,
        expected_version,
        action,
        reason,
    })
}

pub fn parse_inspection(
    value: &Value,
    hold_id: &str,
    command_key: CommandKey,
) -> Result<QualityInspectionCommand, BusinessError> {
    let object = command_object(value)?;
    let expected_version = json_integer(
        object.get("expectedVersion").ok_or_else(|| {
            BusinessError::invalid(
                "VERSION_REQUIRED",
                "Refresh the quality hold before inspecting.",
            )
        })?,
        1,
    )
    .ok_or_else(|| {
        BusinessError::invalid(
            "VERSION_REQUIRED",
            "Refresh the quality hold before inspecting.",
        )
    })?;
    let result = object
        .get("result")
        .map(|value| {
            value
                .as_str()
                .and_then(InspectionResult::parse)
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "QUALITY_RESULT_REQUIRED",
                        "Choose pass or fail for a hold without a structured specification.",
                    )
                })
        })
        .transpose()?;
    let evidence = command_text(object, "evidence")?.to_owned();
    let measurements = object
        .get("measurements")
        .map(|value| {
            value
                .as_array()
                .filter(|rows| rows.len() <= 100)
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "QUALITY_MEASUREMENTS_REQUIRED",
                        "Record one value for every measurement in the held specification.",
                    )
                })
        })
        .transpose()?
        .map(|rows| {
            rows.iter()
                .map(|value| {
                    let object = command_object(value)?;
                    Ok(crate::domain::quality::MeasurementInput {
                        metric_id: command_text(object, "metricId")?.to_owned(),
                        value: command_text(object, "value")?.to_owned(),
                    })
                })
                .collect::<Result<Vec<_>, BusinessError>>()
        })
        .transpose()?
        .unwrap_or_default();
    let list = |name: &str| -> Result<Vec<String>, BusinessError> {
        object
            .get(name)
            .map(|value| {
                value
                    .as_array()
                    .filter(|rows| rows.len() <= 10)
                    .ok_or_else(malformed)?
                    .iter()
                    .map(|value| {
                        value
                            .as_str()
                            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                            .map(str::to_owned)
                            .ok_or_else(malformed)
                    })
                    .collect::<Result<Vec<_>, BusinessError>>()
            })
            .transpose()
            .map(Option::unwrap_or_default)
    };
    normalize_quality_inspection(QualityInspectionCommand {
        key: command_key,
        hold_id: RecordId::new(hold_id)?,
        expected_version,
        result,
        evidence,
        measurements,
        attachment_ids: list("attachmentIds")?,
        attachment_set_ids: list("attachmentSetIds")?,
    })
}

async fn read_workspace(
    State(state): State<Arc<QualityHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    // The former Next relay emitted the canonical bounds without the aliases
    // retained on private owner reads.
    let public_transport = request.headers().get("x-erpx-api-transport")
        .is_some_and(|value| value == "public");
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        target
            .backend
            .read(QualityHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
                id: None,
            })
            .await
    }
    .await;
    match result {
        Ok(QualityHttpReadReply::Workspace(data)) => bounded(workspace(&data, public_transport)),
        Ok(QualityHttpReadReply::Detail(_)) => error_response(missing()),
        Err(error) => error_response(error),
    }
}

async fn read_detail(
    State(state): State<Arc<QualityHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    // The former Next relay emitted the canonical bounds without the aliases
    // retained on private owner reads.
    let public_transport = request.headers().get("x-erpx-api-transport")
        .is_some_and(|value| value == "public");
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let id = RecordId::new(id)?;
        target
            .backend
            .read(QualityHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
                id: Some(id.as_str()),
            })
            .await
    }
    .await;
    match result {
        Ok(QualityHttpReadReply::Detail(data)) => bounded(detail(&data, public_transport)),
        Ok(QualityHttpReadReply::Workspace(_)) => error_response(missing()),
        Err(error) => error_response(error),
    }
}

/// Parse only after selected Account/Company authorization. A cursor is a
/// comparison input, never authority; duplicate or unknown keys are rejected.
pub fn parse_quality_history_query(
    raw: Option<&str>,
) -> Result<QualityHistoryCursor, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "QUALITY_HISTORY_CURSOR_INVALID",
            "Reload Quality cancellation history.",
        )
    };
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        return Ok(QualityHistoryCursor {
            before: None,
            head: None,
            revision: None,
        });
    };
    if raw.chars().count() > 256 {
        return Err(invalid());
    }
    let mut values = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
        if !matches!(key.as_ref(), "before" | "head" | "revision")
            || values
                .insert(key.into_owned(), value.into_owned())
                .is_some()
        {
            return Err(invalid());
        }
    }
    if values.len() != 3 {
        return Err(invalid());
    }
    let number = |name: &str| -> Result<i64, BusinessError> {
        let value = values.get(name).ok_or_else(invalid)?;
        let number = value.parse::<i64>().map_err(|_| invalid())?;
        if number.to_string() != *value
            || !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&number)
            || (name == "head" && number < 1)
        {
            return Err(invalid());
        }
        Ok(number)
    };
    let revision = values.get("revision").ok_or_else(invalid)?;
    if revision.chars().count() != 69
        || !revision.starts_with("qch1:")
        || !revision[5..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(invalid());
    }
    Ok(QualityHistoryCursor {
        before: Some(number("before")?),
        head: Some(number("head")?),
        revision: Some(revision.clone()),
    })
}

async fn read_history(
    State(state): State<Arc<QualityHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let public_transport = request
        .headers()
        .get("x-erpx-api-transport")
        .is_some_and(|value| value == "public");
    let has_cursor = request
        .uri()
        .query()
        .is_some_and(|raw| {
            let empty_public_query =
                public_transport && raw.chars().count() <= 256 && raw.bytes().all(|byte| byte == b'&');
            !raw.is_empty() && !empty_public_query
        });
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let id = RecordId::new(id)?;
        target
            .backend
            .history(QualityHttpHistoryRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
                id: id.as_str(),
                raw_query: request
                    .uri()
                    .query()
                    .filter(|_| !public_transport || has_cursor),
            })
            .await
    }
    .await;
    match result {
        // The previous public reader rejects an empty continuation page.
        Ok(page) if public_transport && has_cursor && page.items.is_empty() => {
            error_response(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_QUALITY_RESPONSE_INVALID",
                "The native Quality reader is unavailable.",
            ))
        }
        Ok(page) => bounded(json!({"data": {
            "items": page.items.iter().map(cancellation).collect::<Vec<_>>(),
            "nextBefore": page.next_before,
            "headVersion": page.head_version,
            "historyRevision": page.history_revision,
        }})),
        Err(error) => error_response(error),
    }
}

fn from_public_gateway(request: &Request) -> bool {
    request
        .headers()
        .get("x-erpx-api-transport")
        .is_some_and(|value| value == "public")
}

async fn public_write_only_read(
    State(state): State<Arc<QualityHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    if !from_public_gateway(&request) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    if let Err(error) = target(&state, request.headers(), &slug) {
        return error_response(error);
    }
    let mut response = bounded(json!({"error": {
        "code": "NATIVE_QUALITY_UNAVAILABLE",
        "message": "The native Quality request could not be completed."
    }}));
    *response.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
    response
}

async fn read_alert_queue(
    State(state): State<Arc<QualityHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if from_public_gateway(&request) {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_QUALITY_RESPONSE_INVALID",
                "The native Quality reader is unavailable.",
            ));
        }
        target
            .backend
            .alert_queue(QualityHttpAlertQueueRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
            })
            .await
    }
    .await;
    match result {
        Ok(rows) => bounded(json!({"data": {
            "items": rows.iter().map(alert_queue_row).collect::<Vec<_>>(),
        }})),
        Err(error) => error_response(error),
    }
}

async fn read_detail_core(
    State(state): State<Arc<QualityHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let id = RecordId::new(id)?;
        target
            .backend
            .detail_core(QualityHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
                id: Some(id.as_str()),
            })
            .await
    }
    .await;
    match result {
        Ok(core) => bounded(detail_core(&core)),
        Err(error) => error_response(error),
    }
}

fn strict_keys(
    object: &serde_json::Map<String, Value>,
    allowed: &[&str],
    code: &'static str,
    message: &'static str,
) -> Result<(), BusinessError> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(BusinessError::invalid(code, message));
    }
    Ok(())
}

fn required_version(
    object: &serde_json::Map<String, Value>,
    code: &'static str,
    message: &'static str,
) -> Result<i64, BusinessError> {
    object
        .get("expectedVersion")
        .and_then(|value| json_integer(value, 1))
        .ok_or_else(|| BusinessError::invalid(code, message))
}

pub fn parse_hold_create(
    value: &Value,
    command_key: CommandKey,
) -> Result<QualityHoldCommand, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "QUALITY_HOLD_REQUIRED",
            "Review the selected stock, expected versions, due date and hold reason.",
        )
    };
    let object = value.as_object().ok_or_else(invalid)?;
    strict_keys(
        object,
        &[
            "warehouseId",
            "productId",
            "lotId",
            "expectedStockVersion",
            "expectedLotVersion",
            "dueDate",
            "reason",
        ],
        "QUALITY_HOLD_REQUIRED",
        "Review the selected stock, expected versions, due date and hold reason.",
    )?;
    let warehouse_id = RecordId::new(command_text(object, "warehouseId")?)?;
    let product_id = RecordId::new(command_text(object, "productId")?)?;
    let lot_id = object
        .get("lotId")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .filter(|value| !value.is_empty())
                .ok_or_else(invalid)
                .and_then(RecordId::new)
        })
        .transpose()?;
    let expected_stock_version = object
        .get("expectedStockVersion")
        .and_then(|value| json_integer(value, 1))
        .ok_or_else(|| {
            BusinessError::invalid(
                "VERSION_REQUIRED",
                "Refresh the stock balance before placing the hold.",
            )
        })?;
    let expected_lot_version = object
        .get("expectedLotVersion")
        .filter(|value| !value.is_null())
        .map(|value| {
            json_integer(value, 1).ok_or_else(|| {
                BusinessError::invalid(
                    "VERSION_REQUIRED",
                    "Refresh the lot or serial balance before placing the hold.",
                )
            })
        })
        .transpose()?;
    let due_date = command_text(object, "dueDate")?.to_owned();
    let reason = command_text(object, "reason")?.to_owned();
    normalize_quality_hold(QualityHoldCommand {
        key: command_key,
        warehouse_id,
        product_id,
        lot_id,
        expected_stock_version,
        expected_lot_version,
        due_date,
        reason,
    })
}

pub fn parse_release(
    value: &Value,
    hold_id: &str,
    command_key: CommandKey,
) -> Result<QualityReleaseCommand, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "QUALITY_RELEASE_REQUIRED",
            "Review the current Quality hold, version and release reason.",
        )
    };
    let object = value.as_object().ok_or_else(invalid)?;
    strict_keys(
        object,
        &["expectedVersion", "reason"],
        "QUALITY_RELEASE_REQUIRED",
        "Review the current Quality hold, version and release reason.",
    )?;
    let expected_version = required_version(
        object,
        "QUALITY_RELEASE_REQUIRED",
        "Refresh the quality hold before releasing.",
    )?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?
        .to_owned();
    normalize_quality_release(QualityReleaseCommand {
        key: command_key,
        hold_id: RecordId::new(hold_id)?,
        expected_version,
        reason,
    })
}

/// Retained alert acknowledgement admission: one positive expected version
/// and the shared trimmed 3..2000 character reason. The alert identifier is the
/// exact route target, never a caller-supplied body value.
pub fn parse_alert_acknowledge(
    value: &Value,
    alert_id: &str,
    command_key: CommandKey,
) -> Result<QualityAlertAcknowledgeCommand, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "QUALITY_ALERT_REQUIRED",
            "Review the current Quality escalation, version and acknowledgement reason.",
        )
    };
    let object = value.as_object().ok_or_else(invalid)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(|value| json_integer(value, 1))
        .ok_or_else(|| {
            BusinessError::invalid(
                "VERSION_REQUIRED",
                "Refresh the Quality escalation before acknowledging.",
            )
        })?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    normalize_quality_alert_acknowledge(QualityAlertAcknowledgeCommand {
        key: command_key,
        alert_id: RecordId::new(alert_id)?,
        expected_version,
        reason: reason.to_owned(),
    })
}

pub fn parse_disposition(
    value: &Value,
    hold_id: &str,
    command_key: CommandKey,
) -> Result<QualityDispositionCommand, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "QUALITY_DISPOSITION_REQUIRED",
            "Review the current Quality hold, quantity, date and scrap reason.",
        )
    };
    let object = value.as_object().ok_or_else(invalid)?;
    strict_keys(
        object,
        &[
            "expectedVersion",
            "attachmentSetIds",
            "dispositionDate",
            "quantity",
            "reason",
        ],
        "QUALITY_DISPOSITION_REQUIRED",
        "Review the current Quality hold, quantity, date and scrap reason.",
    )?;
    let expected_version = required_version(
        object,
        "QUALITY_DISPOSITION_REQUIRED",
        "Refresh the quality hold before requesting disposal.",
    )?;
    let attachment_set_ids = object
        .get("attachmentSetIds")
        .map(|value| {
            value
                .as_array()
                .filter(|rows| rows.len() <= 10)
                .ok_or_else(invalid)?
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                        .map(str::to_owned)
                        .ok_or_else(invalid)
                })
                .collect::<Result<Vec<_>, BusinessError>>()
        })
        .transpose()?
        .unwrap_or_default();
    let disposition_date = object
        .get("dispositionDate")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?
        .to_owned();
    let quantity = object
        .get("quantity")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?
        .to_owned();
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?
        .to_owned();
    normalize_quality_disposition(QualityDispositionCommand {
        key: command_key,
        hold_id: RecordId::new(hold_id)?,
        expected_version,
        attachment_set_ids,
        disposition_date,
        quantity,
        reason,
    })
}

pub fn json_integer(value: &Value, minimum: i64) -> Option<i64> {
    if let Some(integer) = value.as_i64() {
        return (integer >= minimum && integer <= MAX_SAFE_INTEGER).then_some(integer);
    }
    let float = value.as_f64()?;
    (float.is_finite()
        && float.fract() == 0.0
        && float >= minimum as f64
        && float <= MAX_SAFE_INTEGER as f64)
        .then_some(float as i64)
}

pub fn parse_cancellation(
    value: &Value,
    hold_id: &str,
    command_key: CommandKey,
) -> Result<QualityCancellationCommand, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "QUALITY_CANCELLATION_REQUIRED",
            "Review the current Quality hold, action, version and reason.",
        )
    };
    let object = value.as_object().ok_or_else(invalid)?;
    let expected_version =
        json_integer(object.get("expectedVersion").ok_or_else(invalid)?, 1).ok_or_else(invalid)?;
    let action = object
        .get("action")
        .and_then(Value::as_str)
        .and_then(CancellationAction::parse)
        .ok_or_else(invalid)?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let reason = validate_reason(
        reason,
        "QUALITY_CANCELLATION_REASON",
        "Enter a cancellation reason between 3 and 2000 characters.",
    )?;
    Ok(QualityCancellationCommand {
        command_key,
        hold_id: RecordId::new(hold_id)?,
        expected_version,
        action,
        reason,
    })
}

struct ParsedQualityCommand {
    headers: HeaderMap,
    key: CommandKey,
    body: Value,
}

async fn parse_quality_command(
    request: Request,
    target: &QualityHttpTarget,
) -> Result<ParsedQualityCommand, BusinessError> {
    if unique_header(request.headers(), header::ORIGIN)?.is_some_and(|value| value != target.origin)
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let key = unique_header(
        request.headers(),
        HeaderName::from_static("idempotency-key"),
    )?
    .filter(|value| !value.is_empty())
    .ok_or_else(|| BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."))
    .and_then(CommandKey::new)?;
    if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(malformed());
    }
    let headers = request.headers().clone();
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller Quality command."))?;
    let body = serde_json::from_slice::<Value>(&body).map_err(|_| malformed())?;
    Ok(ParsedQualityCommand { headers, key, body })
}

/// The former Next relay parsed a command body as JSON regardless of the
/// incoming media type and surfaced an unparseable body as a generic 500.
/// Public transport keeps that wire behavior; private owner callers keep
/// strict JSON admission.
async fn parse_relay_command(
    mut request: Request,
    target: &QualityHttpTarget,
) -> Result<ParsedQualityCommand, Box<Response>> {
    let public = from_public_gateway(&request);
    if public {
        request.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
    }
    parse_quality_command(request, target)
        .await
        .map_err(|error| {
            Box::new(if public && error.code == "QUALITY_COMMAND_REQUIRED" {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error":{
                        "code":"INTERNAL_ERROR","message":"The request could not be completed."
                    }})),
                )
                    .into_response()
            } else {
                error_response(error)
            })
        })
}

async fn create_hold(
    State(state): State<Arc<QualityHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug).map_err(error_response)?;
        let parsed = parse_relay_command(request, target)
            .await
            .map_err(|error| *error)?;
        let command = parse_hold_create(&parsed.body, parsed.key.clone()).map_err(error_response)?;
        target
            .backend
            .hold_create(QualityHttpHoldCreateRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                body: &parsed.body,
                key: &command.key,
            })
            .await
            .map_err(error_response)
    }
    .await;
    match result {
        Ok(receipt) => bounded(hold_receipt_json(&receipt)),
        Err(response) => response,
    }
}

async fn save_spec(
    State(state): State<Arc<QualityHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug).map_err(error_response)?;
        let parsed = parse_relay_command(request, target)
            .await
            .map_err(|error| *error)?;
        let command =
            parse_spec_save(&parsed.body, None, parsed.key.clone()).map_err(error_response)?;
        target
            .backend
            .save_spec(QualityHttpSaveSpecRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                id: None,
                body: &parsed.body,
                key: &command.key,
            })
            .await
            .map_err(error_response)
    }
    .await;
    match result {
        Ok(receipt) => bounded(spec_receipt_json(&receipt)),
        Err(response) => response,
    }
}

async fn transition_spec(
    State(state): State<Arc<QualityHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug).map_err(error_response)?;
        let parsed = parse_relay_command(request, target)
            .await
            .map_err(|error| *error)?;
        let id = RecordId::new(id).map_err(error_response)?;
        if parsed.body.get("action").is_some() {
            let command = parse_spec_action(&parsed.body, id.as_str(), parsed.key.clone())
                .map_err(error_response)?;
            target
                .backend
                .transition_spec(QualityHttpCommandRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &parsed.headers,
                    id: id.as_str(),
                    body: &parsed.body,
                    key: &command.key,
                })
                .await
                .map_err(error_response)
        } else {
            let command =
                parse_spec_save(&parsed.body, Some(id.as_str()), parsed.key.clone())
                    .map_err(error_response)?;
            target
                .backend
                .save_spec(QualityHttpSaveSpecRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &parsed.headers,
                    id: Some(id.as_str()),
                    body: &parsed.body,
                    key: &command.key,
                })
                .await
                .map_err(error_response)
        }
    }
    .await;
    match result {
        Ok(receipt) => bounded(spec_receipt_json(&receipt)),
        Err(response) => response,
    }
}

async fn inspect(
    State(state): State<Arc<QualityHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug).map_err(error_response)?;
        let parsed = parse_relay_command(request, target)
            .await
            .map_err(|error| *error)?;
        let id = RecordId::new(id).map_err(error_response)?;
        let command = parse_inspection(&parsed.body, id.as_str(), parsed.key.clone()).map_err(error_response)?;
        target
            .backend
            .inspect(QualityHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                id: id.as_str(),
                body: &parsed.body,
                key: &command.key,
            })
            .await
            .map_err(error_response)
    }
    .await;
    match result {
        Ok(receipt) => bounded(inspection_receipt_json(&receipt)),
        Err(response) => response,
    }
}

async fn release(
    State(state): State<Arc<QualityHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug).map_err(error_response)?;
        let parsed = parse_relay_command(request, target)
            .await
            .map_err(|error| *error)?;
        let id = RecordId::new(id).map_err(error_response)?;
        let command = parse_release(&parsed.body, id.as_str(), parsed.key.clone()).map_err(error_response)?;
        target
            .backend
            .release(QualityHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                id: id.as_str(),
                body: &parsed.body,
                key: &command.key,
            })
            .await
            .map_err(error_response)
    }
    .await;
    match result {
        Ok(receipt) => bounded(release_receipt_json(&receipt)),
        Err(response) => response,
    }
}

async fn disposition_command(
    State(state): State<Arc<QualityHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug).map_err(error_response)?;
        let parsed = parse_relay_command(request, target)
            .await
            .map_err(|error| *error)?;
        let id = RecordId::new(id).map_err(error_response)?;
        let command = parse_disposition(&parsed.body, id.as_str(), parsed.key.clone()).map_err(error_response)?;
        target
            .backend
            .disposition(QualityHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                id: id.as_str(),
                body: &parsed.body,
                key: &command.key,
            })
            .await
            .map_err(error_response)
    }
    .await;
    match result {
        Ok(receipt) => bounded(disposition_receipt_json(&receipt)),
        Err(response) => response,
    }
}

async fn acknowledge_alert(
    State(state): State<Arc<QualityHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug).map_err(error_response)?;
        let parsed = parse_relay_command(request, target)
            .await
            .map_err(|error| *error)?;
        let id = RecordId::new(id).map_err(error_response)?;
        let command = parse_alert_acknowledge(&parsed.body, id.as_str(), parsed.key.clone())
            .map_err(error_response)?;
        target
            .backend
            .acknowledge(QualityHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                id: id.as_str(),
                body: &parsed.body,
                key: &command.key,
            })
            .await
            .map_err(error_response)
    }
    .await;
    match result {
        Ok(receipt) => bounded(alert_acknowledgement_receipt_json(&receipt)),
        Err(response) => response,
    }
}

async fn cancel(
    State(state): State<Arc<QualityHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug).map_err(error_response)?;
        let parsed = parse_relay_command(request, target)
            .await
            .map_err(|error| *error)?;
        let hold_id = RecordId::new(id).map_err(error_response)?;
        let command = parse_cancellation(&parsed.body, hold_id.as_str(), parsed.key)
            .map_err(error_response)?;
        target
            .backend
            .cancel(QualityHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                id: hold_id.as_str(),
                body: &parsed.body,
                key: &command.command_key,
            })
            .await
            .map_err(error_response)
    }
    .await;
    match result {
        Ok(receipt) => bounded(receipt_json(&receipt)),
        Err(response) => response,
    }
}
