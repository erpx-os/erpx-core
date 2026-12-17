//! Owner-local Sales initial-physical stock-count reads and seed
//! capture: gates first, then the retained statements, on the
//! caller's connection.
//!
//! Rust port of the retained TypeScript chains behind
//! `GET .../stock-counts/initial-physical`,
//! `GET .../stock-counts/initial-physical/{id}`,
//! `GET .../stock-counts/initial-physical/{id}/flow` and the seed
//! capture of `POST .../stock-counts/initial-physical`
//! (`adapters/initial-physical-stock-count.ts`):
//!
//! - workspace: the `stock-authority-required` empty view precedes
//!   every read; otherwise the read-only initial unit runs (queued
//!   scope + production modules for sales/inventory/finance through
//!   the composition-bound marked authority, the scoped source proof
//!   for a record id, enforced purchase `history` for
//!   `sales.orders`/`inventory.stock-core`/`finance.sales-posting`),
//!   then the retained record or selection shaping;
//! - flow: the same unit gate, then the composition-bound Workflow
//!   flow-access/resolve port;
//! - seed: the retained capture performs no unit and no write — it
//!   re-reads the selection source, asserts it, checks the context
//!   key and returns `{input, seed}` for the native create/seed
//!   command the lead chains behind this handler.
//!
//! Binding contract (same shape as `native_count_reads`): composition
//! verifies the account proof and Holding scope, projects
//! [`InitialPhysicalActor`], binds the purchase facts, marked
//! authority, selection-source and flow ports, then calls these
//! functions on its own connection. This module never opens a
//! transaction and fails closed with
//! `INVENTORY_INITIAL_PHYSICAL_READ_UNAVAILABLE` while a port is
//! unbound. Census: table locks, queued session/IAM comparisons,
//! purchase-command boundaries and the TS unit's post-run
//! revalidation stay composition-side; composition must issue
//! context keys only through this native workspace so key images
//! stay consistent (see `postgres`).

use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess, statement_sql,
};
use crate::adapters::marked_count_authority::{
    MarkedCountAuthorityPort, MarkedCountKind, package_required, permission_required,
    scope_required,
};
use crate::adapters::landed_cost_record_purchase::CAPABILITIES;
use crate::adapters::native_command_sql::{
    RD_COUNT_DECISIONS, RD_COUNT_LINES, RD_COUNT_SCOPED, RD_INITIAL_COUNT_SOURCE_PROOF,
};
use crate::adapters::native_initial_physical_reads::domain::{
    InitialPhysicalActor, InitialSelection, InitialView, MfgInitialView, MfgSeedProof,
    PosInitialView, PosSeedProof, SeedInput, SeedProof, context_changed, context_key,
    mfg_context_changed, mfg_prior_history, mfg_selection_unavailable, mfg_setup_required,
    minor_to_decimal, period_unavailable, pos_accounting_required, pos_context_changed,
    pos_prior_history, pos_schema_required, pos_selection_unavailable, pos_setup_required,
    prior_history, record_flags, record_unavailable, selection_image, selection_unavailable,
    setup_required, source_unavailable, unavailable, variance_required,
};
use crate::adapters::native_lane_17::domain::LaneReadKind;
use crate::adapters::native_lane_17::postgres::numbered_owner_sql;
use erpx_platform_runtime_server::public::http_support::serde_json::{self, Value};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Finance facts of one selection read (`initialPhysicalStockCountFinanceSource`):
/// the variance config row, the single open period row (only when
/// exactly one period covers the date) and the retained image string.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceFacts {
    pub config: Option<Value>,
    pub period: Option<Value>,
    pub image: String,
}

/// Master choices of the selection workspace (`MasterChoices` plus
/// finance-starter organization nodes).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct InitialChoices {
    pub warehouses: Vec<Value>,
    pub products: Vec<Value>,
    pub nodes: Vec<Value>,
}

/// Retained selection-source fan-out bound by composition; the
/// in-crate Postgres adapter lives in `postgres`.
pub trait InitialPhysicalSourcePort: Send + Sync {
    fn goods<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError>;
    fn masters<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        branch: Option<&'a str>,
        warehouse_id: &'a str,
        product_id: &'a str,
    ) -> PgWorkFuture<'a, Option<(Value, Value)>, BusinessError>;
    fn finance<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        date: &'a str,
    ) -> PgWorkFuture<'a, FinanceFacts, BusinessError>;
    fn prior_history<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        warehouse_id: &'a str,
        product_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
    fn choices<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, InitialChoices, BusinessError>;
    /// POS variant goods (`posInitialPhysicalStockCommerceSource`):
    /// the POS posting-setup row for the company, optionally pinned
    /// to the selected register warehouse. Default fails closed so
    /// unbound ports stay unavailable; the in-crate Postgres port
    /// implements the retained statement.
    fn pos_goods<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _warehouse_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
    /// POS schema probe (`schemaReady(database, 'pos')`): whether
    /// `inventory_pos_initial_physical_sources` exists. Default
    /// `false`, matching a probe miss in the retained chain.
    fn pos_schema_ready<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async { Ok(false) })
    }
    /// Manufacturing variant goods
    /// (`manufacturingInitialPhysicalStockCommerceSource`): the
    /// manufacturing posting-setup row for the company. Default
    /// fails closed so unbound ports stay unavailable.
    fn mfg_goods<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
    /// Manufacturing schema probe (`schemaReady(database,
    /// 'manufacturing')`): whether
    /// `inventory_mfg_initial_physical_sources` exists. Default
    /// `false`, matching a probe miss in the retained chain.
    fn mfg_schema_ready<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async { Ok(false) })
    }
    /// Manufacturing prior history: lane28 reservations/moves
    /// EXISTS or the shared stock-history probe (TS `history()`).
    /// Default `false`, matching a probe miss.
    fn mfg_prior_history<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _warehouse_id: &'a str,
        _product_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async { Ok(false) })
    }
}

/// Fail-closed source port used when composition has not bound the
/// Commerce/Finance/Organization readers.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableInitialPhysicalSourcePort;

impl InitialPhysicalSourcePort for UnavailableInitialPhysicalSourcePort {
    fn goods<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company: &'a str,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
    fn masters<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _co: &'a str,
        _b: Option<&'a str>,
        _w: &'a str,
        _p: &'a str,
    ) -> PgWorkFuture<'a, Option<(Value, Value)>, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
    fn finance<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _co: &'a str,
        _d: &'a str,
    ) -> PgWorkFuture<'a, FinanceFacts, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
    fn prior_history<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _w: &'a str,
        _p: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
    fn choices<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _co: &'a str,
        _b: Option<&'a str>,
    ) -> PgWorkFuture<'a, InitialChoices, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// Workflow flow access + resolve bound by composition
/// (`requireFlowAccess` then `resolveFlow` for `stock_count`); the
/// returned value carries the retained `canAct` flag.
pub trait InitialFlowReadPort: Send + Sync {
    fn flow<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InitialPhysicalActor,
        count_id: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError>;
}

/// Fail-closed flow port used when composition has not bound the
/// Workflow reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableInitialFlowReadPort;

impl InitialFlowReadPort for UnavailableInitialFlowReadPort {
    fn flow<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _a: &'a InitialPhysicalActor,
        _id: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// One selection-source snapshot (`selectionSource`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectionFacts {
    pub goods: Option<Value>,
    pub masters: Option<(Value, Value)>,
    pub finance: FinanceFacts,
    pub prior: bool,
}

impl SelectionFacts {
    pub fn image(&self) -> String {
        let masters = match &self.masters {
            Some((warehouse, product)) => {
                serde_json::json!({"warehouse": warehouse.clone(), "product": product.clone()})
            }
            None => Value::Null,
        };
        let goods = self.goods.clone().unwrap_or(Value::Null);
        selection_image(&goods, &masters, &self.finance.image)
    }
}

/// Retained `assertSelection` in TS order.
pub fn assert_selection(facts: &SelectionFacts) -> Result<(), BusinessError> {
    if facts.goods.is_none() {
        return Err(setup_required());
    }
    if facts.masters.is_none() {
        return Err(selection_unavailable());
    }
    if facts.prior {
        return Err(prior_history());
    }
    if facts.finance.config.is_none() {
        return Err(variance_required());
    }
    if facts.finance.period.is_none() {
        return Err(period_unavailable());
    }
    Ok(())
}

/// Retained POS `assertSelection` in TS order: POS setup, independent
/// accounting approval, then the shared selection checks.
/// Variance/period keep the shared retained failures.
pub fn assert_selection_pos(facts: &SelectionFacts) -> Result<(), BusinessError> {
    if facts.goods.is_none() {
        return Err(pos_setup_required());
    }
    if !pos_accounting_approved(facts.goods.as_ref()) {
        return Err(pos_accounting_required());
    }
    if facts.masters.is_none() {
        return Err(pos_selection_unavailable());
    }
    if facts.prior {
        return Err(pos_prior_history());
    }
    if facts.finance.config.is_none() {
        return Err(variance_required());
    }
    if facts.finance.period.is_none() {
        return Err(period_unavailable());
    }
    Ok(())
}

/// Retained Manufacturing `assertSelection` in TS order: setup,
/// masters, prior, variance, period. No schema check here (TS
/// checks schema only as workspace readiness).
pub fn assert_selection_mfg(facts: &SelectionFacts) -> Result<(), BusinessError> {
    if facts.goods.is_none() {
        return Err(mfg_setup_required());
    }
    if facts.masters.is_none() {
        return Err(mfg_selection_unavailable());
    }
    if facts.prior {
        return Err(mfg_prior_history());
    }
    if facts.finance.config.is_none() {
        return Err(variance_required());
    }
    if facts.finance.period.is_none() {
        return Err(period_unavailable());
    }
    Ok(())
}

fn text(row: &Value, key: &str) -> Result<String, BusinessError> {
    match row.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(Value::Number(number)) => Ok(number.to_string()),
        Some(Value::Bool(flag)) => Ok(flag.to_string()),
        _ => Err(unavailable()),
    }
}

fn opt_text(row: &Value, key: &str) -> Result<Option<String>, BusinessError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(Value::Number(number)) => Ok(Some(number.to_string())),
        _ => Err(unavailable()),
    }
}

fn int(row: &Value, key: &str) -> Result<i64, BusinessError> {
    match row.get(key) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64))
            .ok_or_else(unavailable),
        Some(Value::String(text)) => text.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

/// Pure retained `record()` shaping over already-fetched rows.
pub fn shape_record(
    actor: &InitialPhysicalActor,
    count: &Value,
    lines: &[Value],
    lots: &[Value],
    decisions: &[Value],
    flow: &Value,
    access: &InventoryPurchasedAccess,
) -> Result<Value, BusinessError> {
    shape_record_kind(
        "initial-physical-stock-count",
        actor,
        count,
        lines,
        lots,
        decisions,
        flow,
        access,
    )
}

/// POS variant of `record()`: identical rows and flag conjunctions,
/// `sourceKind` stamped `pos-initial-physical-stock-count`.
pub fn shape_record_pos(
    actor: &InitialPhysicalActor,
    count: &Value,
    lines: &[Value],
    lots: &[Value],
    decisions: &[Value],
    flow: &Value,
    access: &InventoryPurchasedAccess,
) -> Result<Value, BusinessError> {
    shape_record_kind(
        "pos-initial-physical-stock-count",
        actor,
        count,
        lines,
        lots,
        decisions,
        flow,
        access,
    )
}

/// Manufacturing variant of `record()`: identical rows and flag
/// conjunctions, `sourceKind` stamped
/// `manufacturing-initial-physical-stock-count`.
pub fn shape_record_mfg(
    actor: &InitialPhysicalActor,
    count: &Value,
    lines: &[Value],
    lots: &[Value],
    decisions: &[Value],
    flow: &Value,
    access: &InventoryPurchasedAccess,
) -> Result<Value, BusinessError> {
    shape_record_kind(
        "manufacturing-initial-physical-stock-count",
        actor,
        count,
        lines,
        lots,
        decisions,
        flow,
        access,
    )
}

fn shape_record_kind(
    source_kind: &'static str,
    actor: &InitialPhysicalActor,
    count: &Value,
    lines: &[Value],
    lots: &[Value],
    decisions: &[Value],
    flow: &Value,
    access: &InventoryPurchasedAccess,
) -> Result<Value, BusinessError> {
    if lines.len() != 1 {
        return Err(record_unavailable());
    }
    let line = &lines[0];
    let status = text(count, "status")?;
    let created_by = text(count, "created_by")?;
    let prepared_by = text(count, "prepared_by").unwrap_or_default();
    let same = actor.same_person(&created_by) || actor.same_person(&prepared_by);
    let edit = actor.can_prepare() && matches!(status.as_str(), "draft" | "rejected") && same;
    let flow_can_act = flow.get("canAct").and_then(Value::as_bool).unwrap_or(false);
    let review = actor.can_approve()
        && matches!(status.as_str(), "submitted" | "approved")
        && !same
        && flow_can_act;
    let (can_submit, can_approve, can_post, can_reject, can_cancel) = record_flags(
        &status,
        edit,
        review,
        access.new_work,
        access.settle_existing,
        flow_can_act,
    );
    let lot_values = lots
        .iter()
        .map(|lot| {
            Ok(serde_json::json!({
                "lotCode": opt_text(lot, "lot_code")?,
                "serialNumber": opt_text(lot, "serial_number")?,
                "manufacturedDate": opt_text(lot, "manufactured_date")?,
                "expiryDate": opt_text(lot, "expiry_date")?,
                "countedQuantity": minor_to_decimal(int(lot, "counted_quantity_milli")?, 3),
                "unitCost": match lot.get("unit_cost_minor") {
                    None | Some(Value::Null) => Value::Null,
                    _ => Value::String(minor_to_decimal(int(lot, "unit_cost_minor")?, 2)),
                },
            }))
        })
        .collect::<Result<Vec<Value>, BusinessError>>()?;
    let decision_values = decisions
        .iter()
        .map(|decision| {
            Ok(serde_json::json!({
                "action": text(decision, "action")?,
                "reason": opt_text(decision, "reason")?,
                "actorName": text(decision, "actor_name")?,
                "createdAt": int(decision, "created_at")?,
            }))
        })
        .collect::<Result<Vec<Value>, BusinessError>>()?;
    Ok(serde_json::json!({
        "sourceKind": source_kind,
        "id": text(count, "id")?,
        "number": text(count, "number")?,
        "status": status,
        "version": int(count, "version")?,
        "countDate": text(count, "count_date")?,
        "reason": text(count, "reason")?,
        "warehouseId": text(count, "warehouse_id")?,
        "warehouseName": text(count, "warehouse_name")?,
        "productId": text(line, "product_id")?,
        "sku": text(line, "sku")?,
        "productName": text(line, "description")?,
        "unit": text(line, "unit")?,
        "trackingMode": text(line, "tracking_mode")?,
        "countedQuantity": minor_to_decimal(int(line, "counted_quantity_milli")?, 3),
        "countedValue": minor_to_decimal(int(line, "counted_value_minor")?, 2),
        "unitCost": match line.get("unit_cost_minor") {
            None | Some(Value::Null) => Value::Null,
            _ => Value::String(minor_to_decimal(int(line, "unit_cost_minor")?, 2)),
        },
        "lots": lot_values,
        "journalId": opt_text(count, "journal_id")?,
        "canSubmit": can_submit,
        "canApprove": can_approve,
        "canPost": can_post,
        "canReject": can_reject,
        "canCancel": can_cancel,
        "decisions": decision_values,
    }))
}

/// Pure retained selection-workspace shaping (no-count-id branch).
/// `fallback` is the finance read at `countDate ?? today` the TS
/// workspace performs before the completeness checks; `source` is
/// the full selection snapshot, fetched only for a complete tuple
/// over configured goods.
pub fn shape_workspace(
    actor: &InitialPhysicalActor,
    selection: &InitialSelection,
    goods: Option<&Value>,
    fallback: &FinanceFacts,
    choices: Option<&InitialChoices>,
    source: Option<&SelectionFacts>,
    new_work: bool,
) -> InitialView {
    let prepare = actor.can_prepare() && new_work;
    let mut view = InitialView {
        company_id: actor.company_id.clone(),
        available: true,
        document_currency: goods.and_then(|row| opt_text(row, "currency").ok().flatten()),
        currency: goods
            .map(|_| {
                fallback
                    .config
                    .as_ref()
                    .and_then(|config| opt_text(config, "currency").ok().flatten())
                    .filter(|text| !text.is_empty())
            })
            .unwrap_or(None),
        goods_configured: goods.is_some(),
        can_create_warehouse: prepare && goods.is_some(),
        can_create_product: prepare && goods.is_some(),
        selection: selection.clone(),
        ..InitialView::default()
    };
    if prepare
        && let Some(choices) = choices {
            view.warehouses = choices
                .warehouses
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": opt_text(row, "id").ok().flatten(),
                        "name": opt_text(row, "name").ok().flatten(),
                        "branchId": opt_text(row, "branch_id").ok().flatten(),
                    })
                })
                .collect();
            view.products = choices
                .products
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": opt_text(row, "id").ok().flatten(),
                        "sku": opt_text(row, "sku").ok().flatten(),
                        "name": opt_text(row, "name").ok().flatten(),
                        "unit": opt_text(row, "unit").ok().flatten(),
                        "trackingMode": opt_text(row, "tracking_mode").ok().flatten(),
                    })
                })
                .collect();
            view.branches = choices
                .nodes
                .iter()
                .filter(|node| {
                    opt_text(node, "kind").ok().flatten().as_deref() == Some("branch")
                        && actor.branch_id.as_deref().is_none_or(|branch| {
                            opt_text(node, "id").ok().flatten().as_deref() == Some(branch)
                        })
                })
                .map(|node| {
                    serde_json::json!({
                        "id": opt_text(node, "id").ok().flatten(),
                        "name": opt_text(node, "display_name").ok().flatten(),
                    })
                })
                .collect();
        }
    if goods.is_none() {
        view.unavailable_reason = Some("goods-posting-required");
        return view;
    }
    if selection.warehouse_id.is_none()
        || selection.product_id.is_none()
        || selection.count_date.is_none()
    {
        view.unavailable_reason = Some("selection-required");
        return view;
    }
    let source = match source {
        Some(source) => source,
        None => {
            view.unavailable_reason = Some("selection-required");
            return view;
        }
    };
    if let Some(config) = &source.finance.config
        && let Ok(Some(currency)) = opt_text(config, "currency") {
            view.currency = Some(currency);
        }
    view.variance_account_available = source.finance.config.is_some();
    view.posting_period_available = source.finance.period.is_some();
    view.unavailable_reason = if source.masters.is_none() {
        Some("selection-unavailable")
    } else if source.prior {
        Some("prior-stock-history")
    } else if source.finance.config.is_none() {
        Some("variance-account-required")
    } else if source.finance.period.is_none() {
        Some("period-required")
    } else {
        None
    };
    view.can_prepare = prepare && view.unavailable_reason.is_none();
    if view.can_prepare {
        view.context_key = Some(context_key(
            actor,
            selection.warehouse_id.as_deref().unwrap_or_default(),
            selection.product_id.as_deref().unwrap_or_default(),
            selection.count_date.as_deref().unwrap_or_default(),
            &source.image(),
        ));
    }
    view
}

/// Retained master-choice mapping shared by both workspace variants:
/// warehouses/products verbatim, branches filtered to branch nodes
/// inside the actor branch. Returns `(warehouses, branches, products)`.
fn fill_choices(
    actor: &InitialPhysicalActor,
    choices: &InitialChoices,
) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let warehouses = choices
        .warehouses
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": opt_text(row, "id").ok().flatten(),
                "name": opt_text(row, "name").ok().flatten(),
                "branchId": opt_text(row, "branch_id").ok().flatten(),
            })
        })
        .collect();
    let products = choices
        .products
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": opt_text(row, "id").ok().flatten(),
                "sku": opt_text(row, "sku").ok().flatten(),
                "name": opt_text(row, "name").ok().flatten(),
                "unit": opt_text(row, "unit").ok().flatten(),
                "trackingMode": opt_text(row, "tracking_mode").ok().flatten(),
            })
        })
        .collect();
    let branches = choices
        .nodes
        .iter()
        .filter(|node| {
            opt_text(node, "kind").ok().flatten().as_deref() == Some("branch")
                && actor.branch_id.as_deref().is_none_or(|branch| {
                    opt_text(node, "id").ok().flatten().as_deref() == Some(branch)
                })
        })
        .map(|node| {
            serde_json::json!({
                "id": opt_text(node, "id").ok().flatten(),
                "name": opt_text(node, "display_name").ok().flatten(),
            })
        })
        .collect();
    (warehouses, branches, products)
}

/// Whether a POS goods row carries independent accounting approval
/// (`accounting_approved` boolean in the retained source row).
fn pos_accounting_approved(goods: Option<&Value>) -> bool {
    goods.is_some_and(|row| row.get("accounting_approved") == Some(&Value::Bool(true)))
}

pub struct WorkspaceShape<'a> {
    pub goods: Option<&'a Value>,
    pub fallback: &'a FinanceFacts,
    pub choices: Option<&'a InitialChoices>,
    pub source: Option<&'a SelectionFacts>,
    pub new_work: bool,
    pub schema_available: bool,
}

/// Pure retained POS selection-workspace shaping (no-count-id
/// branch), mirroring `posInitialPhysicalStockCountWorkspace`:
/// `postingConfigured`/`accountingApproved` from the POS goods row,
/// `schemaAvailable` from the caller probe, masters never offered
/// (`canCreate*` stay `false`), and the POS reason precedence
/// (`pos-posting-required`, `pos-accounting-required`,
/// `schema-required`, then the shared selection reasons).
pub fn shape_workspace_pos(
    actor: &InitialPhysicalActor,
    selection: &InitialSelection,
    shape: WorkspaceShape<'_>,
) -> PosInitialView {
    let WorkspaceShape {
        goods,
        fallback,
        choices,
        source,
        new_work,
        schema_available,
    } = shape;
    let prepare = actor.can_prepare() && new_work;
    let accounting_approved = pos_accounting_approved(goods);
    let mut view = PosInitialView {
        company_id: actor.company_id.clone(),
        available: true,
        document_currency: goods.and_then(|row| opt_text(row, "currency").ok().flatten()),
        currency: goods
            .map(|_| {
                fallback
                    .config
                    .as_ref()
                    .and_then(|config| opt_text(config, "currency").ok().flatten())
                    .filter(|text| !text.is_empty())
            })
            .unwrap_or(None),
        schema_available,
        posting_configured: goods.is_some(),
        accounting_approved,
        selection: selection.clone(),
        ..PosInitialView::default()
    };
    if prepare
        && let Some(choices) = choices {
            let (warehouses, branches, products) = fill_choices(actor, choices);
            view.warehouses = warehouses;
            view.branches = branches;
            view.products = products;
        }
    if goods.is_none() {
        view.unavailable_reason = Some("pos-posting-required");
        return view;
    }
    if !accounting_approved {
        view.unavailable_reason = Some("pos-accounting-required");
        return view;
    }
    if !schema_available {
        view.unavailable_reason = Some("schema-required");
        return view;
    }
    if selection.warehouse_id.is_none()
        || selection.product_id.is_none()
        || selection.count_date.is_none()
    {
        view.unavailable_reason = Some("selection-required");
        return view;
    }
    let source = match source {
        Some(source) => source,
        None => {
            view.unavailable_reason = Some("selection-required");
            return view;
        }
    };
    if let Some(config) = &source.finance.config
        && let Ok(Some(currency)) = opt_text(config, "currency") {
            view.currency = Some(currency);
        }
    view.variance_account_available = source.finance.config.is_some();
    view.posting_period_available = source.finance.period.is_some();
    view.unavailable_reason = if source.masters.is_none() {
        Some("selection-unavailable")
    } else if source.prior {
        Some("prior-stock-history")
    } else if source.finance.config.is_none() {
        Some("variance-account-required")
    } else if source.finance.period.is_none() {
        Some("period-required")
    } else {
        None
    };
    view.can_prepare = prepare && view.unavailable_reason.is_none();
    if view.can_prepare {
        view.context_key = Some(context_key(
            actor,
            selection.warehouse_id.as_deref().unwrap_or_default(),
            selection.product_id.as_deref().unwrap_or_default(),
            selection.count_date.as_deref().unwrap_or_default(),
            &source.image(),
        ));
    }
    view
}

/// Pure retained Manufacturing selection-workspace shaping
/// (no-count-id branch), mirroring
/// `manufacturingInitialPhysicalStockCountWorkspace`: no accounting
/// gate, `postingConfigured` from the manufacturing goods row,
/// `schemaAvailable` from the caller probe, masters offered when
/// `prepare && goods`, and the TS reason precedence
/// (`manufacturing-posting-required`, `schema-required`,
/// `selection-required`, then the shared selection reasons).
pub fn shape_workspace_mfg(
    actor: &InitialPhysicalActor,
    selection: &InitialSelection,
    shape: WorkspaceShape<'_>,
) -> MfgInitialView {
    let WorkspaceShape {
        goods,
        fallback,
        choices,
        source,
        new_work,
        schema_available,
    } = shape;
    let prepare = actor.can_prepare() && new_work;
    let mut view = MfgInitialView {
        company_id: actor.company_id.clone(),
        available: true,
        document_currency: goods.and_then(|row| opt_text(row, "currency").ok().flatten()),
        currency: goods
            .map(|_| {
                fallback
                    .config
                    .as_ref()
                    .and_then(|config| opt_text(config, "currency").ok().flatten())
                    .filter(|text| !text.is_empty())
            })
            .unwrap_or(None),
        schema_available,
        posting_configured: goods.is_some(),
        can_create_warehouse: prepare && goods.is_some(),
        can_create_product: prepare && goods.is_some(),
        selection: selection.clone(),
        ..MfgInitialView::default()
    };
    if prepare
        && let Some(choices) = choices {
            let (warehouses, branches, products) = fill_choices(actor, choices);
            view.warehouses = warehouses;
            view.branches = branches;
            view.products = products;
        }
    if goods.is_none() {
        view.unavailable_reason = Some("manufacturing-posting-required");
        return view;
    }
    if !schema_available {
        view.unavailable_reason = Some("schema-required");
        return view;
    }
    if selection.warehouse_id.is_none()
        || selection.product_id.is_none()
        || selection.count_date.is_none()
    {
        view.unavailable_reason = Some("selection-required");
        return view;
    }
    let source = match source {
        Some(source) => source,
        None => {
            view.unavailable_reason = Some("selection-required");
            return view;
        }
    };
    if let Some(config) = &source.finance.config
        && let Ok(Some(currency)) = opt_text(config, "currency") {
            view.currency = Some(currency);
        }
    view.variance_account_available = source.finance.config.is_some();
    view.posting_period_available = source.finance.period.is_some();
    view.unavailable_reason = if source.masters.is_none() {
        Some("selection-unavailable")
    } else if source.prior {
        Some("prior-stock-history")
    } else if source.finance.config.is_none() {
        Some("variance-account-required")
    } else if source.finance.period.is_none() {
        Some("period-required")
    } else {
        None
    };
    view.can_prepare = prepare && view.unavailable_reason.is_none();
    if view.can_prepare {
        view.context_key = Some(context_key(
            actor,
            selection.warehouse_id.as_deref().unwrap_or_default(),
            selection.product_id.as_deref().unwrap_or_default(),
            selection.count_date.as_deref().unwrap_or_default(),
            &source.image(),
        ));
    }
    view
}

/// Pure retained seed capture: assert the selection, bind the
/// context key to the actor, then build the exact proof the native
/// create/seed command persists. Performs no write.
pub fn build_seed(
    actor: &InitialPhysicalActor,
    input: &SeedInput,
    key: &str,
    facts: &SelectionFacts,
) -> Result<Value, BusinessError> {
    assert_selection(facts)?;
    if input.context_key
        != context_key(
            actor,
            &input.warehouse_id,
            &input.product_id,
            &input.count_date,
            &facts.image(),
        )
    {
        return Err(context_changed());
    }
    let goods = facts.goods.as_ref().expect("asserted");
    let (warehouse, _product) = facts.masters.as_ref().expect("asserted");
    let config = facts.finance.config.as_ref().expect("asserted");
    let proof = SeedProof {
        count_id: format!("count-{key}"),
        company_id: actor.company_id.clone(),
        warehouse_id: input.warehouse_id.clone(),
        branch_id: text(warehouse, "branch_id")?,
        product_id: input.product_id.clone(),
        count_command_id: key.to_owned(),
        goods_setup_command_id: text(goods, "goods_setup_command_id")?,
        goods_setup_request_hash: text(goods, "goods_setup_request_hash")?,
        chart_id: text(config, "chart_id")?,
        inventory_account_id: text(config, "inventory_account_id")?,
        variance_account_id: text(config, "variance_account_id")?,
        currency: text(config, "currency")?,
    };
    Ok(serde_json::json!({
        "input": input.input.clone(),
        "seed": {"kind": "initial", "proof": proof.into_value()},
    }))
}

/// Pure retained POS seed capture (`posInitialPhysicalStockSeed`):
/// POS assert, actor-bound context key, exact POS proof. No write.
pub fn build_seed_pos(
    actor: &InitialPhysicalActor,
    input: &SeedInput,
    key: &str,
    facts: &SelectionFacts,
) -> Result<Value, BusinessError> {
    assert_selection_pos(facts)?;
    if input.context_key
        != context_key(
            actor,
            &input.warehouse_id,
            &input.product_id,
            &input.count_date,
            &facts.image(),
        )
    {
        return Err(pos_context_changed());
    }
    let goods = facts.goods.as_ref().expect("asserted");
    let (warehouse, _product) = facts.masters.as_ref().expect("asserted");
    let config = facts.finance.config.as_ref().expect("asserted");
    let proof = PosSeedProof {
        count_id: format!("count-{key}"),
        company_id: actor.company_id.clone(),
        warehouse_id: input.warehouse_id.clone(),
        branch_id: text(warehouse, "branch_id")?,
        product_id: input.product_id.clone(),
        count_command_id: key.to_owned(),
        pos_setup_command_id: text(goods, "pos_setup_command_id")?,
        pos_setup_request_hash: text(goods, "pos_setup_request_hash")?,
        pos_bootstrap_receipt_id: text(goods, "bootstrap_receipt_id")?,
        pos_bootstrap_request_hash: text(goods, "bootstrap_request_hash")?,
        pos_bootstrap_audit_id: text(goods, "bootstrap_audit_id")?,
        pos_approval_receipt_id: text(goods, "approval_receipt_id")?,
        pos_approval_request_hash: text(goods, "approval_request_hash")?,
        pos_approval_audit_id: text(goods, "approval_audit_id")?,
        pos_accounting_image_hash: text(goods, "accounting_image_hash")?,
        chart_id: text(config, "chart_id")?,
        inventory_account_id: text(config, "inventory_account_id")?,
        variance_account_id: text(config, "variance_account_id")?,
        currency: text(config, "currency")?,
    };
    Ok(serde_json::json!({
        "input": input.input.clone(),
        "seed": {"kind": "pos", "proof": proof.into_value()},
    }))
}

/// Pure retained Manufacturing seed capture
/// (`manufacturingInitialPhysicalStockSeed`): Manufacturing
/// assert, actor-bound context key, exact Manufacturing proof.
/// No write.
pub fn build_seed_mfg(
    actor: &InitialPhysicalActor,
    input: &SeedInput,
    key: &str,
    facts: &SelectionFacts,
) -> Result<Value, BusinessError> {
    assert_selection_mfg(facts)?;
    if input.context_key
        != context_key(
            actor,
            &input.warehouse_id,
            &input.product_id,
            &input.count_date,
            &facts.image(),
        )
    {
        return Err(mfg_context_changed());
    }
    let goods = facts.goods.as_ref().expect("asserted");
    let (warehouse, _product) = facts.masters.as_ref().expect("asserted");
    let config = facts.finance.config.as_ref().expect("asserted");
    let proof = MfgSeedProof {
        count_id: format!("count-{key}"),
        company_id: actor.company_id.clone(),
        warehouse_id: input.warehouse_id.clone(),
        branch_id: text(warehouse, "branch_id")?,
        product_id: input.product_id.clone(),
        count_command_id: key.to_owned(),
        manufacturing_setup_command_id: text(goods, "manufacturing_setup_command_id")?,
        manufacturing_setup_request_hash: text(goods, "manufacturing_setup_request_hash")?,
        chart_id: text(config, "chart_id")?,
        inventory_account_id: text(config, "inventory_account_id")?,
        variance_account_id: text(config, "variance_account_id")?,
        currency: text(config, "currency")?,
    };
    Ok(serde_json::json!({
        "input": input.input.clone(),
        "seed": {"kind": "manufacturing", "proof": proof.into_value()},
    }))
}

fn flow_actor(actor: &InitialPhysicalActor) -> InventoryFlowActor {
    InventoryFlowActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_inventory_read: actor.has_inventory_read,
    }
}

/// Retained read-only unit gate (`withInitialPhysicalStockCountUnit`
/// read half): scope/permission, queued authority + production
/// modules, the scoped source proof for a record id, and enforced
/// purchase `history` over every initial capability. Returns the
/// purchase axes and the proof text when an id was proven.
async fn require_unit(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    id: Option<&str>,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    authority: &dyn MarkedCountAuthorityPort,
    kind: MarkedCountKind,
) -> TxResult<(InventoryPurchasedAccess, Option<String>)> {
    if actor.department_id.is_some() {
        return Err(scope_required().into());
    }
    if !actor.has_inventory_read {
        return Err(permission_required().into());
    }
    authority
        .require_marked_authority(
            connection,
            &flow_actor(actor),
            kind,
            now,
        )
        .await?;
    let proof = match id {
        Some(id) => {
            let proof: Option<String> = sqlx::query_scalar(AssertSqlSafe(
                statement_sql(RD_INITIAL_COUNT_SOURCE_PROOF).as_str(),
            ))
            .bind(id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await?;
            Some(proof.ok_or_else(|| PgTransactionError::Business(source_unavailable()))?)
        }
        None => None,
    };
    let accesses = facts
        .purchased_accesses(
            connection,
            &actor.company_id,
            &CAPABILITIES,
            InventoryEnforcementMode::Enforced,
            now,
        )
        .await?;
    let denied = InventoryPurchasedAccess {
        new_work: false,
        settle_existing: false,
        history: false,
    };
    let pick = |capability: &str| accesses.get(capability).copied().unwrap_or(denied);
    if CAPABILITIES
        .iter()
        .any(|capability| !pick(capability).history)
    {
        return Err(package_required().into());
    }
    Ok((
        InventoryPurchasedAccess {
            new_work: CAPABILITIES.iter().all(|c| pick(c).new_work),
            settle_existing: CAPABILITIES.iter().all(|c| pick(c).settle_existing),
            history: true,
        },
        proof,
    ))
}

async fn rows(
    connection: &mut PgConnection,
    inner_sql: &str,
    binds: &[Option<String>],
) -> TxResult<Vec<Value>> {
    let sql = format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb(__initial_child)),'[]'::jsonb)::text \
         FROM ({inner_sql}) __initial_child"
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
    let sql = format!("SELECT to_jsonb(__initial_row)::text FROM ({inner_sql}) __initial_row");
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

async fn selection_facts(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    warehouse_id: &str,
    product_id: &str,
    date: &str,
    sources: &dyn InitialPhysicalSourcePort,
) -> TxResult<SelectionFacts> {
    let goods = sources.goods(connection, &actor.company_id).await?;
    selection_facts_with_goods(
        connection,
        actor,
        warehouse_id,
        product_id,
        date,
        sources,
        goods,
    )
    .await
}

async fn selection_facts_with_goods(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    warehouse_id: &str,
    product_id: &str,
    date: &str,
    sources: &dyn InitialPhysicalSourcePort,
    goods: Option<Value>,
) -> TxResult<SelectionFacts> {
    let masters = sources
        .masters(
            connection,
            &actor.company_id,
            actor.branch_id.as_deref(),
            warehouse_id,
            product_id,
        )
        .await?;
    let finance = sources.finance(connection, &actor.company_id, date).await?;
    let prior = sources
        .prior_history(connection, warehouse_id, product_id)
        .await?;
    Ok(SelectionFacts {
        goods,
        masters,
        finance,
        prior,
    })
}

/// Manufacturing `selection_facts_with_goods`: identical fan-out,
/// with the Manufacturing prior-history probe (lane28 OR shared)
/// in place of the shared probe.
async fn selection_facts_mfg_with_goods(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    warehouse_id: &str,
    product_id: &str,
    date: &str,
    sources: &dyn InitialPhysicalSourcePort,
    goods: Option<Value>,
) -> TxResult<SelectionFacts> {
    let masters = sources
        .masters(
            connection,
            &actor.company_id,
            actor.branch_id.as_deref(),
            warehouse_id,
            product_id,
        )
        .await?;
    let finance = sources.finance(connection, &actor.company_id, date).await?;
    let prior = sources
        .mfg_prior_history(connection, &actor.company_id, warehouse_id, product_id)
        .await?;
    Ok(SelectionFacts {
        goods,
        masters,
        finance,
        prior,
    })
}

#[derive(Clone, Copy)]
pub struct WorkspacePorts<'a> {
    pub facts: &'a (dyn InventoryPurchaseAccessPort + 'a),
    pub authority: &'a (dyn MarkedCountAuthorityPort + 'a),
    pub sources: &'a (dyn InitialPhysicalSourcePort + 'a),
    pub flow_port: &'a (dyn InitialFlowReadPort + 'a),
}

/// Read the retained workspace view on the caller's connection.
/// `today` is the composition clock date (`YYYY-MM-DD`) the TS
/// workspace substitutes for a missing selection date.
pub async fn read_initial_physical_workspace_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    selection: &InitialSelection,
    today: &str,
    now: TimestampMillis,
    ports: WorkspacePorts<'_>,
) -> TxResult<Value> {
    let WorkspacePorts {
        facts,
        authority,
        sources,
        flow_port,
    } = ports;
    if actor.department_id.is_some() || !actor.has_inventory_read {
        return Ok(InitialView::empty(&actor.company_id, "stock-authority-required").into_value());
    }
    let (access, proof) = require_unit(
        connection,
        actor,
        selection.count_id.as_deref(),
        now,
        facts,
        authority,
        MarkedCountKind::Initial,
    )
    .await?;
    if let Some(count_id) = &selection.count_id {
        let binds = [
            Some(count_id.clone()),
            Some(actor.company_id.clone()),
            actor.branch_id.clone(),
            actor.branch_id.clone(),
        ];
        let count = first_row(connection, &statement_sql(RD_COUNT_SCOPED), &binds)
            .await?
            .ok_or_else(|| PgTransactionError::Business(record_unavailable()))?;
        let warehouse = count.get("warehouse_id").cloned().map(|value| match value {
            Value::String(text) => text,
            other => other.to_string(),
        });
        let child_binds = [warehouse, Some(count_id.clone())];
        let lines = rows(connection, &statement_sql(RD_COUNT_LINES), &child_binds).await?;
        let lots = rows(
            connection,
            &numbered_owner_sql(LaneReadKind::CountLotLines),
            &child_binds,
        )
        .await?;
        let decisions = rows(
            connection,
            &statement_sql(RD_COUNT_DECISIONS),
            &[Some(actor.company_id.clone()), Some(count_id.clone())],
        )
        .await?;
        let flow = flow_port.flow(connection, actor, count_id).await?;
        let record = shape_record(actor, &count, &lines, &lots, &decisions, &flow, &access)
            .map_err(PgTransactionError::Business)?;
        let currency = proof
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .and_then(|value| opt_text(&value, "currency").ok().flatten());
        let mut view = InitialView {
            company_id: actor.company_id.clone(),
            available: true,
            currency,
            record: Some(record),
            ..InitialView::default()
        };
        view.selection = InitialSelection::default();
        return Ok(view.into_value());
    }
    let goods = sources.goods(connection, &actor.company_id).await?;
    let fallback_date = selection.count_date.as_deref().unwrap_or(today);
    let fallback = sources
        .finance(connection, &actor.company_id, fallback_date)
        .await?;
    let prepare = actor.can_prepare() && access.new_work;
    let choices = if prepare {
        Some(
            sources
                .choices(connection, &actor.company_id, actor.branch_id.as_deref())
                .await?,
        )
    } else {
        None
    };
    let complete = selection.warehouse_id.is_some()
        && selection.product_id.is_some()
        && selection.count_date.is_some();
    let source = if goods.is_some() && complete {
        Some(
            selection_facts(
                connection,
                actor,
                selection.warehouse_id.as_deref().unwrap_or_default(),
                selection.product_id.as_deref().unwrap_or_default(),
                selection.count_date.as_deref().unwrap_or_default(),
                sources,
            )
            .await?,
        )
    } else {
        None
    };
    Ok(shape_workspace(
        actor,
        selection,
        goods.as_ref(),
        &fallback,
        choices.as_ref(),
        source.as_ref(),
        access.new_work,
    )
    .into_value())
}

/// Read the retained record Flow on the caller's connection.
pub async fn read_initial_physical_flow_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    authority: &dyn MarkedCountAuthorityPort,
    flow_port: &dyn InitialFlowReadPort,
) -> TxResult<Value> {
    require_unit(
        connection,
        actor,
        Some(count_id),
        now,
        facts,
        authority,
        MarkedCountKind::Initial,
    )
    .await?;
    flow_port.flow(connection, actor, count_id).await
}

/// Read the retained POS workspace view on the caller's connection
/// (`posInitialPhysicalStockCountWorkspace`): POS unit gate, POS
/// goods/accounting/schema readiness, POS record shaping.
pub async fn read_pos_initial_physical_workspace_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    selection: &InitialSelection,
    today: &str,
    now: TimestampMillis,
    ports: WorkspacePorts<'_>,
) -> TxResult<Value> {
    let WorkspacePorts {
        facts,
        authority,
        sources,
        flow_port,
    } = ports;
    if actor.department_id.is_some() || !actor.has_inventory_read {
        return Ok(
            PosInitialView::empty(&actor.company_id, "stock-authority-required").into_value(),
        );
    }
    let (access, proof) = require_unit(
        connection,
        actor,
        selection.count_id.as_deref(),
        now,
        facts,
        authority,
        MarkedCountKind::Pos,
    )
    .await?;
    let schema_available = sources.pos_schema_ready(connection).await?;
    if let Some(count_id) = &selection.count_id {
        let binds = [
            Some(count_id.clone()),
            Some(actor.company_id.clone()),
            actor.branch_id.clone(),
            actor.branch_id.clone(),
        ];
        let count = first_row(connection, &statement_sql(RD_COUNT_SCOPED), &binds)
            .await?
            .ok_or_else(|| PgTransactionError::Business(record_unavailable()))?;
        let warehouse = count.get("warehouse_id").cloned().map(|value| match value {
            Value::String(text) => text,
            other => other.to_string(),
        });
        let child_binds = [warehouse, Some(count_id.clone())];
        let lines = rows(connection, &statement_sql(RD_COUNT_LINES), &child_binds).await?;
        let lots = rows(
            connection,
            &numbered_owner_sql(LaneReadKind::CountLotLines),
            &child_binds,
        )
        .await?;
        let decisions = rows(
            connection,
            &statement_sql(RD_COUNT_DECISIONS),
            &[Some(actor.company_id.clone()), Some(count_id.clone())],
        )
        .await?;
        let flow = flow_port.flow(connection, actor, count_id).await?;
        let record = shape_record_pos(actor, &count, &lines, &lots, &decisions, &flow, &access)
            .map_err(PgTransactionError::Business)?;
        let currency = proof
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .and_then(|value| opt_text(&value, "currency").ok().flatten());
        let mut view = PosInitialView {
            company_id: actor.company_id.clone(),
            available: true,
            currency,
            schema_available,
            record: Some(record),
            ..PosInitialView::default()
        };
        view.selection = InitialSelection::default();
        return Ok(view.into_value());
    }
    let goods = sources
        .pos_goods(
            connection,
            &actor.company_id,
            selection.warehouse_id.as_deref(),
        )
        .await?;
    let fallback_date = selection.count_date.as_deref().unwrap_or(today);
    let fallback = sources
        .finance(connection, &actor.company_id, fallback_date)
        .await?;
    let prepare = actor.can_prepare() && access.new_work;
    let choices = if prepare {
        Some(
            sources
                .choices(connection, &actor.company_id, actor.branch_id.as_deref())
                .await?,
        )
    } else {
        None
    };
    let complete = selection.warehouse_id.is_some()
        && selection.product_id.is_some()
        && selection.count_date.is_some();
    let source = if goods.is_some()
        && pos_accounting_approved(goods.as_ref())
        && schema_available
        && complete
    {
        Some(
            selection_facts_with_goods(
                connection,
                actor,
                selection.warehouse_id.as_deref().unwrap_or_default(),
                selection.product_id.as_deref().unwrap_or_default(),
                selection.count_date.as_deref().unwrap_or_default(),
                sources,
                goods.clone(),
            )
            .await?,
        )
    } else {
        None
    };
    Ok(shape_workspace_pos(
        actor,
        selection,
        WorkspaceShape {
            goods: goods.as_ref(),
            fallback: &fallback,
            choices: choices.as_ref(),
            source: source.as_ref(),
            new_work: access.new_work,
            schema_available,
        },
    )
    .into_value())
}

/// Read the retained POS record Flow on the caller's connection.
pub async fn read_pos_initial_physical_flow_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    authority: &dyn MarkedCountAuthorityPort,
    flow_port: &dyn InitialFlowReadPort,
) -> TxResult<Value> {
    require_unit(
        connection,
        actor,
        Some(count_id),
        now,
        facts,
        authority,
        MarkedCountKind::Pos,
    )
    .await?;
    flow_port.flow(connection, actor, count_id).await
}

/// Capture the retained seed proof on the caller's connection. No
/// write: the native create/seed command owns the draft, receipt
/// and immutable source row.
pub async fn capture_initial_physical_seed_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    input: &SeedInput,
    key: &str,
    sources: &dyn InitialPhysicalSourcePort,
) -> TxResult<Value> {
    let facts = selection_facts(
        connection,
        actor,
        &input.warehouse_id,
        &input.product_id,
        &input.count_date,
        sources,
    )
    .await?;
    build_seed(actor, input, key, &facts).map_err(PgTransactionError::Business)
}

/// Capture the retained POS seed proof on the caller's connection.
/// Schema probe first (the TS prepare-chain `schema(database)`
/// gate), then the POS goods row pinned to the selected register
/// warehouse images the selection like the POS workspace. No write:
/// the native create/seed command owns the draft, receipt and
/// immutable source row.
pub async fn capture_pos_initial_physical_seed_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    input: &SeedInput,
    key: &str,
    sources: &dyn InitialPhysicalSourcePort,
) -> TxResult<Value> {
    if !sources.pos_schema_ready(connection).await? {
        return Err(PgTransactionError::Business(pos_schema_required()));
    }
    let goods = sources
        .pos_goods(connection, &actor.company_id, Some(&input.warehouse_id))
        .await?;
    let facts = selection_facts_with_goods(
        connection,
        actor,
        &input.warehouse_id,
        &input.product_id,
        &input.count_date,
        sources,
        goods,
    )
    .await?;
    build_seed_pos(actor, input, key, &facts).map_err(PgTransactionError::Business)
}

/// Read the retained Manufacturing workspace view on the caller's
/// connection (`manufacturingInitialPhysicalStockCountWorkspace`):
/// Manufacturing unit gate, Manufacturing goods/schema readiness,
/// Manufacturing record shaping.
pub async fn read_manufacturing_initial_physical_workspace_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    selection: &InitialSelection,
    today: &str,
    now: TimestampMillis,
    ports: WorkspacePorts<'_>,
) -> TxResult<Value> {
    let WorkspacePorts {
        facts,
        authority,
        sources,
        flow_port,
    } = ports;
    if actor.department_id.is_some() || !actor.has_inventory_read {
        return Ok(
            MfgInitialView::empty(&actor.company_id, "stock-authority-required").into_value(),
        );
    }
    let (access, proof) = require_unit(
        connection,
        actor,
        selection.count_id.as_deref(),
        now,
        facts,
        authority,
        MarkedCountKind::Manufacturing,
    )
    .await?;
    let schema_available = sources.mfg_schema_ready(connection).await?;
    if let Some(count_id) = &selection.count_id {
        let binds = [
            Some(count_id.clone()),
            Some(actor.company_id.clone()),
            actor.branch_id.clone(),
            actor.branch_id.clone(),
        ];
        let count = first_row(connection, &statement_sql(RD_COUNT_SCOPED), &binds)
            .await?
            .ok_or_else(|| PgTransactionError::Business(record_unavailable()))?;
        let warehouse = count.get("warehouse_id").cloned().map(|value| match value {
            Value::String(text) => text,
            other => other.to_string(),
        });
        let child_binds = [warehouse, Some(count_id.clone())];
        let lines = rows(connection, &statement_sql(RD_COUNT_LINES), &child_binds).await?;
        let lots = rows(
            connection,
            &numbered_owner_sql(LaneReadKind::CountLotLines),
            &child_binds,
        )
        .await?;
        let decisions = rows(
            connection,
            &statement_sql(RD_COUNT_DECISIONS),
            &[Some(actor.company_id.clone()), Some(count_id.clone())],
        )
        .await?;
        let flow = flow_port.flow(connection, actor, count_id).await?;
        let record = shape_record_mfg(actor, &count, &lines, &lots, &decisions, &flow, &access)
            .map_err(PgTransactionError::Business)?;
        let currency = proof
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .and_then(|value| opt_text(&value, "currency").ok().flatten());
        let mut view = MfgInitialView {
            company_id: actor.company_id.clone(),
            available: true,
            currency,
            schema_available,
            record: Some(record),
            ..MfgInitialView::default()
        };
        view.selection = InitialSelection::default();
        return Ok(view.into_value());
    }
    let goods = sources.mfg_goods(connection, &actor.company_id).await?;
    let fallback_date = selection.count_date.as_deref().unwrap_or(today);
    let fallback = sources
        .finance(connection, &actor.company_id, fallback_date)
        .await?;
    let prepare = actor.can_prepare() && access.new_work;
    let choices = if prepare {
        Some(
            sources
                .choices(connection, &actor.company_id, actor.branch_id.as_deref())
                .await?,
        )
    } else {
        None
    };
    let complete = selection.warehouse_id.is_some()
        && selection.product_id.is_some()
        && selection.count_date.is_some();
    let source = if goods.is_some() && schema_available && complete {
        Some(
            selection_facts_mfg_with_goods(
                connection,
                actor,
                selection.warehouse_id.as_deref().unwrap_or_default(),
                selection.product_id.as_deref().unwrap_or_default(),
                selection.count_date.as_deref().unwrap_or_default(),
                sources,
                goods.clone(),
            )
            .await?,
        )
    } else {
        None
    };
    Ok(shape_workspace_mfg(
        actor,
        selection,
        WorkspaceShape {
            goods: goods.as_ref(),
            fallback: &fallback,
            choices: choices.as_ref(),
            source: source.as_ref(),
            new_work: access.new_work,
            schema_available,
        },
    )
    .into_value())
}

/// Read the retained Manufacturing record Flow on the caller's
/// connection.
pub async fn read_manufacturing_initial_physical_flow_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    authority: &dyn MarkedCountAuthorityPort,
    flow_port: &dyn InitialFlowReadPort,
) -> TxResult<Value> {
    require_unit(
        connection,
        actor,
        Some(count_id),
        now,
        facts,
        authority,
        MarkedCountKind::Manufacturing,
    )
    .await?;
    flow_port.flow(connection, actor, count_id).await
}

/// Capture the retained Manufacturing seed proof on the caller's
/// connection. No schema probe first: the TS seed
/// (`manufacturingInitialPhysicalStockSeed`) calls
/// `selectionSource` + `assertSelection` with no `schemaReady`
/// gate (verified in `manufacturing-initial-physical-stock-count.ts`;
/// the unit wrapper does not gate schema either). No write: the
/// native create/seed command owns the draft, receipt and
/// immutable source row.
pub async fn capture_manufacturing_initial_physical_seed_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    input: &SeedInput,
    key: &str,
    sources: &dyn InitialPhysicalSourcePort,
) -> TxResult<Value> {
    let goods = sources.mfg_goods(connection, &actor.company_id).await?;
    let facts = selection_facts_mfg_with_goods(
        connection,
        actor,
        &input.warehouse_id,
        &input.product_id,
        &input.count_date,
        sources,
        goods,
    )
    .await?;
    build_seed_mfg(actor, input, key, &facts).map_err(PgTransactionError::Business)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_initial_physical_reads::domain::{
        context_key as domain_context_key, parse_seed_input,
    };

    fn actor() -> InitialPhysicalActor {
        InitialPhysicalActor {
            holding_id: "holding-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            role: "manager".into(),
            authority: None,
            queued_assignment_version: Some(serde_json::json!(3)),
            identity_version: None,
            role_revision: None,
            hr_appointment_version: None,
            has_inventory_read: true,
            has_inventory_prepare: true,
            has_inventory_approve: true,
            person_user_ids: Vec::new(),
        }
    }

    fn finance(config: bool, period: bool) -> FinanceFacts {
        FinanceFacts {
            config: config.then(|| serde_json::json!({"chart_id": "chart-1", "inventory_account_id": "inv-1", "variance_account_id": "var-1", "currency": "THB", "base_currency": "THB"})),
            period: period.then(|| serde_json::json!({"id": "period-1"})),
            image: "finance-image".into(),
        }
    }

    fn facts(
        goods: bool,
        masters: bool,
        prior: bool,
        config: bool,
        period: bool,
    ) -> SelectionFacts {
        SelectionFacts {
            goods: goods.then(|| serde_json::json!({"currency": "THB", "goods_setup_command_id": "setup-1", "goods_setup_request_hash": "hash-1"})),
            masters: masters.then(|| (serde_json::json!({"id": "warehouse-1", "branch_id": "branch-1"}), serde_json::json!({"id": "product-1"}))),
            finance: finance(config, period),
            prior,
        }
    }

    fn complete_selection() -> InitialSelection {
        InitialSelection {
            count_id: None,
            warehouse_id: Some("warehouse-1".into()),
            product_id: Some("product-1".into()),
            count_date: Some("2026-09-06".into()),
        }
    }

    #[test]
    fn assert_selection_follows_retained_order_and_codes() {
        let cases = [
            (
                facts(false, false, true, false, false),
                "INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
            ),
            (
                facts(true, false, true, false, false),
                "INITIAL_PHYSICAL_STOCK_SELECTION_UNAVAILABLE",
            ),
            (
                facts(true, true, true, false, false),
                "INITIAL_PHYSICAL_STOCK_HISTORY",
            ),
            (
                facts(true, true, false, false, false),
                "VARIANCE_ACCOUNT_REQUIRED",
            ),
            (facts(true, true, false, true, false), "PERIOD_UNAVAILABLE"),
        ];
        for (facts, code) in cases {
            assert_eq!(assert_selection(&facts).expect_err("denied").code, code);
        }
        assert!(assert_selection(&facts(true, true, false, true, true)).is_ok());
    }

    #[test]
    fn workspace_shaping_keeps_retained_reason_precedence() {
        let actor = actor();
        let fallback = finance(true, true);

        let no_goods = shape_workspace(
            &actor,
            &complete_selection(),
            None,
            &fallback,
            None,
            None,
            true,
        );
        assert_eq!(no_goods.unavailable_reason, Some("goods-posting-required"));
        assert!(!no_goods.goods_configured && !no_goods.can_prepare);

        let partial = InitialSelection {
            warehouse_id: Some("warehouse-1".into()),
            ..InitialSelection::default()
        };
        let goods = serde_json::json!({"currency": "THB"});
        let incomplete =
            shape_workspace(&actor, &partial, Some(&goods), &fallback, None, None, true);
        assert_eq!(incomplete.unavailable_reason, Some("selection-required"));
        assert_eq!(incomplete.currency.as_deref(), Some("THB"));

        for (source, reason) in [
            (
                facts(true, false, false, true, true),
                "selection-unavailable",
            ),
            (facts(true, true, true, true, true), "prior-stock-history"),
            (
                facts(true, true, false, false, true),
                "variance-account-required",
            ),
            (facts(true, true, false, true, false), "period-required"),
        ] {
            let view = shape_workspace(
                &actor,
                &complete_selection(),
                Some(&goods),
                &fallback,
                None,
                Some(&source),
                true,
            );
            assert_eq!(view.unavailable_reason, Some(reason));
            assert!(!view.can_prepare && view.context_key.is_none());
        }

        let ready_facts = facts(true, true, false, true, true);
        let ready = shape_workspace(
            &actor,
            &complete_selection(),
            Some(&goods),
            &fallback,
            None,
            Some(&ready_facts),
            true,
        );
        assert_eq!(ready.unavailable_reason, None);
        assert!(ready.can_prepare);
        assert_eq!(
            ready.context_key.as_deref(),
            Some(
                domain_context_key(
                    &actor,
                    "warehouse-1",
                    "product-1",
                    "2026-09-06",
                    &ready_facts.image()
                )
                .as_str()
            )
        );
        assert!(ready.variance_account_available && ready.posting_period_available);

        let no_new_work = shape_workspace(
            &actor,
            &complete_selection(),
            Some(&goods),
            &fallback,
            None,
            Some(&ready_facts),
            false,
        );
        assert!(!no_new_work.can_prepare && no_new_work.context_key.is_none());
        assert_eq!(no_new_work.unavailable_reason, None);
    }

    #[test]
    fn workspace_choices_are_branch_filtered_like_retained() {
        let mut actor = actor();
        actor.branch_id = Some("branch-1".into());
        let goods = serde_json::json!({"currency": "THB"});
        let choices = InitialChoices {
            warehouses: vec![
                serde_json::json!({"id": "warehouse-1", "name": "Main", "branch_id": "branch-1"}),
            ],
            products: vec![
                serde_json::json!({"id": "product-1", "sku": "SKU-1", "name": "Widget", "unit": "ea", "tracking_mode": "none"}),
            ],
            nodes: vec![
                serde_json::json!({"id": "branch-1", "kind": "branch", "display_name": "Head Office"}),
                serde_json::json!({"id": "branch-2", "kind": "branch", "display_name": "Other"}),
                serde_json::json!({"id": "dept-1", "kind": "department", "display_name": "Ops"}),
            ],
        };
        let view = shape_workspace(
            &actor,
            &InitialSelection::default(),
            Some(&goods),
            &finance(true, true),
            Some(&choices),
            None,
            true,
        );
        assert!(view.can_create_warehouse && view.can_create_product);
        assert_eq!(view.warehouses[0]["branchId"], "branch-1");
        assert_eq!(view.products[0]["trackingMode"], "none");
        assert_eq!(view.branches.len(), 1);
        assert_eq!(view.branches[0]["name"], "Head Office");
    }

    #[test]
    fn record_shaping_formats_decimals_and_flags() {
        let actor = actor();
        let count = serde_json::json!({
            "id": "count-1", "number": "CNT-1", "status": "submitted", "version": 2,
            "count_date": "2026-09-06", "reason": "Opening count", "warehouse_id": "warehouse-1",
            "warehouse_name": "Main", "journal_id": null, "created_by": "user-2", "prepared_by": "user-2",
        });
        let line = serde_json::json!({
            "product_id": "product-1", "sku": "SKU-1", "description": "Widget", "unit": "ea",
            "tracking_mode": "none", "counted_quantity_milli": 12500, "counted_value_minor": 125000,
            "unit_cost_minor": 1000,
        });
        let lot = serde_json::json!({
            "lot_code": "L1", "serial_number": null, "manufactured_date": null, "expiry_date": null,
            "counted_quantity_milli": 5000, "unit_cost_minor": null,
        });
        let decision = serde_json::json!({"action": "submit", "reason": "Ready", "actor_name": "User Two", "created_at": 42});
        let access = InventoryPurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        };
        let flow = serde_json::json!({"canAct": true});
        let record =
            shape_record(&actor, &count, &[line], &[lot], &[decision], &flow, &access).unwrap();
        assert_eq!(record["sourceKind"], "initial-physical-stock-count");
        assert_eq!(record["countedQuantity"], "12.500");
        assert_eq!(record["countedValue"], "1250.00");
        assert_eq!(record["unitCost"], "10.00");
        assert_eq!(record["lots"][0]["lotCode"], "L1");
        assert_eq!(record["canApprove"], true);
        assert_eq!(record["canReject"], true);
        assert_eq!(record["canSubmit"], false);
        assert_eq!(record["decisions"][0]["createdAt"], 42);
        assert_eq!(record.as_object().unwrap().len(), 25);

        let denied =
            shape_record(&actor, &count, &[], &[], &[], &flow, &access).expect_err("denied");
        assert_eq!(denied.code, "COUNT_NOT_FOUND");
        assert_eq!(
            denied.message,
            "The original Initial Physical Stock Count source is unavailable."
        );
    }

    #[test]
    fn pos_workspace_shaping_keeps_retained_reason_precedence() {
        let actor = actor();
        let fallback = finance(true, true);
        let approved = serde_json::json!({"currency": "THB", "accounting_approved": true});
        let unapproved = serde_json::json!({"currency": "THB", "accounting_approved": false});

        let no_goods = shape_workspace_pos(
            &actor,
            &complete_selection(),
            WorkspaceShape {
                goods: None,
                fallback: &fallback,
                choices: None,
                source: None,
                new_work: true,
                schema_available: true,
            },
        );
        assert_eq!(no_goods.unavailable_reason, Some("pos-posting-required"));
        assert!(!no_goods.posting_configured && !no_goods.accounting_approved);
        assert!(no_goods.schema_available);
        assert!(!no_goods.can_create_warehouse && !no_goods.can_create_product);
        let value = shape_workspace_pos(
            &actor,
            &complete_selection(),
            WorkspaceShape {
                goods: None,
                fallback: &fallback,
                choices: None,
                source: None,
                new_work: true,
                schema_available: true,
            },
        )
        .into_value();
        assert_eq!(value["readiness"]["postingConfigured"], false);
        assert_eq!(value["readiness"]["accountingApproved"], false);
        assert_eq!(value["readiness"]["schemaAvailable"], true);
        assert!(value["readiness"].get("goodsConfigured").is_none());

        let unapproved_view = shape_workspace_pos(
            &actor,
            &complete_selection(),
            WorkspaceShape {
                goods: Some(&unapproved),
                fallback: &fallback,
                choices: None,
                source: None,
                new_work: true,
                schema_available: true,
            },
        );
        assert_eq!(
            unapproved_view.unavailable_reason,
            Some("pos-accounting-required")
        );
        assert!(unapproved_view.posting_configured && !unapproved_view.accounting_approved);

        let no_schema = shape_workspace_pos(
            &actor,
            &complete_selection(),
            WorkspaceShape {
                goods: Some(&approved),
                fallback: &fallback,
                choices: None,
                source: None,
                new_work: true,
                schema_available: false,
            },
        );
        assert_eq!(no_schema.unavailable_reason, Some("schema-required"));
        assert!(!no_schema.schema_available && no_schema.accounting_approved);

        let partial = InitialSelection {
            warehouse_id: Some("warehouse-1".into()),
            ..InitialSelection::default()
        };
        let incomplete = shape_workspace_pos(
            &actor,
            &partial,
            WorkspaceShape {
                goods: Some(&approved),
                fallback: &fallback,
                choices: None,
                source: None,
                new_work: true,
                schema_available: true,
            },
        );
        assert_eq!(incomplete.unavailable_reason, Some("selection-required"));

        for (source, reason) in [
            (
                facts(true, false, false, true, true),
                "selection-unavailable",
            ),
            (facts(true, true, true, true, true), "prior-stock-history"),
            (
                facts(true, true, false, false, true),
                "variance-account-required",
            ),
            (facts(true, true, false, true, false), "period-required"),
        ] {
            let view = shape_workspace_pos(
                &actor,
                &complete_selection(),
                WorkspaceShape {
                    goods: Some(&approved),
                    fallback: &fallback,
                    choices: None,
                    source: Some(&source),
                    new_work: true,
                    schema_available: true,
                },
            );
            assert_eq!(view.unavailable_reason, Some(reason));
            assert!(!view.can_prepare && view.context_key.is_none());
            assert!(!view.can_create_warehouse && !view.can_create_product);
        }

        let ready_facts = facts(true, true, false, true, true);
        let ready = shape_workspace_pos(
            &actor,
            &complete_selection(),
            WorkspaceShape {
                goods: Some(&approved),
                fallback: &fallback,
                choices: None,
                source: Some(&ready_facts),
                new_work: true,
                schema_available: true,
            },
        );
        assert_eq!(ready.unavailable_reason, None);
        assert!(ready.can_prepare);
        assert!(!ready.can_create_warehouse && !ready.can_create_product);
        assert_eq!(
            ready.context_key.as_deref(),
            Some(
                domain_context_key(
                    &actor,
                    "warehouse-1",
                    "product-1",
                    "2026-09-06",
                    &ready_facts.image()
                )
                .as_str()
            )
        );
    }

    #[test]
    fn pos_record_shaping_stamps_pos_source_kind() {
        let actor = actor();
        let count = serde_json::json!({
            "id": "count-1", "number": "CNT-1", "status": "draft", "version": 1,
            "count_date": "2026-09-06", "reason": "Opening count", "warehouse_id": "warehouse-1",
            "warehouse_name": "Main", "journal_id": null, "created_by": "user-1", "prepared_by": "user-1",
        });
        let line = serde_json::json!({
            "product_id": "product-1", "sku": "SKU-1", "description": "Widget", "unit": "ea",
            "tracking_mode": "none", "counted_quantity_milli": 12500, "counted_value_minor": 125000,
            "unit_cost_minor": 1000,
        });
        let access = InventoryPurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        };
        let flow = serde_json::json!({"canAct": true});
        let sales = shape_record(&actor, &count, &[line.clone()], &[], &[], &flow, &access).unwrap();
        let pos = shape_record_pos(&actor, &count, &[line], &[], &[], &flow, &access).unwrap();
        assert_eq!(sales["sourceKind"], "initial-physical-stock-count");
        assert_eq!(pos["sourceKind"], "pos-initial-physical-stock-count");
        let mut sales_only = sales.clone();
        let mut pos_only = pos.clone();
        sales_only.as_object_mut().unwrap().remove("sourceKind");
        pos_only.as_object_mut().unwrap().remove("sourceKind");
        assert_eq!(sales_only, pos_only);
    }

    #[test]
    fn seed_capture_binds_context_key_and_proof() {
        let actor = actor();
        let ready = facts(true, true, false, true, true);
        let key = domain_context_key(
            &actor,
            "warehouse-1",
            "product-1",
            "2026-09-06",
            &ready.image(),
        );
        let input = parse_seed_input(&serde_json::json!({
            "expectedVersion": 0,
            "contextKey": key,
            "input": {
                "warehouseId": "warehouse-1", "countDate": "2026-09-06",
                "reason": "Opening physical count",
                "lines": [{"productId": "product-1", "countedQuantity": "12.500"}],
            },
        }))
        .unwrap();
        let captured = build_seed(&actor, &input, "command-1", &ready).unwrap();
        assert_eq!(captured["seed"]["kind"], "initial");
        assert_eq!(captured["seed"]["proof"]["countId"], "count-command-1");
        assert_eq!(captured["seed"]["proof"]["branchId"], "branch-1");
        assert_eq!(captured["seed"]["proof"]["goodsSetupCommandId"], "setup-1");
        assert_eq!(captured["seed"]["proof"]["chartId"], "chart-1");
        assert_eq!(captured["seed"]["proof"]["varianceAccountId"], "var-1");
        assert_eq!(
            captured["seed"]["proof"]["kind"],
            "initial-physical-stock-count"
        );
        assert_eq!(captured["input"]["lines"][0]["productId"], "product-1");

        let mut stale = input.clone();
        stale.context_key = "0".repeat(64);
        let error = build_seed(&actor, &stale, "command-1", &ready).expect_err("denied");
        assert_eq!(error.code, "INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED");
    }

    fn pos_facts(
        goods: Option<Value>,
        masters: bool,
        prior: bool,
        config: bool,
        period: bool,
    ) -> SelectionFacts {
        SelectionFacts {
            goods,
            masters: masters.then(|| {
                (
                    serde_json::json!({"id": "warehouse-1", "branch_id": "branch-1"}),
                    serde_json::json!({"id": "product-1"}),
                )
            }),
            finance: finance(config, period),
            prior,
        }
    }

    fn pos_goods(approved: bool) -> Value {
        serde_json::json!({
            "currency": "THB",
            "accounting_approved": approved,
            "pos_setup_command_id": "pos-setup-1",
            "pos_setup_request_hash": "pos-hash-1",
            "bootstrap_receipt_id": "bootstrap-receipt-1",
            "bootstrap_request_hash": "bootstrap-hash-1",
            "bootstrap_audit_id": "bootstrap-audit-1",
            "approval_receipt_id": "approval-receipt-1",
            "approval_request_hash": "approval-hash-1",
            "approval_audit_id": "approval-audit-1",
            "accounting_image_hash": "image-hash-1",
        })
    }

    #[test]
    fn assert_selection_pos_follows_retained_order_and_codes() {
        let cases = [
            (
                pos_facts(None, false, true, false, false),
                "POS_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
            ),
            (
                pos_facts(Some(pos_goods(false)), false, true, false, false),
                "POS_INITIAL_PHYSICAL_STOCK_ACCOUNTING_REQUIRED",
            ),
            (
                pos_facts(Some(pos_goods(true)), false, true, false, false),
                "POS_INITIAL_PHYSICAL_STOCK_SELECTION_UNAVAILABLE",
            ),
            (
                pos_facts(Some(pos_goods(true)), true, true, false, false),
                "POS_INITIAL_PHYSICAL_STOCK_HISTORY",
            ),
            (
                pos_facts(Some(pos_goods(true)), true, false, false, false),
                "VARIANCE_ACCOUNT_REQUIRED",
            ),
            (
                pos_facts(Some(pos_goods(true)), true, false, true, false),
                "PERIOD_UNAVAILABLE",
            ),
        ];
        for (facts, code) in cases {
            assert_eq!(assert_selection_pos(&facts).expect_err("denied").code, code);
        }
        assert!(
            assert_selection_pos(&pos_facts(Some(pos_goods(true)), true, false, true, true))
                .is_ok()
        );
    }

    #[test]
    fn pos_seed_capture_binds_context_key_and_proof() {
        let actor = actor();
        let ready = pos_facts(Some(pos_goods(true)), true, false, true, true);
        let key = domain_context_key(
            &actor,
            "warehouse-1",
            "product-1",
            "2026-09-06",
            &ready.image(),
        );
        let input = parse_seed_input(&serde_json::json!({
            "expectedVersion": 0,
            "contextKey": key,
            "input": {
                "warehouseId": "warehouse-1", "countDate": "2026-09-06",
                "reason": "Opening physical count",
                "lines": [{"productId": "product-1", "countedQuantity": "12.500"}],
            },
        }))
        .unwrap();
        let captured = build_seed_pos(&actor, &input, "command-1", &ready).unwrap();
        assert_eq!(captured["seed"]["kind"], "pos");
        let proof = &captured["seed"]["proof"];
        assert_eq!(proof["kind"], "pos-initial-physical-stock-count");
        assert_eq!(proof["countId"], "count-command-1");
        assert_eq!(proof["companyId"], "company-1");
        assert_eq!(proof["warehouseId"], "warehouse-1");
        assert_eq!(proof["branchId"], "branch-1");
        assert_eq!(proof["productId"], "product-1");
        assert_eq!(proof["countCommandId"], "command-1");
        assert_eq!(proof["posSetupCommandId"], "pos-setup-1");
        assert_eq!(proof["posSetupRequestHash"], "pos-hash-1");
        assert_eq!(proof["posBootstrapReceiptId"], "bootstrap-receipt-1");
        assert_eq!(proof["posBootstrapRequestHash"], "bootstrap-hash-1");
        assert_eq!(proof["posBootstrapAuditId"], "bootstrap-audit-1");
        assert_eq!(proof["posApprovalReceiptId"], "approval-receipt-1");
        assert_eq!(proof["posApprovalRequestHash"], "approval-hash-1");
        assert_eq!(proof["posApprovalAuditId"], "approval-audit-1");
        assert_eq!(proof["posAccountingImageHash"], "image-hash-1");
        assert_eq!(proof["chartId"], "chart-1");
        assert_eq!(proof["inventoryAccountId"], "inv-1");
        assert_eq!(proof["varianceAccountId"], "var-1");
        assert_eq!(proof["currency"], "THB");
        assert_eq!(proof.as_object().unwrap().len(), 20);
        assert_eq!(captured["input"]["lines"][0]["productId"], "product-1");

        let mut stale = input.clone();
        stale.context_key = "0".repeat(64);
        let error = build_seed_pos(&actor, &stale, "command-1", &ready).expect_err("denied");
        assert_eq!(error.code, "POS_INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED");

        let unapproved = pos_facts(Some(pos_goods(false)), true, false, true, true);
        let error = build_seed_pos(&actor, &input, "command-1", &unapproved).expect_err("denied");
        assert_eq!(error.code, "POS_INITIAL_PHYSICAL_STOCK_ACCOUNTING_REQUIRED");
    }

    fn mfg_goods() -> Value {
        serde_json::json!({
            "currency": "THB",
            "manufacturing_setup_command_id": "mfg-setup-1",
            "manufacturing_setup_request_hash": "mfg-hash-1",
        })
    }

    fn mfg_facts(
        goods: Option<Value>,
        masters: bool,
        prior: bool,
        config: bool,
        period: bool,
    ) -> SelectionFacts {
        SelectionFacts {
            goods,
            masters: masters.then(|| {
                (
                    serde_json::json!({"id": "warehouse-1", "branch_id": "branch-1"}),
                    serde_json::json!({"id": "product-1"}),
                )
            }),
            finance: finance(config, period),
            prior,
        }
    }

    #[test]
    fn assert_selection_mfg_follows_retained_order_and_codes() {
        let cases = [
            (
                mfg_facts(None, false, true, false, false),
                "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
            ),
            (
                mfg_facts(Some(mfg_goods()), false, true, false, false),
                "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SELECTION_UNAVAILABLE",
            ),
            (
                mfg_facts(Some(mfg_goods()), true, true, false, false),
                "MANUFACTURING_INITIAL_PHYSICAL_STOCK_HISTORY",
            ),
            (
                mfg_facts(Some(mfg_goods()), true, false, false, false),
                "VARIANCE_ACCOUNT_REQUIRED",
            ),
            (
                mfg_facts(Some(mfg_goods()), true, false, true, false),
                "PERIOD_UNAVAILABLE",
            ),
        ];
        for (facts, code) in cases {
            assert_eq!(assert_selection_mfg(&facts).expect_err("denied").code, code);
        }
        assert!(
            assert_selection_mfg(&mfg_facts(Some(mfg_goods()), true, false, true, true)).is_ok()
        );
    }

    #[test]
    fn mfg_workspace_shaping_keeps_retained_reason_precedence() {
        let actor = actor();
        let fallback = finance(true, true);
        let goods = mfg_goods();

        let no_goods = shape_workspace_mfg(
            &actor,
            &complete_selection(),
            WorkspaceShape {
                goods: None,
                fallback: &fallback,
                choices: None,
                source: None,
                new_work: true,
                schema_available: true,
            },
        );
        assert_eq!(
            no_goods.unavailable_reason,
            Some("manufacturing-posting-required")
        );
        assert!(!no_goods.posting_configured && no_goods.schema_available);
        assert!(!no_goods.can_create_warehouse && !no_goods.can_create_product);
        let value = shape_workspace_mfg(
            &actor,
            &complete_selection(),
            WorkspaceShape {
                goods: None,
                fallback: &fallback,
                choices: None,
                source: None,
                new_work: true,
                schema_available: true,
            },
        )
        .into_value();
        assert_eq!(value["readiness"]["postingConfigured"], false);
        assert_eq!(value["readiness"]["schemaAvailable"], true);
        assert!(value["readiness"].get("accountingApproved").is_none());
        assert!(value["readiness"].get("goodsConfigured").is_none());

        let no_schema = shape_workspace_mfg(
            &actor,
            &complete_selection(),
            WorkspaceShape {
                goods: Some(&goods),
                fallback: &fallback,
                choices: None,
                source: None,
                new_work: true,
                schema_available: false,
            },
        );
        assert_eq!(no_schema.unavailable_reason, Some("schema-required"));
        assert!(!no_schema.schema_available && no_schema.posting_configured);
        assert!(no_schema.can_create_warehouse && no_schema.can_create_product);

        let partial = InitialSelection {
            warehouse_id: Some("warehouse-1".into()),
            ..InitialSelection::default()
        };
        let incomplete = shape_workspace_mfg(
            &actor,
            &partial,
            WorkspaceShape {
                goods: Some(&goods),
                fallback: &fallback,
                choices: None,
                source: None,
                new_work: true,
                schema_available: true,
            },
        );
        assert_eq!(incomplete.unavailable_reason, Some("selection-required"));

        for (source, reason) in [
            (
                mfg_facts(Some(mfg_goods()), false, false, true, true),
                "selection-unavailable",
            ),
            (
                mfg_facts(Some(mfg_goods()), true, true, true, true),
                "prior-stock-history",
            ),
            (
                mfg_facts(Some(mfg_goods()), true, false, false, true),
                "variance-account-required",
            ),
            (
                mfg_facts(Some(mfg_goods()), true, false, true, false),
                "period-required",
            ),
        ] {
            let view = shape_workspace_mfg(
                &actor,
                &complete_selection(),
                WorkspaceShape {
                    goods: Some(&goods),
                    fallback: &fallback,
                    choices: None,
                    source: Some(&source),
                    new_work: true,
                    schema_available: true,
                },
            );
            assert_eq!(view.unavailable_reason, Some(reason));
            assert!(!view.can_prepare && view.context_key.is_none());
            assert!(view.can_create_warehouse && view.can_create_product);
        }

        let ready_facts = mfg_facts(Some(mfg_goods()), true, false, true, true);
        let ready = shape_workspace_mfg(
            &actor,
            &complete_selection(),
            WorkspaceShape {
                goods: Some(&goods),
                fallback: &fallback,
                choices: None,
                source: Some(&ready_facts),
                new_work: true,
                schema_available: true,
            },
        );
        assert_eq!(ready.unavailable_reason, None);
        assert!(ready.can_prepare);
        assert!(ready.can_create_warehouse && ready.can_create_product);
        assert_eq!(
            ready.context_key.as_deref(),
            Some(
                domain_context_key(
                    &actor,
                    "warehouse-1",
                    "product-1",
                    "2026-09-06",
                    &ready_facts.image()
                )
                .as_str()
            )
        );
    }

    #[test]
    fn mfg_record_shaping_stamps_mfg_source_kind() {
        let actor = actor();
        let count = serde_json::json!({
            "id": "count-1", "number": "CNT-1", "status": "draft", "version": 1,
            "count_date": "2026-09-06", "reason": "Opening count", "warehouse_id": "warehouse-1",
            "warehouse_name": "Main", "journal_id": null, "created_by": "user-1", "prepared_by": "user-1",
        });
        let line = serde_json::json!({
            "product_id": "product-1", "sku": "SKU-1", "description": "Widget", "unit": "ea",
            "tracking_mode": "none", "counted_quantity_milli": 12500, "counted_value_minor": 125000,
            "unit_cost_minor": 1000,
        });
        let access = InventoryPurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        };
        let flow = serde_json::json!({"canAct": true});
        let mfg = shape_record_mfg(&actor, &count, &[line], &[], &[], &flow, &access).unwrap();
        assert_eq!(
            mfg["sourceKind"],
            "manufacturing-initial-physical-stock-count"
        );
    }

    #[test]
    fn mfg_seed_capture_binds_context_key_and_proof() {
        let actor = actor();
        let ready = mfg_facts(Some(mfg_goods()), true, false, true, true);
        let key = domain_context_key(
            &actor,
            "warehouse-1",
            "product-1",
            "2026-09-06",
            &ready.image(),
        );
        let input = parse_seed_input(&serde_json::json!({
            "expectedVersion": 0,
            "contextKey": key,
            "input": {
                "warehouseId": "warehouse-1", "countDate": "2026-09-06",
                "reason": "Opening physical count",
                "lines": [{"productId": "product-1", "countedQuantity": "12.500"}],
            },
        }))
        .unwrap();
        let captured = build_seed_mfg(&actor, &input, "command-1", &ready).unwrap();
        assert_eq!(captured["seed"]["kind"], "manufacturing");
        let proof = &captured["seed"]["proof"];
        assert_eq!(proof["kind"], "manufacturing-initial-physical-stock-count");
        assert_eq!(proof["countId"], "count-command-1");
        assert_eq!(proof["branchId"], "branch-1");
        assert_eq!(proof["manufacturingSetupCommandId"], "mfg-setup-1");
        assert_eq!(proof["manufacturingSetupRequestHash"], "mfg-hash-1");
        assert_eq!(proof["chartId"], "chart-1");
        assert_eq!(proof["currency"], "THB");
        assert_eq!(proof.as_object().unwrap().len(), 13);

        let mut stale = input.clone();
        stale.context_key = "0".repeat(64);
        let error = build_seed_mfg(&actor, &stale, "command-1", &ready).expect_err("denied");
        assert_eq!(
            error.code,
            "MANUFACTURING_INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED"
        );
    }
}
