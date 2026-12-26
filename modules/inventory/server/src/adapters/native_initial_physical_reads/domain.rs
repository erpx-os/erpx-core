//! Pure contract for the native Sales initial-physical stock-count
//! workspace/flow reads and seed capture.
//!
//! Owns the public paths, the retained TS transport validation
//! (`route.ts` GET/POST initial-physical branches), the exact
//! `InitialPhysicalStockCountView`/`Record` wire shapes, the
//! selection-context hash and the seed-proof shape of the retained
//! chains (`adapters/initial-physical-stock-count.ts` +
//! `domain/initial-physical-stock-count.ts` + `domain/counts.ts`).
//! No SQL, I/O or authority here.

use crate::domain::service_initial_physical_count::{js_trim, valid_date};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Public native selection-workspace route (bounded query only).
pub const WORKSPACE_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical";

/// Public native record-workspace route (no query accepted).
pub const RECORD_PATH: &str =
    "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical/{count_id}";

/// Public native record Flow route (no query accepted).
pub const FLOW_PATH: &str =
    "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical/{count_id}/flow";

/// Retained `initialPhysicalStockCapabilities` (enforced in TS).
pub const CAPABILITIES: [&str; 3] = [
    "sales.orders",
    "inventory.stock-core",
    "finance.sales-posting",
];

/// Retained `posInitialPhysicalStockCapabilities` (enforced in TS).
pub const POS_CAPABILITIES: [&str; 3] = ["pos.sales", "inventory.stock-core", "finance.pos-posting"];

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Retained TS route failure for unknown/repeated selection keys, a
/// record query, or a schema-rejected selection value (422).
pub fn selection_context_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Use the selected initial physical count context.",
    )
}

/// Retained TS route failure for any Flow selection query (422).
pub fn flow_query_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "The record Flow does not accept a selection query.",
    )
}

/// Retained TS route failure for an unsupported initial-physical
/// read suffix (404).
pub fn route_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Initial physical stock count route not found.",
    )
}

/// Retained `assertSelection` failures, in TS order.
pub fn setup_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
        "Configure the real Sales Goods posting mapping first.",
    )
}

pub fn selection_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INITIAL_PHYSICAL_STOCK_SELECTION_UNAVAILABLE",
        "Choose an active stock item and warehouse in the selected Stock scope.",
    )
}

pub fn prior_history() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INITIAL_PHYSICAL_STOCK_HISTORY",
        "Existing stock or prior stock history cannot be initialized again.",
    )
}

pub fn variance_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "VARIANCE_ACCOUNT_REQUIRED",
        "The original Count requires its real active functional-currency expense account 5400.",
    )
}

pub fn period_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PERIOD_UNAVAILABLE",
        "The original Count requires exactly one open period covering its count date.",
    )
}

pub fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED",
        "The original selected item, warehouse, posting references or Stock assignment changed.",
    )
}

/// Retained POS `assertSelection` failures, in TS order
/// (`pos-initial-physical-stock-count.ts`).
pub fn pos_setup_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
        "Configure the real POS posting mapping first.",
    )
}

pub fn pos_accounting_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_INITIAL_PHYSICAL_STOCK_ACCOUNTING_REQUIRED",
        "Complete independent POS accounting review and choose its active register warehouse.",
    )
}

pub fn pos_selection_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "POS_INITIAL_PHYSICAL_STOCK_SELECTION_UNAVAILABLE",
        "Choose an active stock item and warehouse in the selected Stock scope.",
    )
}

pub fn pos_prior_history() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_INITIAL_PHYSICAL_STOCK_HISTORY",
        "Existing stock or prior stock history cannot be initialized again.",
    )
}

pub fn pos_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED",
        "The original selected item, warehouse, posting references or Stock assignment changed.",
    )
}

/// Retained POS schema-probe failure (`schema(database)` in the TS
/// prepare chain, 503).
pub fn pos_schema_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_INITIAL_PHYSICAL_STOCK_SCHEMA_REQUIRED",
        "Install the reviewed Initial Physical Stock Count schema before using this command.",
    )
}

/// Retained Manufacturing `assertSelection` failures, in TS order
/// (`manufacturing-initial-physical-stock-count.ts`).
pub fn mfg_setup_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
        "Configure the real Manufacturing posting mapping first.",
    )
}

pub fn mfg_selection_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SELECTION_UNAVAILABLE",
        "Choose an active stock item and warehouse in the selected Stock scope.",
    )
}

pub fn mfg_prior_history() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MANUFACTURING_INITIAL_PHYSICAL_STOCK_HISTORY",
        "Existing stock or prior stock history cannot be initialized again.",
    )
}

pub fn mfg_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MANUFACTURING_INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED",
        "The original selected item, warehouse, posting references or Stock assignment changed.",
    )
}

/// Retained unit source-probe miss (404).
pub fn source_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "COUNT_NOT_FOUND",
        "The original Initial Physical Stock Count is unavailable.",
    )
}

/// Retained `record()` single-line miss (404).
pub fn record_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "COUNT_NOT_FOUND",
        "The original Initial Physical Stock Count source is unavailable.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_INITIAL_PHYSICAL_READ_UNAVAILABLE",
        "The native Inventory initial physical stock reader is unavailable.",
    )
}

/// Retained workspace selection (`initialPhysicalStockCountSelectionSchema`
/// plus the route transport checks). `count_id` is set only by the
/// record route; the selection route never carries it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct InitialSelection {
    pub count_id: Option<String>,
    pub warehouse_id: Option<String>,
    pub product_id: Option<String>,
    pub count_date: Option<String>,
}

/// Parse the selection-workspace query pairs exactly like the TS
/// route: keys are a subset of `warehouseId|productId|countDate`,
/// each at most once, non-empty ids and an ISO calendar date.
pub fn parse_selection_query(
    pairs: &[(String, String)],
) -> Result<InitialSelection, BusinessError> {
    let mut selection = InitialSelection::default();
    for (key, value) in pairs {
        let slot = match key.as_str() {
            "warehouseId" => &mut selection.warehouse_id,
            "productId" => &mut selection.product_id,
            "countDate" => &mut selection.count_date,
            _ => return Err(selection_context_invalid()),
        };
        if slot.is_some() || value.is_empty() {
            return Err(selection_context_invalid());
        }
        if key == "countDate" && !valid_date(value) {
            return Err(selection_context_invalid());
        }
        *slot = Some(value.clone());
    }
    Ok(selection)
}

/// The actor facts the retained workspace reads. Composition projects
/// its authorized work context onto these fields: the identity/scope
/// fields feed the retained `authorityImage` hash, the `has_*` flags
/// are the retained `hasPermission` results, and `person_user_ids`
/// carries `iam.personUserIds` for `samePerson`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InitialPhysicalActor {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub queued_assignment_version: Option<Value>,
    pub identity_version: Option<Value>,
    pub role_revision: Option<Value>,
    pub hr_appointment_version: Option<Value>,
    pub has_inventory_read: bool,
    pub has_inventory_prepare: bool,
    pub has_inventory_approve: bool,
    pub person_user_ids: Vec<String>,
}

impl InitialPhysicalActor {
    /// Retained `authorityImage(actor)` (absent fields serialize as
    /// JSON `null`, exactly like `undefined` array entries).
    pub fn authority_image(&self) -> Value {
        let cell = |value: &Option<Value>| value.clone().unwrap_or(Value::Null);
        serde_json::json!([
            self.holding_id,
            self.company_id,
            self.branch_id,
            self.department_id,
            self.user_id,
            self.assignment_id,
            self.role,
            cell(&self.authority),
            cell(&self.queued_assignment_version),
            cell(&self.identity_version),
            cell(&self.role_revision),
            cell(&self.hr_appointment_version),
        ])
    }

    /// Retained `samePerson(actor, userId)`.
    pub fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id || self.person_user_ids.iter().any(|id| id == user_id)
    }

    /// Retained `canPrepareCounts` (no department + `inventory.prepare`).
    pub fn can_prepare(&self) -> bool {
        self.department_id.is_none() && self.has_inventory_prepare
    }

    /// Retained `canApproveCounts` (no department/branch +
    /// `inventory.approve`).
    pub fn can_approve(&self) -> bool {
        self.department_id.is_none() && self.branch_id.is_none() && self.has_inventory_approve
    }
}

/// Retained selection `contextKey`:
/// `sha256(JSON.stringify([authorityImage, warehouseId, productId,
/// date, image]))` as lowercase hex.
pub fn context_key(
    actor: &InitialPhysicalActor,
    warehouse_id: &str,
    product_id: &str,
    date: &str,
    image: &str,
) -> String {
    let raw = serde_json::json!([
        actor.authority_image(),
        warehouse_id,
        product_id,
        date,
        image
    ])
    .to_string();
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Retained selection-source image:
/// `JSON.stringify([goods, masters, finance.image])`.
pub fn selection_image(goods: &Value, masters: &Value, finance_image: &str) -> String {
    serde_json::json!([goods.clone(), masters.clone(), finance_image]).to_string()
}

/// Retained `InitialPhysicalStockCountView` wire shape (exact keys).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct InitialView {
    pub company_id: String,
    pub available: bool,
    pub currency: Option<String>,
    pub document_currency: Option<String>,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<&'static str>,
    pub can_prepare: bool,
    pub can_create_warehouse: bool,
    pub can_create_product: bool,
    pub selection: InitialSelection,
    pub goods_configured: bool,
    pub variance_account_available: bool,
    pub posting_period_available: bool,
    pub warehouses: Vec<Value>,
    pub branches: Vec<Value>,
    pub products: Vec<Value>,
    pub record: Option<Value>,
}

impl InitialView {
    /// Retained `empty(actor, reason)` view before any unit read.
    pub fn empty(company_id: &str, reason: &'static str) -> Self {
        Self {
            company_id: company_id.to_owned(),
            unavailable_reason: Some(reason),
            ..Self::default()
        }
    }

    pub fn into_value(self) -> Value {
        serde_json::json!({
            "companyId": self.company_id,
            "available": self.available,
            "currency": self.currency,
            "documentCurrency": self.document_currency,
            "contextKey": self.context_key,
            "unavailableReason": self.unavailable_reason,
            "canPrepare": self.can_prepare,
            "canCreateWarehouse": self.can_create_warehouse,
            "canCreateProduct": self.can_create_product,
            "selection": {
                "warehouseId": self.selection.warehouse_id,
                "productId": self.selection.product_id,
                "countDate": self.selection.count_date,
            },
            "readiness": {
                "goodsConfigured": self.goods_configured,
                "varianceAccountAvailable": self.variance_account_available,
                "postingPeriodAvailable": self.posting_period_available,
            },
            "warehouses": self.warehouses,
            "branches": self.branches,
            "products": self.products,
            "record": self.record,
        })
    }
}

/// Retained POS `PosInitialPhysicalStockCountView` wire shape (exact
/// keys). Same top-level keys as `InitialView`; readiness carries the
/// POS five (`schemaAvailable`, `postingConfigured`,
/// `accountingApproved`, `varianceAccountAvailable`,
/// `postingPeriodAvailable`) and `canCreateWarehouse` /
/// `canCreateProduct` stay `false` (the POS producer never creates
/// masters).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PosInitialView {
    pub company_id: String,
    pub available: bool,
    pub currency: Option<String>,
    pub document_currency: Option<String>,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<&'static str>,
    pub can_prepare: bool,
    pub can_create_warehouse: bool,
    pub can_create_product: bool,
    pub selection: InitialSelection,
    pub schema_available: bool,
    pub posting_configured: bool,
    pub accounting_approved: bool,
    pub variance_account_available: bool,
    pub posting_period_available: bool,
    pub warehouses: Vec<Value>,
    pub branches: Vec<Value>,
    pub products: Vec<Value>,
    pub record: Option<Value>,
}

impl PosInitialView {
    /// Retained POS `empty(actor, reason)` view before any unit read.
    pub fn empty(company_id: &str, reason: &'static str) -> Self {
        Self {
            company_id: company_id.to_owned(),
            unavailable_reason: Some(reason),
            ..Self::default()
        }
    }

    pub fn into_value(self) -> Value {
        serde_json::json!({
            "companyId": self.company_id,
            "available": self.available,
            "currency": self.currency,
            "documentCurrency": self.document_currency,
            "contextKey": self.context_key,
            "unavailableReason": self.unavailable_reason,
            "canPrepare": self.can_prepare,
            "canCreateWarehouse": self.can_create_warehouse,
            "canCreateProduct": self.can_create_product,
            "selection": {
                "warehouseId": self.selection.warehouse_id,
                "productId": self.selection.product_id,
                "countDate": self.selection.count_date,
            },
            "readiness": {
                "schemaAvailable": self.schema_available,
                "postingConfigured": self.posting_configured,
                "accountingApproved": self.accounting_approved,
                "varianceAccountAvailable": self.variance_account_available,
                "postingPeriodAvailable": self.posting_period_available,
            },
            "warehouses": self.warehouses,
            "branches": self.branches,
            "products": self.products,
            "record": self.record,
        })
    }
}

/// Retained Manufacturing `ManufacturingInitialPhysicalStockCountView`
/// wire shape (exact keys). Same top-level keys as `InitialView`;
/// readiness carries the four manufacturing keys (`schemaAvailable`,
/// `postingConfigured`, `varianceAccountAvailable`,
/// `postingPeriodAvailable`, no `accountingApproved`), and
/// `canCreateWarehouse` / `canCreateProduct` stay live
/// (`prepare && goods` in TS, unlike POS which never creates masters).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MfgInitialView {
    pub company_id: String,
    pub available: bool,
    pub currency: Option<String>,
    pub document_currency: Option<String>,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<&'static str>,
    pub can_prepare: bool,
    pub can_create_warehouse: bool,
    pub can_create_product: bool,
    pub selection: InitialSelection,
    pub schema_available: bool,
    pub posting_configured: bool,
    pub variance_account_available: bool,
    pub posting_period_available: bool,
    pub warehouses: Vec<Value>,
    pub branches: Vec<Value>,
    pub products: Vec<Value>,
    pub record: Option<Value>,
}

impl MfgInitialView {
    /// Retained Manufacturing `empty(actor, reason)` view before any
    /// unit read.
    pub fn empty(company_id: &str, reason: &'static str) -> Self {
        Self {
            company_id: company_id.to_owned(),
            unavailable_reason: Some(reason),
            ..Self::default()
        }
    }

    pub fn into_value(self) -> Value {
        serde_json::json!({
            "companyId": self.company_id,
            "available": self.available,
            "currency": self.currency,
            "documentCurrency": self.document_currency,
            "contextKey": self.context_key,
            "unavailableReason": self.unavailable_reason,
            "canPrepare": self.can_prepare,
            "canCreateWarehouse": self.can_create_warehouse,
            "canCreateProduct": self.can_create_product,
            "selection": {
                "warehouseId": self.selection.warehouse_id,
                "productId": self.selection.product_id,
                "countDate": self.selection.count_date,
            },
            "readiness": {
                "schemaAvailable": self.schema_available,
                "postingConfigured": self.posting_configured,
                "varianceAccountAvailable": self.variance_account_available,
                "postingPeriodAvailable": self.posting_period_available,
            },
            "warehouses": self.warehouses,
            "branches": self.branches,
            "products": self.products,
            "record": self.record,
        })
    }
}

/// Retained action-flag conjunctions of `record()`:
/// `canSubmit = edit && newWork && flow.canAct`,
/// `canCancel = edit && settle`,
/// `canApprove = submitted && review && settle`,
/// `canPost = approved && review && settle`,
/// `canReject = submitted|approved && review && settle`.
pub fn record_flags(
    status: &str,
    edit: bool,
    review: bool,
    new_work: bool,
    settle: bool,
    flow_can_act: bool,
) -> (bool, bool, bool, bool, bool) {
    (
        edit && new_work && flow_can_act,
        status == "submitted" && review && settle,
        status == "approved" && review && settle,
        matches!(status, "submitted" | "approved") && review && settle,
        edit && settle,
    )
}

/// Exact retained `minorToDecimal(value, scale)` for safe integers.
pub fn minor_to_decimal(value: i64, digits: u32) -> String {
    let base = 10i64.pow(digits);
    let negative = value < 0;
    let absolute = value.unsigned_abs();
    format!(
        "{}{}.{:0width$}",
        if negative { "-" } else { "" },
        absolute / base as u64,
        absolute % base as u64,
        width = digits as usize
    )
}

/// Schema-validated seed-capture input (`initialPhysicalStockCountSchema`):
/// the retained envelope plus the verbatim Count `input` the native
/// create/seed command consumes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SeedInput {
    pub context_key: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub count_date: String,
    pub input: Value,
}

fn seed_invalid() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}

fn keys_subset(object: &serde_json::Map<String, Value>, allowed: &[&str]) -> bool {
    object.keys().all(|key| allowed.contains(&key.as_str()))
}

fn decimal_text(value: &Value, digits: usize) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 12
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.is_none_or(|f| {
            !f.is_empty() && f.chars().count() <= digits && f.bytes().all(|b| b.is_ascii_digit())
        })
}

fn trimmed_len(value: &Value, min: usize, max: usize) -> bool {
    value.as_str().is_some_and(|text| {
        let len = js_trim(text).chars().count();
        (min..=max).contains(&len)
    })
}

/// Validate the seed envelope with retained-schema parity: strict
/// keys, `expectedVersion` literal 0, 64-char lowercase hex context
/// key, Count input without `expectedVersion`, exactly one line
/// (allocations bounded at 500 with the retained field rules).
pub fn parse_seed_input(value: &Value) -> Result<SeedInput, BusinessError> {
    let object = value.as_object().ok_or_else(seed_invalid)?;
    if !keys_subset(object, &["expectedVersion", "contextKey", "input"])
        || object.get("expectedVersion").and_then(Value::as_i64) != Some(0)
        || object.get("expectedVersion").and_then(Value::as_u64) != Some(0)
    {
        return Err(seed_invalid());
    }
    let context_key = object
        .get("contextKey")
        .and_then(Value::as_str)
        .filter(|text| {
            text.chars().count() == 64
                && text
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or_else(seed_invalid)?;
    let input = object.get("input").ok_or_else(seed_invalid)?;
    let inner = input.as_object().ok_or_else(seed_invalid)?;
    if !keys_subset(inner, &["warehouseId", "countDate", "reason", "lines"]) {
        return Err(seed_invalid());
    }
    let warehouse_id = inner
        .get("warehouseId")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(seed_invalid)?;
    let count_date = inner
        .get("countDate")
        .and_then(Value::as_str)
        .filter(|text| valid_date(text))
        .ok_or_else(seed_invalid)?;
    if !trimmed_len(inner.get("reason").unwrap_or(&Value::Null), 5, 2000) {
        return Err(seed_invalid());
    }
    let lines = inner
        .get("lines")
        .and_then(Value::as_array)
        .filter(|lines| lines.len() == 1)
        .ok_or_else(seed_invalid)?;
    let line = lines[0].as_object().ok_or_else(seed_invalid)?;
    if !keys_subset(
        line,
        &["productId", "countedQuantity", "unitCost", "allocations"],
    ) || !line
        .get("productId")
        .and_then(Value::as_str)
        .is_some_and(|text| !text.is_empty())
        || !line
            .get("countedQuantity")
            .is_some_and(|v| decimal_text(v, 3))
        || line
            .get("unitCost")
            .is_some_and(|v| !v.is_null() && !decimal_text(v, 2))
    {
        return Err(seed_invalid());
    }
    if let Some(allocations) = line.get("allocations") {
        let allocations = allocations.as_array().ok_or_else(seed_invalid)?;
        if allocations.len() > 500 || allocations.iter().any(|item| !valid_allocation(item)) {
            return Err(seed_invalid());
        }
    }
    Ok(SeedInput {
        context_key: context_key.to_owned(),
        warehouse_id: warehouse_id.to_owned(),
        product_id: line["productId"].as_str().expect("validated").to_owned(),
        count_date: count_date.to_owned(),
        input: input.clone(),
    })
}

fn valid_allocation(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    if !keys_subset(
        object,
        &[
            "lotId",
            "lotCode",
            "serialNumber",
            "manufacturedDate",
            "expiryDate",
            "countedQuantity",
            "unitCost",
        ],
    ) || !object
        .get("countedQuantity")
        .is_some_and(|v| decimal_text(v, 3))
    {
        return false;
    }
    let text_ok = |key: &str, min: usize, max: usize| {
        object
            .get(key)
            .is_none_or(|v| v.is_null() || trimmed_len(v, min, max))
    };
    let date_ok = |key: &str| {
        object.get(key).is_none_or(|v| {
            v.is_null()
                || v.as_str()
                    .is_some_and(|text| text.is_empty() || valid_date(text))
        })
    };
    text_ok("lotId", 1, usize::MAX)
        && text_ok("lotCode", 1, 100)
        && text_ok("serialNumber", 1, 160)
        && date_ok("manufacturedDate")
        && date_ok("expiryDate")
        && object
            .get("unitCost")
            .is_none_or(|v| v.is_null() || decimal_text(v, 2))
}

/// Retained `InitialPhysicalStockProof` wire shape (exact keys).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SeedProof {
    pub count_id: String,
    pub company_id: String,
    pub warehouse_id: String,
    pub branch_id: String,
    pub product_id: String,
    pub count_command_id: String,
    pub goods_setup_command_id: String,
    pub goods_setup_request_hash: String,
    pub chart_id: String,
    pub inventory_account_id: String,
    pub variance_account_id: String,
    pub currency: String,
}

impl SeedProof {
    pub fn into_value(&self) -> Value {
        serde_json::json!({
            "kind": "initial-physical-stock-count",
            "countId": self.count_id,
            "companyId": self.company_id,
            "warehouseId": self.warehouse_id,
            "branchId": self.branch_id,
            "productId": self.product_id,
            "countCommandId": self.count_command_id,
            "goodsSetupCommandId": self.goods_setup_command_id,
            "goodsSetupRequestHash": self.goods_setup_request_hash,
            "chartId": self.chart_id,
            "inventoryAccountId": self.inventory_account_id,
            "varianceAccountId": self.variance_account_id,
            "currency": self.currency,
        })
    }
}

/// Retained POS `PosInitialPhysicalStockProof` wire shape (exact
/// keys, TS field order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSeedProof {
    pub count_id: String,
    pub company_id: String,
    pub warehouse_id: String,
    pub branch_id: String,
    pub product_id: String,
    pub count_command_id: String,
    pub pos_setup_command_id: String,
    pub pos_setup_request_hash: String,
    pub pos_bootstrap_receipt_id: String,
    pub pos_bootstrap_request_hash: String,
    pub pos_bootstrap_audit_id: String,
    pub pos_approval_receipt_id: String,
    pub pos_approval_request_hash: String,
    pub pos_approval_audit_id: String,
    pub pos_accounting_image_hash: String,
    pub chart_id: String,
    pub inventory_account_id: String,
    pub variance_account_id: String,
    pub currency: String,
}

impl PosSeedProof {
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "kind": "pos-initial-physical-stock-count",
            "countId": self.count_id,
            "companyId": self.company_id,
            "warehouseId": self.warehouse_id,
            "branchId": self.branch_id,
            "productId": self.product_id,
            "countCommandId": self.count_command_id,
            "posSetupCommandId": self.pos_setup_command_id,
            "posSetupRequestHash": self.pos_setup_request_hash,
            "posBootstrapReceiptId": self.pos_bootstrap_receipt_id,
            "posBootstrapRequestHash": self.pos_bootstrap_request_hash,
            "posBootstrapAuditId": self.pos_bootstrap_audit_id,
            "posApprovalReceiptId": self.pos_approval_receipt_id,
            "posApprovalRequestHash": self.pos_approval_request_hash,
            "posApprovalAuditId": self.pos_approval_audit_id,
            "posAccountingImageHash": self.pos_accounting_image_hash,
            "chartId": self.chart_id,
            "inventoryAccountId": self.inventory_account_id,
            "varianceAccountId": self.variance_account_id,
            "currency": self.currency,
        })
    }
}

/// Retained Manufacturing `ManufacturingInitialPhysicalStockProof`
/// wire shape (exact keys, TS field order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MfgSeedProof {
    pub count_id: String,
    pub company_id: String,
    pub warehouse_id: String,
    pub branch_id: String,
    pub product_id: String,
    pub count_command_id: String,
    pub manufacturing_setup_command_id: String,
    pub manufacturing_setup_request_hash: String,
    pub chart_id: String,
    pub inventory_account_id: String,
    pub variance_account_id: String,
    pub currency: String,
}

impl MfgSeedProof {
    pub fn into_value(&self) -> Value {
        serde_json::json!({
            "kind": "manufacturing-initial-physical-stock-count",
            "countId": self.count_id,
            "companyId": self.company_id,
            "warehouseId": self.warehouse_id,
            "branchId": self.branch_id,
            "productId": self.product_id,
            "countCommandId": self.count_command_id,
            "manufacturingSetupCommandId": self.manufacturing_setup_command_id,
            "manufacturingSetupRequestHash": self.manufacturing_setup_request_hash,
            "chartId": self.chart_id,
            "inventoryAccountId": self.inventory_account_id,
            "varianceAccountId": self.variance_account_id,
            "currency": self.currency,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn selection_query_accepts_only_the_retained_tuple_once() {
        let ok = parse_selection_query(&pairs(&[
            ("warehouseId", "warehouse-1"),
            ("productId", "product-1"),
            ("countDate", "2026-09-06"),
        ]))
        .unwrap();
        assert_eq!(ok.warehouse_id.as_deref(), Some("warehouse-1"));
        assert_eq!(ok.count_date.as_deref(), Some("2026-09-06"));
        assert!(parse_selection_query(&[]).unwrap().warehouse_id.is_none());

        for bad in [
            pairs(&[("companyId", "foreign")]),
            pairs(&[("warehouseId", "a"), ("warehouseId", "b")]),
            pairs(&[("warehouseId", "")]),
            pairs(&[("countDate", "invalid")]),
            pairs(&[("countDate", "2026-02-30")]),
            pairs(&[("countId", "count-1")]),
        ] {
            let error = parse_selection_query(&bad).expect_err("denied");
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(
                error.message,
                "Use the selected initial physical count context."
            );
        }
    }

    #[test]
    fn context_key_matches_retained_ts_hash() {
        // Oracle: node sha256(JSON.stringify([authorityImage,warehouseId,productId,date,image])).
        assert_eq!(
            context_key(&actor(), "warehouse-1", "product-1", "2026-09-06", "img"),
            "1237a874a9ccc6a727f8b8e688d7ce24178a8cecc34a7f36016a982b6b16070f"
        );
        let mut rich = actor();
        rich.branch_id = Some("branch-1".into());
        rich.authority = Some(serde_json::json!({"sessionId": "s1"}));
        rich.identity_version = Some(serde_json::json!(7));
        rich.role_revision = Some(serde_json::json!(11));
        rich.hr_appointment_version = Some(serde_json::json!(13));
        assert_eq!(
            context_key(
                &rich,
                "warehouse-1",
                "product-1",
                "2026-09-06",
                "[{\"currency\":\"THB\"}]"
            ),
            "a23d0318a00bee2b2b3c6bf53f45cd3d4356b289bc7c2c272c17a3ac9994e6a6"
        );
    }

    #[test]
    fn actor_gates_match_retained_count_rules() {
        let actor = actor();
        assert!(actor.can_prepare() && actor.can_approve());
        assert!(actor.same_person("user-1"));
        assert!(!actor.same_person("user-2"));

        let mut branched = actor.clone();
        branched.branch_id = Some("branch-1".into());
        assert!(branched.can_prepare() && !branched.can_approve());

        let mut department = actor.clone();
        department.department_id = Some("department-1".into());
        assert!(!department.can_prepare() && !department.can_approve());

        let mut merged = actor;
        merged.person_user_ids = vec!["user-2".into()];
        assert!(merged.same_person("user-2"));
    }

    #[test]
    fn record_flags_follow_retained_conjunctions() {
        // (submit, approve, post, reject, cancel)
        assert_eq!(
            record_flags("draft", true, false, true, true, true),
            (true, false, false, false, true)
        );
        assert_eq!(
            record_flags("submitted", false, true, true, true, true),
            (false, true, false, true, false)
        );
        assert_eq!(
            record_flags("approved", false, true, true, false, true),
            (false, false, false, false, false)
        );
        assert_eq!(
            record_flags("submitted", true, true, false, true, false),
            (false, true, false, true, true)
        );
        // Posted: edit is already false in the retained chain
        // (`canEditCount` requires draft|rejected), so submit/cancel stay off.
        assert_eq!(
            record_flags("posted", false, true, true, true, true),
            (false, false, false, false, false)
        );
    }

    #[test]
    fn decimal_formatting_matches_minor_to_decimal() {
        assert_eq!(minor_to_decimal(1500, 3), "1.500");
        assert_eq!(minor_to_decimal(-1234, 2), "-12.34");
        assert_eq!(minor_to_decimal(0, 3), "0.000");
        assert_eq!(minor_to_decimal(5, 2), "0.05");
        assert_eq!(minor_to_decimal(-5, 2), "-0.05");
    }

    #[test]
    fn empty_view_and_paths_keep_retained_shape() {
        assert_eq!(
            WORKSPACE_PATH,
            "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical"
        );
        assert_eq!(
            RECORD_PATH,
            "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical/{count_id}"
        );
        assert_eq!(
            FLOW_PATH,
            "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical/{count_id}/flow"
        );
        assert_eq!(
            CAPABILITIES,
            [
                "sales.orders",
                "inventory.stock-core",
                "finance.sales-posting"
            ]
        );
        let value = InitialView::empty("company-1", "stock-authority-required").into_value();
        assert_eq!(value["companyId"], "company-1");
        assert_eq!(value["available"], false);
        assert_eq!(value["unavailableReason"], "stock-authority-required");
        assert_eq!(value["selection"]["warehouseId"], serde_json::Value::Null);
        assert_eq!(value["record"], serde_json::Value::Null);
        assert_eq!(value.as_object().unwrap().len(), 15);
    }

    #[test]
    fn pos_empty_view_and_capabilities_keep_retained_shape() {
        assert_eq!(
            POS_CAPABILITIES,
            ["pos.sales", "inventory.stock-core", "finance.pos-posting"]
        );
        let value = PosInitialView::empty("company-1", "stock-authority-required").into_value();
        assert_eq!(value["companyId"], "company-1");
        assert_eq!(value["available"], false);
        assert_eq!(value["unavailableReason"], "stock-authority-required");
        assert_eq!(value["canCreateWarehouse"], false);
        assert_eq!(value["canCreateProduct"], false);
        assert_eq!(value["selection"]["warehouseId"], serde_json::Value::Null);
        assert_eq!(value["record"], serde_json::Value::Null);
        assert_eq!(value.as_object().unwrap().len(), 15);
        let readiness = value["readiness"].as_object().unwrap();
        assert_eq!(readiness.len(), 5);
        for key in [
            "schemaAvailable",
            "postingConfigured",
            "accountingApproved",
            "varianceAccountAvailable",
            "postingPeriodAvailable",
        ] {
            assert_eq!(readiness[key], false, "{key}");
        }
        assert!(readiness.get("goodsConfigured").is_none());
    }

    fn seed_value() -> Value {
        serde_json::json!({
            "expectedVersion": 0,
            "contextKey": "a".repeat(64),
            "input": {
                "warehouseId": "warehouse-1",
                "countDate": "2026-09-06",
                "reason": "Opening physical count",
                "lines": [{"productId": "product-1", "countedQuantity": "12.500", "unitCost": "10.00"}],
            },
        })
    }

    #[test]
    fn seed_input_accepts_the_retained_envelope() {
        let parsed = parse_seed_input(&seed_value()).unwrap();
        assert_eq!(parsed.warehouse_id, "warehouse-1");
        assert_eq!(parsed.product_id, "product-1");
        assert_eq!(parsed.count_date, "2026-09-06");
        assert_eq!(parsed.input["lines"][0]["countedQuantity"], "12.500");
    }

    #[test]
    fn seed_input_rejects_shape_violations_before_any_read() {
        let mut wrong_version = seed_value();
        wrong_version["expectedVersion"] = serde_json::json!(1);
        let mut bad_key = seed_value();
        bad_key["contextKey"] = serde_json::json!("XYZ");
        let mut two_lines = seed_value();
        two_lines["input"]["lines"] = serde_json::json!([
            {"productId": "product-1", "countedQuantity": "1"},
            {"productId": "product-2", "countedQuantity": "2"},
        ]);
        let mut extra_input_key = seed_value();
        extra_input_key["input"]["expectedVersion"] = serde_json::json!(0);
        let mut bad_quantity = seed_value();
        bad_quantity["input"]["lines"][0]["countedQuantity"] = serde_json::json!("-1");
        let mut short_reason = seed_value();
        short_reason["input"]["reason"] = serde_json::json!("no");
        for bad in [
            wrong_version,
            bad_key,
            two_lines,
            extra_input_key,
            bad_quantity,
            short_reason,
        ] {
            let error = parse_seed_input(&bad).expect_err("denied");
            assert_eq!(error.code, "VALIDATION_FAILED");
        }
    }

    #[test]
    fn retained_error_codes_and_messages_are_exact() {
        let cases = [
            (
                setup_required(),
                "INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
                "Configure the real Sales Goods posting mapping first.",
            ),
            (
                selection_unavailable(),
                "INITIAL_PHYSICAL_STOCK_SELECTION_UNAVAILABLE",
                "Choose an active stock item and warehouse in the selected Stock scope.",
            ),
            (
                prior_history(),
                "INITIAL_PHYSICAL_STOCK_HISTORY",
                "Existing stock or prior stock history cannot be initialized again.",
            ),
            (
                variance_required(),
                "VARIANCE_ACCOUNT_REQUIRED",
                "The original Count requires its real active functional-currency expense account 5400.",
            ),
            (
                period_unavailable(),
                "PERIOD_UNAVAILABLE",
                "The original Count requires exactly one open period covering its count date.",
            ),
            (
                context_changed(),
                "INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED",
                "The original selected item, warehouse, posting references or Stock assignment changed.",
            ),
            (
                source_unavailable(),
                "COUNT_NOT_FOUND",
                "The original Initial Physical Stock Count is unavailable.",
            ),
            (
                record_unavailable(),
                "COUNT_NOT_FOUND",
                "The original Initial Physical Stock Count source is unavailable.",
            ),
            (
                flow_query_invalid(),
                "VALIDATION_FAILED",
                "The record Flow does not accept a selection query.",
            ),
            (
                route_not_found(),
                "NOT_FOUND",
                "Initial physical stock count route not found.",
            ),
        ];
        for (error, code, message) in cases {
            assert_eq!(error.code, code);
            assert_eq!(error.message, message);
        }
    }

    #[test]
    fn pos_error_codes_and_messages_are_exact() {
        let cases = [
            (
                pos_setup_required(),
                "POS_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
                "Configure the real POS posting mapping first.",
            ),
            (
                pos_accounting_required(),
                "POS_INITIAL_PHYSICAL_STOCK_ACCOUNTING_REQUIRED",
                "Complete independent POS accounting review and choose its active register warehouse.",
            ),
            (
                pos_selection_unavailable(),
                "POS_INITIAL_PHYSICAL_STOCK_SELECTION_UNAVAILABLE",
                "Choose an active stock item and warehouse in the selected Stock scope.",
            ),
            (
                pos_prior_history(),
                "POS_INITIAL_PHYSICAL_STOCK_HISTORY",
                "Existing stock or prior stock history cannot be initialized again.",
            ),
            (
                pos_context_changed(),
                "POS_INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED",
                "The original selected item, warehouse, posting references or Stock assignment changed.",
            ),
            (
                pos_schema_required(),
                "POS_INITIAL_PHYSICAL_STOCK_SCHEMA_REQUIRED",
                "Install the reviewed Initial Physical Stock Count schema before using this command.",
            ),
        ];
        for (error, code, message) in cases {
            assert_eq!(error.code, code);
            assert_eq!(error.message, message);
        }
        // Variance/period failures keep the shared retained codes.
        assert_eq!(variance_required().code, "VARIANCE_ACCOUNT_REQUIRED");
        assert_eq!(period_unavailable().code, "PERIOD_UNAVAILABLE");
    }

    #[test]
    fn pos_seed_proof_value_keeps_retained_keys() {
        let proof = PosSeedProof {
            count_id: "count-command-1".into(),
            company_id: "company-1".into(),
            warehouse_id: "warehouse-1".into(),
            branch_id: "branch-1".into(),
            product_id: "product-1".into(),
            count_command_id: "command-1".into(),
            pos_setup_command_id: "pos-setup-1".into(),
            pos_setup_request_hash: "pos-hash-1".into(),
            pos_bootstrap_receipt_id: "bootstrap-receipt-1".into(),
            pos_bootstrap_request_hash: "bootstrap-hash-1".into(),
            pos_bootstrap_audit_id: "bootstrap-audit-1".into(),
            pos_approval_receipt_id: "approval-receipt-1".into(),
            pos_approval_request_hash: "approval-hash-1".into(),
            pos_approval_audit_id: "approval-audit-1".into(),
            pos_accounting_image_hash: "image-hash-1".into(),
            chart_id: "chart-1".into(),
            inventory_account_id: "inv-1".into(),
            variance_account_id: "var-1".into(),
            currency: "THB".into(),
        };
        let value = proof.into_value();
        let object = value.as_object().unwrap();
        assert_eq!(object.len(), 20);
        assert_eq!(value["kind"], "pos-initial-physical-stock-count");
        assert_eq!(value["countId"], "count-command-1");
        assert_eq!(value["posSetupCommandId"], "pos-setup-1");
        assert_eq!(value["posBootstrapReceiptId"], "bootstrap-receipt-1");
        assert_eq!(value["posBootstrapAuditId"], "bootstrap-audit-1");
        assert_eq!(value["posApprovalReceiptId"], "approval-receipt-1");
        assert_eq!(value["posApprovalAuditId"], "approval-audit-1");
        assert_eq!(value["posAccountingImageHash"], "image-hash-1");
        assert_eq!(value["chartId"], "chart-1");
        assert_eq!(value["currency"], "THB");
        assert!(object.get("goodsSetupCommandId").is_none());
        assert!(object.get("goodsSetupRequestHash").is_none());
    }

    #[test]
    fn mfg_error_codes_and_messages_are_exact() {
        let cases = [
            (
                mfg_setup_required(),
                "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
                "Configure the real Manufacturing posting mapping first.",
            ),
            (
                mfg_selection_unavailable(),
                "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SELECTION_UNAVAILABLE",
                "Choose an active stock item and warehouse in the selected Stock scope.",
            ),
            (
                mfg_prior_history(),
                "MANUFACTURING_INITIAL_PHYSICAL_STOCK_HISTORY",
                "Existing stock or prior stock history cannot be initialized again.",
            ),
            (
                mfg_context_changed(),
                "MANUFACTURING_INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED",
                "The original selected item, warehouse, posting references or Stock assignment changed.",
            ),
        ];
        for (error, code, message) in cases {
            assert_eq!(error.code, code);
            assert_eq!(error.message, message);
        }
    }

    #[test]
    fn mfg_empty_view_and_seed_proof_keep_retained_shape() {
        let value = MfgInitialView::empty("company-1", "stock-authority-required").into_value();
        assert_eq!(value["companyId"], "company-1");
        assert_eq!(value["available"], false);
        assert_eq!(value["unavailableReason"], "stock-authority-required");
        assert_eq!(value["canCreateWarehouse"], false);
        assert_eq!(value["canCreateProduct"], false);
        assert_eq!(value.as_object().unwrap().len(), 15);
        let readiness = value["readiness"].as_object().unwrap();
        assert_eq!(readiness.len(), 4);
        for key in [
            "schemaAvailable",
            "postingConfigured",
            "varianceAccountAvailable",
            "postingPeriodAvailable",
        ] {
            assert_eq!(readiness[key], false, "{key}");
        }
        assert!(readiness.get("accountingApproved").is_none());
        assert!(readiness.get("goodsConfigured").is_none());

        let proof = MfgSeedProof {
            count_id: "count-command-1".into(),
            company_id: "company-1".into(),
            warehouse_id: "warehouse-1".into(),
            branch_id: "branch-1".into(),
            product_id: "product-1".into(),
            count_command_id: "command-1".into(),
            manufacturing_setup_command_id: "mfg-setup-1".into(),
            manufacturing_setup_request_hash: "mfg-hash-1".into(),
            chart_id: "chart-1".into(),
            inventory_account_id: "inv-1".into(),
            variance_account_id: "var-1".into(),
            currency: "THB".into(),
        };
        let value = proof.into_value();
        assert_eq!(value.as_object().unwrap().len(), 13);
        assert_eq!(value["kind"], "manufacturing-initial-physical-stock-count");
        assert_eq!(value["manufacturingSetupCommandId"], "mfg-setup-1");
        assert_eq!(value["manufacturingSetupRequestHash"], "mfg-hash-1");
        assert!(
            value
                .as_object()
                .unwrap()
                .get("goodsSetupCommandId")
                .is_none()
        );
    }
}
