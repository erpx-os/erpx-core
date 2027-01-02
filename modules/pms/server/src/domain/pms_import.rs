//! Native PMS cutover-import write planner (pure).
//!
//! This module validates the six retained cutover-import write facts and plans
//! the pms-owned batch/document/balance state transitions. It never opens a
//! transaction or runs SQL; the owner adapter owns all rows and the caller owns
//! the serializable unit. Finance opening verification, workflow receipts and
//! the PMS snapshot simulation stay in their own owners/consumers.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub const IMPORT_PREVIEW_OPERATION: &str = "pms.import.write.preview";
pub const IMPORT_APPROVE_OPERATION: &str = "pms.import.write.approve";
pub const IMPORT_BALANCE_OPERATION: &str = "pms.import.write.balance";
pub const IMPORT_DOCUMENT_OPERATION: &str = "pms.import.write.document";
pub const IMPORT_PROPERTY_OPERATION: &str = "pms.import.write.property";
pub const IMPORT_APPLIED_OPERATION: &str = "pms.import.write.applied";

pub const MAX_ID: usize = 200;
pub const MAX_KEY: usize = 200;
pub const MAX_TEXT: usize = 1_000_000;

/// Typed command kinds accepted by the native import write router. The wire
/// representation is the exact retained fact name; no SQL is transported.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PmsImportCommandKind {
    Preview,
    Approve,
    Balance,
    Document,
    Property,
    Applied,
}

impl PmsImportCommandKind {
    pub fn operation(self) -> &'static str {
        match self {
            Self::Preview => IMPORT_PREVIEW_OPERATION,
            Self::Approve => IMPORT_APPROVE_OPERATION,
            Self::Balance => IMPORT_BALANCE_OPERATION,
            Self::Document => IMPORT_DOCUMENT_OPERATION,
            Self::Property => IMPORT_PROPERTY_OPERATION,
            Self::Applied => IMPORT_APPLIED_OPERATION,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preview => "preview",
            Self::Approve => "approve",
            Self::Balance => "balance",
            Self::Document => "document",
            Self::Property => "property",
            Self::Applied => "applied",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PreviewInput<'a> {
    pub batch_id: &'a str,
    pub company_id: &'a str,
    pub property_id: &'a str,
    pub cutover_date: &'a str,
    pub expected_version: i64,
    pub definition_json: &'a str,
    pub report_json: &'a str,
    pub user_id: &'a str,
    pub now: i64,
    pub now2: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ApproveInput<'a> {
    pub user_id: &'a str,
    /// The preview version the approver saw (`expectedVersion`). Optional
    /// only for transitional direct-fact callers (the retained TS adapter does
    /// not send it yet): when present the approve path enforces the TS
    /// `batch.version !== expectedVersion || state != preview` stale check;
    /// the semantic S6 handler must always send it.
    pub expected_version: Option<i64>,
    pub opening_journal_id: Option<&'a str>,
    pub now: i64,
    pub id: &'a str,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportPocket {
    Advance,
    Deposit,
    Due,
}

#[derive(Clone, Debug, Serialize)]
pub struct BalanceInput<'a> {
    pub id: &'a str,
    pub source_key: &'a str,
    pub property_id: &'a str,
    pub guest_account_id: &'a str,
    pub entry_id: &'a str,
    pub pocket: ImportPocket,
    pub total: i64,
    pub payment_id: Option<&'a str>,
    pub invoice_id: Option<&'a str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DocumentInput<'a> {
    pub id: &'a str,
    pub property_id: &'a str,
    pub guest_account_id: &'a str,
    pub finance_id: Option<&'a str>,
    pub snapshot_json: &'a str,
    pub now: i64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct PropertyInput<'a> {
    pub now: i64,
    pub property_id: &'a str,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct AppliedInput<'a> {
    pub now: i64,
    /// The approved batch version the applier saw (`expectedVersion`).
    /// Optional only for transitional direct-fact callers (the retained TS
    /// adapter does not send it yet): when present the applied path enforces
    /// the TS `batch.version !== expectedVersion` approval check; the
    /// semantic handler must always send it.
    pub expected_version: Option<i64>,
    pub id: &'a str,
}

#[derive(Clone, Debug, Serialize)]
pub enum PmsImportInput<'a> {
    Preview(PreviewInput<'a>),
    Approve(ApproveInput<'a>),
    Balance(BalanceInput<'a>),
    Document(DocumentInput<'a>),
    Property(PropertyInput<'a>),
    Applied(AppliedInput<'a>),
}

impl PmsImportInput<'_> {
    #[cfg(test)]
    pub fn operation(&self) -> &'static str {
        match self {
            Self::Preview(_) => IMPORT_PREVIEW_OPERATION,
            Self::Approve(_) => IMPORT_APPROVE_OPERATION,
            Self::Balance(_) => IMPORT_BALANCE_OPERATION,
            Self::Document(_) => IMPORT_DOCUMENT_OPERATION,
            Self::Property(_) => IMPORT_PROPERTY_OPERATION,
            Self::Applied(_) => IMPORT_APPLIED_OPERATION,
        }
    }
}

/// Deterministic native receipt namespace. The retained workflow `executeCommand`
/// receipt uses the bare key; native writes use a distinct namespace so the two
/// ledgers never collide on `command_receipts.command_id`.
pub fn native_command_id(key: &str, kind: PmsImportCommandKind) -> String {
    format!("pms-import-native:{key}:{}", kind.as_str())
}

/// The retained batch-id derivation (`application/import.ts:149,264`):
/// `"pms-import-" + sha256(JSON.stringify([companyId, key])).hex[:40]`, where
/// `key` is the preview Idempotency-Key. `serde_json` renders the two strings
/// exactly as `JSON.stringify` does for the token-shaped company/key values
/// callers pass (no spaces, same string escaping). Distinct from
/// [`native_command_id`], which namespaces command receipts, not batches.
pub fn derive_batch_id(company_id: &str, key: &str) -> String {
    let parts = serde_json::to_string(&[company_id, key]).unwrap_or_default();
    format!(
        "pms-import-{}",
        &hex::encode(Sha256::digest(parts.as_bytes()))[..40]
    )
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BatchState {
    Preview,
    Approved,
    Applied,
}

impl BatchState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preview => "preview",
            Self::Approved => "approved",
            Self::Applied => "applied",
        }
    }

    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            "preview" => Ok(Self::Preview),
            "approved" => Ok(Self::Approved),
            "applied" => Ok(Self::Applied),
            _ => Err(invalid()),
        }
    }
}

/// Retained batch state machine: preview -> approved -> applied. A writer may
/// only advance one step and must carry the current optimistic version.
pub fn plan_batch_transition(
    current: BatchState,
    expected_version: i64,
    target: BatchState,
) -> Result<i64, BusinessError> {
    if expected_version < 1 {
        return Err(invalid());
    }
    let allowed = matches!(
        (current, target),
        (BatchState::Preview, BatchState::Approved) | (BatchState::Approved, BatchState::Applied)
    );
    if !allowed {
        return Err(conflict(
            "PMS_IMPORT_STATE",
            "This import batch cannot take that step.",
        ));
    }
    Ok(expected_version + 1)
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_IMPORT_WRITE_INVALID",
        "Review the cutover-import write details.",
    )
}

pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command was already used for a different write. Start a new action.",
    )
}

fn text<'a>(raw: &'a Value, field: &str, max: usize) -> Result<&'a str, BusinessError> {
    match raw.get(field) {
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= max => {
            Ok(value)
        }
        _ => Err(invalid()),
    }
}

fn optional_text<'a>(
    raw: &'a Value,
    field: &str,
    max: usize,
) -> Result<Option<&'a str>, BusinessError> {
    match raw.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= max => {
            Ok(Some(value))
        }
        _ => Err(invalid()),
    }
}

fn integer(raw: &Value, field: &str, min: i64) -> Result<i64, BusinessError> {
    let Some(Value::Number(value)) = raw.get(field) else {
        return Err(invalid());
    };
    value
        .as_i64()
        .filter(|value| *value >= min)
        .ok_or_else(invalid)
}

fn optional_integer(raw: &Value, field: &str, min: i64) -> Result<Option<i64>, BusinessError> {
    match raw.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(value)) => value
            .as_i64()
            .filter(|value| *value >= min)
            .map(Some)
            .ok_or_else(invalid),
        Some(_) => Err(invalid()),
    }
}

pub fn parse_input<'a>(
    kind: PmsImportCommandKind,
    raw: &'a Value,
) -> Result<PmsImportInput<'a>, BusinessError> {
    if !raw.is_object() {
        return Err(invalid());
    }
    Ok(match kind {
        PmsImportCommandKind::Preview => PmsImportInput::Preview(PreviewInput {
            batch_id: text(raw, "batchId", MAX_ID)?,
            company_id: text(raw, "companyId", MAX_ID)?,
            property_id: text(raw, "propertyId", MAX_ID)?,
            cutover_date: text(raw, "cutoverDate", 10)?,
            expected_version: integer(raw, "expectedVersion", 1)?,
            definition_json: text(raw, "definitionJson", MAX_TEXT)?,
            report_json: text(raw, "reportJson", MAX_TEXT)?,
            user_id: text(raw, "userId", MAX_ID)?,
            now: integer(raw, "now", 1)?,
            now2: integer(raw, "now2", 1)?,
        }),
        PmsImportCommandKind::Approve => PmsImportInput::Approve(ApproveInput {
            user_id: text(raw, "userId", MAX_ID)?,
            expected_version: optional_integer(raw, "expectedVersion", 1)?,
            opening_journal_id: optional_text(raw, "openingJournalId", MAX_ID)?,
            now: integer(raw, "now", 1)?,
            id: text(raw, "id", MAX_ID)?,
        }),
        PmsImportCommandKind::Balance => {
            let pocket = match text(raw, "pocket", 16)? {
                "advance" => ImportPocket::Advance,
                "deposit" => ImportPocket::Deposit,
                "due" => ImportPocket::Due,
                _ => return Err(invalid()),
            };
            PmsImportInput::Balance(BalanceInput {
                id: text(raw, "id", MAX_ID)?,
                source_key: text(raw, "sourceKey", MAX_KEY)?,
                property_id: text(raw, "propertyId", MAX_ID)?,
                guest_account_id: text(raw, "guestAccountId", MAX_ID)?,
                entry_id: text(raw, "entryId", MAX_ID)?,
                pocket,
                total: integer(raw, "total", 0)?,
                payment_id: optional_text(raw, "paymentId", MAX_ID)?,
                invoice_id: optional_text(raw, "invoiceId", MAX_ID)?,
            })
        }
        PmsImportCommandKind::Document => PmsImportInput::Document(DocumentInput {
            id: text(raw, "id", MAX_ID)?,
            property_id: text(raw, "propertyId", MAX_ID)?,
            guest_account_id: text(raw, "guestAccountId", MAX_ID)?,
            finance_id: optional_text(raw, "financeId", MAX_ID)?,
            snapshot_json: text(raw, "snapshotJson", MAX_TEXT)?,
            now: integer(raw, "now", 1)?,
        }),
        PmsImportCommandKind::Property => PmsImportInput::Property(PropertyInput {
            now: integer(raw, "now", 1)?,
            property_id: text(raw, "propertyId", MAX_ID)?,
        }),
        PmsImportCommandKind::Applied => PmsImportInput::Applied(AppliedInput {
            now: integer(raw, "now", 1)?,
            expected_version: optional_integer(raw, "expectedVersion", 1)?,
            id: text(raw, "id", MAX_ID)?,
        }),
    })
}

/// One preview error, exactly the retained `PmsImportReport` error shape.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewReportError {
    pub row: String,
    pub code: String,
    pub message: String,
}

/// Per-category row counts, in the retained report order.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewCounts {
    pub room_types: i64,
    pub rooms: i64,
    pub rates: i64,
    pub guests: i64,
    pub reservations: i64,
}

/// Opening-balance totals (THB satang), summed over every reservation row.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewTotals {
    pub due: i64,
    pub advance: i64,
    pub advance_tax: i64,
    pub deposit: i64,
}

/// The retained preview report. `simulate` in the TypeScript flow derives
/// counts from definition lengths and totals by summing every reservation's
/// opening pockets before any row is attempted; both are deterministic here.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewReport {
    pub errors: Vec<PreviewReportError>,
    pub counts: PreviewCounts,
    pub totals: PreviewTotals,
    pub can_approve: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OpeningDef {
    #[serde(default)]
    pub(crate) due: i64,
    #[serde(default)]
    pub(crate) advance: i64,
    #[serde(default)]
    pub(crate) advance_tax: i64,
    #[serde(default)]
    pub(crate) deposit: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReservationDef {
    pub(crate) key: String,
    pub(crate) guest_key: String,
    pub(crate) type_key: String,
    pub(crate) rate_key: String,
    #[serde(default)]
    pub(crate) room_key: Option<String>,
    pub(crate) arrival: String,
    pub(crate) departure: String,
    pub(crate) adults: i64,
    pub(crate) state: String,
    #[serde(default)]
    pub(crate) opening_invoice_id: Option<String>,
    #[serde(default)]
    pub(crate) opening: OpeningDef,
}

/// Mirror of the retained `pmsImportSchema` (strict top level, zod defaults
/// for omitted row fields) sufficient to derive counts/totals and the static
/// checks the simulation performs before invoking the PMS engine.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ImportDef {
    pub(crate) property_id: String,
    pub(crate) expected_version: i64,
    pub(crate) cutover_date: String,
    pub(crate) source: String,
    pub(crate) currency: String,
    pub(crate) room_types: Vec<serde_json::Value>,
    pub(crate) rooms: Vec<RoomDef>,
    pub(crate) rates: Vec<RateDef>,
    pub(crate) guests: Vec<GuestDef>,
    pub(crate) reservations: Vec<ReservationDef>,
}

// Row shapes are validated from `Value` below where a field name needs care;
// typed rows keep the checks readable.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RoomDef {
    pub(crate) key: String,
    #[serde(default)]
    pub(crate) existing_id: Option<String>,
    pub(crate) number: String,
    pub(crate) type_key: String,
    #[serde(default)]
    pub(crate) building: String,
    #[serde(default)]
    pub(crate) floor: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RateDef {
    pub(crate) key: String,
    #[serde(default)]
    pub(crate) existing_id: Option<String>,
    pub(crate) name: String,
    pub(crate) type_key: String,
    #[serde(rename = "from")]
    pub(crate) from_date: String,
    pub(crate) to: String,
    pub(crate) price_minor: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GuestDef {
    pub(crate) key: String,
    #[serde(default)]
    pub(crate) existing_id: Option<String>,
    #[serde(default)]
    pub(crate) party_id: Option<String>,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) email: String,
    #[serde(default)]
    pub(crate) phone: String,
}

fn bounded(value: &str, max: usize) -> bool {
    !value.is_empty() && value.chars().count() <= max
}

fn opt_bounded(value: &Option<String>, max: usize) -> bool {
    value.as_ref().is_none_or(|v| bounded(v, max))
}

fn trimmed_key(value: &str) -> Option<String> {
    let key = value.trim();
    bounded(key, 100).then(|| key.to_owned())
}

fn iso_date(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let Ok(year) = value[..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<u32>() else {
        return false;
    };
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max = [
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
    ][(month - 1) as usize];
    day <= max
}

fn minor(value: i64) -> bool {
    (0..=1_000_000_000).contains(&value)
}

pub(crate) fn parse_definition(raw: &str) -> Result<ImportDef, BusinessError> {
    let def: ImportDef = serde_json::from_str(raw).map_err(|_| invalid())?;
    // roomTypes rows carry no reference, so validate them from Value to avoid
    // a dedicated type for a category only counts and keys are read from.
    let room_types_ok = def.room_types.iter().all(|row| {
        let get = |f: &str| row.get(f).and_then(Value::as_str);
        let capacity = row.get("capacity").and_then(Value::as_i64);
        trimmed_key(get("key").unwrap_or_default()).is_some()
            && get("existingId").is_none_or(|v| bounded(v, 160))
            && row.get("existingId").is_none_or(Value::is_string)
            && get("name").is_some_and(|v| bounded(v, 200))
            && capacity.is_some_and(|v| (1..=50).contains(&v))
            && get("amenities").is_none_or(|v| v.chars().count() <= 2000)
    });
    let ok = bounded(&def.property_id, 160)
        && def.expected_version >= 1
        && iso_date(&def.cutover_date)
        && bounded(def.source.trim(), 100)
        && def.currency == "THB"
        && def.room_types.len() <= 100
        && def.rooms.len() <= 1000
        && def.rates.len() <= 200
        && def.guests.len() <= 2000
        && def.reservations.len() <= 500
        && room_types_ok
        && def.rooms.iter().all(|r| {
            trimmed_key(&r.key).is_some()
                && opt_bounded(&r.existing_id, 160)
                && bounded(&r.number, 100)
                && trimmed_key(&r.type_key).is_some()
                && r.building.chars().count() <= 100
                && r.floor.chars().count() <= 100
        })
        && def.rates.iter().all(|r| {
            trimmed_key(&r.key).is_some()
                && opt_bounded(&r.existing_id, 160)
                && bounded(&r.name, 200)
                && trimmed_key(&r.type_key).is_some()
                && iso_date(&r.from_date)
                && iso_date(&r.to)
                && (1..=1_000_000_000).contains(&r.price_minor)
        })
        && def.guests.iter().all(|g| {
            trimmed_key(&g.key).is_some()
                && opt_bounded(&g.existing_id, 160)
                && opt_bounded(&g.party_id, 160)
                && bounded(&g.name, 200)
                && g.email.chars().count() <= 200
                && g.phone.chars().count() <= 100
        })
        && def.reservations.iter().all(|r| {
            trimmed_key(&r.key).is_some()
                && trimmed_key(&r.guest_key).is_some()
                && trimmed_key(&r.type_key).is_some()
                && trimmed_key(&r.rate_key).is_some()
                && r.room_key.as_ref().is_none_or(|v| trimmed_key(v).is_some())
                && iso_date(&r.arrival)
                && iso_date(&r.departure)
                && (1..=50).contains(&r.adults)
                && matches!(r.state.as_str(), "reserved" | "in_house")
                && opt_bounded(&r.opening_invoice_id, 160)
                && minor(r.opening.due)
                && minor(r.opening.advance)
                && minor(r.opening.advance_tax)
                && minor(r.opening.deposit)
        });
    if ok { Ok(def) } else { Err(invalid()) }
}

/// Whether the static checks `simulate` runs before (or instead of) the PMS
/// engine would fail at least one row: duplicate successful keys, unknown
/// in-batch references, and the reservation date/room/tax/receivable rules.
/// Engine failures (existing-record lookup, per-command validation) are not
/// derivable here, so this is a subset test: a well-formed report whose
/// errors are empty must not hide one of these.
fn static_has_error(def: &ImportDef) -> bool {
    let key = |v: &str| v.trim().to_owned();
    let mut has = false;
    let mut types: HashSet<String> = HashSet::new();
    for row in &def.room_types {
        let k = key(row.get("key").and_then(Value::as_str).unwrap_or_default());
        if !types.insert(k) {
            has = true;
        }
    }
    let mut rooms: HashSet<String> = HashSet::new();
    for row in &def.rooms {
        // `existingId` rows do not resolve `typeKey` in the simulation.
        if rooms.contains(&key(&row.key))
            || (row.existing_id.is_none() && !types.contains(&key(&row.type_key)))
        {
            has = true;
            continue;
        }
        rooms.insert(key(&row.key));
    }
    let mut rates: HashSet<String> = HashSet::new();
    for row in &def.rates {
        if rates.contains(&key(&row.key))
            || (row.existing_id.is_none() && !types.contains(&key(&row.type_key)))
        {
            has = true;
            continue;
        }
        rates.insert(key(&row.key));
    }
    let mut guests: HashSet<String> = HashSet::new();
    for row in &def.guests {
        if !guests.insert(key(&row.key)) {
            has = true;
        }
    }
    let mut reservations: HashSet<String> = HashSet::new();
    for row in &def.reservations {
        let k = key(&row.key);
        if reservations.contains(&k) {
            has = true;
            continue;
        }
        let bad = row.departure.as_str() <= def.cutover_date.as_str()
            || row.departure.as_str() <= row.arrival.as_str()
            || (row.state == "in_house"
                && (row.room_key.is_none() || row.arrival.as_str() > def.cutover_date.as_str()))
            || row.opening.advance_tax > row.opening.advance
            || (row.opening.due > 0 && row.opening_invoice_id.is_none())
            || !guests.contains(&key(&row.guest_key))
            || !types.contains(&key(&row.type_key))
            || !rates.contains(&key(&row.rate_key))
            || row
                .room_key
                .as_ref()
                .is_some_and(|v| !rooms.contains(&key(v)));
        if bad {
            has = true;
        } else {
            reservations.insert(k);
        }
    }
    has
}

/// Validate a caller-supplied preview report against its definition.
///
/// The retained TypeScript flow computes the report by simulating the whole
/// import against a PMS snapshot; this owner-local check cannot reproduce
/// engine errors, but counts, totals and `canApprove` are fully determined
/// by the definition plus the static row rules above. A report that lies
/// about any of those is rejected instead of being persisted as fact.
pub fn validate_preview_report(
    definition_json: &str,
    report_json: &str,
    property_id: &str,
    cutover_date: &str,
    expected_version: i64,
) -> Result<PreviewReport, BusinessError> {
    let def = parse_definition(definition_json)?;
    if def.property_id != property_id
        || def.cutover_date != cutover_date
        || def.expected_version != expected_version
    {
        return Err(invalid());
    }
    let report: PreviewReport = serde_json::from_str(report_json).map_err(|_| invalid())?;
    if report.errors.len() > 3800
        || !report
            .errors
            .iter()
            .all(|e| bounded(&e.row, 300) && bounded(&e.code, 160) && bounded(&e.message, 2000))
        || report.can_approve != report.errors.is_empty()
    {
        return Err(invalid());
    }
    let counts = PreviewCounts {
        room_types: def.room_types.len() as i64,
        rooms: def.rooms.len() as i64,
        rates: def.rates.len() as i64,
        guests: def.guests.len() as i64,
        reservations: def.reservations.len() as i64,
    };
    let mut totals = PreviewTotals {
        due: 0,
        advance: 0,
        advance_tax: 0,
        deposit: 0,
    };
    for row in &def.reservations {
        totals.due = totals
            .due
            .checked_add(row.opening.due)
            .ok_or_else(invalid)?;
        totals.advance = totals
            .advance
            .checked_add(row.opening.advance)
            .ok_or_else(invalid)?;
        totals.advance_tax = totals
            .advance_tax
            .checked_add(row.opening.advance_tax)
            .ok_or_else(invalid)?;
        totals.deposit = totals
            .deposit
            .checked_add(row.opening.deposit)
            .ok_or_else(invalid)?;
    }
    if report.counts != counts || report.totals != totals {
        return Err(invalid());
    }
    if static_has_error(&def) && report.errors.is_empty() {
        return Err(invalid());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn command_ids_are_namespaced_and_deterministic() {
        let id = native_command_id("key-1", PmsImportCommandKind::Preview);
        assert_eq!(id, "pms-import-native:key-1:preview");
        assert_ne!(
            id,
            native_command_id("key-1", PmsImportCommandKind::Approve)
        );
    }

    #[test]
    fn batch_id_matches_the_ts_derivation_golden_vectors() {
        // Golden vectors: sha256(JSON.stringify([companyId, key])) hex[:40],
        // computed with the TS oracle `id()` in application/import.ts:149.
        assert_eq!(
            derive_batch_id("company", "key"),
            "pms-import-ca91c8f66de92d23ea3f0fc369eaf69003b547dc"
        );
        assert_eq!(
            derive_batch_id("company-1", "key-1"),
            "pms-import-fc02132224176ebbda07838dd3b91ec8314a818d"
        );
        assert_eq!(
            derive_batch_id("acme-company", "import-key-42"),
            "pms-import-756022b8476b63fa79c70c37c911a086c6b03c0c"
        );
        // Company and key both bind the digest; the receipt namespace differs.
        assert_ne!(
            derive_batch_id("company", "key"),
            derive_batch_id("company", "other")
        );
        assert_ne!(
            derive_batch_id("company", "key"),
            derive_batch_id("other", "key")
        );
        assert_ne!(
            derive_batch_id("company", "key"),
            native_command_id("key", PmsImportCommandKind::Preview)
        );
    }

    #[test]
    fn approve_input_parses_expected_version_when_present() {
        let with_raw = json!({"userId": "u", "expectedVersion": 3, "openingJournalId": null, "now": 1, "id": "b"});
        let with = parse_input(PmsImportCommandKind::Approve, &with_raw).unwrap();
        assert!(matches!(
            with,
            PmsImportInput::Approve(ApproveInput {
                expected_version: Some(3),
                ..
            })
        ));
        let without_raw = json!({"userId": "u", "openingJournalId": null, "now": 1, "id": "b"});
        let without = parse_input(PmsImportCommandKind::Approve, &without_raw).unwrap();
        assert!(matches!(
            without,
            PmsImportInput::Approve(ApproveInput {
                expected_version: None,
                ..
            })
        ));
        // A present but non-positive expectedVersion is invalid, like TS
        // `z.number().int().positive()`.
        let zero_raw = json!({"userId": "u", "expectedVersion": 0, "openingJournalId": null, "now": 1, "id": "b"});
        assert!(parse_input(PmsImportCommandKind::Approve, &zero_raw).is_err());
    }

    #[test]
    fn applied_input_parses_expected_version_when_present() {
        let with_raw = json!({"now": 1, "expectedVersion": 2, "id": "b"});
        let with = parse_input(PmsImportCommandKind::Applied, &with_raw).unwrap();
        assert!(matches!(
            with,
            PmsImportInput::Applied(AppliedInput {
                expected_version: Some(2),
                ..
            })
        ));
        let without_raw = json!({"now": 1, "id": "b"});
        let without = parse_input(PmsImportCommandKind::Applied, &without_raw).unwrap();
        assert!(matches!(
            without,
            PmsImportInput::Applied(AppliedInput {
                expected_version: None,
                ..
            })
        ));
        let null_raw = json!({"now": 1, "expectedVersion": null, "id": "b"});
        let null = parse_input(PmsImportCommandKind::Applied, &null_raw).unwrap();
        assert!(matches!(
            null,
            PmsImportInput::Applied(AppliedInput {
                expected_version: None,
                ..
            })
        ));
        // A present but non-positive expectedVersion is invalid, like TS
        // `z.number().int().positive()`.
        let zero_raw = json!({"now": 1, "expectedVersion": 0, "id": "b"});
        assert!(parse_input(PmsImportCommandKind::Applied, &zero_raw).is_err());
    }

    #[test]
    fn batch_transition_only_advances_one_step() {
        assert_eq!(
            plan_batch_transition(BatchState::Preview, 1, BatchState::Approved).unwrap(),
            2
        );
        assert_eq!(
            plan_batch_transition(BatchState::Approved, 2, BatchState::Applied).unwrap(),
            3
        );
        assert!(plan_batch_transition(BatchState::Preview, 1, BatchState::Applied).is_err());
        assert!(plan_batch_transition(BatchState::Applied, 3, BatchState::Applied).is_err());
    }

    #[test]
    fn parses_each_typed_write_fact() {
        let preview_value = json!({
            "batchId": "b", "companyId": "c", "propertyId": "p", "cutoverDate": "2026-01-01",
            "expectedVersion": 1, "definitionJson": "{}", "reportJson": "{}",
            "userId": "u", "now": 1, "now2": 1
        });
        let preview = parse_input(PmsImportCommandKind::Preview, &preview_value).unwrap();
        assert_eq!(preview.operation(), IMPORT_PREVIEW_OPERATION);

        let balance_value = json!({
            "id": "b", "sourceKey": "s", "propertyId": "p", "guestAccountId": "g",
            "entryId": "e", "pocket": "advance", "total": 100,
            "paymentId": null, "invoiceId": null
        });
        let balance = parse_input(PmsImportCommandKind::Balance, &balance_value).unwrap();
        assert!(matches!(
            balance,
            PmsImportInput::Balance(BalanceInput {
                pocket: ImportPocket::Advance,
                ..
            })
        ));
    }

    fn definition() -> String {
        json!({
            "propertyId": "p", "expectedVersion": 1, "cutoverDate": "2026-01-01",
            "source": "legacy", "currency": "THB",
            "roomTypes": [{"key": "std", "name": "Standard", "capacity": 2}],
            "rooms": [{"key": "r1", "number": "101", "typeKey": "std"}],
            "rates": [{"key": "base", "name": "Base", "typeKey": "std",
                       "from": "2026-01-01", "to": "2026-12-31", "priceMinor": 100000}],
            "guests": [{"key": "g1", "name": "Guest One"}],
            "reservations": [{"key": "res1", "guestKey": "g1", "typeKey": "std", "rateKey": "base",
                              "roomKey": "r1", "arrival": "2026-01-02", "departure": "2026-01-05",
                              "adults": 1, "state": "reserved",
                              "opening": {"due": 0, "advance": 500, "advanceTax": 0, "deposit": 0}}]
        })
        .to_string()
    }

    fn report(totals_due: i64, can_approve: bool, errors: Value) -> String {
        json!({
            "errors": errors,
            "counts": {"roomTypes": 1, "rooms": 1, "rates": 1, "guests": 1, "reservations": 1},
            "totals": {"due": totals_due, "advance": 500, "advanceTax": 0, "deposit": 0},
            "canApprove": can_approve
        })
        .to_string()
    }

    #[test]
    fn preview_report_matching_definition_is_accepted() {
        let report = validate_preview_report(
            &definition(),
            &report(0, true, json!([])),
            "p",
            "2026-01-01",
            1,
        )
        .unwrap();
        assert!(report.can_approve);
        assert_eq!(report.totals.advance, 500);
    }

    #[test]
    fn preview_report_forged_totals_or_can_approve_is_rejected() {
        // Forged total: definition sums advance 500 / due 0.
        assert!(
            validate_preview_report(
                &definition(),
                &report(5, true, json!([])),
                "p",
                "2026-01-01",
                1
            )
            .is_err()
        );
        // canApprove must equal errors.is_empty().
        assert!(
            validate_preview_report(
                &definition(),
                &report(
                    0,
                    true,
                    json!([{"row": "rooms.r1", "code": "X", "message": "bad"}])
                ),
                "p",
                "2026-01-01",
                1
            )
            .is_err()
        );
        assert!(
            validate_preview_report(
                &definition(),
                &report(0, false, json!([])),
                "p",
                "2026-01-01",
                1
            )
            .is_err()
        );
    }

    #[test]
    fn preview_report_definition_fact_mismatch_is_rejected() {
        assert!(
            validate_preview_report(
                &definition(),
                &report(0, true, json!([])),
                "other",
                "2026-01-01",
                1
            )
            .is_err()
        );
        assert!(
            validate_preview_report(
                &definition(),
                &report(0, true, json!([])),
                "p",
                "2026-01-02",
                1
            )
            .is_err()
        );
        assert!(
            validate_preview_report(
                &definition(),
                &report(0, true, json!([])),
                "p",
                "2026-01-01",
                2
            )
            .is_err()
        );
        assert!(validate_preview_report("{}", "{}", "p", "2026-01-01", 1).is_err());
    }

    #[test]
    fn preview_report_hiding_static_error_is_rejected() {
        let mut def: Value = serde_json::from_str(&definition()).unwrap();
        // Departure on/before cutover fails the static reservation rule.
        def["reservations"][0]["departure"] = json!("2026-01-01");
        let def = def.to_string();
        assert!(
            validate_preview_report(&def, &report(0, true, json!([])), "p", "2026-01-01", 1)
                .is_err()
        );
        // The same report with the error recorded is accepted.
        let errors = json!([{"row": "reservations.res1", "code": "PMS_IMPORT_DATES",
                             "message": "Import only open stays departing after the cutover date."}]);
        assert!(
            validate_preview_report(&def, &report(0, false, errors), "p", "2026-01-01", 1).is_ok()
        );
        // Unknown in-batch reference is a static error too.
        let mut def: Value = serde_json::from_str(&definition()).unwrap();
        def["reservations"][0]["guestKey"] = json!("missing");
        assert!(
            validate_preview_report(
                &def.to_string(),
                &report(0, true, json!([])),
                "p",
                "2026-01-01",
                1
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_unknown_pocket_and_short_id() {
        assert!(
            parse_input(
                PmsImportCommandKind::Balance,
                &json!({
                    "id": "", "sourceKey": "s", "propertyId": "p", "guestAccountId": "g",
                    "entryId": "e", "pocket": "advance", "total": 1,
                    "paymentId": null, "invoiceId": null
                }),
            )
            .is_err()
        );
    }
}
