//! Owner-local stock-count GET reads: gates first, then the retained
//! statements, on the caller's connection.
//!
//! Rust port of the retained TypeScript chains behind
//! `GET /api/v1/holdings/{slug}/stock-counts` and `.../stock-counts/{id}`:
//!
//! - list: `readable` → `requireCountListHistory` (no-id
//!   `countSourceAccess`; a denied `history` axis probes the retained
//!   history variant and a probe miss is `PACKAGE_REQUIRED`) → the
//!   `inventory_rd_count_history_list_*` variant for the queued-authority
//!   outcome and enforcement mode;
//! - detail: `requireCountPurchasedRead(id)` (the crate's
//!   `require_count_flow_read`, marked branches included) → `getCount`
//!   (`readable` + scoped row) → lines / lane-17 lot lines / decisions
//!   statements, with the Workflow audit history behind the
//!   composition-bound [`CountHistoryReadPort`];
//! - page: `readable` → `requireCountListHistory` → counts-scoped
//!   `readListPage` cursor decode → the `*_page_*` variant seek;
//! - options: `readable` only (the retained chain has no purchase gate),
//!   the four owner reads behind the composition-bound
//!   [`CountOptionsReadPort`] (Commerce warehouses/products/stock and
//!   Finance functional currency statements live in those owners).
//!
//! Binding contract (same shape as `native_landed_cost_detail`):
//! composition verifies the account proof and Holding scope, projects
//! the authorized work context onto [`InventoryFlowActor`], resolves the
//! enforcement mode and the queued-authority outcome, binds the
//! Commercial purchase reader, the marked-count authority port (the
//! owner-local `PgMarkedCountAuthorityPort` by default), the
//! Workflow history reader and the options reader, then calls these
//! functions on its own connection. This module never opens a
//! transaction, never accepts a predicate and fails closed with
//! `INVENTORY_COUNT_READ_UNAVAILABLE` while a port is unbound. The
//! retained TypeScript route/adapter stay live until composition
//! mounts this router behind a gateway entry; `initial-physical/*`
//! and service-owned selector branches stay TypeScript.

use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess, require_count_current, require_count_flow_read, statement_sql,
};
use crate::adapters::marked_count_authority::MarkedCountAuthorityPort;
use crate::adapters::native_command_sql::{RD_COUNT_DECISIONS, RD_COUNT_LINES, RD_COUNT_SCOPED};
use crate::adapters::native_count_reads::domain::{
    COUNT_CAPABILITIES, CountPageCursor, CountPageQuery, PAGE_SIZE, decode_page_cursor,
    encode_page_cursor, invalid_request, list_kind, not_found, package_required, page_kind,
    page_scope_hash, probe_kind, scope_required, unavailable, valid_id,
};
use crate::adapters::native_count_reads::postgres::page_statement;
use crate::adapters::native_lane_17::domain::LaneReadKind;
use crate::adapters::native_lane_17::postgres::numbered_owner_sql;
use erpx_platform_runtime_server::public::http_support::serde_json::{self, Value};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The complete retained detail payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountDetail {
    pub count: Value,
    pub lines: Vec<Value>,
    pub lot_lines: Vec<Value>,
    pub history: Vec<Value>,
    pub decisions: Vec<Value>,
}

impl CountDetail {
    /// The retained `{count, lines, lotLines, history, decisions}` object.
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "count": self.count,
            "lines": self.lines,
            "lotLines": self.lot_lines,
            "history": self.history,
            "decisions": self.decisions,
        })
    }
}

/// The retained options payload rows (Commerce/Finance owned statements;
/// `lots` is the retained hardcoded empty array).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CountOptionsData {
    pub warehouses: Vec<Value>,
    pub products: Vec<Value>,
    pub stock: Vec<Value>,
    pub currency: String,
}

impl CountOptionsData {
    /// The retained `{warehouses, products, stock, lots, currency}` object.
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "warehouses": self.warehouses,
            "products": self.products,
            "stock": self.stock,
            "lots": [],
            "currency": self.currency,
        })
    }
}

/// The complete retained `readListPage` payload for `countsPage`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountPage {
    pub items: Vec<Value>,
    pub next_cursor: Option<String>,
    pub previous_cursor: Option<String>,
    pub has_more: bool,
}

impl CountPage {
    /// The retained `{items, nextCursor, previousCursor, hasMore}` object.
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "items": self.items,
            "nextCursor": self.next_cursor,
            "previousCursor": self.previous_cursor,
            "hasMore": self.has_more,
        })
    }
}

/// Retained `createListPageReader` shaping over the fetched rows
/// (validation size + 1): overflow decides the forward cursor, a
/// reverse fetch is flipped back into descending order, and the
/// previous cursor exists exactly when the TS policy says so.
fn shape_count_page(
    rows: Vec<Value>,
    cursor: Option<&CountPageCursor>,
    scope: &str,
) -> Result<CountPage, BusinessError> {
    let reverse = cursor.is_some_and(|cursor| cursor.reverse);
    let overflow = rows.len() > PAGE_SIZE;
    let mut items: Vec<Value> = rows.into_iter().take(PAGE_SIZE).collect();
    if reverse {
        items.reverse();
    }
    let encode = |row: &Value, backwards: bool| -> Result<String, BusinessError> {
        let key = row
            .get("page_key")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        let id = row
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        encode_page_cursor(key, id, backwards, scope)
    };
    let previous_cursor =
        if !items.is_empty() && (if reverse { overflow } else { cursor.is_some() }) {
            Some(encode(&items[0], true)?)
        } else {
            None
        };
    let next_cursor = if !items.is_empty() && (if reverse { cursor.is_some() } else { overflow }) {
        Some(encode(&items[items.len() - 1], false)?)
    } else {
        None
    };
    let has_more = next_cursor.is_some();
    Ok(CountPage {
        items,
        next_cursor,
        previous_cursor,
        has_more,
    })
}

/// Workflow audit-history reader bound by composition
/// (`wf_native_inventory_audit_history`, binds `[company_id, count_id]`).
pub trait CountHistoryReadPort: Send + Sync {
    fn count_history<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        count_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError>;
}

/// Fail-closed history port used when composition has not bound the
/// Workflow reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableCountHistoryReadPort;

impl CountHistoryReadPort for UnavailableCountHistoryReadPort {
    fn count_history<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _count_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// Commerce/Finance options reader bound by composition: active
/// warehouses `[company_id, branch_id, branch_id]`, active products
/// `[company_id]`, stock options `[company_id, branch_id, branch_id]`
/// and the functional currency `[company_id]` (`""` when absent).
pub trait CountOptionsReadPort: Send + Sync {
    fn count_options<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, CountOptionsData, BusinessError>;
}

/// Fail-closed options port used when composition has not bound the
/// Commerce/Finance readers.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableCountOptionsReadPort;

impl CountOptionsReadPort for UnavailableCountOptionsReadPort {
    fn count_options<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, CountOptionsData, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// Retained `readable(actor)` gate (`canReadCounts`).
fn readable(actor: &InventoryFlowActor) -> Result<(), BusinessError> {
    if actor.department_id.is_some() || !actor.has_inventory_read {
        return Err(scope_required());
    }
    Ok(())
}

fn actor_ids_valid(actor: &InventoryFlowActor) -> bool {
    valid_id(&actor.company_id) && actor.branch_id.as_deref().map(valid_id).unwrap_or(true)
}

async fn rows(
    connection: &mut PgConnection,
    inner_sql: &str,
    binds: &[Option<String>],
) -> TxResult<Vec<Value>> {
    let sql = format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb(__count_child)),'[]'::jsonb)::text \
         FROM ({inner_sql}) __count_child"
    );
    let mut query = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql.as_str()));
    for bind in binds {
        query = match bind {
            Some(text) => query.bind(text.clone()),
            None => query.bind(Option::<String>::None),
        };
    }
    let text: String = query.fetch_one(&mut *connection).await?;
    serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))
}

async fn first_row(
    connection: &mut PgConnection,
    inner_sql: &str,
    binds: &[Option<String>],
) -> TxResult<Option<Value>> {
    let sql = format!("SELECT to_jsonb(__count_row)::text FROM ({inner_sql}) __count_row");
    let mut query = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql.as_str()));
    for bind in binds {
        query = match bind {
            Some(text) => query.bind(text.clone()),
            None => query.bind(Option::<String>::None),
        };
    }
    let text: Option<String> = query.fetch_optional(&mut *connection).await?;
    text.map(|text| serde_json::from_str(&text))
        .transpose()
        .map_err(|_| PgTransactionError::Business(unavailable()))
}

/// Retained no-id `countSourceAccess` read half: disabled mode admits
/// with no access fact; otherwise the current-assignment check and the
/// `supply.counts` axes (marked branches need an id and never run here,
/// exactly like the retained TS). A capability absent from the bound
/// reader denies every axis (fail closed).
async fn count_access_no_id(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    mode: InventoryEnforcementMode,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<Option<InventoryPurchasedAccess>> {
    if mode == InventoryEnforcementMode::Disabled {
        return Ok(None);
    }
    require_count_current(connection, actor).await?;
    let accesses = facts
        .purchased_accesses(
            connection,
            &actor.company_id,
            &COUNT_CAPABILITIES,
            mode,
            now,
        )
        .await?;
    Ok(Some(accesses.get("supply.counts").copied().unwrap_or(
        InventoryPurchasedAccess {
            new_work: false,
            settle_existing: false,
            history: false,
        },
    )))
}

/// Retained `requireCountListHistory`: disabled mode admits, a
/// `history`-holding access admits, otherwise the retained-history
/// probe must include a row or the read is `PACKAGE_REQUIRED`.
async fn require_list_history(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    mode: InventoryEnforcementMode,
    authority_current: bool,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<()> {
    let enforced = mode == InventoryEnforcementMode::Enforced;
    let access = count_access_no_id(connection, actor, mode, now, facts).await?;
    if access.is_some_and(|access| !access.history) {
        let included: Option<i64> = sqlx::query_scalar(AssertSqlSafe(
            statement_sql(probe_kind(authority_current, enforced)).as_str(),
        ))
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await?;
        if included.is_none() {
            return Err(package_required().into());
        }
    }
    Ok(())
}

/// Read the scoped count list in retained order on the caller's
/// connection. `authority_current` is the composition-resolved
/// queued-authority outcome for `inventory.read` (401/403 → `false`).
pub async fn read_count_list_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    mode: InventoryEnforcementMode,
    authority_current: bool,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<Vec<Value>> {
    if !actor_ids_valid(actor) {
        return Err(invalid_request("INVENTORY_COUNT_READ_REQUEST_INVALID").into());
    }
    readable(actor)?;
    let enforced = mode == InventoryEnforcementMode::Enforced;
    require_list_history(connection, actor, mode, authority_current, now, facts).await?;
    let binds = [
        Some(actor.company_id.clone()),
        actor.branch_id.clone(),
        actor.branch_id.clone(),
    ];
    rows(
        connection,
        &statement_sql(list_kind(authority_current, enforced)),
        &binds,
    )
    .await
}

/// Read one retained `countsPage` page on the caller's connection:
/// `readable` → `requireCountListHistory` → counts-scoped cursor
/// decode (`INVALID_CURSOR` after the gates, like the TS reader) →
/// the `inventory_rd_count_history_page_*` variant in the fetch
/// direction the cursor selects, shaped by the retained policy.
pub async fn read_count_page_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    query: &CountPageQuery,
    mode: InventoryEnforcementMode,
    authority_current: bool,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<CountPage> {
    if !actor_ids_valid(actor) {
        return Err(invalid_request("INVENTORY_COUNT_READ_REQUEST_INVALID").into());
    }
    query.validate()?;
    readable(actor)?;
    let enforced = mode == InventoryEnforcementMode::Enforced;
    require_list_history(connection, actor, mode, authority_current, now, facts).await?;
    let scope = page_scope_hash(
        &actor.company_id,
        actor.branch_id.as_deref(),
        &query.q,
        &query.status,
    );
    let cursor = decode_page_cursor(query.cursor.as_deref(), &scope)?;
    let reverse = cursor.as_ref().is_some_and(|cursor| cursor.reverse);
    let descending = !reverse;
    let inner = statement_sql(page_kind(authority_current, enforced));
    let sql = page_statement(&inner, cursor.as_ref(), descending);
    let binds = [
        Some(actor.company_id.clone()),
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        Some(query.status.clone()),
        Some(query.status.clone()),
        Some(query.q.clone()),
        Some(query.q.clone()),
    ];
    let mut statement = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql.as_str()));
    for bind in &binds {
        statement = match bind {
            Some(text) => statement.bind(text.clone()),
            None => statement.bind(Option::<String>::None),
        };
    }
    if let Some(cursor) = &cursor {
        statement = statement.bind(&cursor.key).bind(&cursor.id);
    }
    let texts: Vec<String> = statement
        .bind((PAGE_SIZE + 1) as i64)
        .fetch_all(&mut *connection)
        .await?;
    let fetched = texts
        .iter()
        .map(|text| {
            serde_json::from_str(text).map_err(|_| PgTransactionError::Business(unavailable()))
        })
        .collect::<Result<Vec<Value>, _>>()?;
    shape_count_page(fetched, cursor.as_ref(), &scope).map_err(PgTransactionError::Business)
}

/// Read one count detail in retained gate/SQL order on the caller's
/// connection. The purchase gate resolves its enforcement mode from the
/// environment inside `require_count_flow_read` (the same source
/// composition reads), like the retained TS guard.
pub async fn read_count_detail_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    id: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    authority: &dyn MarkedCountAuthorityPort,
    history_port: &dyn CountHistoryReadPort,
) -> TxResult<CountDetail> {
    if !valid_id(id) || !actor_ids_valid(actor) {
        return Err(invalid_request("INVENTORY_COUNT_READ_REQUEST_INVALID").into());
    }
    require_count_flow_read(connection, actor, id, now, facts, authority).await?;
    readable(actor)?;
    let binds = [
        Some(id.to_owned()),
        Some(actor.company_id.clone()),
        actor.branch_id.clone(),
        actor.branch_id.clone(),
    ];
    let count = first_row(connection, &statement_sql(RD_COUNT_SCOPED), &binds)
        .await?
        .ok_or(PgTransactionError::Business(not_found()))?;
    let warehouse = match count.get("warehouse_id") {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    };
    let child_binds = [warehouse, Some(id.to_owned())];
    let lines = rows(connection, &statement_sql(RD_COUNT_LINES), &child_binds).await?;
    let lot_lines = rows(
        connection,
        &numbered_owner_sql(LaneReadKind::CountLotLines),
        &child_binds,
    )
    .await?;
    let history = history_port
        .count_history(connection, &actor.company_id, id)
        .await?;
    let decisions = rows(
        connection,
        &statement_sql(RD_COUNT_DECISIONS),
        &[Some(actor.company_id.clone()), Some(id.to_owned())],
    )
    .await?;
    Ok(CountDetail {
        count,
        lines,
        lot_lines,
        history,
        decisions,
    })
}

/// Read the retained options payload: `readable` only, then the
/// composition-bound Commerce/Finance reads.
pub async fn read_count_options_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    options_port: &dyn CountOptionsReadPort,
) -> TxResult<CountOptionsData> {
    if !actor_ids_valid(actor) {
        return Err(invalid_request("INVENTORY_COUNT_READ_REQUEST_INVALID").into());
    }
    readable(actor)?;
    Ok(options_port
        .count_options(connection, &actor.company_id, actor.branch_id.as_deref())
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> InventoryFlowActor {
        InventoryFlowActor {
            user_id: "inventory-a".into(),
            assignment_id: "assignment-a".into(),
            role: "inventory".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: true,
        }
    }

    #[test]
    fn readable_requires_inventory_read_without_department() {
        let mut denied = actor();
        denied.has_inventory_read = false;
        assert_eq!(
            readable(&denied).expect_err("denied").code,
            "INVENTORY_SCOPE_REQUIRED"
        );

        let mut department = actor();
        department.department_id = Some("department-1".into());
        assert_eq!(
            readable(&department).expect_err("denied").code,
            "INVENTORY_SCOPE_REQUIRED"
        );
        assert!(readable(&actor()).is_ok());
    }

    #[test]
    fn detail_and_options_values_keep_retained_shapes() {
        let detail = CountDetail {
            count: serde_json::json!({"id": "count-1"}),
            lines: vec![serde_json::json!({"id": "line-1"})],
            lot_lines: Vec::new(),
            history: Vec::new(),
            decisions: vec![serde_json::json!({"id": "decision-1"})],
        }
        .into_value();
        assert_eq!(
            detail,
            serde_json::json!({
                "count": {"id": "count-1"},
                "lines": [{"id": "line-1"}],
                "lotLines": [],
                "history": [],
                "decisions": [{"id": "decision-1"}],
            })
        );

        let options = CountOptionsData::default().into_value();
        assert_eq!(
            options,
            serde_json::json!({
                "warehouses": [], "products": [], "stock": [], "lots": [], "currency": "",
            })
        );
    }

    fn page_rows(count: usize) -> Vec<Value> {
        (0..count)
            .map(|index| {
                serde_json::json!({
                    "id": format!("count-{}", index + 1),
                    "page_key": format!("key-{:02}", index + 1),
                })
            })
            .collect()
    }

    fn cursor(reverse: bool, scope: &str) -> CountPageCursor {
        CountPageCursor {
            key: "key-00".into(),
            id: "count-0".into(),
            reverse,
            scope: scope.to_owned(),
        }
    }

    fn decoded(raw: &Option<String>, scope: &str) -> CountPageCursor {
        decode_page_cursor(raw.as_deref(), scope).unwrap().unwrap()
    }

    #[test]
    fn page_shape_first_page_overflow_yields_only_next_cursor() {
        let scope = page_scope_hash("company-1", None, "", "");
        let page = shape_count_page(page_rows(PAGE_SIZE + 1), None, &scope).unwrap();
        assert_eq!(page.items.len(), PAGE_SIZE);
        assert!(page.previous_cursor.is_none());
        assert!(page.has_more);
        let next = decoded(&page.next_cursor, &scope);
        assert_eq!(next.id, "count-30");
        assert_eq!(next.key, "key-30");
        assert!(!next.reverse);
        // Retained wire shape, nulls included.
        let value = page.into_value();
        assert_eq!(value["hasMore"], true);
        assert!(value["previousCursor"].is_null());
        assert_eq!(value["items"][0]["id"], "count-1");
    }

    #[test]
    fn page_shape_exact_last_page_has_no_cursors() {
        let scope = page_scope_hash("company-1", None, "", "");
        let page = shape_count_page(page_rows(PAGE_SIZE), None, &scope).unwrap();
        assert_eq!(page.items.len(), PAGE_SIZE);
        assert!(page.next_cursor.is_none());
        assert!(page.previous_cursor.is_none());
        assert!(!page.has_more);
    }

    #[test]
    fn page_shape_forward_cursor_keeps_previous_without_overflow() {
        let scope = page_scope_hash("company-1", None, "", "");
        let page = shape_count_page(page_rows(3), Some(&cursor(false, &scope)), &scope).unwrap();
        assert_eq!(page.items.len(), 3);
        assert!(page.next_cursor.is_none());
        assert!(!page.has_more);
        let previous = decoded(&page.previous_cursor, &scope);
        assert_eq!(previous.id, "count-1");
        assert!(previous.reverse);
    }

    #[test]
    fn page_shape_reverse_fetch_flips_back_and_keeps_both_cursors() {
        let scope = page_scope_hash("company-1", None, "", "");
        // Ascending fetch of the previous window, 31 rows incl. overflow.
        let page = shape_count_page(
            page_rows(PAGE_SIZE + 1),
            Some(&cursor(true, &scope)),
            &scope,
        )
        .unwrap();
        assert_eq!(page.items.len(), PAGE_SIZE);
        assert_eq!(page.items[0]["id"], "count-30");
        assert_eq!(page.items[PAGE_SIZE - 1]["id"], "count-1");
        assert!(page.has_more);
        let previous = decoded(&page.previous_cursor, &scope);
        assert_eq!(previous.id, "count-30");
        assert!(previous.reverse);
        let next = decoded(&page.next_cursor, &scope);
        assert_eq!(next.id, "count-1");
        assert!(!next.reverse);
    }

    #[test]
    fn page_shape_empty_and_missing_keys_fail_as_retained() {
        let scope = page_scope_hash("company-1", None, "", "");
        let empty = shape_count_page(Vec::new(), Some(&cursor(false, &scope)), &scope).unwrap();
        assert!(empty.items.is_empty());
        assert!(empty.next_cursor.is_none());
        assert!(empty.previous_cursor.is_none());
        assert!(!empty.has_more);

        let missing = vec![serde_json::json!({"id": "count-1"})];
        let error = shape_count_page(missing, Some(&cursor(false, &scope)), &scope)
            .expect_err("previous cursor needs page_key");
        assert_eq!(error.code, "INVENTORY_COUNT_READ_UNAVAILABLE");
    }
}
