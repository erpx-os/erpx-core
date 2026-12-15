//! Native HTTP ingress for Collaboration action cards, record relations and
//! the workplace inbox reads that reference them.
//!
//! Transport facts only. Session resolution, current records permission, module
//! access, source witnesses and the serializable owner unit belong to the
//! composition backend, which must implement [`CollaborationWorkHttpBackend`].
use crate::adapters::collaboration_work_wire::decode_work_command;
use crate::adapters::http_ingress::{
    bounded, command_key, error_response, json_body, unique_header, valid_origin,
};
use crate::domain::collaboration_work::{
    Change, CollaborationExportData, Receipt, WriterPartition, card_partition, relation_partition,
    sha256_hex,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Path, Request, Response, Router, State,
    StatusCode, header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type CollaborationWorkHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollaborationCardData {
    /// Composition-supplied current access facts; never a replacement for the
    /// owner authorization performed in the backend.
    pub access: Value,
    pub card: Value,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollaborationRelationData {
    pub access: Value,
    pub relation: Value,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollaborationWorkspaceData {
    pub access: Value,
    pub relations: Vec<Value>,
    pub cards: Vec<Value>,
    pub people: Vec<Value>,
    pub source_types: Vec<String>,
}

#[derive(Clone)]
pub enum CollaborationWorkReadKind {
    Workspace,
    Card { id: String },
    Relation { id: String },
}

pub struct CollaborationWorkHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: CollaborationWorkReadKind,
}

/// One `GET /collaboration?format=csv` export read. The backend mints the
/// retained `collaboration-export-<uuid>` command key, renders only the
/// actor-visible workspace, and commits the export receipt.
pub struct CollaborationWorkHttpExportRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct CollaborationWorkHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub change: Change,
    pub input: Value,
    pub key: CommandKey,
}

/// One native Field read for the merged workspace (`GET` branch). `Ok(None)`
/// means the resolved actor has no `field_service` module; `Ok(Some(model))`
/// is the unvalidated Field read model, which this ingress validates with
/// [`valid_field_collaboration_model`] before merging, exactly as the
/// retained route validated `nativeFieldCollaboration`.
pub struct CollaborationWorkHttpFieldReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// One field-routed command (`POST` branch). Carries the raw bounded body
/// plus the decoded [`Change`] so the backend can classify stored-row
/// commands (remove/change) from the persisted endpoints, mirroring the
/// retained `nativeFieldCollaborationCommand(actor, input)` decision.
pub struct CollaborationWorkHttpFieldCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub change: Change,
    pub input: Value,
    pub key: CommandKey,
}

pub enum CollaborationWorkHttpReadReply {
    Workspace(Box<CollaborationWorkspaceData>),
    Card(Box<CollaborationCardData>),
    Relation(Box<CollaborationRelationData>),
}

pub trait CollaborationWorkHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CollaborationWorkHttpReadRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, CollaborationWorkHttpReadReply>;
    fn command<'a>(
        &'a self,
        request: CollaborationWorkHttpCommandRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, Receipt>;

    /// CSV export for `GET /collaboration?format=csv`. The default stays
    /// fail-closed with the retained unavailable code, so a backend that
    /// has not wired the export receipt can never serve a partial file.
    fn export<'a>(
        &'a self,
        _request: CollaborationWorkHttpExportRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, CollaborationExportData> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE",
                "A native collaboration export is not available.",
            ))
        })
    }

    /// The retained route's `modules.includes('field_service')` fact,
    /// resolved from the actor with no owner IO. The JSON branch reads
    /// the Field partition only when this is true, and the CSV branch
    /// fails closed before any export read when it is true — exactly
    /// the retained TS gates. The default `false` keeps single-owner
    /// backends (no Field partition) on the legacy-only read.
    fn field_presence<'a>(
        &'a self,
        _request: CollaborationWorkHttpFieldReadRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }

    /// Native Field workspace partition for `GET /collaboration`, read
    /// only for an actor whose [`Self::field_presence`] is true. `Ok(None)`
    /// there fails closed `NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID`;
    /// a backend whose actor carries the `field_service` module must
    /// return the Field model (or fail closed), never a partial merge.
    fn field_workspace<'a>(
        &'a self,
        _request: CollaborationWorkHttpFieldReadRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, Option<Value>> {
        Box::pin(async { Ok(None) })
    }

    /// Field-owned command execution for `POST /collaboration`. `Ok(None)`
    /// means "not field-owned here" and the ingress falls through to the
    /// legacy [`Self::command`]; `Ok(Some(receipt))` is the complete Field
    /// result. The default keeps the single-owner backend authoritative.
    fn field_command<'a>(
        &'a self,
        _request: CollaborationWorkHttpFieldCommandRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, Option<Receipt>> {
        Box::pin(async { Ok(None) })
    }
}

#[derive(Clone)]
pub struct CollaborationWorkHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CollaborationWorkHttpBackend>,
}

pub struct CollaborationWorkHttpState {
    targets: BTreeMap<(String, String), CollaborationWorkHttpTarget>,
}

impl CollaborationWorkHttpState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<CollaborationWorkHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "COLLABORATION_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

#[derive(Deserialize)]
pub struct ReadQuery {
    #[serde(default)]
    pub format: Option<String>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn field_response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID",
        "Field collaboration is unavailable.",
    )
}

pub fn field_export_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_EXPORT_UNAVAILABLE",
        "A complete native collaboration export is not available.",
    )
}

pub fn partition_drift() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID",
        "COLLABORATION_CONSUMER_PARTITION_DRIFT",
    )
}

/// Legacy workspace data flattened to the retained route model: the route
/// projected `access.canWrite`/`access.canReview` (strict `=== true`) to
/// top-level fields and dropped the nested `access` object.
pub fn workspace_read_model(data: &CollaborationWorkspaceData) -> Value {
    let flag = |key: &str| data.access.get(key) == Some(&Value::Bool(true));
    serde_json::json!({
        "relations": data.relations,
        "cards": data.cards,
        "people": data.people,
        "sourceTypes": data.source_types,
        "canWrite": flag("canWrite"),
        "canReview": flag("canReview"),
    })
}

/// Pure create-side routing decision, mirroring the retained supplied-types
/// branch: a relation is Field-owned when either endpoint is a field order,
/// a card when its source is. Stored-row commands (remove/change) return
/// `None`; their classification needs the persisted endpoints, exactly as
/// the retained routing read selected its SQL branch by `id`.
pub fn field_command_owned(change: &Change) -> Option<bool> {
    match change {
        Change::CreateRelation { left, right, .. } => {
            Some(relation_partition(left.kind, right.kind) == WriterPartition::NativeField)
        }
        Change::CreateCard { source, .. } => {
            Some(card_partition(source.kind) == WriterPartition::NativeField)
        }
        Change::RemoveRelation { .. } | Change::ChangeCard { .. } => None,
    }
}

fn js_safe_int(value: &Value) -> bool {
    match value {
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                let _ = int;
                (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&int)
            } else if let Some(uint) = number.as_u64() {
                uint <= 9_007_199_254_740_991
            } else if let Some(float) = number.as_f64() {
                float.is_finite()
                    && float.fract() == 0.0
                    && (-9_007_199_254_740_991.0..=9_007_199_254_740_991.0).contains(&float)
            } else {
                false
            }
        }
        _ => false,
    }
}

fn js_number(value: &Value) -> Option<f64> {
    match value {
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        Value::Number(number) => number.as_f64(),
        _ => None,
    }
}

fn row_ok(value: &Value) -> bool {
    let Value::Object(fields) = value else {
        return false;
    };
    fields.values().all(|item| {
        matches!(item, Value::Null | Value::String(_) | Value::Bool(_)) || js_safe_int(item)
    })
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if plain {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Exact port of the retained `validFieldCollaborationReadModel` guard. The
/// Field partition is field-only: relations touch a field order, cards are
/// field orders with `/field-service/<id>` hrefs, and people are id/name.
pub fn valid_field_collaboration_model(value: &Value) -> bool {
    let Value::Object(model) = value else {
        return false;
    };
    let strings = |key: &str| -> Option<Vec<String>> {
        let items = model.get(key)?.as_array()?;
        items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect()
    };
    if strings("sourceTypes")
        != Some(vec![
            "field_service_order".to_owned(),
            "support_ticket".to_owned(),
        ])
        || strings("cardSourceTypes") != Some(vec!["field_service_order".to_owned()])
        || model.get("fieldOnlyRelations") != Some(&Value::Bool(true))
        || !matches!(model.get("canWrite"), Some(Value::Bool(_)))
        || !matches!(model.get("canReview"), Some(Value::Bool(_)))
    {
        return false;
    }
    let field_rows = |key: &str| -> bool {
        let Some(rows) = model.get(key).and_then(Value::as_array) else {
            return false;
        };
        rows.iter().all(|row| {
            row_ok(row)
                && text_of(row, "id").is_some()
                && matches!(
                    text_of(row, "source_type"),
                    Some("field_service_order" | "support_ticket")
                )
                && matches!(
                    text_of(row, "target_type"),
                    Some("field_service_order" | "support_ticket")
                )
                && (text_of(row, "source_type") == Some("field_service_order")
                    || text_of(row, "target_type") == Some("field_service_order"))
                && text_of(row, "source_id").is_some()
                && text_of(row, "target_id").is_some()
                && js_safe_int(row.get("version").unwrap_or(&Value::Null))
                && js_number(row.get("version").unwrap_or(&Value::Null)).is_some_and(|n| n > 0.0)
        })
    };
    let field_cards = |key: &str| -> bool {
        let Some(rows) = model.get(key).and_then(Value::as_array) else {
            return false;
        };
        rows.iter().all(|row| {
            let source_id = text_of(row, "source_id");
            let expected_href = format!(
                "/field-service/{}",
                encode_uri_component(source_id.unwrap_or_default())
            );
            row_ok(row)
                && text_of(row, "id").is_some()
                && text_of(row, "source_type") == Some("field_service_order")
                && source_id.is_some()
                && text_of(row, "source_title").is_some()
                && text_of(row, "source_href") == Some(expected_href.as_str())
                && text_of(row, "owner_id").is_some()
                && text_of(row, "title").is_some()
                && matches!(
                    text_of(row, "status"),
                    Some("open" | "completed" | "cancelled")
                )
                && js_safe_int(row.get("version").unwrap_or(&Value::Null))
                && js_number(row.get("version").unwrap_or(&Value::Null)).is_some_and(|n| n > 0.0)
                && js_safe_int(row.get("due_at").unwrap_or(&Value::Null))
                && matches!(
                    js_number(row.get("owner_eligible").unwrap_or(&Value::Null)),
                    Some(0.0 | 1.0)
                )
        })
    };
    let people = |key: &str| -> bool {
        let Some(rows) = model.get(key).and_then(Value::as_array) else {
            return false;
        };
        rows.iter().all(|row| {
            row_ok(row) && text_of(row, "id").is_some() && text_of(row, "name").is_some()
        })
    };
    field_rows("relations") && field_cards("cards") && people("people")
}

fn js_id(row: &Value) -> String {
    match row.get("id") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Null) => "null".into(),
        _ => "undefined".into(),
    }
}

fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn dedup_values(values: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for value in values {
        if !out.contains(value) {
            out.push(value.clone());
        }
    }
    out
}

/// Exact port of `mergeCollaborationReadModels`: legacy rows first, Field
/// rows appended, people deduplicated by id (first position, last value,
/// as a JS `Map`), source-type lists unioned in first-seen order, access
/// flags ANDed. Any field row or id overlap in the legacy partition is
/// partition drift and fails closed.
pub fn merge_collaboration_models(legacy: &Value, native: &Value) -> Result<Value, BusinessError> {
    let rows = |model: &Value, key: &str| -> Result<Vec<Value>, BusinessError> {
        model
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(partition_drift)
    };
    let legacy_relations = rows(legacy, "relations")?;
    let legacy_cards = rows(legacy, "cards")?;
    let native_relations = rows(native, "relations")?;
    let native_cards = rows(native, "cards")?;
    let has_field = |row: &Value| {
        text_of(row, "source_type") == Some("field_service_order")
            || text_of(row, "target_type") == Some("field_service_order")
    };
    if legacy_relations.iter().any(has_field) || legacy_cards.iter().any(has_field) {
        return Err(partition_drift());
    }
    let overlaps = |left: &[Value], right: &[Value]| {
        let ids: Vec<String> = left.iter().map(js_id).collect();
        right.iter().any(|row| ids.contains(&js_id(row)))
    };
    if overlaps(&legacy_relations, &native_relations) || overlaps(&legacy_cards, &native_cards) {
        return Err(partition_drift());
    }
    let mut people: Vec<Value> = Vec::new();
    for row in rows(legacy, "people")?
        .into_iter()
        .chain(rows(native, "people")?)
    {
        let id = js_id(&row);
        match people.iter_mut().find(|existing| js_id(existing) == id) {
            Some(slot) => *slot = row,
            None => people.push(row),
        }
    }
    let list_or = |model: &Value, key: &str, fallback: &str| -> Vec<Value> {
        match model.get(key) {
            Some(Value::Null) | None => model
                .get(fallback)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            Some(Value::Array(items)) => items.clone(),
            Some(_) => Vec::new(),
        }
    };
    let mut merged = legacy.clone();
    let Value::Object(fields) = &mut merged else {
        return Err(partition_drift());
    };
    fields.insert(
        "relations".into(),
        Value::Array(
            legacy_relations
                .into_iter()
                .chain(native_relations)
                .collect(),
        ),
    );
    fields.insert(
        "cards".into(),
        Value::Array(legacy_cards.into_iter().chain(native_cards).collect()),
    );
    fields.insert("people".into(), Value::Array(people));
    let mut source_types = list_or(legacy, "sourceTypes", "sourceTypes");
    source_types.extend(list_or(native, "sourceTypes", "sourceTypes"));
    fields.insert(
        "sourceTypes".into(),
        Value::Array(dedup_values(&source_types)),
    );
    let mut card_types = list_or(legacy, "cardSourceTypes", "sourceTypes");
    card_types.extend(list_or(native, "cardSourceTypes", "sourceTypes"));
    fields.insert(
        "cardSourceTypes".into(),
        Value::Array(dedup_values(&card_types)),
    );
    fields.insert("fieldOnlyRelations".into(), Value::Bool(false));
    let both = |key: &str| {
        Value::Bool(
            js_truthy(legacy.get(key).unwrap_or(&Value::Null))
                && js_truthy(native.get(key).unwrap_or(&Value::Null)),
        )
    };
    fields.insert("canWrite".into(), both("canWrite"));
    fields.insert("canReview".into(), both("canReview"));
    Ok(merged)
}

/// Retained `routePrefixes` (longest source wins), mirrored from the
/// work-projection destination registry for the canonical-link stage.
const ROUTE_PREFIXES: &[(&str, &str)] = &[
    ("payroll", "people-organization/people/payroll"),
    ("people", "people-organization/people/directory"),
    ("people/settings", "people-organization/people/hr-settings"),
    ("people/payroll", "people-organization/people/payroll"),
    ("people/payslips", "people-organization/people/payslips"),
    (
        "people/organization",
        "people-organization/people/organization",
    ),
    ("people/roster", "people-organization/people/roster"),
    ("people/evaluation", "people-organization/people/evaluation"),
    ("people/access", "people-organization/people/users-access"),
    ("people/clearance", "people-organization/people/clearance"),
    (
        "people/hire-handoffs",
        "people-organization/people/hire-handoffs",
    ),
    ("people/move", "people-organization/people/move"),
    ("talent", "people-organization/talent"),
    ("benefits", "people-organization/benefits"),
    ("marketing", "customers-sales/marketing"),
    ("ecommerce", "customers-sales/ecommerce"),
    ("customers", "customers-sales/customers/directory"),
    ("crm", "customers-sales/sales/pipeline"),
    ("customer-followups", "customers-sales/sales/followups"),
    (
        "customer-identity",
        "customers-sales/customers/reviews/identity",
    ),
    (
        "customer-duplicates",
        "customers-sales/customers/reviews/duplicates",
    ),
    (
        "customer-access",
        "customers-sales/customers/reviews/access",
    ),
    ("support", "customers-sales/customers/service/cases"),
    (
        "support/incidents",
        "customers-sales/customers/service/incidents",
    ),
    (
        "support/sessions",
        "customers-sales/customers/service/sessions",
    ),
    ("support/sla", "customers-sales/customers/service/sla"),
    (
        "support/ticket-portal",
        "customers-sales/customers/service/portal",
    ),
    ("commerce/orders", "customers-sales/sales/documents/sales"),
    ("commerce", "customers-sales/sales/documents/sales"),
    ("procurement-rfqs", "purchasing/rfqs"),
    ("supplier-bills", "purchasing/supplier-bills"),
    ("landed-costs", "purchasing/landed-costs"),
    ("stock-counts", "inventory-quality/counts"),
    ("stock-transfers", "inventory-quality/transfers"),
    ("stock-transit", "inventory-quality/transit"),
    ("quality", "inventory-quality/quality"),
    ("projects", "projects-routines/projects"),
    ("staff-tasks", "projects-routines/tasks"),
    ("routine-templates", "projects-routines/routines"),
    ("operations", "projects-routines/operations"),
    ("field-service", "services/field-service"),
    ("requests", "services/desk"),
    ("assets", "services/assets/register"),
    ("maintenance", "services/assets/maintenance"),
    ("maintenance/plans", "services/assets/plans"),
    ("legal", "services/legal"),
    ("planning", "production/planning"),
    ("manufacturing", "production/manufacturing"),
    ("handbook", "knowledge/handbook/published"),
    ("learning", "knowledge/learning/assignments"),
    ("learn", "knowledge/guides"),
    ("future-features", "knowledge/roadmap"),
    ("executive", "insights/executive"),
    ("technology", "administration/technology"),
    ("settings", "administration"),
    ("agents", "administration/agents"),
    ("usage", "administration/usage"),
    ("finance", "finance/today"),
    ("finance/sales", "finance/documents/sales"),
    ("finance/invoices", "finance/documents/invoices"),
    ("expenses", "finance/documents/expenses"),
    ("finance/contracts", "finance/documents/contracts"),
    ("finance/due-drafts", "finance/documents/due-drafts"),
    ("finance/payments", "finance/cash/payments"),
    ("finance/bank", "finance/cash/bank"),
    ("finance/supplier-batches", "finance/cash/supplier-batches"),
    ("finance/refunds", "finance/cash/refunds"),
    ("finance/collections", "finance/cash/collections"),
    ("finance/accounting", "finance/accounting/journals"),
    ("finance/journals", "finance/accounting/journals"),
    ("finance/tax", "finance/accounting/tax"),
    ("finance/close", "finance/accounting/close"),
    ("finance/hotels", "finance/accounting/hotels"),
    (
        "finance/hotel-accounts",
        "finance/accounting/hotels/accounts",
    ),
    (
        "finance/hotel-documents",
        "finance/accounting/hotel-documents",
    ),
    ("finance/restaurants", "finance/accounting/restaurants"),
    ("finance/engines", "finance/accounting/engines"),
    ("finance/assets", "finance/accounting/assets"),
    ("finance/instruments", "finance/accounting/instruments"),
    (
        "finance/book-adjustments",
        "finance/accounting/book-adjustments",
    ),
    ("finance/reports", "finance/reports/company"),
    ("finance/group", "finance/reports/group"),
    ("finance/group-editions", "finance/reports/group-editions"),
    (
        "finance/hospitality-settings",
        "finance/setup/hospitality-settings",
    ),
    ("finance/hotel-import", "finance/setup/hotel-import"),
    ("finance/asset-policies", "finance/setup/asset-policies"),
    ("finance/thai-tax", "finance/setup/thai-tax"),
    ("finance/thai-documents", "finance/setup/thai-documents"),
    (
        "finance/statement-packages",
        "finance/reports/statement-packages",
    ),
    ("hospitality/setup", "pms/setup"),
    ("feed", "home"),
    ("manage-erpx", "erpx-management"),
    ("manage-erpx/billing/usage", "erpx-management/usage"),
    ("manage-erpx/iam", "erpx-management/iam"),
];

fn route_prefix_match(source: &str) -> Option<(&'static str, &'static str)> {
    ROUTE_PREFIXES
        .iter()
        .filter(|(key, _)| {
            source == *key
                || source
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|(key, _)| key.len())
        .copied()
}

fn route_path(source: &str) -> String {
    match route_prefix_match(source) {
        Some((key, next)) => format!("{}{}", next, &source[key.len()..]),
        None => source.to_owned(),
    }
}

fn split_href(href: &str) -> (&str, &str, &str) {
    // (origin, pathname, ?query/#hash suffix)
    let (origin, rest) = match href.find("://") {
        Some(at) => match href[at + 3..].find('/') {
            Some(slash) => href.split_at(at + 3 + slash),
            None => (href, ""),
        },
        None => ("", href),
    };
    let end = rest.find(['?', '#']).map_or(rest.len(), |at| at);
    (origin, &rest[..end], &rest[end..])
}

fn workspace_parts(pathname: &str) -> Option<(String, String)> {
    // /^(\/holdings\/[^/]+(?:\/branches\/[^/]+)?(?:\/departments\/[^/]+)?)(?:\/(.*))?$/
    let rest = pathname.strip_prefix("/holdings/")?;
    let mut segments = rest.split('/');
    let holding = segments.next()?;
    if holding.is_empty() {
        return None;
    }
    let mut base = format!("/holdings/{holding}");
    let mut tail: Vec<&str> = segments.collect();
    // Optional scopes are consumed in regex order: branches, then
    // departments. A branch-scoped href may carry both scopes, so the
    // departments stage must still run after branches (and only there).
    for scope in ["branches", "departments"] {
        if tail.first().is_some_and(|s| *s == scope) && tail.len() > 1 && !tail[1].is_empty() {
            base.push('/');
            base.push_str(scope);
            base.push('/');
            base.push_str(tail[1]);
            tail.drain(..2);
        }
    }
    Some((base, tail.join("/")))
}

/// Bounded port of `canonicalUiHref`: the workspace-base, `/platform` and
/// longest-`routePrefixes` stages, plus the legacy single-id record stage
/// (`<prefix>/<id>` -> `<routed>/<id>/overview`, the registry default
/// section). Destination-selection stages are omitted: owner hrefs in this
/// payload are already record paths, and the registry stays the authority
/// for page-level links.
fn canonical_ui_href(href: &str) -> String {
    if href.is_empty() || href.starts_with("/api/") || href.starts_with('#') {
        return href.to_owned();
    }
    let absolute = href.starts_with("http://") || href.starts_with("https://");
    let (origin, pathname, suffix) = split_href(href);
    if absolute {
        let host = origin
            .split("://")
            .nth(1)
            .unwrap_or_default()
            .split('@')
            .last()
            .unwrap_or_default()
            .split(':')
            .next()
            .unwrap_or_default();
        let local = host == "127.0.0.1"
            || host
                .rsplitn(2, '.')
                .nth(1)
                .is_some_and(|top| top == "jesadakorn.com" || top == "localhost")
            || host == "jesadakorn.com"
            || host == "localhost"
            || host.ends_with(".jesadakorn.com")
            || host.ends_with(".localhost");
        if !local {
            return href.to_owned();
        }
    }
    if pathname == "/platform" || pathname.starts_with("/platform/") {
        let path = pathname["/platform".len()..].trim_start_matches('/');
        let platform_path = if path.is_empty() || path == "home" {
            ""
        } else if path == "billing/usage" {
            "usage"
        } else if let Some(rest) = path.strip_prefix("billing") {
            rest
        } else {
            path
        };
        let next = if platform_path.is_empty() {
            format!("/holdings/erpx/erpx-management{suffix}")
        } else if platform_path.starts_with('/') {
            format!("/holdings/erpx/erpx-management{platform_path}{suffix}")
        } else {
            format!("/holdings/erpx/erpx-management/{platform_path}{suffix}")
        };
        let next = if absolute {
            format!("{origin}{next}")
        } else {
            next
        };
        return canonical_ui_href(&next);
    }
    let Some((base, path)) = workspace_parts(pathname) else {
        return href.to_owned();
    };
    if path.is_empty() {
        return href.to_owned();
    }
    let routed = route_path(&path);
    // Legacy record stage: `<prefix>/<id>` with no section yet gains the
    // default record section, unless the id is a reserved segment.
    let is_record_id = |source: &str| -> bool {
        let Some((key, _)) = route_prefix_match(source) else {
            return false;
        };
        let rest = &source[key.len()..];
        let rest = rest.strip_prefix('/').unwrap_or_default();
        !rest.is_empty()
            && !rest.contains('/')
            && !matches!(
                rest,
                "new" | "current" | "archived" | "settings" | "history" | "runs" | "drafts"
            )
    };
    let final_path = if is_record_id(&path) {
        format!("{routed}/overview")
    } else {
        routed
    };
    format!("{origin}{base}/{final_path}{suffix}")
}

fn canonical_destination_link(href: &str) -> String {
    if href.starts_with("/api/") {
        return href.to_owned();
    }
    if href.starts_with("/holdings/")
        || href.starts_with("/platform")
        || href.starts_with("http://")
        || href.starts_with("https://")
    {
        return canonical_ui_href(href);
    }
    let source = href
        .strip_prefix('/')
        .unwrap_or_default()
        .split(['?', '#'])
        .next()
        .unwrap_or_default();
    let known = route_prefix_match(source).is_some()
        || [
            "work",
            "calendar",
            "inbox",
            "sales",
            "customers",
            "knowledge",
            "pos",
            "pms",
        ]
        .contains(&source.split('/').next().unwrap_or_default());
    if !href.starts_with('/') || !known {
        return href.to_owned();
    }
    let base = "/holdings/__route_scope";
    let rewritten = canonical_ui_href(&format!("{base}{href}"));
    rewritten
        .strip_prefix(base)
        .map_or_else(|| rewritten.clone(), str::to_owned)
}

/// Port of `canonicalDestinationLinks`: only string values under an
/// `href`, `*Href` or `*_href` key change; everything else recurses.
pub fn canonical_destination_links(value: &Value) -> Value {
    match value {
        Value::Array(items) => {
            Value::Array(items.iter().map(canonical_destination_links).collect())
        }
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| {
                    // TS: /^(?:href|\w*Href|\w*_href)$/ — the word prefix may be empty.
                    let word_prefix = |prefix: &str| {
                        prefix
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    };
                    let is_href_key = key == "href"
                        || key.strip_suffix("Href").is_some_and(word_prefix)
                        || key.strip_suffix("_href").is_some_and(word_prefix);
                    let next = if is_href_key {
                        match item {
                            Value::String(text) => Value::String(canonical_destination_link(text)),
                            other => canonical_destination_links(other),
                        }
                    } else {
                        canonical_destination_links(item)
                    };
                    (key.clone(), next)
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

pub fn collaboration_work_router(
    targets: Vec<CollaborationWorkHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = CollaborationWorkHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/collaboration",
            get(read_workspace).post(command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/collaboration/cards/{id}",
            get(read_card),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/collaboration/relations/{id}",
            get(read_relation),
        )
        .with_state(Arc::new(state)))
}

fn target<'a>(
    state: &'a CollaborationWorkHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CollaborationWorkHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn check_origin(
    target: &CollaborationWorkHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    match unique_header(headers, header::ORIGIN)? {
        Some(value) if value == target.origin => Ok(()),
        _ => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )),
    }
}

pub async fn read_workspace(
    State(state): State<Arc<CollaborationWorkHttpState>>,
    Path(slug): Path<String>,
    erpx_platform_runtime_server::public::http_support::Query(query): erpx_platform_runtime_server::public::http_support::Query<ReadQuery>,
    request: Request,
) -> Response {
    match query.format.as_deref() {
        Some("csv") => return read_export(State(state), Path(slug), request).await,
        Some(format) if format != "json" => {
            return error_response(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE",
                "A native collaboration export is not available.",
            ));
        }
        _ => {}
    }
    read_workspace_merged(state, slug, request).await
}

/// Workspace GET branch: flatten the legacy access facts, then merge the
/// native Field partition when the backend resolves a `field_service`
/// actor. An invalid Field model or partition drift fails closed with
/// `NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID`, never a partial merge.
async fn read_workspace_merged(
    state: Arc<CollaborationWorkHttpState>,
    slug: String,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?.clone();
        let reply = target
            .backend
            .read(CollaborationWorkHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: CollaborationWorkReadKind::Workspace,
            })
            .await?;
        let CollaborationWorkHttpReadReply::Workspace(data) = reply else {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_COLLABORATION_RESPONSE_INVALID",
                "Collaboration workspace unavailable.",
            ));
        };
        let legacy = workspace_read_model(&data);
        // Retained route: the Field transport runs only for a
        // `field_service` actor; a missing or invalid Field model
        // there fails closed, never a silent legacy-only merge.
        let field_request = || CollaborationWorkHttpFieldReadRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
        };
        if !target.backend.field_presence(field_request()).await? {
            return Ok(legacy);
        }
        match target.backend.field_workspace(field_request()).await? {
            None => Err(field_response_invalid()),
            Some(model) => {
                if !valid_field_collaboration_model(&model) {
                    return Err(field_response_invalid());
                }
                merge_collaboration_models(&legacy, &model)
            }
        }
    }
    .await;
    match result {
        Ok(model) => bounded(canonical_destination_links(&model)),
        Err(error) => error_response(error),
    }
}

fn export_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE",
        "A native collaboration export is not available.",
    )
}

/// CSV attachment for `GET /collaboration?format=csv`. The download body is
/// the committed export content itself; a backend reply whose format or
/// SHA-256 does not match its content fails closed instead of downloading.
/// Presentation is the retained TS route's: `text/csv; charset=utf-8`,
/// `attachment; filename="erpx-collaboration.csv"`, the unquoted SHA-256
/// as `ETag`, and `Cache-Control: private, no-store`.
pub async fn read_export(
    State(state): State<Arc<CollaborationWorkHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        // Retained route: a `field_service` actor has no complete native
        // export, so the CSV branch fails closed on the module fact
        // before any export (or Field) read.
        if target
            .backend
            .field_presence(CollaborationWorkHttpFieldReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
            })
            .await?
        {
            return Err(field_export_unavailable());
        }
        target
            .backend
            .export(CollaborationWorkHttpExportRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
            })
            .await
    }
    .await;
    let data = match result {
        Ok(data) => data,
        Err(error) => return error_response(error),
    };
    if data.format != "csv" || sha256_hex(&data.content) != data.sha256 {
        return error_response(export_unavailable());
    }
    let Ok(digest) = HeaderValue::from_str(&data.sha256) else {
        return error_response(export_unavailable());
    };
    let mut response = (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"erpx-collaboration.csv\""),
            ),
            (HeaderName::from_static("etag"), digest),
        ],
        data.content,
    )
        .into_response();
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

pub async fn read_card(
    State(state): State<Arc<CollaborationWorkHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    read(state, slug, CollaborationWorkReadKind::Card { id }, request).await
}

pub async fn read_relation(
    State(state): State<Arc<CollaborationWorkHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    read(
        state,
        slug,
        CollaborationWorkReadKind::Relation { id },
        request,
    )
    .await
}

async fn read(
    state: Arc<CollaborationWorkHttpState>,
    slug: String,
    kind: CollaborationWorkReadKind,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        target
            .backend
            .read(CollaborationWorkHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
            })
            .await
    }
    .await;
    match result {
        Ok(CollaborationWorkHttpReadReply::Workspace(value)) => bounded(*value),
        Ok(CollaborationWorkHttpReadReply::Card(value)) => bounded(*value),
        Ok(CollaborationWorkHttpReadReply::Relation(value)) => bounded(*value),
        Err(error) => error_response(error),
    }
}

fn command_operation(raw: &Value) -> Result<(String, Option<String>), BusinessError> {
    let entity = raw.get("entity").and_then(Value::as_str).ok_or_else(|| {
        BusinessError::invalid(
            "COLLABORATION_INPUT_INVALID",
            "Choose a collaboration command.",
        )
    })?;
    match entity {
        "relation" => {
            if raw.get("action").and_then(Value::as_str) == Some("remove") {
                Ok((
                    "collaboration.relation.remove".into(),
                    Some(
                        raw.get("id")
                            .and_then(Value::as_str)
                            .filter(|value| !value.is_empty())
                            .ok_or_else(|| {
                                BusinessError::invalid(
                                    "COLLABORATION_INPUT_INVALID",
                                    "Choose a relation to remove.",
                                )
                            })?
                            .to_owned(),
                    ),
                ))
            } else {
                Ok(("collaboration.relation.create".into(), None))
            }
        }
        "card" => match raw.get("id").and_then(Value::as_str) {
            None => Ok(("collaboration.action.create".into(), None)),
            Some(id) if !id.is_empty() => {
                let action = raw
                    .get("action")
                    .and_then(Value::as_str)
                    .filter(|action| matches!(*action, "complete" | "reassign" | "cancel"))
                    .ok_or_else(|| {
                        BusinessError::invalid(
                            "COLLABORATION_INPUT_INVALID",
                            "Choose a card action.",
                        )
                    })?;
                Ok((
                    format!("collaboration.action.{action}"),
                    Some(id.to_owned()),
                ))
            }
            Some(_) => Err(BusinessError::invalid(
                "COLLABORATION_INPUT_INVALID",
                "Choose a card action.",
            )),
        },
        _ => Err(BusinessError::invalid(
            "COLLABORATION_INPUT_INVALID",
            "Choose a collaboration command.",
        )),
    }
}

pub async fn command(
    State(state): State<Arc<CollaborationWorkHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = async {
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        let key = command_key(&headers)?;
        let raw = json_body(request).await?;
        let (operation, id) = command_operation(&raw)?;
        let decoded = decode_work_command(&operation, id.as_deref(), &raw)?;
        Ok(PreparedCommand {
            target,
            change: decoded.change,
            input: decoded.input,
            raw,
            key,
        })
    }
    .await;
    match prepared {
        Ok(prepared) => {
            let PreparedCommand {
                target,
                change,
                input,
                raw,
                key,
            } = prepared;
            // Retained POST branch: a field-owned command routes to the
            // Field backend first (the strict origin above is the retained
            // re-check); legacy creates skip it entirely, and stored-row
            // commands let the backend classify the persisted endpoints.
            // `Ok(None)` falls through to the legacy command, keeping the
            // single-owner backend authoritative until it overrides.
            if field_command_owned(&change) != Some(false) {
                let field = target
                    .backend
                    .field_command(CollaborationWorkHttpFieldCommandRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        change: change.clone(),
                        input: raw.clone(),
                        key: key.clone(),
                    })
                    .await;
                match field {
                    Ok(Some(receipt)) => {
                        let value = serde_json::to_value(&receipt)
                            .map(|value| canonical_destination_links(&value))
                            .unwrap_or_else(|_| serde_json::json!(receipt));
                        return bounded(value);
                    }
                    Ok(None) => {}
                    Err(error) => return error_response(error),
                }
            }
            match target
                .backend
                .command(CollaborationWorkHttpCommandRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    change,
                    input,
                    key,
                })
                .await
            {
                Ok(receipt) => bounded(receipt),
                Err(error) => error_response(error),
            }
        }
        Err(error) => error_response(error),
    }
}

struct PreparedCommand {
    target: CollaborationWorkHttpTarget,
    change: Change,
    input: Value,
    raw: Value,
    key: CommandKey,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::collaboration_work::ExportRelationRow;
    use erpx_platform_runtime_server::public::http_support::{
        HeaderValue, Query, StatusCode,
        body::{Body, to_bytes},
        serve,
    };
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        reads: Mutex<Vec<(String, String, &'static str)>>,
        commands: Mutex<Vec<(String, String, Change)>>,
        exports: Mutex<Vec<(String, String)>>,
        field_reads: Mutex<usize>,
        field_commands: Mutex<usize>,
        field_model: Option<Value>,
        field_presence: Option<bool>,
        field_workspace_fails: bool,
        route_field_commands: bool,
        tamper_export: bool,
        failure: Option<BusinessError>,
    }

    fn valid_field_model() -> Value {
        json!({
            "relations": [{
                "id": "rel-field-1",
                "source_type": "field_service_order",
                "source_id": "order-1",
                "target_type": "support_ticket",
                "target_id": "ticket-9",
                "version": 1
            }],
            "cards": [{
                "id": "card-field-1",
                "source_type": "field_service_order",
                "source_id": "order-1",
                "source_title": "Fix pump",
                "source_href": "/field-service/order-1",
                "owner_id": "person-2",
                "title": "Visit site",
                "status": "open",
                "version": 2,
                "due_at": 123,
                "owner_eligible": 1
            }],
            "people": [
                {"id": "person-1", "name": "Native Name"},
                {"id": "person-2", "name": "Tech"}
            ],
            "sourceTypes": ["field_service_order", "support_ticket"],
            "cardSourceTypes": ["field_service_order"],
            "fieldOnlyRelations": true,
            "canWrite": true,
            "canReview": true
        })
    }

    impl CollaborationWorkHttpBackend for FakeBackend {
        fn read<'a>(
            &'a self,
            request: CollaborationWorkHttpReadRequest<'a>,
        ) -> CollaborationWorkHttpFuture<'a, CollaborationWorkHttpReadReply> {
            let kind = match &request.kind {
                CollaborationWorkReadKind::Workspace => "workspace",
                CollaborationWorkReadKind::Card { .. } => "card",
                CollaborationWorkReadKind::Relation { .. } => "relation",
            };
            self.reads.lock().unwrap().push((
                request.host.into(),
                request.holding_slug.into(),
                kind,
            ));
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(match request.kind {
                    CollaborationWorkReadKind::Workspace => {
                        CollaborationWorkHttpReadReply::Workspace(Box::new(
                            CollaborationWorkspaceData {
                                access: json!({"canWrite": true}),
                                relations: vec![json!({
                                    "id": "rel-legacy-1",
                                    "source_type": "support_ticket",
                                    "source_id": "ticket-1",
                                    "target_type": "commerce_order",
                                    "target_id": "order-9",
                                    "version": 1
                                })],
                                cards: vec![json!({
                                    "id": "card-legacy-1",
                                    "source_type": "support_ticket",
                                    "source_id": "ticket-1",
                                    "version": 1
                                })],
                                people: vec![json!({"id": "person-1", "name": "Legacy Name"})],
                                source_types: vec!["support_ticket".into()],
                            },
                        ))
                    }
                    CollaborationWorkReadKind::Card { id } => {
                        CollaborationWorkHttpReadReply::Card(Box::new(CollaborationCardData {
                            access: json!({"canWrite": true}),
                            card: json!({"id": id, "status": "open"}),
                        }))
                    }
                    CollaborationWorkReadKind::Relation { id } => {
                        CollaborationWorkHttpReadReply::Relation(Box::new(
                            CollaborationRelationData {
                                access: json!({"canWrite": true}),
                                relation: json!({"id": id, "status": "active"}),
                            },
                        ))
                    }
                })
            })
        }

        fn command<'a>(
            &'a self,
            request: CollaborationWorkHttpCommandRequest<'a>,
        ) -> CollaborationWorkHttpFuture<'a, Receipt> {
            self.commands.lock().unwrap().push((
                request.host.into(),
                request.holding_slug.into(),
                request.change.clone(),
            ));
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(Receipt {
                    id: "record-relation-key".into(),
                    version: 1,
                    status: "active",
                })
            })
        }

        fn export<'a>(
            &'a self,
            request: CollaborationWorkHttpExportRequest<'a>,
        ) -> CollaborationWorkHttpFuture<'a, CollaborationExportData> {
            self.exports
                .lock()
                .unwrap()
                .push((request.host.into(), request.holding_slug.into()));
            let tamper_export = self.tamper_export;
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                let relations = vec![ExportRelationRow {
                    id: "rel-1".into(),
                    status: "active".into(),
                    left_kind: "support_ticket".into(),
                    left_id: "ticket-1".into(),
                    left_title: "Login broken".into(),
                    right_kind: "commerce_order".into(),
                    right_id: "order-1".into(),
                    right_title: "Order 1".into(),
                    relation: "related".into(),
                    version: "2".into(),
                    reason: "Same customer".into(),
                }];
                let mut data =
                    CollaborationExportData::new("collaboration-export-test-1", &relations, &[]);
                if tamper_export {
                    data.sha256 = "0".repeat(64);
                }
                Ok(data)
            })
        }

        fn field_presence<'a>(
            &'a self,
            _request: CollaborationWorkHttpFieldReadRequest<'a>,
        ) -> CollaborationWorkHttpFuture<'a, bool> {
            let presence = self.field_presence.or_else(|| {
                self.field_model.as_ref().map(|_| true)
            });
            Box::pin(async move { Ok(presence.unwrap_or(false)) })
        }

        fn field_workspace<'a>(
            &'a self,
            _request: CollaborationWorkHttpFieldReadRequest<'a>,
        ) -> CollaborationWorkHttpFuture<'a, Option<Value>> {
            *self.field_reads.lock().unwrap() += 1;
            if self.field_workspace_fails {
                return Box::pin(async {
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "TEST_FIELD_READ_FAILED",
                        "Field read failed.",
                    ))
                });
            }
            let model = self.field_model.clone();
            Box::pin(async move { Ok(model) })
        }

        fn field_command<'a>(
            &'a self,
            _request: CollaborationWorkHttpFieldCommandRequest<'a>,
        ) -> CollaborationWorkHttpFuture<'a, Option<Receipt>> {
            *self.field_commands.lock().unwrap() += 1;
            let routed = self.route_field_commands;
            Box::pin(async move {
                Ok(routed.then(|| Receipt {
                    id: "field-receipt-1".into(),
                    version: 1,
                    status: "active",
                }))
            })
        }
    }

    fn make_target(backend: Arc<FakeBackend>) -> CollaborationWorkHttpTarget {
        CollaborationWorkHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn state(target: CollaborationWorkHttpTarget) -> Arc<CollaborationWorkHttpState> {
        Arc::new(CollaborationWorkHttpState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
        })
    }

    fn post_request(body: &str, origin: Option<&str>, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn get_request() -> Request {
        Request::builder()
            .method("GET")
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap()
    }

    async fn body(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn router_rejects_ambiguous_or_unregistered_targets() {
        let backend = Arc::new(FakeBackend::default());
        let mut target = make_target(backend.clone());
        target.origin = "http://acme.example.test".into();
        assert!(collaboration_work_router(vec![target]).is_err());
        assert!(
            collaboration_work_router(vec![make_target(backend.clone()), make_target(backend)])
                .is_err()
        );
        assert!(
            collaboration_work_router(vec![make_target(Arc::new(FakeBackend::default()))]).is_ok()
        );
    }

    #[tokio::test]
    async fn reads_bind_exact_host_and_holding() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let response = read_card(
            State(state.clone()),
            Path(("acme".into(), "card-1".into())),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["card"]["id"], "card-1");
        let response = read_relation(
            State(state.clone()),
            Path(("acme".into(), "relation-1".into())),
            get_request(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        let mut wrong = get_request();
        wrong
            .headers_mut()
            .insert("host", HeaderValue::from_static("other.test"));
        let response = read_card(State(state), Path(("acme".into(), "card-1".into())), wrong).await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        assert_eq!(backend.reads.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn command_shape_selects_the_reused_operation_and_requires_origin_and_key() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let payload = json!({
            "entity":"relation",
            "sourceType":"support_ticket",
            "sourceId":"ticket-1",
            "targetType":"field_service_order",
            "targetId":"order-1",
            "relation":"related",
            "reason":"Same customer issue"
        })
        .to_string();
        for request in [
            post_request(&payload, None, Some("collaboration-key-0001")),
            post_request(
                &payload,
                Some("https://evil.test"),
                Some("collaboration-key-0001"),
            ),
            post_request(&payload, Some("https://acme.example.test"), None),
        ] {
            let response = command(State(state.clone()), Path("acme".into()), request).await;
            assert!(matches!(
                body(response).await.0,
                StatusCode::FORBIDDEN | StatusCode::UNPROCESSABLE_ENTITY
            ));
        }
        assert!(backend.commands.lock().unwrap().is_empty());
        let response = command(
            State(state),
            Path("acme".into()),
            post_request(
                &payload,
                Some("https://acme.example.test"),
                Some("collaboration-key-0001"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["status"], "active");
        assert!(matches!(
            backend.commands.lock().unwrap()[0].2,
            Change::CreateRelation { .. }
        ));
    }

    #[tokio::test]
    async fn card_actions_and_removals_require_their_identifiers() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        for payload in [
            json!({"entity":"relation","action":"remove","reason":"No longer related"}),
            json!({"entity":"card","id":"card-1","reason":"Done"}),
            json!({"entity":"card","action":"complete"}),
        ] {
            let response = command(
                State(state.clone()),
                Path("acme".into()),
                post_request(
                    &payload.to_string(),
                    Some("https://acme.example.test"),
                    Some("collaboration-key-0009"),
                ),
            )
            .await;
            assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        }
        let response = command(
            State(state),
            Path("acme".into()),
            post_request(
                &json!({
                    "entity":"card",
                    "id":"card-1",
                    "action":"complete",
                    "expectedVersion":2,
                    "evidence":"Delivered",
                    "reason":"Work is complete"
                })
                .to_string(),
                Some("https://acme.example.test"),
                Some("collaboration-key-0010"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        assert!(matches!(
            backend.commands.lock().unwrap()[0].2,
            Change::ChangeCard {
                expected_version: 2,
                ..
            }
        ));
    }

    async fn text_body(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn export_read_returns_csv_attachment_for_the_bound_holding() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        // The retained download link is the workspace GET with format=csv.
        let response = read_workspace(
            State(state.clone()),
            Path("acme".into()),
            Query(ReadQuery {
                format: Some("csv".into()),
            }),
            get_request(),
        )
        .await;
        let (status, headers, text) = text_body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers.get(header::CONTENT_TYPE).unwrap(),
            "text/csv; charset=utf-8"
        );
        assert_eq!(
            headers.get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"erpx-collaboration.csv\""
        );
        assert_eq!(
            headers.get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        // Retained TS route: `ETag: result.sha256` (unquoted).
        assert_eq!(headers.get("etag").unwrap().to_str().unwrap(), sha256_hex(&text));
        assert!(headers.get("x-content-sha256").is_none());
        assert!(text.starts_with("\"kind\",\"id\",\"status\""));
        assert!(text.contains("\"relation\",\"rel-1\",\"active\""));
        assert!(text.contains("\"Login broken\""));
        assert_eq!(
            backend.exports.lock().unwrap().as_slice(),
            [("acme.example.test".into(), "acme".into())]
        );

        let response = read_export(State(state), Path("other".into()), get_request()).await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        assert_eq!(backend.exports.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn export_default_backend_fails_closed_and_other_formats_stay_unavailable() {
        #[derive(Default)]
        struct MinimalBackend;
        impl CollaborationWorkHttpBackend for MinimalBackend {
            fn read<'a>(
                &'a self,
                _request: CollaborationWorkHttpReadRequest<'a>,
            ) -> CollaborationWorkHttpFuture<'a, CollaborationWorkHttpReadReply> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
            fn command<'a>(
                &'a self,
                _request: CollaborationWorkHttpCommandRequest<'a>,
            ) -> CollaborationWorkHttpFuture<'a, Receipt> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
        }
        let state = state(CollaborationWorkHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(MinimalBackend),
        });
        let response = read_export(State(state.clone()), Path("acme".into()), get_request()).await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE"
        );

        let response = read_workspace(
            State(state),
            Path("acme".into()),
            Query(ReadQuery {
                format: Some("xml".into()),
            }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn workspace_flattens_access_without_a_field_actor() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let response = read_workspace(
            State(state),
            Path("acme".into()),
            Query(ReadQuery { format: None }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["canWrite"], true);
        assert_eq!(value["data"]["canReview"], false);
        assert!(value["data"].get("access").is_none());
        assert_eq!(value["data"]["relations"][0]["id"], "rel-legacy-1");
        // Retained route: without the `field_service` module the Field
        // transport is never called.
        assert_eq!(*backend.field_reads.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn workspace_merges_the_validated_field_partition() {
        let backend = Arc::new(FakeBackend {
            field_model: Some(valid_field_model()),
            ..FakeBackend::default()
        });
        let state = state(make_target(backend));
        let response = read_workspace(
            State(state),
            Path("acme".into()),
            Query(ReadQuery { format: None }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["relations"].as_array().unwrap().len(), 2);
        assert_eq!(value["data"]["cards"].as_array().unwrap().len(), 2);
        // JS Map semantics: first position, last value for a shared person.
        assert_eq!(value["data"]["people"][0]["name"], "Native Name");
        assert_eq!(value["data"]["people"].as_array().unwrap().len(), 2);
        assert_eq!(
            value["data"]["sourceTypes"],
            json!(["support_ticket", "field_service_order"])
        );
        // Legacy has no cardSourceTypes, so the merge falls back to its
        // sourceTypes before unioning the Field card types.
        assert_eq!(
            value["data"]["cardSourceTypes"],
            json!(["support_ticket", "field_service_order"])
        );
        assert_eq!(value["data"]["fieldOnlyRelations"], false);
        assert_eq!(value["data"]["canWrite"], true);
        assert_eq!(value["data"]["canReview"], false);
        assert_eq!(
            value["data"]["cards"][1]["source_href"],
            "/services/field-service/order-1/overview"
        );
    }

    #[tokio::test]
    async fn workspace_invalid_field_model_and_drift_fail_closed() {
        let mut invalid = valid_field_model();
        invalid["cardSourceTypes"] = json!(["support_ticket"]);
        let backend = Arc::new(FakeBackend {
            field_model: Some(invalid),
            ..FakeBackend::default()
        });
        let invalid_state = state(make_target(backend));
        let response = read_workspace(
            State(invalid_state),
            Path("acme".into()),
            Query(ReadQuery { format: None }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
        );

        let mut drift = valid_field_model();
        drift["cards"][0]["id"] = json!("card-legacy-1");
        let backend = Arc::new(FakeBackend {
            field_model: Some(drift),
            ..FakeBackend::default()
        });
        let drift_state = state(make_target(backend));
        let response = read_workspace(
            State(drift_state),
            Path("acme".into()),
            Query(ReadQuery { format: None }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
        );
    }

    #[tokio::test]
    async fn csv_with_a_field_actor_is_unavailable_before_export() {
        let backend = Arc::new(FakeBackend {
            field_model: Some(valid_field_model()),
            ..FakeBackend::default()
        });
        let state = state(make_target(backend.clone()));
        let response = read_workspace(
            State(state),
            Path("acme".into()),
            Query(ReadQuery {
                format: Some("csv".into()),
            }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "NATIVE_FIELD_EXPORT_UNAVAILABLE");
        assert!(backend.exports.lock().unwrap().is_empty());
        // The gate is the module fact only: no Field read runs either.
        assert_eq!(*backend.field_reads.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn field_actor_without_a_model_fails_closed_and_absent_actor_skips_the_read() {
        // TS: a `field_service` actor whose Field reply carries no
        // model gets 503 RESPONSE_INVALID, never a legacy-only merge.
        let backend = Arc::new(FakeBackend {
            field_presence: Some(true),
            ..FakeBackend::default()
        });
        let response = read_workspace(
            State(state(make_target(backend))),
            Path("acme".into()),
            Query(ReadQuery { format: None }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
        );

        // TS: without the module the Field transport is never called,
        // so a failing Field read cannot break JSON or CSV answers.
        let backend = Arc::new(FakeBackend {
            field_presence: Some(false),
            field_workspace_fails: true,
            ..FakeBackend::default()
        });
        let st = state(make_target(backend.clone()));
        let response = read_workspace(
            State(st.clone()),
            Path("acme".into()),
            Query(ReadQuery { format: None }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["relations"].as_array().unwrap().len(), 1);
        let response = read_workspace(
            State(st),
            Path("acme".into()),
            Query(ReadQuery {
                format: Some("csv".into()),
            }),
            get_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(*backend.field_reads.lock().unwrap(), 0);
        assert_eq!(backend.exports.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn field_owned_create_routes_to_the_field_backend() {
        let backend = Arc::new(FakeBackend {
            route_field_commands: true,
            ..FakeBackend::default()
        });
        let field_state = state(make_target(backend.clone()));
        let payload = json!({
            "entity":"relation",
            "sourceType":"support_ticket",
            "sourceId":"ticket-1",
            "targetType":"field_service_order",
            "targetId":"order-1",
            "relation":"related",
            "reason":"Same customer issue"
        })
        .to_string();
        let response = command(
            State(field_state),
            Path("acme".into()),
            post_request(
                &payload,
                Some("https://acme.example.test"),
                Some("field-route-key-01"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], "field-receipt-1");
        assert_eq!(*backend.field_commands.lock().unwrap(), 1);
        assert!(backend.commands.lock().unwrap().is_empty());

        // A legacy create never reaches the Field backend.
        let legacy = json!({
            "entity":"relation",
            "sourceType":"support_ticket",
            "sourceId":"ticket-1",
            "targetType":"support_ticket",
            "targetId":"ticket-2",
            "relation":"related",
            "reason":"Same customer issue"
        })
        .to_string();
        let legacy_state = state(make_target(backend.clone()));
        let response = command(
            State(legacy_state),
            Path("acme".into()),
            post_request(
                &legacy,
                Some("https://acme.example.test"),
                Some("legacy-route-key-1"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        assert_eq!(*backend.field_commands.lock().unwrap(), 1);
        assert_eq!(backend.commands.lock().unwrap().len(), 1);
    }

    /// TS route mapping: `access.canWrite === true` / `access.canReview === true`
    /// flattened to top-level booleans; the nested `access` object and any
    /// other access keys never reach the wire.
    #[test]
    fn workspace_read_model_flattens_access_with_strict_true_semantics() {
        let model = |access: Value| {
            workspace_read_model(&CollaborationWorkspaceData {
                access,
                relations: vec![json!({"id": "rel-1"})],
                cards: vec![],
                people: vec![json!({"id": "person-1"})],
                source_types: vec!["support_ticket".into()],
            })
        };
        assert_eq!(
            model(json!({"canWrite": true, "canReview": true, "role": "admin"})),
            json!({
                "relations": [{"id": "rel-1"}],
                "cards": [],
                "people": [{"id": "person-1"}],
                "sourceTypes": ["support_ticket"],
                "canWrite": true,
                "canReview": true
            })
        );
        for access in [
            json!({"canWrite": 1, "canReview": "true"}),
            json!({"canWrite": true}),
            json!({}),
            Value::Null,
            json!("yes"),
            json!(["canWrite"]),
        ] {
            let flattened = model(access);
            assert!(flattened.get("access").is_none());
            assert_eq!(
                flattened.as_object().unwrap().len(),
                6,
                "wire model must carry exactly the retained fields: {flattened}"
            );
        }
        let truthy = model(json!({"canWrite": 1, "canReview": "true"}));
        assert_eq!(truthy["canWrite"], false);
        assert_eq!(truthy["canReview"], false);
        let partial = model(json!({"canWrite": true}));
        assert_eq!(partial["canWrite"], true);
        assert_eq!(partial["canReview"], false);
    }

    #[test]
    fn field_model_guard_and_canonical_links_match_the_retained_contract() {
        assert!(valid_field_collaboration_model(&valid_field_model()));
        let mut nested = valid_field_model();
        nested["cards"][0]["source_title"] = json!({"unexpected": "object"});
        assert!(!valid_field_collaboration_model(&nested));
        let mut bad_href = valid_field_model();
        bad_href["cards"][0]["source_href"] = json!("/field-service/other-1");
        assert!(!valid_field_collaboration_model(&bad_href));

        let linked = canonical_destination_links(&json!({
            "title": "/field-service/order-1",
            "source_href": "/field-service/order-1",
            "href": "/api/v1/holdings/acme/collaboration",
            "nested": {"cardHref": "/holdings/acme/field-service/order-1?view=x#top"}
        }));
        assert_eq!(linked["title"], "/field-service/order-1");
        assert_eq!(
            linked["source_href"],
            "/services/field-service/order-1/overview"
        );
        assert_eq!(linked["href"], "/api/v1/holdings/acme/collaboration");
        assert_eq!(
            linked["nested"]["cardHref"],
            "/holdings/acme/services/field-service/order-1/overview?view=x#top"
        );

        // TS key regex /^(?:href|\w*Href|\w*_href)$/: bare `Href`/`_href`
        // match, a hyphenated prefix does not.
        let bare = canonical_destination_links(&json!({
            "Href": "/field-service/order-1",
            "_href": "/field-service/order-1",
            "source-href": "/field-service/order-1"
        }));
        assert_eq!(bare["Href"], "/services/field-service/order-1/overview");
        assert_eq!(bare["_href"], "/services/field-service/order-1/overview");
        assert_eq!(bare["source-href"], "/field-service/order-1");
    }

    #[tokio::test]
    async fn export_with_a_tampered_digest_fails_closed() {
        let backend = Arc::new(FakeBackend {
            tamper_export: true,
            ..FakeBackend::default()
        });
        let state = state(make_target(backend));
        let response = read_export(State(state), Path("acme".into()), get_request()).await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE"
        );
    }

    async fn start_router(backend: Arc<FakeBackend>) -> std::net::SocketAddr {
        let router = collaboration_work_router(vec![make_target(backend)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: String) -> String {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn raw_body(resp: &str) -> &str {
        resp.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    fn raw_status(resp: &str) -> u16 {
        resp.lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    fn get_raw(path: &str, host: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
    }

    fn post_raw(path: &str, payload: &str, origin: bool, key: bool) -> String {
        let mut raw = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        );
        if origin {
            raw.push_str("Origin: https://acme.example.test\r\n");
        }
        if key {
            raw.push_str("Idempotency-Key: collaboration-key-0001\r\n");
        }
        raw.push_str("Connection: close\r\n\r\n");
        raw.push_str(payload);
        raw
    }

    const ERR_NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const ERR_ORIGIN: &str =
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
    const ERR_KEY: &str = r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"A valid Idempotency-Key is required."}}"#;
    const ERR_ENTITY: &str = r#"{"error":{"code":"COLLABORATION_INPUT_INVALID","message":"Choose a collaboration command."}}"#;
    const ERR_REMOVE_ID: &str = r#"{"error":{"code":"COLLABORATION_INPUT_INVALID","message":"Choose a relation to remove."}}"#;
    const ERR_CARD_ACTION: &str =
        r#"{"error":{"code":"COLLABORATION_INPUT_INVALID","message":"Choose a card action."}}"#;
    const ERR_EXPORT_UNAVAILABLE: &str = r#"{"error":{"code":"NATIVE_COLLABORATION_EXPORT_UNAVAILABLE","message":"A native collaboration export is not available."}}"#;
    const ERR_FIELD_EXPORT: &str = r#"{"error":{"code":"NATIVE_FIELD_EXPORT_UNAVAILABLE","message":"A complete native collaboration export is not available."}}"#;
    const ERR_FIELD_INVALID: &str = r#"{"error":{"code":"NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID","message":"Field collaboration is unavailable."}}"#;
    const ERR_INVALID_JSON: &str =
        r#"{"error":{"code":"INVALID_JSON","message":"Provide a valid collaboration command."}}"#;
    const ERR_INPUT_INVALID: &str = r#"{"error":{"code":"COLLABORATION_INPUT_INVALID","message":"Provide a valid collaboration value."}}"#;

    #[tokio::test]
    async fn router_success_bodies_are_byte_exact() {
        let addr = start_router(Arc::new(FakeBackend::default())).await;

        let resp = raw_http(
            addr,
            get_raw("/api/v1/holdings/acme/collaboration", "acme.example.test"),
        )
        .await;
        assert_eq!(raw_status(&resp), 200);
        assert!(resp.contains("cache-control: private, no-store"));
        assert!(resp.contains("referrer-policy: no-referrer"));
        assert!(resp.contains("x-content-type-options: nosniff"));
        let expected = json!({"data": {
            "relations": [{"id": "rel-legacy-1", "source_type": "support_ticket", "source_id": "ticket-1", "target_type": "commerce_order", "target_id": "order-9", "version": 1}],
            "cards": [{"id": "card-legacy-1", "source_type": "support_ticket", "source_id": "ticket-1", "version": 1}],
            "people": [{"id": "person-1", "name": "Legacy Name"}],
            "sourceTypes": ["support_ticket"],
            "canWrite": true,
            "canReview": false
        }});
        assert_eq!(raw_body(&resp), serde_json::to_string(&expected).unwrap());

        let resp = raw_http(
            addr,
            get_raw(
                "/api/v1/holdings/acme/collaboration/cards/card-1",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 200);
        let expected = json!({"data": {"access": {"canWrite": true}, "card": {"id": "card-1", "status": "open"}}});
        assert_eq!(raw_body(&resp), serde_json::to_string(&expected).unwrap());

        let resp = raw_http(
            addr,
            get_raw(
                "/api/v1/holdings/acme/collaboration/relations/relation-1",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 200);
        let expected = json!({"data": {"access": {"canWrite": true}, "relation": {"id": "relation-1", "status": "active"}}});
        assert_eq!(raw_body(&resp), serde_json::to_string(&expected).unwrap());

        let payload = json!({
            "entity": "relation",
            "sourceType": "support_ticket",
            "sourceId": "ticket-1",
            "targetType": "support_ticket",
            "targetId": "ticket-2",
            "relation": "related",
            "reason": "Same customer issue"
        })
        .to_string();
        let resp = raw_http(
            addr,
            post_raw("/api/v1/holdings/acme/collaboration", &payload, true, true),
        )
        .await;
        assert_eq!(raw_status(&resp), 200);
        let expected =
            json!({"data": {"id": "record-relation-key", "version": 1, "status": "active"}});
        assert_eq!(raw_body(&resp), serde_json::to_string(&expected).unwrap());
    }

    #[tokio::test]
    async fn router_merged_workspace_and_field_receipt_are_byte_exact() {
        let backend = Arc::new(FakeBackend {
            field_model: Some(valid_field_model()),
            route_field_commands: true,
            ..FakeBackend::default()
        });
        let addr = start_router(backend).await;

        let resp = raw_http(
            addr,
            get_raw("/api/v1/holdings/acme/collaboration", "acme.example.test"),
        )
        .await;
        assert_eq!(raw_status(&resp), 200);
        let expected = json!({"data": {
            "relations": [
                {"id": "rel-legacy-1", "source_type": "support_ticket", "source_id": "ticket-1", "target_type": "commerce_order", "target_id": "order-9", "version": 1},
                {"id": "rel-field-1", "source_type": "field_service_order", "source_id": "order-1", "target_type": "support_ticket", "target_id": "ticket-9", "version": 1}
            ],
            "cards": [
                {"id": "card-legacy-1", "source_type": "support_ticket", "source_id": "ticket-1", "version": 1},
                {"id": "card-field-1", "source_type": "field_service_order", "source_id": "order-1", "source_title": "Fix pump", "source_href": "/services/field-service/order-1/overview", "owner_id": "person-2", "title": "Visit site", "status": "open", "version": 2, "due_at": 123, "owner_eligible": 1}
            ],
            "people": [{"id": "person-1", "name": "Native Name"}, {"id": "person-2", "name": "Tech"}],
            "sourceTypes": ["support_ticket", "field_service_order"],
            "canWrite": true,
            "canReview": false,
            "cardSourceTypes": ["support_ticket", "field_service_order"],
            "fieldOnlyRelations": false
        }});
        assert_eq!(raw_body(&resp), serde_json::to_string(&expected).unwrap());

        let payload = json!({
            "entity": "relation",
            "sourceType": "support_ticket",
            "sourceId": "ticket-1",
            "targetType": "field_service_order",
            "targetId": "order-1",
            "relation": "related",
            "reason": "Same customer issue"
        })
        .to_string();
        let resp = raw_http(
            addr,
            post_raw("/api/v1/holdings/acme/collaboration", &payload, true, true),
        )
        .await;
        assert_eq!(raw_status(&resp), 200);
        let expected = json!({"data": {"id": "field-receipt-1", "version": 1, "status": "active"}});
        assert_eq!(raw_body(&resp), serde_json::to_string(&expected).unwrap());
    }

    #[tokio::test]
    async fn router_error_bodies_are_byte_exact() {
        let addr = start_router(Arc::new(FakeBackend::default())).await;
        let workspace = "/api/v1/holdings/acme/collaboration";

        let resp = raw_http(addr, get_raw(workspace, "other.test")).await;
        assert_eq!(raw_status(&resp), 404);
        assert_eq!(raw_body(&resp), ERR_NOT_FOUND);

        let resp = raw_http(
            addr,
            get_raw("/api/v1/holdings/other/collaboration", "acme.example.test"),
        )
        .await;
        assert_eq!(raw_status(&resp), 404);
        assert_eq!(raw_body(&resp), ERR_NOT_FOUND);

        let resp = raw_http(
            addr,
            get_raw("/api/v1/holdings/acme/bogus", "acme.example.test"),
        )
        .await;
        assert_eq!(raw_status(&resp), 404);
        assert_eq!(raw_body(&resp), "");

        let payload = json!({"entity": "bogus"}).to_string();
        let resp = raw_http(addr, post_raw(workspace, &payload, false, true)).await;
        assert_eq!(raw_status(&resp), 403);
        assert_eq!(raw_body(&resp), ERR_ORIGIN);

        let resp = raw_http(addr, post_raw(workspace, &payload, true, false)).await;
        assert_eq!(raw_status(&resp), 422);
        assert_eq!(raw_body(&resp), ERR_KEY);

        let resp = raw_http(addr, post_raw(workspace, &payload, true, true)).await;
        assert_eq!(raw_status(&resp), 422);
        assert_eq!(raw_body(&resp), ERR_ENTITY);

        let remove =
            json!({"entity": "relation", "action": "remove", "reason": "No longer related"})
                .to_string();
        let resp = raw_http(addr, post_raw(workspace, &remove, true, true)).await;
        assert_eq!(raw_status(&resp), 422);
        assert_eq!(raw_body(&resp), ERR_REMOVE_ID);

        let card =
            json!({"entity": "card", "id": "card-1", "reason": "Work is complete"}).to_string();
        let resp = raw_http(addr, post_raw(workspace, &card, true, true)).await;
        assert_eq!(raw_status(&resp), 422);
        assert_eq!(raw_body(&resp), ERR_CARD_ACTION);

        let resp = raw_http(addr, post_raw(workspace, "not json", true, true)).await;
        assert_eq!(raw_status(&resp), 422);
        assert_eq!(raw_body(&resp), ERR_INVALID_JSON);

        let resp = raw_http(addr, post_raw(workspace, "[]", true, true)).await;
        assert_eq!(raw_status(&resp), 422);
        assert_eq!(raw_body(&resp), ERR_INPUT_INVALID);

        let resp = raw_http(
            addr,
            post_raw(
                "/api/v1/holdings/acme/collaboration/cards/card-1",
                &payload,
                true,
                true,
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 405);
        assert_eq!(raw_body(&resp), "");

        // Unknown formats stay fail-closed (pinned W87 contract), never a
        // silent workspace fallthrough.
        let resp = raw_http(
            addr,
            get_raw(
                "/api/v1/holdings/acme/collaboration?format=xml",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 503);
        assert_eq!(raw_body(&resp), ERR_EXPORT_UNAVAILABLE);
    }

    #[tokio::test]
    async fn router_field_export_and_invalid_model_errors_are_byte_exact() {
        let field_addr = start_router(Arc::new(FakeBackend {
            field_model: Some(valid_field_model()),
            ..FakeBackend::default()
        }))
        .await;
        let resp = raw_http(
            field_addr,
            get_raw(
                "/api/v1/holdings/acme/collaboration?format=csv",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 503);
        assert_eq!(raw_body(&resp), ERR_FIELD_EXPORT);

        let mut invalid = valid_field_model();
        invalid["cardSourceTypes"] = json!(["support_ticket"]);
        let invalid_addr = start_router(Arc::new(FakeBackend {
            field_model: Some(invalid),
            ..FakeBackend::default()
        }))
        .await;
        let resp = raw_http(
            invalid_addr,
            get_raw("/api/v1/holdings/acme/collaboration", "acme.example.test"),
        )
        .await;
        assert_eq!(raw_status(&resp), 503);
        assert_eq!(raw_body(&resp), ERR_FIELD_INVALID);
    }

    #[tokio::test]
    async fn router_export_csv_bytes_and_headers_are_exact() {
        let addr = start_router(Arc::new(FakeBackend::default())).await;
        let resp = raw_http(
            addr,
            get_raw(
                "/api/v1/holdings/acme/collaboration?format=csv",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 200);
        let relations = vec![ExportRelationRow {
            id: "rel-1".into(),
            status: "active".into(),
            left_kind: "support_ticket".into(),
            left_id: "ticket-1".into(),
            left_title: "Login broken".into(),
            right_kind: "commerce_order".into(),
            right_id: "order-1".into(),
            right_title: "Order 1".into(),
            relation: "related".into(),
            version: "2".into(),
            reason: "Same customer".into(),
        }];
        let expected = CollaborationExportData::new("collaboration-export-test-1", &relations, &[]);
        assert_eq!(raw_body(&resp), expected.content.as_str());
        assert!(resp.contains("content-type: text/csv; charset=utf-8"));
        assert!(resp.contains("content-disposition: attachment; filename=\"erpx-collaboration.csv\""));
        assert!(resp.contains("cache-control: private, no-store"));
        assert!(resp.contains("referrer-policy: no-referrer"));
        assert!(resp.contains("x-content-type-options: nosniff"));
        assert!(resp.contains(&format!("etag: {}", expected.sha256)));
        assert!(!resp.contains("x-content-sha256"));
        assert_eq!(sha256_hex(raw_body(&resp)), expected.sha256);
    }

    #[test]
    fn canonical_links_consume_branch_then_department_scopes() {
        // TS workspacePathParts regex: (?:/branches/<id>)?(?:/departments/<id>)?
        // Both scopes may be present; the record stage still applies after them.
        let linked = canonical_destination_links(&json!({
            "combinedHref": "/holdings/acme/branches/main/departments/ops/field-service/order-1?view=x#top",
            "branchHref": "/holdings/acme/branches/main/field-service/order-1",
            "departmentHref": "/holdings/acme/departments/ops/field-service/order-1",
            "scopedOnlyHref": "/holdings/acme/branches/main/departments/ops",
            "danglingScopeHref": "/holdings/acme/branches/main/departments"
        }));
        assert_eq!(
            linked["combinedHref"],
            "/holdings/acme/branches/main/departments/ops/services/field-service/order-1/overview?view=x#top"
        );
        assert_eq!(
            linked["branchHref"],
            "/holdings/acme/branches/main/services/field-service/order-1/overview"
        );
        assert_eq!(
            linked["departmentHref"],
            "/holdings/acme/departments/ops/services/field-service/order-1/overview"
        );
        assert_eq!(
            linked["scopedOnlyHref"],
            "/holdings/acme/branches/main/departments/ops"
        );
        assert_eq!(
            linked["danglingScopeHref"],
            "/holdings/acme/branches/main/departments"
        );
    }
}
