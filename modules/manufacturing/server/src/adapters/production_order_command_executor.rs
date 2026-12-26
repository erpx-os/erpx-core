//! Owner executor core for the native Manufacturing production order
//! command: the backend, the request authority check and the
//! prepare/apply/retain effects that run inside one serializable Holding
//! transaction.
//!
//! Slice boundary (S1+S2 of the OC579 packet): session resolution and
//! purchased-package admission stay behind the `ProductionOrder-
//! ActorSource` / `ProductionOrderPurchaseGate` ports, whose production
//! implementations ship in this module (`SessionProductionOrderActor-
//! Source` over `HoldingProductionOrderIdentityPort`,
//! `CommercialProductionOrderPurchaseGate`, plus fail-closed deny forms);
//! composition binds one pair per registered Holding. The workflow
//! `PgCommandLedger` lives in `erpx-workflow-server`, which this crate
//! does not depend on, so the backend mirrors its `execute` sequence
//! step-for-step instead (lock sources, authorize, receipt replay read,
//! purchase verify, prepare, fingerprint, receipt/audit/outbox writes,
//! retain, assertion cleanup) inside the one serializable Holding
//! transaction; swapping in the real ledger is a composition follow-up.
//! The fingerprint preimage shape is unit-pinned here; live parity with
//! retained TS receipts is not claimed (S4 golden). What runs here is
//! the retained application plan (`change_manufacturing_order`) plus the
//! exact owner-write SQL texts (`kind_sql`) and frozen guard plans (`?`
//! converted to `$n`) in TS step order. `report` runs its routing,
//! profile and currency guards and output-report write; a positive
//! posting total goes through the composition-owned
//! `ProductionOrderReportPostingPort` (journal prepared in `prepare`,
//! posting/movement/money rows persisted in `apply`, inside this same
//! transaction), and attachment binding fails closed there too (S4);
//! native-owned actions fail closed in the application plan, exactly as
//! retained TS.

use crate::adapters::owner_write_wave3_postgres::kind_sql;
use crate::adapters::production_order_command_http::{
    ProductionOrderHttpBackend, ProductionOrderHttpFuture, ProductionOrderHttpRequest,
};
use crate::adapters::production_order_command_postgres::PgProductionOrderRead;
use crate::application::production_order_command::{
    OrderCommandPlan, ProductionOrderRepository, change_manufacturing_order,
};
use crate::domain::production_order_command::{
    OrderAction, OrderCommand, ProductionOrderActor, order_not_found, request_invalid,
    version_conflict,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CompanyPurchaseReadPort, PackageEnforcementMode, PgCompanyPurchaseReader,
    current_package_catalogue,
};
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
    WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, header,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type ExecError = PgTransactionError<BusinessError>;
pub type ProductionOrderGateFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), ExecError>> + Send + 'a>>;

/// Source fence: every table `prepare`/`apply` touches, including the
/// report posting tables and the Finance journal sources the posting
/// port reads and persists.
pub const LOCK_SOURCES_SQL: &str = "LOCK TABLE manufacturing_orders,manufacturing_order_events,manufacturing_operation_events,manufacturing_material_reservations,manufacturing_specification_lines,manufacturing_specification_operations,commerce_stock,inventory_active_reservations,manufacturing_accounting_profiles,manufacturing_order_postings,manufacturing_cost_movements,finance_journals,finance_journal_lines,finance_periods,finance_accounts,finance_charts IN SHARE ROW EXCLUSIVE MODE";

/// `LOCK_ORDER` plan (`SELECT id FROM manufacturing_orders WHERE id=? FOR
/// UPDATE`) with `$n` binds.
pub const LOCK_ORDER_SQL: &str = "SELECT id FROM manufacturing_orders WHERE id=$1 FOR UPDATE";

/// `GUARD_PLAN_ORDER_VERSION` with `$n` binds: `[order_id, expected_version,
/// row_status]`.
pub const GUARD_ORDER_VERSION_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM manufacturing_orders WHERE id=$1 AND version=$2 AND status=$3)";

/// `GUARD_PLAN_INDEPENDENT_QC` with `$n` binds: `[order_id, expected_version,
/// user_id]`.
pub const GUARD_INDEPENDENT_QC_SQL: &str = "SELECT EXISTS(SELECT 1 FROM manufacturing_order_events WHERE order_id=$1 AND action='report' AND version=$2 AND actor_id<>$3)";

/// `GUARD_PLAN_ROUTING_SEQUENCE` with `$n` binds:
/// `[specification_id, ordinal, order_id]`.
pub const GUARD_ROUTING_SEQUENCE_SQL: &str = "SELECT NOT EXISTS(SELECT 1 FROM manufacturing_specification_operations op WHERE op.specification_id=$1 AND op.ordinal<$2 AND NOT EXISTS(SELECT 1 FROM manufacturing_operation_events e WHERE e.order_id=$3 AND e.operation_id=op.id))";

/// Commerce stock row lock for one warehouse/product (`FOR UPDATE`).
pub const STOCK_LOCK_SQL: &str = "SELECT warehouse_id,product_id FROM commerce_stock WHERE warehouse_id=$1 AND product_id=$2 FOR UPDATE";

pub const REFRESH_RESERVATION_SQL: &str = "UPDATE manufacturing_material_reservations SET quantity_milli=$1,expires_at=$2 WHERE order_id=$3 AND product_id=$4 AND consumed_milli=0 AND released_milli=0 AND expires_at<=$5";

/// Commerce-owned reserve-availability guard expression, verbatim `?` form
/// (`commerce_rd_guard_stock_reserve_availability`).
pub const STOCK_AVAILABILITY_GUARD_RAW: &str = "COALESCE((SELECT quantity_milli FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=? AND product_id=?),0)-COALESCE((SELECT sum(quantity_milli) FROM inventory_active_reservations WHERE warehouse_id=? AND product_id=?),0)>=?";

/// The availability guard with `$n` binds:
/// `[warehouse, product, warehouse, product, required_milli]`.
pub const STOCK_AVAILABILITY_GUARD_SQL: &str = "SELECT COALESCE((SELECT quantity_milli FROM (SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock) commerce_stock WHERE warehouse_id=$1 AND product_id=$2),0)-COALESCE((SELECT sum(quantity_milli) FROM inventory_active_reservations WHERE warehouse_id=$3 AND product_id=$4),0)>=$5";

/// `GUARD_PLAN_COMPLETED_ROUTING` with `$n` binds:
/// `[specification_id, order_id]`.
pub const GUARD_COMPLETED_ROUTING_SQL: &str = "SELECT NOT EXISTS(SELECT 1 FROM manufacturing_specification_operations op WHERE op.specification_id=$1 AND NOT EXISTS(SELECT 1 FROM manufacturing_operation_events e WHERE e.order_id=$2 AND e.operation_id=op.id))";

/// `GUARD_PLAN_APPROVED_ACCOUNTING_PROFILE` with `$n` binds:
/// `[profile_id, company_id, profile_version]`.
pub const GUARD_APPROVED_PROFILE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM manufacturing_accounting_profiles WHERE id=$1 AND company_id=$2 AND status='approved' AND version=$3)";

/// Commerce-owned functional-currency guard, verbatim `?` form
/// (`commerce_rd_guard_mfg_functional_currency`).
pub const GUARD_FUNCTIONAL_CURRENCY_RAW: &str = "EXISTS(SELECT 1 FROM commerce_settings s JOIN finance_charts c ON c.id=s.chart_id WHERE s.company_id=? AND s.chart_id=? AND c.base_currency='THB' AND s.inventory_account_id=?)";

/// The currency guard with `$n` binds: `[company_id, chart_id,
/// inventory_account_id]`.
pub const GUARD_FUNCTIONAL_CURRENCY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM commerce_settings s JOIN finance_charts c ON c.id=s.chart_id WHERE s.company_id=$1 AND s.chart_id=$2 AND c.base_currency='THB' AND s.inventory_account_id=$3)";

/// `PLAN_ACCOUNTING_PROFILE_APPROVED` with `$n` binds: `[company_id]`.
pub const PROFILE_APPROVED_SQL: &str =
    "SELECT * FROM manufacturing_accounting_profiles WHERE company_id=$1 AND status='approved'";

/// Sequential `?` -> `$n` conversion for frozen guard/lock plan SQL.
pub fn to_pg_binds(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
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

/// Retained commit key shape `/^[a-zA-Z0-9:_.-]{8,180}$/` (the router guard
/// alone is weaker: presence and length only).
pub fn valid_command_key(key: &str) -> bool {
    (8..=180).contains(&key.chars().count())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

fn key_required() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PRODUCTION_ORDER_UNAVAILABLE",
        "The production order command is unavailable.",
    )
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MANUFACTURING_ORDER_CONTEXT_CHANGED",
        "Review the production command before retrying.",
    )
}

fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PRODUCTION_SOURCE_CHANGED",
        "The original production source changed before commit.",
    )
}

fn work_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Current authority changed during this command.",
    )
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to another request.",
    )
}

fn receipt_binding_matches(
    actor: &ResolvedActor,
    operation: &str,
    record_id: &str,
    stored_operation: &str,
    stored_actor: &str,
    stored_record: &str,
    authority_json: Option<&str>,
) -> bool {
    if stored_operation != operation
        || stored_actor != actor.production.user_id
        || stored_record != record_id
    {
        return false;
    }
    let Some(text) = authority_json else {
        return true;
    };
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let scope_node = match value.get("scopeNodeId") {
        Some(Value::String(node)) => Some(node.as_str()),
        Some(Value::Null) | None => None,
        _ => return false,
    };
    value.get("companyId").and_then(Value::as_str) == Some(actor.production.company_id.as_str())
        && value.get("assignmentId").and_then(Value::as_str) == Some(actor.assignment_id.as_str())
        && value.get("role").and_then(Value::as_str) == Some(actor.role.as_str())
        && value.get("scopeKind").and_then(Value::as_str) == Some(actor.scope_kind.as_str())
        && scope_node == actor.scope_node_id.as_deref()
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_ACTOR_INVALID",
        "A current trusted command actor is required.",
    )
}

fn accounting_required() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ACCOUNTING_REQUIRED",
        "Finance must independently approve a production account map before materials or costs can be posted.",
    )
}

fn money_overflow() -> BusinessError {
    BusinessError::invalid(
        "MONEY_OVERFLOW",
        "Production costs exceed ledger precision.",
    )
}

/// The order id travels outside the parsed command (TS route reads raw
/// `i.id`); it must be a non-empty string of at most 200 chars.
pub fn order_id_from_input(input: &Value) -> Result<String, BusinessError> {
    let id = input
        .get("id")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty() && text.chars().count() <= 200)
        .ok_or_else(request_invalid)?;
    Ok(id.to_owned())
}

async fn ready(connection: &mut PgConnection) -> Result<(), ExecError> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("PRODUCTION_ORDER_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("PRODUCTION_ORDER_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Fence every S2 source table on the caller's serializable connection.
pub async fn lock_sources(connection: &mut PgConnection) -> Result<(), ExecError> {
    ready(connection).await?;
    sqlx::query(LOCK_SOURCES_SQL)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Whether the ledger is replaying a committed receipt or executing fresh.
/// Mirrors the workflow ledger disposition one-to-one for the composition
/// follow-up; replay purposes resolve to history in the purchase gate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProductionOrderDisposition {
    Execute,
    Replay,
}

/// Composition-owned purchased-package admission port. The gate reads the
/// current purchase state on the executor connection; replay disposition
/// maps to the history purpose there, never here.
pub trait ProductionOrderPurchaseGate: Send + Sync {
    fn verify<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ProductionOrderActor,
        command: &'a OrderCommand,
        disposition: ProductionOrderDisposition,
    ) -> ProductionOrderGateFuture<'a>;
}

pub type ProductionOrderPostingFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, ExecError>> + Send + 'a>>;

/// Facts for the retained report posting (TS `prepareManufacturingPosting`
/// phase `report`): the delta labor/overhead minor amounts of one order
/// version under one command key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportPostingRequest {
    pub key: String,
    pub order_id: String,
    pub order_version: i64,
    pub entry_date: String,
    pub labor_minor: i64,
    pub overhead_minor: i64,
}

impl ReportPostingRequest {
    pub fn total(&self) -> Option<i64> {
        self.labor_minor.checked_add(self.overhead_minor)
    }
}

/// Checked report delta total screened before the posting port is
/// reached: a negative component fails closed here instead of summing
/// to `<= 0` and skipping the journal silently.
fn checked_posting_total(labor_minor: i64, overhead_minor: i64) -> Option<i64> {
    if labor_minor < 0 || overhead_minor < 0 {
        return None;
    }
    labor_minor.checked_add(overhead_minor)
}

/// Journal binding prepared in `prepare` and persisted in `apply`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportPostingPrepared {
    pub journal_id: String,
    pub request: ReportPostingRequest,
}

/// Composition-owned report posting port. `prepare_report` validates the
/// posting facts and prepares the Finance journal on the caller's
/// connection without persisting it; `persist_report` persists the
/// journal together with the posting, cost-movement and money-snapshot
/// rows on the same connection. Both run inside the executor's one
/// serializable transaction, so any later failure rolls every row back.
/// A zero total never reaches this port; an unbound (deny) port refuses
/// every positive total fail-closed.
pub trait ProductionOrderReportPostingPort: Send + Sync {
    fn prepare_report<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ProductionOrderActor,
        assignment_id: &'a str,
        request: &'a ReportPostingRequest,
    ) -> ProductionOrderPostingFuture<'a, Option<ReportPostingPrepared>>;
    fn persist_report<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ProductionOrderActor,
        assignment_id: &'a str,
        prepared: &'a ReportPostingPrepared,
    ) -> ProductionOrderPostingFuture<'a, ()>;
}

/// Presence of an optional command-actor field, retained independently
/// of JSON null (mirrors the workflow ledger `CommandField`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Field<T> {
    Omitted,
    Null,
    Value(T),
}

/// Session/assignment revision facts bound into the receipt authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkAuthorityFacts {
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

/// Trusted facts the session port resolves for one command: the domain
/// production actor plus the assignment identity the ledger fingerprint
/// and receipt authority bind. Supplied by composition; never accepted
/// from the request body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedActor {
    pub production: ProductionOrderActor,
    pub assignment_id: String,
    pub role: String,
    pub branch: Field<String>,
    pub department: Field<String>,
    pub authority: Field<WorkAuthorityFacts>,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

/// Mirror of the workflow ledger actor validation.
pub fn validate_resolved(actor: &ResolvedActor) -> Result<(), ExecError> {
    let invalid = || ExecError::from(invalid_actor());
    if actor.role.is_empty()
        || actor.role.chars().count() > 128
        || actor.role.chars().any(char::is_control)
        || !matches!(
            actor.scope_kind.as_str(),
            "platform" | "holding" | "branch" | "department"
        )
    {
        return Err(invalid());
    }
    if let Field::Value(authority) = &actor.authority
        && (authority.session_id.is_empty()
            || authority.revision < 1
            || authority.assignment_version < 1
            || authority.revision > 9_007_199_254_740_991
            || authority.assignment_version > 9_007_199_254_740_991)
    {
        return Err(invalid());
    }
    Ok(())
}

fn json_text(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn push_field(parts: &mut Vec<String>, key: &str, value: &str) {
    parts.push(format!("\"{key}\":{}", json_text(value)));
}

fn push_presence(parts: &mut Vec<String>, key: &str, value: &Field<String>) {
    match value {
        Field::Omitted => {}
        Field::Null => parts.push(format!("\"{key}\":null")),
        Field::Value(text) => push_field(parts, key, text),
    }
}

fn authority_value(authority: &WorkAuthorityFacts) -> String {
    format!(
        "{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}",
        json_text(&authority.session_id),
        authority.revision,
        authority.assignment_version,
    )
}

/// Ledger fingerprint preimage, field order mirroring the workflow
/// `command_fingerprint` (`actor`, `assignment`, `role`, `authority`,
/// `company`, `branch`, `department`, `operation`, `recordId`, `input`)
/// with `input` embedded as the canonical wire JSON text. Unit-pinned
/// shape only; live parity with retained TS receipts is not claimed.
pub fn fingerprint_preimage(
    actor: &ResolvedActor,
    operation: &str,
    record_id: &str,
    wire: &str,
) -> String {
    let mut parts = Vec::new();
    push_field(&mut parts, "actor", &actor.production.user_id);
    push_field(&mut parts, "assignment", &actor.assignment_id);
    push_field(&mut parts, "role", &actor.role);
    match &actor.authority {
        Field::Omitted => {}
        Field::Null => parts.push("\"authority\":null".to_owned()),
        Field::Value(authority) => {
            parts.push(format!("\"authority\":{}", authority_value(authority)))
        }
    }
    push_field(&mut parts, "company", actor.production.company_id.as_str());
    push_presence(&mut parts, "branch", &actor.branch);
    push_presence(&mut parts, "department", &actor.department);
    push_field(&mut parts, "operation", operation);
    push_field(&mut parts, "recordId", record_id);
    parts.push(format!("\"input\":{wire}"));
    format!("{{{}}}", parts.join(","))
}

fn authority_fields(actor: &ResolvedActor) -> Vec<String> {
    let mut parts = Vec::new();
    push_field(&mut parts, "role", &actor.role);
    push_field(&mut parts, "assignmentId", &actor.assignment_id);
    if let Field::Value(authority) = &actor.authority {
        parts.push(format!(
            "\"sessionId\":{}",
            json_text(&authority.session_id)
        ));
        parts.push(format!("\"revision\":{}", authority.revision));
        parts.push(format!(
            "\"assignmentVersion\":{}",
            authority.assignment_version
        ));
    }
    parts
}

/// Receipt `authority_json` text, mirroring the workflow ledger
/// `receipt_authority` field order (the optional `iam` block is not
/// carried by this slice's session port).
pub fn receipt_authority_json(actor: &ResolvedActor) -> String {
    let mut parts = authority_fields(actor);
    push_field(
        &mut parts,
        "companyId",
        actor.production.company_id.as_str(),
    );
    push_presence(&mut parts, "branchId", &actor.branch);
    push_presence(&mut parts, "departmentId", &actor.department);
    push_field(&mut parts, "scopeKind", &actor.scope_kind);
    match &actor.scope_node_id {
        Some(node) => push_field(&mut parts, "scopeNodeId", node),
        None => parts.push("\"scopeNodeId\":null".to_owned()),
    }
    format!("{{{}}}", parts.join(","))
}

/// Outbox `payload_json` text, mirroring the workflow ledger outbox
/// payload field order (`authority`, `id`, `state`, `companyId`,
/// `branchId`, `departmentId`, `version`).
pub fn outbox_payload_json(
    actor: &ResolvedActor,
    record_id: &str,
    version: i64,
    state: &str,
) -> String {
    let mut parts = vec![format!(
        "\"authority\":{{{}}}",
        authority_fields(actor).join(",")
    )];
    push_field(&mut parts, "id", record_id);
    push_field(&mut parts, "state", state);
    push_field(
        &mut parts,
        "companyId",
        actor.production.company_id.as_str(),
    );
    push_presence(&mut parts, "branchId", &actor.branch);
    push_presence(&mut parts, "departmentId", &actor.department);
    parts.push(format!("\"version\":{version}"));
    format!("{{{}}}", parts.join(","))
}

/// Composition-owned session port: resolves the Account proof and Holding
/// workspace from the inbound headers (now carried on the request) into the
/// domain actor. No owner-local default exists.
pub trait ProductionOrderActorSource: Send + Sync {
    fn resolve<'a>(
        &'a self,
        request: &'a ProductionOrderHttpRequest<'a>,
        command: &'a OrderCommand,
    ) -> ProductionOrderHttpFuture<'a, ResolvedActor>;
}

/// Authority facts for one command: the resolved actor plus the exact
/// request identity (key, operation, record id, canonical wire) the ledger
/// fingerprint binds. `authorize` re-checks that identity before any
/// purchase verification, mirroring the composition ledger authority.
pub struct ProductionOrderAuthority {
    actor: ResolvedActor,
    command: OrderCommand,
    key: String,
    operation: String,
    record_id: String,
    wire: String,
    gate: Arc<dyn ProductionOrderPurchaseGate>,
}

impl ProductionOrderAuthority {
    pub fn new(
        actor: ResolvedActor,
        command: OrderCommand,
        key: &str,
        order_id: &str,
        gate: Arc<dyn ProductionOrderPurchaseGate>,
    ) -> Self {
        Self {
            operation: command.operation(),
            wire: command.canonical_wire(),
            actor,
            command,
            key: key.to_owned(),
            record_id: order_id.to_owned(),
            gate,
        }
    }

    pub fn actor(&self) -> &ProductionOrderActor {
        &self.actor.production
    }

    pub fn facts(&self) -> &ResolvedActor {
        &self.actor
    }

    /// Exact request-identity check: key, operation, record id and wire
    /// must equal the facts this authority was built from.
    pub fn authorize(
        &self,
        key: &str,
        operation: &str,
        record_id: &str,
        wire: &str,
    ) -> Result<(), ExecError> {
        if self.key != key
            || self.operation != operation
            || self.record_id != record_id
            || self.wire != wire
        {
            return Err(context_changed().into());
        }
        Ok(())
    }

    /// Delegate purchased-package admission to the composition gate.
    pub async fn verify(
        &self,
        connection: &mut PgConnection,
        disposition: ProductionOrderDisposition,
    ) -> Result<(), ExecError> {
        self.gate
            .verify(
                connection,
                &self.actor.production,
                &self.command,
                disposition,
            )
            .await
    }

    pub async fn lock_sources(&self, connection: &mut PgConnection) -> Result<(), ExecError> {
        lock_sources(connection).await
    }
}

/// Approved accounting profile facts `apply` binds into the profile and
/// functional-currency guards (report only).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountingProfileFacts {
    pub id: String,
    pub version: i64,
    pub chart_id: String,
    pub inventory_account_id: String,
}

/// Owner effects for one command on the caller's connection: read-only
/// `prepare` (application plan plus captured warehouse/specification/status
/// facts the plan drops), `apply` in retained TS step order, and `retain`
/// re-asserting the written status/version before commit.
pub struct ProductionOrderEffects {
    actor: ProductionOrderActor,
    assignment_id: String,
    posting: Arc<dyn ProductionOrderReportPostingPort>,
    command: OrderCommand,
    order_id: String,
    key: String,
    now: TimestampMillis,
    plan: Option<OrderCommandPlan>,
    warehouse_id: Option<String>,
    specification_id: Option<String>,
    row_status: String,
    profile: Option<AccountingProfileFacts>,
    prepared_posting: Option<ReportPostingPrepared>,
}

impl ProductionOrderEffects {
    pub fn new(
        actor: ProductionOrderActor,
        assignment_id: &str,
        command: OrderCommand,
        order_id: &str,
        key: &str,
        now: TimestampMillis,
        posting: Arc<dyn ProductionOrderReportPostingPort>,
    ) -> Self {
        Self {
            actor,
            assignment_id: assignment_id.to_owned(),
            posting,
            command,
            order_id: order_id.to_owned(),
            key: key.to_owned(),
            now,
            plan: None,
            warehouse_id: None,
            specification_id: None,
            row_status: String::new(),
            profile: None,
            prepared_posting: None,
        }
    }

    pub fn plan(&self) -> Option<&OrderCommandPlan> {
        self.plan.as_ref()
    }

    pub async fn lock_sources(&mut self, connection: &mut PgConnection) -> Result<(), ExecError> {
        lock_sources(connection).await
    }

    /// Read-only preparation: run the retained application plan, then
    /// re-read the scoped order on the same connection to capture the
    /// warehouse/specification/status facts `apply` binds (the plan drops
    /// them). For `report`, read the approved accounting profile (a
    /// missing profile fails 422 exactly as retained TS); when the posting
    /// total is positive, the composition posting port prepares the Finance
    /// journal on this connection (its writes persist in `apply`, inside
    /// the same transaction) and the prepared journal id joins the plan
    /// result. Attachment-bearing plans fail closed for the S4
    /// evidence slice. Native-owned actions already fail closed inside
    /// the plan.
    pub async fn prepare(&mut self, connection: &mut PgConnection) -> Result<(), ExecError> {
        ready(connection).await?;
        let mut plan = {
            let mut repo = PgProductionOrderRead::new(connection);
            change_manufacturing_order(
                &self.actor,
                &mut repo,
                &self.order_id,
                &self.command,
                &self.key,
                self.now,
            )
            .await?
        };
        if plan.posting.is_some() != plan.output_report.is_some() {
            return Err(unavailable().into());
        }
        if let Some(posting) = plan.posting.clone() {
            let row = sqlx::query(PROFILE_APPROVED_SQL)
                .bind(self.actor.company_id.as_str())
                .fetch_optional(&mut *connection)
                .await?;
            let Some(row) = row else {
                return Err(accounting_required().into());
            };
            self.profile = Some(AccountingProfileFacts {
                id: row.try_get("id")?,
                version: row.try_get("version")?,
                chart_id: row.try_get("chart_id")?,
                inventory_account_id: row.try_get("inventory_account_id")?,
            });
            let total = checked_posting_total(posting.labor_minor, posting.overhead_minor)
                .ok_or_else(|| ExecError::from(money_overflow()))?;
            if total > 0 {
                let request = ReportPostingRequest {
                    key: self.key.clone(),
                    order_id: self.order_id.clone(),
                    order_version: posting.order_version,
                    entry_date: posting.entry_date.clone(),
                    labor_minor: posting.labor_minor,
                    overhead_minor: posting.overhead_minor,
                };
                let prepared = self
                    .posting
                    .prepare_report(
                        &mut *connection,
                        &self.actor,
                        &self.assignment_id,
                        &request,
                    )
                    .await?
                    .ok_or_else(|| ExecError::from(unavailable()))?;
                plan.journal_id = Some(prepared.journal_id.clone());
                self.prepared_posting = Some(prepared);
            }
        }
        if plan.attachment.is_some() {
            return Err(unavailable().into());
        }
        let scoped = {
            let mut repo = PgProductionOrderRead::new(connection);
            repo.scoped_order(
                &self.order_id,
                &self.actor.company_id,
                self.actor.branch_id.as_deref(),
            )
            .await?
        }
        .ok_or_else(|| ExecError::from(version_conflict()))?;
        self.warehouse_id = scoped.warehouse_id;
        self.specification_id = scoped.specification_id;
        self.row_status = scoped.status;
        self.plan = Some(plan);
        Ok(())
    }

    /// Retained `steps` order (`production.ts` seed then per-action steps,
    /// transition, event): lock the order row, version guard, per-action
    /// guards/writes reusing `kind_sql` texts verbatim, transition, event.
    /// Guard-false maps to the retained reload conflict (composition
    /// precedent); the lead confirms against TS assertion surfacing.
    pub async fn apply(&mut self, connection: &mut PgConnection) -> Result<(), ExecError> {
        ready(connection).await?;
        let plan = self.plan.clone().ok_or_else(|| {
            ExecError::from(PersistenceError::new(
                "PRODUCTION_ORDER_APPLY_BEFORE_PREPARE",
            ))
        })?;
        let expected = self.command.expected_version;
        let locked = sqlx::query_scalar::<_, String>(LOCK_ORDER_SQL)
            .bind(&self.order_id)
            .fetch_optional(&mut *connection)
            .await?;
        if locked.is_none() {
            return Err(order_not_found().into());
        }
        let version_ok = sqlx::query_scalar::<_, bool>(GUARD_ORDER_VERSION_SQL)
            .bind(&self.order_id)
            .bind(expected)
            .bind(&self.row_status)
            .fetch_one(&mut *connection)
            .await?;
        if !version_ok {
            return Err(version_conflict().into());
        }
        if plan.action == OrderAction::Reserve {
            let warehouse = self
                .warehouse_id
                .clone()
                .ok_or_else(|| ExecError::from(version_conflict()))?;
            for (n, requirement) in plan.reservations.iter().enumerate() {
                sqlx::query(STOCK_LOCK_SQL)
                    .bind(&warehouse)
                    .bind(&requirement.product_id)
                    .execute(&mut *connection)
                    .await?;
                let available = sqlx::query_scalar::<_, bool>(STOCK_AVAILABILITY_GUARD_SQL)
                    .bind(&warehouse)
                    .bind(&requirement.product_id)
                    .bind(&warehouse)
                    .bind(&requirement.product_id)
                    .bind(requirement.required_milli)
                    .fetch_one(&mut *connection)
                    .await?;
                if !available {
                    return Err(version_conflict().into());
                }
                if plan.refresh_reservations {
                    let refreshed = sqlx::query(REFRESH_RESERVATION_SQL)
                        .bind(requirement.required_milli)
                        .bind(self.command.expires_at.unwrap_or(0))
                        .bind(&self.order_id)
                        .bind(&requirement.product_id)
                        .bind(self.now.get())
                        .execute(&mut *connection)
                        .await?;
                    if refreshed.rows_affected() != 1 {
                        return Err(version_conflict().into());
                    }
                } else {
                    sqlx::query(kind_sql("order_reservation"))
                        .bind(format!("mfg-reservation-{}-{n}", self.key))
                        .bind(&self.order_id)
                        .bind(&warehouse)
                        .bind(&requirement.product_id)
                        .bind(requirement.required_milli)
                        .bind(self.command.expires_at.unwrap_or(0))
                        .bind(&self.actor.user_id)
                        .bind(self.now.get())
                        .execute(&mut *connection)
                        .await?;
                }
            }
        }
        if plan.action == OrderAction::FailQc {
            let independent = sqlx::query_scalar::<_, bool>(GUARD_INDEPENDENT_QC_SQL)
                .bind(&self.order_id)
                .bind(expected)
                .bind(&self.actor.user_id)
                .fetch_one(&mut *connection)
                .await?;
            if !independent {
                return Err(version_conflict().into());
            }
        }
        if let Some(operation) = &plan.operation_event {
            let specification = self
                .specification_id
                .clone()
                .ok_or_else(|| ExecError::from(version_conflict()))?;
            let sequenced = sqlx::query_scalar::<_, bool>(GUARD_ROUTING_SEQUENCE_SQL)
                .bind(&specification)
                .bind(operation.ordinal)
                .bind(&self.order_id)
                .fetch_one(&mut *connection)
                .await?;
            if !sequenced {
                return Err(version_conflict().into());
            }
            sqlx::query(kind_sql("order_operation_event"))
                .bind(format!("mfg-operation-event-{}", self.key))
                .bind(&self.order_id)
                .bind(&operation.operation_id)
                .bind(plan.version)
                .bind(operation.labor_minutes)
                .bind(operation.machine_minutes)
                .bind(&self.command.reason)
                .bind(&self.actor.user_id)
                .bind(self.now.get())
                .execute(&mut *connection)
                .await?;
        }
        if let Some(report) = &plan.output_report {
            let specification = self
                .specification_id
                .clone()
                .ok_or_else(|| ExecError::from(version_conflict()))?;
            let profile = self
                .profile
                .clone()
                .ok_or_else(|| ExecError::from(version_conflict()))?;
            let routing_ok = sqlx::query_scalar::<_, bool>(GUARD_COMPLETED_ROUTING_SQL)
                .bind(&specification)
                .bind(&self.order_id)
                .fetch_one(&mut *connection)
                .await?;
            if !routing_ok {
                return Err(version_conflict().into());
            }
            let profile_ok = sqlx::query_scalar::<_, bool>(GUARD_APPROVED_PROFILE_SQL)
                .bind(&profile.id)
                .bind(self.actor.company_id.as_str())
                .bind(profile.version)
                .fetch_one(&mut *connection)
                .await?;
            if !profile_ok {
                return Err(version_conflict().into());
            }
            let currency_ok = sqlx::query_scalar::<_, bool>(GUARD_FUNCTIONAL_CURRENCY_SQL)
                .bind(self.actor.company_id.as_str())
                .bind(&profile.chart_id)
                .bind(&profile.inventory_account_id)
                .fetch_one(&mut *connection)
                .await?;
            if !currency_ok {
                return Err(version_conflict().into());
            }
            sqlx::query(kind_sql("order_output_report"))
                .bind(report.output_milli)
                .bind(report.scrap_milli)
                .bind(report.labor_cost_minor_total)
                .bind(report.overhead_cost_minor_total)
                .bind(&self.order_id)
                .execute(&mut *connection)
                .await?;
            if let Some(prepared) = self.prepared_posting.clone() {
                self.posting
                    .persist_report(
                        &mut *connection,
                        &self.actor,
                        &self.assignment_id,
                        &prepared,
                    )
                    .await?;
            }
        }
        sqlx::query(kind_sql("order_transition"))
            .bind(plan.status)
            .bind(self.now.get())
            .bind(&self.order_id)
            .execute(&mut *connection)
            .await?;
        sqlx::query(kind_sql("order_event"))
            .bind(format!("mfg-event-{}", self.key))
            .bind(&self.order_id)
            .bind(plan.version)
            .bind(plan.action.as_str())
            .bind(&self.actor.user_id)
            .bind(&self.command.reason)
            .bind(plan.status)
            .bind(self.command.canonical_wire())
            .bind(self.now.get())
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    /// Post-apply witness: the scoped order must now carry exactly the
    /// planned status/version, else the source changed under this unit.
    pub async fn retain(&mut self, connection: &mut PgConnection) -> Result<(), ExecError> {
        ready(connection).await?;
        let plan = self.plan.clone().ok_or_else(|| {
            ExecError::from(PersistenceError::new(
                "PRODUCTION_ORDER_APPLY_BEFORE_PREPARE",
            ))
        })?;
        let mut repo = PgProductionOrderRead::new(connection);
        let scoped = repo
            .scoped_order(
                &self.order_id,
                &self.actor.company_id,
                self.actor.branch_id.as_deref(),
            )
            .await?
            .ok_or_else(|| ExecError::from(source_changed()))?;
        if scoped.status != plan.status || scoped.version != plan.version {
            return Err(source_changed().into());
        }
        Ok(())
    }

    /// Retained `{id,status,version,journalId}` result. `journalId` is
    /// the report posting port's prepared journal, or null for zero-cost
    /// reports and non-report actions.
    pub fn result_value(&self) -> Result<Value, ExecError> {
        match &self.plan {
            Some(plan) => Ok(plan.result_value()),
            None => Err(PersistenceError::new("PRODUCTION_ORDER_APPLY_BEFORE_PREPARE").into()),
        }
    }
}

async fn sha_hex(connection: &mut PgConnection, preimage: &str) -> Result<String, ExecError> {
    Ok(
        sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
            .bind(preimage)
            .fetch_one(&mut *connection)
            .await?,
    )
}

async fn resolve_current(
    actors: &dyn ProductionOrderActorSource,
    request: &ProductionOrderHttpRequest<'_>,
    command: &OrderCommand,
    company: &CompanyId,
) -> Result<ResolvedActor, ExecError> {
    let resolved = actors
        .resolve(request, command)
        .await
        .map_err(ExecError::from)?;
    validate_resolved(&resolved)?;
    if resolved.production.company_id != *company {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "The command belongs to another Company.",
        )
        .into());
    }
    Ok(resolved)
}

async fn require_same(
    actors: &dyn ProductionOrderActorSource,
    request: &ProductionOrderHttpRequest<'_>,
    command: &OrderCommand,
    company: &CompanyId,
    baseline: &ResolvedActor,
) -> Result<(), ExecError> {
    let again = resolve_current(actors, request, command, company).await?;
    if again != *baseline {
        return Err(work_context_changed().into());
    }
    Ok(())
}

/// Pool-backed `ProductionOrderHttpBackend`: one serializable Holding
/// transaction mirroring the workflow ledger `execute` sequence (lock
/// sources, authorize, receipt replay read, purchase verify, prepare,
/// fingerprint + receipt insert, apply, audit/outbox, retain, assertion
/// cleanup). Fresh authority/effects are built per attempt because the
/// unit may retry its callback. Persistence failures surface as the
/// unavailable business error.
pub struct PgProductionOrderBackend {
    pool: DatabasePool,
    company: CompanyId,
    actors: Arc<dyn ProductionOrderActorSource>,
    gate: Arc<dyn ProductionOrderPurchaseGate>,
    posting: Arc<dyn ProductionOrderReportPostingPort>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgProductionOrderBackend {
    pub fn new(
        pool: DatabasePool,
        company: CompanyId,
        actors: Arc<dyn ProductionOrderActorSource>,
        gate: Arc<dyn ProductionOrderPurchaseGate>,
        posting: Arc<dyn ProductionOrderReportPostingPort>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            pool,
            company,
            actors,
            gate,
            posting,
            clock,
        }
    }
}

impl ProductionOrderHttpBackend for PgProductionOrderBackend {
    fn change_order<'a>(
        &'a self,
        request: ProductionOrderHttpRequest<'a>,
        command: &'a OrderCommand,
        input: Value,
        key: &'a str,
    ) -> ProductionOrderHttpFuture<'a, Value> {
        Box::pin(async move {
            let order_id = order_id_from_input(&input)?;
            if !valid_command_key(key) {
                return Err(key_required());
            }
            let command_owned = command.clone();
            let operation = command_owned.operation();
            let wire = command_owned.canonical_wire();
            let gate = self.gate.clone();
            let posting = self.posting.clone();
            let actors = self.actors.clone();
            let company = self.company.clone();
            let host = request.host.to_owned();
            let slug = request.holding_slug.to_owned();
            let headers = request.headers.clone();
            let now = self.clock.now();
            let key_owned = key.to_owned();
            let unit = PgUnitOfWork::new(self.pool.clone());
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actors = actors.clone();
                let command_owned = command_owned.clone();
                let gate = gate.clone();
                let posting = posting.clone();
                let company = company.clone();
                let host = host.clone();
                let slug = slug.clone();
                let headers = headers.clone();
                let key_owned = key_owned.clone();
                let order_id = order_id.clone();
                let operation = operation.clone();
                let wire = wire.clone();
                Box::pin(async move {
                    let probe = ProductionOrderHttpRequest {
                        host: &host,
                        holding_slug: &slug,
                        headers: &headers,
                    };
                    lock_sources(&mut *connection).await?;
                    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                        .bind(format!("workflow.command:{key_owned}"))
                        .execute(&mut *connection)
                        .await?;
                    let current =
                        resolve_current(&*actors, &probe, &command_owned, &company).await?;
                    let authority = ProductionOrderAuthority::new(
                        current.clone(),
                        command_owned.clone(),
                        &key_owned,
                        &order_id,
                        gate,
                    );
                    authority.authorize(&key_owned, &operation, &order_id, &wire)?;
                    let row = sqlx::query(
                        "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json FROM command_receipts WHERE command_id=$1 FOR SHARE",
                    )
                    .bind(&key_owned)
                    .fetch_optional(&mut *connection)
                    .await?;
                    if let Some(row) = row {
                        let stored_hash: String = row.try_get("request_hash")?;
                        let digest = sha_hex(
                            &mut *connection,
                            &fingerprint_preimage(&current, &operation, &order_id, &wire),
                        )
                        .await?;
                        if stored_hash != digest {
                            return Err(idempotency_conflict().into());
                        }
                        let stored_operation: String = row.try_get("operation")?;
                        let stored_actor: String = row.try_get("actor_id")?;
                        let stored_record: String = row.try_get("record_id")?;
                        let stored_authority: Option<String> = row.try_get("authority_json")?;
                        if !receipt_binding_matches(
                            &current,
                            &operation,
                            &order_id,
                            &stored_operation,
                            &stored_actor,
                            &stored_record,
                            stored_authority.as_deref(),
                        ) {
                            return Err(idempotency_conflict().into());
                        }
                        authority
                            .verify(&mut *connection, ProductionOrderDisposition::Replay)
                            .await?;
                        require_same(&*actors, &probe, &command_owned, &company, &current).await?;
                        let stored: Option<String> = row.try_get("result_json")?;
                        let stored = stored.ok_or_else(|| {
                            ExecError::from(PersistenceError::new(
                                "PRODUCTION_ORDER_RECEIPT_INVALID",
                            ))
                        })?;
                        return serde_json::from_str(&stored).map_err(|_| {
                            ExecError::from(PersistenceError::new(
                                "PRODUCTION_ORDER_RECEIPT_INVALID",
                            ))
                        });
                    }
                    authority
                        .verify(&mut *connection, ProductionOrderDisposition::Execute)
                        .await?;
                    require_same(&*actors, &probe, &command_owned, &company, &current).await?;
                    let mut effects = ProductionOrderEffects::new(
                        current.production.clone(),
                        current.assignment_id.as_str(),
                        command_owned.clone(),
                        &order_id,
                        &key_owned,
                        now,
                        posting,
                    );
                    effects.prepare(&mut *connection).await?;
                    let plan = effects.plan().cloned().ok_or_else(|| {
                        ExecError::from(PersistenceError::new(
                            "PRODUCTION_ORDER_APPLY_BEFORE_PREPARE",
                        ))
                    })?;
                    if !(0..=9_007_199_254_740_991).contains(&plan.version) {
                        return Err(BusinessError::invalid(
                            "COMMAND_OUTPUT_INVALID",
                            "Provide a valid owner result version.",
                        )
                        .into());
                    }
                    authority
                        .verify(&mut *connection, ProductionOrderDisposition::Execute)
                        .await?;
                    require_same(&*actors, &probe, &command_owned, &company, &current).await?;
                    let digest = sha_hex(
                        &mut *connection,
                        &fingerprint_preimage(&current, &operation, &order_id, &wire),
                    )
                    .await?;
                    let result_json = serde_json::to_string(&plan.result_value()).map_err(|_| {
                        ExecError::from(PersistenceError::new("PRODUCTION_ORDER_RESULT_INVALID"))
                    })?;
                    let inserted: String = sqlx::query_scalar("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash")
                        .bind(&key_owned)
                        .bind(&operation)
                        .bind(current.production.user_id.as_str())
                        .bind(&digest)
                        .bind(&order_id)
                        .bind(&result_json)
                        .bind(now.get())
                        .bind(receipt_authority_json(&current))
                        .fetch_one(&mut *connection)
                        .await?;
                    if inserted != digest {
                        return Err(idempotency_conflict().into());
                    }
                    effects.apply(&mut *connection).await?;
                    let aggregate = operation.split('.').take(2).collect::<Vec<_>>().join("_");
                    sqlx::query("INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$4,$8,(SELECT authority_json FROM command_receipts WHERE command_id=$1))")
                        .bind(&key_owned)
                        .bind(current.production.user_id.as_str())
                        .bind(current.assignment_id.as_str())
                        .bind(&operation)
                        .bind(&aggregate)
                        .bind(&order_id)
                        .bind(plan.version)
                        .bind(now.get())
                        .execute(&mut *connection)
                        .await?;
                    let payload = outbox_payload_json(&current, &order_id, plan.version, plan.status);
                    sqlx::query("INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)")
                        .bind(&key_owned)
                        .bind(&operation)
                        .bind(&aggregate)
                        .bind(&order_id)
                        .bind(plan.version)
                        .bind(payload)
                        .bind(now.get())
                        .execute(&mut *connection)
                        .await?;
                    effects.retain(&mut *connection).await?;
                    authority
                        .verify(&mut *connection, ProductionOrderDisposition::Execute)
                        .await?;
                    sqlx::query("DELETE FROM command_assertions WHERE command_id=$1")
                        .bind(&key_owned)
                        .execute(&mut *connection)
                        .await?;
                    require_same(&*actors, &probe, &command_owned, &company, &current).await?;
                    effects.result_value()
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

/// Session failure when no current trusted actor resolves. Mirrors the
/// retained `requireWorkContext` refusal (401) and the collaboration
/// calendar-actor precedent; malformed verified facts keep the executor
/// `COMMAND_ACTOR_INVALID` refusal via [`validate_resolved`].
fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn actor_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_CONFIGURATION_INVALID",
        "Use an exact registered Holding host, slug and company.",
    )
}

/// Commercial denial in enforced mode, exactly the purchase boundary's
/// `PACKAGE_CAPABILITY_CHANGED` conflict.
fn package_capability_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PACKAGE_CAPABILITY_CHANGED",
        "Package access changed. Reload and review before retrying.",
    )
}

/// Replay resolves to the history purpose; fresh work follows the retained
/// command purpose (`reserve` is new work, everything else settles).
pub fn purchase_purpose(
    command: &OrderCommand,
    disposition: ProductionOrderDisposition,
) -> CapabilityPurpose {
    match disposition {
        ProductionOrderDisposition::Replay => CapabilityPurpose::History,
        ProductionOrderDisposition::Execute => match command.purpose() {
            "new-work" => CapabilityPurpose::NewWork,
            _ => CapabilityPurpose::SettleExisting,
        },
    }
}

/// Fail-closed report posting port: no configured Finance posting port,
/// no positive report posting. A zero total never reaches this port
/// through the executor; it still admits nothing here.
pub struct DenyProductionOrderReportPostingPort;

impl ProductionOrderReportPostingPort for DenyProductionOrderReportPostingPort {
    fn prepare_report<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a ProductionOrderActor,
        _: &'a str,
        request: &'a ReportPostingRequest,
    ) -> ProductionOrderPostingFuture<'a, Option<ReportPostingPrepared>> {
        Box::pin(async move {
            if request.total() == Some(0) {
                Ok(None)
            } else {
                Err(unavailable().into())
            }
        })
    }

    fn persist_report<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a ProductionOrderActor,
        _: &'a str,
        _: &'a ReportPostingPrepared,
    ) -> ProductionOrderPostingFuture<'a, ()> {
        Box::pin(async move { Err(unavailable().into()) })
    }
}

/// Fail-closed purchase gate: no configured Commercial verification, no
/// admission. Composition mounts this only until a holding, mode and
/// catalogue are bound; it never admits a command.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyProductionOrderPurchaseGate;

impl ProductionOrderPurchaseGate for DenyProductionOrderPurchaseGate {
    fn verify<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a ProductionOrderActor,
        _: &'a OrderCommand,
        _: ProductionOrderDisposition,
    ) -> ProductionOrderGateFuture<'a> {
        Box::pin(async move { Err(unavailable().into()) })
    }
}

/// Production purchase gate over the Commercial public purchase reader:
/// reads the current Company grants/history on the executor connection
/// and decides every retained command capability under the command
/// purpose (history on replay). Disabled mode admits without a read,
/// mirroring the boundary's `None`; shadow mode reads but never denies;
/// enforced mode denies with `PACKAGE_CAPABILITY_CHANGED`. The boundary's
/// assertion rows and shadow telemetry have no channel in this port (the
/// executor owns `command_assertions` cleanup by key), and the reader
/// path omits the boundary's JS-number grant normalization, which only
/// differs beyond the JS safe-integer range.
pub struct CommercialProductionOrderPurchaseGate {
    holding: HoldingId,
    mode: PackageEnforcementMode,
}

impl CommercialProductionOrderPurchaseGate {
    pub fn new(holding: HoldingId, mode: PackageEnforcementMode) -> Self {
        Self { holding, mode }
    }

    pub fn mode(&self) -> PackageEnforcementMode {
        self.mode
    }
}

impl ProductionOrderPurchaseGate for CommercialProductionOrderPurchaseGate {
    fn verify<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ProductionOrderActor,
        command: &'a OrderCommand,
        disposition: ProductionOrderDisposition,
    ) -> ProductionOrderGateFuture<'a> {
        Box::pin(async move {
            if self.mode == PackageEnforcementMode::Disabled {
                return Ok(());
            }
            let catalogue = current_package_catalogue().map_err(|_| unavailable())?;
            let company = actor.company_id.clone();
            let purpose = purchase_purpose(command, disposition);
            let now: i64 = sqlx::query_scalar(
                "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
            )
            .fetch_one(&mut *connection)
            .await?;
            let facts = {
                let mut reader = PgCompanyPurchaseReader::new(
                    self.holding.clone(),
                    company.clone(),
                    connection,
                    &catalogue,
                );
                reader.read(&company).await?
            };
            for capability in command.capabilities() {
                let decision = catalogue.purchased_capability(
                    &facts.grants,
                    company.as_str(),
                    capability,
                    purpose,
                    now,
                    &facts.history,
                );
                if self.mode == PackageEnforcementMode::Enforced && !decision.allowed {
                    return Err(package_capability_changed().into());
                }
            }
            Ok(())
        })
    }
}

/// Identity facts verified inside the authorizer unit; the only source
/// from which [`SessionProductionOrderActorSource`] mints an actor.
#[derive(Clone, Debug, PartialEq)]
pub struct ProductionOrderIdentityFacts {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

/// Session-proof input built only from validated bridge facts: the exact
/// registered host, the pinned Company, the raw Cookie header, the
/// gateway workspace slugs and the retained command permission.
pub struct ProductionOrderIdentityRequest<'a> {
    pub host: &'a str,
    pub company_id: &'a str,
    pub cookie: &'a str,
    pub branch_slug: Option<&'a str>,
    pub department_slug: Option<&'a str>,
    pub permission: &'a str,
}

/// Identity port composition binds to [`SessionProductionOrderActorSource`].
/// The production implementation is [`HoldingProductionOrderIdentityPort`];
/// tests use a fixed-facts fake (no database).
pub trait ProductionOrderIdentityPort: Send + Sync {
    fn resolve_facts<'a>(
        &'a self,
        request: ProductionOrderIdentityRequest<'a>,
    ) -> ProductionOrderHttpFuture<'a, ProductionOrderIdentityFacts>;
}

fn facts_from_context(actor: &AuthorizedWorkContext) -> ProductionOrderIdentityFacts {
    let selection = actor.selection();
    let assignment = selection.assignment();
    let workspace = selection.workspace();
    ProductionOrderIdentityFacts {
        user_id: actor.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        session_id: actor.session_id().as_str().to_owned(),
        revision: selection.revision(),
        assignment_version: assignment.version,
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        permissions: actor.command_iam_metadata().permissions.clone(),
        modules: actor.modules().to_vec(),
        expires_at: actor.expires_at(),
        scope_kind: assignment.scope_kind.as_str().to_owned(),
        scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
    }
}

/// Production identity port over `HoldingWorkAuthorizer`, mirroring the
/// composition `ManufacturingService` access shape and the collaboration
/// calendar identity port: the canonical inbound parser turns the exact
/// Host/Cookie headers into a `DeviceProof`, and the authorizer verifies
/// the current session, selected assignment and role in its own unit.
pub struct HoldingProductionOrderIdentityPort {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: AccountPolicy,
}

impl HoldingProductionOrderIdentityPort {
    pub fn new(authorizer: Arc<HoldingWorkAuthorizer>, policy: AccountPolicy) -> Self {
        Self { authorizer, policy }
    }
}

impl ProductionOrderIdentityPort for HoldingProductionOrderIdentityPort {
    fn resolve_facts<'a>(
        &'a self,
        request: ProductionOrderIdentityRequest<'a>,
    ) -> ProductionOrderHttpFuture<'a, ProductionOrderIdentityFacts> {
        Box::pin(async move {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::HOST,
                HeaderValue::from_str(request.host).map_err(|_| unavailable())?,
            );
            headers.insert(
                header::COOKIE,
                HeaderValue::from_str(request.cookie).map_err(|_| unauthenticated())?,
            );
            let parsed = parse_inbound_account_request(&self.policy, &headers)?;
            if !matches!(parsed.audience(), RequestAudience::Holding { .. }) {
                return Err(unauthenticated());
            }
            let workspace = HoldingWorkspaceRequest {
                company_id: CompanyId::new(request.company_id.to_owned())?,
                branch_slug: request.branch_slug.map(str::to_owned),
                department_slug: request.department_slug.map(str::to_owned),
                expected: None,
                mutation: false,
            };
            let access = WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::Exact(request.permission.to_owned()),
                module: Some("manufacturing".to_owned()),
                destination: "manufacturing".to_owned(),
                api: true,
            };
            self.authorizer
                .execute(
                    request.host,
                    parsed.into_proof(),
                    workspace,
                    access,
                    |_connection: &mut PgConnection, actor: &AuthorizedWorkContext| {
                        let facts = facts_from_context(actor);
                        Box::pin(async move { Ok(facts) })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(e) => e,
                    PgTransactionError::Persistence(_) => unavailable(),
                })
        })
    }
}

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

/// The one value of a header, or `None` when absent, duplicated or not
/// visible text, so callers fail closed on every drift shape.
fn unique_header_text(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok()
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.chars().count() <= 253
        && !host
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '@'))
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

/// Map verified identity facts to the trusted [`ResolvedActor`] for the
/// pinned Company. A foreign Company is an authentication refusal; every
/// other malformed fact keeps the executor `COMMAND_ACTOR_INVALID`
/// refusal through [`validate_resolved`].
pub fn resolved_actor_from_facts(
    facts: &ProductionOrderIdentityFacts,
    company: &CompanyId,
) -> Result<ResolvedActor, BusinessError> {
    if facts.company_id != company.as_str() {
        return Err(unauthenticated());
    }
    let resolved = ResolvedActor {
        production: ProductionOrderActor {
            user_id: facts.user_id.clone(),
            company_id: company.clone(),
            branch_id: facts.branch_id.clone(),
            modules: facts.modules.clone(),
            permissions: facts.permissions.clone(),
            expires_at: facts.expires_at,
        },
        assignment_id: facts.assignment_id.clone(),
        role: facts.role.clone(),
        branch: match &facts.branch_id {
            Some(branch) => Field::Value(branch.clone()),
            None => Field::Omitted,
        },
        department: match &facts.department_id {
            Some(department) => Field::Value(department.clone()),
            None => Field::Omitted,
        },
        authority: Field::Value(WorkAuthorityFacts {
            session_id: facts.session_id.clone(),
            revision: facts.revision,
            assignment_version: facts.assignment_version,
        }),
        scope_kind: facts.scope_kind.clone(),
        scope_node_id: facts.scope_node_id.clone(),
    };
    validate_resolved(&resolved).map_err(|error| match error {
        PgTransactionError::Business(e) => e,
        PgTransactionError::Persistence(_) => invalid_actor(),
    })?;
    Ok(resolved)
}

/// Fail-closed actor source: no session port bound, no actor. Safe to
/// mount before composition supplies the session-backed source.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyProductionOrderActorSource;

impl ProductionOrderActorSource for DenyProductionOrderActorSource {
    fn resolve<'a>(
        &'a self,
        _: &'a ProductionOrderHttpRequest<'a>,
        _: &'a OrderCommand,
    ) -> ProductionOrderHttpFuture<'a, ResolvedActor> {
        Box::pin(async move { Err(unauthenticated()) })
    }
}

/// Session-backed [`ProductionOrderActorSource`]: resolves the Account
/// session through a [`ProductionOrderIdentityPort`] instead of trusting
/// gateway-claimed identity fields. The pinned host/slug/company, the
/// gateway context-company claim and the raw Cookie header are required
/// and binder-checked against the verified facts; any missing,
/// duplicated, foreign or malformed value fails closed before an actor
/// exists. Branch/department workspace slugs, when the gateway sent
/// exactly one each, ride into the authorizer workspace request, which
/// verifies them against the stored selection.
///
/// Binding map for the composition mount (one per registered Holding):
/// `Arc::new(SessionProductionOrderActorSource::new(Arc::new(HoldingProductionOrderIdentityPort::new(authorizer, policy)), host, holding_slug, company)?)`
/// passed as the `actors` argument of `PgProductionOrderBackend::new`.
pub struct SessionProductionOrderActorSource<P: ProductionOrderIdentityPort> {
    port: Arc<P>,
    host: String,
    holding_slug: String,
    company_id: CompanyId,
}

impl<P: ProductionOrderIdentityPort> SessionProductionOrderActorSource<P> {
    pub fn new(
        port: Arc<P>,
        host: &str,
        holding_slug: &str,
        company_id: CompanyId,
    ) -> Result<Self, BusinessError> {
        if !valid_host(host) || !valid_slug(holding_slug) {
            return Err(actor_configuration_invalid());
        }
        Ok(Self {
            port,
            host: host.to_owned(),
            holding_slug: holding_slug.to_owned(),
            company_id,
        })
    }

    fn workspace_slug(
        headers: &HeaderMap,
        name: HeaderName,
    ) -> Result<Option<String>, BusinessError> {
        let present = headers.get_all(name.clone()).iter().next().is_some();
        match unique_header_text(headers, name) {
            Some(value) if !value.is_empty() => Ok(Some(value.to_owned())),
            Some(_) => Ok(None),
            None if !present => Ok(None),
            None => Err(unauthenticated()),
        }
    }
}

impl<P: ProductionOrderIdentityPort> ProductionOrderActorSource
    for SessionProductionOrderActorSource<P>
{
    fn resolve<'a>(
        &'a self,
        request: &'a ProductionOrderHttpRequest<'a>,
        command: &'a OrderCommand,
    ) -> ProductionOrderHttpFuture<'a, ResolvedActor> {
        Box::pin(async move {
            if request.host != self.host || request.holding_slug != self.holding_slug {
                return Err(unauthenticated());
            }
            let headers = request.headers;
            if unique_header_text(headers, CONTEXT_COMPANY)
                .filter(|value| *value == self.company_id.as_str())
                .is_none()
            {
                return Err(unauthenticated());
            }
            let cookie = unique_header_text(headers, header::COOKIE)
                .filter(|value| !value.is_empty())
                .ok_or_else(unauthenticated)?
                .to_owned();
            let branch_slug = Self::workspace_slug(headers, WORKSPACE_BRANCH)?;
            let department_slug = Self::workspace_slug(headers, WORKSPACE_DEPARTMENT)?;
            let facts = self
                .port
                .resolve_facts(ProductionOrderIdentityRequest {
                    host: request.host,
                    company_id: self.company_id.as_str(),
                    cookie: &cookie,
                    branch_slug: branch_slug.as_deref(),
                    department_slug: department_slug.as_deref(),
                    permission: command.permission(),
                })
                .await?;
            resolved_actor_from_facts(&facts, &self.company_id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::production_order_command::parse_order_command;
    use crate::public::native_command::{
        GUARD_PLAN_APPROVED_ACCOUNTING_PROFILE, GUARD_PLAN_COMPLETED_ROUTING,
        GUARD_PLAN_INDEPENDENT_QC, GUARD_PLAN_ORDER_VERSION, GUARD_PLAN_ROUTING_SEQUENCE,
        LOCK_ORDER, PLAN_ACCOUNTING_PROFILE_APPROVED, lock_plan,
    };
    use erpx_platform_shared_server::public::CompanyId;
    use serde_json::json;

    #[test]
    fn guard_and_lock_sql_match_frozen_plans() {
        assert_eq!(
            GUARD_ORDER_VERSION_SQL,
            to_pg_binds(&format!("SELECT {}", GUARD_PLAN_ORDER_VERSION.sql))
        );
        assert_eq!(
            GUARD_INDEPENDENT_QC_SQL,
            to_pg_binds(&format!("SELECT {}", GUARD_PLAN_INDEPENDENT_QC.sql))
        );
        assert_eq!(
            GUARD_ROUTING_SEQUENCE_SQL,
            to_pg_binds(&format!("SELECT {}", GUARD_PLAN_ROUTING_SEQUENCE.sql))
        );
        assert_eq!(
            GUARD_COMPLETED_ROUTING_SQL,
            to_pg_binds(&format!("SELECT {}", GUARD_PLAN_COMPLETED_ROUTING.sql))
        );
        assert_eq!(
            GUARD_APPROVED_PROFILE_SQL,
            to_pg_binds(&format!(
                "SELECT {}",
                GUARD_PLAN_APPROVED_ACCOUNTING_PROFILE.sql
            ))
        );
        assert_eq!(
            GUARD_FUNCTIONAL_CURRENCY_SQL,
            format!("SELECT {}", to_pg_binds(GUARD_FUNCTIONAL_CURRENCY_RAW))
        );
        assert_eq!(
            PROFILE_APPROVED_SQL,
            to_pg_binds(PLAN_ACCOUNTING_PROFILE_APPROVED.sql)
        );
        assert_eq!(
            LOCK_ORDER_SQL,
            to_pg_binds(lock_plan(LOCK_ORDER).unwrap().sql)
        );
        assert_eq!(
            STOCK_AVAILABILITY_GUARD_SQL,
            format!("SELECT {}", to_pg_binds(STOCK_AVAILABILITY_GUARD_RAW))
        );
        assert_eq!(to_pg_binds("a?b??c?"), "a$1b$2$3c$4");
        assert_eq!(to_pg_binds("no binds"), "no binds");
    }

    #[test]
    fn kind_sql_reuse_pins_placeholder_counts() {
        for (kind, count) in [
            ("order_reservation", 8),
            ("order_output_report", 5),
            ("order_operation_event", 9),
            ("order_transition", 3),
            ("order_event", 9),
        ] {
            let sql = kind_sql(kind);
            assert_eq!(sql.matches('$').count(), count, "bind mismatch for {kind}");
        }
        assert!(LOCK_SOURCES_SQL.contains("IN SHARE ROW EXCLUSIVE MODE"));
        assert!(LOCK_SOURCES_SQL.contains("manufacturing_orders"));
        assert!(LOCK_SOURCES_SQL.contains("inventory_active_reservations"));
    }

    #[test]
    fn command_key_shape_matches_retained_commit() {
        assert!(valid_command_key("order-key-1"));
        assert!(valid_command_key("a:b_c-d.e1"));
        assert!(valid_command_key(&"k".repeat(8)));
        assert!(valid_command_key(&"k".repeat(180)));
        assert!(!valid_command_key(&"k".repeat(7)));
        assert!(!valid_command_key(&"k".repeat(181)));
        assert!(!valid_command_key("bad key with spaces"));
        assert!(!valid_command_key("bad/key/value1"));
        assert!(!valid_command_key(""));
    }

    #[test]
    fn order_id_comes_from_raw_input_only() {
        assert_eq!(
            order_id_from_input(&json!({"id": "order-1"})).unwrap(),
            "order-1"
        );
        for invalid in [
            json!({}),
            json!({"id": ""}),
            json!({"id": 42}),
            json!({"id": "x".repeat(201)}),
        ] {
            assert_eq!(
                order_id_from_input(&invalid).unwrap_err().code,
                "MANUFACTURING_ORDER_REQUEST_INVALID",
                "{invalid}"
            );
        }
        assert!(order_id_from_input(&json!({"id": "x".repeat(200)})).is_ok());
    }

    struct AllowGate;

    impl ProductionOrderPurchaseGate for AllowGate {
        fn verify<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a ProductionOrderActor,
            _: &'a OrderCommand,
            _: ProductionOrderDisposition,
        ) -> ProductionOrderGateFuture<'a> {
            Box::pin(async move { Ok(()) })
        }
    }

    fn resolved() -> ResolvedActor {
        ResolvedActor {
            production: ProductionOrderActor {
                user_id: "actor-1".into(),
                company_id: CompanyId::new("company-1").unwrap(),
                branch_id: Some("branch-1".into()),
                modules: vec!["manufacturing".into()],
                permissions: vec!["records.write".into()],
                expires_at: 1_900_000_000_000,
            },
            assignment_id: "asg-1".into(),
            role: "manager".into(),
            branch: Field::Value("branch-1".into()),
            department: Field::Omitted,
            authority: Field::Value(WorkAuthorityFacts {
                session_id: "s-1".into(),
                revision: 3,
                assignment_version: 2,
            }),
            scope_kind: "branch".into(),
            scope_node_id: Some("branch-1".into()),
        }
    }

    fn authority() -> ProductionOrderAuthority {
        let command = parse_order_command(&json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_900_000_000_000_i64,
            "reason": "reserve materials for the run"
        }))
        .unwrap();
        ProductionOrderAuthority::new(
            resolved(),
            command,
            "order-key-1",
            "order-1",
            Arc::new(AllowGate),
        )
    }

    #[test]
    fn authority_requires_exact_request_identity() {
        let authority = authority();
        let wire = authority.wire.clone();
        assert!(
            authority
                .authorize("order-key-1", &authority.operation, "order-1", &wire)
                .is_ok()
        );
        for (key, operation, record_id, wire) in [
            (
                "other-key-1".to_owned(),
                authority.operation.clone(),
                "order-1".to_owned(),
                wire.clone(),
            ),
            (
                "order-key-1".to_owned(),
                "manufacturing.order.rework".to_owned(),
                "order-1".to_owned(),
                wire.clone(),
            ),
            (
                "order-key-1".to_owned(),
                authority.operation.clone(),
                "order-2".to_owned(),
                wire.clone(),
            ),
            (
                "order-key-1".to_owned(),
                authority.operation.clone(),
                "order-1".to_owned(),
                "{}".to_owned(),
            ),
        ] {
            match authority.authorize(&key, &operation, &record_id, &wire) {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "MANUFACTURING_ORDER_CONTEXT_CHANGED");
                    assert_eq!(error.kind, FailureKind::Conflict);
                }
                other => panic!("expected context-changed conflict, got {other:?}"),
            }
        }
        assert_eq!(authority.actor().user_id, "actor-1");
    }

    #[test]
    fn fingerprint_preimage_pins_ledger_shape() {
        // Shape pin only (packet S2): field order mirrors the workflow
        // ledger fingerprint; live parity with retained TS receipts is
        // not claimed here and is proven by the S4 golden later.
        let command = parse_order_command(&json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_900_000_000_000_i64,
            "reason": "reserve materials for the run"
        }))
        .unwrap();
        let wire = command.canonical_wire();
        assert_eq!(
            fingerprint_preimage(&resolved(), "manufacturing.order.reserve", "order-1", &wire),
            "{\"actor\":\"actor-1\",\"assignment\":\"asg-1\",\"role\":\"manager\",\"authority\":{\"sessionId\":\"s-1\",\"revision\":3,\"assignmentVersion\":2},\"company\":\"company-1\",\"branch\":\"branch-1\",\"operation\":\"manufacturing.order.reserve\",\"recordId\":\"order-1\",\"input\":{\"action\":\"reserve\",\"expectedVersion\":2,\"expiresAt\":1900000000000,\"reason\":\"reserve materials for the run\",\"attachmentSetIds\":[]}}"
        );
        assert_eq!(
            receipt_authority_json(&resolved()),
            "{\"role\":\"manager\",\"assignmentId\":\"asg-1\",\"sessionId\":\"s-1\",\"revision\":3,\"assignmentVersion\":2,\"companyId\":\"company-1\",\"branchId\":\"branch-1\",\"scopeKind\":\"branch\",\"scopeNodeId\":\"branch-1\"}"
        );
        assert_eq!(
            outbox_payload_json(&resolved(), "order-1", 3, "reserved"),
            "{\"authority\":{\"role\":\"manager\",\"assignmentId\":\"asg-1\",\"sessionId\":\"s-1\",\"revision\":3,\"assignmentVersion\":2},\"id\":\"order-1\",\"state\":\"reserved\",\"companyId\":\"company-1\",\"branchId\":\"branch-1\",\"version\":3}"
        );
        assert!(validate_resolved(&resolved()).is_ok());
    }

    #[tokio::test]
    async fn pg_lock_sources_runs_on_serializable_connection() {
        // Gated: no disposable Holding database configured, nothing runs.
        let Ok(url) = std::env::var("ERPX_MANUFACTURING_TEST_DATABASE_URL") else {
            return;
        };
        let pool = sqlx::PgPool::connect(&url).await.unwrap();
        let mut connection = pool.acquire().await.unwrap();
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_sources(&mut tx).await.unwrap();
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn pg_reserve_refresh_lapsed_rejects_current_and_plans_fresh() {
        let Ok(url) = std::env::var("ERPX_MANUFACTURING_TEST_DATABASE_URL") else {
            return;
        };
        let pool = sqlx::PgPool::connect(&url).await.unwrap();
        let database: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(
            database.contains("fleet756"),
            "refusing stub schema on non-disposable database {database}"
        );
        sqlx::raw_sql(
            "DROP VIEW IF EXISTS inventory_active_reservations; \
             DROP TABLE IF EXISTS manufacturing_order_events,manufacturing_operation_events,manufacturing_material_reservations,manufacturing_orders,manufacturing_specifications,manufacturing_specification_lines,manufacturing_specification_operations,commerce_products,commerce_stock CASCADE; \
             CREATE TABLE commerce_products(id TEXT PRIMARY KEY,tracking_mode TEXT NOT NULL); \
             CREATE TABLE manufacturing_specifications(id TEXT PRIMARY KEY,output_product_id TEXT NOT NULL,batch_quantity_milli BIGINT NOT NULL); \
             CREATE TABLE commerce_stock(warehouse_id TEXT NOT NULL,product_id TEXT NOT NULL,quantity_milli BIGINT NOT NULL,value_minor BIGINT NOT NULL,version BIGINT NOT NULL,PRIMARY KEY(warehouse_id,product_id)); \
             CREATE TABLE manufacturing_orders(id TEXT PRIMARY KEY,company_id TEXT NOT NULL,branch_id TEXT,warehouse_id TEXT,specification_id TEXT,planned_quantity_milli BIGINT NOT NULL,labor_cost_minor BIGINT NOT NULL DEFAULT 0,overhead_cost_minor BIGINT NOT NULL DEFAULT 0,status TEXT NOT NULL,version BIGINT NOT NULL,updated_at BIGINT NOT NULL DEFAULT 0); \
             CREATE TABLE manufacturing_specification_lines(specification_id TEXT NOT NULL,product_id TEXT NOT NULL,quantity_milli BIGINT NOT NULL,ordinal BIGINT NOT NULL); \
             CREATE TABLE manufacturing_specification_operations(id TEXT PRIMARY KEY,specification_id TEXT,ordinal BIGINT); \
             CREATE TABLE manufacturing_material_reservations(id TEXT PRIMARY KEY,order_id TEXT NOT NULL,warehouse_id TEXT NOT NULL,product_id TEXT NOT NULL,quantity_milli BIGINT NOT NULL,consumed_milli BIGINT NOT NULL DEFAULT 0,released_milli BIGINT NOT NULL DEFAULT 0,expires_at BIGINT NOT NULL,created_by TEXT NOT NULL,created_at BIGINT NOT NULL,UNIQUE(order_id,product_id)); \
             CREATE TABLE manufacturing_order_events(id TEXT PRIMARY KEY,order_id TEXT NOT NULL,version BIGINT NOT NULL,action TEXT NOT NULL,actor_id TEXT NOT NULL,reason TEXT NOT NULL,status TEXT NOT NULL,payload TEXT NOT NULL,created_at BIGINT NOT NULL); \
             CREATE TABLE manufacturing_operation_events(id TEXT PRIMARY KEY); \
             CREATE VIEW inventory_active_reservations AS SELECT warehouse_id,product_id,quantity_milli-consumed_milli-released_milli AS quantity_milli FROM manufacturing_material_reservations WHERE quantity_milli>consumed_milli+released_milli AND expires_at>floor(extract(epoch FROM statement_timestamp())*1000)::bigint",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO commerce_products VALUES('out-1','batch'),('p-1','batch'); \
             INSERT INTO manufacturing_specifications VALUES('spec-1','out-1',4000); \
             INSERT INTO manufacturing_specification_lines VALUES('spec-1','p-1',1001,1); \
             INSERT INTO commerce_stock VALUES('wh-1','p-1',10000,5000,1); \
             INSERT INTO manufacturing_orders(id,company_id,branch_id,warehouse_id,specification_id,planned_quantity_milli,status,version) VALUES('order-lapsed','company-1','branch-1','wh-1','spec-1',10000,'reserved',2),('order-current','company-1','branch-1','wh-1','spec-1',10000,'reserved',2),('order-consumed','company-1','branch-1','wh-1','spec-1',10000,'reserved',2),('order-planned','company-1','branch-1','wh-1','spec-1',10000,'planned',1); \
             INSERT INTO manufacturing_material_reservations VALUES('res-lapsed','order-lapsed','wh-1','p-1',2000,0,0,1700000000000,'actor-1',1000),('res-current','order-current','wh-1','p-1',2000,0,0,1800000060000,'actor-1',1000),('res-consumed','order-consumed','wh-1','p-1',2000,100,0,1700000000000,'actor-1',1000)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let now = TimestampMillis::new(1_800_000_000_000);
        let reserve = |expected: i64| {
            parse_order_command(&json!({
                "action": "reserve", "expectedVersion": expected, "expiresAt": 1_800_000_060_000_i64,
                "reason": "refresh the lapsed material reservation"
            }))
            .unwrap()
        };
        let mut connection = pool.acquire().await.unwrap();
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let mut refreshed = ProductionOrderEffects::new(
            resolved().production,
            "asg-1",
            reserve(2),
            "order-lapsed",
            "fleet756-refresh-key",
            now,
            Arc::new(DenyProductionOrderReportPostingPort),
        );
        refreshed.prepare(&mut tx).await.unwrap();
        assert!(refreshed.plan().unwrap().refresh_reservations);
        refreshed.apply(&mut tx).await.unwrap();
        refreshed.retain(&mut tx).await.unwrap();
        let state: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM manufacturing_orders WHERE id='order-lapsed'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(state, ("reserved".into(), 3));
        let reservation: (i64, i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,expires_at,(SELECT count(*) FROM manufacturing_material_reservations WHERE order_id='order-lapsed') FROM manufacturing_material_reservations WHERE order_id='order-lapsed'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(reservation, (2_503, 1_800_000_060_000, 1));
        for (order_id, expected) in [("order-current", 2), ("order-consumed", 2)] {
            let mut rejected = ProductionOrderEffects::new(
                resolved().production,
                "asg-1",
                reserve(expected),
                order_id,
                "fleet756-reject-key",
                now,
                Arc::new(DenyProductionOrderReportPostingPort),
            );
            match rejected.prepare(&mut tx).await.unwrap_err() {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "INVALID_MANUFACTURING_TRANSITION");
                    assert_eq!(
                        error.message,
                        "Reserve a planned order with a future expiry."
                    );
                    assert_eq!(error.kind, FailureKind::Conflict);
                }
                other => panic!("expected business 409, got {other:?}"),
            }
        }
        let current_expiry: i64 = sqlx::query_scalar(
            "SELECT expires_at FROM manufacturing_material_reservations WHERE order_id='order-current'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(current_expiry, 1_800_000_060_000);
        let mut planned = ProductionOrderEffects::new(
            resolved().production,
            "asg-1",
            reserve(1),
            "order-planned",
            "fleet756-planned-key",
            now,
            Arc::new(DenyProductionOrderReportPostingPort),
        );
        planned.prepare(&mut tx).await.unwrap();
        assert!(!planned.plan().unwrap().refresh_reservations);
        planned.apply(&mut tx).await.unwrap();
        planned.retain(&mut tx).await.unwrap();
        let inserted: (String, i64, i64) = sqlx::query_as(
            "SELECT id,quantity_milli,expires_at FROM manufacturing_material_reservations WHERE order_id='order-planned'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            inserted,
            (
                "mfg-reservation-fleet756-planned-key-0".into(),
                2_503,
                1_800_000_060_000
            )
        );
        tx.rollback().await.unwrap();
    }

    struct FixedIdentityPort(ProductionOrderIdentityFacts);

    impl ProductionOrderIdentityPort for FixedIdentityPort {
        fn resolve_facts<'a>(
            &'a self,
            _: ProductionOrderIdentityRequest<'a>,
        ) -> ProductionOrderHttpFuture<'a, ProductionOrderIdentityFacts> {
            let facts = self.0.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    fn identity_facts() -> ProductionOrderIdentityFacts {
        ProductionOrderIdentityFacts {
            user_id: "actor-1".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            session_id: "s-1".into(),
            revision: 3,
            assignment_version: 2,
            assignment_id: "asg-1".into(),
            role: "manager".into(),
            permissions: vec!["records.write".into()],
            modules: vec!["manufacturing".into()],
            expires_at: 1_900_000_000_000,
            scope_kind: "branch".into(),
            scope_node_id: Some("branch-1".into()),
        }
    }

    fn session_source(
        facts: ProductionOrderIdentityFacts,
    ) -> SessionProductionOrderActorSource<FixedIdentityPort> {
        SessionProductionOrderActorSource::new(
            Arc::new(FixedIdentityPort(facts)),
            "acme.example.test",
            "acme",
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap()
    }

    fn actor_headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, HeaderValue::from_static(value));
        }
        headers
    }

    fn valid_actor_headers() -> HeaderMap {
        actor_headers(&[
            ("x-erpx-context-company", "company-1"),
            ("cookie", "session=abc"),
        ])
    }

    async fn resolve_with(
        source: &dyn ProductionOrderActorSource,
        headers: &HeaderMap,
    ) -> Result<ResolvedActor, BusinessError> {
        let command = parse_order_command(&json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_900_000_000_000_i64,
            "reason": "reserve materials for the run"
        }))
        .unwrap();
        let request = ProductionOrderHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
        };
        source.resolve(&request, &command).await
    }

    #[tokio::test]
    async fn session_source_maps_verified_facts_to_resolved_actor() {
        let source = session_source(identity_facts());
        let actor = resolve_with(&source, &valid_actor_headers()).await.unwrap();
        assert_eq!(actor, resolved());
        assert!(validate_resolved(&actor).is_ok());
    }

    #[tokio::test]
    async fn session_source_refuses_missing_cookie_and_foreign_claim() {
        let source = session_source(identity_facts());
        for headers in [
            actor_headers(&[("x-erpx-context-company", "company-1")]),
            actor_headers(&[("cookie", "session=abc")]),
            actor_headers(&[
                ("x-erpx-context-company", "foreign"),
                ("cookie", "session=abc"),
            ]),
            actor_headers(&[("x-erpx-context-company", ""), ("cookie", "session=abc")]),
            actor_headers(&[("x-erpx-context-company", "company-1"), ("cookie", "")]),
        ] {
            let error = resolve_with(&source, &headers).await.unwrap_err();
            assert_eq!(error.code, "UNAUTHENTICATED");
            assert_eq!(error.kind, FailureKind::Unauthenticated);
        }
        // Duplicated context-company claim is drift, never first-value wins.
        let mut headers = valid_actor_headers();
        headers.append(
            "x-erpx-context-company",
            HeaderValue::from_static("company-1"),
        );
        let error = resolve_with(&source, &headers).await.unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
    }

    #[tokio::test]
    async fn session_source_refuses_foreign_target_and_facts() {
        let source = session_source(identity_facts());
        let command = parse_order_command(&json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_900_000_000_000_i64,
            "reason": "reserve materials for the run"
        }))
        .unwrap();
        let headers = valid_actor_headers();
        for (host, slug) in [
            ("other.example.test", "acme"),
            ("acme.example.test", "other"),
        ] {
            let request = ProductionOrderHttpRequest {
                host,
                holding_slug: slug,
                headers: &headers,
            };
            let error = source.resolve(&request, &command).await.unwrap_err();
            assert_eq!(error.code, "UNAUTHENTICATED");
        }
        // Verified facts for another Company never bind to this target.
        let mut foreign = identity_facts();
        foreign.company_id = "foreign".into();
        let source = session_source(foreign);
        let error = resolve_with(&source, &valid_actor_headers())
            .await
            .unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        // Zero revision facts fail closed in the executor validator.
        let mut stale = identity_facts();
        stale.revision = 0;
        let source = session_source(stale);
        let error = resolve_with(&source, &valid_actor_headers())
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMMAND_ACTOR_INVALID");
    }

    #[tokio::test]
    async fn deny_actor_source_always_refuses() {
        let error = resolve_with(&DenyProductionOrderActorSource, &valid_actor_headers())
            .await
            .unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[test]
    fn session_source_rejects_invalid_pins_at_construction() {
        for (host, slug) in [("", "acme"), ("acme.example.test", "Acme Slug")] {
            match SessionProductionOrderActorSource::new(
                Arc::new(FixedIdentityPort(identity_facts())),
                host,
                slug,
                CompanyId::new("company-1").unwrap(),
            ) {
                Ok(_) => panic!("invalid pin must refuse construction"),
                Err(error) => {
                    assert_eq!(error.code, "MANUFACTURING_CONFIGURATION_INVALID");
                }
            }
        }
    }

    #[test]
    fn purchase_purpose_maps_replay_to_history() {
        let reserve = parse_order_command(&json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_900_000_000_000_i64,
            "reason": "reserve materials for the run"
        }))
        .unwrap();
        let rework = parse_order_command(&json!({
            "action": "rework", "expectedVersion": 2,
            "reason": "send failed output back to work"
        }))
        .unwrap();
        assert_eq!(
            purchase_purpose(&reserve, ProductionOrderDisposition::Replay),
            CapabilityPurpose::History
        );
        assert_eq!(
            purchase_purpose(&reserve, ProductionOrderDisposition::Execute),
            CapabilityPurpose::NewWork
        );
        assert_eq!(
            purchase_purpose(&rework, ProductionOrderDisposition::Execute),
            CapabilityPurpose::SettleExisting
        );
        // The deny gate's refusal is the trait's unavailable error.
        assert_eq!(unavailable().code, "PRODUCTION_ORDER_UNAVAILABLE");
        assert_eq!(unavailable().kind, FailureKind::Unavailable);
        assert_eq!(
            package_capability_changed().code,
            "PACKAGE_CAPABILITY_CHANGED"
        );
        assert_eq!(package_capability_changed().kind, FailureKind::Conflict);
    }

    #[test]
    fn receipt_binding_requires_tenant_actor_operation_and_record() {
        let actor = resolved();
        let operation = "manufacturing.order.reserve";
        let authority = receipt_authority_json(&actor);
        assert!(receipt_binding_matches(
            &actor,
            operation,
            "order-1",
            operation,
            "actor-1",
            "order-1",
            Some(&authority),
        ));
        assert!(receipt_binding_matches(
            &actor,
            operation,
            "order-1",
            operation,
            "actor-1",
            "order-1",
            None,
        ));
        for (stored_operation, stored_actor, stored_record, stored_authority) in [
            (
                "manufacturing.order.rework",
                "actor-1",
                "order-1",
                Some(authority.as_str()),
            ),
            (operation, "actor-2", "order-1", Some(authority.as_str())),
            (operation, "actor-1", "order-2", Some(authority.as_str())),
            (operation, "actor-1", "order-1", Some("not-json")),
        ] {
            assert!(!receipt_binding_matches(
                &actor,
                operation,
                "order-1",
                stored_operation,
                stored_actor,
                stored_record,
                stored_authority,
            ));
        }
        let mut foreign = actor.clone();
        foreign.production.company_id = CompanyId::new("company-2").unwrap();
        let foreign_authority = receipt_authority_json(&foreign);
        assert!(!receipt_binding_matches(
            &actor,
            operation,
            "order-1",
            operation,
            "actor-1",
            "order-1",
            Some(&foreign_authority),
        ));
        let mut rescoped = actor.clone();
        rescoped.scope_node_id = Some("branch-2".into());
        let rescoped_authority = receipt_authority_json(&rescoped);
        assert!(!receipt_binding_matches(
            &actor,
            operation,
            "order-1",
            operation,
            "actor-1",
            "order-1",
            Some(&rescoped_authority),
        ));
    }

    #[test]
    fn report_posting_request_total_is_checked() {
        let request = |labor_minor: i64, overhead_minor: i64| ReportPostingRequest {
            key: "key-1".into(),
            order_id: "order-1".into(),
            order_version: 3,
            entry_date: "2027-01-15".into(),
            labor_minor,
            overhead_minor,
        };
        assert_eq!(request(0, 0).total(), Some(0));
        assert_eq!(request(1_000, 500).total(), Some(1_500));
        assert_eq!(request(i64::MAX, 1).total(), None);
        assert_eq!(checked_posting_total(0, 0), Some(0));
        assert_eq!(checked_posting_total(1_000, 500), Some(1_500));
        assert_eq!(checked_posting_total(i64::MAX, 1), None);
        assert_eq!(checked_posting_total(-1, 1), None);
        assert_eq!(checked_posting_total(1, -1), None);
        assert_eq!(checked_posting_total(-5, -5), None);
    }

    #[tokio::test]
    async fn report_positive_total_denied_without_posting_port_and_zero_cost_skips_posting() {
        let Ok(url) = std::env::var("ERPX_MANUFACTURING_TEST_DATABASE_URL") else {
            return;
        };
        let pool = sqlx::PgPool::connect(&url).await.unwrap();
        let database: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(
            database.contains("mfgposting57"),
            "refusing stub schema on non-disposable database {database}"
        );
        sqlx::raw_sql(
            "DROP TABLE IF EXISTS manufacturing_order_events,manufacturing_orders,manufacturing_specification_operations,manufacturing_accounting_profiles,commerce_settings,finance_charts,manufacturing_specifications,commerce_products CASCADE; \
             CREATE TABLE commerce_products(id TEXT PRIMARY KEY,tracking_mode TEXT NOT NULL); \
             CREATE TABLE manufacturing_specifications(id TEXT PRIMARY KEY,output_product_id TEXT NOT NULL,batch_quantity_milli BIGINT NOT NULL); \
             CREATE TABLE manufacturing_orders(id TEXT PRIMARY KEY,company_id TEXT NOT NULL,branch_id TEXT,warehouse_id TEXT,specification_id TEXT,planned_quantity_milli BIGINT NOT NULL,reported_output_milli BIGINT NOT NULL DEFAULT 0,reported_scrap_milli BIGINT NOT NULL DEFAULT 0,labor_cost_minor BIGINT NOT NULL DEFAULT 0,overhead_cost_minor BIGINT NOT NULL DEFAULT 0,status TEXT NOT NULL,version BIGINT NOT NULL,updated_at BIGINT NOT NULL DEFAULT 0); \
             CREATE TABLE manufacturing_order_events(id TEXT PRIMARY KEY,order_id TEXT NOT NULL,version BIGINT NOT NULL,action TEXT NOT NULL,actor_id TEXT NOT NULL,reason TEXT NOT NULL,status TEXT NOT NULL,payload TEXT NOT NULL,created_at BIGINT NOT NULL); \
             CREATE TABLE manufacturing_specification_operations(id TEXT PRIMARY KEY,specification_id TEXT,ordinal BIGINT); \
             CREATE TABLE manufacturing_accounting_profiles(id TEXT PRIMARY KEY,company_id TEXT NOT NULL,status TEXT NOT NULL,version BIGINT NOT NULL,chart_id TEXT NOT NULL,inventory_account_id TEXT NOT NULL); \
             CREATE TABLE finance_charts(id TEXT PRIMARY KEY,base_currency TEXT NOT NULL); \
             CREATE TABLE commerce_settings(company_id TEXT PRIMARY KEY,chart_id TEXT NOT NULL,inventory_account_id TEXT NOT NULL); \
             INSERT INTO commerce_products VALUES('out-1','batch'); \
             INSERT INTO manufacturing_specifications VALUES('spec-1','out-1',10000); \
             INSERT INTO manufacturing_orders(id,company_id,branch_id,warehouse_id,specification_id,planned_quantity_milli,status,version) VALUES('order-report','company-1','branch-1','wh-1','spec-1',10000,'in_progress',2); \
             INSERT INTO manufacturing_accounting_profiles VALUES('profile-1','company-1','approved',2,'chart-1','acct-inv'); \
             INSERT INTO finance_charts VALUES('chart-1','THB'); \
             INSERT INTO commerce_settings VALUES('company-1','chart-1','acct-inv')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let now = TimestampMillis::new(1_800_000_000_000);
        let report = |labor: &str, overhead: &str| {
            parse_order_command(&serde_json::json!({
                "action": "report", "expectedVersion": 2, "outputQuantity": "2",
                "scrapQuantity": "0", "laborCost": labor, "overheadCost": overhead,
                "entryDate": "2027-01-15", "reason": "report output"
            }))
            .unwrap()
        };
        let mut connection = pool.acquire().await.unwrap();
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let mut denied = ProductionOrderEffects::new(
            resolved().production,
            "asg-1",
            report("10", "5"),
            "order-report",
            "mfgposting57-deny-key",
            now,
            Arc::new(DenyProductionOrderReportPostingPort),
        );
        match denied.prepare(&mut tx).await.unwrap_err() {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "PRODUCTION_ORDER_UNAVAILABLE");
                assert_eq!(error.kind, FailureKind::Unavailable);
            }
            other => panic!("expected business 503, got {other:?}"),
        }
        let unchanged: (String, i64, i64, i64) = sqlx::query_as(
            "SELECT status,version,labor_cost_minor,overhead_cost_minor FROM manufacturing_orders WHERE id='order-report'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(unchanged, ("in_progress".into(), 2, 0, 0));
        let mut zero = ProductionOrderEffects::new(
            resolved().production,
            "asg-1",
            report("0", "0"),
            "order-report",
            "mfgposting57-zero-key",
            now,
            Arc::new(DenyProductionOrderReportPostingPort),
        );
        zero.prepare(&mut tx).await.unwrap();
        assert_eq!(zero.plan().unwrap().journal_id, None);
        zero.apply(&mut tx).await.unwrap();
        zero.retain(&mut tx).await.unwrap();
        let reported: (String, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT status,version,reported_output_milli,labor_cost_minor,overhead_cost_minor FROM manufacturing_orders WHERE id='order-report'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(reported, ("awaiting_qc".into(), 3, 2000, 0, 0));
        tx.rollback().await.unwrap();
    }
}
