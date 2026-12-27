//! Native POS workspace/day read facts.
//!
//! The workspace is a bounded owner read over the current POS settings,
//! registers, shifts, cash movements, the current business-date close and a
//! bounded page of sales with their lines and payments. It preserves the
//! retained TypeScript read in `modules/pos/server/src/application/pos.ts`
//! (`posWorkspace`, lines 274-370) and `pos-daily.ts` (business date,
//! `posDayReport` totals are not part of this slice): the same permission
//! (`pos.read`), the same `POS_BRANCH_REQUIRED` department guard, the same
//! Company/branch scoping, the same `POS_NOT_FOUND` scope failure for a
//! selected sale, the same bounded list sizes and the same row field names.
//!
//! Package entitlement evaluation stays with Commercial; composition supplies
//! the already-decided [`PosWorkspaceEntitlements`] and this owner enforces the
//! same `PACKAGE_REQUIRED` denial, `roomChargeEnabled` gate and `purchases`
//! projection that the retained wrapper applied (`adapters/pos.ts` 287-303).
//! No Finance, Inventory, Commerce, Organization, PMS or Work row is written,
//! and no cross-owner business effect is invented here.
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// Bounded page sizes. The retained reads used `LIMIT 100` (shifts, cash
/// movements), `LIMIT 150` (sales) and a per-sale detail read; the native read
/// keeps those maxima and adds explicit limits for lines and payments.
pub const MAX_REGISTERS: usize = 200;
pub const MAX_SHIFTS: usize = 100;
pub const MAX_CASH_MOVEMENTS: usize = 100;
pub const MAX_SALES: usize = 150;
pub const MAX_LINES: usize = 200;
pub const MAX_PAYMENTS: usize = 100;
pub const SEARCH_MAX_CHARS: usize = 100;
pub const MAX_QUERY_BYTES: usize = 2_048;
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
/// Retained `listPageSize(undefined)` (`work-projection` list-page domain):
/// the history sales page always fetches 30 rows plus one overflow row.
pub const SALES_PAGE_SIZE: usize = 30;
/// Retained cursor bound (`createListPageReader` rejects longer cursors).
pub const MAX_CURSOR_CHARS: usize = 4096;

pub const PERMISSION_POS_READ: &str = "pos.read";
pub const PERMISSION_FINANCE_READ: &str = "finance.read";

/// Exact projection of the retained `posPermissions(actor)` map
/// (`domain/pos-permissions.ts`), in its declared order.
pub const POS_PERMISSION_NAMES: [&str; 13] = [
    "pos.read",
    "pos.sell",
    "pos.kitchen",
    "pos.approve",
    "pos.configure",
    "pos.accounting.prepare",
    "pos.accounting.approve",
    "pos.payments.configure",
    "pos.reports",
    "finance.read",
    "finance.write",
    "finance.approve",
    "pms.approve",
];

const SALE_STATES: [&str; 6] = [
    "open",
    "held",
    "payment_pending",
    "completed",
    "cancelled",
    "merged",
];
const SHIFT_STATES: [&str; 3] = ["open", "closed", "reviewed"];
const PAYMENT_METHODS: [&str; 5] = ["cash", "transfer", "edc", "stripe_card", "stripe_promptpay"];
const PAYMENT_STATES: [&str; 6] = [
    "requested",
    "pending",
    "succeeded",
    "failed",
    "cancelled",
    "exception",
];
const FULFILLMENT_STATES: [&str; 6] = [
    "draft",
    "queued",
    "preparing",
    "ready",
    "delivered",
    "cancelled",
];
const DAY_STATES: [&str; 2] = ["prepared", "confirmed"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosReadActor {
    pub user_id: String,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
}

impl PosReadActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained read policy. The retained TypeScript read required `pos.read`
    /// (`application/pos.ts:275`, `adapters/pos.ts:288`) and rejected a
    /// department work context with `POS_BRANCH_REQUIRED` (`pos.ts:277-278`).
    /// The `pos` module and work-context expiry keep the same native guard the
    /// POS command slices already use.
    pub fn require_read(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_workspace_read(false, now)?;
        self.require_company_or_branch()
    }

    /// Permission, module and expiry guard shared by both workspace modes.
    /// Finance mode substitutes `finance.read` for `pos.read`, exactly as
    /// the retained wrapper did (`adapters/pos.ts:237`,
    /// `application/pos.ts:262`); the department guard stays separate
    /// because the retained finance branch reports its source-selection and
    /// package errors before the branch guard.
    pub fn require_workspace_read(
        &self,
        finance_mode: bool,
        now: TimestampMillis,
    ) -> Result<(), BusinessError> {
        let permission = if finance_mode {
            PERMISSION_FINANCE_READ
        } else {
            PERMISSION_POS_READ
        };
        if !self.has(permission) {
            return Err(permission_required());
        }
        if !self.modules.iter().any(|value| value == "pos") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "POS_MODULE_FORBIDDEN",
                "Your current role cannot access POS.",
            ));
        }
        if self.expires_at <= 0 || now.get() >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        Ok(())
    }

    /// Retained `POS_BRANCH_REQUIRED` department guard.
    pub fn require_company_or_branch(&self) -> Result<(), BusinessError> {
        if self.department_id.is_some() {
            return Err(branch_required());
        }
        Ok(())
    }

    pub fn in_scope(&self, company_id: &str, branch_id: Option<&str>) -> bool {
        self.company_id.as_str() == company_id
            && match self.branch_id.as_ref() {
                Some(branch) => branch_id == Some(branch.as_str()),
                None => true,
            }
    }

    pub fn permissions(&self) -> BTreeMap<&'static str, bool> {
        POS_PERMISSION_NAMES
            .iter()
            .map(|name| (*name, self.has(name)))
            .collect()
    }

    pub fn user_id(&self) -> &str {
        &self.user_id
    }

    pub fn company_id(&self) -> &CompanyId {
        &self.company_id
    }

    pub fn branch_id(&self) -> Option<&RecordId> {
        self.branch_id.as_ref()
    }
}

pub(crate) fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub(crate) fn branch_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_BRANCH_REQUIRED",
        "Select a Company or Branch to read POS reports.",
    )
}

pub(crate) fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "This package does not permit the requested POS workspace.",
    )
}

pub(crate) fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "POS_NOT_FOUND",
        "Record not found in this workspace.",
    )
}

pub(crate) fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_REQUEST_INVALID",
        "Use one unambiguous POS workspace request.",
    )
}

pub(crate) fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SOURCE_INVALID",
        "The current POS workspace source is invalid.",
    )
}

pub(crate) fn limit_exceeded() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_WORKSPACE_LIMIT",
        "This POS workspace exceeds its bounded read.",
    )
}

fn limit_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "POS_LIMIT_INVALID",
        "Use a whole page size between 1 and 150.",
    )
}

/// Retained `readListPage` cursor failure (`INVALID_CURSOR`, 422).
pub(crate) fn invalid_cursor() -> BusinessError {
    BusinessError::invalid("INVALID_CURSOR", "Restart this search to load results.")
}

/// Retained finance source-selection failure (`application/pos.ts:263`):
/// finance mode is only served for the settings and reports sources.
pub(crate) fn finance_selection_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_SOURCE_SELECTION_REQUIRED",
        "Choose accounting settings or a reconciliation report.",
    )
}

/// Retained `tab` selection (`application/pos.ts:282-300`). The read gates the
/// same list reads the retained `wants(...)` helper gated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PosWorkspaceTab {
    Sale,
    Kitchen,
    Shifts,
    History,
    Reports,
    Settings,
    Catalog,
}

impl PosWorkspaceTab {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "sale" => Self::Sale,
            "kitchen" => Self::Kitchen,
            "shifts" => Self::Shifts,
            "history" => Self::History,
            "reports" => Self::Reports,
            "settings" => Self::Settings,
            "catalog" => Self::Catalog,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sale => "sale",
            Self::Kitchen => "kitchen",
            Self::Shifts => "shifts",
            Self::History => "history",
            Self::Reports => "reports",
            Self::Settings => "settings",
            Self::Catalog => "catalog",
        }
    }

    /// `wants('sale')`: the retained list read only ran for no tab or `sale`.
    pub fn reads_sales(self) -> bool {
        matches!(self, Self::Sale)
    }

    /// `wants('sale','history','shifts')` for the shift session list.
    pub fn reads_shifts(self) -> bool {
        matches!(self, Self::Sale | Self::Shifts | Self::History)
    }

    /// `wants('shifts')` for the cash movement list.
    pub fn reads_cash(self) -> bool {
        matches!(self, Self::Shifts)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosWorkspaceQuery {
    pub tab: Option<PosWorkspaceTab>,
    pub sale_id: Option<String>,
    pub shift_id: Option<String>,
    /// Already bounded search text; the adapter binds `%search%` exactly like
    /// the retained `historyQuery.slice(0, 100)` pattern.
    pub search: String,
    pub limit: usize,
    /// Retained history pagination cursor (`cursor`), consumed only by the
    /// sales page below; on every other tab the retained read never
    /// validated it, and neither does this query.
    pub cursor: Option<String>,
    /// Retained finance-source mode (`finance=1`): `finance.read` instead
    /// of `pos.read`, served only for the settings/reports sources.
    pub finance_mode: bool,
}

impl Default for PosWorkspaceQuery {
    fn default() -> Self {
        Self {
            tab: None,
            sale_id: None,
            shift_id: None,
            search: String::new(),
            limit: MAX_SALES,
            cursor: None,
            finance_mode: false,
        }
    }
}

impl PosWorkspaceQuery {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self
            .sale_id
            .as_deref()
            .is_some_and(|sale| RecordId::new(sale).is_err())
        {
            return Err(request_invalid());
        }
        if self
            .shift_id
            .as_deref()
            .is_some_and(|shift| RecordId::new(shift).is_err())
        {
            return Err(request_invalid());
        }
        if self.search.chars().count() > SEARCH_MAX_CHARS
            || self.search.chars().any(char::is_control)
        {
            return Err(request_invalid());
        }
        if !(1..=MAX_SALES).contains(&self.limit) {
            return Err(limit_invalid());
        }
        Ok(())
    }

    /// Retained finance source selection (`application/pos.ts:263`): the
    /// finance branch only serves the settings and reports sources. The
    /// standalone front workspace never uses finance mode, so the retained
    /// `frontMode` half of that guard has no counterpart here.
    pub fn require_finance_selection(&self) -> Result<(), BusinessError> {
        if self.finance_mode
            && !matches!(
                self.tab,
                Some(PosWorkspaceTab::Settings | PosWorkspaceTab::Reports)
            )
        {
            return Err(finance_selection_required());
        }
        Ok(())
    }

    /// Retained sales-page gate (`application/pos.ts:276`): the Work
    /// list-page history read runs only for the history tab outside
    /// finance mode, with or without a cursor (first page).
    pub fn sales_page_active(&self) -> bool {
        !self.finance_mode && self.tab == Some(PosWorkspaceTab::History)
    }

    /// No tab means the retained `!section` branch: every gated list reads.
    pub fn reads_sales(&self) -> bool {
        self.tab.is_none_or(PosWorkspaceTab::reads_sales)
    }

    pub fn reads_shifts(&self) -> bool {
        self.tab.is_none_or(PosWorkspaceTab::reads_shifts)
    }

    pub fn reads_cash(&self) -> bool {
        self.tab.is_none_or(PosWorkspaceTab::reads_cash)
    }
}

/// Composition-owned entitlement decision. The owner never infers a purchase
/// grant; it applies the retained wrapper's denial and projection.
#[derive(Clone, Debug, PartialEq)]
pub struct PosWorkspaceEntitlements {
    pub package_enforced: bool,
    pub sales_history: bool,
    pub kitchen_history: bool,
    pub shifts_history: bool,
    pub room_charge_enabled: bool,
    pub purchases: Option<Value>,
}

impl Default for PosWorkspaceEntitlements {
    fn default() -> Self {
        Self {
            package_enforced: false,
            sales_history: true,
            kitchen_history: true,
            shifts_history: true,
            room_charge_enabled: true,
            purchases: None,
        }
    }
}

impl PosWorkspaceEntitlements {
    /// `adapters/pos.ts:292-294`: the required capability follows the tab.
    pub fn require_capability(&self, tab: Option<PosWorkspaceTab>) -> Result<(), BusinessError> {
        if !self.package_enforced {
            return Ok(());
        }
        let allowed = match tab {
            Some(PosWorkspaceTab::Kitchen) => self.kitchen_history,
            Some(PosWorkspaceTab::Shifts) => self.shifts_history,
            _ => self.sales_history,
        };
        if allowed {
            Ok(())
        } else {
            Err(package_required())
        }
    }

    /// `adapters/pos.ts:241`: in finance mode either Finance purchase
    /// history capability admits the workspace.
    pub fn require_finance_capability(&self) -> Result<(), BusinessError> {
        if !self.package_enforced {
            return Ok(());
        }
        let history = |capability: &str| {
            self.purchases
                .as_ref()
                .and_then(|purchases| purchases.get(capability))
                .and_then(|access| access.get("history"))
                .and_then(Value::as_bool)
                == Some(true)
        };
        if history("finance.accounting") || history("finance.pos-posting") {
            Ok(())
        } else {
            Err(package_required())
        }
    }

    /// The retained `purchases` projection was only present when package
    /// enforcement ran.
    pub fn purchases(&self) -> Value {
        if self.package_enforced {
            self.purchases.clone().unwrap_or(Value::Null)
        } else {
            Value::Null
        }
    }
}

/// Retained `readListPage` cursor (`{key, id, reverse, scope}`),
/// base64url-encoded JSON (`work-projection` list-page application/domain).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSalesCursor {
    pub key: String,
    pub id: String,
    pub reverse: bool,
}

/// Retained history page metadata (`ListPage` minus its items, which are
/// the workspace `sales` in this bounded contract).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSalesPage {
    pub previous_cursor: Option<String>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// Retained cursor scope hash (`createListPageReader`):
/// `sha256(JSON.stringify([scope, descending, size]))` with the POS
/// history scope `[companyId, branchId, 'pos-history', historyQuery]`
/// (`adapters/pos.ts` salesPage), descending true and the default size.
/// The history query enters the scope unsliced, as in the retained read.
pub fn sales_page_scope(company_id: &str, branch_id: Option<&str>, history_query: &str) -> String {
    let branch = match branch_id {
        Some(branch) => Value::String(branch.to_owned()),
        None => Value::Null,
    };
    let raw =
        json!([[company_id, branch, "pos-history", history_query], true, SALES_PAGE_SIZE])
            .to_string();
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    let mut end = bytes.len();
    let mut padding = 0;
    while end > 0 && bytes[end - 1] == b'=' {
        end -= 1;
        padding += 1;
    }
    if padding > 2 || (padding > 0 && !bytes.len().is_multiple_of(4)) {
        return None;
    }
    let core = &bytes[..end];
    if core.len() % 4 == 1 {
        return None;
    }
    let value = |byte: u8| -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some(u32::from(byte - b'A')),
            b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        }
    };
    let mut decoded = Vec::with_capacity(core.len() * 3 / 4 + 3);
    for chunk in core.chunks(4) {
        let mut values = [0u32; 4];
        let mut count = 0;
        for byte in chunk {
            values[count] = value(*byte)?;
            count += 1;
        }
        let triple = (values[0] << 18) | (values[1] << 12) | (values[2] << 6) | values[3];
        decoded.push((triple >> 16) as u8);
        if count > 2 {
            decoded.push((triple >> 8) as u8);
        }
        if count > 3 {
            decoded.push(triple as u8);
        }
    }
    Some(decoded)
}

const BASE64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url_encode(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for chunk in bytes.chunks(3) {
        let first = u32::from(chunk[0]);
        let second = u32::from(*chunk.get(1).unwrap_or(&0));
        let third = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (first << 16) | (second << 8) | third;
        encoded.push(BASE64URL[(triple >> 18) as usize & 63] as char);
        encoded.push(BASE64URL[(triple >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            encoded.push(BASE64URL[(triple >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            encoded.push(BASE64URL[(triple & 63) as usize] as char);
        }
    }
    encoded
}

/// Retained cursor validation (`validListCursor` plus the scope hash): any
/// undecodable, mistyped or foreign-scope cursor is `INVALID_CURSOR`.
pub fn decode_sales_cursor(raw: &str, scope: &str) -> Result<PosSalesCursor, BusinessError> {
    if raw.chars().count() > MAX_CURSOR_CHARS {
        return Err(invalid_cursor());
    }
    let bytes = base64url_decode(raw).ok_or_else(invalid_cursor)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid_cursor())?;
    let object = value.as_object().ok_or_else(invalid_cursor)?;
    if object.get("scope").and_then(Value::as_str) != Some(scope) {
        return Err(invalid_cursor());
    }
    let key = object
        .get("key")
        .and_then(Value::as_str)
        .ok_or_else(invalid_cursor)?
        .to_owned();
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(invalid_cursor)?
        .to_owned();
    let reverse = object
        .get("reverse")
        .and_then(Value::as_bool)
        .ok_or_else(invalid_cursor)?;
    Ok(PosSalesCursor { key, id, reverse })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Retained cursor encoding: base64url of the JSON object in the retained
/// field order (`{key, id, reverse, scope}`, no padding).
pub fn encode_sales_cursor(key: &str, id: &str, reverse: bool, scope: &str) -> String {
    let raw = format!(
        "{{\"key\":{},\"id\":{},\"reverse\":{},\"scope\":{}}}",
        json_string(key),
        json_string(id),
        if reverse { "true" } else { "false" },
        json_string(scope),
    );
    base64url_encode(raw.as_bytes())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRegisterRow {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub warehouse_id: String,
    pub name: String,
    pub mode: String,
    pub active: bool,
    pub version: i64,
    pub warehouse_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSettingsRow {
    pub catalogue_schedules_json: String,
    pub enabled: bool,
    pub currency: String,
    pub timezone: String,
    pub cashier_discount_bps: i64,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosShiftRow {
    pub id: String,
    pub register_id: String,
    pub register_name: String,
    pub company_id: String,
    pub branch_id: String,
    pub business_date: String,
    pub opened_by: String,
    pub opened_at: i64,
    pub opening_minor: i64,
    pub state: String,
    pub counted_minor: Option<i64>,
    pub expected_minor: Option<i64>,
    pub variance_minor: Option<i64>,
    pub closed_by: Option<String>,
    pub closed_at: Option<i64>,
    pub version: i64,
    pub cash_expected_minor: i64,
    pub tender_totals: Vec<PosShiftTenderRow>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosShiftTenderRow {
    pub method: String,
    pub received_minor: i64,
    pub returned_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosCashMovementRow {
    pub id: String,
    pub shift_id: String,
    pub register_id: String,
    pub amount_minor: i64,
    pub reason: String,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PosCashSummary {
    pub pending_count: i64,
    pub pending_minor: i64,
    pub approved_count: i64,
    pub approved_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosDayCloseRow {
    pub id: String,
    pub state: String,
    pub prepared_by: String,
    pub prepared_at: i64,
    pub confirmed_by: Option<String>,
    pub confirmed_at: Option<i64>,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSaleRow {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub register_id: String,
    pub shift_id: String,
    pub number: String,
    pub business_date: String,
    pub state: String,
    pub currency: String,
    pub party_id: Option<String>,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub discount_minor: i64,
    pub total_minor: i64,
    pub created_by: String,
    pub created_at: i64,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosLineRow {
    pub id: String,
    pub sale_id: String,
    pub fulfillment_id: String,
    pub fulfillment_state: String,
    pub product_id: String,
    pub name: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
    pub discount_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub returned_milli: i64,
    pub refunded_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosPaymentRow {
    pub id: String,
    pub sale_id: String,
    pub method: String,
    pub state: String,
    pub amount_minor: i64,
    pub tendered_minor: i64,
    pub refunded_minor: i64,
    pub reference: String,
    pub payer_email: Option<String>,
    pub checkout_url: Option<String>,
    pub qr_data: Option<String>,
    pub created_by: String,
    pub created_at: i64,
    pub version: i64,
    pub provider_confirmed: bool,
}

/// Raw owner facts before policy projection and derived aggregates.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PosWorkspaceSource {
    pub registers: Vec<PosRegisterRow>,
    pub settings: Option<PosSettingsRow>,
    pub shifts: Vec<PosShiftRow>,
    pub cash_movements: Vec<PosCashMovementRow>,
    pub cash_summary: PosCashSummary,
    pub day_close: Option<PosDayCloseRow>,
    pub sales: Vec<PosSaleRow>,
    pub sale: Option<PosSaleRow>,
    pub lines: Vec<PosLineRow>,
    pub payments: Vec<PosPaymentRow>,
    /// Retained `page_key` (`created_at::text`) parallel to `sales`, present
    /// exactly when the history sales page is active (31 rows at most).
    pub sales_page_keys: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosDay {
    pub business_date: String,
    /// `open` when no close exists for the current business date.
    pub state: String,
    pub close: Option<PosDayCloseRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PosWorkspace {
    pub business_date: String,
    pub registers: Vec<PosRegisterRow>,
    pub settings: Option<PosSettingsRow>,
    pub shifts: Vec<PosShiftRow>,
    pub cash_movements: Vec<PosCashMovementRow>,
    pub cash_summary: PosCashSummary,
    pub day: PosDay,
    pub sales: Vec<PosSaleRow>,
    /// History sales-page metadata; `Some` exactly in sales-page mode, when
    /// `sales` holds the page items and the wire gains the `salesPage` key
    /// (the retained `data.salesPage`, whose `items` are those sales).
    pub sales_page: Option<PosSalesPage>,
    pub sale: Option<PosSaleRow>,
    pub lines: Vec<PosLineRow>,
    pub payments: Vec<PosPaymentRow>,
    pub permissions: BTreeMap<&'static str, bool>,
    pub entitlements: PosWorkspaceEntitlements,
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
}

/// Exact base top-level wire contract of `data`; the history sales-page
/// mode adds the retained `salesPage` key (18 keys in that mode only). The
/// HTTP ingress rejects any response that is not this object, so a partial
/// or extended read cannot be presented to a caller.
pub const WORKSPACE_KEYS: [&str; 17] = [
    "businessDate",
    "registers",
    "settings",
    "shifts",
    "cashMovements",
    "cashSummary",
    "day",
    "sales",
    "sale",
    "lines",
    "payments",
    "permissions",
    "entitlements",
    "purchases",
    "userId",
    "companyId",
    "branchId",
];

fn text(value: &str, maximum: usize) -> bool {
    !value.is_empty() && value.chars().count() <= maximum && !value.chars().any(char::is_control)
}

fn identifier(value: &str) -> bool {
    RecordId::new(value).is_ok()
}

fn nonnegative(value: i64) -> bool {
    (0..=MAX_SAFE_INTEGER).contains(&value)
}

fn positive(value: i64) -> bool {
    (1..=MAX_SAFE_INTEGER).contains(&value)
}

fn signed(value: i64) -> bool {
    (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&value)
}

pub(crate) fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.chars().count() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
}

fn currency(value: &str) -> bool {
    value.chars().count() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn valid_register(register: &PosRegisterRow, actor: &PosReadActor) -> bool {
    identifier(&register.id)
        && actor.in_scope(&register.company_id, Some(register.branch_id.as_str()))
        && identifier(&register.branch_id)
        && identifier(&register.warehouse_id)
        && text(&register.name, 200)
        && matches!(register.mode.as_str(), "retail" | "restaurant")
        && positive(register.version)
        && text(&register.warehouse_name, 200)
}

fn valid_settings(settings: &PosSettingsRow) -> bool {
    crate::domain::schedule::parse_menu_schedule_profiles(&settings.catalogue_schedules_json)
        .is_ok()
        && currency(&settings.currency)
        && text(&settings.timezone, 100)
        && (0..=10_000).contains(&settings.cashier_discount_bps)
        && positive(settings.version)
}

fn valid_shift(shift: &PosShiftRow, actor: &PosReadActor, registers: &BTreeSet<&str>) -> bool {
    identifier(&shift.id)
        && identifier(&shift.register_id)
        && registers.contains(shift.register_id.as_str())
        && actor.in_scope(&shift.company_id, Some(shift.branch_id.as_str()))
        && valid_date(&shift.business_date)
        && identifier(&shift.opened_by)
        && nonnegative(shift.opened_at)
        && nonnegative(shift.opening_minor)
        && SHIFT_STATES.contains(&shift.state.as_str())
        && shift.counted_minor.is_none_or(nonnegative)
        && shift.expected_minor.is_none_or(nonnegative)
        && shift.variance_minor.is_none_or(signed)
        && shift.closed_by.as_deref().is_none_or(identifier)
        && shift.closed_at.is_none_or(nonnegative)
        && positive(shift.version)
        && signed(shift.cash_expected_minor)
        && shift.tender_totals.len() <= PAYMENT_METHODS.len()
        && shift.tender_totals.iter().all(|tender| {
            PAYMENT_METHODS.contains(&tender.method.as_str())
                && nonnegative(tender.received_minor)
                && nonnegative(tender.returned_minor)
                && tender.returned_minor <= tender.received_minor
        })
        && text(&shift.register_name, 200)
}

fn valid_cash_movement(movement: &PosCashMovementRow, shifts: &BTreeSet<&str>) -> bool {
    identifier(&movement.id)
        && shifts.contains(movement.shift_id.as_str())
        && identifier(&movement.register_id)
        && movement.amount_minor != 0
        && signed(movement.amount_minor)
        && text(&movement.reason, 1_000)
        && identifier(&movement.created_by)
        && movement.approved_by.as_deref().is_none_or(identifier)
        && nonnegative(movement.created_at)
}

fn valid_summary(summary: &PosCashSummary) -> bool {
    nonnegative(summary.pending_count)
        && nonnegative(summary.pending_minor)
        && nonnegative(summary.approved_count)
        && nonnegative(summary.approved_minor)
}

fn valid_day_close(close: &PosDayCloseRow, business_date: &str) -> bool {
    identifier(&close.id)
        && DAY_STATES.contains(&close.state.as_str())
        && identifier(&close.prepared_by)
        && nonnegative(close.prepared_at)
        && positive(close.version)
        && match close.state.as_str() {
            "prepared" => close.confirmed_by.is_none() && close.confirmed_at.is_none(),
            _ => {
                close
                    .confirmed_by
                    .as_deref()
                    .is_some_and(|reviewer| identifier(reviewer) && reviewer != close.prepared_by)
                    && close.confirmed_at.is_some_and(nonnegative)
            }
        }
        && valid_date(business_date)
}

fn valid_sale(sale: &PosSaleRow, actor: &PosReadActor, registers: &BTreeSet<&str>) -> bool {
    identifier(&sale.id)
        && actor.in_scope(&sale.company_id, Some(sale.branch_id.as_str()))
        && identifier(&sale.branch_id)
        && identifier(&sale.register_id)
        && registers.contains(sale.register_id.as_str())
        && identifier(&sale.shift_id)
        && text(&sale.number, 200)
        && valid_date(&sale.business_date)
        && SALE_STATES.contains(&sale.state.as_str())
        && currency(&sale.currency)
        && sale.party_id.as_deref().is_none_or(identifier)
        && nonnegative(sale.subtotal_minor)
        && nonnegative(sale.tax_minor)
        && nonnegative(sale.discount_minor)
        && nonnegative(sale.total_minor)
        && identifier(&sale.created_by)
        && nonnegative(sale.created_at)
        && positive(sale.version)
}

fn valid_line(line: &PosLineRow, sale_id: &str) -> bool {
    identifier(&line.id)
        && line.sale_id == sale_id
        && identifier(&line.fulfillment_id)
        && FULFILLMENT_STATES.contains(&line.fulfillment_state.as_str())
        && identifier(&line.product_id)
        && text(&line.name, 200)
        && positive(line.quantity_milli)
        && nonnegative(line.price_minor)
        && nonnegative(line.discount_minor)
        && nonnegative(line.subtotal_minor)
        && nonnegative(line.tax_minor)
        && (0..=line.quantity_milli).contains(&line.returned_milli)
        && nonnegative(line.refunded_minor)
}

fn valid_payment(payment: &PosPaymentRow, sale_id: &str) -> bool {
    identifier(&payment.id)
        && payment.sale_id == sale_id
        && PAYMENT_METHODS.contains(&payment.method.as_str())
        && PAYMENT_STATES.contains(&payment.state.as_str())
        && positive(payment.amount_minor)
        && payment.tendered_minor >= payment.amount_minor
        && payment.tendered_minor <= MAX_SAFE_INTEGER
        && nonnegative(payment.refunded_minor)
        && payment.refunded_minor <= payment.amount_minor
        && payment.reference.chars().count() <= 200
        && !payment.reference.chars().any(char::is_control)
        && payment
            .payer_email
            .as_ref()
            .is_none_or(|email| crate::domain::commands::valid_email(email))
        && payment
            .checkout_url
            .as_ref()
            .is_none_or(|url| crate::domain::stripe::stripe_hosted_url(url, "checkout.stripe.com"))
        && payment
            .qr_data
            .as_ref()
            .is_none_or(|data| text(data, 4096))
        && identifier(&payment.created_by)
        && nonnegative(payment.created_at)
        && positive(payment.version)
}

/// Retained `createListPageReader` slicing: keep the fixed page size from
/// the size+1 fetch, reverse a backwards page into display order, then
/// derive both cursors from the displayed edge rows.
fn assemble_sales_page(
    sales: Vec<PosSaleRow>,
    page_keys: Vec<String>,
    cursor: Option<&PosSalesCursor>,
    scope: &str,
) -> (Vec<PosSaleRow>, PosSalesPage) {
    let mut rows: Vec<(PosSaleRow, String)> = sales.into_iter().zip(page_keys).collect();
    let reverse = cursor.is_some_and(|cursor| cursor.reverse);
    let overflow = rows.len() > SALES_PAGE_SIZE;
    rows.truncate(SALES_PAGE_SIZE);
    if reverse {
        rows.reverse();
    }
    let encode = |row: &(PosSaleRow, String), backwards: bool| {
        encode_sales_cursor(&row.1, &row.0.id, backwards, scope)
    };
    let previous_cursor = if !rows.is_empty()
        && if reverse {
            overflow
        } else {
            cursor.is_some()
        } {
        Some(encode(&rows[0], true))
    } else {
        None
    };
    let next_cursor = if !rows.is_empty()
        && if reverse {
            cursor.is_some()
        } else {
            overflow
        } {
        Some(encode(&rows[rows.len() - 1], false))
    } else {
        None
    };
    let has_more = next_cursor.is_some();
    (
        rows.into_iter().map(|(sale, _key)| sale).collect(),
        PosSalesPage {
            previous_cursor,
            next_cursor,
            has_more,
        },
    )
}

/// Validate the bounded source, apply Company/branch isolation and build the
/// exact owner payload. Every array is bounded, every identifier and amount is
/// checked, and a selected sale must be visible in the current scope.
pub fn assemble(
    actor: &PosReadActor,
    query: &PosWorkspaceQuery,
    entitlements: &PosWorkspaceEntitlements,
    business_date: &str,
    source: PosWorkspaceSource,
) -> Result<PosWorkspace, BusinessError> {
    query.validate()?;
    if query.finance_mode {
        entitlements.require_finance_capability()?;
        query.require_finance_selection()?;
    } else {
        entitlements.require_capability(query.tab)?;
    }
    if !valid_date(business_date) {
        return Err(source_invalid());
    }
    let sales_bound = if query.sales_page_active() {
        SALES_PAGE_SIZE + 1
    } else {
        query.limit
    };
    if source.registers.len() > MAX_REGISTERS
        || source.shifts.len() > MAX_SHIFTS
        || source.cash_movements.len() > MAX_CASH_MOVEMENTS
        || source.sales.len() > sales_bound
        || source.lines.len() > MAX_LINES
        || source.payments.len() > MAX_PAYMENTS
    {
        return Err(limit_exceeded());
    }

    let mut register_ids = BTreeSet::new();
    for register in &source.registers {
        if !valid_register(register, actor) || !register_ids.insert(register.id.as_str()) {
            return Err(source_invalid());
        }
    }

    if source
        .settings
        .as_ref()
        .is_some_and(|value| !valid_settings(value))
    {
        return Err(source_invalid());
    }

    let mut shift_ids = BTreeSet::new();
    if let Some(shift_id) = query.shift_id.as_deref() {
        match source.shifts.as_slice() {
            [] => return Err(not_found()),
            [shift] => {
                if shift.id != shift_id || !valid_shift(shift, actor, &register_ids) {
                    return Err(not_found());
                }
                shift_ids.insert(shift.id.as_str());
            }
            _ => return Err(source_invalid()),
        }
    } else {
        for shift in &source.shifts {
            if !valid_shift(shift, actor, &register_ids) || !shift_ids.insert(shift.id.as_str()) {
                return Err(source_invalid());
            }
        }
    }

    let mut movement_ids = BTreeSet::new();
    for movement in &source.cash_movements {
        if !valid_cash_movement(movement, &shift_ids) || !movement_ids.insert(movement.id.as_str())
        {
            return Err(source_invalid());
        }
    }

    if !valid_summary(&source.cash_summary) {
        return Err(source_invalid());
    }

    if source
        .day_close
        .as_ref()
        .is_some_and(|close| !valid_day_close(close, business_date))
    {
        return Err(source_invalid());
    }

    let mut sale_ids = BTreeSet::new();
    for sale in &source.sales {
        if !valid_sale(sale, actor, &register_ids) || !sale_ids.insert(sale.id.as_str()) {
            return Err(source_invalid());
        }
    }

    let day_state = source
        .day_close
        .as_ref()
        .map_or_else(|| "open".to_owned(), |close| close.state.clone());

    let (sale, lines, payments) = match query.sale_id.as_deref() {
        Some(sale_id) => {
            let sale = source.sale.ok_or_else(not_found)?;
            if sale.id != sale_id || !valid_sale(&sale, actor, &register_ids) {
                return Err(not_found());
            }
            let mut line_ids = BTreeSet::new();
            for line in &source.lines {
                if !valid_line(line, sale_id) || !line_ids.insert(line.id.as_str()) {
                    return Err(source_invalid());
                }
            }
            let mut payment_ids = BTreeSet::new();
            for payment in &source.payments {
                if !valid_payment(payment, sale_id) || !payment_ids.insert(payment.id.as_str()) {
                    return Err(source_invalid());
                }
            }
            (Some(sale), source.lines, source.payments)
        }
        None => {
            if source.sale.is_some() || !source.lines.is_empty() || !source.payments.is_empty() {
                return Err(source_invalid());
            }
            (None, Vec::new(), Vec::new())
        }
    };

    let (sales, sales_page) = if query.sales_page_active() {
        if source.sales_page_keys.len() != source.sales.len() {
            return Err(source_invalid());
        }
        let scope = sales_page_scope(
            actor.company_id.as_str(),
            actor.branch_id.as_ref().map(|branch| branch.as_str()),
            &query.search,
        );
        let cursor = match query.cursor.as_deref() {
            Some(raw) => Some(decode_sales_cursor(raw, &scope)?),
            None => None,
        };
        let (sales, page) =
            assemble_sales_page(source.sales, source.sales_page_keys, cursor.as_ref(), &scope);
        (sales, Some(page))
    } else {
        if !source.sales_page_keys.is_empty() {
            return Err(source_invalid());
        }
        (source.sales, None)
    };

    Ok(PosWorkspace {
        business_date: business_date.to_owned(),
        registers: source.registers,
        settings: source.settings,
        shifts: source.shifts,
        cash_movements: source.cash_movements,
        cash_summary: source.cash_summary,
        day: PosDay {
            business_date: business_date.to_owned(),
            state: day_state,
            close: source.day_close,
        },
        sales,
        sales_page,
        sale,
        lines,
        payments,
        permissions: actor.permissions(),
        entitlements: entitlements.clone(),
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.as_str().to_owned(),
        branch_id: actor
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
    })
}

fn option_string(value: &Option<String>) -> Value {
    value.clone().map_or(Value::Null, Value::String)
}

fn option_number(value: Option<i64>) -> Value {
    value.map_or(Value::Null, |value| json!(value))
}

impl PosRegisterRow {
    fn to_wire(&self) -> Value {
        json!({
            "id": self.id,
            "company_id": self.company_id,
            "branch_id": self.branch_id,
            "warehouse_id": self.warehouse_id,
            "name": self.name,
            "mode": self.mode,
            "active": self.active,
            "version": self.version,
            "warehouse_name": self.warehouse_name,
        })
    }
}

impl PosSettingsRow {
    fn to_wire(&self) -> Value {
        json!({
            "catalogue_schedules_json":self.catalogue_schedules_json,
            "enabled": self.enabled,
            "currency": self.currency,
            "timezone": self.timezone,
            "cashier_discount_bps": self.cashier_discount_bps,
            "version": self.version,
        })
    }
}

impl PosShiftRow {
    fn to_wire(&self) -> Value {
        json!({
            "id": self.id,
            "register_id": self.register_id,
            "register_name": self.register_name,
            "company_id": self.company_id,
            "branch_id": self.branch_id,
            "business_date": self.business_date,
            "opened_by": self.opened_by,
            "opened_at": self.opened_at,
            "opening_minor": self.opening_minor,
            "state": self.state,
            "counted_minor": option_number(self.counted_minor),
            "expected_minor": option_number(self.expected_minor),
            "variance_minor": option_number(self.variance_minor),
            "closed_by": option_string(&self.closed_by),
            "closed_at": option_number(self.closed_at),
            "version": self.version,
            "cash_expected_minor": self.cash_expected_minor,
            "tender_totals": self
                .tender_totals
                .iter()
                .map(PosShiftTenderRow::to_wire)
                .collect::<Vec<_>>(),
        })
    }
}

impl PosShiftTenderRow {
    fn to_wire(&self) -> Value {
        json!({
            "method": self.method,
            "received_minor": self.received_minor,
            "returned_minor": self.returned_minor,
        })
    }
}

impl PosCashMovementRow {
    fn to_wire(&self) -> Value {
        json!({
            "id": self.id,
            "shift_id": self.shift_id,
            "register_id": self.register_id,
            "amount_minor": self.amount_minor,
            "reason": self.reason,
            "created_by": self.created_by,
            "approved_by": option_string(&self.approved_by),
            "created_at": self.created_at,
        })
    }
}

impl PosCashSummary {
    fn to_wire(&self) -> Value {
        json!({
            "pendingCount": self.pending_count,
            "pendingMinor": self.pending_minor,
            "approvedCount": self.approved_count,
            "approvedMinor": self.approved_minor,
        })
    }
}

impl PosDayCloseRow {
    fn to_wire(&self) -> Value {
        json!({
            "id": self.id,
            "state": self.state,
            "prepared_by": self.prepared_by,
            "prepared_at": self.prepared_at,
            "confirmed_by": option_string(&self.confirmed_by),
            "confirmed_at": option_number(self.confirmed_at),
            "version": self.version,
        })
    }
}

impl PosSaleRow {
    fn to_wire(&self) -> Value {
        json!({
            "id": self.id,
            "company_id": self.company_id,
            "branch_id": self.branch_id,
            "register_id": self.register_id,
            "shift_id": self.shift_id,
            "number": self.number,
            "business_date": self.business_date,
            "state": self.state,
            "currency": self.currency,
            "party_id": option_string(&self.party_id),
            "subtotal_minor": self.subtotal_minor,
            "tax_minor": self.tax_minor,
            "discount_minor": self.discount_minor,
            "total_minor": self.total_minor,
            "created_by": self.created_by,
            "created_at": self.created_at,
            "version": self.version,
        })
    }
}

impl PosLineRow {
    fn to_wire(&self) -> Value {
        json!({
            "id": self.id,
            "sale_id": self.sale_id,
            "fulfillment_id": self.fulfillment_id,
            "fulfillment_state": self.fulfillment_state,
            "product_id": self.product_id,
            "name": self.name,
            "quantity_milli": self.quantity_milli,
            "price_minor": self.price_minor,
            "discount_minor": self.discount_minor,
            "subtotal_minor": self.subtotal_minor,
            "tax_minor": self.tax_minor,
            "returned_milli": self.returned_milli,
            "refunded_minor": self.refunded_minor,
        })
    }
}

impl PosPaymentRow {
    fn to_wire(&self) -> Value {
        json!({
            "id": self.id,
            "sale_id": self.sale_id,
            "method": self.method,
            "state": self.state,
            "amount_minor": self.amount_minor,
            "tendered_minor": self.tendered_minor,
            "refunded_minor": self.refunded_minor,
            "reference": self.reference,
            "payer_email": option_string(&self.payer_email),
            "checkout_url": option_string(&self.checkout_url),
            "qr_data": option_string(&self.qr_data),
            "created_by": self.created_by,
            "created_at": self.created_at,
            "version": self.version,
            "provider_payment_confirmed": self.provider_confirmed,
        })
    }
}

impl PosDay {
    fn to_wire(&self) -> Value {
        json!({
            "businessDate": self.business_date,
            "state": self.state,
            "close": self.close.as_ref().map_or(Value::Null, PosDayCloseRow::to_wire),
        })
    }
}

impl PosWorkspace {
    pub fn to_wire(&self) -> Value {
        let mut object = Map::new();
        object.insert("businessDate".into(), json!(self.business_date));
        object.insert(
            "registers".into(),
            Value::Array(self.registers.iter().map(PosRegisterRow::to_wire).collect()),
        );
        object.insert(
            "settings".into(),
            self.settings
                .as_ref()
                .map_or(Value::Null, PosSettingsRow::to_wire),
        );
        object.insert(
            "shifts".into(),
            Value::Array(self.shifts.iter().map(PosShiftRow::to_wire).collect()),
        );
        object.insert(
            "cashMovements".into(),
            Value::Array(
                self.cash_movements
                    .iter()
                    .map(PosCashMovementRow::to_wire)
                    .collect(),
            ),
        );
        object.insert("cashSummary".into(), self.cash_summary.to_wire());
        object.insert("day".into(), self.day.to_wire());
        let sales = Value::Array(self.sales.iter().map(PosSaleRow::to_wire).collect());
        object.insert("sales".into(), sales.clone());
        if let Some(page) = &self.sales_page {
            object.insert(
                "salesPage".into(),
                json!({
                    "items": sales,
                    "previousCursor": page.previous_cursor,
                    "nextCursor": page.next_cursor,
                    "hasMore": page.has_more,
                }),
            );
        }
        object.insert(
            "sale".into(),
            self.sale.as_ref().map_or(Value::Null, PosSaleRow::to_wire),
        );
        object.insert(
            "lines".into(),
            Value::Array(self.lines.iter().map(PosLineRow::to_wire).collect()),
        );
        object.insert(
            "payments".into(),
            Value::Array(self.payments.iter().map(PosPaymentRow::to_wire).collect()),
        );
        object.insert(
            "permissions".into(),
            Value::Object(
                self.permissions
                    .iter()
                    .map(|(name, allowed)| ((*name).to_owned(), json!(allowed)))
                    .collect(),
            ),
        );
        object.insert(
            "entitlements".into(),
            json!({
                "packageEnforced": self.entitlements.package_enforced,
                "roomChargeEnabled": self.entitlements.room_charge_enabled,
            }),
        );
        object.insert("purchases".into(), self.entitlements.purchases());
        object.insert("userId".into(), json!(self.user_id));
        object.insert("companyId".into(), json!(self.company_id));
        object.insert(
            "branchId".into(),
            self.branch_id.clone().map_or(Value::Null, Value::String),
        );
        Value::Object(object)
    }
}

/// Compatibility civil-date helper for callers explicitly using Bangkok.
/// Native workspace and command paths resolve the Company timezone through
/// their repository, including daylight-saving changes.
pub fn business_date(now: TimestampMillis) -> String {
    const BANGKOK_OFFSET_MILLIS: i64 = 7 * 60 * 60 * 1_000;
    civil_date(
        now.get()
            .saturating_add(BANGKOK_OFFSET_MILLIS)
            .div_euclid(86_400_000),
    )
}

/// Howard Hinnant's civil-from-days algorithm, exact for the full `i64` day
/// range the read can receive.
fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}")
}

/// Full standalone front projection. The bounded accounting/day workspace
/// above keeps its original contract; front consumers use a distinct endpoint.
#[derive(Clone, Debug)]
pub struct PosFrontCatalogRow {
    pub schedule_json: String,
    pub product_id: String,
    pub barcode: Option<String>,
    pub category: String,
    pub kind: String,
    pub station: String,
    pub recipe_json: String,
    pub modifiers_json: String,
    pub tax_inclusive: bool,
    pub version: i64,
    pub image_id: Option<String>,
    pub register_ids: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct PosFrontOwnedSource {
    pub service_policy: Option<Value>,
    pub local_time: Option<crate::domain::schedule::PosMenuLocalTime>,
    pub catalog: Vec<PosFrontCatalogRow>,
    pub tables: Vec<Value>,
    pub kitchen: Vec<Value>,
    pub sales: Vec<Value>,
    pub sale: Option<Value>,
    pub lines: Vec<Value>,
    pub payments: Vec<Value>,
    pub refunds: Vec<Value>,
    pub receipt: Option<Value>,
    pub available_tender_methods: Vec<String>,
    pub register_hotels: Vec<Value>,
    pub accounting_ready: bool,
}

#[derive(Clone, Debug)]
pub struct PosFrontStockRow {
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub reserved_milli: i64,
    pub quarantined_milli: i64,
    pub available_milli: i64,
}

#[derive(Clone, Debug, Default)]
pub struct PosFrontExternalSources {
    pub products: Vec<Value>,
    pub warehouses: Vec<Value>,
    pub stock: Vec<PosFrontStockRow>,
    pub customers: Vec<Value>,
    pub currency: Option<String>,
    pub company_name: String,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PosFrontSetup {
    pub has_products: bool,
    pub accounting_ready: bool,
    pub blocked_registers: Vec<Value>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PosFrontWorkspace {
    pub hotel_links: Vec<Value>,
    pub currency: Option<String>,
    pub sales_page: Option<Value>,
    pub permissions: BTreeMap<&'static str, bool>,
    pub user_id: String,
    pub settings: Option<Value>,
    pub commerce: Option<Value>,
    pub available_tender_methods: Vec<String>,
    pub room_charge_enabled: bool,
    pub registers: Vec<Value>,
    pub products: Vec<Value>,
    pub warehouses: Vec<Value>,
    pub shifts: Vec<Value>,
    pub tables: Vec<Value>,
    pub sales: Vec<Value>,
    pub sale: Option<Value>,
    pub tax_document_invoice_id: Option<String>,
    pub lines: Vec<Value>,
    pub payments: Vec<Value>,
    pub transfer_evidence: Vec<Value>,
    pub room_charge: Option<Value>,
    pub room_charge_stays: Vec<Value>,
    pub kitchen: Vec<Value>,
    pub refunds: Vec<Value>,
    pub cash_movements: Vec<Value>,
    pub stock: Vec<Value>,
    pub jobs: Vec<Value>,
    pub reports: Vec<Value>,
    pub payment_mix: Vec<Value>,
    pub company_name: String,
    pub bank_transactions: Vec<Value>,
    pub customers: Vec<Value>,
    pub receipt: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub branches: Vec<Value>,
    pub day_closes: Vec<Value>,
    pub accounts: Vec<Value>,
    pub charts: Vec<Value>,
    pub bank_accounts: Vec<Value>,
    pub settlement_connection: Option<Value>,
    pub connection: Option<Value>,
    pub settlements: Vec<Value>,
    pub front_setup: PosFrontSetup,
    pub front_ready: bool,
    pub purchases: Value,
}

const FRONT_PRIVATE_KEYS: &[&str] = &[
    "accounts_json",
    "chart_id",
    "account_id",
    "bank_account",
    "journal_id",
    "finance_payment_id",
    "invoice_id",
    "debit_account_id",
    "credit_account_id",
    "tax_account_id",
    "provider_id",
    "provider_customer_id",
    "provider_payment_intent",
    "provider_received_at",
    "secret_json",
    "payload_json",
    "recipe_json",
    "cost_minor",
    "cost_price",
    "unit_cost_minor",
    "fulfillment_cost",
    "margin_minor",
    "gross_profit_minor",
    "source_key",
    "external_id",
    "bank_transaction_id",
    "returned_cost_minor",
    "stripe_account",
];

fn front_public_value(mut value: Value) -> Result<Value, BusinessError> {
    match &mut value {
        Value::Object(map) => {
            map.retain(|key, _| !FRONT_PRIVATE_KEYS.contains(&key.as_str()));
            for (key, child) in map.iter_mut() {
                if key == "modifiers_json" {
                    let raw = child.as_str().ok_or_else(source_invalid)?;
                    let mut options: Value =
                        serde_json::from_str(raw).map_err(|_| source_invalid())?;
                    strip_option_ingredients(&mut options);
                    *child = Value::String(
                        serde_json::to_string(&options).map_err(|_| source_invalid())?,
                    );
                } else {
                    *child = front_public_value(std::mem::take(child))?;
                }
            }
        }
        Value::Array(rows) => {
            for row in rows {
                *row = front_public_value(std::mem::take(row))?;
            }
        }
        Value::Number(number)
            if number
                .as_i64()
                .is_none_or(|n| !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&n)) =>
        {
            return Err(source_invalid());
        }
        _ => {}
    }
    Ok(value)
}
fn strip_option_ingredients(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.retain(|key, _| {
                key != "ingredients" && key != "replacesProductIds" && !FRONT_PRIVATE_KEYS.contains(&key.as_str())
            });
            for child in map.values_mut() {
                strip_option_ingredients(child);
            }
        }
        Value::Array(rows) => {
            for child in rows {
                strip_option_ingredients(child);
            }
        }
        _ => {}
    }
}
fn front_rows(rows: Vec<Value>, maximum: usize) -> Result<Vec<Value>, BusinessError> {
    if rows.len() > maximum || rows.iter().any(|row| !row.is_object()) {
        return Err(limit_exceeded());
    }
    rows.into_iter().map(front_public_value).collect()
}
fn front_recipe_parts(catalog: &PosFrontCatalogRow) -> Result<Vec<(String, i64)>, BusinessError> {
    if catalog.kind == "service" {
        return Ok(Vec::new());
    }
    if catalog.kind == "stock" {
        return Ok(vec![(catalog.product_id.clone(), 1000)]);
    }
    let recipe: Value = serde_json::from_str(&catalog.recipe_json).map_err(|_| source_invalid())?;
    let parts = recipe.as_array().ok_or_else(source_invalid)?;
    if parts.is_empty() || parts.len() > 50 {
        return Err(source_invalid());
    }
    let mut totals = BTreeMap::<String, i64>::new();
    for part in parts {
        let id = part
            .get("productId")
            .and_then(Value::as_str)
            .ok_or_else(source_invalid)?;
        let quantity = part
            .get("quantityMilli")
            .and_then(Value::as_i64)
            .filter(|n| *n > 0)
            .ok_or_else(source_invalid)?;
        let conversion = part
            .get("conversionMicros")
            .and_then(Value::as_i64)
            .unwrap_or(1_000_000);
        if conversion <= 0 {
            return Err(source_invalid());
        }
        let converted = (i128::from(quantity) * i128::from(conversion) + 500_000) / 1_000_000;
        let converted = i64::try_from(converted)
            .ok()
            .filter(|n| *n > 0 && *n <= MAX_SAFE_INTEGER)
            .ok_or_else(source_invalid)?;
        let total = totals.entry(id.to_owned()).or_default();
        *total = total
            .checked_add(converted)
            .filter(|n| *n <= MAX_SAFE_INTEGER)
            .ok_or_else(source_invalid)?;
    }
    Ok(totals.into_iter().collect())
}

fn front_blocked(rows: &[Value], business_date: &str) -> Vec<Value> {
    rows.iter()
        .filter(|row| {
            row.get("hotel_state")
                .and_then(Value::as_str)
                .is_some_and(|state| {
                    state != "open"
                        || row.get("business_date").and_then(Value::as_str)
                            != Some(business_date)
                })
        })
        .cloned()
        .collect()
}

pub fn assemble_front(
    core: PosWorkspace,
    mut owned: PosFrontOwnedSource,
    sources: PosFrontExternalSources,
) -> Result<PosFrontWorkspace, BusinessError> {
    if owned.catalog.len() > 1000
        || sources.products.len() > 1000
        || sources.warehouses.len() > 1000
        || sources.stock.len() > 1000
        || sources.customers.len() > 100
    {
        return Err(limit_exceeded());
    }
    let company = &core.company_id;
    if sources
        .products
        .iter()
        .chain(&sources.warehouses)
        .any(|row| row.get("company_id").and_then(Value::as_str) != Some(company.as_str()))
    {
        return Err(source_invalid());
    }
    let stock: BTreeMap<_, _> = sources
        .stock
        .iter()
        .map(|row| {
            (
                (row.warehouse_id.as_str(), row.product_id.as_str()),
                row.available_milli,
            )
        })
        .collect();
    let profiles = crate::domain::schedule::parse_menu_schedule_profiles(
        core.settings
            .as_ref()
            .map(|s| s.catalogue_schedules_json.as_str())
            .unwrap_or("{}"),
    )?;
    let bill_charge=owned.sale.as_ref().and_then(|sale|sale["service_charge_json"].as_str()).map(serde_json::from_str::<Value>).transpose().map_err(|_|source_invalid())?;
    let selected_policy=if owned.sale.is_some(){bill_charge.as_ref().and_then(|c|c.get("policy"))}else{owned.service_policy.as_ref()};
    let substitution_fee=selected_policy.filter(|p|p["substitutionsEnabled"]==true).and_then(|p|p["substitutionPriceMinor"].as_i64());
    let mut products = Vec::new();
    for mut product in sources.products {
        let id = product
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(source_invalid)?;
        let Some(catalog) = owned.catalog.iter().find(|row| row.product_id == id) else {
            return Err(source_invalid());
        };
        let schedule = crate::domain::schedule::PosMenuSchedule::parse(&catalog.schedule_json)?;
        let scheduled = schedule.availability(&profiles, owned.local_time)?;
        let parts = front_recipe_parts(catalog)?;
        let mut availability = BTreeMap::new();
        for register in core
            .registers
            .iter()
            .filter(|r| r.active && catalog.register_ids.contains(&r.id))
        {
            let amount = if parts.is_empty() {
                999_999_999
            } else {
                parts
                    .iter()
                    .map(|(id, quantity)| {
                        let available = *stock
                            .get(&(register.warehouse_id.as_str(), id.as_str()))
                            .unwrap_or(&0);
                        i64::try_from(i128::from(available.max(0)) * 1000 / i128::from(*quantity))
                            .unwrap_or(MAX_SAFE_INTEGER)
                    })
                    .min()
                    .unwrap_or(0)
            };
            availability.insert(
                register.id.clone(),
                if scheduled.available { amount } else { 0 },
            );
        }
        let map = product.as_object_mut().ok_or_else(source_invalid)?;
        map.insert("schedule_json".into(), json!(catalog.schedule_json));
        map.insert("schedule_available".into(), json!(scheduled.available));
        map.insert("availability_reason".into(), json!(scheduled.reason));
        map.insert("demo_default".into(), json!(scheduled.demo_default));
        map.insert(
            "schedule_provenance_json".into(),
            json!(serde_json::to_string(&scheduled.provenance).map_err(|_| source_invalid())?),
        );
        map.insert("barcode".into(), json!(catalog.barcode));
        map.insert("category".into(), json!(catalog.category));
        map.insert("kind".into(), json!(catalog.kind));
        map.insert("station".into(), json!(catalog.station));
        map.insert("modifiers_json".into(), json!(crate::domain::options::public_modifier_policy(&catalog.modifiers_json,substitution_fee)?));
        map.insert("tax_inclusive".into(), json!(catalog.tax_inclusive));
        map.insert("catalog_version".into(), json!(catalog.version));
        map.insert("enabled".into(), json!(true));
        map.insert("image_id".into(), json!(catalog.image_id));
        map.insert(
            "register_ids_json".into(),
            json!(serde_json::to_string(&catalog.register_ids).map_err(|_| source_invalid())?),
        );
        map.insert(
            "availability_json".into(),
            json!(serde_json::to_string(&availability).map_err(|_| source_invalid())?),
        );
        products.push(front_public_value(product)?);
    }
    let wire = core.to_wire();
    let rows = |key: &str| -> Result<Vec<Value>, BusinessError> {
        wire.get(key)
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(source_invalid)
    };
    let settings = core
        .settings
        .as_ref()
        .map(|s| json!({"enabled":s.enabled,"currency":s.currency,"timezone":s.timezone,"servicePolicy":owned.service_policy}));
    let has_products = !products.is_empty();
    let blocked = front_blocked(&owned.register_hotels, &core.business_date);
    let front_ready = core.settings.as_ref().is_some_and(|s| s.enabled)
        && owned.accounting_ready
        && core.registers.iter().any(|r| r.active)
        && owned.register_hotels.len() > blocked.len()
        && has_products;
    let currency = core
        .settings
        .as_ref()
        .map(|s| s.currency.clone())
        .or(sources.currency);
    let invoice = owned
        .sale
        .as_ref()
        .filter(|s| s.get("state").and_then(Value::as_str) == Some("completed"))
        .and_then(|s| s.get("invoice_id"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let permissions = ["pos.read", "pos.sell", "pos.kitchen", "pos.approve"]
        .into_iter()
        .map(|p| (p, *core.permissions.get(p).unwrap_or(&false)))
        .collect();
    let purchases = wire.get("purchases").cloned().unwrap_or(Value::Null);
    if !core.entitlements.kitchen_history {
        owned.kitchen.clear();
    }
    Ok(PosFrontWorkspace {
        hotel_links:vec![],currency,sales_page:None,permissions,user_id:core.user_id.clone(),settings,commerce:None,
        available_tender_methods:owned.available_tender_methods,room_charge_enabled:false,
        registers:front_rows(rows("registers")?,MAX_REGISTERS)?,products,warehouses:front_rows(sources.warehouses,1000)?,
        shifts:front_rows(rows("shifts")?,MAX_SHIFTS)?,tables:front_rows(owned.tables,1000)?,sales:front_rows(owned.sales,MAX_SALES)?,
        sale:owned.sale.map(front_public_value).transpose()?,tax_document_invoice_id:invoice,
        lines:front_rows(owned.lines,MAX_LINES)?,payments:front_rows(owned.payments,MAX_PAYMENTS)?,transfer_evidence:vec![],room_charge:None,room_charge_stays:vec![],
        kitchen:front_rows(owned.kitchen,1000)?,refunds:front_rows(owned.refunds,100)?,cash_movements:front_rows(rows("cashMovements")?,MAX_CASH_MOVEMENTS)?,
        stock:sources.stock.iter().map(|s|json!({"warehouse_id":s.warehouse_id,"product_id":s.product_id,"quantity_milli":s.quantity_milli,"reserved_milli":s.reserved_milli,"quarantined_milli":s.quarantined_milli,"available_milli":s.available_milli,"quality_held":s.quarantined_milli>0})).collect(),
        jobs:vec![],reports:vec![],payment_mix:vec![],company_name:sources.company_name,bank_transactions:vec![],customers:front_rows(sources.customers,100)?,
        receipt:owned.receipt.map(front_public_value).transpose()?,company_id:core.company_id,branch_id:core.branch_id,branches:vec![],day_closes:vec![],accounts:vec![],charts:vec![],bank_accounts:vec![],settlement_connection:None,connection:None,settlements:vec![],
        front_setup:PosFrontSetup {has_products,accounting_ready:owned.accounting_ready,blocked_registers:front_rows(blocked,1000)?},front_ready,purchases,
    })
}

/// Configuration-only projection, separate from the front's redacted payload.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PosCatalogueSettings {
    pub company_id: String,
    pub user_id: String,
    pub currency: String,
    pub timezone: String,
    pub settings_version: i64,
    pub products: Vec<Value>,
    pub registers: Vec<Value>,
}
pub struct PosCatalogueSettingsOwned {
    pub settings: Option<PosSettingsRow>,
    pub registers: Vec<PosRegisterRow>,
    pub catalogue: Vec<Value>,
}
pub fn assemble_catalogue_settings(
    company_id: &str,
    user_id: &str,
    owned: PosCatalogueSettingsOwned,
    products: Vec<Value>,
) -> Result<PosCatalogueSettings, BusinessError> {
    if products.len() > 1000
        || owned.catalogue.len() > 1000
        || owned.registers.len() > MAX_REGISTERS
    {
        return Err(limit_exceeded());
    }
    let settings = owned.settings.ok_or_else(|| {
        BusinessError::invalid(
            "POS_SETUP_REQUIRED",
            "Configure the Company POS before editing menus.",
        )
    })?;
    if !valid_settings(&settings) {
        return Err(source_invalid());
    }
    let catalogue: BTreeMap<_, _> = owned
        .catalogue
        .iter()
        .map(|row| {
            Ok((
                row.get("product_id")
                    .and_then(Value::as_str)
                    .ok_or_else(source_invalid)?,
                row,
            ))
        })
        .collect::<Result<_, BusinessError>>()?;
    let mut projected = Vec::new();
    for product in products {
        if product.get("company_id").and_then(Value::as_str) != Some(company_id) {
            return Err(source_invalid());
        }
        let mut map = product.as_object().cloned().ok_or_else(source_invalid)?;
        let id = map
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(source_invalid)?
            .to_owned();
        let row = catalogue.get(id.as_str());
        for (key, default) in [
            ("barcode", json!(null)),
            ("category", json!("")),
            ("kind", json!("stock")),
            ("station", json!("Kitchen")),
            ("recipe_json", json!("[]")),
            ("modifiers_json", json!("[]")),
            ("tax_inclusive", json!(false)),
            ("enabled", json!(false)),
            ("image_id", json!(null)),
            ("schedule_json", json!("{}")),
            ("register_ids_json", json!("[]")),
        ] {
            map.insert(
                key.into(),
                row.and_then(|r| r.get(key)).cloned().unwrap_or(default),
            );
        }
        map.insert(
            "catalog_version".into(),
            row.and_then(|r| r.get("version"))
                .cloned()
                .unwrap_or(json!(0)),
        );
        map.insert("configured".into(), json!(row.is_some()));
        projected.push(Value::Object(map));
    }
    Ok(PosCatalogueSettings {
        company_id: company_id.into(),
        user_id: user_id.into(),
        currency: settings.currency,
        timezone: settings.timezone,
        settings_version: settings.version,
        products: projected,
        registers: owned
            .registers
            .iter()
            .map(PosRegisterRow::to_wire)
            .collect(),
    })
}

/// Full settings/report contract. Empty daily-operation fields are deliberately
/// unqueried on these tabs, matching tab-specific workspace semantics.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PosBackofficeWorkspace {
    pub hotel_links: Vec<Value>,
    pub currency: Option<String>,
    pub sales_page: Option<Value>,
    pub permissions: BTreeMap<&'static str, bool>,
    pub user_id: String,
    pub settings: Option<Value>,
    pub commerce: Option<Value>,
    pub available_tender_methods: Vec<String>,
    pub room_charge_enabled: bool,
    pub registers: Vec<Value>,
    pub products: Vec<Value>,
    pub warehouses: Vec<Value>,
    pub shifts: Vec<Value>,
    pub tables: Vec<Value>,
    pub sales: Vec<Value>,
    pub sale: Option<Value>,
    pub tax_document_invoice_id: Option<String>,
    pub lines: Vec<Value>,
    pub payments: Vec<Value>,
    pub transfer_evidence: Vec<Value>,
    pub room_charge: Option<Value>,
    pub room_charge_stays: Vec<Value>,
    pub kitchen: Vec<Value>,
    pub refunds: Vec<Value>,
    pub cash_movements: Vec<Value>,
    pub stock: Vec<Value>,
    pub jobs: Vec<Value>,
    pub reports: Vec<Value>,
    pub payment_mix: Vec<Value>,
    pub company_name: String,
    pub bank_transactions: Vec<Value>,
    pub customers: Vec<Value>,
    pub receipt: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub branches: Vec<Value>,
    pub day_closes: Vec<Value>,
    pub accounts: Vec<Value>,
    pub charts: Vec<Value>,
    pub bank_accounts: Vec<Value>,
    pub settlement_connection: Option<Value>,
    pub connection: Option<Value>,
    pub settlements: Vec<Value>,
    pub front_setup: Option<PosFrontSetup>,
    pub front_ready: Option<bool>,
    pub purchases: Value,
}

#[derive(Default)]
pub struct PosBackofficeOwnedSource {
    pub transfer_evidence: Vec<Value>,
    pub sale: Option<Value>,
    pub lines: Vec<Value>,
    pub payments: Vec<Value>,
    pub refunds: Vec<Value>,
    pub receipt: Option<Value>,
    pub settings: Option<Value>,
    pub registers: Vec<Value>,
    pub catalogue: Vec<Value>,
    pub tables: Vec<Value>,
    pub jobs: Vec<Value>,
    pub reports: Vec<Value>,
    pub payment_mix: Vec<Value>,
    pub day_closes: Vec<Value>,
    pub connection: Option<Value>,
    pub settlement_connection: Option<Value>,
    pub settlements: Vec<Value>,
}
#[derive(Default)]
pub struct PosBackofficeExternalSources {
    pub products: Vec<Value>,
    pub warehouses: Vec<Value>,
    pub stock: Vec<Value>,
    pub hotel_links: Vec<Value>,
    pub branches: Vec<Value>,
    pub accounts: Vec<Value>,
    pub charts: Vec<Value>,
    pub bank_accounts: Vec<Value>,
    pub bank_transactions: Vec<Value>,
    pub commerce: Option<Value>,
    pub currency: Option<String>,
    pub company_name: String,
}
fn valid_backoffice_value(value: &Value) -> bool {
    match value {
        Value::Number(n) => n
            .as_i64()
            .is_some_and(|n| (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&n)),
        Value::Array(rows) => rows.len() <= 1000 && rows.iter().all(valid_backoffice_value),
        Value::Object(map) => map.iter().all(|(key, value)| {
            !matches!(
                key.as_str(),
                "secret_json"
                    | "payload_json"
                    | "details_json"
                    | "access_token"
                    | "refresh_token"
                    | "client_secret"
            ) && valid_backoffice_value(value)
        }),
        _ => true,
    }
}
fn backoffice_rows(rows: Vec<Value>) -> Result<Vec<Value>, BusinessError> {
    if rows.len() > 1000 {
        return Err(limit_exceeded());
    }
    if rows
        .iter()
        .any(|r| !r.is_object() || !valid_backoffice_value(r))
    {
        return Err(source_invalid());
    }
    Ok(rows)
}
pub fn assemble_backoffice(
    actor: &PosReadActor,
    tab: PosWorkspaceTab,
    mut owned: PosBackofficeOwnedSource,
    mut sources: PosBackofficeExternalSources,
    purchases: Value,
    finance_mode: bool,
) -> Result<PosBackofficeWorkspace, BusinessError> {
    let report = tab == PosWorkspaceTab::Reports;
    if owned.catalogue.len() > 1000 {
        return Err(limit_exceeded());
    }
    if !matches!(tab, PosWorkspaceTab::Settings | PosWorkspaceTab::Reports) {
        return Err(request_invalid());
    }
    if actor.department_id.is_some() {
        return Err(branch_required());
    }
    let accounting = actor.has("pos.accounting.prepare") || actor.has("pos.accounting.approve");
    let configure = actor.has("pos.configure");
    let reports = actor.has("pos.reports") || (finance_mode && actor.has("finance.read"));
    if (report && !reports)
        || (!report
            && !configure
            && !accounting
            && !actor.has("pos.payments.configure")
            && !(finance_mode && actor.has("finance.read")))
    {
        return Err(permission_required());
    }
    if sources.company_name.is_empty() {
        return Err(source_invalid());
    }
    if sources
        .products
        .iter()
        .chain(&sources.warehouses)
        .any(|r| r["company_id"].as_str() != Some(actor.company_id.as_str()))
    {
        return Err(source_invalid());
    }
    if let Some(settings) = owned.settings.as_mut() {
        if !accounting
            && let Some(raw) = settings["service_policy_json"].as_str()
        {
            let policy = crate::domain::service_policy::PosServicePolicy::parse(raw)?;
            settings["service_policy_json"] =
                Value::String(policy.public_value()?.to_string());
        }
        if !accounting && !reports {
            settings
                .as_object_mut()
                .ok_or_else(source_invalid)?
                .remove("accounts_json");
        }
    }
    // Labels and posting configuration are only for accounting duties. A
    // configurator can still manage operational settings without Finance grants.
    if !accounting {
        sources.accounts.clear();
        sources.charts.clear();
        sources.bank_accounts.clear();
        sources.commerce = None;
    }
    if report {
        sources.products.clear();
        sources.stock.clear();
        owned.tables.clear();
    }
    let catalogue: BTreeMap<_, _> = owned
        .catalogue
        .iter()
        .map(|r| Ok((r["product_id"].as_str().ok_or_else(source_invalid)?, r)))
        .collect::<Result<_, BusinessError>>()?;
    let mut products = Vec::new();
    for mut product in sources.products {
        let map = product.as_object_mut().ok_or_else(source_invalid)?;
        let id = map
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(source_invalid)?
            .to_owned();
        let row = catalogue.get(id.as_str());
        for (key, default) in [
            ("barcode", Value::Null),
            ("category", json!("")),
            ("kind", json!("stock")),
            ("station", json!("Kitchen")),
            ("recipe_json", json!("[]")),
            ("modifiers_json", json!("[]")),
            ("tax_inclusive", json!(false)),
            ("enabled", json!(false)),
            ("image_id", Value::Null),
            ("schedule_json", json!("{}")),
            ("register_ids_json", json!("[]")),
        ] {
            map.insert(
                key.into(),
                row.and_then(|r| r.get(key)).cloned().unwrap_or(default),
            );
        }
        map.insert(
            "catalog_version".into(),
            row.and_then(|r| r.get("version"))
                .cloned()
                .unwrap_or(json!(0)),
        );
        map.insert("configured".into(), json!(row.is_some()));
        if !configure {
            product = front_public_value(product)?;
        }
        products.push(product);
    }
    let selected = owned.sale.as_ref();
    let invoice = selected
        .filter(|sale| sale["state"] == "completed")
        .and_then(|sale| sale.get("invoice_id"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let public_rows = |rows: Vec<Value>| -> Result<Vec<Value>, BusinessError> {
        backoffice_rows(
            rows.into_iter()
                .map(front_public_value)
                .collect::<Result<Vec<_>, _>>()?,
        )
    };
    let sale = owned
        .sale
        .map(|mut sale| {
            if !accounting && !reports {
                sale = front_public_value(sale)?;
            }
            Ok::<_, BusinessError>(sale)
        })
        .transpose()?;
    let settings = owned.settings;
    let currency = settings
        .as_ref()
        .and_then(|s| s["currency"].as_str())
        .map(str::to_owned)
        .or(sources.currency);
    let result = PosBackofficeWorkspace {
        hotel_links: backoffice_rows(sources.hotel_links)?,
        currency,
        sales_page: None,
        permissions: actor.permissions(),
        user_id: actor.user_id.clone(),
        settings,
        commerce: sources.commerce,
        available_tender_methods: vec![],
        room_charge_enabled: false,
        registers: backoffice_rows(owned.registers)?,
        products: backoffice_rows(products)?,
        warehouses: backoffice_rows(sources.warehouses)?,
        shifts: vec![],
        tables: backoffice_rows(owned.tables)?,
        sales: vec![],
        sale,
        tax_document_invoice_id: invoice,
        lines: public_rows(owned.lines)?,
        payments: public_rows(owned.payments)?,
        transfer_evidence: if actor.has("finance.approve") {
            backoffice_rows(owned.transfer_evidence)?
        } else {
            vec![]
        },
        room_charge: None,
        room_charge_stays: vec![],
        kitchen: vec![],
        refunds: public_rows(owned.refunds)?,
        cash_movements: vec![],
        stock: backoffice_rows(sources.stock)?,
        jobs: backoffice_rows(owned.jobs)?,
        reports: backoffice_rows(owned.reports)?,
        payment_mix: backoffice_rows(owned.payment_mix)?,
        company_name: sources.company_name,
        bank_transactions: backoffice_rows(sources.bank_transactions)?,
        customers: vec![],
        receipt: owned.receipt.map(front_public_value).transpose()?,
        company_id: actor.company_id.as_str().into(),
        branch_id: actor.branch_id.as_ref().map(|b| b.as_str().into()),
        branches: backoffice_rows(sources.branches)?,
        day_closes: backoffice_rows(owned.day_closes)?,
        accounts: backoffice_rows(sources.accounts)?,
        charts: backoffice_rows(sources.charts)?,
        bank_accounts: backoffice_rows(sources.bank_accounts)?,
        settlement_connection: owned.settlement_connection,
        connection: owned.connection,
        settlements: backoffice_rows(owned.settlements)?,
        front_setup: None,
        front_ready: None,
        purchases,
    };
    if !valid_backoffice_value(&serde_json::to_value(&result).map_err(|_| source_invalid())?) {
        return Err(source_invalid());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::front_blocked;
    use serde_json::json;

    #[test]
    fn blocked_only_when_hotel_linked_and_day_not_open() {
        let rows = vec![
            json!({"register_id":"r1","hotel_state":"setup","business_date":"2026-12-21"}),
            json!({"register_id":"r2","hotel_state":"open","business_date":"2026-12-20"}),
            json!({"register_id":"r3","hotel_state":"open","business_date":"2026-12-21"}),
            json!({"register_id":"r4","hotel_state":null,"business_date":null}),
        ];
        let blocked = front_blocked(&rows, "2026-12-21");
        assert_eq!(blocked.len(), 2);
        assert_eq!(blocked[0]["register_id"], "r1");
        assert_eq!(blocked[1]["register_id"], "r2");
    }

    #[test]
    fn blocked_empty_when_no_hotel_rows() {
        assert!(front_blocked(&[], "2026-12-21").is_empty());
        let rows = vec![json!({"register_id":"r1","hotel_state":null,"business_date":null})];
        assert!(front_blocked(&rows, "2026-12-21").is_empty());
    }
}
