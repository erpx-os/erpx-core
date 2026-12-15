//! Owner-local HTTP ingress for the native Commerce quotation/sales-order
//! read and lifecycle transitions.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key, bounded exact JSON input and business-error mapping. The
//! normal Account session, current Company/branch/department authority,
//! feature/package admission and serializable owner unit remain composition
//! responsibilities supplied through the backend trait.
use crate::adapters::receipt_http::{allowed, optional_date, optional_text, parse_milli};
use crate::domain::fulfillment::ServiceCompletionLineInput;
use crate::domain::order::{
    LINES_LIMIT, OrderAction, OrderKind, ReservationInput, SAVE_LINES_LIMIT,
    SaveOrderInput, SaveOrderLineInput, js_trim, parse_stock_reservation, request_invalid,
    source_invalid, valid_date, valid_handoff_id,
};
use crate::domain::receipt::{
    MAX_SAFE, ReceiptAllocationCommand, ReceiptCommand, ReceiptDisposition, ReceiptLineCommand,
};
use crate::domain::sales_delivery::{
    SalesDeliveryAllocationCommand, SalesDeliveryCommand, SalesDeliveryDisposition,
    SalesDeliveryLineCommand, SalesDeliveryMode,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, get, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;
const DELIVERY_BODY_LIMIT: usize = 256 * 1024;
const DELIVERY_LINES_LIMIT: usize = 20;
const DELIVERY_ALLOCATIONS_LIMIT: usize = 200;
const DELIVERY_REASON_LIMIT: usize = 1_000;

pub type CommerceOrderHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommerceOrderHttpCommand {
    Detail {
        order_id: String,
    },
    Transition {
        order_id: String,
        idempotency_key: String,
        action: OrderAction,
        expected_version: i64,
        reason: Option<String>,
    },
    Save {
        order_id: Option<String>,
        idempotency_key: String,
        input: SaveOrderInput,
    },
    Fulfill {
        order_id: String,
        idempotency_key: String,
        input: ServiceCompletionInput,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceCompletionInput {
    pub date: String,
    pub evidence_note: String,
    pub expected_version: i64,
    pub lines: Vec<ServiceCompletionLineInput>,
}

/// Routing-only kind/state facts for fulfill dispatch (TS orderFacts
/// preflight). Correctness re-validated by each branch backend under lock.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceFulfillFacts {
    pub kind: String,
    pub state: String,
}

pub(crate) fn commerce_fulfill_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_COMMERCE_ORDER_UNAVAILABLE",
        "The native Commerce order service is unavailable.",
    )
}

/// Selection verification required of the composition backend. This is a
/// routing classification only: headers are untrusted, and no Account session,
/// Company membership or authority follows from this value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommerceSelectionOperation {
    RenderedRead,
    Mutation,
}

impl CommerceOrderHttpCommand {
    /// Composition must capture (not resolve) selection headers at ingress,
    /// authenticate the actual session first, and then ask Identity to resolve
    /// the full selected context with the appropriate read/mutation rules.
    pub fn selection_operation(&self) -> CommerceSelectionOperation {
        match self {
            Self::Detail { .. } => CommerceSelectionOperation::RenderedRead,
            Self::Transition { .. } | Self::Save { .. } | Self::Fulfill { .. } => {
                CommerceSelectionOperation::Mutation
            }
        }
    }
}

pub struct CommerceOrderHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: CommerceOrderHttpCommand,
}

impl CommerceOrderHttpRequest<'_> {
    pub fn selection_operation(&self) -> CommerceSelectionOperation {
        self.command.selection_operation()
    }
}

#[derive(Clone, Debug)]
pub struct CommerceOrderHttpResponse {
    /// Owner document or exact `{id,state,version,salesId}` receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

impl CommerceOrderHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({ "data": self.data, "context": self.context })
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The
/// router never mints a session, actor, Company scope, permission or feature
/// admission.
pub trait CommerceOrderHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: CommerceOrderHttpRequest<'a>,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse>;
    fn pending_quotation_count<'a>(
        &'a self,
        _host: &'a str,
        _headers: &'a HeaderMap,
    ) -> CommerceOrderHttpFuture<'a, i64> {
        Box::pin(async { Err(missing()) })
    }

    fn editor_options<'a>(
        &'a self,
        _host: &'a str,
        _headers: &'a HeaderMap,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
        Box::pin(async { Err(missing()) })
    }

    /// `commerce.stock.reserve` successor of TS `changeOrderReservation`.
    /// The default fails closed so an existing backend without the
    /// reservation mount cannot reserve or release stock; composition
    /// overrides this with the session, `inventory.prepare` permission,
    /// scope resolution and the crate reservation service in one unit.
    fn change_reservation<'a>(
        &'a self,
        _request: CommerceOrderReservationHttpRequest<'a>,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
        Box::pin(async { Err(missing()) })
    }

    /// Routing facts for the folded fulfill dispatch. The default fails
    /// closed with the TS unavailable code (not missing()): a backend
    /// without the facts read cannot dispatch goods/mixed fulfill at all.
    /// Composition overrides this with the rendered-read facts query.
    fn fulfill_facts<'a>(
        &'a self,
        _host: &'a str,
        _headers: &'a HeaderMap,
        _order_id: &'a str,
    ) -> CommerceOrderHttpFuture<'a, CommerceFulfillFacts> {
        Box::pin(async { Err(commerce_fulfill_unavailable()) })
    }
}

/// Exact decoded stock-reservation request for
/// `POST …/commerce/orders/{order_id}/reservations` (`commerce.stock.reserve`).
/// The command is built from the bounded body plus the request's
/// Idempotency-Key and order path; composition resolves the session,
/// `inventory.prepare` permission and scope in its override.
pub struct CommerceOrderReservationHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub order_id: String,
    pub idempotency_key: String,
    pub input: ReservationInput,
}

pub struct CommerceOrderHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn CommerceOrderHttpBackend>,
}

/// Exact decoded goods/mixed delivery request. The command is built from the
/// bounded body plus the request's Idempotency-Key and order path; the
/// duplicated identifiers let composition retain transport provenance.
pub struct CommerceSalesDeliveryHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub order_id: String,
    pub idempotency_key: String,
    pub command: SalesDeliveryCommand,
}

/// Composition-owned Account session, scope and owner-unit adapter for the
/// native sales delivery. The router never mints a session, actor, Company
/// scope, permission or feature admission.
pub trait CommerceSalesDeliveryHttpBackend: Send + Sync {
    fn deliver<'a>(
        &'a self,
        request: CommerceSalesDeliveryHttpRequest<'a>,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse>;
}

pub struct CommerceSalesDeliveryHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CommerceSalesDeliveryHttpBackend>,
}

/// Exact decoded purchase-receipt request for the folded fulfill branch.
/// Same ReceiptCommand the goods-receipts route builds (receipt_http parse_receipt).
pub struct CommercePurchaseReceiptHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub order_id: String,
    pub idempotency_key: String,
    pub command: ReceiptCommand,
}

pub trait CommercePurchaseReceiptHttpBackend: Send + Sync {
    fn receive_purchase<'a>(
        &'a self,
        request: CommercePurchaseReceiptHttpRequest<'a>,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse>;
}

pub struct CommercePurchaseReceiptHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CommercePurchaseReceiptHttpBackend>,
}


pub struct CommerceOrderHttpState {
    targets: BTreeMap<(String, String), CommerceOrderHttpTarget>,
    delivery: BTreeMap<(String, String), CommerceSalesDeliveryHttpTarget>,
    receipt: BTreeMap<(String, String), CommercePurchaseReceiptHttpTarget>,
    policy: CommerceOriginPolicy,
}


struct ParsedTarget<'a> {
    target: &'a CommerceOrderHttpTarget,
    host: &'a str,
}

pub(crate) fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub(crate) fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub(crate) fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

pub(crate) fn unique_header<'a>(
    headers: &'a HeaderMap,
    name: &str,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// This is supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommerceOriginPolicy {
    Production,
    NonProduction,
}

pub(crate) fn valid_origin(origin: &str, host: &str, policy: CommerceOriginPolicy) -> bool {
    let Ok(parsed) = url::Url::parse(origin) else {
        return false;
    };
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.origin().ascii_serialization() != origin
        || origin.strip_prefix("https://") != Some(host)
    {
        return false;
    }
    match parsed.port() {
        None => true,
        Some(3443) if policy == CommerceOriginPolicy::NonProduction => parsed
            .host_str()
            .is_some_and(|h| h.ends_with(".erpx.localhost")),
        _ => false,
    }
}

impl CommerceOrderHttpState {
    /// Existing callers default to the strict production policy. Development
    /// local-port exceptions require explicit trusted configuration.
    pub fn new(targets: Vec<CommerceOrderHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, CommerceOriginPolicy::Production)
    }
    pub fn new_with_origin_policy(
        targets: Vec<CommerceOrderHttpTarget>,
        policy: CommerceOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.len() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin, &target.host, policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "COMMERCE_ORDER_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
            delivery: BTreeMap::new(),
            receipt: BTreeMap::new(),
            policy,
        })

    }

    /// Mount the native sales goods/mixed delivery backend on the existing
    /// fulfill route. Existing callers keep the service-completion path; a
    /// goods request fails closed until this backend is provided.
    pub fn with_sales_delivery(
        mut self,
        targets: Vec<CommerceSalesDeliveryHttpTarget>,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.len() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin, &target.host, self.policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "COMMERCE_DELIVERY_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding delivery targets.",
                ));
            }
        }
        self.delivery = configured;
        Ok(self)
    }

    /// Mount the purchase-receipt backend on the existing fulfill route for
    /// purchase goods fulfill. Existing callers keep the sales-delivery
    /// behavior; a purchase goods request fails closed until this backend
    /// is provided.
    pub fn with_purchase_receipt(
        mut self,
        targets: Vec<CommercePurchaseReceiptHttpTarget>,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.len() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin, &target.host, self.policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "COMMERCE_RECEIPT_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding receipt targets.",
                ));
            }
        }
        self.receipt = configured;
        Ok(self)
    }

    fn delivery_target<'a>(
        &'a self,
        host: &str,
        holding_slug: &str,
    ) -> Option<&'a CommerceSalesDeliveryHttpTarget> {
        self.delivery
            .get(&(host.to_owned(), holding_slug.to_owned()))
    }

    fn receipt_target<'a>(
        &'a self,
        host: &str,
        holding_slug: &str,
    ) -> Option<&'a CommercePurchaseReceiptHttpTarget> {
        self.receipt
            .get(&(host.to_owned(), holding_slug.to_owned()))
    }


    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
        let content_type = unique_header(headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        Ok(())
    }

    fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        CommandKey::new(key)
    }

    /// Exact handler used by both the Router and owner tests. Resolves an
    /// allow-listed owner read kind (or one of the four attachment
    /// version-step write kinds, from the separate writes registry) to its
    /// fixed SQL; no SQL is accepted from the wire and the statement is
    /// executed by the caller on its own unit. No write ledger is touched.
    pub fn plan_read(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        let result = (|| {
            if query.is_some_and(|value| !value.is_empty()) {
                return Err(request_invalid());
            }
            let _target = self.target(headers, holding_slug)?;
            let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
            let kind = value
                .get("kind")
                .and_then(Value::as_str)
                .ok_or_else(request_invalid)?;
            let values = value
                .get("values")
                .and_then(Value::as_array)
                .ok_or_else(request_invalid)?;
            if values.len() > 64 {
                return Err(request_invalid());
            }
            // Dynamic built posting-entry kinds substitute the compiled
            // artifact stamp into their templates (fail-closed when unbuilt).
            if kind == crate::adapters::native_commerce_read_sql::RD_POSTING_SETUP_PRODUCT_ENTRY_BUILT
                || kind == crate::adapters::native_commerce_read_sql::RD_SERVICE_PARTS_POSTING_ENTRY_BUILT
            {
                return match crate::adapters::native_commerce_read_sql::plan_commerce_built(
                    kind, values,
                ) {
                    Some((sql, binds)) => Ok(serde_json::json!({
                        "statements": [{ "sql": sql, "values": binds }]
                    })),
                    None => Err(request_invalid()),
                };
            }
            // Dynamic engineering posting-entry kinds assemble from compact
            // literals and the compiled stamp (fail-closed unbuilt).
            if kind == crate::adapters::native_commerce_read_sql::RD_POSTING_SETUP_PRODUCT_ENTRY_ENG
                || kind == crate::adapters::native_commerce_read_sql::RD_SERVICE_PARTS_POSTING_ENTRY_ENG
            {
                return match crate::adapters::native_commerce_read_sql::plan_commerce_eng(
                    kind, values,
                ) {
                    Some((sql, binds)) => Ok(serde_json::json!({
                        "statements": [{ "sql": sql, "values": binds }]
                    })),
                    None => Err(request_invalid()),
                };
            }
            // Reads resolve from the read registry; the four attachment
            // version-step write kinds resolve only from the separate writes
            // registry (Projects precedent). Discrimination is exclusive and
            // an unknown kind or bind-count mismatch fails closed.
            let (sql, bind_count) =
                match crate::adapters::native_commerce_read_sql::read_statement(kind) {
                    Some(statement) => (statement.sql, statement.bind_count),
                    None => match crate::adapters::native_commerce_read_sql::write_statement(kind)
                    {
                        Some(write) => (write.sql, write.bind_count),
                        None => return Err(request_invalid()),
                    },
                };
            if values.len() != bind_count {
                return Err(request_invalid());
            }
            Ok(serde_json::json!({
                "statements": [{ "sql": sql, "values": values }]
            }))
        })();
        match result {
            Ok(data) => bounded(serde_json::json!({ "data": data })),
            Err(error) => error_response(error),
        }
    }

    /// Resolve one allow-listed owner lock kind to its exact statement. Every
    /// lock is bind-free or carries a fixed positional count; no SQL, table or
    /// projection is accepted from the caller.
    pub fn plan_lock(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        let result = (|| {
            if query.is_some_and(|value| !value.is_empty()) {
                return Err(request_invalid());
            }
            let _target = self.target(headers, holding_slug)?;
            let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
            let kind = value
                .get("kind")
                .and_then(Value::as_str)
                .ok_or_else(request_invalid)?;
            let values = value
                .get("values")
                .and_then(Value::as_array)
                .ok_or_else(request_invalid)?;
            if values.len() > 64 {
                return Err(request_invalid());
            }
            let sql = crate::adapters::native_commerce_lock_sql::lock_plan(kind)
                .ok_or_else(request_invalid)?;
            let binds = crate::adapters::native_commerce_lock_sql::lock_plan_bind_count(kind)
                .ok_or_else(request_invalid)?;
            if values.len() != binds {
                return Err(request_invalid());
            }
            Ok(serde_json::json!({
                "statements": [{ "sql": sql, "values": values }]
            }))
        })();
        match result {
            Ok(data) => bounded(serde_json::json!({ "data": data })),
            Err(error) => error_response(error),
        }
    }

    fn order_id(value: &str) -> Result<String, BusinessError> {
        RecordId::new(value)
            .map(|id| id.as_str().to_owned())
            .map_err(|_| request_invalid())
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn detail(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: &str,
        query: Option<&str>,
    ) -> Response {
        match self
            .detail_inner(headers, holding_slug, order_id, query)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn detail_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: &str,
        query: Option<&str>,
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        let order_id = Self::order_id(order_id)?;
        let response = target
            .target
            .backend
            .execute(CommerceOrderHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                command: CommerceOrderHttpCommand::Detail { order_id },
            })
            .await?;
        if !valid_document(&response.data) || !response.context.is_object() {
            return Err(source_invalid());
        }
        Ok(response.value())
    }

    /// Exact POST handler used by both the Router and owner tests.
    pub async fn transition(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .transition_inner(headers, holding_slug, order_id, query, body)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn transition_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        let order_id = Self::order_id(order_id)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let (action, expected_version, reason) = parse_transition(body)?;
        let response = target
            .target
            .backend
            .execute(CommerceOrderHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                command: CommerceOrderHttpCommand::Transition {
                    order_id,
                    idempotency_key: key.as_str().to_owned(),
                    action,
                    expected_version,
                    reason,
                },
            })
            .await?;
        if !valid_receipt(&response.data) || !response.context.is_object() {
            return Err(source_invalid());
        }
        Ok(response.value())
    }

    /// Exact POST handler for draft create/update, used by the Router and
    /// owner tests.
    pub async fn save(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: Option<&str>,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .save_inner(headers, holding_slug, order_id, query, body)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn save_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: Option<&str>,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        let order_id = order_id.map(Self::order_id).transpose()?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let input = parse_save(body)?;
        let response = target
            .target
            .backend
            .execute(CommerceOrderHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                command: CommerceOrderHttpCommand::Save {
                    order_id,
                    idempotency_key: key.as_str().to_owned(),
                    input,
                },
            })
            .await?;
        if !valid_save_receipt(&response.data) || !response.context.is_object() {
            return Err(source_invalid());
        }
        Ok(response.value())
    }

    /// Exact POST handler for `commerce.stock.reserve`, used by the Router
    /// and owner tests.
    pub async fn change_reservation(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .change_reservation_inner(headers, holding_slug, order_id, query, body)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn change_reservation_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        let order_id = Self::order_id(order_id)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
        let input = parse_stock_reservation(&value)?;
        let response = target
            .target
            .backend
            .change_reservation(CommerceOrderReservationHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                order_id,
                idempotency_key: key.as_str().to_owned(),
                input,
            })
            .await?;
        if !valid_save_receipt(&response.data) || !response.context.is_object() {
            return Err(source_invalid());
        }
        Ok(response.value())
    }

    /// Exact POST handler for one native service completion.
    pub async fn fulfill(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .fulfill_inner(headers, holding_slug, order_id, query, body)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn fulfill_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        order_id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        let order_id = Self::order_id(order_id)?;
        if body.len() > DELIVERY_BODY_LIMIT {
            return Err(request_invalid());
        }
        let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
        let mode = value
            .get("completionMode")
            .and_then(Value::as_str)
            .unwrap_or("goods");
        if mode == "service" {
            if body.len() > BODY_LIMIT {
                return Err(request_invalid());
            }
            let input = parse_service_completion(&value)?;
            let response = target
                .target
                .backend
                .execute(CommerceOrderHttpRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    command: CommerceOrderHttpCommand::Fulfill {
                        order_id,
                        idempotency_key: key.as_str().to_owned(),
                        input,
                    },
                })
                .await?;
            if !valid_fulfillment_receipt(&response.data) || !response.context.is_object() {
                return Err(source_invalid());
            }
            return Ok(response.value());
        }
        let order_record = RecordId::new(&order_id).map_err(|_| request_invalid())?;
        let union = parse_fulfill_union(&value)?;
        let facts = match target
            .target
            .backend
            .fulfill_facts(target.host, headers, &order_id)
            .await
        {
            Ok(facts) => facts,
            Err(error) if error.kind == FailureKind::NotFound => {
                return Err(commerce_fulfill_unavailable());
            }
            Err(error) => return Err(error),
        };
        let state_ok = matches!(facts.state.as_str(), "confirmed" | "partially_fulfilled");
        if !state_ok || !matches!(facts.kind.as_str(), "purchase" | "sales") {
            return Err(commerce_fulfill_unavailable());
        }
        if union.mode == SalesDeliveryMode::Goods && facts.kind == "purchase" {
            let command = union_to_receipt_command(union, key, order_record)?;
            let order_id = command.order_id.as_str().to_owned();
            let idempotency_key = command.key.as_str().to_owned();
            let Some(receipt) = self.receipt_target(target.host, &target.target.holding_slug)
            else {
                return Err(commerce_fulfill_unavailable());
            };
            let response = receipt
                .backend
                .receive_purchase(CommercePurchaseReceiptHttpRequest {
                    host: target.host,
                    holding_slug: &receipt.holding_slug,
                    headers,
                    order_id,
                    idempotency_key,
                    command,
                })
                .await?;
            if !valid_fulfillment_receipt(&response.data) || !response.context.is_object() {
                return Err(source_invalid());
            }
            return Ok(response.value());
        }
        if facts.kind != "sales" {
            // Mixed + purchase: TS receipt skipped, sales delivery 503s. Mirror.
            return Err(commerce_fulfill_unavailable());
        }
        let command = union_to_sales_delivery(union, key, order_record)?;
        let order_id = command.order_id.as_str().to_owned();
        let idempotency_key = command.key.as_str().to_owned();
        let Some(delivery) = self.delivery_target(target.host, &target.target.holding_slug) else {
            return Err(sales_delivery_unmounted());
        };
        let response = delivery
            .backend
            .deliver(CommerceSalesDeliveryHttpRequest {
                host: target.host,
                holding_slug: &delivery.holding_slug,
                headers,
                order_id,
                idempotency_key,
                command,
            })
            .await?;
        if !valid_fulfillment_receipt(&response.data) || !response.context.is_object() {
            return Err(source_invalid());
        }
        Ok(response.value())
    }
}

fn valid_document(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        if object.len() != 2 || !object.contains_key("order") || !object.contains_key("lines") {
            return false;
        }
        object.get("order").is_some_and(Value::is_object)
            && object
                .get("lines")
                .and_then(Value::as_array)
                .is_some_and(|rows| {
                    !rows.is_empty()
                        && rows.len() <= LINES_LIMIT
                        && rows.iter().all(Value::is_object)
                })
    })
}

fn valid_receipt(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        if object.len() != 4
            || !object.contains_key("id")
            || !object.contains_key("state")
            || !object.contains_key("version")
            || !object.contains_key("salesId")
        {
            return false;
        }
        let id = object.get("id").and_then(Value::as_str);
        let state = object.get("state").and_then(Value::as_str);
        let version = object.get("version").and_then(Value::as_i64);
        let sales_ok = match object.get("salesId") {
            Some(Value::Null) => true,
            Some(Value::String(value)) => !value.is_empty() && value.len() <= 200,
            _ => false,
        };
        id.is_some_and(|value| !value.is_empty() && value.len() <= 200)
            && state.is_some_and(|value| {
                matches!(
                    value,
                    "draft"
                        | "submitted"
                        | "confirmed"
                        | "partially_fulfilled"
                        | "fulfilled"
                        | "converted"
                        | "cancelled"
                )
            })
            && version.is_some_and(|value| value >= 1)
            && sales_ok
    })
}

fn parse_transition(body: &[u8]) -> Result<(OrderAction, i64, Option<String>), BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    if !(object.len() == 2 || object.len() == 3)
        || !object.contains_key("action")
        || !object.contains_key("expectedVersion")
        || (object.len() == 3 && !object.contains_key("reason"))
    {
        return Err(request_invalid());
    }
    let action = object
        .get("action")
        .and_then(Value::as_str)
        .and_then(OrderAction::parse)
        .ok_or_else(request_invalid)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .ok_or_else(request_invalid)?;
    let reason = match object.get("reason") {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        _ => return Err(request_invalid()),
    };
    Ok((action, expected_version, reason))
}

fn valid_save_receipt(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        if object.len() != 2 || !object.contains_key("id") || !object.contains_key("version") {
            return false;
        }
        object
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty() && value.len() <= 200)
            && object
                .get("version")
                .and_then(Value::as_i64)
                .is_some_and(|value| (1..=9_007_199_254_740_991).contains(&value))
    })
}

fn parse_service_completion(value: &Value) -> Result<ServiceCompletionInput, BusinessError> {
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    const KEYS: [&str; 7] = [
        "completionMode",
        "expectedVersion",
        "date",
        "evidenceNote",
        "lines",
        "attachmentSetIds",
        "evidenceIds",
    ];
    if object.keys().any(|key| !KEYS.contains(&key.as_str()))
        || object.get("completionMode").and_then(Value::as_str) != Some("service")
    {
        return Err(request_invalid());
    }
    evidence_id_list(object, "attachmentSetIds")?;
    evidence_id_list(object, "evidenceIds")?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|value| (1..=9_007_199_254_740_991).contains(value))
        .ok_or_else(request_invalid)?;
    let date = object
        .get("date")
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?
        .to_owned();
    let evidence_note = object
        .get("evidenceNote")
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?
        .to_owned();
    let Some(lines) = object.get("lines").and_then(Value::as_array) else {
        return Err(request_invalid());
    };
    if lines.is_empty() || lines.len() > 20 {
        return Err(request_invalid());
    }
    let mut parsed = Vec::with_capacity(lines.len());
    for line in lines {
        let Some(line) = line.as_object() else {
            return Err(request_invalid());
        };
        if line.len() != 2 || !line.contains_key("lineId") || !line.contains_key("quantity") {
            return Err(request_invalid());
        }
        parsed.push(ServiceCompletionLineInput {
            line_id: line
                .get("lineId")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(request_invalid)?
                .to_owned(),
            quantity: line
                .get("quantity")
                .and_then(Value::as_str)
                .ok_or_else(request_invalid)?
                .to_owned(),
        });
    }
    Ok(ServiceCompletionInput {
        date,
        evidence_note,
        expected_version,
        lines: parsed,
    })
}

fn delivery_quantity(object: &Map<String, Value>) -> Result<i64, BusinessError> {
    object
        .get("quantity")
        .and_then(Value::as_str)
        .and_then(parse_milli)
        .ok_or_else(request_invalid)
}

/// Retained union allocation facts for the folded fulfill route. Branch
/// mappers trim per mode (TS route.ts fulfill arm): sales drops
/// manufactured/expiry dates, purchase drops lotId.
struct FulfillUnionAllocation {
    lot_id: Option<String>,
    lot_code: Option<String>,
    serial_number: Option<String>,
    quantity_milli: i64,
    disposition: Option<String>,
    quarantine_reason: Option<String>,
    quarantine_due_date: Option<String>,
    manufactured_date: Option<String>,
    expiry_date: Option<String>,
}

struct FulfillUnionLine {
    line_id: String,
    quantity_milli: i64,
    allocations: Vec<FulfillUnionAllocation>,
}

struct FulfillUnion {
    mode: SalesDeliveryMode,
    expected_version: i64,
    date: String,
    reason: Option<String>,
    lines: Vec<FulfillUnionLine>,
}

fn evidence_id_list(object: &Map<String, Value>, key: &str) -> Result<(), BusinessError> {
    // TS: z.array(z.string().min(1)).max(10); validate shape, value unused.
    match object.get(key) {
        None => Ok(()),
        Some(Value::Array(values)) if values.len() <= 10
            && values
                .iter()
                .all(|v| v.as_str().is_some_and(|s| !s.is_empty())) =>
        {
            Ok(())
        }
        _ => Err(request_invalid()),
    }
}

fn union_sales_disposition(
    raw: &Option<String>,
) -> Result<SalesDeliveryDisposition, BusinessError> {
    match raw {
        None => Ok(SalesDeliveryDisposition::Available),
        Some(value) => SalesDeliveryDisposition::parse(value).ok_or_else(request_invalid),
    }
}

fn union_to_sales_delivery(
    union: FulfillUnion,
    key: CommandKey,
    order_id: RecordId,
) -> Result<SalesDeliveryCommand, BusinessError> {
    let mut lines = Vec::with_capacity(union.lines.len());
    for line in union.lines {
        let mut allocations = Vec::with_capacity(line.allocations.len());
        for allocation in line.allocations {
            allocations.push(SalesDeliveryAllocationCommand {
                lot_id: allocation.lot_id,
                lot_code: allocation.lot_code,
                serial_number: allocation.serial_number,
                quantity_milli: allocation.quantity_milli,
                disposition: union_sales_disposition(&allocation.disposition)?,
                quarantine_reason: allocation.quarantine_reason,
                quarantine_due_date: allocation.quarantine_due_date,
            });
        }
        lines.push(SalesDeliveryLineCommand {
            line_id: line.line_id,
            quantity_milli: line.quantity_milli,
            allocations,
        });
    }
    let command = SalesDeliveryCommand {
        key,
        order_id,
        mode: union.mode,
        expected_version: union.expected_version,
        date: union.date,
        reason: union.reason,
        lines,
    };
    command.validate()?;
    Ok(command)
}

fn union_to_receipt_command(
    union: FulfillUnion,
    key: CommandKey,
    order_id: RecordId,
) -> Result<ReceiptCommand, BusinessError> {
    let mut lines = Vec::with_capacity(union.lines.len());
    for line in union.lines {
        let mut allocations = Vec::with_capacity(line.allocations.len());
        for allocation in line.allocations {
            let disposition = match union_sales_disposition(&allocation.disposition)? {
                SalesDeliveryDisposition::Available => ReceiptDisposition::Available,
                SalesDeliveryDisposition::Quarantine => ReceiptDisposition::Quarantine,
            };
            allocations.push(ReceiptAllocationCommand {
                lot_code: allocation.lot_code,
                serial_number: allocation.serial_number,
                quantity_milli: allocation.quantity_milli,
                disposition,
                quarantine_reason: allocation.quarantine_reason,
                quarantine_due_date: allocation.quarantine_due_date,
                manufactured_date: allocation.manufactured_date,
                expiry_date: allocation.expiry_date,
            });
        }
        lines.push(ReceiptLineCommand {
            line_id: line.line_id,
            quantity_milli: line.quantity_milli,
            allocations,
        });
    }
    let command = ReceiptCommand {
        key,
        order_id,
        expected_version: union.expected_version,
        date: union.date,
        lines,
    };
    command.validate()?;
    Ok(command)
}

fn parse_union_allocation(value: &Value) -> Result<FulfillUnionAllocation, BusinessError> {
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    if !allowed(
        object,
        &[
            "lotId",
            "lotCode",
            "serialNumber",
            "quantity",
            "manufacturedDate",
            "expiryDate",
            "disposition",
            "quarantineReason",
            "quarantineDueDate",
        ],
    ) {
        return Err(request_invalid());
    }
    let disposition = match object.get("disposition") {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        _ => return Err(request_invalid()),
    };
    Ok(FulfillUnionAllocation {
        lot_id: optional_text(object, "lotId")?,
        lot_code: optional_text(object, "lotCode")?,
        serial_number: optional_text(object, "serialNumber")?,
        quantity_milli: delivery_quantity(object)?,
        disposition,
        quarantine_reason: optional_text(object, "quarantineReason")?,
        quarantine_due_date: optional_date(object, "quarantineDueDate")?,
        manufactured_date: optional_date(object, "manufacturedDate")?,
        expiry_date: optional_date(object, "expiryDate")?,
    })
}

fn parse_union_line(value: &Value) -> Result<FulfillUnionLine, BusinessError> {
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    if !allowed(object, &["lineId", "quantity", "allocations"]) {
        return Err(request_invalid());
    }
    let line_id = object
        .get("lineId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    let allocations = match object.get("allocations") {
        None => Vec::new(),
        Some(Value::Array(values)) if values.len() <= DELIVERY_ALLOCATIONS_LIMIT => values
            .iter()
            .map(parse_union_allocation)
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(request_invalid()),
    };
    Ok(FulfillUnionLine {
        line_id,
        quantity_milli: delivery_quantity(object)?,
        allocations,
    })
}

/// Decode the folded goods/mixed fulfill body. Superset allowlist mirrors TS
/// fulfillmentSchema; per-mode trimming happens in the branch mappers (A6a).
/// Evidence fields are validated to TS bounds then dropped (public parity:
/// the folded path accepts and strips what the receipt ingress rejects).
/// `service` never reaches here: fulfill_inner branches on the raw mode first.
fn parse_fulfill_union(value: &Value) -> Result<FulfillUnion, BusinessError> {
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    if !allowed(
        object,
        &[
            "completionMode",
            "expectedVersion",
            "date",
            "reason",
            "lines",
            "attachmentSetIds",
            "evidenceIds",
            "evidenceNote",
        ],
    ) {
        return Err(request_invalid());
    }
    evidence_id_list(object, "attachmentSetIds")?;
    evidence_id_list(object, "evidenceIds")?;
    if let Some(note) = object.get("evidenceNote") {
        let Some(note) = note.as_str() else {
            return Err(request_invalid());
        };
        if js_trim(note).encode_utf16().count() > 1000 {
            return Err(request_invalid());
        }
    }
    let mode = match object.get("completionMode") {
        None => SalesDeliveryMode::Goods,
        Some(Value::String(value)) => {
            SalesDeliveryMode::parse(value).ok_or_else(request_invalid)?
        }
        _ => return Err(request_invalid()),
    };
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|value| (1..=MAX_SAFE).contains(value))
        .ok_or_else(request_invalid)?;
    let date = object
        .get("date")
        .and_then(Value::as_str)
        .filter(|value| valid_date(value))
        .ok_or_else(request_invalid)?
        .to_owned();
    let reason = optional_text(object, "reason")?;
    if reason
        .as_deref()
        .is_some_and(|value| value.chars().count() > DELIVERY_REASON_LIMIT)
    {
        return Err(request_invalid());
    }
    let Some(lines) = object.get("lines").and_then(Value::as_array) else {
        return Err(request_invalid());
    };
    if lines.is_empty() || lines.len() > DELIVERY_LINES_LIMIT {
        return Err(request_invalid());
    }
    let lines = lines
        .iter()
        .map(parse_union_line)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(FulfillUnion {
        mode,
        expected_version,
        date,
        reason,
        lines,
    })
}

fn sales_delivery_unmounted() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SALES_DELIVERY_NOT_ENABLED",
        "Native sales goods delivery is not mounted for this Holding.",
    )
}

fn valid_fulfillment_receipt(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        let core = ["id", "fulfillmentId", "version", "state"];
        let extra = ["totalValueMinor", "lines"];
        object
            .keys()
            .all(|key| core.contains(&key.as_str()) || extra.contains(&key.as_str()))
            && object
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|v| !v.is_empty() && v.len() <= 200)
            && object
                .get("fulfillmentId")
                .and_then(Value::as_str)
                .is_some_and(|v| !v.is_empty() && v.len() <= 200)
            && object
                .get("version")
                .and_then(Value::as_i64)
                .is_some_and(|v| (1..=MAX_SAFE).contains(&v))
            && object
                .get("totalValueMinor")
                .is_none_or(|value| value.as_i64().is_some_and(|v| (0..=MAX_SAFE).contains(&v)))
            && object
                .get("lines")
                .is_none_or(|value| value.as_array().is_some_and(|rows| !rows.is_empty()))
            && matches!(
                object.get("state").and_then(Value::as_str),
                Some("partially_fulfilled" | "fulfilled")
            )
    })
}

fn handoff_id(value: Option<&Value>) -> Result<Option<String>, BusinessError> {
    match value {
        None => Ok(None),
        Some(Value::String(text)) if valid_handoff_id(text) => Ok(Some(text.clone())),
        _ => Err(request_invalid()),
    }
}

fn handoff_version(value: Option<&Value>) -> Result<Option<i64>, BusinessError> {
    match value {
        None => Ok(None),
        Some(value) => value
            .as_i64()
            .filter(|v| (1..=9_007_199_254_740_991).contains(v))
            .map(Some)
            .ok_or_else(request_invalid),
    }
}

fn parse_save(body: &[u8]) -> Result<SaveOrderInput, BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    const KEYS: [&str; 14] = [
        "kind",
        "partyId",
        "warehouseId",
        "orderDate",
        "dueDate",
        "note",
        "priceListId",
        "discountReason",
        "lines",
        "expectedVersion",
        "requestId",
        "requestVersion",
        "rfqId",
        "rfqVersion",
    ];
    if object.keys().any(|key| !KEYS.contains(&key.as_str())) {
        return Err(request_invalid());
    }
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .and_then(OrderKind::parse)
        .ok_or_else(request_invalid)?;
    let party_id = object
        .get("partyId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    let warehouse_id = match object.get("warehouseId") {
        None => None,
        Some(Value::String(value)) if value.is_empty() => None,
        Some(Value::String(value)) => Some(value.clone()),
        _ => return Err(request_invalid()),
    };
    let order_date = object
        .get("orderDate")
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?
        .to_owned();
    let due_date = object
        .get("dueDate")
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?
        .to_owned();
    let note = match object.get("note") {
        None => String::new(),
        Some(Value::String(value)) => value.clone(),
        _ => return Err(request_invalid()),
    };
    let price_list_id = match object.get("priceListId") {
        None => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => return Err(request_invalid()),
    };
    let discount_reason = match object.get("discountReason") {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        _ => return Err(request_invalid()),
    };
    let expected_version = match object.get("expectedVersion") {
        None => None,
        Some(value) => Some(
            value
                .as_i64()
                .filter(|value| (1..=9_007_199_254_740_991).contains(value))
                .ok_or_else(request_invalid)?,
        ),
    };
    let request_id = handoff_id(object.get("requestId"))?;
    let rfq_id = handoff_id(object.get("rfqId"))?;
    let request_version = handoff_version(object.get("requestVersion"))?;
    let rfq_version = handoff_version(object.get("rfqVersion"))?;
    let Some(lines) = object.get("lines").and_then(Value::as_array) else {

        return Err(request_invalid());
    };
    if lines.is_empty() || lines.len() > SAVE_LINES_LIMIT {
        return Err(request_invalid());
    }
    let mut parsed = Vec::with_capacity(lines.len());
    for line in lines {
        let Some(line) = line.as_object() else {
            return Err(request_invalid());
        };
        if line.len() != 4
            || !line.contains_key("productId")
            || !line.contains_key("quantity")
            || !line.contains_key("price")
            || !line.contains_key("taxBps")
        {
            return Err(request_invalid());
        }
        let product_id = line
            .get("productId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(request_invalid)?
            .to_owned();
        let quantity = line
            .get("quantity")
            .and_then(Value::as_str)
            .ok_or_else(request_invalid)?
            .to_owned();
        let price = line
            .get("price")
            .and_then(Value::as_str)
            .ok_or_else(request_invalid)?
            .to_owned();
        let tax_bps = line
            .get("taxBps")
            .and_then(Value::as_i64)
            .filter(|value| (0..=10_000).contains(value))
            .ok_or_else(request_invalid)?;
        parsed.push(SaveOrderLineInput {
            product_id,
            quantity,
            price,
            tax_bps,
        });
    }
    Ok(SaveOrderInput {
        kind,
        party_id,
        warehouse_id,
        order_date,
        due_date,
        note,
        price_list_id,
        discount_reason,
        lines: parsed,
        expected_version,
        request_id,
        request_version,
        rfq_id,
        rfq_version,
    })
}

fn status_code(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub(crate) fn error_response(error: BusinessError) -> Response {
    (
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

pub(crate) fn bounded(value: Value) -> Response {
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

pub fn commerce_order_http_router(
    targets: Vec<CommerceOrderHttpTarget>,
) -> Result<Router, BusinessError> {
    commerce_order_http_router_with_origin_policy(targets, CommerceOriginPolicy::Production)
}

pub fn commerce_order_http_router_with_origin_policy(
    targets: Vec<CommerceOrderHttpTarget>,
    policy: CommerceOriginPolicy,
) -> Result<Router, BusinessError> {
    commerce_order_http_router_with_origin_policy_and_sales_delivery(targets, policy, Vec::new())
}

/// Mount the existing Commerce order routes together with the native sales
/// goods/mixed delivery backend on `/commerce/orders/{order_id}/fulfill`.
pub fn commerce_order_http_router_with_sales_delivery(
    targets: Vec<CommerceOrderHttpTarget>,
    delivery: Vec<CommerceSalesDeliveryHttpTarget>,
) -> Result<Router, BusinessError> {
    commerce_order_http_router_with_origin_policy_and_sales_delivery(
        targets,
        CommerceOriginPolicy::Production,
        delivery,
    )
}

pub fn commerce_order_http_router_with_origin_policy_and_sales_delivery(
    targets: Vec<CommerceOrderHttpTarget>,
    policy: CommerceOriginPolicy,
    delivery: Vec<CommerceSalesDeliveryHttpTarget>,
) -> Result<Router, BusinessError> {
    commerce_order_http_router_with_origin_policy_and_sales_delivery_and_receipt(
        targets, policy, delivery, Vec::new(),
    )
}

pub fn commerce_order_http_router_with_origin_policy_and_sales_delivery_and_receipt(
    targets: Vec<CommerceOrderHttpTarget>,
    policy: CommerceOriginPolicy,
    delivery: Vec<CommerceSalesDeliveryHttpTarget>,
    receipt: Vec<CommercePurchaseReceiptHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = CommerceOrderHttpState::new_with_origin_policy(targets, policy)?
        .with_sales_delivery(delivery)?
        .with_purchase_receipt(receipt)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/orders",
            post(save_create_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/pending-quotations",
            get(pending_quotations_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/editor-options",
            get(editor_options_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/orders/{order_id}",
            get(detail_handler).post(save_update_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/orders/{order_id}/transition",
            post(transition_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/orders/{order_id}/reservations",
            post(reservation_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/orders/{order_id}/fulfill",
            post(fulfill_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/command-plan",
            post(command_plan_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/lock-plan",
            post(lock_plan_handler),
        )
        .with_state(Arc::new(state)))
}

async fn pending_quotations_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return error_response(request_invalid());
    }
    let target = match state.target(request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    match target
        .target
        .backend
        .pending_quotation_count(target.host, request.headers())
        .await
    {
        Ok(count) => bounded(serde_json::json!({"data": {"pending": count}})),
        Err(error) => error_response(error),
    }
}

async fn editor_options_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    if parts.uri.query().is_some() {
        return error_response(request_invalid());
    }
    let target = match state.target(&parts.headers, &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    if target.host != "oasisdreamhouse-demo.jesadakorn.com" || slug != "oasis-demo" {
        return error_response(missing());
    }
    match target
        .target
        .backend
        .editor_options(target.host, &parts.headers)
        .await
    {
        Ok(response) => bounded(response.value()),
        Err(error) => error_response(error),
    }
}

async fn detail_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path((slug, order_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .detail(&parts.headers, &slug, &order_id, parts.uri.query())
        .await
}

async fn command_plan_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(request_invalid()),
    };
    state.plan_read(&parts.headers, &slug, parts.uri.query(), &bytes)
}

async fn lock_plan_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(request_invalid()),
    };
    state.plan_lock(&parts.headers, &slug, parts.uri.query(), &bytes)
}

async fn save_create_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .save(&parts.headers, &slug, None, parts.uri.query(), &body)
        .await
}

async fn save_update_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path((slug, order_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .save(
            &parts.headers,
            &slug,
            Some(&order_id),
            parts.uri.query(),
            &body,
        )
        .await
}

async fn reservation_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path((slug, order_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .change_reservation(&parts.headers, &slug, &order_id, parts.uri.query(), &body)
        .await
}

async fn fulfill_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path((slug, order_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, DELIVERY_BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .fulfill(&parts.headers, &slug, &order_id, parts.uri.query(), &body)
        .await
}

async fn transition_handler(
    State(state): State<Arc<CommerceOrderHttpState>>,
    Path((slug, order_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .transition(&parts.headers, &slug, &order_id, parts.uri.query(), &body)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
        bad: bool,
        facts: Result<CommerceFulfillFacts, BusinessError>,
    }


    impl CommerceOrderHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: CommerceOrderHttpRequest<'a>,
        ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
            Box::pin(async move {
                let seen = match &request.command {
                    CommerceOrderHttpCommand::Detail { order_id } => {
                        format!("detail|{}|{}", request.host, order_id)
                    }
                    CommerceOrderHttpCommand::Transition {
                        order_id,
                        idempotency_key,
                        action,
                        expected_version,
                        ..
                    } => format!(
                        "transition|{}|{}|{}|{}|{}",
                        request.host, order_id, idempotency_key, action.as_str(), expected_version
                    ),
                    CommerceOrderHttpCommand::Save {
                        order_id,
                        idempotency_key,
                        input,
                    } => format!(
                        "save|{}|{}|{}|{}|{}",
                        request.host,
                        order_id.as_deref().unwrap_or(""),
                        idempotency_key,
                        input.kind.as_str(),
                        input.lines.len()
                    ),
                    CommerceOrderHttpCommand::Fulfill {
                        order_id,
                        idempotency_key,
                        input,
                    } => format!(
                        "fulfill|{}|{}|{}|{}|{}",
                        request.host, order_id, idempotency_key, input.expected_version, input.lines.len()
                    ),
                };
                self.seen.lock().unwrap().push(seen);
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(CommerceOrderHttpResponse {
                    data: match &request.command {
                        CommerceOrderHttpCommand::Detail { .. } => {
                            if self.bad {
                                serde_json::json!({"order":{},"lines":[]})
                            } else {
                                serde_json::json!({
                                    "order":{"id":"order-1","company_id":"company","kind":"quote","state":"draft"},
                                    "lines":[{"id":"line-1","order_id":"order-1"}]
                                })
                            }
                        }
                        CommerceOrderHttpCommand::Transition { .. } => {
                            if self.bad {
                                serde_json::json!({"id":"order-1","state":"submitted"})
                            } else {
                                serde_json::json!({"id":"order-1","state":"submitted","version":2,"salesId":null})
                            }
                        }
                        CommerceOrderHttpCommand::Save { order_id, .. } => {
                            if self.bad {
                                serde_json::json!({"id":"order-1"})
                            } else {
                                serde_json::json!({"id":order_id.as_deref().unwrap_or("order-1"),"version":2})
                            }
                        }
                        CommerceOrderHttpCommand::Fulfill { order_id, .. } => {
                            serde_json::json!({"id":order_id,"fulfillmentId":"delivery-1","version":2,"state":"fulfilled"})
                        }
                    },
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }

        fn fulfill_facts<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            _order_id: &'a str,
        ) -> CommerceOrderHttpFuture<'a, CommerceFulfillFacts> {
            Box::pin(async move { self.facts.clone() })
        }

        fn pending_quotation_count<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
        ) -> CommerceOrderHttpFuture<'a, i64> {
            Box::pin(async move { Ok(7) })
        }


        fn editor_options<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
        ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
            Box::pin(async move {
                Ok(CommerceOrderHttpResponse {
                    data: serde_json::json!({"options":{"salespersons":[]}}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }

        fn change_reservation<'a>(
            &'a self,
            request: CommerceOrderReservationHttpRequest<'a>,
        ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "reservation|{}|{}|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.order_id,
                    request.idempotency_key,
                    request.input.action.as_str(),
                    request.input.expected_version,
                    request.input.line_id,
                    request.input.quantity_milli
                ));
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(CommerceOrderHttpResponse {
                    data: if self.bad {
                        serde_json::json!({"id": request.order_id})
                    } else {
                        serde_json::json!({
                            "id": request.order_id,
                            "version": request.input.expected_version + 1
                        })
                    },
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
    }

    /// Backend without the reservation override: the trait default must
    /// fail closed on the reservations route.
    struct Bare;

    impl CommerceOrderHttpBackend for Bare {
        fn execute<'a>(
            &'a self,
            _request: CommerceOrderHttpRequest<'a>,
        ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    struct DeliveryProbe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
        bad: bool,
    }

    impl CommerceSalesDeliveryHttpBackend for DeliveryProbe {
        fn deliver<'a>(
            &'a self,
            request: CommerceSalesDeliveryHttpRequest<'a>,
        ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "deliver|{}|{}|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.order_id,
                    request.idempotency_key,
                    request.command.mode.as_str(),
                    request.command.lines.len(),
                    request.command.reason.as_deref().unwrap_or(""),
                    request
                        .command
                        .lines
                        .iter()
                        .map(|line| line.allocations.len())
                        .sum::<usize>()
                ));
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(CommerceOrderHttpResponse {
                    data: if self.bad {
                        serde_json::json!({"id":request.order_id})
                    } else {
                        serde_json::json!({"id":request.order_id,"fulfillmentId":"delivery-1","version":2,"state":"partially_fulfilled"})
                    },
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
    }

    fn target(
        host: &str,
        slug: &str,
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
        bad: bool,
    ) -> CommerceOrderHttpTarget {
        CommerceOrderHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(Probe {
                seen,
                fail,
                bad,
                facts: Ok(CommerceFulfillFacts {
                    kind: "sales".into(),
                    state: "confirmed".into(),
                }),
            }),
        }
    }

    fn target_with_facts(
        host: &str,
        slug: &str,
        seen: Arc<Mutex<Vec<String>>>,
        facts: Result<CommerceFulfillFacts, BusinessError>,
    ) -> CommerceOrderHttpTarget {
        CommerceOrderHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(Probe {
                seen,
                fail: None,
                bad: false,
                facts,
            }),
        }
    }

    fn delivery_target(host: &str, slug: &str, seen: Arc<Mutex<Vec<String>>>) -> CommerceSalesDeliveryHttpTarget {
        delivery_target_with(host, slug, seen, None, false)
    }

    fn delivery_target_with(
        host: &str,
        slug: &str,
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
        bad: bool,
    ) -> CommerceSalesDeliveryHttpTarget {
        CommerceSalesDeliveryHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(DeliveryProbe { seen, fail, bad }),
        }
    }

    struct ReceiptProbe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
        bad: bool,
    }

    impl CommercePurchaseReceiptHttpBackend for ReceiptProbe {
        fn receive_purchase<'a>(
            &'a self,
            request: CommercePurchaseReceiptHttpRequest<'a>,
        ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "receive|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.order_id,
                    request.idempotency_key,
                    request.command.lines.len()
                ));
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(CommerceOrderHttpResponse {
                    data: if self.bad {
                        serde_json::json!({"id": request.order_id})
                    } else {
                        serde_json::json!({"id": request.order_id, "fulfillmentId": "delivery-1", "version": 2, "state": "fulfilled"})
                    },
                    context: serde_json::json!({"userId": "user"}),
                })
            })
        }
    }

    fn receipt_target(host: &str, slug: &str, seen: Arc<Mutex<Vec<String>>>) -> CommercePurchaseReceiptHttpTarget {
        receipt_target_with(host, slug, seen, None, false)
    }

    fn receipt_target_with(
        host: &str,
        slug: &str,
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
        bad: bool,
    ) -> CommercePurchaseReceiptHttpTarget {
        CommercePurchaseReceiptHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(ReceiptProbe { seen, fail, bad }),
        }
    }

    async fn server(router: Router) -> std::net::SocketAddr {

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body, text)
    }

    fn get(path: &str, host: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
    }

    fn post(path: &str, host: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
        let origin = origin.map_or_else(String::new, |v| format!("Origin: {v}\r\n"));
        let key = key.map_or_else(String::new, |v| format!("Idempotency-Key: {v}\r\n"));
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{origin}{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn fulfill_dispatch_facts_gates_and_purchase_receipt() {
        const UNAVAILABLE: &str = r#"{"error":{"code":"NATIVE_COMMERCE_ORDER_UNAVAILABLE","message":"The native Commerce order service is unavailable."}}"#;
        // Purchase goods reaches the receipt backend (manufactured/expiry
        // kept, lotId dropped by the mapper); sales probe untouched.
        // Valid evidence lists are accepted and stripped on this branch.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let received = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router_with_origin_policy_and_sales_delivery_and_receipt(
            vec![target_with_facts(
                "acme.example.test",
                "acme",
                seen.clone(),
                Ok(CommerceFulfillFacts {
                    kind: "purchase".into(),
                    state: "confirmed".into(),
                }),
            )],
            CommerceOriginPolicy::Production,
            vec![delivery_target("acme.example.test", "acme", delivered.clone())],
            vec![receipt_target("acme.example.test", "acme", received.clone())],
        )
        .unwrap();
        let addr = server(router).await;
        let base = "/api/v1/holdings/acme/commerce";
        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/orders/order-1/fulfill"),
                "acme.example.test",
                None,
                Some("commerce-fulfill-2001"),
                r#"{"completionMode":"goods","expectedVersion":3,"date":"2026-11-12","attachmentSetIds":["set-1"],"evidenceIds":["ev-1"],"evidenceNote":"ok","lines":[{"lineId":"line-1","quantity":"1","allocations":[{"lotId":"lot-9","lotCode":"LOT-9","quantity":"1","manufacturedDate":"2026-01-01","expiryDate":"2027-01-01"}]}]}"#,
            ),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(received.lock().unwrap().len(), 1);
        assert!(delivered.lock().unwrap().is_empty());
        assert!(seen.lock().unwrap().is_empty());
        // Purchase + mixed mirrors TS: receipt skipped, sales 503s.
        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/orders/order-1/fulfill"),
                "acme.example.test",
                None,
                Some("commerce-fulfill-2002"),
                r#"{"completionMode":"mixed","expectedVersion":3,"date":"2026-11-12","lines":[{"lineId":"line-1","quantity":"1"}]}"#,
            ),
        )
        .await;
        assert_eq!((status, body.as_str()), (503, UNAVAILABLE));
        assert_eq!(received.lock().unwrap().len(), 1);
        // Service + valid evidence lists still succeed (lists stripped).
        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/orders/order-1/fulfill"),
                "acme.example.test",
                None,
                Some("commerce-fulfill-2003"),
                r#"{"completionMode":"service","expectedVersion":3,"date":"2026-11-12","evidenceNote":"x","evidenceIds":["ev-1"],"lines":[{"lineId":"line-1","quantity":"1"}]}"#,
            ),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        // Quote facts and facts-NotFound both gate to the same 503 before
        // either backend; sales + manufacturedDate is pinned by T4b below.
        for facts in [
            Ok(CommerceFulfillFacts {
                kind: "quote".into(),
                state: "confirmed".into(),
            }),
            Err(missing()),
        ] {
            let gated_seen = Arc::new(Mutex::new(Vec::new()));
            let gated_delivered = Arc::new(Mutex::new(Vec::new()));
            let gated_received = Arc::new(Mutex::new(Vec::new()));
            let router = commerce_order_http_router_with_origin_policy_and_sales_delivery_and_receipt(
                vec![target_with_facts(
                    "acme.example.test",
                    "acme",
                    gated_seen.clone(),
                    facts,
                )],
                CommerceOriginPolicy::Production,
                vec![delivery_target(
                    "acme.example.test",
                    "acme",
                    gated_delivered.clone(),
                )],
                vec![receipt_target(
                    "acme.example.test",
                    "acme",
                    gated_received.clone(),
                )],
            )
            .unwrap();
            let gated_addr = server(router).await;
            let (status, body, _) = http(
                gated_addr,
                post(
                    &format!("{base}/orders/order-1/fulfill"),
                    "acme.example.test",
                    None,
                    Some("commerce-fulfill-2004"),
                    GOODS_BODY,
                ),
            )
            .await;
            assert_eq!((status, body.as_str()), (503, UNAVAILABLE));
            assert!(gated_delivered.lock().unwrap().is_empty());
            assert!(gated_received.lock().unwrap().is_empty());
        }
    }

    fn exact(value: Value) -> String {
        serde_json::to_string(&value).unwrap()
    }


    const SAVE_BODY: &str = r#"{"kind":"quote","partyId":"party-1","warehouseId":"","orderDate":"2026-11-10","dueDate":"2026-11-15","note":"","priceListId":"list-1","discountReason":"Reviewed","lines":[{"productId":"product-1","quantity":"1","price":"80","taxBps":700}]}"#;
    const SERVICE_BODY: &str = r#"{"completionMode":"service","expectedVersion":3,"date":"2026-11-12","evidenceNote":"Customer accepted","lines":[{"lineId":"line-1","quantity":"1"}]}"#;
    const GOODS_BODY: &str = r#"{"completionMode":"goods","expectedVersion":3,"date":"2026-11-12","lines":[{"lineId":"line-1","quantity":"1","allocations":[{"lotId":"lot-1","quantity":"1"}]}]}"#;

    #[tokio::test]
    async fn successes_exact_bodies_with_sales_delivery_mounted() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router_with_sales_delivery(
            vec![target("acme.example.test", "acme", seen.clone(), None, false)],
            vec![delivery_target("acme.example.test", "acme", delivered.clone())],
        )
        .unwrap();
        let addr = server(router).await;
        let base = "/api/v1/holdings/acme/commerce";

        let (status, body, headers) = http(addr, get(&format!("{base}/orders/order-1"), "acme.example.test")).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            exact(serde_json::json!({"context":{"userId":"user"},"data":{"order":{"company_id":"company","id":"order-1","kind":"quote","state":"draft"},"lines":[{"id":"line-1","order_id":"order-1"}]}}))
        );
        assert!(headers.contains("cache-control: private, no-store"), "{headers}");
        assert!(headers.contains("referrer-policy: no-referrer"), "{headers}");
        assert!(headers.contains("x-content-type-options: nosniff"), "{headers}");

        let (status, body, _) = http(
            addr,
            post(&format!("{base}/orders/order-1/transition"), "acme.example.test", None, Some("commerce-command-0001"), r#"{"action":"submit","expectedVersion":1}"#),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            exact(serde_json::json!({"context":{"userId":"user"},"data":{"id":"order-1","salesId":null,"state":"submitted","version":2}}))
        );

        for (path, key) in [(format!("{base}/orders"), "commerce-save-0001"), (format!("{base}/orders/order-1"), "commerce-save-0002")] {
            let (status, body, _) = http(addr, post(&path, "acme.example.test", None, Some(key), SAVE_BODY)).await;
            assert_eq!(status, 200);
            assert_eq!(
                body,
                exact(serde_json::json!({"context":{"userId":"user"},"data":{"id":"order-1","version":2}}))
            );
        }

        let (status, body, _) = http(
            addr,
            post(&format!("{base}/orders/order-1/fulfill"), "acme.example.test", None, Some("commerce-fulfill-0001"), SERVICE_BODY),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            exact(serde_json::json!({"context":{"userId":"user"},"data":{"fulfillmentId":"delivery-1","id":"order-1","state":"fulfilled","version":2}}))
        );

        let (status, body, _) = http(
            addr,
            post(&format!("{base}/orders/order-1/fulfill"), "acme.example.test", None, Some("commerce-deliver-0001"), GOODS_BODY),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            exact(serde_json::json!({"context":{"userId":"user"},"data":{"fulfillmentId":"delivery-1","id":"order-1","state":"partially_fulfilled","version":2}}))
        );

        let (status, body, _) = http(addr, get(&format!("{base}/pending-quotations"), "acme.example.test")).await;
        assert_eq!(status, 200);
        assert_eq!(body, exact(serde_json::json!({"data":{"pending":7}})));

        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "detail|acme.example.test|order-1",
                "transition|acme.example.test|order-1|commerce-command-0001|submit|1",
                "save|acme.example.test||commerce-save-0001|quote|1",
                "save|acme.example.test|order-1|commerce-save-0002|quote|1",
                "fulfill|acme.example.test|order-1|commerce-fulfill-0001|3|1",
            ]
        );
        assert_eq!(
            delivered.lock().unwrap().as_slice(),
            ["deliver|acme.example.test|acme|order-1|commerce-deliver-0001|goods|1||1"]
        );
    }

    #[tokio::test]
    async fn transport_errors_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router_with_sales_delivery(
            vec![target("acme.example.test", "acme", seen.clone(), None, false)],
            Vec::new(),
        )
        .unwrap();
        let addr = server(router).await;
        let base = "/api/v1/holdings/acme/commerce";
        const NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        const REQUEST_INVALID: &str =
            r#"{"error":{"code":"COMMERCE_ORDER_REQUEST_INVALID","message":"Use one bounded Commerce order request."}}"#;

        // Goods fulfill without a mounted sales-delivery backend fails closed.
        let (status, body, _) = http(
            addr,
            post(&format!("{base}/orders/order-1/fulfill"), "acme.example.test", None, Some("commerce-deliver-0001"), GOODS_BODY),
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (
                503,
                r#"{"error":{"code":"SALES_DELIVERY_NOT_ENABLED","message":"Native sales goods delivery is not mounted for this Holding."}}"#
            )
        );

        let (status, body, _) = http(addr, get(&format!("{base}/orders/order-1"), "evil.example.test")).await;
        assert_eq!((status, body.as_str()), (404, NOT_FOUND));

        let (status, body, _) = http(
            addr,
            post(&format!("{base}/orders/order-1/transition"), "acme.example.test", Some("https://evil.example.test"), Some("commerce-command-0001"), r#"{"action":"submit","expectedVersion":1}"#),
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (403, r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#)
        );

        let (status, body, _) = http(
            addr,
            post(&format!("{base}/orders/order-1/transition"), "acme.example.test", None, None, r#"{"action":"submit","expectedVersion":1}"#),
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (422, r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}"#)
        );

        let mut no_json_ct = post(&format!("{base}/orders/order-1/transition"), "acme.example.test", None, Some("commerce-command-0001"), r#"{"action":"submit","expectedVersion":1}"#);
        no_json_ct = no_json_ct.replacen("application/json", "text/plain", 1);
        let (status, body, _) = http(addr, no_json_ct).await;
        assert_eq!((status, body.as_str()), (422, REQUEST_INVALID));

        let (status, body, _) = http(addr, get(&format!("{base}/orders/order-1?print=1"), "acme.example.test")).await;
        assert_eq!((status, body.as_str()), (422, REQUEST_INVALID));

        let (status, body, _) = http(
            addr,
            post(&format!("{base}/orders/order-1/transition"), "acme.example.test", None, Some("commerce-command-0001"), "{broken"),
        )
        .await;
        assert_eq!((status, body.as_str()), (422, REQUEST_INVALID));

        let (status, body, _) = http(
            addr,
            post(&format!("{base}/orders"), "acme.example.test", None, Some("commerce-save-0001"), r#"{"kind":"quote","partyId":"p","orderDate":"2026-11-10","dueDate":"2026-11-15","lines":[{"productId":"p","quantity":"1","price":"1","taxBps":0}],"unknown":true}"#),
        )
        .await;
        assert_eq!((status, body.as_str()), (422, REQUEST_INVALID));

        let (status, body, _) = http(
            addr,
            post(&format!("{base}/orders/order-1/fulfill"), "acme.example.test", None, Some("commerce-fulfill-0001"), r#"{"completionMode":"service","expectedVersion":3,"date":"2026-11-12","evidenceNote":"x","evidenceIds":["e1","e2","e3","e4","e5","e6","e7","e8","e9","e10","e11"],"lines":[{"lineId":"line-1","quantity":"1"}]}"#),
        )
        .await;
        assert_eq!((status, body.as_str()), (422, REQUEST_INVALID));

        // Editor options are gated to the oasis demo holding.
        let (status, body, _) = http(addr, get(&format!("{base}/editor-options"), "acme.example.test")).await;
        assert_eq!((status, body.as_str()), (404, NOT_FOUND));

        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_error_and_bad_receipt_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router(vec![
            target(
                "fail.example.test",
                "fail",
                seen.clone(),
                Some(BusinessError::new(
                    FailureKind::Conflict,
                    "COMMERCE_ORDER_CHANGED",
                    "The order changed. Reload and try again.",
                )),
                false,
            ),
            target("bad.example.test", "bad", seen, None, true),
        ])
        .unwrap();
        let addr = server(router).await;

        let (status, body, _) = http(
            addr,
            post("/api/v1/holdings/fail/commerce/orders/order-1/transition", "fail.example.test", None, Some("commerce-command-0002"), r#"{"action":"submit","expectedVersion":1}"#),
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (409, r#"{"error":{"code":"COMMERCE_ORDER_CHANGED","message":"The order changed. Reload and try again."}}"#)
        );

        const SOURCE_INVALID: &str =
            r#"{"error":{"code":"COMMERCE_ORDER_SOURCE_INVALID","message":"The current Commerce order source is invalid."}}"#;
        let (status, body, _) = http(addr, get("/api/v1/holdings/bad/commerce/orders/order-1", "bad.example.test")).await;
        assert_eq!((status, body.as_str()), (503, SOURCE_INVALID));

        let (status, body, _) = http(
            addr,
            post("/api/v1/holdings/bad/commerce/orders/order-1/transition", "bad.example.test", None, Some("commerce-command-0003"), r#"{"action":"submit","expectedVersion":1}"#),
        )
        .await;
        assert_eq!((status, body.as_str()), (503, SOURCE_INVALID));
    }

    #[tokio::test]
    async fn editor_options_oasis_demo_exact_body() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router(vec![target(
            "oasisdreamhouse-demo.jesadakorn.com",
            "oasis-demo",
            seen,
            None,
            false,
        )])
        .unwrap();
        let addr = server(router).await;
        let (status, body, _) = http(
            addr,
            get(
                "/api/v1/holdings/oasis-demo/commerce/editor-options",
                "oasisdreamhouse-demo.jesadakorn.com",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            exact(serde_json::json!({"context":{"userId":"user"},"data":{"options":{"salespersons":[]}}}))
        );
    }

    #[tokio::test]
    async fn sales_delivery_mixed_default_mode_and_error_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router_with_sales_delivery(
            vec![target("acme.example.test", "acme", seen.clone(), None, false)],
            vec![delivery_target("acme.example.test", "acme", delivered.clone())],
        )
        .unwrap();
        let addr = server(router).await;
        let base = "/api/v1/holdings/acme/commerce";
        const REQUEST_INVALID: &str =
            r#"{"error":{"code":"COMMERCE_ORDER_REQUEST_INVALID","message":"Use one bounded Commerce order request."}}"#;
        const RECEIPT: &str = r#"{"context":{"userId":"user"},"data":{"fulfillmentId":"delivery-1","id":"order-1","state":"partially_fulfilled","version":2}}"#;

        // Mixed delivery carries the retained reason and one available lot
        // allocation to the delivery backend, never the order backend.
        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/orders/order-1/fulfill"),
                "acme.example.test",
                None,
                Some("commerce-deliver-0010"),
                r#"{"completionMode":"mixed","expectedVersion":3,"date":"2026-11-12","reason":"Customer signed","lines":[{"lineId":"line-1","quantity":"1","allocations":[{"lotId":"lot-1","quantity":"1","disposition":"available"}]}]}"#,
            ),
        )
        .await;
        assert_eq!((status, body.as_str()), (200, RECEIPT));

        // The retained fulfillment schema defaults completionMode to goods.
        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/orders/order-1/fulfill"),
                "acme.example.test",
                None,
                Some("commerce-deliver-0011"),
                r#"{"expectedVersion":3,"date":"2026-11-12","lines":[{"lineId":"line-1","quantity":"1","allocations":[{"lotId":"lot-1","quantity":"1"}]}]}"#,
            ),
        )
        .await;
        assert_eq!((status, body.as_str()), (200, RECEIPT));

        for (key, expected, request_body) in [
            (
                Some("short"),
                (
                    422,
                    r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}"#,
                ),
                GOODS_BODY,
            ),
            (
                Some("commerce-deliver-0012"),
                (422, REQUEST_INVALID),
                r#"{"completionMode":"express","expectedVersion":3,"date":"2026-11-12","lines":[{"lineId":"line-1","quantity":"1"}]}"#,
            ),
            (
                Some("commerce-deliver-0013"),
                (422, REQUEST_INVALID),
                r#"{"completionMode":"goods","expectedVersion":3,"date":"2026-02-30","lines":[{"lineId":"line-1","quantity":"1"}]}"#,
            ),
            (
                Some("commerce-deliver-0014"),
                (
                    422,
                    r#"{"error":{"code":"COMMERCE_DELIVERY_REQUEST_INVALID","message":"Use one bounded current sales delivery request."}}"#,
                ),
                r#"{"completionMode":"goods","expectedVersion":3,"date":"2026-11-12","lines":[{"lineId":"line-1","quantity":"1"},{"lineId":"line-1","quantity":"1"}]}"#,
            ),
            (
                Some("commerce-deliver-0015"),
                (422, REQUEST_INVALID),
                r#"{"completionMode":"goods","expectedVersion":3,"date":"2026-11-12","lines":[{"lineId":"line-1","quantity":"1.0000"}]}"#,
            ),
            (
                Some("commerce-deliver-0016"),
                (200, RECEIPT),
                r#"{"completionMode":"goods","expectedVersion":3,"date":"2026-11-12","lines":[{"lineId":"line-1","quantity":"1","allocations":[{"lotId":"lot-1","quantity":"1","manufacturedDate":"2026-10-01"}]}]}"#,
            ),
            (
                Some("commerce-deliver-0017"),
                (
                    422,
                    r#"{"error":{"code":"QUARANTINE_DELIVERY_FORBIDDEN","message":"Release quality-held stock before delivering it; a delivery cannot move quarantined quantities."}}"#,
                ),
                r#"{"completionMode":"goods","expectedVersion":3,"date":"2026-11-12","lines":[{"lineId":"line-1","quantity":"1","allocations":[{"lotId":"lot-1","quantity":"1","disposition":"quarantine","quarantineReason":"Damaged carton","quarantineDueDate":"2026-11-20"}]}]}"#,
            ),
        ] {
            let (status, body, _) = http(
                addr,
                post(
                    &format!("{base}/orders/order-1/fulfill"),
                    "acme.example.test",
                    None,
                    key,
                    request_body,
                ),
            )
            .await;
            assert_eq!((status, body.as_str()), expected, "{request_body}");
        }
        assert_eq!(
            delivered.lock().unwrap().as_slice(),
            [
                "deliver|acme.example.test|acme|order-1|commerce-deliver-0010|mixed|1|Customer signed|1",
                "deliver|acme.example.test|acme|order-1|commerce-deliver-0011|goods|1||1",
                "deliver|acme.example.test|acme|order-1|commerce-deliver-0016|goods|1||1",
            ]
        );
        assert!(seen.lock().unwrap().is_empty());

        // A delivery backend failure keeps its exact code, message and status.
        let failing_seen = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router_with_sales_delivery(
            vec![target("acme.example.test", "acme", seen.clone(), None, false)],
            vec![delivery_target_with(
                "acme.example.test",
                "acme",
                failing_seen.clone(),
                Some(BusinessError::new(
                    FailureKind::Conflict,
                    "SALES_DELIVERY_CHANGED",
                    "The order changed. Reload and try again.",
                )),
                false,
            )],
        )
        .unwrap();
        let addr = server(router).await;
        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/orders/order-1/fulfill"),
                "acme.example.test",
                None,
                Some("commerce-deliver-0018"),
                GOODS_BODY,
            ),
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (
                409,
                r#"{"error":{"code":"SALES_DELIVERY_CHANGED","message":"The order changed. Reload and try again."}}"#
            )
        );
        assert_eq!(failing_seen.lock().unwrap().len(), 1);

        // A malformed delivery receipt fails closed as a source failure.
        let bad_seen = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router_with_sales_delivery(
            vec![target("acme.example.test", "acme", seen.clone(), None, false)],
            vec![delivery_target_with(
                "acme.example.test",
                "acme",
                bad_seen,
                None,
                true,
            )],
        )
        .unwrap();
        let addr = server(router).await;
        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/orders/order-1/fulfill"),
                "acme.example.test",
                None,
                Some("commerce-deliver-0019"),
                GOODS_BODY,
            ),
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (
                503,
                r#"{"error":{"code":"COMMERCE_ORDER_SOURCE_INVALID","message":"The current Commerce order source is invalid."}}"#
            )
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn sales_delivery_router_plan_routes_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router_with_sales_delivery(
            vec![target("acme.example.test", "acme", seen.clone(), None, false)],
            Vec::new(),
        )
        .unwrap();
        let addr = server(router).await;
        let base = "/api/v1/holdings/acme/commerce";
        const NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        const REQUEST_INVALID: &str =
            r#"{"error":{"code":"COMMERCE_ORDER_REQUEST_INVALID","message":"Use one bounded Commerce order request."}}"#;

        let (status, body, headers) = http(
            addr,
            post(
                &format!("{base}/command-plan"),
                "acme.example.test",
                None,
                None,
                r#"{"kind":"commerce_rd_pms_warehouse_active","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            exact(serde_json::json!({"data":{"statements":[{"sql":"SELECT 1 FROM commerce_warehouses WHERE company_id=? AND status='active' LIMIT 1","values":["company-1"]}]}}))
        );
        assert!(headers.contains("cache-control: private, no-store"), "{headers}");

        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/command-plan"),
                "evil.example.test",
                None,
                None,
                r#"{"kind":"commerce_rd_pms_warehouse_active","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!((status, body.as_str()), (404, NOT_FOUND));

        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/command-plan?print=1"),
                "acme.example.test",
                None,
                None,
                r#"{"kind":"commerce_rd_pms_warehouse_active","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!((status, body.as_str()), (422, REQUEST_INVALID));

        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/lock-plan"),
                "acme.example.test",
                None,
                None,
                r#"{"kind":"commerce_lock_orders_writer","values":[]}"#,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            exact(serde_json::json!({"data":{"statements":[{"sql":"LOCK TABLE commerce_orders IN SHARE ROW EXCLUSIVE MODE","values":[]}]}}))
        );

        let (status, body, _) = http(
            addr,
            post(
                &format!("{base}/lock-plan"),
                "acme.example.test",
                None,
                None,
                r#"{"kind":"commerce_lock_orders_writer","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!((status, body.as_str()), (422, REQUEST_INVALID));
        assert!(seen.lock().unwrap().is_empty());
    }

    const RESERVE_BODY: &str = r#"{"expectedVersion":2,"action":"reserve","lineId":"line-1","quantity":"1.5","expiresAt":1767225600000,"reason":"Hold for customer delivery"}"#;
    const RELEASE_BODY: &str = r#"{"expectedVersion":3,"action":"release","lineId":"line-1","quantity":"0.5","reason":"Customer reduced the order"}"#;

    #[tokio::test]
    async fn reservation_success_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router(vec![target(
            "acme.example.test",
            "acme",
            seen.clone(),
            None,
            false,
        )])
        .unwrap();
        let addr = server(router).await;
        let route = "/api/v1/holdings/acme/commerce/orders/order-1/reservations";

        let (status, body, headers) = http(
            addr,
            post(route, "acme.example.test", None, Some("reserve-key-0001"), RESERVE_BODY),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            exact(serde_json::json!({"context":{"userId":"user"},"data":{"id":"order-1","version":3}}))
        );
        assert!(headers.contains("cache-control: private, no-store"), "{headers}");

        let (status, body, _) = http(
            addr,
            post(route, "acme.example.test", Some("https://acme.example.test"), Some("release-key-0001"), RELEASE_BODY),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            exact(serde_json::json!({"context":{"userId":"user"},"data":{"id":"order-1","version":4}}))
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "reservation|acme.example.test|acme|order-1|reserve-key-0001|reserve|2|line-1|1500",
                "reservation|acme.example.test|acme|order-1|release-key-0001|release|3|line-1|500",
            ]
        );
    }

    #[tokio::test]
    async fn reservation_rejections_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = commerce_order_http_router(vec![target(
            "acme.example.test",
            "acme",
            seen.clone(),
            None,
            false,
        )])
        .unwrap();
        let addr = server(router).await;
        let route = "/api/v1/holdings/acme/commerce/orders/order-1/reservations";
        const REQUEST_INVALID: &str = r#"{"error":{"code":"COMMERCE_ORDER_REQUEST_INVALID","message":"Use one bounded Commerce order request."}}"#;

        // Bad milli precision, unknown action, short reason, extra key and
        // a zero expected version all fail at the TS-schema transport parse.
        for bad in [
            r#"{"expectedVersion":2,"action":"reserve","lineId":"line-1","quantity":"1.0001","expiresAt":1767225600000,"reason":"Hold for customer delivery"}"#,
            r#"{"expectedVersion":2,"action":"hold","lineId":"line-1","quantity":"1","reason":"Hold for customer delivery"}"#,
            r#"{"expectedVersion":2,"action":"reserve","lineId":"line-1","quantity":"1","reason":"no"}"#,
            r#"{"expectedVersion":2,"action":"reserve","lineId":"line-1","quantity":"1","reason":"Hold for customer delivery","extra":1}"#,
            r#"{"expectedVersion":0,"action":"reserve","lineId":"line-1","quantity":"1","reason":"Hold for customer delivery"}"#,
        ] {
            let (status, body, _) = http(
                addr,
                post(route, "acme.example.test", None, Some("reserve-key-0002"), bad),
            )
            .await;
            assert_eq!((status, body.as_str()), (422, REQUEST_INVALID), "{bad}");
        }

        // Missing Idempotency-Key is the command-key transport error.
        let (status, body, _) = http(addr, post(route, "acme.example.test", None, None, RESERVE_BODY)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            exact(serde_json::json!({"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}))
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn reservation_default_backend_fails_closed() {
        let router = commerce_order_http_router(vec![CommerceOrderHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Bare),
        }])
        .unwrap();
        let addr = server(router).await;
        let route = "/api/v1/holdings/acme/commerce/orders/order-1/reservations";
        let (status, body, _) = http(
            addr,
            post(route, "acme.example.test", None, Some("reserve-key-0003"), RESERVE_BODY),
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (404, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#)
        );
    }
}
