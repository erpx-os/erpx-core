//! Pure domain for the native Manufacturing production order command.
//!
//! Ports the retained TypeScript contract: the `orderSchema` discriminated
//! union in `domain/production.ts`, the purchased-command facts in
//! `adapters/production.ts` (`operation`, permission, purpose, capabilities)
//! and the transition/attachment codes in `application/production.ts`.
//! Session, module/permission authority, replay/commit ports, posting
//! preparation and attachment binding remain composition facts; this module
//! only parses the command and states the pure mappings and gates.
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrderAction {
    Reserve,
    Issue,
    Report,
    PassQc,
    FailQc,
    Rework,
    Cancel,
    Scrap,
    CompleteOperation,
}

impl OrderAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reserve => "reserve",
            Self::Issue => "issue",
            Self::Report => "report",
            Self::PassQc => "pass-qc",
            Self::FailQc => "fail-qc",
            Self::Rework => "rework",
            Self::Cancel => "cancel",
            Self::Scrap => "scrap",
            Self::CompleteOperation => "complete-operation",
        }
    }

    /// Actions the route dispatches to the native Manufacturing order command
    /// (`/manufacturing/orders/{id}/{action}`); the retained application fails
    /// closed with `NATIVE_MANUFACTURING_REQUIRED` if one reaches it.
    pub fn is_native_owned(self) -> bool {
        matches!(
            self,
            Self::Issue | Self::PassQc | Self::Cancel | Self::Scrap
        )
    }

    /// Next order status from the retained application. Native-owned actions
    /// have no retained status here.
    pub fn next_status(self) -> Option<&'static str> {
        match self {
            Self::Reserve => Some("reserved"),
            Self::Report => Some("awaiting_qc"),
            Self::FailQc => Some("qc_failed"),
            Self::Rework | Self::CompleteOperation => Some("in_progress"),
            Self::Issue | Self::PassQc | Self::Cancel | Self::Scrap => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportInput {
    pub output_milli: i64,
    pub scrap_milli: i64,
    pub labor_minor: i64,
    pub overhead_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperationInput {
    pub operation_id: String,
    pub labor_minutes: i64,
    pub machine_minutes: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaterialLotAllocation {
    pub product_id: String,
    pub lot_id: String,
    pub quantity_milli: i64,
    pub balance_version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputLotAllocation {
    pub quantity_milli: i64,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub expiry_date: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OrderCommand {
    pub action: OrderAction,
    pub expected_version: i64,
    pub reason: String,
    pub attachment_set_ids: Vec<String>,
    pub entry_date: Option<String>,
    pub expires_at: Option<i64>,
    pub report: Option<ReportInput>,
    pub operation: Option<OperationInput>,
    pub material_lot_allocations: Vec<MaterialLotAllocation>,
    pub output_lot_allocations: Vec<OutputLotAllocation>,
}

impl OrderCommand {
    /// Retained purchased-command operation id.
    pub fn operation(&self) -> String {
        format!("manufacturing.order.{}", self.action.as_str())
    }

    /// Retained permission: review actions settle under `records.review`.
    pub fn permission(&self) -> &'static str {
        match self.action {
            OrderAction::PassQc | OrderAction::FailQc | OrderAction::Scrap => "records.review",
            _ => "records.write",
        }
    }

    /// Retained purchased purpose: only a fresh reservation is new work.
    pub fn purpose(&self) -> &'static str {
        if self.action == OrderAction::Reserve {
            "new-work"
        } else {
            "settle-existing"
        }
    }

    /// Retained purchased capabilities, in adapter order.
    pub fn capabilities(&self) -> Vec<&'static str> {
        let mut capabilities = vec!["manufacturing.execution"];
        if matches!(self.action, OrderAction::Reserve | OrderAction::Issue) {
            capabilities.push("manufacturing.materials");
            capabilities.push("inventory.stock-core");
        }
        if matches!(
            self.action,
            OrderAction::PassQc | OrderAction::FailQc | OrderAction::Rework | OrderAction::Scrap
        ) {
            capabilities.push("quality.production");
        }
        if matches!(
            self.action,
            OrderAction::Issue | OrderAction::Report | OrderAction::PassQc | OrderAction::Scrap
        ) {
            capabilities.push("manufacturing.costs");
            capabilities.push("finance.production-costing");
        }
        if self.action == OrderAction::PassQc {
            capabilities.push("inventory.stock-core");
        }
        capabilities
    }

    /// Retained attachment purpose key for this action, if files may bind.
    pub fn attachment_purpose(&self) -> Option<&'static str> {
        match self.action {
            OrderAction::Report => Some("run_report_evidence"),
            OrderAction::PassQc | OrderAction::FailQc => Some("qc_evidence"),
            OrderAction::Rework => Some("rework_action_evidence"),
            _ => None,
        }
    }

    /// Retained attachment component reference for this action.
    pub fn attachment_component_ref(&self) -> Option<&'static str> {
        match self.action {
            OrderAction::Report => Some("output-report"),
            OrderAction::Rework => Some("rework"),
            OrderAction::PassQc | OrderAction::FailQc => Some("qc-review"),
            _ => None,
        }
    }

    /// Canonical TS-parsed command JSON for the command-ledger fingerprint
    /// and the order event payload: field order follows the retained zod
    /// schema declaration order, `attachmentSetIds` and
    /// `outputLotAllocations` defaults are always present, an absent
    /// `entryDate` is omitted (zod `undefined` is dropped by
    /// `JSON.stringify`), the order `id` and unknown fields are excluded.
    ///
    /// Decimal quantities/costs are reconstructed in minimal form from the
    /// parsed milli/minor integers, so a non-canonical TS form such as
    /// `"10.50"` fingerprints differently until the parsed original strings
    /// are carried (report posting slice). Live fingerprint parity with
    /// retained TS receipts is therefore not claimed here.
    pub fn canonical_wire(&self) -> String {
        fn text(value: &str) -> String {
            serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
        }
        fn field(name: &str, raw: String) -> String {
            format!("\"{name}\":{raw}")
        }
        let mut parts = vec![
            field("action", text(self.action.as_str())),
            field("expectedVersion", self.expected_version.to_string()),
        ];
        let ids =
            serde_json::to_string(&self.attachment_set_ids).unwrap_or_else(|_| "[]".to_owned());
        let entry = || {
            self.entry_date
                .as_ref()
                .map(|date| field("entryDate", text(date)))
        };
        match self.action {
            OrderAction::Reserve => {
                parts.push(field("expiresAt", self.expires_at.unwrap_or(0).to_string()));
                parts.push(field("reason", text(&self.reason)));
                parts.push(field("attachmentSetIds", ids));
                if let Some(entry_date) = entry() {
                    parts.push(entry_date);
                }
            }
            OrderAction::Issue => {
                parts.push(field("reason", text(&self.reason)));
                if let Some(entry_date) = entry() {
                    parts.push(entry_date);
                }
                let allocations: Vec<String> = self
                    .material_lot_allocations
                    .iter()
                    .map(|item| {
                        format!(
                            "{{\"productId\":{},\"lotId\":{},\"quantity\":{},\"balanceVersion\":{}}}",
                            text(&item.product_id),
                            text(&item.lot_id),
                            text(&milli_string(item.quantity_milli)),
                            item.balance_version,
                        )
                    })
                    .collect();
                parts.push(field(
                    "materialLotAllocations",
                    format!("[{}]", allocations.join(",")),
                ));
                parts.push(field("attachmentSetIds", ids));
            }
            OrderAction::Report => {
                let report = self.report.as_ref();
                let milli = |value: Option<i64>| text(&milli_string(value.unwrap_or(0)));
                let minor = |value: Option<i64>| text(&minor_string(value.unwrap_or(0)));
                parts.push(field(
                    "outputQuantity",
                    milli(report.map(|item| item.output_milli)),
                ));
                parts.push(field(
                    "scrapQuantity",
                    milli(report.map(|item| item.scrap_milli)),
                ));
                parts.push(field(
                    "laborCost",
                    minor(report.map(|item| item.labor_minor)),
                ));
                parts.push(field(
                    "overheadCost",
                    minor(report.map(|item| item.overhead_minor)),
                ));
                parts.push(field("reason", text(&self.reason)));
                parts.push(field("attachmentSetIds", ids));
                if let Some(entry_date) = entry() {
                    parts.push(entry_date);
                }
            }
            OrderAction::PassQc
            | OrderAction::FailQc
            | OrderAction::Rework
            | OrderAction::Cancel
            | OrderAction::Scrap => {
                parts.push(field("reason", text(&self.reason)));
                parts.push(field("attachmentSetIds", ids));
                if let Some(entry_date) = entry() {
                    parts.push(entry_date);
                }
                let allocations: Vec<String> = self
                    .output_lot_allocations
                    .iter()
                    .map(|item| {
                        let mut parts =
                            vec![field("quantity", text(&milli_string(item.quantity_milli)))];
                        if let Some(lot_code) = &item.lot_code {
                            parts.push(field("lotCode", text(lot_code)));
                        }
                        if let Some(serial) = &item.serial_number {
                            parts.push(field("serialNumber", text(serial)));
                        }
                        if let Some(expiry) = &item.expiry_date {
                            parts.push(field("expiryDate", text(expiry)));
                        }
                        format!("{{{}}}", parts.join(","))
                    })
                    .collect();
                parts.push(field(
                    "outputLotAllocations",
                    format!("[{}]", allocations.join(",")),
                ));
            }
            OrderAction::CompleteOperation => {
                let operation = self.operation.as_ref();
                parts.push(field(
                    "operationId",
                    text(
                        operation
                            .map(|item| item.operation_id.as_str())
                            .unwrap_or_default(),
                    ),
                ));
                parts.push(field(
                    "laborMinutes",
                    operation
                        .map(|item| item.labor_minutes)
                        .unwrap_or(0)
                        .to_string(),
                ));
                parts.push(field(
                    "machineMinutes",
                    operation
                        .map(|item| item.machine_minutes)
                        .unwrap_or(0)
                        .to_string(),
                ));
                parts.push(field("reason", text(&self.reason)));
                if let Some(entry_date) = entry() {
                    parts.push(entry_date);
                }
                parts.push(field("attachmentSetIds", ids));
            }
        }
        format!("{{{}}}", parts.join(","))
    }
}

/// Minimal decimal form of a milli quantity (`"12.500"` parses to `12_500`
/// and reconciles to `"12.5"`); see [`OrderCommand::canonical_wire`].
fn milli_string(value: i64) -> String {
    scaled_string(value, 1_000)
}

/// Minimal decimal form of a minor money amount at two places.
fn minor_string(value: i64) -> String {
    scaled_string(value, 100)
}

fn scaled_string(value: i64, scale: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.unsigned_abs();
    let scale = scale as u64;
    let whole = magnitude / scale;
    let fraction = magnitude % scale;
    if fraction == 0 {
        return format!("{sign}{whole}");
    }
    let places = scale.to_string().len() - 1;
    let digits = format!("{fraction:0>places$}");
    format!("{sign}{whole}.{}", digits.trim_end_matches('0'))
}

/// Account-derived facts for the selected work context. Composition builds
/// this from the current assignment; nothing is accepted from the request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductionOrderActor {
    pub user_id: String,
    pub company_id: CompanyId,
    pub branch_id: Option<String>,
    pub modules: Vec<String>,
    pub permissions: Vec<String>,
    pub expires_at: i64,
}

impl ProductionOrderActor {
    fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn require_permission(
        &self,
        permission: &str,
        now: TimestampMillis,
    ) -> Result<(), BusinessError> {
        if !self.has_permission(permission) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "A current assignment permission is required for this production action.",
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

    /// Retained gate: `records.write` permission, then Manufacturing module
    /// access, for every order command.
    pub fn require_write(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_permission("records.write", now)?;
        if !self.modules.iter().any(|module| module == "manufacturing") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MODULE_FORBIDDEN",
                "Your current role cannot access manufacturing.",
            ));
        }
        Ok(())
    }

    /// Retained extra gate for the fail-qc branch only.
    pub fn require_review(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_permission("records.review", now)
    }
}

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ORDER_REQUEST_INVALID",
        "Review the production order command details.",
    )
}

pub fn order_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MANUFACTURING_ORDER_NOT_FOUND",
        "Order not found.",
    )
}

pub fn operation_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MANUFACTURING_OPERATION_NOT_FOUND",
        "Routing operation not found in this run.",
    )
}

pub fn version_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CONFLICT",
        "Order changed. Reload and retry.",
    )
}

pub fn independent_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CONFLICT",
        "QC must be independent from output reporting.",
    )
}

pub fn invalid_transition(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INVALID_MANUFACTURING_TRANSITION",
        message,
    )
}

pub fn native_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_MANUFACTURING_REQUIRED",
        "The native production command is unavailable.",
    )
}

pub fn output_required() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_OUTPUT_REQUIRED",
        "Report a positive output quantity; independently scrap failed output when no usable output remains.",
    )
}

pub fn serial_invalid() -> BusinessError {
    BusinessError::invalid(
        "SERIAL_QUANTITY_INVALID",
        "Serialized finished output must contain whole units.",
    )
}

pub fn attachment_action_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ATTACHMENT_ACTION",
        "Files can be bound only to output reporting, QC review, or rework.",
    )
}

pub fn attachment_purpose_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ATTACHMENT_PURPOSE",
        "Choose only evidence prepared for this exact production action.",
    )
}

/// Exact `q()` conversion: `decimalToMinor(value, 3)` over the schema qty
/// grammar `^\d+(\.\d{1,3})?$`. No floating point is involved.
pub fn qty_to_milli(value: &str) -> Option<i64> {
    decimal_to_minor(value, 3)
}

/// Exact money conversion over `^\d+(\.\d{1,2})?$` at two minor digits.
pub fn money_to_minor(value: &str) -> Option<i64> {
    decimal_to_minor(value, 2)
}

fn decimal_to_minor(value: &str, places: usize) -> Option<i64> {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (value, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.chars().count() > places
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let scale = 10i64.checked_pow(places as u32)?;
    let whole_minor = whole.parse::<i64>().ok()?.checked_mul(scale)?;
    let fraction_minor = if fraction.is_empty() {
        0
    } else {
        let padded = format!("{fraction:0<places$}");
        padded.parse::<i64>().ok()?
    };
    whole_minor.checked_add(fraction_minor)
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits =
        |range: std::ops::Range<usize>| value[range].bytes().all(|byte| byte.is_ascii_digit());
    if !(digits(0..4) && digits(5..7) && digits(8..10)) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    day <= days[(month - 1) as usize]
}

/// UTC calendar date (`YYYY-MM-DD`) for a millisecond instant, matching the
/// retained `new Date(now).toISOString().slice(0, 10)` default.
pub fn utc_date(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02}")
}

fn positive_int(value: Option<&Value>) -> Result<i64, BusinessError> {
    let number = value.and_then(Value::as_i64).ok_or_else(request_invalid)?;
    if number < 1 {
        return Err(request_invalid());
    }
    Ok(number)
}

fn nonnegative_int(value: Option<&Value>) -> Result<i64, BusinessError> {
    let number = value.and_then(Value::as_i64).ok_or_else(request_invalid)?;
    if number < 0 {
        return Err(request_invalid());
    }
    Ok(number)
}

fn reason(value: Option<&Value>) -> Result<String, BusinessError> {
    let text = value.and_then(Value::as_str).ok_or_else(request_invalid)?;
    let trimmed = text.trim();
    let length = trimmed.chars().count();
    if !(3..=3000).contains(&length) {
        return Err(request_invalid());
    }
    Ok(trimmed.to_owned())
}

fn attachment_ids(value: Option<&Value>) -> Result<Vec<String>, BusinessError> {
    let Some(array) = value else {
        return Ok(Vec::new());
    };
    let items = array.as_array().ok_or_else(request_invalid)?;
    if items.len() > 10 {
        return Err(request_invalid());
    }
    items
        .iter()
        .map(|item| {
            let text = item
                .as_str()
                .filter(|text| !text.is_empty())
                .ok_or_else(request_invalid)?;
            Ok(text.to_owned())
        })
        .collect()
}

fn entry_date(value: Option<&Value>) -> Result<Option<String>, BusinessError> {
    let Some(raw) = value else { return Ok(None) };
    let text = raw
        .as_str()
        .filter(|text| valid_date(text))
        .ok_or_else(request_invalid)?;
    Ok(Some(text.to_owned()))
}

fn optional_trimmed(value: Option<&Value>) -> Result<Option<String>, BusinessError> {
    let Some(raw) = value else { return Ok(None) };
    let text = raw.as_str().ok_or_else(request_invalid)?.trim();
    if text.is_empty() || text.chars().count() > 120 {
        return Err(request_invalid());
    }
    Ok(Some(text.to_owned()))
}

/// Parse the retained `orderSchema` discriminated union. Unknown fields are
/// stripped, exactly as the TypeScript object schemas do.
pub fn parse_order_command(raw: &Value) -> Result<OrderCommand, BusinessError> {
    let object = raw.as_object().ok_or_else(request_invalid)?;
    let action = match object.get("action").and_then(Value::as_str) {
        Some("reserve") => OrderAction::Reserve,
        Some("issue") => OrderAction::Issue,
        Some("report") => OrderAction::Report,
        Some("pass-qc") => OrderAction::PassQc,
        Some("fail-qc") => OrderAction::FailQc,
        Some("rework") => OrderAction::Rework,
        Some("cancel") => OrderAction::Cancel,
        Some("scrap") => OrderAction::Scrap,
        Some("complete-operation") => OrderAction::CompleteOperation,
        _ => return Err(request_invalid()),
    };
    let mut command = OrderCommand {
        action,
        expected_version: positive_int(object.get("expectedVersion"))?,
        reason: reason(object.get("reason"))?,
        attachment_set_ids: attachment_ids(object.get("attachmentSetIds"))?,
        entry_date: entry_date(object.get("entryDate"))?,
        expires_at: None,
        report: None,
        operation: None,
        material_lot_allocations: Vec::new(),
        output_lot_allocations: Vec::new(),
    };
    match action {
        OrderAction::Reserve => {
            command.expires_at = Some(positive_int(object.get("expiresAt"))?);
        }
        OrderAction::Issue => {
            if let Some(raw_allocations) = object.get("materialLotAllocations") {
                let items = raw_allocations.as_array().ok_or_else(request_invalid)?;
                if items.len() > 500 {
                    return Err(request_invalid());
                }
                for item in items {
                    let allocation = item.as_object().ok_or_else(request_invalid)?;
                    let product_id = allocation
                        .get("productId")
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                        .ok_or_else(request_invalid)?;
                    let lot_id = allocation
                        .get("lotId")
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                        .ok_or_else(request_invalid)?;
                    let quantity = allocation
                        .get("quantity")
                        .and_then(Value::as_str)
                        .and_then(qty_to_milli)
                        .ok_or_else(request_invalid)?;
                    command
                        .material_lot_allocations
                        .push(MaterialLotAllocation {
                            product_id: product_id.to_owned(),
                            lot_id: lot_id.to_owned(),
                            quantity_milli: quantity,
                            balance_version: positive_int(allocation.get("balanceVersion"))?,
                        });
                }
            }
        }
        OrderAction::Report => {
            let output = object
                .get("outputQuantity")
                .and_then(Value::as_str)
                .and_then(qty_to_milli)
                .ok_or_else(request_invalid)?;
            let scrap = object
                .get("scrapQuantity")
                .and_then(Value::as_str)
                .and_then(qty_to_milli)
                .ok_or_else(request_invalid)?;
            let labor = object
                .get("laborCost")
                .and_then(Value::as_str)
                .and_then(money_to_minor)
                .ok_or_else(request_invalid)?;
            let overhead = object
                .get("overheadCost")
                .and_then(Value::as_str)
                .and_then(money_to_minor)
                .ok_or_else(request_invalid)?;
            command.report = Some(ReportInput {
                output_milli: output,
                scrap_milli: scrap,
                labor_minor: labor,
                overhead_minor: overhead,
            });
        }
        OrderAction::CompleteOperation => {
            let operation_id = object
                .get("operationId")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .ok_or_else(request_invalid)?;
            command.operation = Some(OperationInput {
                operation_id: operation_id.to_owned(),
                labor_minutes: nonnegative_int(object.get("laborMinutes"))?,
                machine_minutes: nonnegative_int(object.get("machineMinutes"))?,
            });
        }
        OrderAction::PassQc
        | OrderAction::FailQc
        | OrderAction::Rework
        | OrderAction::Cancel
        | OrderAction::Scrap => {
            if let Some(raw_allocations) = object.get("outputLotAllocations") {
                let items = raw_allocations.as_array().ok_or_else(request_invalid)?;
                if items.len() > 500 {
                    return Err(request_invalid());
                }
                for item in items {
                    let allocation = item.as_object().ok_or_else(request_invalid)?;
                    let quantity = allocation
                        .get("quantity")
                        .and_then(Value::as_str)
                        .and_then(qty_to_milli)
                        .ok_or_else(request_invalid)?;
                    command.output_lot_allocations.push(OutputLotAllocation {
                        quantity_milli: quantity,
                        lot_code: optional_trimmed(allocation.get("lotCode"))?,
                        serial_number: optional_trimmed(allocation.get("serialNumber"))?,
                        expiry_date: entry_date(allocation.get("expiryDate"))?,
                    });
                }
            }
        }
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reserve() -> Value {
        json!({
            "action": "reserve", "expectedVersion": 2, "expiresAt": 1_900_000_000_000_i64,
            "reason": "reserve materials for the run", "attachmentSetIds": []
        })
    }

    #[test]
    fn parses_every_retained_action() {
        let parsed = parse_order_command(&reserve()).unwrap();
        assert_eq!(parsed.action, OrderAction::Reserve);
        assert_eq!(parsed.operation(), "manufacturing.order.reserve");
        assert_eq!(parsed.permission(), "records.write");
        assert_eq!(parsed.purpose(), "new-work");
        assert_eq!(parsed.expires_at, Some(1_900_000_000_000_i64));

        let report = parse_order_command(&json!({
            "action": "report", "expectedVersion": 3, "outputQuantity": "12.5",
            "scrapQuantity": "0.25", "laborCost": "10.5", "overheadCost": "2",
            "reason": "report the finished output", "entryDate": "2026-12-11"
        }))
        .unwrap();
        assert_eq!(
            report.report,
            Some(ReportInput {
                output_milli: 12_500,
                scrap_milli: 250,
                labor_minor: 1_050,
                overhead_minor: 200
            })
        );
        assert_eq!(report.attachment_purpose(), Some("run_report_evidence"));

        let complete = parse_order_command(&json!({
            "action": "complete-operation", "expectedVersion": 4, "operationId": "op-1",
            "laborMinutes": 30, "machineMinutes": 0, "reason": "finish the routing step"
        }))
        .unwrap();
        assert_eq!(complete.operation.unwrap().operation_id, "op-1");
    }

    #[test]
    fn rejects_schema_violations() {
        for invalid in [
            json!({"action": "explode", "expectedVersion": 1, "reason": "long enough reason"}),
            json!({"action": "reserve", "expectedVersion": 0, "expiresAt": 5, "reason": "long enough reason"}),
            json!({"action": "reserve", "expectedVersion": 1, "expiresAt": 5, "reason": "no"}),
            json!({"action": "reserve", "expectedVersion": 1, "expiresAt": 5, "reason": "long enough reason", "attachmentSetIds": ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"]}),
            json!({"action": "report", "expectedVersion": 1, "reason": "long enough reason", "outputQuantity": "1.0001", "scrapQuantity": "0", "laborCost": "0", "overheadCost": "0"}),
            json!({"action": "report", "expectedVersion": 1, "reason": "long enough reason", "outputQuantity": "1", "scrapQuantity": "0", "laborCost": "1.999", "overheadCost": "0"}),
            json!({"action": "rework", "expectedVersion": 1, "reason": "long enough reason", "entryDate": "2026-02-30"}),
            json!({"action": "complete-operation", "expectedVersion": 1, "reason": "long enough reason", "operationId": "op", "laborMinutes": -1, "machineMinutes": 0}),
            json!({"action": "issue", "expectedVersion": 1, "reason": "long enough reason", "materialLotAllocations": [{"productId": "p", "lotId": "l", "quantity": "1", "balanceVersion": 0}]}),
        ] {
            let error = parse_order_command(&invalid).unwrap_err();
            assert_eq!(
                error.code, "MANUFACTURING_ORDER_REQUEST_INVALID",
                "{invalid}"
            );
        }
    }

    #[test]
    fn purchased_facts_match_the_retained_adapter() {
        let scrap = parse_order_command(&json!({
            "action": "scrap", "expectedVersion": 1, "reason": "scrap the failed output"
        }))
        .unwrap();
        assert_eq!(scrap.permission(), "records.review");
        assert_eq!(scrap.purpose(), "settle-existing");
        assert_eq!(
            scrap.capabilities(),
            vec![
                "manufacturing.execution",
                "quality.production",
                "manufacturing.costs",
                "finance.production-costing"
            ]
        );
        assert!(scrap.action.is_native_owned());

        let pass_qc = parse_order_command(&json!({
            "action": "pass-qc", "expectedVersion": 1, "reason": "accept the reported output"
        }))
        .unwrap();
        assert_eq!(
            pass_qc.capabilities(),
            vec![
                "manufacturing.execution",
                "quality.production",
                "manufacturing.costs",
                "finance.production-costing",
                "inventory.stock-core"
            ]
        );
        assert_eq!(pass_qc.attachment_component_ref(), Some("qc-review"));
    }

    #[test]
    fn canonical_wire_pins_schema_order_and_defaults() {
        // Reserve: schema order, attachment default present, entryDate last
        // when present and omitted when absent, raw `id` excluded.
        let reserve = parse_order_command(&reserve()).unwrap();
        assert_eq!(
            reserve.canonical_wire(),
            "{\"action\":\"reserve\",\"expectedVersion\":2,\"expiresAt\":1900000000000,\"reason\":\"reserve materials for the run\",\"attachmentSetIds\":[]}"
        );
        let reserve_dated = parse_order_command(&json!({
            "id": "order-9", "action": "reserve", "expectedVersion": 2,
            "expiresAt": 1_900_000_000_000_i64, "reason": "reserve materials for the run",
            "attachmentSetIds": ["set-1"], "entryDate": "2026-12-11", "unknown": true
        }))
        .unwrap();
        assert_eq!(
            reserve_dated.canonical_wire(),
            "{\"action\":\"reserve\",\"expectedVersion\":2,\"expiresAt\":1900000000000,\"reason\":\"reserve materials for the run\",\"attachmentSetIds\":[\"set-1\"],\"entryDate\":\"2026-12-11\"}"
        );
        // Fail-qc / rework share the enum arm: outputLotAllocations default
        // is always present; allocation optionals are omitted when absent.
        let fail_qc = parse_order_command(&json!({
            "action": "fail-qc", "expectedVersion": 3, "reason": "reject the reported output",
            "outputLotAllocations": [{"quantity": "1.50", "lotCode": "LOT-1"}]
        }))
        .unwrap();
        assert_eq!(
            fail_qc.canonical_wire(),
            "{\"action\":\"fail-qc\",\"expectedVersion\":3,\"reason\":\"reject the reported output\",\"attachmentSetIds\":[],\"outputLotAllocations\":[{\"quantity\":\"1.5\",\"lotCode\":\"LOT-1\"}]}"
        );
        let rework = parse_order_command(&json!({
            "action": "rework", "expectedVersion": 4, "reason": "send failed output back to work",
            "entryDate": "2026-12-12"
        }))
        .unwrap();
        assert_eq!(
            rework.canonical_wire(),
            "{\"action\":\"rework\",\"expectedVersion\":4,\"reason\":\"send failed output back to work\",\"attachmentSetIds\":[],\"entryDate\":\"2026-12-12\",\"outputLotAllocations\":[]}"
        );
        // Complete-operation: reason carries the operation evidence; the
        // attachment default closes the object.
        let complete = parse_order_command(&json!({
            "action": "complete-operation", "expectedVersion": 4, "operationId": "op-1",
            "laborMinutes": 30, "machineMinutes": 0, "reason": "finish the routing step"
        }))
        .unwrap();
        assert_eq!(
            complete.canonical_wire(),
            "{\"action\":\"complete-operation\",\"expectedVersion\":4,\"operationId\":\"op-1\",\"laborMinutes\":30,\"machineMinutes\":0,\"reason\":\"finish the routing step\",\"attachmentSetIds\":[]}"
        );
        // Report decimals reconcile to minimal form from milli/minor; the
        // original-string carry that would make this fingerprint-parity
        // exact for forms like "10.50" is the report posting slice.
        let report = parse_order_command(&json!({
            "action": "report", "expectedVersion": 3, "outputQuantity": "12.500",
            "scrapQuantity": "0.25", "laborCost": "10.50", "overheadCost": "2",
            "reason": "report the finished output", "entryDate": "2026-12-11"
        }))
        .unwrap();
        assert_eq!(
            report.canonical_wire(),
            "{\"action\":\"report\",\"expectedVersion\":3,\"outputQuantity\":\"12.5\",\"scrapQuantity\":\"0.25\",\"laborCost\":\"10.5\",\"overheadCost\":\"2\",\"reason\":\"report the finished output\",\"attachmentSetIds\":[],\"entryDate\":\"2026-12-11\"}"
        );
    }

    #[test]
    fn exact_decimal_and_date_helpers() {
        assert_eq!(qty_to_milli("0"), Some(0));
        assert_eq!(qty_to_milli("1.005"), Some(1_005));
        assert_eq!(qty_to_milli("1.0050"), None);
        assert_eq!(qty_to_milli("-1"), None);
        assert_eq!(money_to_minor("10.5"), Some(1_050));
        assert_eq!(money_to_minor("10.555"), None);
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(1_800_000_000_000), "2027-01-15");
    }
}
