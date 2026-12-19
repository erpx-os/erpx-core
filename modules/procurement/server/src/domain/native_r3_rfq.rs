//! Pure domain for the native R3 RFQ workspace/detail owner slice and the
//! RFQ create/act write commands.
//!
//! The Account session, current Company scope, purchased-package admission and
//! the serializable caller-owned Holding unit remain composition facts. This
//! module states the owner permission gates, the pure row projections, the
//! retained create/action input bounds and the pure demand/offer planning the
//! application applies before its SQLx writes. Cross-owner source derivation
//! (Records quotation source, Files evidence binding, Collaboration
//! notification) stays behind composition staging hooks; nothing here invents
//! an owner write or grants authority.
use crate::domain::supplier_bill_command::{decimal_to_minor, line_amounts, quantity_milli};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One row from the retained owner reads. The adapter maps every selected
/// column with `to_jsonb`; the domain never invents or reshapes a field.
pub type Row = Value;

/// Account-derived facts for the selected work context. Composition builds
/// this from the current assignment; nothing is accepted from the request.
#[derive(Clone, Debug)]
pub struct RfqActor {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: CompanyId,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub revision: i64,
    pub assignment_version: i64,
    pub permissions: Vec<String>,
    pub expires_at: i64,
}

impl RfqActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn same_person(&self, user_id: &str) -> bool {
        // Merged-person aliases are not carried on the native actor; only
        // direct user-id equality is proven here (same caveat as the
        // supplier-bill actor).
        self.user_id == user_id
    }

    fn require(&self, permission: &str, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.has(permission) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        if self.expires_at <= now.get() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "WORK_CONTEXT_EXPIRED",
                "The selected work context expired. Refresh the page and retry.",
            ));
        }
        Ok(())
    }

    pub fn can_purchase(&self) -> bool {
        self.has("commerce.purchase")
    }

    pub fn can_approve(&self) -> bool {
        self.has("commerce.approve")
    }

    /// Retained `commerce.read` gate for the workspace/detail reads.
    pub fn require_read(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require("commerce.read", now)
    }

    /// Retained `commerce.purchase` gate for RFQ commands.
    pub fn require_purchase(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require("commerce.purchase", now)
    }

    /// Retained `commerce.approve` gate for approve/return/approved-cancel.
    pub fn require_approve(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require("commerce.approve", now)
    }
}

pub const OPERATION_CREATE: &str = "procurement.rfq.create";
pub const MAX_SAFE: i64 = 9_007_199_254_740_991;

pub fn operation_for_action(action: &str) -> String {
    format!("procurement.rfq.{action}")
}

fn invalid_input() -> BusinessError {
    BusinessError::invalid(
        "PROCUREMENT_RFQ_INPUT_INVALID",
        "Use one bounded Procurement quotation request.",
    )
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn idempotency_conflict() -> BusinessError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

pub fn invalid_receipt() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMAND_RECEIPT_INVALID",
        "The Procurement command acknowledgement could not be read back.",
    )
}

pub fn incomplete_receipt() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMAND_RECEIPT_INCOMPLETE",
        "The Procurement command acknowledgement is incomplete.",
    )
}

/// Write-time guard miss (retained assertion failure): the guarded row
/// changed under the command, so the caller discards the whole unit.
pub fn rfq_changed() -> BusinessError {
    conflict("RFQ_CHANGED", "The quotation request changed. Refresh and review again.")
}

/// UTC calendar date (`YYYY-MM-DD`) for an epoch-millis instant, for the
/// retained `today()` offer-expiry comparisons.
pub fn today(now: TimestampMillis) -> String {
    let days = now.get().div_euclid(86_400_000);
    // Civil-from-days (Howard Hinnant's algorithm), proleptic Gregorian.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}")
}

fn text(value: &Value) -> Result<String, BusinessError> {
    let raw = value.as_str().ok_or_else(invalid_input)?;
    let trimmed = raw.trim();
    if !(3..=2000).contains(&trimmed.chars().count()) {
        return Err(invalid_input());
    }
    Ok(trimmed.to_owned())
}

fn non_empty(value: &Value) -> Result<String, BusinessError> {
    let raw = value.as_str().ok_or_else(invalid_input)?;
    if raw.is_empty() {
        return Err(invalid_input());
    }
    Ok(raw.to_owned())
}

fn valid_quantity_shape(value: &str) -> bool {
    // Retained zod quantity: ^\d{1,12}(\.\d{1,3})?$
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    !head.is_empty()
        && head.chars().count() <= 12
        && head.bytes().all(|b| b.is_ascii_digit())
        && tail.is_none_or(|fraction| {
            !fraction.is_empty()
                && fraction.chars().count() <= 3
                && fraction.bytes().all(|b| b.is_ascii_digit())
        })
}

fn valid_amount_shape(value: &str) -> bool {
    // Retained zod amount: ^\d{1,12}(\.\d{1,2})?$
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    !head.is_empty()
        && head.chars().count() <= 12
        && head.bytes().all(|b| b.is_ascii_digit())
        && tail.is_none_or(|fraction| {
            !fraction.is_empty()
                && fraction.chars().count() <= 2
                && fraction.bytes().all(|b| b.is_ascii_digit())
        })
}

fn quantity_text(value: &Value) -> Result<String, BusinessError> {
    let raw = value.as_str().ok_or_else(invalid_input)?;
    if !valid_quantity_shape(raw) {
        return Err(invalid_input());
    }
    Ok(raw.to_owned())
}

fn iso_date(value: &Value) -> Result<String, BusinessError> {
    let raw = value.as_str().ok_or_else(invalid_input)?;
    if !crate::domain::valid_date(raw) {
        return Err(invalid_input());
    }
    Ok(raw.to_owned())
}

fn positive_version(value: &Value) -> Result<i64, BusinessError> {
    let number = value.as_i64().ok_or_else(invalid_input)?;
    if number <= 0 || value.as_f64().is_none_or(|f| f.fract() != 0.0) {
        return Err(invalid_input());
    }
    Ok(number)
}

/// Retained `rfqCreateSchema` line bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCreateLineInput {
    pub request_item_ordinal: Option<i64>,
    pub request_quantity: Option<String>,
    pub request_unit: Option<String>,
    pub request_units_per_product_unit: Option<String>,
    pub product_id: String,
    pub quantity: String,
}

/// Retained `rfqCreateSchema`, parsed from the JSON body (unknown keys are
/// stripped, exactly like the zod default).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCreateCommand {
    pub request_id: Option<String>,
    pub request_version: Option<i64>,
    pub title: String,
    pub warehouse_id: String,
    pub needed_date: String,
    pub demand_evidence: String,
    pub lines: Vec<RfqCreateLineInput>,
}

impl RfqCreateCommand {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let object = value.as_object().ok_or_else(invalid_input)?;
        let request_id = match object.get("requestId") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(non_empty(raw)?),
        };
        let request_version = match object.get("requestVersion") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(positive_version(raw)?),
        };
        let lines_raw = object
            .get("lines")
            .and_then(Value::as_array)
            .ok_or_else(invalid_input)?;
        if !(1..=20).contains(&lines_raw.len()) {
            return Err(invalid_input());
        }
        let mut lines = Vec::with_capacity(lines_raw.len());
        for raw in lines_raw {
            let line = raw.as_object().ok_or_else(invalid_input)?;
            let request_item_ordinal = match line.get("requestItemOrdinal") {
                None | Some(Value::Null) => None,
                Some(item) => {
                    let ordinal = item.as_i64().ok_or_else(invalid_input)?;
                    if ordinal < 0 {
                        return Err(invalid_input());
                    }
                    Some(ordinal)
                }
            };
            let request_unit = match line.get("requestUnit") {
                None | Some(Value::Null) => None,
                Some(item) => {
                    let unit = item.as_str().ok_or_else(invalid_input)?.trim();
                    if unit.is_empty() || unit.chars().count() > 30 {
                        return Err(invalid_input());
                    }
                    Some(unit.to_owned())
                }
            };
            lines.push(RfqCreateLineInput {
                request_item_ordinal,
                request_quantity: match line.get("requestQuantity") {
                    None | Some(Value::Null) => None,
                    Some(item) => Some(quantity_text(item)?),
                },
                request_unit,
                request_units_per_product_unit: match line.get("requestUnitsPerProductUnit") {
                    None | Some(Value::Null) => None,
                    Some(item) => Some(quantity_text(item)?),
                },
                product_id: non_empty(line.get("productId").ok_or_else(invalid_input)?)?,
                quantity: quantity_text(line.get("quantity").ok_or_else(invalid_input)?)?,
            });
        }
        Ok(Self {
            request_id,
            request_version,
            title: text(object.get("title").ok_or_else(invalid_input)?)?,
            warehouse_id: non_empty(object.get("warehouseId").ok_or_else(invalid_input)?)?,
            needed_date: iso_date(object.get("neededDate").ok_or_else(invalid_input)?)?,
            demand_evidence: text(object.get("demandEvidence").ok_or_else(invalid_input)?)?,
            lines,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqOfferLineInput {
    pub line_id: String,
    pub price: String,
    pub tax_bps: i64,
}

/// Retained `rfqActionSchema` offer branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqOfferCommand {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub supplier_id: String,
    pub reference: String,
    pub evidence: String,
    pub arrival_date: String,
    pub valid_until: String,
    pub lines: Vec<RfqOfferLineInput>,
}

/// Retained `rfqActionSchema` transition branch (submit/approve/return/cancel).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqTransitionCommand {
    pub action: String,
    pub expected_version: i64,
    pub offer_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RfqActionCommand {
    Offer(RfqOfferCommand),
    Transition(RfqTransitionCommand),
}

impl RfqActionCommand {
    pub fn action(&self) -> &str {
        match self {
            Self::Offer(_) => "offer",
            Self::Transition(transition) => &transition.action,
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Offer(offer) => offer.expected_version,
            Self::Transition(transition) => transition.expected_version,
        }
    }

    /// Retained `rfqActionSchema` parse, discriminated on `action`.
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let object = value.as_object().ok_or_else(invalid_input)?;
        let action = object
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(invalid_input)?;
        let expected_version =
            positive_version(object.get("expectedVersion").ok_or_else(invalid_input)?)?;
        match action {
            "offer" => {
                let attachment_set_ids = match object.get("attachmentSetIds") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Array(items)) if items.len() <= 10 => items
                        .iter()
                        .map(non_empty)
                        .collect::<Result<Vec<_>, _>>()?,
                    _ => return Err(invalid_input()),
                };
                let lines_raw = object
                    .get("lines")
                    .and_then(Value::as_array)
                    .ok_or_else(invalid_input)?;
                if !(1..=20).contains(&lines_raw.len()) {
                    return Err(invalid_input());
                }
                let mut lines = Vec::with_capacity(lines_raw.len());
                for raw in lines_raw {
                    let line = raw.as_object().ok_or_else(invalid_input)?;
                    let price = line.get("price").ok_or_else(invalid_input)?;
                    let price = price.as_str().ok_or_else(invalid_input)?;
                    if !valid_amount_shape(price) {
                        return Err(invalid_input());
                    }
                    let tax_bps =
                        line.get("taxBps").and_then(Value::as_i64).ok_or_else(invalid_input)?;
                    if !(0..=10_000).contains(&tax_bps) {
                        return Err(invalid_input());
                    }
                    lines.push(RfqOfferLineInput {
                        line_id: non_empty(line.get("lineId").ok_or_else(invalid_input)?)?,
                        price: price.to_owned(),
                        tax_bps,
                    });
                }
                Ok(Self::Offer(RfqOfferCommand {
                    expected_version,
                    attachment_set_ids,
                    supplier_id: non_empty(
                        object.get("supplierId").ok_or_else(invalid_input)?,
                    )?,
                    reference: text(object.get("reference").ok_or_else(invalid_input)?)?,
                    evidence: text(object.get("evidence").ok_or_else(invalid_input)?)?,
                    arrival_date: iso_date(
                        object.get("arrivalDate").ok_or_else(invalid_input)?,
                    )?,
                    valid_until: iso_date(
                        object.get("validUntil").ok_or_else(invalid_input)?,
                    )?,
                    lines,
                }))
            }
            "submit" | "approve" | "return" | "cancel" => Ok(Self::Transition(
                RfqTransitionCommand {
                    action: action.to_owned(),
                    expected_version,
                    offer_id: match object.get("offerId") {
                        None | Some(Value::Null) => None,
                        Some(raw) => Some(non_empty(raw)?),
                    },
                    reason: text(object.get("reason").ok_or_else(invalid_input)?)?,
                },
            )),
            _ => Err(invalid_input()),
        }
    }
}

/// Retained command acknowledgement: create `{id, version}` (no status key),
/// act `{id, version, status}`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RfqRecordReceipt {
    pub id: String,
    pub version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

/// Retained authority stamp persisted on the command receipt. Composition
/// builds the actor; the receipt never re-derives it from the request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RfqAuthority {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub revision: i64,
    pub assignment_version: i64,
}

impl RfqAuthority {
    pub fn from_actor(actor: &RfqActor) -> Self {
        Self {
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            company_id: actor.company_id.as_str().to_owned(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            revision: actor.revision,
            assignment_version: actor.assignment_version,
        }
    }
}

/// Records-owned quotation source facts (the retained
/// `requestQuotationSource` result). Composition derives them from the
/// approved purchase request and its remaining allocations in the same unit;
/// this port never re-derives approval or allocation state.
#[derive(Clone, Debug)]
pub struct RfqSourceRequest {
    pub id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub needed_date: Option<String>,
    pub currency: String,
    pub state: String,
    pub version: i64,
    pub evidence_version: i64,
    pub items_json: String,
}

#[derive(Clone, Debug)]
pub struct RfqSourceItem {
    pub quantity: String,
    pub unit: String,
    pub requested_milli: i64,
    pub allocated_milli: i64,
    pub remaining_milli: i64,
}

#[derive(Clone, Debug)]
pub struct RfqSource {
    pub request: RfqSourceRequest,
    pub items: Vec<RfqSourceItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqMapping {
    pub ordinal: i64,
    pub request_milli: i64,
    pub request_unit: String,
    pub factor_milli: i64,
}

#[derive(Clone, Debug)]
pub struct RfqWarehouseFact {
    pub id: String,
    pub branch_id: String,
    pub version: i64,
}

#[derive(Clone, Debug)]
pub struct RfqConfigFact {
    pub currency: String,
}

#[derive(Clone, Debug)]
pub struct RfqProductFact {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub version: i64,
}

#[derive(Clone, Debug)]
pub struct RfqSupplierFact {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug)]
pub struct RfqDemand {
    pub ordinal: usize,
    pub product: RfqProductFact,
    pub quantity_milli: i64,
    pub mapping: Option<RfqMapping>,
}

/// Retained `exactConversion`: requestMilli * 1000 === productMilli * factorMilli.
pub fn exact_conversion(request_milli: i64, product_milli: i64, factor_milli: i64) -> bool {
    request_milli as i128 * 1000 == product_milli as i128 * factor_milli as i128
}

fn mapping_required() -> BusinessError {
    invalid(
        "RFQ_REQUEST_MAPPING_REQUIRED",
        "Choose an unallocated request quantity and record an exact conversion to the product purchasing unit.",
    )
}

/// Retained `mapRfqDemand`. Without a source the mapping list is empty and
/// every demand mapping stays null.
pub fn map_rfq_demand(
    input: &RfqCreateCommand,
    source: Option<&RfqSource>,
) -> Result<Vec<RfqMapping>, BusinessError> {
    let Some(source) = source else {
        return Ok(Vec::new());
    };
    let mut ordinals: Vec<Option<i64>> =
        input.lines.iter().map(|line| line.request_item_ordinal).collect();
    let mut seen: Vec<i64> = Vec::new();
    for ordinal in ordinals.drain(..).flatten() {
        if seen.contains(&ordinal) {
            return Err(invalid(
                "RFQ_REQUEST_MAPPING_REQUIRED",
                "Map each selected requisition item at most once in this quotation request.",
            ));
        }
        seen.push(ordinal);
    }
    let mut mappings = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let Some(ordinal) = line.request_item_ordinal else {
            return Err(mapping_required());
        };
        let Some(item) = source.items.get(usize::try_from(ordinal).unwrap_or(usize::MAX)) else {
            return Err(mapping_required());
        };
        let request_milli = quantity_milli(
            line.request_quantity.as_deref().unwrap_or(&line.quantity),
        )
        .ok_or_else(mapping_required)?;
        let product_milli = quantity_milli(&line.quantity).ok_or_else(mapping_required)?;
        let factor_milli = quantity_milli(
            line.request_units_per_product_unit.as_deref().unwrap_or("1"),
        )
        .ok_or_else(mapping_required)?;
        // Retained TS compares against `item.unit || "each"`.
        let effective_unit = if item.unit.is_empty() { "each" } else { item.unit.as_str() };
        if item.quantity.is_empty()
            || request_milli <= 0
            || product_milli <= 0
            || factor_milli <= 0
            || request_milli > item.remaining_milli
            || !exact_conversion(request_milli, product_milli, factor_milli)
            || line
                .request_unit
                .as_deref()
                .is_some_and(|unit| unit != effective_unit)
        {
            return Err(mapping_required());
        }
        mappings.push(RfqMapping {
            ordinal,
            request_milli,
            request_unit: if item.unit.is_empty() {
                "each".to_owned()
            } else {
                item.unit.clone()
            },
            factor_milli,
        });
    }
    Ok(mappings)
}

/// Retained `assertRfqSetup`.
pub fn assert_rfq_setup(
    input: &RfqCreateCommand,
    source: Option<&RfqSource>,
    warehouse: Option<&RfqWarehouseFact>,
    config: Option<&RfqConfigFact>,
) -> Result<(), BusinessError> {
    let setup_required = || {
        invalid(
            "RFQ_SETUP_REQUIRED",
            "Choose an active warehouse and configure commerce currency.",
        )
    };
    let Some(warehouse) = warehouse else {
        return Err(setup_required());
    };
    if config.is_none() {
        return Err(setup_required());
    }
    if let Some(source) = source
        && (warehouse.branch_id != source.request.branch_id
            || source
                .request
                .needed_date
                .as_deref()
                .is_some_and(|needed| needed != input.needed_date))
        {
            return Err(setup_required());
        }
    let mut products: Vec<&str> = input.lines.iter().map(|line| line.product_id.as_str()).collect();
    products.sort_unstable();
    if products.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(invalid(
            "RFQ_DUPLICATE_PRODUCT",
            "Use one demand line per product.",
        ));
    }
    Ok(())
}

/// Retained `rfqDemand` for one ordinal.
pub fn rfq_demand(
    line: &RfqCreateLineInput,
    product: Option<RfqProductFact>,
    ordinal: usize,
    mapping: Option<RfqMapping>,
) -> Result<RfqDemand, BusinessError> {
    let quantity = quantity_milli(&line.quantity).unwrap_or(0);
    let Some(product) = product else {
        return Err(invalid(
            "RFQ_DEMAND_INVALID",
            "Select active products with positive quantities.",
        ));
    };
    if quantity <= 0 {
        return Err(invalid(
            "RFQ_DEMAND_INVALID",
            "Select active products with positive quantities.",
        ));
    }
    Ok(RfqDemand { ordinal, product, quantity_milli: quantity, mapping })
}

#[derive(Clone, Debug)]
pub struct PreparedOfferLine {
    pub index: usize,
    pub line_id: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub subtotal: i64,
    pub tax: i64,
}

#[derive(Clone, Debug)]
pub struct PreparedOffer {
    pub supplier: RfqSupplierFact,
    pub lines: Vec<PreparedOfferLine>,
    pub subtotal: i64,
    pub tax: i64,
}

fn row_text(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn row_number(row: &Value, key: &str) -> i128 {
    match row.get(key) {
        Some(Value::Number(number)) => number
            .as_i64()
            .map(i128::from)
            .unwrap_or_else(|| number.as_f64().map(|f| f as i128).unwrap_or(0)),
        Some(Value::String(text)) => text.trim().parse::<i128>().unwrap_or(0),
        _ => 0,
    }
}

/// Retained `prepareRfqOffer` against the RFQ demand rows (`id`,
/// `quantity_milli`) and the scoped supplier fact.
pub fn prepare_rfq_offer(
    input: &RfqOfferCommand,
    demand_lines: &[Value],
    supplier: Option<RfqSupplierFact>,
    today: &str,
) -> Result<PreparedOffer, BusinessError> {
    let Some(supplier) = supplier else {
        return Err(invalid(
            "RFQ_OFFER_INVALID",
            "Choose an active supplier in the RFQ currency and an unexpired quote.",
        ));
    };
    if input.valid_until.as_str() < today {
        return Err(invalid(
            "RFQ_OFFER_INVALID",
            "Choose an active supplier in the RFQ currency and an unexpired quote.",
        ));
    }
    let mut quoted: Vec<&str> = input.lines.iter().map(|line| line.line_id.as_str()).collect();
    quoted.sort_unstable();
    if input.lines.len() != demand_lines.len()
        || quoted.windows(2).any(|pair| pair[0] == pair[1])
    {
        return Err(invalid(
            "RFQ_COMPLETE_OFFER_REQUIRED",
            "Quote every demand line exactly once for a comparable offer.",
        ));
    }
    let mut prepared = Vec::with_capacity(input.lines.len());
    let mut subtotal: i128 = 0;
    let mut tax: i128 = 0;
    for (index, line) in input.lines.iter().enumerate() {
        let Some(demand) = demand_lines.iter().find(|row| row_text(row, "id") == line.line_id)
        else {
            return Err(invalid("RFQ_FOREIGN_LINE", "Use this RFQ demand only."));
        };
        let price = decimal_to_minor(&line.price, 2).ok_or_else(|| {
            invalid(
                "RFQ_OFFER_INVALID",
                "Choose an active supplier in the RFQ currency and an unexpired quote.",
            )
        })?;
        let (line_subtotal, line_tax) =
            line_amounts(row_number(demand, "quantity_milli") as i64, price, line.tax_bps)
                .ok_or_else(|| {
                    invalid(
                        "RFQ_AMOUNT_RANGE",
                        "The combined amount exceeds supported precision.",
                    )
                })?;
        subtotal += line_subtotal as i128;
        tax += line_tax as i128;
        prepared.push(PreparedOfferLine {
            index,
            line_id: line.line_id.clone(),
            price_minor: price,
            tax_bps: line.tax_bps,
            subtotal: line_subtotal,
            tax: line_tax,
        });
    }
    if subtotal + tax > MAX_SAFE as i128 || subtotal + tax < -(MAX_SAFE as i128) {
        return Err(invalid(
            "RFQ_AMOUNT_RANGE",
            "The combined amount exceeds supported precision.",
        ));
    }
    Ok(PreparedOffer {
        supplier,
        lines: prepared,
        subtotal: subtotal as i64,
        tax: tax as i64,
    })
}

/// Retained `independentRfqReviewer` over the raw RFQ and offer rows.
pub fn independent_rfq_reviewer(
    rfq: &Value,
    offers: &[Value],
    same_person: impl Fn(&str) -> bool,
) -> bool {
    let selected_id = row_text(rfq, "selected_offer_id");
    let selected = offers.iter().find(|offer| row_text(offer, "id") == selected_id);
    !same_person(&row_text(rfq, "created_by"))
        && !same_person(&row_text(rfq, "submitted_by"))
        && selected.is_none_or(|offer| !same_person(&row_text(offer, "recorded_by")))
}

/// Retained receipt fingerprint, following the native supplier-bill/promise
/// convention (`operation + recordId + JSON input` digest).
pub fn fingerprint(operation: &str, record_id: &str, input: &Value) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    operation.hash(&mut hasher);
    record_id.hash(&mut hasher);
    input.to_string().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The retained acknowledgement object for a create/act result row.
pub fn receipt_value(receipt: &RfqRecordReceipt) -> Value {
    let mut object = json!({"id": receipt.id, "version": receipt.version});
    if let Some(status) = &receipt.status {
        object.as_object_mut().expect("object").insert("status".into(), json!(status));
    }
    object
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "RFQ_NOT_FOUND",
        "Quotation request not found in this scope.",
    )
}

pub fn data_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_RFQ_WORKSPACE_UNAVAILABLE",
        "The Procurement quotation workspace is unavailable.",
    )
}

fn arrays(data: &Value, keys: &[&str]) -> bool {
    keys.iter().all(|key| data.get(*key).is_some_and(Value::is_array))
}

/// Shape guard for the owner-owned workspace facts. The `canPrepare` and
/// `purchase` overlay is a composition fact and is deliberately not checked
/// here.
pub fn validate_workspace(data: &Value) -> Result<(), BusinessError> {
    if data.is_object()
        && arrays(data, &["rfqs", "products", "warehouses", "suppliers"])
        && data.get("currency").is_some_and(Value::is_string)
    {
        Ok(())
    } else {
        Err(data_invalid())
    }
}

/// Shape guard for the owner-owned detail facts. `currentRequestVersion`,
/// `canPrepare`, `canApprove`, `canCancel` and `purchase` are supplied by
/// composition after the owner read.
pub fn validate_detail(data: &Value) -> Result<(), BusinessError> {
    if data.is_object()
        && data.get("rfq").is_some_and(Value::is_object)
        && arrays(data, &["lines", "offers", "offerLines", "events", "current"])
        && data.get("sourceBlocked").is_some_and(Value::is_boolean)
    {
        Ok(())
    } else {
        Err(data_invalid())
    }
}

/// Retained TS `Number(...)` coercion for version comparison: JSON null is
/// 0, numeric strings parse, and anything unparseable or missing never
/// compares equal (the retained comparison is `Number(a) !== Number(b)`).
fn number_value(value: Option<&Value>) -> Option<i128> {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .map(i128::from)
            .or_else(|| number.as_f64().map(|f| f as i128)),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i128>()
            .ok()
            .or_else(|| text.trim().parse::<f64>().ok().map(|f| f as i128)),
        Some(Value::Null) => Some(0),
        _ => None,
    }
}

/// Retained `sourceBlocked` comparison on the Records raw source facts.
pub fn source_blocked(rfq: &Value, source: Option<&Value>) -> bool {
    let Some(request_id) = rfq.get("request_id").and_then(Value::as_str).filter(|id| !id.is_empty()) else {
        return false;
    };
    let _ = request_id;
    if rfq.get("status").and_then(Value::as_str) == Some("ordered") {
        return false;
    }
    let Some(source) = source.filter(|source| source.is_object()) else {
        return true;
    };
    if source.get("state").and_then(Value::as_str) != Some("in_progress") {
        return true;
    }
    let same_evidence = matches!(
        (number_value(source.get("evidence_version")), number_value(rfq.get("request_evidence_version"))),
        (Some(left), Some(right)) if left == right
    );
    if !same_evidence {
        return true;
    }
    if source.get("items_json").and_then(Value::as_str) != rfq.get("request_items_json").and_then(Value::as_str) {
        return true;
    }
    let approved = source
        .get("approval_json")
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|json| json.get("decision").and_then(Value::as_str).map(|decision| decision == "approved"))
        .unwrap_or(false);
    !approved
}

pub fn current_request_version(rfq: &Value, source: Option<&Value>, can_purchase: bool) -> Option<i64> {
    if !can_purchase
        || rfq.get("status").and_then(Value::as_str) != Some("approved")
        || rfq
            .get("request_id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .is_none()
    {
        return None;
    }
    let source = source.filter(|value| value.is_object())?;
    let same_evidence = matches!(
        (number_value(source.get("evidence_version")), number_value(rfq.get("request_evidence_version"))),
        (Some(left), Some(right)) if left == right
    );
    if !same_evidence {
        return None;
    }
    let items = rfq.get("request_items_json").and_then(Value::as_str)?;
    if source.get("items_json").and_then(Value::as_str) != Some(items) {
        return None;
    }
    i64::try_from(number_value(source.get("version"))?).ok()
}

/// Retained `currentRfqOffers`: one offer per supplier, keeping the first after
/// the adapter's `rfq_version DESC` ordering. A missing `supplier_id` forms
/// its own single bucket, exactly like the retained `undefined` comparison.
pub fn current_offers(offers: &[Value]) -> Vec<Value> {
    let mut seen = std::collections::BTreeSet::new();
    offers
        .iter()
        .filter(|offer| {
            seen.insert(offer.get("supplier_id").and_then(Value::as_str).map(ToOwned::to_owned))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(permissions: &[&str]) -> RfqActor {
        RfqActor {
            user_id: "owner".into(),
            assignment_id: "grant-1".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            revision: 1,
            assignment_version: 1,
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            expires_at: NOW.get() + 60_000,
        }
    }

    #[test]
    fn read_requires_commerce_read() {
        assert!(actor(&[]).require_read(NOW).is_err());
        assert!(actor(&["commerce.read"]).require_read(NOW).is_ok());
    }

    #[test]
    fn purchase_requires_commerce_purchase() {
        assert!(actor(&["commerce.read"]).require_purchase(NOW).is_err());
        assert!(actor(&["commerce.purchase"]).require_purchase(NOW).is_ok());
    }

    #[test]
    fn expired_context_is_rejected() {
        let mut value = actor(&["commerce.read"]);
        value.expires_at = NOW.get();
        assert!(value.require_read(NOW).is_err());
    }

    #[test]
    fn source_without_request_is_not_blocked() {
        assert!(!source_blocked(&json!({"status": "collecting"}), None));
    }

    #[test]
    fn stale_source_blocks() {
        let rfq = json!({"request_id": "r1", "status": "review", "request_evidence_version": 2, "request_items_json": "[]"});
        let source = json!({"state": "in_progress", "evidence_version": 1, "items_json": "[]", "approval_json": "{\"decision\":\"approved\"}"});
        assert!(source_blocked(&rfq, Some(&source)));
        let current = json!({"state": "in_progress", "evidence_version": 2, "items_json": "[]", "approval_json": "{\"decision\":\"approved\"}"});
        assert!(!source_blocked(&rfq, Some(&current)));
    }

    #[test]
    fn current_offers_keep_first_per_supplier() {
        let offers = vec![
            json!({"id": "o2", "supplier_id": "s1"}),
            json!({"id": "o1", "supplier_id": "s1"}),
            json!({"id": "o3", "supplier_id": "s2"}),
        ];
        let current = current_offers(&offers);
        assert_eq!(current.len(), 2);
        assert_eq!(current[0]["id"], "o2");
        assert_eq!(current[1]["id"], "o3");
    }

    #[test]
    fn today_matches_the_utc_calendar() {
        assert_eq!(today(TimestampMillis::new(0)), "1970-01-01");
        assert_eq!(today(TimestampMillis::new(1_800_000_000_000)), "2027-01-15");
        assert_eq!(today(TimestampMillis::new(1_709_164_800_000)), "2024-02-29");
    }

    #[test]
    fn create_schema_bounds_mirror_the_retained_zod() {
        let valid = json!({
            "title": "  Office chairs  ", "warehouseId": "w1", "neededDate": "2027-02-01",
            "demandEvidence": "New joiners need chairs",
            "lines": [{"productId": "p1", "quantity": "2.5"}]
        });
        let parsed = RfqCreateCommand::parse(&valid).unwrap();
        assert_eq!(parsed.title, "Office chairs");
        assert_eq!(parsed.lines[0].quantity, "2.5");
        for broken in [
            json!({"title": "ab", "warehouseId": "w1", "neededDate": "2027-02-01", "demandEvidence": "evidence text", "lines": [{"productId": "p1", "quantity": "1"}]}),
            json!({"title": "Valid title", "warehouseId": "w1", "neededDate": "2027-02-30", "demandEvidence": "evidence text", "lines": [{"productId": "p1", "quantity": "1"}]}),
            json!({"title": "Valid title", "warehouseId": "w1", "neededDate": "2027-02-01", "demandEvidence": "evidence text", "lines": []}),
            json!({"title": "Valid title", "warehouseId": "w1", "neededDate": "2027-02-01", "demandEvidence": "evidence text", "lines": [{"productId": "p1", "quantity": "1.0001"}]}),
            json!({"title": "Valid title", "warehouseId": "w1", "neededDate": "2027-02-01", "demandEvidence": "evidence text", "requestVersion": 0, "lines": [{"productId": "p1", "quantity": "1"}]}),
        ] {
            assert_eq!(
                RfqCreateCommand::parse(&broken).unwrap_err().code,
                "PROCUREMENT_RFQ_INPUT_INVALID"
            );
        }
    }

    #[test]
    fn create_text_bounds_count_unicode_scalars() {
        let wide = json!({
            "title": "é".repeat(2000), "warehouseId": "w1", "neededDate": "2027-02-01",
            "demandEvidence": "é".repeat(2000),
            "lines": [{"productId": "p1", "quantity": "1", "requestUnit": "é".repeat(30)}]
        });
        assert!(RfqCreateCommand::parse(&wide).is_ok());
        let over_title = json!({
            "title": "é".repeat(2001), "warehouseId": "w1", "neededDate": "2027-02-01",
            "demandEvidence": "evidence text",
            "lines": [{"productId": "p1", "quantity": "1"}]
        });
        assert_eq!(
            RfqCreateCommand::parse(&over_title).unwrap_err().code,
            "PROCUREMENT_RFQ_INPUT_INVALID"
        );
        let over_unit = json!({
            "title": "Valid title", "warehouseId": "w1", "neededDate": "2027-02-01",
            "demandEvidence": "evidence text",
            "lines": [{"productId": "p1", "quantity": "1", "requestUnit": "é".repeat(31)}]
        });
        assert_eq!(
            RfqCreateCommand::parse(&over_unit).unwrap_err().code,
            "PROCUREMENT_RFQ_INPUT_INVALID"
        );
    }

    #[test]
    fn current_request_version_requires_approved_matching_source() {
        let rfq = json!({"status": "approved", "request_id": "r1", "request_evidence_version": 2, "request_items_json": "[]"});
        let source = json!({"evidence_version": 2, "items_json": "[]", "version": 7});
        assert_eq!(current_request_version(&rfq, Some(&source), true), Some(7));
        assert_eq!(current_request_version(&rfq, Some(&source), false), None);
        assert_eq!(current_request_version(&rfq, None, true), None);
        let stale = json!({"evidence_version": 3, "items_json": "[]", "version": 7});
        assert_eq!(current_request_version(&rfq, Some(&stale), true), None);
        let drifted = json!({"evidence_version": 2, "items_json": "[1]", "version": 7});
        assert_eq!(current_request_version(&rfq, Some(&drifted), true), None);
        let collecting = json!({"status": "collecting", "request_id": "r1", "request_evidence_version": 2, "request_items_json": "[]"});
        assert_eq!(current_request_version(&collecting, Some(&source), true), None);
        let no_request = json!({"status": "approved", "request_evidence_version": 2, "request_items_json": "[]"});
        assert_eq!(current_request_version(&no_request, Some(&source), true), None);
    }

    #[test]
    fn action_schema_bounds_mirror_the_retained_zod() {
        let offer = json!({
            "action": "offer", "expectedVersion": 2, "supplierId": "s1",
            "reference": "Quote Q-1", "evidence": "Supplier PDF attached",
            "arrivalDate": "2027-02-10", "validUntil": "2027-03-01",
            "lines": [{"lineId": "l1", "price": "10.50", "taxBps": 700}]
        });
        let parsed = RfqActionCommand::parse(&offer).unwrap();
        assert_eq!(parsed.action(), "offer");
        assert!(parsed.expected_version() == 2);
        let broken = json!({
            "action": "offer", "expectedVersion": 2, "supplierId": "s1",
            "reference": "Quote Q-1", "evidence": "Supplier PDF attached",
            "arrivalDate": "2027-02-10", "validUntil": "2027-03-01",
            "lines": [{"lineId": "l1", "price": "10.505", "taxBps": 700}]
        });
        assert_eq!(
            RfqActionCommand::parse(&broken).unwrap_err().code,
            "PROCUREMENT_RFQ_INPUT_INVALID"
        );
        let unknown = json!({"action": "invite", "expectedVersion": 1, "reason": "some reason"});
        assert!(RfqActionCommand::parse(&unknown).is_err());
    }

    #[test]
    fn demand_mapping_requires_exact_conversion_and_remaining() {
        let input = RfqCreateCommand::parse(&json!({
            "requestId": "req-1", "requestVersion": 3, "title": "Valid title",
            "warehouseId": "w1", "neededDate": "2027-02-01",
            "demandEvidence": "evidence text",
            "lines": [{"requestItemOrdinal": 0, "requestQuantity": "4", "requestUnitsPerProductUnit": "2", "productId": "p1", "quantity": "2"}]
        }))
        .unwrap();
        let source = RfqSource {
            request: RfqSourceRequest {
                id: "req-1".into(), branch_id: "b1".into(), department_id: None,
                needed_date: Some("2027-02-01".into()), currency: "THB".into(),
                state: "in_progress".into(),
                version: 3, evidence_version: 2, items_json: "[]".into(),
            },
            items: vec![RfqSourceItem {
                quantity: "10".into(), unit: "each".into(), requested_milli: 10_000,
                allocated_milli: 0, remaining_milli: 10_000,
            }],
        };
        let mappings = map_rfq_demand(&input, Some(&source)).unwrap();
        assert_eq!(mappings[0].request_milli, 4000);
        assert_eq!(mappings[0].factor_milli, 2000);
        let over = RfqCreateCommand::parse(&json!({
            "title": "Valid title", "warehouseId": "w1", "neededDate": "2027-02-01",
            "demandEvidence": "evidence text",
            "lines": [{"requestItemOrdinal": 0, "requestQuantity": "20", "requestUnitsPerProductUnit": "2", "productId": "p1", "quantity": "10"}]
        }))
        .unwrap();
        assert_eq!(
            map_rfq_demand(&over, Some(&source)).unwrap_err().code,
            "RFQ_REQUEST_MAPPING_REQUIRED"
        );
        assert!(exact_conversion(4000, 2000, 2000));
        assert!(!exact_conversion(4000, 2000, 1000));
    }

    #[test]
    fn offer_prep_requires_complete_unexpired_coverage() {
        let input = match RfqActionCommand::parse(&json!({
            "action": "offer", "expectedVersion": 1, "supplierId": "s1",
            "reference": "Quote Q-1", "evidence": "Supplier PDF attached",
            "arrivalDate": "2027-02-10", "validUntil": "2027-03-01",
            "lines": [{"lineId": "l1", "price": "10.00", "taxBps": 700}]
        }))
        .unwrap()
        {
            RfqActionCommand::Offer(offer) => offer,
            _ => unreachable!(),
        };
        let demands = vec![json!({"id": "l1", "quantity_milli": 2500})];
        let supplier =
            || Some(RfqSupplierFact { id: "s1".into(), version: 4 });
        let prepared = prepare_rfq_offer(&input, &demands, supplier(), "2027-02-01").unwrap();
        assert_eq!(prepared.subtotal, 2500);
        assert_eq!(prepared.tax, 175);
        assert_eq!(
            prepare_rfq_offer(&input, &demands, supplier(), "2027-03-02").unwrap_err().code,
            "RFQ_OFFER_INVALID"
        );
        assert_eq!(
            prepare_rfq_offer(&input, &[], supplier(), "2027-02-01").unwrap_err().code,
            "RFQ_COMPLETE_OFFER_REQUIRED"
        );
    }

    #[test]
    fn independent_reviewer_excludes_creator_proposer_and_recorder() {
        let rfq = json!({"created_by": "creator", "submitted_by": "proposer", "selected_offer_id": "o1"});
        let offers = vec![json!({"id": "o1", "recorded_by": "recorder"})];
        assert!(independent_rfq_reviewer(&rfq, &offers, |id| id == "manager"));
        assert!(!independent_rfq_reviewer(&rfq, &offers, |id| id == "recorder"));
        assert!(!independent_rfq_reviewer(&rfq, &offers, |id| id == "creator"));
    }

    #[test]
    fn projections_must_have_expected_shape() {
        let workspace = json!({"rfqs": [], "products": [], "warehouses": [], "suppliers": [], "currency": "THB"});
        assert!(validate_workspace(&workspace).is_ok());
        assert!(validate_workspace(&json!({"currency": "THB"})).is_err());
        let detail = json!({"rfq": {"id": "rfq-1"}, "lines": [], "offers": [], "offerLines": [], "events": [], "current": [], "sourceBlocked": false});
        assert!(validate_detail(&detail).is_ok());
        assert!(validate_detail(&json!({"rfq": "wrong"})).is_err());
    }
}
