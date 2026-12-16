//! Native PMS cutover-import simulation planners (pure, phase 1).
//!
//! This mirrors the retained simulation (`application/import.ts:151-246`)
//! row semantics for the two engine commands that have no Rust planner yet:
//! `rate.save` and `guest.save` (`pms-engine.ts:696-789`). It also carries
//! the reservation opening rules (`import.ts:204-211`), the synthetic
//! opening entries and link shape (`import.ts:232-240`) and the
//! import-deterministic id derivation (`import.ts:149,169,236,368,372`)
//! the apply flow needs. Everything operates on an in-memory snapshot
//! (`room_board::PmsRecord` rows); there is no SQL, no command wiring and
//! no posting/document effect, so the retained `PMS_IMPORT_POSTING`
//! prohibition holds structurally: planners return record mutations only.
//!
//! Category order, duplicate handling, per-row rollback and the
//! `existingId` short-circuit follow `simulate`/`row` exactly; see
//! [`simulate_row`]. Record payloads follow the engine's Zod defaults, so
//! a planned record is the JSON the retained flow would persist (absent
//! optional fields are omitted, never `null`; an update payload carries
//! its own `id`, an insert does not).
//!
//! Abort semantics mirror the retained flow exactly (S3b):
//! shape violations the TS engine rejects with a ZodError, a missing
//! `existingId` record (the plain `Error` from `record()`), and an
//! over-long `dates()` range are *abort-class* — [`SimulateError::abort`]
//! is set and [`simulate_import`] propagates them, returning no report.
//! Semantic engine/business failures (`PmsError`/`ApiError` in TS) are
//! collect-class: `row()` rolls the snapshot back and records them in
//! the report. Standalone planners return the same classes; callers
//! composing rows themselves must honour `abort` the same way.
//!
//! [`simulate_import`] runs every category end to end (S3c): reservation
//! rows run the opening rules, `reservation.create`, `stay.assign` (when a
//! room key is present) and the manual opening mutations (arrival rewrite,
//! in-house state/`checkedInAt`/segments, reservation history overwrite,
//! guest-account `partyId` + opening pockets), then synthesize the opening
//! entries and collect the `links` list, exactly as `import.ts:200-242`.
//! The room booking policy is planned when the caller supplies
//! [`BookingPolicyFacts`] (the `config.booking` projection of
//! `domain::property_cutover`): per-line `roomPolicy` and the top-level
//! earliest-deadline policy join the quote string between `inclusions`
//! and `nights` (per line) and after `dueAtHotel` (top level), exactly as
//! `JSON.stringify(bookingQuote(...))` renders them, and the muted
//! earliest policy and each line's own policy stamp the reservation and
//! stay records (`pms-engine.ts:862,918`). Absent facts keep the retained
//! no-`config.booking` path verbatim. Wall-clock deadlines resolve
//! through the [`LocalDeadlinePort`]; the shipped [`JiffLocalDeadline`]
//! resolves general IANA zones from the bundled tzdb, replicating the
//! retained iteration (see the port's docs).
//!
//! Remaining gaps, all fail-closed or unreachable behind the retained
//! cutover gate: property state gates (`closing`/`setup`/not-open) are the
//! preview wiring's `checkCutover` precondition, not planner checks; and
//! record reads over sparse legacy rows use the JS-truthiness helpers'
//! defaults.
use super::pms_import::PreviewReportError;
use super::room_board::{PmsRecord, cp_len, ecma_trim, parse_date};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;

pub use super::quote::{BookingPolicyFacts, JiffLocalDeadline, LocalDeadlinePort};
use super::quote::{ONLINE_PAYMENT_TEXT, PAY_AT_HOTEL_TEXT, RoomPolicy, json_string};

/// Retained `textField` / `moneyField` / `idField` bounds (`domain/pms.ts`).
pub const MAX_TEXT: usize = 2_000;
pub const MAX_ID: usize = 128;
pub const MAX_MONEY: i64 = 99_999_999_999;

/// A simulation row failure: the exact `code`/`message` the retained
/// report records (`{row: "<category>.<key>", code, message}`), plus the
/// failure kind the HTTP layer would map it to. Messages are owned
/// strings because the TS messages interpolate the source key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimulateError {
    pub kind: FailureKind,
    pub code: String,
    pub message: String,
    /// Abort-class (TS: a non-business error `row()` rethrows, failing
    /// the whole simulation) versus collect-class (TS: `PmsError` /
    /// business error recorded in the report). Structural/Zod-shaped
    /// failures and missing `existingId` records are abort-class;
    /// semantic engine failures are collect-class.
    pub abort: bool,
}

impl SimulateError {
    pub fn new(kind: FailureKind, code: &str, message: String) -> Self {
        Self {
            kind,
            code: code.to_owned(),
            message,
            abort: false,
        }
    }

    /// An abort-class failure: [`simulate_import`] returns it directly
    /// instead of recording a report row.
    pub fn aborting(kind: FailureKind, code: &str, message: String) -> Self {
        Self {
            kind,
            code: code.to_owned(),
            message,
            abort: true,
        }
    }

    /// Structural (Zod-shaped) rejection: abort-class, mirroring the TS
    /// engine's ZodError escaping `row()` (`import.ts:181-184`).
    pub fn invalid(message: &str) -> Self {
        Self::aborting(
            FailureKind::InvalidInput,
            "PMS_IMPORT_SIMULATE_INVALID",
            message.to_owned(),
        )
    }

    pub fn conflict(code: &str, message: String) -> Self {
        Self::new(FailureKind::Conflict, code, message)
    }

    /// The report row for this failure under the retained `"<category>.<key>"`
    /// label (`import.ts:185`).
    pub fn to_report_error(&self, category: &str, key: &str) -> PreviewReportError {
        PreviewReportError {
            row: format!("{category}.{key}"),
            code: self.code.clone(),
            message: self.message.clone(),
        }
    }
}

impl SimulateError {
    /// The [`BusinessError`] an abort-class failure surfaces as at the
    /// command boundary (the retained simulation throws it out of the
    /// whole import command). `BusinessError` carries only static
    /// code/message text, so the abort constructors' closed code set is
    /// matched back to its static literals; the structural messages are
    /// the planners' static texts, preserved verbatim where known.
    pub fn abort_business_error(&self) -> BusinessError {
        match self.code.as_str() {
            "PMS_RECORD_NOT_FOUND" => BusinessError::new(
                FailureKind::NotFound,
                "PMS_RECORD_NOT_FOUND",
                "PMS_RECORD_NOT_FOUND",
            ),
            "PMS_STAY_TOO_LONG" => BusinessError::new(
                FailureKind::Unavailable,
                "PMS_STAY_TOO_LONG",
                "PMS_STAY_TOO_LONG",
            ),
            "PMS_IMPORT_SIMULATE_INVALID" => {
                let message = match self.message.as_str() {
                    "Invalid collection method" => "Invalid collection method",
                    "Invalid collection policy" => "Invalid collection policy",
                    "Invalid child bands" => "Invalid child bands",
                    "Child age range is reversed" => "Child age range is reversed",
                    "Child age ranges overlap" => "Child age ranges overlap",
                    "Review the rate details" => "Review the rate details",
                    "Review the guest details" => "Review the guest details",
                    "Review the room type details" => "Review the room type details",
                    "Review the room details" => "Review the room details",
                    "Review the reservation details" => "Review the reservation details",
                    "Review the stay assignment" => "Review the stay assignment",
                    "Missing reservation uuid" => "Missing reservation uuid",
                    "Invalid block picked stays" => "Invalid block picked stays",
                    "Invalid reservation history" => "Invalid reservation history",
                    "Opening totals overflow" => "Opening totals overflow",
                    _ => "Review the import simulation details.",
                };
                BusinessError::new(
                    FailureKind::InvalidInput,
                    "PMS_IMPORT_SIMULATE_INVALID",
                    message,
                )
            }
            _ => match self.kind {
                FailureKind::NotFound => BusinessError::new(
                    FailureKind::NotFound,
                    "PMS_RECORD_NOT_FOUND",
                    "PMS_RECORD_NOT_FOUND",
                ),
                FailureKind::Unavailable => BusinessError::new(
                    FailureKind::Unavailable,
                    "PMS_STAY_TOO_LONG",
                    "PMS_STAY_TOO_LONG",
                ),
                _ => BusinessError::invalid(
                    "PMS_IMPORT_SIMULATE_INVALID",
                    "Review the import simulation details.",
                ),
            },
        }
    }
}

impl fmt::Display for SimulateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SimulateError {}

/// `PMS_IMPORT_DUPLICATE`: the category map already holds this source key
/// from an earlier successful row (`import.ts:177-178`).
pub fn duplicate_key_error(key: &str) -> SimulateError {
    SimulateError::conflict(
        "PMS_IMPORT_DUPLICATE",
        format!("Duplicate source key: {key}"),
    )
}

/// `PMS_IMPORT_REFERENCE`: an in-batch key has no successful row
/// (`import.ts:165-166`).
pub fn unknown_reference_error(category: &str, key: &str) -> SimulateError {
    SimulateError::conflict(
        "PMS_IMPORT_REFERENCE",
        format!("Unknown {category} key: {key}"),
    )
}

/// Engine `get()` failure (`pms-engine.ts:113-122`): a named record id is
/// not in this hotel's snapshot. This is a `PmsError` in TS, so `row()`
/// collects it into the report (collect-class).
pub fn record_not_found_error() -> SimulateError {
    SimulateError::new(
        FailureKind::NotFound,
        "PMS_RECORD_NOT_FOUND",
        "Record not found in this hotel".to_owned(),
    )
}

/// Missing `existingId` record (`pms-model.ts:441-445`): the retained
/// `record()` throws a plain `Error("PMS_RECORD_NOT_FOUND")`, which
/// `row()` rethrows — abort-class, with the plain error's message.
pub fn existing_record_missing_error() -> SimulateError {
    SimulateError::aborting(
        FailureKind::NotFound,
        "PMS_RECORD_NOT_FOUND",
        "PMS_RECORD_NOT_FOUND".to_owned(),
    )
}

/// `PMS_INVALID_DATES` from `rate.save` (`pms-engine.ts:721-725`).
pub fn rate_invalid_dates_error() -> SimulateError {
    SimulateError::conflict(
        "PMS_INVALID_DATES",
        "Invalid rate period or number of nights".to_owned(),
    )
}

/// `PMS_IMPORT_POSTING` (`import.ts:170-171`): reserved for the wiring
/// that checks planner effects; the phase-1 planners cannot produce any.
pub fn posting_prohibited_error() -> SimulateError {
    SimulateError::conflict(
        "PMS_IMPORT_POSTING",
        "Import must not create historical receipts or revenue.".to_owned(),
    )
}

/// The retained import id (`import.ts:149`):
/// `"pms-import-" + sha256(JSON.stringify(parts)).hex[:40]`. `serde_json`
/// renders string arrays exactly as `JSON.stringify` does for the
/// token-shaped batch/category/key/ordinal values callers pass.
pub fn import_id(parts: &[&str]) -> String {
    let rendered = serde_json::to_string(&parts).unwrap_or_default();
    format!(
        "pms-import-{}",
        &hex::encode(Sha256::digest(rendered.as_bytes()))[..40]
    )
}

/// One engine command's deterministic uuid source (`import.ts:167-170`):
/// the ordinal restarts at 0 per command and increments per `uuid()` call,
/// so a single-insert command consumes ordinal 0 for its record id.
pub fn import_command_id(batch_id: &str, category: &str, key: &str, ordinal: u64) -> String {
    import_id(&[batch_id, category, key, &ordinal.to_string()])
}

/// Synthetic opening entry id (`import.ts:236`): `id(batchId, key, pocket)`.
pub fn opening_entry_id(batch_id: &str, reservation_key: &str, pocket: &str) -> String {
    import_id(&[batch_id, reservation_key, pocket])
}

/// Finance opening payment id (`import.ts:368`):
/// `id(batchId, key, pocket, "credit")`.
pub fn opening_payment_id(batch_id: &str, reservation_key: &str, pocket: &str) -> String {
    import_id(&[batch_id, reservation_key, pocket, "credit"])
}

/// Opening document id (`import.ts:372`): `id(entryId, "document")`.
pub fn opening_document_id(entry_id: &str) -> String {
    import_id(&[entry_id, "document"])
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && cp_len(value) <= MAX_ID && !value.chars().any(char::is_control)
}

fn valid_date(value: &str) -> bool {
    value.len() == 10 && parse_date(value).is_some()
}

/// Retained `z.email()` boundary, matching the reservation planner: one
/// local part, a dotted domain, no whitespace or control characters. The
/// guest email is never trimmed by the retained schema.
fn valid_email(value: &str) -> bool {
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn invalid(message: &'static str) -> SimulateError {
    SimulateError::invalid(message)
}

/// Find a record by kind and id (retained `record()`/`get()` lookup).
pub fn find_record<'a>(records: &'a [PmsRecord], kind: &str, id: &str) -> Option<&'a PmsRecord> {
    records
        .iter()
        .find(|record| record.kind == kind && record.id == id)
}

fn require_record<'a>(
    records: &'a [PmsRecord],
    kind: &str,
    id: &str,
) -> Result<&'a PmsRecord, SimulateError> {
    find_record(records, kind, id).ok_or_else(record_not_found_error)
}

fn find_record_mut<'a>(
    records: &'a mut [PmsRecord],
    kind: &str,
    id: &str,
) -> Option<&'a mut PmsRecord> {
    records
        .iter_mut()
        .find(|record| record.kind == kind && record.id == id)
}

/// Resolve a successful source key in its category map
/// (`import.ts:165-166`).
pub fn resolve_source_key<'a>(
    map: &'a HashMap<String, String>,
    category: &str,
    key: &str,
) -> Result<&'a str, SimulateError> {
    map.get(key)
        .map(String::as_str)
        .ok_or_else(|| unknown_reference_error(category, key))
}

/// One simulation row (`import.ts:174-187`): reject a duplicate source
/// key before running, roll the snapshot back when the row fails, and
/// claim the key only on success — a failed row leaves its key free for a
/// later retry, exactly as the retained `set(key, run())` does.
pub fn simulate_row(
    records: &mut Vec<PmsRecord>,
    _category: &str,
    key: &str,
    map: &mut HashMap<String, String>,
    run: impl FnOnce(&mut Vec<PmsRecord>) -> Result<String, SimulateError>,
) -> Result<String, SimulateError> {
    if map.contains_key(key) {
        return Err(duplicate_key_error(key));
    }
    let prior = records.clone();
    match run(records) {
        Ok(id) => {
            map.insert(key.to_owned(), id.clone());
            Ok(id)
        }
        Err(error) => {
            *records = prior;
            Err(error)
        }
    }
}

/// One `childBands` entry (`pms-booking-domain.ts:19-42`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChildBandInput {
    pub min_age: i64,
    pub max_age: i64,
    pub price: i64,
}

/// The retained `collectionPolicySchema` (`pms-booking-domain.ts:43-51`)
/// with its Zod defaults still optional; the planner applies them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionPolicyInput {
    pub method: String,
    pub deposit_percent: Option<i64>,
    pub changes_allowed: Option<bool>,
    pub cancellations_allowed: Option<bool>,
    pub cancellation_days: Option<i64>,
    pub cancellation_time: Option<String>,
    pub cancellation_fee_percent: Option<i64>,
}

/// Typed `rate.save` input (`pms-engine.ts:696-719`) after Zod defaults.
#[derive(Clone, Debug)]
pub struct RateSaveInput {
    pub id: Option<String>,
    pub name: String,
    pub type_id: String,
    pub from: String,
    pub to: String,
    pub price: i64,
    pub extra_adult: i64,
    pub child_bands: Option<Vec<ChildBandInput>>,
    pub collection: Option<CollectionPolicyInput>,
    pub included_guests: i64,
    pub min_nights: i64,
    pub max_nights: i64,
    pub stop_sell: bool,
    pub closed_arrival: bool,
    pub closed_departure: bool,
    pub market: String,
    pub party_id: String,
    pub package: String,
    pub active: bool,
}

impl RateSaveInput {
    /// The import-flow shape (`import.ts:197`): the definition row carries
    /// only name/type/from/to/price, so every other field takes its Zod
    /// default or stays absent.
    pub fn import_defaults(name: &str, type_id: &str, from: &str, to: &str, price: i64) -> Self {
        Self {
            id: None,
            name: name.to_owned(),
            type_id: type_id.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
            price,
            extra_adult: 0,
            child_bands: None,
            collection: None,
            included_guests: 2,
            min_nights: 1,
            max_nights: 365,
            stop_sell: false,
            closed_arrival: false,
            closed_departure: false,
            market: "public".to_owned(),
            party_id: String::new(),
            package: String::new(),
            active: true,
        }
    }
}

fn collection_value(policy: &CollectionPolicyInput) -> Result<Value, SimulateError> {
    if !matches!(policy.method.as_str(), "full" | "deposit" | "pay_at_hotel") {
        return Err(invalid("Invalid collection method"));
    }
    let deposit_percent = policy.deposit_percent.unwrap_or(30);
    let changes_allowed = policy.changes_allowed.unwrap_or(true);
    if !(1..=99).contains(&deposit_percent)
        || policy
            .cancellation_days
            .is_some_and(|days| !(0..=365).contains(&days))
        || policy
            .cancellation_fee_percent
            .is_some_and(|fee| !(0..=100).contains(&fee))
        || policy.cancellation_time.as_deref().is_some_and(|time| {
            let bytes = time.as_bytes();
            bytes.len() != 5
                || bytes[2] != b':'
                || !bytes[0].is_ascii_digit()
                || !bytes[1].is_ascii_digit()
                || !bytes[3].is_ascii_digit()
                || !bytes[4].is_ascii_digit()
                || time[..2].parse::<i64>().map_or(true, |hour| hour > 23)
                || time[3..].parse::<i64>().map_or(true, |minute| minute > 59)
        })
    {
        return Err(invalid("Invalid collection policy"));
    }
    let mut object = Map::new();
    object.insert("method".into(), Value::from(policy.method.clone()));
    object.insert("depositPercent".into(), Value::from(deposit_percent));
    object.insert("changesAllowed".into(), Value::from(changes_allowed));
    if let Some(value) = policy.cancellations_allowed {
        object.insert("cancellationsAllowed".into(), Value::from(value));
    }
    if let Some(value) = policy.cancellation_days {
        object.insert("cancellationDays".into(), Value::from(value));
    }
    if let Some(value) = &policy.cancellation_time {
        object.insert("cancellationTime".into(), Value::from(value.clone()));
    }
    if let Some(value) = policy.cancellation_fee_percent {
        object.insert("cancellationFeePercent".into(), Value::from(value));
    }
    Ok(Value::Object(object))
}

fn child_bands_value(bands: &[ChildBandInput]) -> Result<Value, SimulateError> {
    if bands.len() > 18 {
        return Err(invalid("Invalid child bands"));
    }
    let mut seen = [false; 18];
    let mut entries = Vec::with_capacity(bands.len());
    for band in bands {
        if !(0..=17).contains(&band.min_age)
            || !(0..=17).contains(&band.max_age)
            || !(0..=MAX_MONEY).contains(&band.price)
        {
            return Err(invalid("Invalid child bands"));
        }
        if band.min_age > band.max_age {
            return Err(invalid("Child age range is reversed"));
        }
        for age in band.min_age..=band.max_age {
            if seen[age as usize] {
                return Err(invalid("Child age ranges overlap"));
            }
            seen[age as usize] = true;
        }
        entries.push(serde_json::json!({
            "minAge": band.min_age,
            "maxAge": band.max_age,
            "price": band.price,
        }));
    }
    Ok(Value::Array(entries))
}

/// Plan one `rate.save` against the evolving snapshot
/// (`pms-engine.ts:696-738`): Zod-shaped validation, room-type existence,
/// the date/nights rule, then insert (under the caller's deterministic
/// `new_id`, consumed only on insert like the engine `uuid()`) or replace
/// (preserving the existing `calendar`, and `childBands`/`collection`
/// when the input omits them) with a version touch. Returns the record id.
pub fn plan_rate_save(
    records: &mut Vec<PmsRecord>,
    input: &RateSaveInput,
    new_id: &str,
    now: i64,
) -> Result<String, SimulateError> {
    let name = ecma_trim(&input.name);
    let party_id = ecma_trim(&input.party_id);
    let package = ecma_trim(&input.package);
    if input.id.as_deref().is_some_and(|id| !valid_id(id))
        || !(1..=MAX_TEXT).contains(&cp_len(name))
        || !valid_id(&input.type_id)
        || !valid_date(&input.from)
        || !valid_date(&input.to)
        || !(1..=MAX_MONEY).contains(&input.price)
        || !(0..=MAX_MONEY).contains(&input.extra_adult)
        || !(1..=50).contains(&input.included_guests)
        || !(1..=730).contains(&input.min_nights)
        || !(1..=730).contains(&input.max_nights)
        || !matches!(input.market.as_str(), "public" | "company" | "agent")
        || cp_len(party_id) > MAX_TEXT
        || cp_len(package) > MAX_TEXT
    {
        return Err(invalid("Review the rate details"));
    }
    let child_bands = match &input.child_bands {
        Some(bands) => Some(child_bands_value(bands)?),
        None => None,
    };
    let collection = match &input.collection {
        Some(policy) => Some(collection_value(policy)?),
        None => None,
    };
    require_record(records, "room_type", &input.type_id)?;
    if input.to.as_str() < input.from.as_str() || input.max_nights < input.min_nights {
        return Err(rate_invalid_dates_error());
    }
    let mut data = Map::new();
    if let Some(id) = &input.id {
        data.insert("id".into(), Value::from(id.clone()));
    }
    data.insert("name".into(), Value::from(name.to_owned()));
    data.insert("typeId".into(), Value::from(input.type_id.clone()));
    data.insert("from".into(), Value::from(input.from.clone()));
    data.insert("to".into(), Value::from(input.to.clone()));
    data.insert("price".into(), Value::from(input.price));
    data.insert("extraAdult".into(), Value::from(input.extra_adult));
    data.insert("includedGuests".into(), Value::from(input.included_guests));
    data.insert("minNights".into(), Value::from(input.min_nights));
    data.insert("maxNights".into(), Value::from(input.max_nights));
    data.insert("stopSell".into(), Value::from(input.stop_sell));
    data.insert("closedArrival".into(), Value::from(input.closed_arrival));
    data.insert(
        "closedDeparture".into(),
        Value::from(input.closed_departure),
    );
    data.insert("market".into(), Value::from(input.market.clone()));
    data.insert("partyId".into(), Value::from(party_id.to_owned()));
    data.insert("package".into(), Value::from(package.to_owned()));
    data.insert("active".into(), Value::from(input.active));
    match &input.id {
        Some(id) => {
            let record = find_record_mut(records, "rate", id).ok_or_else(record_not_found_error)?;
            if let Some(value) = child_bands.clone().or_else(|| {
                record
                    .data
                    .as_object()
                    .and_then(|object| object.get("childBands"))
                    .cloned()
            }) {
                data.insert("childBands".into(), value);
            }
            if let Some(value) = record
                .data
                .as_object()
                .and_then(|object| object.get("calendar"))
                .cloned()
            {
                data.insert("calendar".into(), value);
            }
            if let Some(value) = collection.clone().or_else(|| {
                record
                    .data
                    .as_object()
                    .and_then(|object| object.get("collection"))
                    .cloned()
            }) {
                data.insert("collection".into(), value);
            }
            record.data = Value::Object(data);
            record.version += 1;
            record.updated_at = now;
            Ok(id.clone())
        }
        None => {
            if let Some(value) = child_bands {
                data.insert("childBands".into(), value);
            }
            if let Some(value) = collection {
                data.insert("collection".into(), value);
            }
            let id = new_id.to_owned();
            records.push(PmsRecord {
                id: id.clone(),
                kind: "rate".to_owned(),
                version: 1,
                updated_at: now,
                data: Value::Object(data),
            });
            Ok(id)
        }
    }
}

/// Typed `guest.save` input (`pms-engine.ts:768-781`) after Zod defaults.
#[derive(Clone, Debug)]
pub struct GuestSaveInput {
    pub id: Option<String>,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub nationality: String,
    pub document_ref: String,
    pub notes: String,
    pub preferred_language: Option<String>,
    pub room_preference: Option<String>,
}

impl GuestSaveInput {
    /// The import-flow shape (`import.ts:199`): the definition row carries
    /// only name/email/phone; nationality, documentRef and notes take
    /// their `""` defaults and the optional preferences stay absent. The
    /// row's Finance `partyId` is not part of the guest record (the
    /// engine strips it); it lands on the guest account instead
    /// (`import.ts:228-230`).
    pub fn import_defaults(name: &str, email: &str, phone: &str) -> Self {
        Self {
            id: None,
            name: name.to_owned(),
            email: email.to_owned(),
            phone: phone.to_owned(),
            nationality: String::new(),
            document_ref: String::new(),
            notes: String::new(),
            preferred_language: None,
            room_preference: None,
        }
    }
}

/// Plan one `guest.save` against the evolving snapshot
/// (`pms-engine.ts:768-789`): shape validation, then insert under the
/// caller's deterministic `new_id`, or merge over the existing record
/// (`{...r.data, ...v}` — defaulted fields reset to `""`, absent
/// preferences clear, unrelated stored facts such as `serviceRequests`
/// survive) with a version touch. Returns the record id.
pub fn plan_guest_save(
    records: &mut Vec<PmsRecord>,
    input: &GuestSaveInput,
    new_id: &str,
    now: i64,
) -> Result<String, SimulateError> {
    let name = ecma_trim(&input.name);
    let phone = ecma_trim(&input.phone);
    let nationality = ecma_trim(&input.nationality);
    let document_ref = ecma_trim(&input.document_ref);
    let notes = ecma_trim(&input.notes);
    let preferred_language = input.preferred_language.as_deref().map(ecma_trim);
    let room_preference = input.room_preference.as_deref().map(ecma_trim);
    if input.id.as_deref().is_some_and(|id| !valid_id(id))
        || !(1..=MAX_TEXT).contains(&cp_len(name))
        || !(input.email.is_empty() || valid_email(&input.email))
        || cp_len(phone) > MAX_TEXT
        || cp_len(nationality) > MAX_TEXT
        || cp_len(document_ref) > MAX_TEXT
        || cp_len(notes) > MAX_TEXT
        || preferred_language.is_some_and(|value| cp_len(value) > 40)
        || room_preference.is_some_and(|value| cp_len(value) > 200)
    {
        return Err(invalid("Review the guest details"));
    }
    let mut data = Map::new();
    data.insert("name".into(), Value::from(name.to_owned()));
    data.insert("email".into(), Value::from(input.email.clone()));
    data.insert("phone".into(), Value::from(phone.to_owned()));
    data.insert("nationality".into(), Value::from(nationality.to_owned()));
    data.insert("documentRef".into(), Value::from(document_ref.to_owned()));
    data.insert("notes".into(), Value::from(notes.to_owned()));
    if let Some(value) = preferred_language {
        data.insert("preferredLanguage".into(), Value::from(value.to_owned()));
    }
    if let Some(value) = room_preference {
        data.insert("roomPreference".into(), Value::from(value.to_owned()));
    }
    match &input.id {
        Some(id) => {
            let record =
                find_record_mut(records, "guest", id).ok_or_else(record_not_found_error)?;
            let mut merged = record.data.as_object().cloned().unwrap_or_default();
            for (key, value) in &data {
                merged.insert(key.clone(), value.clone());
            }
            // Absent optionals spread as `undefined` in the retained
            // merge, which drops them from the persisted JSON.
            if preferred_language.is_none() {
                merged.remove("preferredLanguage");
            }
            if room_preference.is_none() {
                merged.remove("roomPreference");
            }
            merged.insert("id".into(), Value::from(id.clone()));
            record.data = Value::Object(merged);
            record.version += 1;
            record.updated_at = now;
            Ok(id.clone())
        }
        None => {
            let id = new_id.to_owned();
            records.push(PmsRecord {
                id: id.clone(),
                kind: "guest".to_owned(),
                version: 1,
                updated_at: now,
                data: Value::Object(data),
            });
            Ok(id)
        }
    }
}

/// Typed `room_type.save` input (`pms-engine.ts:625-633`) after Zod
/// defaults (`amenities` defaults to `""` when the caller omits it).
#[derive(Clone, Debug)]
pub struct RoomTypeSaveInput {
    pub id: Option<String>,
    pub name: String,
    pub capacity: i64,
    pub amenities: String,
}

impl RoomTypeSaveInput {
    pub fn import_defaults(name: &str, capacity: i64, amenities: &str) -> Self {
        Self {
            id: None,
            name: name.to_owned(),
            capacity,
            amenities: amenities.to_owned(),
        }
    }
}

/// Plan one `room_type.save` against the evolving snapshot
/// (`pms-engine.ts:625-651`): shape validation, then — on update — the
/// capacity-in-use guard over nonterminal stays of this type, then a
/// full payload replace (an update payload carries its own `id`) with a
/// version touch. Inserts consume the caller's deterministic `new_id`.
/// Returns the record id.
pub fn plan_room_type_save(
    records: &mut Vec<PmsRecord>,
    input: &RoomTypeSaveInput,
    new_id: &str,
    now: i64,
) -> Result<String, SimulateError> {
    let name = ecma_trim(&input.name);
    let amenities = ecma_trim(&input.amenities);
    if input.id.as_deref().is_some_and(|id| !valid_id(id))
        || !(1..=MAX_TEXT).contains(&cp_len(name))
        || !(1..=50).contains(&input.capacity)
        || cp_len(amenities) > MAX_TEXT
    {
        return Err(invalid("Review the room type details"));
    }
    let mut data = Map::new();
    if let Some(id) = &input.id {
        data.insert("id".into(), Value::from(id.clone()));
    }
    data.insert("name".into(), Value::from(name.to_owned()));
    data.insert("capacity".into(), Value::from(input.capacity));
    data.insert("amenities".into(), Value::from(amenities.to_owned()));
    match &input.id {
        Some(id) => {
            require_record(records, "room_type", id)?;
            let booked_too_many = records.iter().any(|record| {
                record.kind == "stay"
                    && data_str(&record.data, "typeId") == id.as_str()
                    && matches!(data_str(&record.data, "state"), "reserved" | "in_house")
                    && data_i64(&record.data, "adults") + child_age_count(&record.data)
                        > input.capacity
            });
            if booked_too_many {
                return Err(SimulateError::conflict(
                    "PMS_CAPACITY_IN_USE",
                    "Capacity is lower than the number of booked guests".to_owned(),
                ));
            }
            let record =
                find_record_mut(records, "room_type", id).ok_or_else(record_not_found_error)?;
            record.data = Value::Object(data);
            record.version += 1;
            record.updated_at = now;
            Ok(id.clone())
        }
        None => {
            let id = new_id.to_owned();
            records.push(PmsRecord {
                id: id.clone(),
                kind: "room_type".to_owned(),
                version: 1,
                updated_at: now,
                data: Value::Object(data),
            });
            Ok(id)
        }
    }
}

/// Typed `room.save` input (`pms-engine.ts:652-662`) after Zod defaults.
#[derive(Clone, Debug)]
pub struct RoomSaveInput {
    pub id: Option<String>,
    pub number: String,
    pub type_id: String,
    pub building: String,
    pub floor: String,
    pub active: bool,
}

impl RoomSaveInput {
    /// The import-flow shape: `active` takes its `true` default.
    pub fn import_defaults(number: &str, type_id: &str, building: &str, floor: &str) -> Self {
        Self {
            id: None,
            number: number.to_owned(),
            type_id: type_id.to_owned(),
            building: building.to_owned(),
            floor: floor.to_owned(),
            active: true,
        }
    }
}

/// Plan one `room.save` against the evolving snapshot
/// (`pms-engine.ts:652-695`): shape validation, room-type existence, the
/// duplicate-number guard, then insert (deterministic `new_id`, plus the
/// engine's `cleanliness: "dirty"`, `dnd: false`, `observedOccupied:
/// null`) or merge-update (`Object.assign` over the stored record, so
/// housekeeping facts survive) with a version touch — followed by
/// `reconcileCapacity` over the mutated snapshot, whose `PMS_SOLD_OUT`
/// failure the caller's row rollback undoes. `business_date` is the
/// property business date the engine reads for group-release checks;
/// `now` is its `asOf`. Returns the record id.
pub fn plan_room_save(
    records: &mut Vec<PmsRecord>,
    input: &RoomSaveInput,
    new_id: &str,
    now: i64,
    business_date: &str,
) -> Result<String, SimulateError> {
    let number = ecma_trim(&input.number);
    let building = ecma_trim(&input.building);
    let floor = ecma_trim(&input.floor);
    if input.id.as_deref().is_some_and(|id| !valid_id(id))
        || !(1..=MAX_TEXT).contains(&cp_len(number))
        || !valid_id(&input.type_id)
        || cp_len(building) > MAX_TEXT
        || cp_len(floor) > MAX_TEXT
    {
        return Err(invalid("Review the room details"));
    }
    require_record(records, "room_type", &input.type_id)?;
    let duplicate_number = records.iter().any(|record| {
        record.kind == "room"
            && input.id.as_deref() != Some(record.id.as_str())
            && data_str(&record.data, "number") == number
    });
    if duplicate_number {
        return Err(SimulateError::conflict(
            "PMS_ROOM_NUMBER_EXISTS",
            "Duplicate room number".to_owned(),
        ));
    }
    let result_id = match &input.id {
        Some(id) => {
            require_record(records, "room", id)?;
            let existing_type = data_str(
                &find_record(records, "room", id)
                    .ok_or_else(record_not_found_error)?
                    .data,
                "typeId",
            )
            .to_owned();
            let assigned = records.iter().any(|record| {
                record.kind == "stay"
                    && matches!(data_str(&record.data, "state"), "reserved" | "in_house")
                    && stay_segment_room_ids(&record.data)
                        .iter()
                        .any(|room_id| room_id == id)
            });
            if assigned && !(input.active && input.type_id == existing_type) {
                return Err(SimulateError::conflict(
                    "PMS_ROOM_IN_USE",
                    "Room is assigned to a stay".to_owned(),
                ));
            }
            let record = find_record_mut(records, "room", id).ok_or_else(record_not_found_error)?;
            let mut merged = record.data.as_object().cloned().unwrap_or_default();
            merged.insert("id".into(), Value::from(id.clone()));
            merged.insert("number".into(), Value::from(number.to_owned()));
            merged.insert("typeId".into(), Value::from(input.type_id.clone()));
            merged.insert("building".into(), Value::from(building.to_owned()));
            merged.insert("floor".into(), Value::from(floor.to_owned()));
            merged.insert("active".into(), Value::from(input.active));
            record.data = Value::Object(merged);
            record.version += 1;
            record.updated_at = now;
            id.clone()
        }
        None => {
            let id = new_id.to_owned();
            records.push(PmsRecord {
                id: id.clone(),
                kind: "room".to_owned(),
                version: 1,
                updated_at: now,
                data: serde_json::json!({
                    "number": number,
                    "typeId": input.type_id,
                    "building": building,
                    "floor": floor,
                    "active": input.active,
                    "cleanliness": "dirty",
                    "dnd": false,
                    "observedOccupied": null,
                }),
            });
            id
        }
    };
    reconcile_capacity(records, business_date, now)?;
    Ok(result_id)
}

/// Property tax/service configuration for nightly `amounts()`
/// (`pms-model.ts:461-471`); the zero default is `defaultConfig`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PricingConfig {
    pub tax_bps: i64,
    pub service_bps: i64,
    pub tax_inclusive: bool,
}

/// The retained `PMS_POLICY_TIME` failure (`pms-booking-domain.ts:192-196`):
/// the cancellation wall time does not exist or cannot be resolved on
/// that date. Collect-class, like every `need()` failure.
fn policy_time_error() -> SimulateError {
    conflict_error(
        "PMS_POLICY_TIME",
        "Cancellation time does not exist on this date; contact the hotel".to_owned(),
    )
}

/// One `roomSelectionSchema` line (`pms-booking-domain.ts:81-89`) after
/// Zod defaults (`childAges` `[]`, `quantity` 1 are the caller's to pass).
#[derive(Clone, Debug)]
pub struct ReservationLineInput {
    pub type_id: String,
    pub rate_id: String,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub child_ages: Vec<i64>,
    pub quantity: i64,
}

/// Retained `guestInputSchema` (`pms-booking-domain.ts:76-80`), trimmed.
#[derive(Clone, Debug)]
pub struct ReservationGuestInput {
    pub name: String,
    pub email: String,
    pub phone: String,
}

/// Typed `reservation.create` input (`pms-engine.ts:810-824`) after Zod
/// defaults. `quote` is verified against the computed booking quote,
/// including the room policies [`ReservationContext::booking_policy`]
/// prices when present (see module docs).
#[derive(Clone, Debug)]
pub struct ReservationCreateInput {
    pub guest_id: Option<String>,
    pub guest: Option<ReservationGuestInput>,
    pub source: String,
    pub campaign_code: String,
    pub external_ref: String,
    pub group_name: String,
    pub notes: String,
    pub block_id: String,
    pub payment_pending: bool,
    pub quote: Option<String>,
    pub rooms: Vec<ReservationLineInput>,
}

/// Snapshot facts the reservation/stay planners read off the retained
/// `Snapshot.property`/`actor`: business date, quote identity, actor,
/// pricing and the booking-policy facts (when the property carries
/// `config.booking`) with the deadline port they resolve through.
/// Property state gates stay with the caller's cutover check.
#[derive(Clone, Copy)]
pub struct ReservationContext<'a> {
    pub business_date: &'a str,
    pub property_id: &'a str,
    pub currency: &'a str,
    pub user_id: &'a str,
    pub now: i64,
    pub pricing: PricingConfig,
    pub booking_policy: Option<BookingPolicyFacts<'a>>,
    pub deadline_port: &'a dyn LocalDeadlinePort,
}

impl fmt::Debug for ReservationContext<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ReservationContext")
            .field("business_date", &self.business_date)
            .field("property_id", &self.property_id)
            .field("currency", &self.currency)
            .field("user_id", &self.user_id)
            .field("now", &self.now)
            .field("pricing", &self.pricing)
            .field("booking_policy", &self.booking_policy)
            .field("deadline_port", &"<deadline port>")
            .finish()
    }
}

fn conflict_error(code: &str, message: String) -> SimulateError {
    SimulateError::conflict(code, message)
}

#[derive(Clone, Debug)]
struct NightPrice {
    date: String,
    net: i64,
    service: i64,
    tax: i64,
    total: i64,
}

impl NightPrice {
    fn value(&self) -> Value {
        serde_json::json!({
            "date": self.date, "net": self.net, "service": self.service,
            "tax": self.tax, "total": self.total,
        })
    }
}

/// Retained `amounts()` (`pms-model.ts:461-471`) in i128; results beyond
/// the JS safe-integer range are the engine's money-overflow conflict.
fn price_amounts(
    price: i64,
    pricing: PricingConfig,
) -> Result<(i64, i64, i64, i64), SimulateError> {
    let overflow = || {
        conflict_error(
            "PMS_MONEY_OVERFLOW",
            "Booking total exceeds supported amount".to_owned(),
        )
    };
    let round = |n: i128, d: i128| (n + d / 2) / d;
    let price = i128::from(price);
    let net = if pricing.tax_inclusive {
        round(
            price * 100_000_000,
            i128::from(10_000 + pricing.service_bps) * i128::from(10_000 + pricing.tax_bps),
        )
    } else {
        price
    };
    let service = round(net * i128::from(pricing.service_bps), 10_000);
    let tax = if pricing.tax_inclusive {
        price - net - service
    } else {
        round((net + service) * i128::from(pricing.tax_bps), 10_000)
    };
    let total = net + service + tax;
    const SAFE: i128 = 9_007_199_254_740_991;
    let convert = |value: i128| -> Result<i64, SimulateError> {
        if (-SAFE..=SAFE).contains(&value) {
            i64::try_from(value).map_err(|_| overflow())
        } else {
            Err(overflow())
        }
    };
    Ok((
        convert(net)?,
        convert(service)?,
        convert(tax)?,
        convert(total)?,
    ))
}

fn calendar_day<'a>(rate_data: &'a Value, date: &str) -> Option<&'a Value> {
    rate_data
        .get("calendar")
        .and_then(Value::as_array)
        .and_then(|days| days.iter().find(|day| data_str(day, "date") == date))
}

/// Retained `nightlyPrices` (`pms-booking-domain.ts:111-169`). Missing
/// rate/room-type records are the plain `record()` Error (abort-class);
/// every `need()` failure is a collect-class `PmsError`.
fn nightly_prices(
    records: &[PmsRecord],
    line: &ReservationLineInput,
    pricing: PricingConfig,
) -> Result<Vec<NightPrice>, SimulateError> {
    let rate =
        find_record(records, "rate", &line.rate_id).ok_or_else(existing_record_missing_error)?;
    let rate_data = &rate.data;
    let room_type = find_record(records, "room_type", &line.type_id)
        .ok_or_else(existing_record_missing_error)?;
    if line.departure <= line.arrival {
        return Err(conflict_error(
            "PMS_INVALID_DATES",
            "Departure must follow arrival".to_owned(),
        ));
    }
    let nights = date_range(&line.arrival, &line.departure)?;
    let rate_to_plus = parse_date(data_str(rate_data, "to"))
        .map(|days| format_day(days + 1))
        .unwrap_or_default();
    if !data_bool(rate_data, "active")
        || data_str(rate_data, "typeId") != line.type_id
        || data_bool(rate_data, "stopSell")
        || data_bool(rate_data, "closedArrival")
        || data_bool(rate_data, "closedDeparture")
        || line.arrival.as_str() < data_str(rate_data, "from")
        || line.departure.as_str() > rate_to_plus.as_str()
    {
        return Err(conflict_error(
            "PMS_RATE_UNAVAILABLE",
            "Rate is unavailable for these dates".to_owned(),
        ));
    }
    let night_count = nights.len() as i64;
    if night_count < data_i64(rate_data, "minNights")
        || night_count > data_i64(rate_data, "maxNights")
        || line.adults + line.child_ages.len() as i64 > data_i64(&room_type.data, "capacity")
    {
        return Err(conflict_error(
            "PMS_RATE_RESTRICTION",
            "Stay length or occupancy exceeds this room's limits".to_owned(),
        ));
    }
    if calendar_day(rate_data, &line.arrival).is_some_and(|day| data_bool(day, "closedArrival"))
        || calendar_day(rate_data, &line.departure)
            .is_some_and(|day| data_bool(day, "closedDeparture"))
    {
        return Err(conflict_error(
            "PMS_RATE_RESTRICTION",
            "Arrival or departure is closed".to_owned(),
        ));
    }
    let mut children: i64 = 0;
    for age in &line.child_ages {
        let band = rate_data
            .get("childBands")
            .and_then(Value::as_array)
            .and_then(|bands| {
                bands.iter().find(|band| {
                    data_i64(band, "minAge") <= *age && *age <= data_i64(band, "maxAge")
                })
            })
            .ok_or_else(|| {
                conflict_error(
                    "PMS_CHILD_RATE_REQUIRED",
                    "This rate has no configured price for a child's age".to_owned(),
                )
            })?;
        children = children
            .checked_add(data_i64(band, "price"))
            .ok_or_else(|| {
                conflict_error(
                    "PMS_MONEY_OVERFLOW",
                    "Booking total exceeds supported amount".to_owned(),
                )
            })?;
    }
    let mut prices = Vec::with_capacity(nights.len());
    for date in nights {
        let override_day = calendar_day(rate_data, &date);
        if override_day.is_some_and(|day| data_bool(day, "stopSell")) {
            return Err(conflict_error(
                "PMS_RATE_UNAVAILABLE",
                format!("Stop-sell on {date}"),
            ));
        }
        let base = override_day
            .and_then(|day| day.get("price").and_then(Value::as_i64))
            .unwrap_or_else(|| data_i64(rate_data, "price"));
        let extra = (line.adults - data_i64(rate_data, "includedGuests"))
            .max(0)
            .checked_mul(data_i64(rate_data, "extraAdult"))
            .ok_or_else(|| {
                conflict_error(
                    "PMS_MONEY_OVERFLOW",
                    "Booking total exceeds supported amount".to_owned(),
                )
            })?;
        let price = base
            .checked_add(extra)
            .and_then(|value| value.checked_add(children))
            .ok_or_else(|| {
                conflict_error(
                    "PMS_MONEY_OVERFLOW",
                    "Booking total exceeds supported amount".to_owned(),
                )
            })?;
        let (net, service, tax, total) = price_amounts(price, pricing)?;
        prices.push(NightPrice {
            date,
            net,
            service,
            tax,
            total,
        });
    }
    Ok(prices)
}

/// Retained `collectionAmounts` due-now derivation for one room.
fn collection_due_now(single_total: i128, rate_data: &Value) -> (i128, String) {
    let collection = rate_data
        .get("collection")
        .filter(|value| value.is_object());
    let (method, deposit_percent, rendered) = match collection {
        Some(policy) => {
            let method = data_str(policy, "method").to_owned();
            let deposit_percent = data_i64(policy, "depositPercent");
            let mut parts: Vec<String> = vec![
                format!("\"method\":{}", json_string(&method)),
                format!("\"depositPercent\":{deposit_percent}"),
            ];
            if let Some(value) = policy.get("changesAllowed") {
                parts.push(format!("\"changesAllowed\":{}", value));
            } else {
                parts.push("\"changesAllowed\":true".to_owned());
            }
            for key in [
                "cancellationsAllowed",
                "cancellationDays",
                "cancellationTime",
                "cancellationFeePercent",
            ] {
                if let Some(value) = policy.get(key) {
                    parts.push(format!("\"{key}\":{value}"));
                }
            }
            (method, deposit_percent, format!("{{{}}}", parts.join(",")))
        }
        None => (
            "pay_at_hotel".to_owned(),
            30,
            "{\"method\":\"pay_at_hotel\",\"depositPercent\":30,\"changesAllowed\":true}"
                .to_owned(),
        ),
    };
    let due_now = match method.as_str() {
        "full" => single_total,
        "deposit" => (single_total * i128::from(deposit_percent) + 99) / 100,
        _ => 0,
    };
    (due_now, rendered)
}

/// Retained `roomPolicy` (`pms-booking-domain.ts:201-205`): `None` on the
/// no-`config.booking` path; otherwise the collection's cancellation
/// overrides win over the booking defaults (nullish, like `??`), a
/// same-day deadline never runs past check-in, and the deadline resolves
/// through the caller's [`LocalDeadlinePort`]. Present-but-mistyped
/// collection overrides fail closed with `PMS_POLICY_TIME` (stored rates
/// are schema-validated at save time, so this only guards sparse legacy
/// rows the retained engine would have aborted on).
fn room_policy(
    facts: Option<BookingPolicyFacts<'_>>,
    rate_data: &Value,
    collection_rendered: &str,
    arrival: &str,
    pricing: PricingConfig,
    deadline_port: &dyn LocalDeadlinePort,
) -> Result<Option<RoomPolicy>, SimulateError> {
    let Some(facts) = facts else {
        return Ok(None);
    };
    let collection = rate_data
        .get("collection")
        .filter(|value| value.is_object());
    let override_i64 = |key: &str| -> Result<Option<i64>, SimulateError> {
        match collection.and_then(|policy| policy.get(key)) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value.as_i64().map(Some).ok_or_else(policy_time_error),
        }
    };
    let override_str = |key: &str| -> Result<Option<String>, SimulateError> {
        match collection.and_then(|policy| policy.get(key)) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_str()
                .map(str::to_owned)
                .map(Some)
                .ok_or_else(policy_time_error),
        }
    };
    let days = override_i64("cancellationDays")?.unwrap_or(facts.cancellation_days);
    let time =
        override_str("cancellationTime")?.unwrap_or_else(|| facts.cancellation_time.to_owned());
    let deadline_time: &str = if days == 0 && time.as_str() > facts.check_in {
        facts.check_in
    } else {
        &time
    };
    let date_days = parse_date(arrival)
        .ok_or_else(policy_time_error)?
        .checked_sub(days)
        .ok_or_else(policy_time_error)?;
    let date = format_day(date_days);
    let deadline = deadline_port
        .local_deadline(&date, deadline_time, facts.timezone)
        .map_err(|error| SimulateError::new(error.kind, error.code, error.message.to_owned()))?;
    let fee = override_i64("cancellationFeePercent")?.unwrap_or(0);
    let method = collection.map_or("", |policy| data_str(policy, "method"));
    let online = !method.is_empty() && method != "pay_at_hotel";
    let head = if collection
        .is_some_and(|policy| policy.get("cancellationsAllowed") == Some(&Value::Bool(false)))
    {
        "Contact the hotel for cancellation.".to_owned()
    } else if fee != 0 {
        format!(
            "Cancellation fee {fee}% of the accepted stay total until {date} {deadline_time} ({}). After this deadline, contact the hotel.",
            facts.timezone
        )
    } else {
        format!(
            "Free cancellation until {date} {deadline_time} ({}). After this deadline, contact the hotel.",
            facts.timezone
        )
    };
    Ok(Some(RoomPolicy {
        deadline,
        timezone: facts.timezone.to_owned(),
        payment: if online { "online" } else { "pay_at_hotel" },
        collection_rendered: collection.map(|_| collection_rendered.to_owned()),
        fee_tax_bps: pricing.tax_bps,
        text: format!(
            "{head} {}",
            if online {
                ONLINE_PAYMENT_TEXT
            } else {
                PAY_AT_HOTEL_TEXT
            }
        ),
    }))
}

/// The retained post-command guest-account amount guard
/// (`pms-engine.ts:2540-2547`): every account in the snapshot must carry
/// safe, nonnegative integer pockets.
fn check_account_amounts(records: &[PmsRecord]) -> Result<(), SimulateError> {
    const SAFE: i64 = 9_007_199_254_740_991;
    for record in records
        .iter()
        .filter(|record| record.kind == "guest_account")
    {
        for field in ["due", "advance", "advanceTax", "deposit"] {
            let valid = matches!(
                record.data.get(field).and_then(Value::as_i64),
                Some(value) if (0..=SAFE).contains(&value)
            );
            if !valid {
                return Err(conflict_error(
                    "PMS_MONEY_OVERFLOW",
                    "Amount is out of range".to_owned(),
                ));
            }
        }
    }
    Ok(())
}

/// One quoted line of the `bookingQuote` pre-pass: nightly prices, the
/// quantity-scaled money fields, the rendered collection and the line's
/// room policy (after the earliest-policy mutation is applied in place).
struct QuotedLine {
    nights: Vec<NightPrice>,
    total: i128,
    due_now: i128,
    due_at_hotel: i128,
    collection_rendered: String,
    policy: Option<RoomPolicy>,
}

/// Plan one `reservation.create` against the evolving snapshot
/// (`pms-engine.ts:809-933` plus the `bookingQuote` pre-pass from
/// `pms-booking-domain.ts:206-271`): shape validation (abort-class),
/// quote pricing/capacity and quote-string verification, guest
/// resolution/creation, the external-reference guard, then reservation,
/// guest-account and stay inserts in engine order. `uuids` are consumed
/// in the engine's `uuid()` order (an inline guest first, then the
/// reservation number suffix, the reservation id, and per room a
/// guest-account id then a stay id); callers supply exactly those
/// deterministic ids. Returns the reservation id. On failure the caller
/// rolls the snapshot back (`simulate_row`); this planner, like
/// [`plan_room_save`], may leave earlier inserts in place.
pub fn plan_reservation_create(
    records: &mut Vec<PmsRecord>,
    input: &ReservationCreateInput,
    uuids: &[&str],
    ctx: &ReservationContext<'_>,
) -> Result<String, SimulateError> {
    let source = ecma_trim(&input.source);
    let campaign_code = ecma_trim(&input.campaign_code);
    let external_ref = ecma_trim(&input.external_ref);
    let group_name = ecma_trim(&input.group_name);
    let notes = ecma_trim(&input.notes);
    let block_id = ecma_trim(&input.block_id);
    if input.guest_id.as_deref().is_some_and(|id| !valid_id(id))
        || !(1..=MAX_TEXT).contains(&cp_len(source))
        || cp_len(campaign_code) > 60
        || cp_len(external_ref) > MAX_TEXT
        || cp_len(group_name) > MAX_TEXT
        || cp_len(notes) > MAX_TEXT
        || cp_len(block_id) > MAX_TEXT
        || !(1..=50).contains(&input.rooms.len())
        || input.rooms.iter().any(|line| {
            !valid_id(&line.type_id)
                || !valid_id(&line.rate_id)
                || !valid_date(&line.arrival)
                || !valid_date(&line.departure)
                || !(1..=50).contains(&line.adults)
                || line.child_ages.len() > 20
                || line.child_ages.iter().any(|age| !(0..=17).contains(age))
                || !(1..=200).contains(&line.quantity)
        })
    {
        return Err(invalid("Review the reservation details"));
    }
    if let Some(guest) = &input.guest {
        let name = ecma_trim(&guest.name);
        let email = ecma_trim(&guest.email);
        let phone = ecma_trim(&guest.phone);
        if !(1..=200).contains(&cp_len(name))
            || cp_len(email) > 254
            || !valid_email(email)
            || !(1..=80).contains(&cp_len(phone))
        {
            return Err(invalid("Review the guest details"));
        }
    }
    let mut cursor = 0_usize;
    let next_uuid = |cursor: &mut usize| -> Result<String, SimulateError> {
        let value = uuids
            .get(*cursor)
            .ok_or_else(|| invalid("Missing reservation uuid"))?;
        *cursor += 1;
        Ok((*value).to_owned())
    };

    // bookingQuote pre-pass: per-line dates/prices/capacity with the
    // consumed-room tally, then the quote-string comparison.
    let mut quoted_lines: Vec<QuotedLine> = Vec::new();
    let mut consumed: HashMap<(String, String), i64> = HashMap::new();
    let mut grand_total: i128 = 0;
    let mut grand_due_now: i128 = 0;
    for line in &input.rooms {
        if line.arrival.as_str() < ctx.business_date {
            return Err(conflict_error(
                "PMS_INVALID_DATES",
                "Arrival cannot precede the hotel's business date".to_owned(),
            ));
        }
        let nights = nightly_prices(records, line, ctx.pricing)?;
        for night in &nights {
            let key = (line.type_id.clone(), night.date.clone());
            let used = consumed.get(&key).copied().unwrap_or(0);
            let available = available_on(
                records,
                &line.type_id,
                &night.date,
                ctx.business_date,
                ctx.now,
                block_id,
            );
            if available < used + line.quantity {
                return Err(conflict_error(
                    "PMS_SOLD_OUT",
                    format!("Not enough rooms on {}", night.date),
                ));
            }
            consumed.insert(key, used + line.quantity);
        }
        let single_total: i128 = nights.iter().map(|night| i128::from(night.total)).sum();
        let rate_data = &find_record(records, "rate", &line.rate_id)
            .ok_or_else(existing_record_missing_error)?
            .data;
        let (single_due_now, collection_rendered) = collection_due_now(single_total, rate_data);
        let policy = room_policy(
            ctx.booking_policy,
            rate_data,
            &collection_rendered,
            &line.arrival,
            ctx.pricing,
            ctx.deadline_port,
        )?;
        let line_total = single_total * i128::from(line.quantity);
        let line_due_now = single_due_now * i128::from(line.quantity);
        let line_due_at_hotel = (single_total - single_due_now) * i128::from(line.quantity);
        grand_total += line_total;
        grand_due_now += line_due_now;
        quoted_lines.push(QuotedLine {
            nights,
            total: line_total,
            due_now: line_due_now,
            due_at_hotel: line_due_at_hotel,
            collection_rendered,
            policy,
        });
    }
    const SAFE: i128 = 9_007_199_254_740_991;
    if !(-SAFE..=SAFE).contains(&grand_total) {
        return Err(conflict_error(
            "PMS_MONEY_OVERFLOW",
            "Booking total exceeds supported amount".to_owned(),
        ));
    }
    // The quote-level policy is the earliest-deadline line policy
    // (stable on ties), mutated in place like the retained object
    // alias: its payment follows the money due now and its text swaps
    // the pay-at-hotel sentence (first occurrence only, as JS `replace`).
    let earliest_policy = quoted_lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| line.policy.as_ref().map(|policy| (index, policy.deadline)))
        .min_by_key(|(_, deadline)| *deadline)
        .map(|(index, _)| index);
    if let Some(index) = earliest_policy
        && let Some(policy) = &mut quoted_lines[index].policy
    {
        policy.payment = if grand_due_now != 0 {
            "online"
        } else {
            "pay_at_hotel"
        };
        policy.text = policy.text.replacen(
            PAY_AT_HOTEL_TEXT,
            if grand_due_now != 0 {
                ONLINE_PAYMENT_TEXT
            } else {
                PAY_AT_HOTEL_TEXT
            },
            1,
        );
    }
    let reservation_policy = earliest_policy
        .and_then(|index| quoted_lines[index].policy.as_ref())
        .map(RoomPolicy::value);
    if let Some(quote) = &input.quote {
        let mut rendered_lines: Vec<String> = Vec::with_capacity(input.rooms.len());
        for (line, quoted) in input.rooms.iter().zip(quoted_lines.iter()) {
            let nights = &quoted.nights;
            let line_total = quoted.total;
            let line_due_now = quoted.due_now;
            let line_due_at_hotel = quoted.due_at_hotel;
            let collection = &quoted.collection_rendered;
            let rate_data = &find_record(records, "rate", &line.rate_id)
                .ok_or_else(existing_record_missing_error)?
                .data;
            let room_name = data_str(
                &find_record(records, "room_type", &line.type_id)
                    .ok_or_else(existing_record_missing_error)?
                    .data,
                "name",
            )
            .to_owned();
            let nights_rendered: Vec<String> = nights
                .iter()
                .map(|night| {
                    format!(
                        "{{\"date\":{},\"net\":{},\"service\":{},\"tax\":{},\"total\":{}}}",
                        json_string(&night.date),
                        night.net,
                        night.service,
                        night.tax,
                        night.total
                    )
                })
                .collect();
            let child_rendered: Vec<String> =
                line.child_ages.iter().map(|age| age.to_string()).collect();
            let policy_part = quoted.policy.as_ref().map_or_else(String::new, |policy| {
                format!(",\"policy\":{}", policy.rendered())
            });
            rendered_lines.push(format!(
                "{{\"typeId\":{},\"rateId\":{},\"arrival\":{},\"departure\":{},\"adults\":{},\"childAges\":[{}],\"quantity\":{},\"roomName\":{},\"rateName\":{},\"inclusions\":{}{},\"nights\":[{}],\"total\":{},\"dueNow\":{},\"dueAtHotel\":{},\"collection\":{}}}",
                json_string(&line.type_id),
                json_string(&line.rate_id),
                json_string(&line.arrival),
                json_string(&line.departure),
                line.adults,
                child_rendered.join(","),
                line.quantity,
                json_string(&room_name),
                json_string(&data_str(rate_data, "name")),
                json_string(&data_str(rate_data, "package")),
                policy_part,
                nights_rendered.join(","),
                line_total,
                line_due_now,
                line_due_at_hotel,
                collection,
            ));
        }
        let quote_policy = earliest_policy
            .and_then(|index| quoted_lines[index].policy.as_ref())
            .map_or_else(String::new, |policy| {
                format!(",\"policy\":{}", policy.rendered())
            });
        let computed = format!(
            "{{\"propertyId\":{},\"currency\":{},\"lines\":[{}],\"total\":{},\"dueNow\":{},\"dueAtHotel\":{}{}}}",
            json_string(ctx.property_id),
            json_string(ctx.currency),
            rendered_lines.join(","),
            grand_total,
            grand_due_now,
            grand_total - grand_due_now,
            quote_policy,
        );
        if quote.as_str() != computed.as_str() {
            return Err(conflict_error(
                "PMS_QUOTE_CHANGED",
                "Price or policy changed. Review a fresh quote before confirming".to_owned(),
            ));
        }
    }

    let guest_id = match &input.guest_id {
        Some(id) => {
            require_record(records, "guest", id)?;
            id.clone()
        }
        None => {
            let guest = input.guest.as_ref().ok_or_else(|| {
                conflict_error("PMS_GUEST_REQUIRED", "Enter guest details".to_owned())
            })?;
            let id = next_uuid(&mut cursor)?;
            records.push(PmsRecord {
                id: id.clone(),
                kind: "guest".to_owned(),
                version: 1,
                updated_at: ctx.now,
                data: serde_json::json!({
                    "name": ecma_trim(&guest.name),
                    "email": ecma_trim(&guest.email),
                    "phone": ecma_trim(&guest.phone),
                    "nationality": "",
                    "documentRef": "",
                    "notes": "",
                }),
            });
            id
        }
    };
    if !external_ref.is_empty()
        && records.iter().any(|record| {
            record.kind == "reservation"
                && data_str(&record.data, "source") == source
                && data_str(&record.data, "externalRef") == external_ref
        })
    {
        return Err(conflict_error(
            "PMS_EXTERNAL_REF_EXISTS",
            "A booking reference for this channel already exists".to_owned(),
        ));
    }
    let number_uuid = next_uuid(&mut cursor)?;
    let number_suffix: String = number_uuid.chars().take(8).collect();
    let number = format!("PMS-{}-{number_suffix}", ctx.business_date.replace('-', ""));
    let reservation_id = next_uuid(&mut cursor)?;
    // Built in the retained key order so `bookingPolicy` lands where
    // `pms-engine.ts:862` puts it (before `history`) when a policy exists.
    let mut reservation_data = Map::new();
    reservation_data.insert("number".into(), Value::String(number.clone()));
    reservation_data.insert("guestId".into(), Value::String(guest_id.clone()));
    reservation_data.insert("source".into(), Value::String(source.to_owned()));
    reservation_data.insert(
        "campaignCode".into(),
        Value::String(campaign_code.to_owned()),
    );
    reservation_data.insert("externalRef".into(), Value::String(external_ref.to_owned()));
    reservation_data.insert("groupName".into(), Value::String(group_name.to_owned()));
    reservation_data.insert("notes".into(), Value::String(notes.to_owned()));
    reservation_data.insert(
        "state".into(),
        Value::String(
            if input.payment_pending {
                "payment_pending"
            } else {
                "confirmed"
            }
            .to_owned(),
        ),
    );
    reservation_data.insert("createdBy".into(), Value::String(ctx.user_id.to_owned()));
    if let Some(policy) = &reservation_policy {
        reservation_data.insert("bookingPolicy".into(), policy.clone());
    }
    reservation_data.insert(
        "history".into(),
        serde_json::json!([{
            "at": ctx.now,
            "actor": ctx.user_id,
            "action": if input.payment_pending {
                "Awaiting online payment"
            } else {
                "Reservation confirmed"
            },
        }]),
    );
    records.push(PmsRecord {
        id: reservation_id.clone(),
        kind: "reservation".to_owned(),
        version: 1,
        updated_at: ctx.now,
        data: Value::Object(reservation_data),
    });
    let block_id_owned = block_id.to_owned();
    let block_present = !block_id_owned.is_empty();
    if block_present {
        require_record(records, "block", &block_id_owned)?;
    }
    for line in &input.rooms {
        // The retained stay lookup (`pms-engine.ts:918`): the first
        // quoted line with this rate and dates carries the stay policy.
        let stay_policy = input
            .rooms
            .iter()
            .position(|other| {
                other.rate_id == line.rate_id
                    && other.arrival == line.arrival
                    && other.departure == line.departure
            })
            .and_then(|index| quoted_lines[index].policy.as_ref())
            .map(RoomPolicy::value);
        if line.arrival.as_str() < ctx.business_date || line.departure <= line.arrival {
            return Err(conflict_error(
                "PMS_INVALID_DATES",
                "Stay date cannot be in the past and departure must be after arrival".to_owned(),
            ));
        }
        let nightly = nightly_prices(records, line, ctx.pricing)?;
        for quantity_index in 0..line.quantity {
            if block_present {
                let block = find_record(records, "block", &block_id_owned)
                    .ok_or_else(record_not_found_error)?;
                let block_data = &block.data;
                let quota_ok = data_str(block_data, "kind") == "group"
                    && data_str(block_data, "bookingChangeId").is_empty()
                    && data_str(block_data, "state") == "active"
                    && data_str(block_data, "releaseDate") > ctx.business_date
                    && data_str(block_data, "typeId") == line.type_id
                    && line.arrival.as_str() >= data_str(block_data, "from")
                    && line.departure.as_str() <= data_str(block_data, "to")
                    && date_range(&line.arrival, &line.departure)?
                        .iter()
                        .all(|date| {
                            group_pickup_count(records, &block_id_owned, date, ctx.now)
                                < data_i64(block_data, "quantity")
                        });
                if !quota_ok {
                    return Err(conflict_error(
                        "PMS_BLOCK_UNAVAILABLE",
                        "Group quota is unavailable or full".to_owned(),
                    ));
                }
            }
            for date in date_range(&line.arrival, &line.departure)? {
                let available = available_on(
                    records,
                    &line.type_id,
                    &date,
                    ctx.business_date,
                    ctx.now,
                    block_id,
                );
                if available <= 0 {
                    return Err(conflict_error(
                        "PMS_SOLD_OUT",
                        format!("Not enough rooms on {date}"),
                    ));
                }
            }
            let account_id = next_uuid(&mut cursor)?;
            let stay_id = next_uuid(&mut cursor)?;
            records.push(PmsRecord {
                id: account_id.clone(),
                kind: "guest_account".to_owned(),
                version: 1,
                updated_at: ctx.now,
                data: serde_json::json!({
                    "guestId": guest_id,
                    "reservationId": reservation_id,
                    "name": format!("{number} · {}", quantity_index + 1),
                    "partyId": "",
                    "state": "open",
                    "due": 0,
                    "advance": 0,
                    "advanceTax": 0,
                    "deposit": 0,
                }),
            });
            let mut stay_data = serde_json::json!({
                "reservationId": reservation_id,
                "guestId": guest_id,
                "typeId": line.type_id,
                "rateId": line.rate_id,
                "roomId": "",
                "arrival": line.arrival,
                "departure": line.departure,
                "adults": line.adults,
                "childAges": line.child_ages,
                "state": "reserved",
                "guestAccountId": account_id,
                "prices": nightly.iter().map(NightPrice::value).collect::<Vec<_>>(),
                "segments": [],
            });
            if let Some(policy) = &stay_policy {
                if let Some(object) = stay_data.as_object_mut() {
                    // Appended last, the retained `bookingPolicy` position.
                    object.insert("bookingPolicy".into(), policy.clone());
                }
            }
            records.push(PmsRecord {
                id: stay_id.clone(),
                kind: "stay".to_owned(),
                version: 1,
                updated_at: ctx.now,
                data: stay_data,
            });
            if block_present {
                let block = find_record_mut(records, "block", &block_id_owned)
                    .ok_or_else(record_not_found_error)?;
                let picked = block
                    .data
                    .get_mut("pickedStayIds")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| invalid("Invalid block picked stays"))?;
                picked.push(Value::from(stay_id.clone()));
                block.version += 1;
                block.updated_at = ctx.now;
            }
        }
    }
    reconcile_capacity(records, ctx.business_date, ctx.now)?;
    check_account_amounts(records)?;
    Ok(reservation_id)
}

/// The retained room-assignment operations sharing one engine case
/// (`pms-engine.ts:1057-1105`); the post-command history action is the
/// operation name with `.`/`_` replaced by spaces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StayAssignOperation {
    #[default]
    Assign,
    Move,
}

impl StayAssignOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assign => "stay.assign",
            Self::Move => "stay.move",
        }
    }

    fn history_action(self) -> &'static str {
        match self {
            Self::Assign => "stay assign",
            Self::Move => "stay move",
        }
    }
}

/// Typed `stay.assign`/`stay.move` input after Zod defaults (`reason`
/// defaults to `""` and is validated but never stored by the engine).
#[derive(Clone, Debug)]
pub struct StayAssignInput {
    pub operation: StayAssignOperation,
    pub stay_id: String,
    pub room_id: String,
    pub reason: String,
}

/// Plan one `stay.assign`/`stay.move` against the snapshot
/// (`pms-engine.ts:1057-1105`, `checkRoom` at 398-448, `dirty`/`task` at
/// 307-362, and the reservation-history post-step at 2516-2538):
/// lifecycle and room guards, segment rewrite (an in-house move dirties
/// the old room, supersedes its tasks and creates the departure task
/// under `new_task_id` when none exists for the new cycle), then the
/// stay touch and reservation history append. Returns the stay id.
pub fn plan_stay_assign(
    records: &mut Vec<PmsRecord>,
    input: &StayAssignInput,
    new_task_id: &str,
    business_date: &str,
    user_id: &str,
    now: i64,
) -> Result<String, SimulateError> {
    if !valid_id(&input.stay_id)
        || !valid_id(&input.room_id)
        || cp_len(ecma_trim(&input.reason)) > MAX_TEXT
    {
        return Err(invalid("Review the stay assignment"));
    }
    let stay = require_record(records, "stay", &input.stay_id)?;
    let stay_state = data_str(&stay.data, "state").to_owned();
    let stay_type = data_str(&stay.data, "typeId").to_owned();
    let stay_room = data_str(&stay.data, "roomId").to_owned();
    let stay_arrival = data_str(&stay.data, "arrival").to_owned();
    let stay_departure = data_str(&stay.data, "departure").to_owned();
    let stay_reservation = data_str(&stay.data, "reservationId").to_owned();
    if !matches!(stay_state.as_str(), "reserved" | "in_house") {
        return Err(conflict_error(
            "PMS_STAY_CLOSED",
            "The stay is closed".to_owned(),
        ));
    }
    let from = if stay_state == "in_house" {
        business_date.to_owned()
    } else {
        stay_arrival.clone()
    };
    if stay_departure <= from {
        return Err(conflict_error(
            "PMS_DEPARTURE_DUE",
            "Post the night before moving rooms".to_owned(),
        ));
    }
    let room = require_record(records, "room", &input.room_id)?;
    if !data_bool(&room.data, "active") || data_str(&room.data, "typeId") != stay_type {
        return Err(conflict_error(
            "PMS_ROOM_TYPE",
            "Room type does not match or the room is inactive".to_owned(),
        ));
    }
    let maintenance_blocked = records.iter().any(|record| {
        record.kind == "block"
            && data_str(&record.data, "kind") == "maintenance"
            && data_str(&record.data, "state") == "active"
            && data_str(&record.data, "roomId") == input.room_id
            && data_str(&record.data, "from") < stay_departure.as_str()
    });
    if maintenance_blocked {
        return Err(conflict_error(
            "PMS_ROOM_BLOCKED",
            "Room is under maintenance".to_owned(),
        ));
    }
    let overlap = records.iter().any(|record| {
        record.kind == "stay"
            && record.id != input.stay_id
            && matches!(data_str(&record.data, "state"), "reserved" | "in_house")
            && record
                .data
                .get("segments")
                .and_then(Value::as_array)
                .is_some_and(|segments| {
                    segments.iter().any(|segment| {
                        data_str(segment, "roomId") == input.room_id
                            && data_str(segment, "from") < stay_departure.as_str()
                            && data_str(segment, "to") > from.as_str()
                    })
                })
    });
    if overlap {
        return Err(conflict_error(
            "PMS_ROOM_OVERLAP",
            "This room is assigned to another stay".to_owned(),
        ));
    }
    if stay_state == "in_house" {
        let not_ready = data_str(&room.data, "cleanliness") != "inspected"
            || records.iter().any(|record| {
                record.kind == "stay"
                    && record.id != input.stay_id
                    && data_str(&record.data, "state") == "in_house"
                    && data_str(&record.data, "roomId") == input.room_id
            });
        if not_ready {
            return Err(conflict_error(
                "PMS_ROOM_NOT_READY",
                "Room has not passed inspection or has a guest".to_owned(),
            ));
        }
    }

    let moving_in_house =
        !stay_room.is_empty() && stay_room != input.room_id && stay_state == "in_house";
    let mut segments: Vec<Value> = find_record(records, "stay", &input.stay_id)
        .ok_or_else(record_not_found_error)?
        .data
        .get("segments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if moving_in_house {
        let old_room_id = stay_room.clone();
        let old_room =
            find_record_mut(records, "room", &old_room_id).ok_or_else(record_not_found_error)?;
        let cycle = data_i64(&old_room.data, "cleaningCycle") + 1;
        if let Some(object) = old_room.data.as_object_mut() {
            object.insert("cleanliness".into(), Value::from("dirty"));
            object.insert("cleaningCycle".into(), Value::from(cycle));
            object.insert("dnd".into(), Value::from(false));
        }
        old_room.version += 1;
        old_room.updated_at = now;
        for task in records.iter_mut().filter(|record| {
            record.kind == "task"
                && data_str(&record.data, "roomId") == old_room_id
                && !matches!(data_str(&record.data, "state"), "done" | "superseded")
                && data_str(&record.data, "type") != "maintenance"
        }) {
            if let Some(object) = task.data.as_object_mut() {
                object.insert("state".into(), Value::from("superseded"));
            }
            task.version += 1;
            task.updated_at = now;
        }
        let departure_exists = records.iter().any(|record| {
            record.kind == "task"
                && data_str(&record.data, "roomId") == old_room_id
                && data_str(&record.data, "type") == "departure"
                && data_str(&record.data, "date") == business_date
                && data_str(&record.data, "stayId") == input.stay_id
                && data_i64(&record.data, "roomCycle") == cycle
        });
        if !departure_exists {
            records.push(PmsRecord {
                id: new_task_id.to_owned(),
                kind: "task".to_owned(),
                version: 1,
                updated_at: now,
                data: serde_json::json!({
                    "roomCycle": cycle,
                    "roomId": old_room_id,
                    "type": "departure",
                    "stayId": input.stay_id,
                    "date": business_date,
                    "assigneeId": "",
                    "priority": "urgent",
                    "state": "pending",
                    "checklist": ["Bathroom", "Bed and linen", "Floor and dust", "Minibar", "Equipment and safety"],
                    "checked": [],
                    "notes": "",
                    "completedBy": "",
                    "inspectedBy": "",
                }),
            });
        }
        segments = segments
            .into_iter()
            .filter_map(|mut segment| {
                let seg_from = data_str(&segment, "from").to_owned();
                let seg_to = data_str(&segment, "to").to_owned();
                let new_to = if seg_to.as_str() > from.as_str() {
                    from.clone()
                } else {
                    seg_to
                };
                if new_to.as_str() > seg_from.as_str() {
                    if let Some(object) = segment.as_object_mut() {
                        object.insert("to".into(), Value::from(new_to));
                    }
                    Some(segment)
                } else {
                    None
                }
            })
            .collect();
    } else if stay_state == "reserved" {
        segments.clear();
    }
    // The engine appends only when the room changed or no segment
    // survived the rewrite.
    if stay_room != input.room_id || segments.is_empty() {
        segments.push(serde_json::json!({
            "roomId": input.room_id,
            "from": from,
            "to": stay_departure,
        }));
    }
    let stay =
        find_record_mut(records, "stay", &input.stay_id).ok_or_else(record_not_found_error)?;
    if let Some(object) = stay.data.as_object_mut() {
        object.insert("segments".into(), Value::Array(segments));
        object.insert("roomId".into(), Value::from(input.room_id.clone()));
    }
    stay.version += 1;
    stay.updated_at = now;
    if let Some(reservation) = find_record_mut(records, "reservation", &stay_reservation) {
        let mut history = match reservation.data.get("history") {
            None => Vec::new(),
            Some(Value::Array(values)) => values.clone(),
            Some(_) => return Err(invalid("Invalid reservation history")),
        };
        history.push(serde_json::json!({
            "at": now,
            "actor": user_id,
            "action": input.operation.history_action(),
        }));
        if let Some(object) = reservation.data.as_object_mut() {
            object.insert("history".into(), Value::Array(history));
        }
        reservation.version += 1;
        reservation.updated_at = now;
    }
    check_account_amounts(records)?;
    Ok(input.stay_id.clone())
}

/// JS-truthiness field reads over stored record data. Snapshot rows are
/// owner-persisted JSON; absent or mistyped fields read as the JS
/// `undefined`/`false`/`0` the retained engine would compare against.
fn data_str<'a>(data: &'a Value, field: &str) -> &'a str {
    data.get(field).and_then(Value::as_str).unwrap_or("")
}

fn data_bool(data: &Value, field: &str) -> bool {
    data.get(field).and_then(Value::as_bool) == Some(true)
}

fn data_i64(data: &Value, field: &str) -> i64 {
    data.get(field).and_then(Value::as_i64).unwrap_or(0)
}

/// `expiresAt` as the engine tests it (`!expiresAt || expiresAt > asOf`):
/// absent, null, false and 0 all read as "no expiry".
fn data_expiry(data: &Value, field: &str) -> Option<i64> {
    match data.get(field).and_then(Value::as_i64) {
        Some(value) if value != 0 => Some(value),
        _ => None,
    }
}

fn child_age_count(data: &Value) -> i64 {
    data.get("childAges")
        .and_then(Value::as_array)
        .map_or(0, |ages| ages.len() as i64)
}

fn stay_segment_room_ids(data: &Value) -> Vec<String> {
    data.get("segments")
        .and_then(Value::as_array)
        .map(|segments| {
            segments
                .iter()
                .filter_map(|segment| segment.get("roomId").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Retained `stayTypeOnDate` (`pms-inventory-domain.ts:3-5`).
fn stay_type_on_date<'a>(data: &'a Value, date: &str) -> &'a str {
    if let Some(periods) = data.get("roomTypePeriods").and_then(Value::as_array) {
        for period in periods {
            let from = data_str(period, "from");
            let to = data_str(period, "to");
            if from <= date && date < to {
                return data_str(period, "typeId");
            }
        }
    }
    data_str(data, "typeId")
}

/// Retained `dates(from, to)` (`pms-model.ts:452-460`): the half-open
/// night list, abort-class (`PMS_STAY_TOO_LONG` plain Error) past 730
/// nights. Unparseable stored dates contribute no nights (the retained
/// string loop cannot iterate them either); valid owner rows always
/// parse.
fn date_range(from: &str, to: &str) -> Result<Vec<String>, SimulateError> {
    let (Some(start), Some(end)) = (parse_date(from), parse_date(to)) else {
        return Ok(Vec::new());
    };
    if end - start > 730 {
        return Err(SimulateError::aborting(
            FailureKind::Unavailable,
            "PMS_STAY_TOO_LONG",
            "PMS_STAY_TOO_LONG".to_owned(),
        ));
    }
    Ok((start..end).map(format_day).collect())
}

fn format_day(days: i64) -> String {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Retained `groupPickupCount(s, blockId, date)` with no excluded stay
/// (`pms-inventory-domain.ts:6-22`).
fn group_pickup_count(records: &[PmsRecord], block_id: &str, date: &str, as_of: i64) -> i64 {
    let Some(block) = find_record(records, "block", block_id) else {
        return 0;
    };
    let picked: Vec<&str> = block
        .data
        .get("pickedStayIds")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let live: Vec<&PmsRecord> = records
        .iter()
        .filter(|record| {
            record.kind == "stay"
                && picked.contains(&record.id.as_str())
                && matches!(data_str(&record.data, "state"), "reserved" | "in_house")
        })
        .collect();
    let mut used: Vec<&str> = live
        .iter()
        .filter(|stay| {
            data_str(&stay.data, "arrival") <= date
                && date < data_str(&stay.data, "departure")
                && stay_type_on_date(&stay.data, date) == data_str(&block.data, "typeId")
        })
        .map(|stay| stay.id.as_str())
        .collect();
    for hold in records.iter().filter(|record| record.kind == "block") {
        let applies = data_str(&hold.data, "state") == "active"
            && !data_str(&hold.data, "bookingChangeId").is_empty()
            && data_str(&hold.data, "from") <= date
            && date < data_str(&hold.data, "to")
            && data_expiry(&hold.data, "expiresAt").is_none_or(|expiry| expiry > as_of);
        if !applies {
            continue;
        }
        if let Some(claims) = hold.data.get("groupPickupClaims").and_then(Value::as_array) {
            for claim in claims {
                let stay_id = data_str(claim, "stayId");
                if data_str(claim, "blockId") == block_id
                    && live.iter().any(|stay| stay.id == stay_id)
                    && !used.contains(&stay_id)
                {
                    used.push(stay_id);
                }
            }
        }
    }
    used.len() as i64
}

/// Retained `availability(s, typeId, date).available` with no exclusions
/// (`pms-inventory-domain.ts:34-92`).
fn available_on(
    records: &[PmsRecord],
    type_id: &str,
    date: &str,
    business_date: &str,
    as_of: i64,
    exclude_block: &str,
) -> i64 {
    let unavailable: Vec<&str> = records
        .iter()
        .filter(|record| {
            record.kind == "block"
                && data_str(&record.data, "kind") == "maintenance"
                && data_str(&record.data, "state") == "active"
                && data_str(&record.data, "from") <= date
        })
        .map(|block| data_str(&block.data, "roomId"))
        .collect();
    let capacity = records
        .iter()
        .filter(|record| {
            record.kind == "room"
                && data_str(&record.data, "typeId") == type_id
                && data_bool(&record.data, "active")
                && !unavailable.contains(&record.id.as_str())
        })
        .count() as i64;
    let occupied = records
        .iter()
        .filter(|record| {
            record.kind == "stay"
                && stay_type_on_date(&record.data, date) == type_id
                && matches!(data_str(&record.data, "state"), "reserved" | "in_house")
                && data_str(&record.data, "arrival") <= date
                && date < data_str(&record.data, "departure")
        })
        .count() as i64;
    let held: i64 = records
        .iter()
        .filter(|record| {
            record.kind == "block"
                && record.id != exclude_block
                && !data_bool(&record.data, "quotaOnly")
                && data_str(&record.data, "kind") == "group"
                && data_str(&record.data, "state") == "active"
                && data_expiry(&record.data, "expiresAt").is_none_or(|expiry| expiry > as_of)
                && data_str(&record.data, "typeId") == type_id
                && data_str(&record.data, "from") <= date
                && date < data_str(&record.data, "to")
                && data_str(&record.data, "releaseDate") > business_date
        })
        .map(|block| {
            (data_i64(&block.data, "quantity")
                - group_pickup_count(records, &block.id, date, as_of))
            .max(0)
        })
        .sum();
    capacity - occupied - held
}

/// Retained `reconcileCapacity` (`pms-engine.ts:459-481`): every room
/// type must keep nonnegative availability on every night a nonterminal
/// stay or an active block touches; the first offending night is
/// reported (`PMS_SOLD_OUT`, collect-class).
fn reconcile_capacity(
    records: &[PmsRecord],
    business_date: &str,
    as_of: i64,
) -> Result<(), SimulateError> {
    let stays: Vec<&PmsRecord> = records
        .iter()
        .filter(|record| {
            record.kind == "stay"
                && matches!(data_str(&record.data, "state"), "reserved" | "in_house")
        })
        .collect();
    for room_type in records.iter().filter(|r| r.kind == "room_type") {
        let mut days: Vec<String> = Vec::new();
        for stay in &stays {
            for date in date_range(
                data_str(&stay.data, "arrival"),
                data_str(&stay.data, "departure"),
            )? {
                if !days.contains(&date) {
                    days.push(date);
                }
            }
        }
        for block in records.iter().filter(|record| {
            record.kind == "block"
                && data_str(&record.data, "state") == "active"
                && (data_str(&record.data, "typeId") == room_type.id.as_str()
                    || !data_str(&record.data, "roomId").is_empty())
        }) {
            for date in date_range(data_str(&block.data, "from"), data_str(&block.data, "to"))? {
                if !days.contains(&date) {
                    days.push(date);
                }
            }
        }
        for date in &days {
            if available_on(records, &room_type.id, date, business_date, as_of, "") < 0 {
                return Err(SimulateError::conflict(
                    "PMS_SOLD_OUT",
                    format!("Not enough rooms on {date}"),
                ));
            }
        }
    }
    Ok(())
}

/// One definition rate row (the `pmsImportSchema` shape,
/// `pms-import.ts:11`), with the room type still named by source key.
#[derive(Clone, Copy, Debug)]
pub struct ImportRateRow<'a> {
    pub key: &'a str,
    pub existing_id: Option<&'a str>,
    pub name: &'a str,
    pub type_key: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub price_minor: i64,
}

/// One definition guest row (`pms-import.ts:12`). `party_id` is carried
/// for the reservation guest-account stamping, never stored on the guest.
#[derive(Clone, Copy, Debug)]
pub struct ImportGuestRow<'a> {
    pub key: &'a str,
    pub existing_id: Option<&'a str>,
    pub party_id: Option<&'a str>,
    pub name: &'a str,
    pub email: &'a str,
    pub phone: &'a str,
}

/// The retained `existing()` short-circuit (`import.ts:188-191`): an
/// `existingId` row only proves the record exists in the snapshot and
/// returns it untouched; the engine is never called. A miss is
/// abort-class ([`existing_record_missing_error`]), exactly as the
/// plain `Error` escapes the TS simulation.
pub fn require_existing_id(
    records: &[PmsRecord],
    kind: &str,
    existing_id: &str,
) -> Result<String, SimulateError> {
    if find_record(records, kind, existing_id).is_none() {
        return Err(existing_record_missing_error());
    }
    Ok(existing_id.to_owned())
}

/// Simulate one definition rate row (`import.ts:196-197`): `existingId`
/// rows short-circuit; otherwise the type key resolves through the
/// successful room-types map and `rate.save` runs with Zod defaults under
/// the row's ordinal-0 deterministic id. Keys are the definition-trimmed
/// source keys the retained schema produces.
pub fn plan_import_rate_row(
    records: &mut Vec<PmsRecord>,
    batch_id: &str,
    row: &ImportRateRow<'_>,
    room_types: &HashMap<String, String>,
    now: i64,
) -> Result<String, SimulateError> {
    if let Some(existing_id) = row.existing_id {
        return require_existing_id(records, "rate", existing_id);
    }
    let type_id = resolve_source_key(room_types, "roomTypes", ecma_trim(row.type_key))?;
    let input =
        RateSaveInput::import_defaults(row.name, type_id, row.from, row.to, row.price_minor);
    let new_id = import_command_id(batch_id, "rates", ecma_trim(row.key), 0);
    plan_rate_save(records, &input, &new_id, now)
}

/// Simulate one definition guest row (`import.ts:198-199`).
pub fn plan_import_guest_row(
    records: &mut Vec<PmsRecord>,
    batch_id: &str,
    row: &ImportGuestRow<'_>,
    now: i64,
) -> Result<String, SimulateError> {
    if let Some(existing_id) = row.existing_id {
        return require_existing_id(records, "guest", existing_id);
    }
    let input = GuestSaveInput::import_defaults(row.name, row.email, row.phone);
    let new_id = import_command_id(batch_id, "guests", ecma_trim(row.key), 0);
    plan_guest_save(records, &input, &new_id, now)
}

/// One definition room-type row (`pms-import.ts:9`).
#[derive(Clone, Copy, Debug)]
pub struct ImportRoomTypeRow<'a> {
    pub key: &'a str,
    pub existing_id: Option<&'a str>,
    pub name: &'a str,
    pub capacity: i64,
    pub amenities: &'a str,
}

/// One definition room row (`pms-import.ts:10`); `building`/`floor` are
/// the schema-defaulted `""` when the source omits them.
#[derive(Clone, Copy, Debug)]
pub struct ImportRoomRow<'a> {
    pub key: &'a str,
    pub existing_id: Option<&'a str>,
    pub number: &'a str,
    pub type_key: &'a str,
    pub building: &'a str,
    pub floor: &'a str,
}

/// Simulate one definition room-type row (`import.ts:192-193`).
pub fn plan_import_room_type_row(
    records: &mut Vec<PmsRecord>,
    batch_id: &str,
    row: &ImportRoomTypeRow<'_>,
    now: i64,
) -> Result<String, SimulateError> {
    if let Some(existing_id) = row.existing_id {
        return require_existing_id(records, "room_type", existing_id);
    }
    let input = RoomTypeSaveInput::import_defaults(row.name, row.capacity, row.amenities);
    let new_id = import_command_id(batch_id, "roomTypes", ecma_trim(row.key), 0);
    plan_room_type_save(records, &input, &new_id, now)
}

/// Simulate one definition room row (`import.ts:194-195`): the type key
/// resolves through the successful room-types map before `room.save`.
pub fn plan_import_room_row(
    records: &mut Vec<PmsRecord>,
    batch_id: &str,
    row: &ImportRoomRow<'_>,
    room_types: &HashMap<String, String>,
    now: i64,
    business_date: &str,
) -> Result<String, SimulateError> {
    if let Some(existing_id) = row.existing_id {
        return require_existing_id(records, "room", existing_id);
    }
    let type_id = resolve_source_key(room_types, "roomTypes", ecma_trim(row.type_key))?;
    let input = RoomSaveInput::import_defaults(row.number, type_id, row.building, row.floor);
    let new_id = import_command_id(batch_id, "rooms", ecma_trim(row.key), 0);
    plan_room_save(records, &input, &new_id, now, business_date)
}

/// One reservation row's opening rules input (`import.ts:200-211`).
#[derive(Clone, Copy, Debug)]
pub struct ReservationOpeningInput<'a> {
    pub arrival: &'a str,
    pub departure: &'a str,
    pub state: &'a str,
    pub room_key: Option<&'a str>,
    pub cutover_date: &'a str,
    pub opening_due: i64,
    pub opening_advance: i64,
    pub opening_advance_tax: i64,
    pub opening_invoice_id: Option<&'a str>,
}

/// The retained opening-reservation rules, in order (`import.ts:204-211`):
/// departure after arrival and cutover, an in-house stay needs a room and
/// an arrival on/before cutover, prepaid tax within the advance, and a
/// positive due needs its original Finance opening invoice id.
pub fn validate_reservation_opening(
    input: &ReservationOpeningInput<'_>,
) -> Result<(), SimulateError> {
    if input.departure <= input.cutover_date || input.departure <= input.arrival {
        return Err(SimulateError::conflict(
            "PMS_IMPORT_DATES",
            "Import only open stays departing after the cutover date.".to_owned(),
        ));
    }
    let room_missing = input.room_key.is_none_or(|key| ecma_trim(key).is_empty());
    if input.state == "in_house" && (room_missing || input.arrival > input.cutover_date) {
        return Err(SimulateError::conflict(
            "PMS_IMPORT_ROOM",
            "An in-house stay needs an assigned room and an arrival on or before cutover."
                .to_owned(),
        ));
    }
    if input.opening_advance_tax > input.opening_advance {
        return Err(SimulateError::conflict(
            "PMS_IMPORT_TAX",
            "Prepaid tax cannot exceed the advance balance.".to_owned(),
        ));
    }
    let invoice_missing = input
        .opening_invoice_id
        .is_none_or(|id| ecma_trim(id).is_empty());
    if input.opening_due != 0 && invoice_missing {
        return Err(SimulateError::conflict(
            "PMS_IMPORT_RECEIVABLE",
            "Opening receivables need the original Finance opening invoice ID.".to_owned(),
        ));
    }
    Ok(())
}

/// One synthetic opening pocket (`import.ts:232-239`): which entry the
/// apply flow writes for a nonzero due/advance/deposit balance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpeningPocketFact {
    pub pocket: &'static str,
    pub entry_id: String,
    pub kind: &'static str,
    pub total: i64,
    pub source_key: String,
}

/// The nonzero opening pockets in the retained due/advance/deposit order
/// (`import.ts:232-235`); `advanceTax` rides on the guest account, never
/// as its own entry.
pub fn opening_pocket_facts(
    batch_id: &str,
    reservation_key: &str,
    due: i64,
    advance: i64,
    deposit: i64,
) -> Vec<OpeningPocketFact> {
    [
        ("due", due, "charge"),
        ("advance", advance, "payment"),
        ("deposit", deposit, "deposit"),
    ]
    .into_iter()
    .filter(|(_, total, _)| *total != 0)
    .map(|(pocket, total, kind)| OpeningPocketFact {
        pocket,
        entry_id: opening_entry_id(batch_id, reservation_key, pocket),
        kind,
        total,
        source_key: format!("opening:{batch_id}:{reservation_key}:{pocket}"),
    })
    .collect()
}

/// Inputs for one synthetic opening `entry` record (`import.ts:236-238`).
#[derive(Clone, Copy, Debug)]
pub struct OpeningEntryInput<'a> {
    pub batch_id: &'a str,
    pub reservation_key: &'a str,
    pub pocket: &'a str,
    pub total: i64,
    pub guest_account_id: &'a str,
    pub stay_id: &'a str,
    pub cutover_date: &'a str,
    pub source: &'a str,
    pub user_id: &'a str,
    pub now: i64,
}

/// Build the synthetic opening entry the simulation pushes for a pocket
/// (`import.ts:236-238`): zero net/service/tax, `method: "opening"`,
/// `reference` = batch id, and the `opening:<batch>:<key>:<pocket>`
/// source key the apply flow later stamps with the journal id.
pub fn opening_entry_record(input: &OpeningEntryInput<'_>) -> PmsRecord {
    PmsRecord {
        id: opening_entry_id(input.batch_id, input.reservation_key, input.pocket),
        kind: "entry".to_owned(),
        version: 1,
        updated_at: input.now,
        data: serde_json::json!({
            "guestAccountId": input.guest_account_id,
            "stayId": input.stay_id,
            "date": input.cutover_date,
            "kind": if input.pocket == "due" {
                "charge"
            } else if input.pocket == "deposit" {
                "deposit"
            } else {
                "payment"
            },
            "description": format!(
                "Opening {} · {} {}",
                input.pocket, input.source, input.reservation_key
            ),
            "total": input.total,
            "net": 0,
            "service": 0,
            "tax": 0,
            "method": "opening",
            "reference": input.batch_id,
            "sourceKey": format!(
                "opening:{}:{}:{}",
                input.batch_id, input.reservation_key, input.pocket
            ),
            "originalId": "",
            "shiftId": "",
            "actorId": input.user_id,
            "at": input.now,
        }),
    }
}

/// One applied reservation link (`import.ts:240`): the facts the apply
/// flow stamps party/payment/balance/document rows from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportLink {
    pub source_key: String,
    pub guest_account_id: String,
    pub reservation_id: String,
    pub opening_invoice_id: Option<String>,
}

/// One definition reservation row (`pms-import.ts:13-15`): the full row
/// [`plan_import_reservation_row`] consumes.
#[derive(Clone, Copy, Debug)]
pub struct ImportReservationRow<'a> {
    pub key: &'a str,
    pub guest_key: &'a str,
    pub type_key: &'a str,
    pub rate_key: &'a str,
    pub room_key: Option<&'a str>,
    pub arrival: &'a str,
    pub departure: &'a str,
    pub adults: i64,
    pub state: &'a str,
    pub opening_invoice_id: Option<&'a str>,
    pub opening_due: i64,
    pub opening_advance: i64,
    pub opening_advance_tax: i64,
    pub opening_deposit: i64,
}

/// Batch/actor facts one import reservation row runs under
/// (`import.ts:151,200-242`): the deterministic-id batch, cutover and
/// business dates, actor, definition source and nightly pricing.
#[derive(Clone, Copy)]
pub struct ImportReservationContext<'a> {
    pub batch_id: &'a str,
    pub cutover_date: &'a str,
    pub business_date: &'a str,
    pub user_id: &'a str,
    pub source: &'a str,
    pub pricing: PricingConfig,
    pub now: i64,
    pub booking_policy: Option<BookingPolicyFacts<'a>>,
    pub deadline_port: &'a dyn LocalDeadlinePort,
}

impl fmt::Debug for ImportReservationContext<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ImportReservationContext")
            .field("batch_id", &self.batch_id)
            .field("cutover_date", &self.cutover_date)
            .field("business_date", &self.business_date)
            .field("user_id", &self.user_id)
            .field("source", &self.source)
            .field("pricing", &self.pricing)
            .field("now", &self.now)
            .field("booking_policy", &self.booking_policy)
            .field("deadline_port", &"<deadline port>")
            .finish()
    }
}

/// Simulate one definition reservation row (`import.ts:200-242`): the
/// opening rules, key resolution in retained order (guests, roomTypes,
/// rates — then rooms only after `reservation.create` succeeds),
/// `reservation.create` with the arrival clamped to cutover, the
/// optional `stay.assign`, the manual opening mutations (arrival
/// rewrite, in-house state/`checkedInAt`/segment starts, reservation
/// history overwrite, guest-account `partyId` and opening pockets —
/// none of them touch versions), the synthetic opening entries, and the
/// resulting [`ImportLink`]. On failure the caller rolls the snapshot
/// back (`simulate_row`).
#[allow(clippy::too_many_arguments)]
pub fn plan_import_reservation_row(
    records: &mut Vec<PmsRecord>,
    row: &ImportReservationRow<'_>,
    guests_definition: &[ImportGuestRow<'_>],
    guest_ids: &HashMap<String, String>,
    room_type_ids: &HashMap<String, String>,
    rate_ids: &HashMap<String, String>,
    room_ids: &HashMap<String, String>,
    ctx: &ImportReservationContext<'_>,
) -> Result<ImportLink, SimulateError> {
    let key = ecma_trim(row.key).to_owned();
    validate_reservation_opening(&ReservationOpeningInput {
        arrival: row.arrival,
        departure: row.departure,
        state: row.state,
        room_key: row.room_key,
        cutover_date: ctx.cutover_date,
        opening_due: row.opening_due,
        opening_advance: row.opening_advance,
        opening_advance_tax: row.opening_advance_tax,
        opening_invoice_id: row.opening_invoice_id,
    })?;
    let guest_id = resolve_source_key(guest_ids, "guests", ecma_trim(row.guest_key))?.to_owned();
    let type_id =
        resolve_source_key(room_type_ids, "roomTypes", ecma_trim(row.type_key))?.to_owned();
    let rate_id = resolve_source_key(rate_ids, "rates", ecma_trim(row.rate_key))?.to_owned();
    let create_arrival = if row.arrival < ctx.cutover_date {
        ctx.cutover_date
    } else {
        row.arrival
    };
    let uuid_strings: Vec<String> = (0..4)
        .map(|ordinal| import_command_id(ctx.batch_id, "reservations", &key, ordinal))
        .collect();
    let uuids: Vec<&str> = uuid_strings.iter().map(String::as_str).collect();
    let reservation_id = plan_reservation_create(
        records,
        &ReservationCreateInput {
            guest_id: Some(guest_id),
            guest: None,
            source: ctx.source.to_owned(),
            campaign_code: String::new(),
            external_ref: key.clone(),
            group_name: String::new(),
            notes: String::new(),
            block_id: String::new(),
            payment_pending: false,
            quote: None,
            rooms: vec![ReservationLineInput {
                type_id,
                rate_id,
                arrival: create_arrival.to_owned(),
                departure: row.departure.to_owned(),
                adults: row.adults,
                child_ages: Vec::new(),
                quantity: 1,
            }],
        },
        &uuids,
        &ReservationContext {
            business_date: ctx.business_date,
            property_id: "",
            currency: "THB",
            user_id: ctx.user_id,
            now: ctx.now,
            pricing: ctx.pricing,
            booking_policy: ctx.booking_policy,
            deadline_port: ctx.deadline_port,
        },
    )?;
    let stay_id = records
        .iter()
        .find(|record| {
            record.kind == "stay" && data_str(&record.data, "reservationId") == reservation_id
        })
        .map(|record| record.id.clone())
        .ok_or_else(existing_record_missing_error)?;
    if let Some(room_key) = row.room_key {
        let room_id = resolve_source_key(room_ids, "rooms", ecma_trim(room_key))?.to_owned();
        let task_id = import_command_id(ctx.batch_id, "assign", &key, 0);
        plan_stay_assign(
            records,
            &StayAssignInput {
                operation: StayAssignOperation::Assign,
                stay_id: stay_id.clone(),
                room_id,
                reason: String::new(),
            },
            &task_id,
            ctx.business_date,
            ctx.user_id,
            ctx.now,
        )?;
    }
    let guest_account_id = {
        let stay =
            find_record_mut(records, "stay", &stay_id).ok_or_else(existing_record_missing_error)?;
        let account_id = data_str(&stay.data, "guestAccountId").to_owned();
        if let Some(object) = stay.data.as_object_mut() {
            object.insert("arrival".into(), Value::from(row.arrival));
            if row.state == "in_house" {
                object.insert("state".into(), Value::from("in_house"));
                object.insert("checkedInAt".into(), Value::from(ctx.now));
                if let Some(segments) = object.get_mut("segments").and_then(Value::as_array_mut) {
                    for segment in segments {
                        if let Some(segment_object) = segment.as_object_mut() {
                            segment_object.insert("from".into(), Value::from(row.arrival));
                        }
                    }
                }
            }
        }
        account_id
    };
    {
        let reservation = find_record_mut(records, "reservation", &reservation_id)
            .ok_or_else(existing_record_missing_error)?;
        if let Some(object) = reservation.data.as_object_mut() {
            object.insert(
                "history".into(),
                serde_json::json!([{
                    "at": ctx.now,
                    "actor": ctx.user_id,
                    "action": format!(
                        "Imported at cutover {}; historical charges remain in opening journal",
                        ctx.cutover_date
                    ),
                }]),
            );
        }
    }
    {
        let party_id = guests_definition
            .iter()
            .find(|guest| ecma_trim(guest.key) == ecma_trim(row.guest_key))
            .and_then(|guest| guest.party_id)
            .filter(|party| !party.is_empty())
            .map(str::to_owned);
        let account = find_record_mut(records, "guest_account", &guest_account_id)
            .ok_or_else(existing_record_missing_error)?;
        if let Some(object) = account.data.as_object_mut() {
            if let Some(party_id) = party_id {
                object.insert("partyId".into(), Value::from(party_id));
            }
            object.insert("due".into(), Value::from(row.opening_due));
            object.insert("advance".into(), Value::from(row.opening_advance));
            object.insert("advanceTax".into(), Value::from(row.opening_advance_tax));
            object.insert("deposit".into(), Value::from(row.opening_deposit));
        }
    }
    for fact in opening_pocket_facts(
        ctx.batch_id,
        &key,
        row.opening_due,
        row.opening_advance,
        row.opening_deposit,
    ) {
        records.push(opening_entry_record(&OpeningEntryInput {
            batch_id: ctx.batch_id,
            reservation_key: &key,
            pocket: fact.pocket,
            total: fact.total,
            guest_account_id: &guest_account_id,
            stay_id: &stay_id,
            cutover_date: ctx.cutover_date,
            source: ctx.source,
            user_id: ctx.user_id,
            now: ctx.now,
        }));
    }
    Ok(ImportLink {
        source_key: key,
        guest_account_id,
        reservation_id,
        opening_invoice_id: row.opening_invoice_id.map(str::to_owned),
    })
}

/// The definition categories in retained simulate order
/// (`import.ts:192-200`): roomTypes, rooms, rates, guests, reservations.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImportDefinition<'a> {
    pub room_types: &'a [ImportRoomTypeRow<'a>],
    pub rooms: &'a [ImportRoomRow<'a>],
    pub rates: &'a [ImportRateRow<'a>],
    pub guests: &'a [ImportGuestRow<'a>],
    pub reservations: &'a [ImportReservationRow<'a>],
}

/// Owned room-type row of a parsed definition (see [`parse_import_definition`]).
#[derive(Clone, Debug)]
pub struct OwnedRoomTypeRow {
    pub key: String,
    pub existing_id: Option<String>,
    pub name: String,
    pub capacity: i64,
    pub amenities: String,
}

/// Owned room row of a parsed definition.
#[derive(Clone, Debug)]
pub struct OwnedRoomRow {
    pub key: String,
    pub existing_id: Option<String>,
    pub number: String,
    pub type_key: String,
    pub building: String,
    pub floor: String,
}

/// Owned rate row of a parsed definition.
#[derive(Clone, Debug)]
pub struct OwnedRateRow {
    pub key: String,
    pub existing_id: Option<String>,
    pub name: String,
    pub type_key: String,
    pub from: String,
    pub to: String,
    pub price_minor: i64,
}

/// Owned guest row of a parsed definition.
#[derive(Clone, Debug)]
pub struct OwnedGuestRow {
    pub key: String,
    pub existing_id: Option<String>,
    pub party_id: Option<String>,
    pub name: String,
    pub email: String,
    pub phone: String,
}

/// Owned reservation row of a parsed definition.
#[derive(Clone, Debug)]
pub struct OwnedReservationRow {
    pub key: String,
    pub guest_key: String,
    pub type_key: String,
    pub rate_key: String,
    pub room_key: Option<String>,
    pub arrival: String,
    pub departure: String,
    pub adults: i64,
    pub state: String,
    pub opening_invoice_id: Option<String>,
    pub opening_due: i64,
    pub opening_advance: i64,
    pub opening_advance_tax: i64,
    pub opening_deposit: i64,
}

/// A definition JSON fact parsed once into owned rows the orchestrator
/// consumes through [`OwnedDefinition::borrowed_rows`]. Validation is the
/// retained import definition validation (`pms_import::parse_definition`,
/// applied again by `validate_preview_report` at preview time); this
/// projection adds no rule of its own.
#[derive(Clone, Debug)]
pub struct OwnedDefinition {
    pub source: String,
    pub cutover_date: String,
    pub room_types: Vec<OwnedRoomTypeRow>,
    pub rooms: Vec<OwnedRoomRow>,
    pub rates: Vec<OwnedRateRow>,
    pub guests: Vec<OwnedGuestRow>,
    pub reservations: Vec<OwnedReservationRow>,
}

/// The borrowed row slices over an [`OwnedDefinition`]'s strings, built
/// for one simulation run in the caller's scope.
#[derive(Clone, Debug)]
pub struct BorrowedDefinition<'a> {
    pub room_types: Vec<ImportRoomTypeRow<'a>>,
    pub rooms: Vec<ImportRoomRow<'a>>,
    pub rates: Vec<ImportRateRow<'a>>,
    pub guests: Vec<ImportGuestRow<'a>>,
    pub reservations: Vec<ImportReservationRow<'a>>,
}

impl BorrowedDefinition<'_> {
    /// The [`ImportDefinition`] over these rows.
    pub fn definition(&self) -> ImportDefinition<'_> {
        ImportDefinition {
            room_types: &self.room_types,
            rooms: &self.rooms,
            rates: &self.rates,
            guests: &self.guests,
            reservations: &self.reservations,
        }
    }
}

impl OwnedDefinition {
    /// Project the owned rows into borrowed planner rows over this
    /// definition's strings.
    pub fn borrowed_rows(&self) -> BorrowedDefinition<'_> {
        BorrowedDefinition {
            room_types: self
                .room_types
                .iter()
                .map(|row| ImportRoomTypeRow {
                    key: &row.key,
                    existing_id: row.existing_id.as_deref(),
                    name: &row.name,
                    capacity: row.capacity,
                    amenities: &row.amenities,
                })
                .collect(),
            rooms: self
                .rooms
                .iter()
                .map(|row| ImportRoomRow {
                    key: &row.key,
                    existing_id: row.existing_id.as_deref(),
                    number: &row.number,
                    type_key: &row.type_key,
                    building: &row.building,
                    floor: &row.floor,
                })
                .collect(),
            rates: self
                .rates
                .iter()
                .map(|row| ImportRateRow {
                    key: &row.key,
                    existing_id: row.existing_id.as_deref(),
                    name: &row.name,
                    type_key: &row.type_key,
                    from: &row.from,
                    to: &row.to,
                    price_minor: row.price_minor,
                })
                .collect(),
            guests: self
                .guests
                .iter()
                .map(|row| ImportGuestRow {
                    key: &row.key,
                    existing_id: row.existing_id.as_deref(),
                    party_id: row.party_id.as_deref(),
                    name: &row.name,
                    email: &row.email,
                    phone: &row.phone,
                })
                .collect(),
            reservations: self
                .reservations
                .iter()
                .map(|row| ImportReservationRow {
                    key: &row.key,
                    guest_key: &row.guest_key,
                    type_key: &row.type_key,
                    rate_key: &row.rate_key,
                    room_key: row.room_key.as_deref(),
                    arrival: &row.arrival,
                    departure: &row.departure,
                    adults: row.adults,
                    state: &row.state,
                    opening_invoice_id: row.opening_invoice_id.as_deref(),
                    opening_due: row.opening_due,
                    opening_advance: row.opening_advance,
                    opening_advance_tax: row.opening_advance_tax,
                    opening_deposit: row.opening_deposit,
                })
                .collect(),
        }
    }
}

/// Parse one stored definition JSON fact for the simulation wiring. The
/// room-type rows ride validation as JSON values, so their projected
/// fields are read back from that already-validated shape; every other
/// category reuses the typed rows `validate_preview_report` checks.
pub fn parse_import_definition(definition_json: &str) -> Result<OwnedDefinition, BusinessError> {
    let def = super::pms_import::parse_definition(definition_json)?;
    let mut room_types = Vec::with_capacity(def.room_types.len());
    for row in &def.room_types {
        let text = |field: &str| row.get(field).and_then(Value::as_str);
        let (Some(key), Some(name), Some(capacity)) = (
            text("key"),
            text("name"),
            row.get("capacity").and_then(Value::as_i64),
        ) else {
            return Err(super::pms_import::invalid());
        };
        room_types.push(OwnedRoomTypeRow {
            key: key.to_owned(),
            existing_id: text("existingId").map(str::to_owned),
            name: name.to_owned(),
            capacity,
            amenities: text("amenities").unwrap_or_default().to_owned(),
        });
    }
    Ok(OwnedDefinition {
        source: def.source,
        cutover_date: def.cutover_date,
        room_types,
        rooms: def
            .rooms
            .into_iter()
            .map(|row| OwnedRoomRow {
                key: row.key,
                existing_id: row.existing_id,
                number: row.number,
                type_key: row.type_key,
                building: row.building,
                floor: row.floor,
            })
            .collect(),
        rates: def
            .rates
            .into_iter()
            .map(|row| OwnedRateRow {
                key: row.key,
                existing_id: row.existing_id,
                name: row.name,
                type_key: row.type_key,
                from: row.from_date,
                to: row.to,
                price_minor: row.price_minor,
            })
            .collect(),
        guests: def
            .guests
            .into_iter()
            .map(|row| OwnedGuestRow {
                key: row.key,
                existing_id: row.existing_id,
                party_id: row.party_id,
                name: row.name,
                email: row.email,
                phone: row.phone,
            })
            .collect(),
        reservations: def
            .reservations
            .into_iter()
            .map(|row| OwnedReservationRow {
                key: row.key,
                guest_key: row.guest_key,
                type_key: row.type_key,
                rate_key: row.rate_key,
                room_key: row.room_key,
                arrival: row.arrival,
                departure: row.departure,
                adults: row.adults,
                state: row.state,
                opening_invoice_id: row.opening_invoice_id,
                opening_due: row.opening.due,
                opening_advance: row.opening.advance,
                opening_advance_tax: row.opening.advance_tax,
                opening_deposit: row.opening.deposit,
            })
            .collect(),
    })
}

/// Inputs for one simulation run. `cutover_date` is the definition's
/// cutover (opening rules; `import.ts:204-211,236`); `business_date` is
/// the snapshot property's business date the engine reads (group
/// release checks in `reconcileCapacity`); `user_id`/`source` are the
/// retained simulation actor and definition source the reservation rows
/// stamp (`import.ts:151,212,226`); `pricing` is the property tax config
/// nightly prices read. The retained flow requires cutover and business
/// date equal (`checkCutover`, `import.ts:247-254`) before simulating;
/// enforcing that stays with the preview/approve wiring point.
#[derive(Clone, Copy)]
pub struct SimulateInput<'a> {
    pub batch_id: &'a str,
    pub cutover_date: &'a str,
    pub business_date: &'a str,
    pub now: i64,
    pub user_id: &'a str,
    pub source: &'a str,
    pub pricing: PricingConfig,
    /// The property booking-policy facts the reservation rows price
    /// their policies from; `None` is the retained no-policy path.
    pub booking_policy: Option<BookingPolicyFacts<'a>>,
    pub deadline_port: &'a dyn LocalDeadlinePort,
    pub definition: ImportDefinition<'a>,
}

impl fmt::Debug for SimulateInput<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SimulateInput")
            .field("batch_id", &self.batch_id)
            .field("cutover_date", &self.cutover_date)
            .field("business_date", &self.business_date)
            .field("now", &self.now)
            .field("user_id", &self.user_id)
            .field("source", &self.source)
            .field("pricing", &self.pricing)
            .field("booking_policy", &self.booking_policy)
            .field("deadline_port", &"<deadline port>")
            .field("definition", &self.definition)
            .finish()
    }
}

/// One simulation result: the mutated snapshot records, the retained
/// preview report, and the reservation links in successful-row order.
#[derive(Clone, Debug)]
pub struct SimulateOutput {
    pub records: Vec<PmsRecord>,
    pub report: super::pms_import::PreviewReport,
    pub links: Vec<ImportLink>,
}

fn checked_total(total: &mut i64, amount: i64) -> Result<(), SimulateError> {
    *total = total
        .checked_add(amount)
        .ok_or_else(|| invalid("Opening totals overflow"))?;
    Ok(())
}

/// Run one row through [`simulate_row`] under orchestration semantics:
/// abort-class errors propagate (whole simulation fails, no report);
/// collect-class errors roll back (inside `simulate_row`) and are
/// recorded under the retained `"<category>.<key>"` row label.
fn collect_row(
    records: &mut Vec<PmsRecord>,
    category: &'static str,
    key: &str,
    map: &mut HashMap<String, String>,
    errors: &mut Vec<PreviewReportError>,
    run: impl FnOnce(&mut Vec<PmsRecord>) -> Result<String, SimulateError>,
) -> Result<(), SimulateError> {
    match simulate_row(records, category, key, map, run) {
        Ok(_) => Ok(()),
        Err(error) if error.abort => Err(error),
        Err(error) => {
            errors.push(error.to_report_error(category, key));
            Ok(())
        }
    }
}

/// The retained `simulate` (`import.ts:151-246`) over an in-memory
/// snapshot: every category runs its engine commands row by row with
/// duplicate rejection and per-row rollback; reservation rows run the
/// full S3c sequence (see [`plan_import_reservation_row`]) and collect
/// their links. Counts and opening totals are derived over every
/// reservation row before any row runs, as in TS. Abort-class failures
/// (Zod-shaped, missing `existingId`, over-long date ranges) return
/// `Err` with no report, exactly as the TS simulation throws; semantic
/// failures collect into `report.errors` in row order and `canApprove`
/// is `errors.is_empty()`.
pub fn simulate_import(
    initial_records: Vec<PmsRecord>,
    input: &SimulateInput<'_>,
) -> Result<SimulateOutput, SimulateError> {
    use super::pms_import::{PreviewCounts, PreviewReport, PreviewTotals};
    let definition = &input.definition;
    let mut totals = PreviewTotals {
        due: 0,
        advance: 0,
        advance_tax: 0,
        deposit: 0,
    };
    for row in definition.reservations {
        checked_total(&mut totals.due, row.opening_due)?;
        checked_total(&mut totals.advance, row.opening_advance)?;
        checked_total(&mut totals.advance_tax, row.opening_advance_tax)?;
        checked_total(&mut totals.deposit, row.opening_deposit)?;
    }
    let counts = PreviewCounts {
        room_types: definition.room_types.len() as i64,
        rooms: definition.rooms.len() as i64,
        rates: definition.rates.len() as i64,
        guests: definition.guests.len() as i64,
        reservations: definition.reservations.len() as i64,
    };
    let mut records = initial_records;
    let mut errors: Vec<PreviewReportError> = Vec::new();
    let mut room_types: HashMap<String, String> = HashMap::new();
    let mut rooms: HashMap<String, String> = HashMap::new();
    let mut rates: HashMap<String, String> = HashMap::new();
    let mut guests: HashMap<String, String> = HashMap::new();
    let mut reservations: HashMap<String, String> = HashMap::new();
    for row in definition.room_types {
        let key = ecma_trim(row.key).to_owned();
        collect_row(
            &mut records,
            "roomTypes",
            &key,
            &mut room_types,
            &mut errors,
            |records| plan_import_room_type_row(records, input.batch_id, row, input.now),
        )?;
    }
    for row in definition.rooms {
        let key = ecma_trim(row.key).to_owned();
        let now = input.now;
        let business_date = input.business_date;
        collect_row(
            &mut records,
            "rooms",
            &key,
            &mut rooms,
            &mut errors,
            |records| {
                plan_import_room_row(
                    records,
                    input.batch_id,
                    row,
                    &room_types,
                    now,
                    business_date,
                )
            },
        )?;
    }
    for row in definition.rates {
        let key = ecma_trim(row.key).to_owned();
        collect_row(
            &mut records,
            "rates",
            &key,
            &mut rates,
            &mut errors,
            |records| plan_import_rate_row(records, input.batch_id, row, &room_types, input.now),
        )?;
    }
    for row in definition.guests {
        let key = ecma_trim(row.key).to_owned();
        collect_row(
            &mut records,
            "guests",
            &key,
            &mut guests,
            &mut errors,
            |records| plan_import_guest_row(records, input.batch_id, row, input.now),
        )?;
    }
    let mut links: Vec<ImportLink> = Vec::new();
    for row in definition.reservations {
        let key = ecma_trim(row.key).to_owned();
        let mut pending_link: Option<ImportLink> = None;
        let link_slot = &mut pending_link;
        let ctx = ImportReservationContext {
            batch_id: input.batch_id,
            cutover_date: input.cutover_date,
            business_date: input.business_date,
            user_id: input.user_id,
            source: input.source,
            pricing: input.pricing,
            now: input.now,
            booking_policy: input.booking_policy,
            deadline_port: input.deadline_port,
        };
        let result = simulate_row(
            &mut records,
            "reservations",
            &key,
            &mut reservations,
            |records| {
                let link = plan_import_reservation_row(
                    records,
                    row,
                    definition.guests,
                    &guests,
                    &room_types,
                    &rates,
                    &rooms,
                    &ctx,
                )?;
                *link_slot = Some(link.clone());
                Ok(link.reservation_id)
            },
        );
        match result {
            Ok(_) => {
                if let Some(link) = pending_link {
                    links.push(link);
                }
            }
            Err(error) if error.abort => return Err(error),
            Err(error) => errors.push(error.to_report_error("reservations", &key)),
        }
    }
    let can_approve = errors.is_empty();
    Ok(SimulateOutput {
        records,
        report: PreviewReport {
            errors,
            counts,
            totals,
            can_approve,
        },
        links,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Golden-vector provenance (2026-12-10):
    // - RATE_NEW, RATE_UPD, GUEST_NEW, GUEST_UPD and the flagged error
    //   cases below were obtained by executing the retained TS engine
    //   (`executePms` from modules/pms/ui/src/lib/pms-engine.ts) under bun
    //   with `uuid` set to the simulate derivation
    //   `id(batchId, category, key, String(ordinal++))` from
    //   application/import.ts:149,169, on a snapshot holding one
    //   `room_type` record `type-1`. Inputs are the assertions' inputs;
    //   outputs are quoted verbatim.
    // - ID vectors were cross-checked as
    //   sha256(JSON.stringify(parts)).hex[:40] with the `pms-import-`
    //   prefix (import.ts:149).
    // - Reservation-opening errors are quoted from import.ts:204-211
    //   (the TS `simulate` is not exported, so no engine run exists);
    //   the opening entry data is quoted from import.ts:236-238.

    fn record(id: &str, kind: &str, version: i64, updated_at: i64, data: Value) -> PmsRecord {
        PmsRecord {
            id: id.into(),
            kind: kind.into(),
            version,
            updated_at,
            data,
        }
    }

    fn room_type() -> PmsRecord {
        record(
            "type-1",
            "room_type",
            1,
            1,
            json!({"name": "Std", "capacity": 2, "amenities": ""}),
        )
    }

    fn base_records() -> Vec<PmsRecord> {
        vec![room_type()]
    }

    fn type_map() -> HashMap<String, String> {
        HashMap::from([("std".to_owned(), "type-1".to_owned())])
    }

    #[test]
    fn import_ids_match_the_ts_derivation_golden_vectors() {
        assert_eq!(
            import_command_id("batch-1", "rates", "base", 0),
            "pms-import-a1084991e55a34a0a74f390902f257c5a2b6e44c"
        );
        assert_eq!(
            import_command_id("batch-1", "guests", "g1", 0),
            "pms-import-d43d70af463b00d84eb03cee8d6af274c6dfeebd"
        );
        assert_eq!(
            opening_entry_id("batch-1", "res1", "due"),
            "pms-import-d6d94317b04e3de761ed86b2b7a5971a5b51c3f2"
        );
        assert_eq!(
            opening_entry_id("batch-1", "res1", "advance"),
            "pms-import-66a3661d49d2a45fd767082908da9a97bfe59829"
        );
        assert_eq!(
            opening_entry_id("batch-1", "res1", "deposit"),
            "pms-import-bbe80db898fa4bcefc6ea76e9b6f4406233abff8"
        );
        assert_eq!(
            opening_payment_id("batch-1", "res1", "advance"),
            "pms-import-6d9cc5411223c38cf63a119e9cd3c364b9105115"
        );
        // Batch, category, key and ordinal all bind the digest.
        assert_ne!(
            import_command_id("batch-1", "rates", "base", 0),
            import_command_id("batch-2", "rates", "base", 0)
        );
        assert_ne!(
            import_command_id("batch-1", "rates", "base", 0),
            import_command_id("batch-1", "guests", "base", 0)
        );
        assert_ne!(
            import_command_id("batch-1", "rates", "base", 0),
            import_command_id("batch-1", "rates", "base", 1)
        );
        assert_ne!(
            opening_payment_id("batch-1", "res1", "advance"),
            opening_entry_id("batch-1", "res1", "advance")
        );
        assert_eq!(
            opening_document_id("entry-1").len(),
            "pms-import-".len() + 40
        );
    }

    #[test]
    fn rate_insert_matches_the_ts_golden_record() {
        let mut records = base_records();
        let row = ImportRateRow {
            key: "base",
            existing_id: None,
            name: " Base ",
            type_key: "std",
            from: "2026-01-01",
            to: "2026-12-31",
            price_minor: 100_000,
        };
        let id = plan_import_rate_row(&mut records, "batch-1", &row, &type_map(), 42).unwrap();
        assert_eq!(id, "pms-import-a1084991e55a34a0a74f390902f257c5a2b6e44c");
        // RATE_NEW from the TS engine run: Zod defaults materialize and
        // no id/childBands/collection/calendar keys are stored.
        assert_eq!(
            records.last().unwrap(),
            &record(
                "pms-import-a1084991e55a34a0a74f390902f257c5a2b6e44c",
                "rate",
                1,
                42,
                json!({
                    "name": "Base", "typeId": "type-1",
                    "from": "2026-01-01", "to": "2026-12-31", "price": 100000,
                    "extraAdult": 0, "includedGuests": 2, "minNights": 1,
                    "maxNights": 365, "stopSell": false, "closedArrival": false,
                    "closedDeparture": false, "market": "public", "partyId": "",
                    "package": "", "active": true
                })
            )
        );
    }

    #[test]
    fn rate_update_matches_the_ts_golden_record() {
        let mut records = vec![
            room_type(),
            record(
                "rate-9",
                "rate",
                3,
                7,
                json!({
                    "name": "Old", "typeId": "type-1", "from": "2026-01-01",
                    "to": "2026-06-30", "price": 5000, "extraAdult": 100,
                    "includedGuests": 2, "minNights": 1, "maxNights": 30,
                    "stopSell": false, "closedArrival": false,
                    "closedDeparture": false, "market": "public", "partyId": "",
                    "package": "", "active": true,
                    "childBands": [{"minAge": 0, "maxAge": 5, "price": 0}],
                    "calendar": [{"date": "2026-01-02", "price": 777,
                                  "stopSell": true, "closedArrival": false,
                                  "closedDeparture": false}],
                    "collection": {"method": "pay_at_hotel", "depositPercent": 30,
                                   "changesAllowed": true}
                }),
            ),
        ];
        let mut input =
            RateSaveInput::import_defaults("New", "type-1", "2026-02-01", "2026-11-30", 9_000);
        input.id = Some("rate-9".into());
        let id = plan_rate_save(&mut records, &input, "unused", 42).unwrap();
        assert_eq!(id, "rate-9");
        // RATE_UPD from the TS engine run: full replace (defaults reset
        // extraAdult/maxNights), calendar preserved, omitted
        // childBands/collection kept, data carries its own id, touched.
        assert_eq!(
            records.last().unwrap(),
            &record(
                "rate-9",
                "rate",
                4,
                42,
                json!({
                    "id": "rate-9", "name": "New", "typeId": "type-1",
                    "from": "2026-02-01", "to": "2026-11-30", "price": 9000,
                    "extraAdult": 0, "includedGuests": 2, "minNights": 1,
                    "maxNights": 365, "stopSell": false, "closedArrival": false,
                    "closedDeparture": false, "market": "public", "partyId": "",
                    "package": "", "active": true,
                    "childBands": [{"minAge": 0, "maxAge": 5, "price": 0}],
                    "calendar": [{"date": "2026-01-02", "price": 777,
                                  "stopSell": true, "closedArrival": false,
                                  "closedDeparture": false}],
                    "collection": {"method": "pay_at_hotel", "depositPercent": 30,
                                   "changesAllowed": true}
                })
            )
        );
    }

    #[test]
    fn guest_insert_matches_the_ts_golden_record_and_drops_party_id() {
        let mut records = base_records();
        let row = ImportGuestRow {
            key: "g1",
            existing_id: None,
            party_id: Some("party-9"),
            name: " Guest One ",
            email: "",
            phone: "081",
        };
        let id = plan_import_guest_row(&mut records, "batch-1", &row, 43).unwrap();
        assert_eq!(id, "pms-import-d43d70af463b00d84eb03cee8d6af274c6dfeebd");
        // GUEST_NEW from the TS engine run; the definition partyId is
        // stripped by the engine schema and never stored on the guest.
        assert_eq!(
            records.last().unwrap(),
            &record(
                "pms-import-d43d70af463b00d84eb03cee8d6af274c6dfeebd",
                "guest",
                1,
                43,
                json!({
                    "name": "Guest One", "email": "", "phone": "081",
                    "nationality": "", "documentRef": "", "notes": ""
                })
            )
        );
    }

    #[test]
    fn guest_update_matches_the_ts_merge_semantics() {
        let mut records = vec![record(
            "guest-9",
            "guest",
            2,
            7,
            json!({
                "name": "Old", "email": "old@x.co", "phone": "1",
                "nationality": "TH", "documentRef": "D1", "notes": "keep?",
                "preferredLanguage": "th",
                "serviceRequests": [{"id": "sr1", "text": "towel",
                                     "state": "open", "createdAt": 1,
                                     "createdBy": "u", "updatedAt": 1,
                                     "updatedBy": "u"}]
            }),
        )];
        let mut input = GuestSaveInput::import_defaults("New Name", "", "2");
        input.id = Some("guest-9".into());
        plan_guest_save(&mut records, &input, "unused", 42).unwrap();
        // GUEST_UPD from the TS engine run, plus the absent-optional
        // spread dropping preferredLanguage: defaulted fields reset,
        // serviceRequests survive, data carries its own id.
        assert_eq!(
            records.last().unwrap(),
            &record(
                "guest-9",
                "guest",
                3,
                42,
                json!({
                    "name": "New Name", "email": "", "phone": "2",
                    "nationality": "", "documentRef": "", "notes": "",
                    "serviceRequests": [{"id": "sr1", "text": "towel",
                                         "state": "open", "createdAt": 1,
                                         "createdBy": "u", "updatedAt": 1,
                                         "updatedBy": "u"}],
                    "id": "guest-9"
                })
            )
        );
    }

    #[test]
    fn rate_semantic_failures_keep_the_ts_codes_and_messages() {
        // RATE_BAD_DATES / RATE_UNKNOWN_TYPE from the TS engine run.
        let mut records = base_records();
        let row = ImportRateRow {
            key: "bad-dates",
            existing_id: None,
            name: "Bad",
            type_key: "std",
            from: "2026-12-31",
            to: "2026-01-01",
            price_minor: 1_000,
        };
        let error =
            plan_import_rate_row(&mut records, "batch-1", &row, &type_map(), 42).unwrap_err();
        assert_eq!(error.code, "PMS_INVALID_DATES");
        assert_eq!(error.message, "Invalid rate period or number of nights");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(records.len(), 1, "a failed planner inserts nothing");

        let mut input =
            RateSaveInput::import_defaults("X", "type-1", "2026-01-01", "2026-01-02", 5);
        input.min_nights = 10;
        input.max_nights = 2;
        let error = plan_rate_save(&mut records, &input, "new-1", 42).unwrap_err();
        assert_eq!(error.code, "PMS_INVALID_DATES");

        let input =
            RateSaveInput::import_defaults("X", "missing-type", "2026-01-01", "2026-01-02", 5);
        let error = plan_rate_save(&mut records, &input, "new-1", 42).unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(error.message, "Record not found in this hotel");
        assert_eq!(error.kind, FailureKind::NotFound);

        // Unknown in-batch typeKey fails at resolve, before the engine.
        let row = ImportRateRow {
            key: "base",
            existing_id: None,
            name: "Base",
            type_key: "missing",
            from: "2026-01-01",
            to: "2026-12-31",
            price_minor: 1_000,
        };
        let error =
            plan_import_rate_row(&mut records, "batch-1", &row, &type_map(), 42).unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_REFERENCE");
        assert_eq!(error.message, "Unknown roomTypes key: missing");
        assert_eq!(
            error.to_report_error("rates", "base"),
            PreviewReportError {
                row: "rates.base".into(),
                code: "PMS_IMPORT_REFERENCE".into(),
                message: "Unknown roomTypes key: missing".into(),
            }
        );
    }

    #[test]
    fn rate_and_guest_shape_failures_are_structural() {
        // TS engine outcomes for these inputs (same bun run): ZodError
        // (price refine, market enum, child-band superRefine, guest name
        // min, guest email format) — aborting TS simulate. The Rust
        // planner reports the documented structural code instead.
        let mut records = base_records();
        for mutate in [
            |i: &mut RateSaveInput| i.price = 0,
            |i: &mut RateSaveInput| i.market = "vip".to_owned(),
            |i: &mut RateSaveInput| i.name = "  ".to_owned(),
            |i: &mut RateSaveInput| i.included_guests = 0,
            |i: &mut RateSaveInput| {
                i.child_bands = Some(vec![
                    ChildBandInput {
                        min_age: 0,
                        max_age: 5,
                        price: 0,
                    },
                    ChildBandInput {
                        min_age: 5,
                        max_age: 9,
                        price: 0,
                    },
                ]);
            },
            |i: &mut RateSaveInput| {
                i.child_bands = Some(vec![ChildBandInput {
                    min_age: 9,
                    max_age: 5,
                    price: 0,
                }]);
            },
            |i: &mut RateSaveInput| i.from = "2026-02-30".to_owned(),
        ] {
            let mut input =
                RateSaveInput::import_defaults("X", "type-1", "2026-01-01", "2026-01-02", 5);
            mutate(&mut input);
            let error = plan_rate_save(&mut records, &input, "new-1", 42).unwrap_err();
            assert_eq!(error.code, "PMS_IMPORT_SIMULATE_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        // Child-band messages keep the retained Zod superRefine texts.
        let mut input =
            RateSaveInput::import_defaults("X", "type-1", "2026-01-01", "2026-01-02", 5);
        input.child_bands = Some(vec![ChildBandInput {
            min_age: 9,
            max_age: 5,
            price: 0,
        }]);
        assert_eq!(
            plan_rate_save(&mut records, &input, "new-1", 42)
                .unwrap_err()
                .message,
            "Child age range is reversed"
        );
        assert_eq!(records.len(), 1);

        for input in [
            GuestSaveInput::import_defaults("  ", "", ""),
            GuestSaveInput::import_defaults("Ok", "not-an-email", ""),
        ] {
            let error = plan_guest_save(&mut records, &input, "new-1", 42).unwrap_err();
            assert_eq!(error.code, "PMS_IMPORT_SIMULATE_INVALID");
        }
        // Updating a missing guest is the engine not-found, not shape.
        let mut input = GuestSaveInput::import_defaults("Ok", "", "");
        input.id = Some("missing".into());
        let error = plan_guest_save(&mut records, &input, "new-1", 42).unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
    }

    #[test]
    fn simulate_row_duplicate_rollback_and_retry_parity() {
        let mut records = base_records();
        let mut map: HashMap<String, String> = HashMap::new();
        let types = type_map();
        let row = ImportRateRow {
            key: "base",
            existing_id: None,
            name: "Base",
            type_key: "std",
            from: "2026-01-01",
            to: "2026-12-31",
            price_minor: 1_000,
        };
        let first = simulate_row(&mut records, "rates", "base", &mut map, |records| {
            plan_import_rate_row(records, "batch-1", &row, &types, 42)
        })
        .unwrap();
        assert_eq!(map.get("base"), Some(&first));
        assert_eq!(records.len(), 2);

        // Duplicate successful key: rejected before running, no mutation.
        let error = simulate_row(&mut records, "rates", "base", &mut map, |records| {
            plan_import_rate_row(records, "batch-1", &row, &types, 43)
        })
        .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_DUPLICATE");
        assert_eq!(error.message, "Duplicate source key: base");
        assert_eq!(records.len(), 2);

        // A failing row rolls back its own partial writes and does not
        // claim the key, so the same key can succeed on a retry.
        let bad = ImportRateRow {
            key: "retry",
            from: "2026-12-31",
            to: "2026-01-01",
            ..row
        };
        let error = simulate_row(&mut records, "rates", "retry", &mut map, |records| {
            plan_import_rate_row(records, "batch-1", &bad, &types, 44)
        })
        .unwrap_err();
        assert_eq!(error.code, "PMS_INVALID_DATES");
        assert!(!map.contains_key("retry"));
        assert_eq!(records.len(), 2);
        let good = ImportRateRow {
            key: "retry",
            ..row
        };
        simulate_row(&mut records, "rates", "retry", &mut map, |records| {
            plan_import_rate_row(records, "batch-1", &good, &types, 45)
        })
        .unwrap();
        assert!(map.contains_key("retry"));
    }

    #[test]
    fn existing_id_rows_short_circuit_without_engine_or_resolve() {
        let mut records = vec![
            room_type(),
            record("rate-9", "rate", 3, 7, json!({"name": "Old"})),
            record("guest-9", "guest", 2, 7, json!({"name": "Old"})),
        ];
        // Unknown typeKey is never resolved for an existingId row.
        let row = ImportRateRow {
            key: "base",
            existing_id: Some("rate-9"),
            name: "Ignored",
            type_key: "missing",
            from: "2026-01-01",
            to: "2026-12-31",
            price_minor: 1_000,
        };
        assert_eq!(
            plan_import_rate_row(&mut records, "batch-1", &row, &HashMap::new(), 42).unwrap(),
            "rate-9"
        );
        let guest = ImportGuestRow {
            key: "g1",
            existing_id: Some("guest-9"),
            party_id: None,
            name: "Ignored",
            email: "",
            phone: "",
        };
        assert_eq!(
            plan_import_guest_row(&mut records, "batch-1", &guest, 42).unwrap(),
            "guest-9"
        );
        // Untouched: versions and timestamps are exactly as loaded.
        assert_eq!(find_record(&records, "rate", "rate-9").unwrap().version, 3);
        assert_eq!(
            find_record(&records, "guest", "guest-9").unwrap().version,
            2
        );

        let missing = ImportRateRow {
            existing_id: Some("missing"),
            ..row
        };
        let error = plan_import_rate_row(&mut records, "batch-1", &missing, &HashMap::new(), 42)
            .unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
    }

    #[test]
    fn planning_is_deterministic_across_replays() {
        let run = || {
            let mut records = base_records();
            let row = ImportRateRow {
                key: "base",
                existing_id: None,
                name: "Base",
                type_key: "std",
                from: "2026-01-01",
                to: "2026-12-31",
                price_minor: 100_000,
            };
            plan_import_rate_row(&mut records, "batch-1", &row, &type_map(), 42).unwrap();
            records
        };
        assert_eq!(run(), run());
    }

    fn opening_input() -> ReservationOpeningInput<'static> {
        ReservationOpeningInput {
            arrival: "2026-01-02",
            departure: "2026-01-05",
            state: "reserved",
            room_key: Some("r1"),
            cutover_date: "2026-01-01",
            opening_due: 0,
            opening_advance: 500,
            opening_advance_tax: 0,
            opening_invoice_id: None,
        }
    }

    #[test]
    fn reservation_opening_rules_follow_the_ts_order_and_codes() {
        assert!(validate_reservation_opening(&opening_input()).is_ok());

        let dates = [
            ReservationOpeningInput {
                departure: "2026-01-01",
                ..opening_input()
            },
            ReservationOpeningInput {
                departure: "2026-01-02",
                ..opening_input()
            },
        ];
        for input in dates {
            let error = validate_reservation_opening(&input).unwrap_err();
            assert_eq!(error.code, "PMS_IMPORT_DATES");
            assert_eq!(
                error.message,
                "Import only open stays departing after the cutover date."
            );
        }

        let room = [
            ReservationOpeningInput {
                state: "in_house",
                room_key: None,
                ..opening_input()
            },
            ReservationOpeningInput {
                state: "in_house",
                arrival: "2026-01-03",
                departure: "2026-01-05",
                ..opening_input()
            },
        ];
        for input in room {
            let error = validate_reservation_opening(&input).unwrap_err();
            assert_eq!(error.code, "PMS_IMPORT_ROOM");
            assert_eq!(
                error.message,
                "An in-house stay needs an assigned room and an arrival on or before cutover."
            );
        }
        // In-house on cutover with a room is fine.
        assert!(
            validate_reservation_opening(&ReservationOpeningInput {
                state: "in_house",
                arrival: "2026-01-01",
                ..opening_input()
            })
            .is_ok()
        );

        let error = validate_reservation_opening(&ReservationOpeningInput {
            opening_advance_tax: 501,
            ..opening_input()
        })
        .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_TAX");
        assert_eq!(
            error.message,
            "Prepaid tax cannot exceed the advance balance."
        );

        let error = validate_reservation_opening(&ReservationOpeningInput {
            opening_due: 100,
            ..opening_input()
        })
        .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_RECEIVABLE");
        assert_eq!(
            error.message,
            "Opening receivables need the original Finance opening invoice ID."
        );
        assert!(
            validate_reservation_opening(&ReservationOpeningInput {
                opening_due: 100,
                opening_invoice_id: Some("inv-1"),
                ..opening_input()
            })
            .is_ok()
        );

        // Precedence: dates > room > tax > receivable.
        let error = validate_reservation_opening(&ReservationOpeningInput {
            departure: "2026-01-01",
            opening_advance_tax: 999,
            opening_due: 100,
            ..opening_input()
        })
        .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_DATES");
        let error = validate_reservation_opening(&ReservationOpeningInput {
            state: "in_house",
            room_key: None,
            opening_advance_tax: 999,
            opening_due: 100,
            ..opening_input()
        })
        .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_ROOM");
        let error = validate_reservation_opening(&ReservationOpeningInput {
            opening_advance_tax: 999,
            opening_due: 100,
            ..opening_input()
        })
        .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_TAX");
    }

    #[test]
    fn opening_pockets_and_entry_record_match_the_ts_synthesis() {
        let facts = opening_pocket_facts("batch-1", "res1", 100, 0, 25);
        assert_eq!(facts.len(), 2, "zero advance is skipped");
        assert_eq!(facts[0].pocket, "due");
        assert_eq!(facts[0].kind, "charge");
        assert_eq!(facts[0].total, 100);
        assert_eq!(
            facts[0].entry_id,
            "pms-import-d6d94317b04e3de761ed86b2b7a5971a5b51c3f2"
        );
        assert_eq!(facts[0].source_key, "opening:batch-1:res1:due");
        assert_eq!(facts[1].pocket, "deposit");
        assert_eq!(facts[1].kind, "deposit");

        assert_eq!(
            opening_pocket_facts("batch-1", "res1", 0, 500, 0)[0].kind,
            "payment"
        );
        assert!(opening_pocket_facts("batch-1", "res1", 0, 0, 0).is_empty());

        // Entry data quoted from import.ts:236-238.
        let entry = opening_entry_record(&OpeningEntryInput {
            batch_id: "batch-1",
            reservation_key: "res1",
            pocket: "due",
            total: 100,
            guest_account_id: "ga-1",
            stay_id: "stay-1",
            cutover_date: "2026-01-01",
            source: "legacy",
            user_id: "u1",
            now: 42,
        });
        assert_eq!(
            entry,
            record(
                "pms-import-d6d94317b04e3de761ed86b2b7a5971a5b51c3f2",
                "entry",
                1,
                42,
                json!({
                    "guestAccountId": "ga-1", "stayId": "stay-1",
                    "date": "2026-01-01", "kind": "charge",
                    "description": "Opening due · legacy res1",
                    "total": 100, "net": 0, "service": 0, "tax": 0,
                    "method": "opening", "reference": "batch-1",
                    "sourceKey": "opening:batch-1:res1:due",
                    "originalId": "", "shiftId": "", "actorId": "u1",
                    "at": 42
                })
            )
        );
    }

    // S3b golden provenance (2026-12-10, bun run against the retained TS
    // engine with the simulate uuid derivation):
    // - RT_NEW / RT_UPD / ROOM_NEW / ROOM_UPD records and the
    //   PMS_CAPACITY_IN_USE, PMS_ROOM_NUMBER_EXISTS, PMS_ROOM_IN_USE,
    //   PMS_SOLD_OUT ("Not enough rooms on 2026-01-02") and
    //   PMS_RECORD_NOT_FOUND cases are verbatim engine outputs.
    // - Orchestrator vectors (A/B/C/D/E) come from a harness transcribing
    //   the import.ts:151-211 glue (maps/resolve/row/existing/totals and
    //   the reservation opening rules + resolves) around the real engine;
    //   reservation.create/stay.assign were not executed (S3c gap), so
    //   reservation rows contribute report facts only, as in simulate_import.

    fn stay_record(
        id: &str,
        type_id: &str,
        state: &str,
        arrival: &str,
        departure: &str,
        adults: i64,
        child_ages: Value,
        segments: Value,
    ) -> PmsRecord {
        record(
            id,
            "stay",
            1,
            1,
            json!({
                "reservationId": "res", "guestId": "g", "typeId": type_id,
                "rateId": "rate", "roomId": "", "arrival": arrival,
                "departure": departure, "adults": adults,
                "childAges": child_ages, "state": state,
                "guestAccountId": "ga", "prices": [], "segments": segments
            }),
        )
    }

    #[test]
    fn room_type_insert_and_update_match_the_ts_goldens() {
        let mut records = base_records();
        let row = ImportRoomTypeRow {
            key: "dlx",
            existing_id: None,
            name: " Deluxe ",
            capacity: 3,
            amenities: " tv ",
        };
        let id = plan_import_room_type_row(&mut records, "batch-1", &row, 42).unwrap();
        assert_eq!(id, "pms-import-9005e1241c2c7c64893c8e0ea4a1641bae9b53f9");
        assert_eq!(
            records.last().unwrap(),
            &record(
                "pms-import-9005e1241c2c7c64893c8e0ea4a1641bae9b53f9",
                "room_type",
                1,
                42,
                json!({"name": "Deluxe", "capacity": 3, "amenities": "tv"})
            )
        );

        let mut records = vec![record(
            "type-1",
            "room_type",
            2,
            1,
            json!({"name": "Std", "capacity": 2, "amenities": "old"}),
        )];
        let mut input = RoomTypeSaveInput::import_defaults("Standard", 4, "");
        input.id = Some("type-1".into());
        plan_room_type_save(&mut records, &input, "unused", 42).unwrap();
        assert_eq!(
            records.last().unwrap(),
            &record(
                "type-1",
                "room_type",
                3,
                42,
                json!({"id": "type-1", "name": "Standard", "capacity": 4, "amenities": ""})
            )
        );
    }

    #[test]
    fn room_type_capacity_in_use_matches_the_ts_guard() {
        let mut records = vec![
            room_type(),
            stay_record(
                "stay-1",
                "type-1",
                "reserved",
                "2026-01-02",
                "2026-01-04",
                2,
                json!([5]),
                json!([]),
            ),
        ];
        let mut input = RoomTypeSaveInput::import_defaults("Std", 2, "");
        input.id = Some("type-1".into());
        let error = plan_room_type_save(&mut records, &input, "unused", 42).unwrap_err();
        assert_eq!(error.code, "PMS_CAPACITY_IN_USE");
        assert_eq!(
            error.message,
            "Capacity is lower than the number of booked guests"
        );
        assert!(!error.abort);
        input.capacity = 3;
        plan_room_type_save(&mut records, &input, "unused", 42).unwrap();
        assert_eq!(records[0].data["capacity"], json!(3));
    }

    #[test]
    fn room_insert_and_update_match_the_ts_goldens() {
        let mut records = base_records();
        let row = ImportRoomRow {
            key: "r1",
            existing_id: None,
            number: " 101 ",
            type_key: "std",
            building: "Main",
            floor: "",
        };
        let id = plan_import_room_row(&mut records, "batch-1", &row, &type_map(), 42, "2026-01-01")
            .unwrap();
        assert_eq!(id, "pms-import-02144a157c2ab9bfd80e76c49fd107c04328ede5");
        assert_eq!(
            records.last().unwrap(),
            &record(
                "pms-import-02144a157c2ab9bfd80e76c49fd107c04328ede5",
                "room",
                1,
                42,
                json!({
                    "number": "101", "typeId": "type-1", "building": "Main",
                    "floor": "", "active": true, "cleanliness": "dirty",
                    "dnd": false, "observedOccupied": null
                })
            )
        );

        let mut records = vec![
            room_type(),
            record(
                "room-9",
                "room",
                3,
                7,
                json!({
                    "number": "101", "typeId": "type-1", "building": "Old",
                    "floor": "1", "active": true, "cleanliness": "clean",
                    "cleaningCycle": 5, "dnd": true, "observedOccupied": true
                }),
            ),
        ];
        let mut input = RoomSaveInput::import_defaults("102", "type-1", "New", "");
        input.id = Some("room-9".into());
        plan_room_save(&mut records, &input, "unused", 42, "2026-01-01").unwrap();
        assert_eq!(
            find_record(&records, "room", "room-9").unwrap(),
            &record(
                "room-9",
                "room",
                4,
                42,
                json!({
                    "number": "102", "typeId": "type-1", "building": "New",
                    "floor": "", "active": true, "cleanliness": "clean",
                    "cleaningCycle": 5, "dnd": true, "observedOccupied": true,
                    "id": "room-9"
                })
            )
        );
    }

    #[test]
    fn room_guards_match_the_ts_engine() {
        let room1 = || {
            record(
                "room-1",
                "room",
                1,
                1,
                json!({
                    "number": "101", "typeId": "type-1", "building": "",
                    "floor": "", "active": true, "cleanliness": "dirty",
                    "dnd": false, "observedOccupied": null
                }),
            )
        };
        // Duplicate number against another room; unknown type.
        let mut records = vec![room_type(), room1()];
        let input = RoomSaveInput::import_defaults("101", "type-1", "", "");
        let error = plan_room_save(&mut records, &input, "new-1", 42, "2026-01-01").unwrap_err();
        assert_eq!(error.code, "PMS_ROOM_NUMBER_EXISTS");
        assert_eq!(error.message, "Duplicate room number");
        assert!(!error.abort);
        let input = RoomSaveInput::import_defaults("201", "missing", "", "");
        let error = plan_room_save(&mut records, &input, "new-1", 42, "2026-01-01").unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(error.message, "Record not found in this hotel");
        // Keeping its own number is allowed (self excluded).
        let mut input = RoomSaveInput::import_defaults("101", "type-1", "B", "");
        input.id = Some("room-1".into());
        plan_room_save(&mut records, &input, "unused", 42, "2026-01-01").unwrap();

        // Assigned room: type change and deactivation are in use.
        let mut records = vec![
            room_type(),
            record(
                "type-2",
                "room_type",
                1,
                1,
                json!({"name": "Dlx", "capacity": 3, "amenities": ""}),
            ),
            room1(),
            stay_record(
                "stay-1",
                "type-1",
                "in_house",
                "2025-12-30",
                "2026-01-03",
                1,
                json!([]),
                json!([{"roomId": "room-1", "from": "2025-12-30", "to": "2026-01-03"}]),
            ),
        ];
        let mut input = RoomSaveInput::import_defaults("101", "type-2", "", "");
        input.active = true;
        input.id = Some("room-1".into());
        let error = plan_room_save(&mut records, &input, "unused", 42, "2026-01-01").unwrap_err();
        assert_eq!(error.code, "PMS_ROOM_IN_USE");
        assert_eq!(error.message, "Room is assigned to a stay");
        let mut input = RoomSaveInput::import_defaults("101", "type-1", "B", "");
        input.active = false;
        input.id = Some("room-1".into());
        let error = plan_room_save(&mut records, &input, "unused", 42, "2026-01-01").unwrap_err();
        assert_eq!(error.code, "PMS_ROOM_IN_USE");
    }

    #[test]
    fn room_update_reconciles_capacity_against_the_mutated_snapshot() {
        // Golden ROOM_RECONCILE: deactivating the only active room of a
        // type with a reserved stay sold-outs the first covered night.
        let mut records = vec![
            room_type(),
            record(
                "room-1",
                "room",
                1,
                1,
                json!({
                    "number": "101", "typeId": "type-1", "building": "",
                    "floor": "", "active": true, "cleanliness": "dirty",
                    "dnd": false, "observedOccupied": null
                }),
            ),
            stay_record(
                "stay-1",
                "type-1",
                "reserved",
                "2026-01-02",
                "2026-01-04",
                1,
                json!([]),
                json!([]),
            ),
        ];
        let mut input = RoomSaveInput::import_defaults("101", "type-1", "", "");
        input.active = false;
        input.id = Some("room-1".into());
        let error = plan_room_save(&mut records, &input, "unused", 42, "2026-01-01").unwrap_err();
        assert_eq!(error.code, "PMS_SOLD_OUT");
        assert_eq!(error.message, "Not enough rooms on 2026-01-02");
        assert!(!error.abort);
        // The mutation stands at planner level; simulate_row rollback
        // (orchestrator) is what undoes it in a simulation.
        assert_eq!(
            find_record(&records, "room", "room-1").unwrap().data["active"],
            json!(false)
        );
    }

    fn mixed_definition() -> (
        Vec<ImportRoomTypeRow<'static>>,
        Vec<ImportRoomRow<'static>>,
        Vec<ImportRateRow<'static>>,
        Vec<ImportGuestRow<'static>>,
        Vec<ImportReservationRow<'static>>,
    ) {
        (
            vec![
                ImportRoomTypeRow {
                    key: "std",
                    existing_id: None,
                    name: "Standard",
                    capacity: 2,
                    amenities: "",
                },
                ImportRoomTypeRow {
                    key: "dlx",
                    existing_id: None,
                    name: "Deluxe",
                    capacity: 3,
                    amenities: "tv",
                },
            ],
            vec![
                ImportRoomRow {
                    key: "r1",
                    existing_id: None,
                    number: "101",
                    type_key: "std",
                    building: "",
                    floor: "",
                },
                ImportRoomRow {
                    key: "r2",
                    existing_id: None,
                    number: "101",
                    type_key: "std",
                    building: "",
                    floor: "",
                },
            ],
            vec![
                ImportRateRow {
                    key: "base",
                    existing_id: None,
                    name: "Base",
                    type_key: "std",
                    from: "2026-01-01",
                    to: "2026-12-31",
                    price_minor: 100_000,
                },
                ImportRateRow {
                    key: "bad",
                    existing_id: None,
                    name: "Bad",
                    type_key: "std",
                    from: "2026-12-31",
                    to: "2026-01-01",
                    price_minor: 1_000,
                },
            ],
            vec![ImportGuestRow {
                key: "g1",
                existing_id: None,
                party_id: None,
                name: "Guest One",
                email: "",
                phone: "",
            }],
            vec![
                ImportReservationRow {
                    key: "res1",
                    guest_key: "g1",
                    type_key: "std",
                    rate_key: "base",
                    room_key: Some("r1"),
                    arrival: "2026-01-02",
                    departure: "2026-01-05",
                    adults: 1,
                    state: "reserved",
                    opening_invoice_id: None,
                    opening_due: 0,
                    opening_advance: 500,
                    opening_advance_tax: 0,
                    opening_deposit: 100,
                },
                ImportReservationRow {
                    key: "res2",
                    guest_key: "g1",
                    type_key: "std",
                    rate_key: "base",
                    room_key: None,
                    arrival: "2026-01-02",
                    departure: "2026-01-05",
                    adults: 1,
                    state: "reserved",
                    opening_invoice_id: None,
                    opening_due: 0,
                    opening_advance: 100,
                    opening_advance_tax: 200,
                    opening_deposit: 0,
                },
            ],
        )
    }

    fn simulate_mixed(definition: ImportDefinition<'_>) -> Result<SimulateOutput, SimulateError> {
        simulate_import(
            Vec::new(),
            &SimulateInput {
                batch_id: "batch-1",
                cutover_date: "2026-01-01",
                business_date: "2026-01-01",
                now: 42,
                user_id: "user-1",
                source: "legacy",
                pricing: PricingConfig::default(),
                booking_policy: None,
                deadline_port: &JiffLocalDeadline,
                definition,
            },
        )
    }

    #[test]
    fn simulate_mixed_definition_matches_the_harness_golden_report() {
        let (room_types, rooms, rates, guests, reservations) = mixed_definition();
        let output = simulate_mixed(ImportDefinition {
            room_types: &room_types,
            rooms: &rooms,
            rates: &rates,
            guests: &guests,
            reservations: &reservations,
        })
        .unwrap();
        // A_REPORT from the harness: collect-class errors in row order,
        // rolled-back rows leave no records, totals over all reservations.
        assert_eq!(
            output.report.errors,
            vec![
                PreviewReportError {
                    row: "rooms.r2".into(),
                    code: "PMS_ROOM_NUMBER_EXISTS".into(),
                    message: "Duplicate room number".into(),
                },
                PreviewReportError {
                    row: "rates.bad".into(),
                    code: "PMS_INVALID_DATES".into(),
                    message: "Invalid rate period or number of nights".into(),
                },
                PreviewReportError {
                    row: "reservations.res2".into(),
                    code: "PMS_IMPORT_TAX".into(),
                    message: "Prepaid tax cannot exceed the advance balance.".into(),
                },
            ]
        );
        assert_eq!(output.report.counts.room_types, 2);
        assert_eq!(output.report.counts.rooms, 2);
        assert_eq!(output.report.counts.rates, 2);
        assert_eq!(output.report.counts.guests, 1);
        assert_eq!(output.report.counts.reservations, 2);
        assert_eq!(output.report.totals.due, 0);
        assert_eq!(output.report.totals.advance, 600);
        assert_eq!(output.report.totals.advance_tax, 200);
        assert_eq!(output.report.totals.deposit, 100);
        assert!(!output.report.can_approve);
        // S3c: res1 links (guest account / reservation ids are the
        // ordinal-2 / ordinal-1 reservation.create uuids); res2 failed.
        assert_eq!(
            output.links,
            vec![ImportLink {
                source_key: "res1".into(),
                guest_account_id: "pms-import-fd1f553665e9e596f0def23c09f44ba3183ab71c".into(),
                reservation_id: "pms-import-5f752f89f0b3b43e8e0232ea0eef59add5690188".into(),
                opening_invoice_id: None,
            }]
        );
        // A_RECORDS plus res1's reservation/guest_account/stay and its
        // advance+deposit opening entries; res2 rolled back wholly.
        assert_eq!(output.records.len(), 10);
        assert_eq!(
            output.records[0].id,
            "pms-import-23b633aaea69b5cb071c0b5be493186ad3a0c072"
        );
        assert_eq!(
            output.records[1].id,
            "pms-import-9005e1241c2c7c64893c8e0ea4a1641bae9b53f9"
        );
        assert_eq!(
            output.records[2].id,
            "pms-import-02144a157c2ab9bfd80e76c49fd107c04328ede5"
        );
        assert_eq!(
            output.records[2].data["typeId"],
            json!("pms-import-23b633aaea69b5cb071c0b5be493186ad3a0c072")
        );
        assert_eq!(
            output.records[3].id,
            "pms-import-a1084991e55a34a0a74f390902f257c5a2b6e44c"
        );
        assert_eq!(
            output.records[4].id,
            "pms-import-d43d70af463b00d84eb03cee8d6af274c6dfeebd"
        );
    }

    #[test]
    fn simulate_valid_mixed_definition_can_approve_and_is_deterministic() {
        let (room_types, mut rooms, mut rates, guests, mut reservations) = mixed_definition();
        rooms[1].number = "102";
        rates[1].from = "2026-01-01";
        rates[1].to = "2026-06-30";
        reservations[1].opening_advance_tax = 50;
        let run = || {
            simulate_mixed(ImportDefinition {
                room_types: &room_types,
                rooms: &rooms,
                rates: &rates,
                guests: &guests,
                reservations: &reservations,
            })
            .unwrap()
        };
        let first = run();
        let second = run();
        assert_eq!(first.records, second.records);
        assert_eq!(first.report, second.report);
        // B_REPORT from the harness.
        assert!(first.report.errors.is_empty());
        assert!(first.report.can_approve);
        assert_eq!(first.report.totals.advance_tax, 50);
        assert_eq!(first.links.len(), 2);
        assert_eq!(first.links, second.links);
        // 7 definition records + res1 (reservation/account/stay/2 entries)
        // + res2 (reservation/account/stay/advance entry).
        assert_eq!(first.records.len(), 16);
        assert_eq!(
            first.records[3].id,
            "pms-import-8006edc729a9bcf062024cb7805114dd85a45dbf"
        );
        assert_eq!(
            first.records[5].id,
            "pms-import-91266e3139fb868bf520f48ba8792b83dd73f1e9"
        );
    }

    #[test]
    fn simulate_aborts_on_zod_and_existing_id_errors_but_collects_semantic_ones() {
        let (room_types, rooms, rates, guests, reservations) = mixed_definition();
        // C_ABORT: bad guest email is a ZodError in TS -> whole simulation aborts.
        let bad_guests = vec![ImportGuestRow {
            email: "not-an-email",
            ..guests[0]
        }];
        let error = simulate_mixed(ImportDefinition {
            room_types: &room_types,
            rooms: &rooms,
            rates: &rates,
            guests: &bad_guests,
            reservations: &reservations,
        })
        .unwrap_err();
        assert!(error.abort);
        assert_eq!(error.code, "PMS_IMPORT_SIMULATE_INVALID");

        // D_ABORT: missing existingId rate is the plain Error -> aborts.
        let existing_rates = vec![ImportRateRow {
            existing_id: Some("missing-rate"),
            ..rates[0]
        }];
        let error = simulate_mixed(ImportDefinition {
            room_types: &room_types,
            rooms: &rooms,
            rates: &existing_rates,
            guests: &guests,
            reservations: &reservations,
        })
        .unwrap_err();
        assert!(error.abort);
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(error.message, "PMS_RECORD_NOT_FOUND");

        // E_REPORT: duplicate guest key collects; simulation completes.
        let dup_guests = vec![
            ImportGuestRow {
                name: "One",
                ..guests[0]
            },
            ImportGuestRow {
                name: "Two",
                ..guests[0]
            },
        ];
        let output = simulate_mixed(ImportDefinition {
            room_types: &room_types,
            rooms: &rooms,
            rates: &rates,
            guests: &dup_guests,
            reservations: &reservations,
        })
        .unwrap();
        assert!(
            output
                .report
                .errors
                .iter()
                .any(|e| e.row == "guests.g1" && e.code == "PMS_IMPORT_DUPLICATE")
        );
        assert!(!output.report.can_approve);
    }

    // S3c golden provenance (2026-12-10, bun run against the retained TS
    // engine `executePms`/`bookingQuote` with the simulate uuid derivation
    // `id(batchId, category, key, String(ordinal++))`, harness transcribed
    // from import.ts:151-245 around the real engine):
    // - G1 reserved+room+openings, G2 in_house arrival rewrite, G3 tax
    //   pricing (taxBps 700/serviceBps 1000), F_DUP_EXTERNAL, F_SOLD_OUT,
    //   F_UNKNOWN_ROOM and F_RATE_UNAVAILABLE below are the harness
    //   simulate() outputs (records/report/links verbatim; standalone-row
    //   goldens adapt only the preloaded type/rate/guest/room ids).
    // - QUOTE_STRING is JSON.stringify(bookingQuote(...)) verbatim;
    //   QUOTE_OK/QUOTE_BAD, MISSING_RATE (plain Error abort), TOO_LONG
    //   (plain Error abort), ASSIGN_MOVE and ASSIGN_OVERLAP are direct
    //   executePms runs. Reservation ids confirm the engine consumption
    //   order: ordinal 0 = number suffix uuid ("pms-impo" slice), 1 =
    //   reservation, 2 = guest account, 3 = stay.

    fn ts_engine_records() -> Vec<PmsRecord> {
        vec![
            record(
                "type-1",
                "room_type",
                1,
                1,
                json!({"name": "Std", "capacity": 2, "amenities": ""}),
            ),
            record(
                "room-1",
                "room",
                1,
                1,
                json!({
                    "number": "101", "typeId": "type-1", "building": "", "floor": "",
                    "active": true, "cleanliness": "dirty", "dnd": false,
                    "observedOccupied": null
                }),
            ),
            record(
                "rate-1",
                "rate",
                1,
                1,
                json!({
                    "name": "Base", "typeId": "type-1", "from": "2026-01-01",
                    "to": "2026-12-31", "price": 100000, "extraAdult": 0,
                    "includedGuests": 2, "minNights": 1, "maxNights": 365,
                    "stopSell": false, "closedArrival": false,
                    "closedDeparture": false, "market": "public", "partyId": "",
                    "package": "", "active": true
                }),
            ),
            record(
                "guest-1",
                "guest",
                1,
                1,
                json!({
                    "name": "Guest One", "email": "", "phone": "",
                    "nationality": "", "documentRef": "", "notes": ""
                }),
            ),
        ]
    }

    fn reservation_maps() -> (
        HashMap<String, String>,
        HashMap<String, String>,
        HashMap<String, String>,
        HashMap<String, String>,
    ) {
        (
            HashMap::from([("g1".to_owned(), "guest-1".to_owned())]),
            HashMap::from([("std".to_owned(), "type-1".to_owned())]),
            HashMap::from([("base".to_owned(), "rate-1".to_owned())]),
            HashMap::from([("r1".to_owned(), "room-1".to_owned())]),
        )
    }

    fn ts_reservation_row() -> ImportReservationRow<'static> {
        ImportReservationRow {
            key: "res1",
            guest_key: "g1",
            type_key: "std",
            rate_key: "base",
            room_key: Some("r1"),
            arrival: "2026-01-02",
            departure: "2026-01-05",
            adults: 1,
            state: "reserved",
            opening_invoice_id: Some("inv-1"),
            opening_due: 700,
            opening_advance: 500,
            opening_advance_tax: 35,
            opening_deposit: 100,
        }
    }

    fn ts_guests_definition() -> Vec<ImportGuestRow<'static>> {
        vec![ImportGuestRow {
            key: "g1",
            existing_id: None,
            party_id: Some("party-9"),
            name: "Guest One",
            email: "",
            phone: "",
        }]
    }

    fn ts_row_ctx(pricing: PricingConfig) -> ImportReservationContext<'static> {
        ImportReservationContext {
            batch_id: "batch-1",
            cutover_date: "2026-01-01",
            business_date: "2026-01-01",
            user_id: "user-1",
            source: "legacy",
            pricing,
            now: 42,
            booking_policy: None,
            deadline_port: &JiffLocalDeadline,
        }
    }

    #[test]
    fn reservation_row_with_openings_matches_the_ts_g1_golden() {
        let mut records = ts_engine_records();
        let (guests, types, rates, rooms) = reservation_maps();
        let link = plan_import_reservation_row(
            &mut records,
            &ts_reservation_row(),
            &ts_guests_definition(),
            &guests,
            &types,
            &rates,
            &rooms,
            &ts_row_ctx(PricingConfig::default()),
        )
        .unwrap();
        assert_eq!(
            link,
            ImportLink {
                source_key: "res1".into(),
                guest_account_id: "pms-import-fd1f553665e9e596f0def23c09f44ba3183ab71c".into(),
                reservation_id: "pms-import-5f752f89f0b3b43e8e0232ea0eef59add5690188".into(),
                opening_invoice_id: Some("inv-1".into()),
            }
        );
        // G1: number suffix is ordinal 0 sliced to 8 ("pms-impo");
        // stay.assign touched stay+reservation (v2), then the manual
        // history overwrite replaced the appended assign entry.
        assert_eq!(
            records[4],
            record(
                "pms-import-5f752f89f0b3b43e8e0232ea0eef59add5690188",
                "reservation",
                2,
                42,
                json!({
                    "number": "PMS-20260101-pms-impo", "guestId": "guest-1",
                    "source": "legacy", "campaignCode": "", "externalRef": "res1",
                    "groupName": "", "notes": "", "state": "confirmed",
                    "createdBy": "user-1",
                    "history": [{
                        "at": 42, "actor": "user-1",
                        "action": "Imported at cutover 2026-01-01; historical charges remain in opening journal"
                    }]
                })
            )
        );
        assert_eq!(
            records[5],
            record(
                "pms-import-fd1f553665e9e596f0def23c09f44ba3183ab71c",
                "guest_account",
                1,
                42,
                json!({
                    "guestId": "guest-1",
                    "reservationId": "pms-import-5f752f89f0b3b43e8e0232ea0eef59add5690188",
                    "name": "PMS-20260101-pms-impo · 1", "partyId": "party-9",
                    "state": "open", "due": 700, "advance": 500,
                    "advanceTax": 35, "deposit": 100
                })
            )
        );
        assert_eq!(
            records[6],
            record(
                "pms-import-8c9f45c263496d1e6decdf38f68da9c76a6ce184",
                "stay",
                2,
                42,
                json!({
                    "reservationId": "pms-import-5f752f89f0b3b43e8e0232ea0eef59add5690188",
                    "guestId": "guest-1", "typeId": "type-1", "rateId": "rate-1",
                    "roomId": "room-1", "arrival": "2026-01-02",
                    "departure": "2026-01-05", "adults": 1, "childAges": [],
                    "state": "reserved",
                    "guestAccountId": "pms-import-fd1f553665e9e596f0def23c09f44ba3183ab71c",
                    "prices": [
                        {"date": "2026-01-02", "net": 100000, "service": 0, "tax": 0, "total": 100000},
                        {"date": "2026-01-03", "net": 100000, "service": 0, "tax": 0, "total": 100000},
                        {"date": "2026-01-04", "net": 100000, "service": 0, "tax": 0, "total": 100000}
                    ],
                    "segments": [{"roomId": "room-1", "from": "2026-01-02", "to": "2026-01-05"}]
                })
            )
        );
        assert_eq!(records.len(), 10);
        assert_eq!(
            records[7],
            record(
                "pms-import-d6d94317b04e3de761ed86b2b7a5971a5b51c3f2",
                "entry",
                1,
                42,
                json!({
                    "guestAccountId": "pms-import-fd1f553665e9e596f0def23c09f44ba3183ab71c",
                    "stayId": "pms-import-8c9f45c263496d1e6decdf38f68da9c76a6ce184",
                    "date": "2026-01-01", "kind": "charge",
                    "description": "Opening due · legacy res1", "total": 700,
                    "net": 0, "service": 0, "tax": 0, "method": "opening",
                    "reference": "batch-1", "sourceKey": "opening:batch-1:res1:due",
                    "originalId": "", "shiftId": "", "actorId": "user-1", "at": 42
                })
            )
        );
        assert_eq!(records[8].data["kind"], json!("payment"));
        assert_eq!(records[8].data["total"], json!(500));
        assert_eq!(records[9].data["kind"], json!("deposit"));
        assert_eq!(records[9].data["total"], json!(100));
    }

    #[test]
    fn reservation_row_in_house_rewrites_arrival_like_the_ts_g2_golden() {
        let mut records = ts_engine_records();
        let (guests, types, rates, rooms) = reservation_maps();
        let row = ImportReservationRow {
            arrival: "2025-12-30",
            departure: "2026-01-03",
            adults: 2,
            state: "in_house",
            opening_invoice_id: None,
            opening_due: 0,
            opening_advance: 0,
            opening_advance_tax: 0,
            opening_deposit: 0,
            ..ts_reservation_row()
        };
        let link = plan_import_reservation_row(
            &mut records,
            &row,
            &ts_guests_definition(),
            &guests,
            &types,
            &rates,
            &rooms,
            &ts_row_ctx(PricingConfig::default()),
        )
        .unwrap();
        assert_eq!(link.opening_invoice_id, None);
        let stay = find_record(&records, "stay", &records[6].id).unwrap();
        // Created clamped to cutover (prices start 2026-01-01), assigned,
        // then manually rewritten to the real arrival everywhere.
        assert_eq!(stay.version, 2);
        assert_eq!(
            stay.data,
            json!({
                "reservationId": "pms-import-5f752f89f0b3b43e8e0232ea0eef59add5690188",
                "guestId": "guest-1", "typeId": "type-1", "rateId": "rate-1",
                "roomId": "room-1", "arrival": "2025-12-30",
                "departure": "2026-01-03", "adults": 2, "childAges": [],
                "state": "in_house", "checkedInAt": 42,
                "guestAccountId": "pms-import-fd1f553665e9e596f0def23c09f44ba3183ab71c",
                "prices": [
                    {"date": "2026-01-01", "net": 100000, "service": 0, "tax": 0, "total": 100000},
                    {"date": "2026-01-02", "net": 100000, "service": 0, "tax": 0, "total": 100000}
                ],
                "segments": [{"roomId": "room-1", "from": "2025-12-30", "to": "2026-01-03"}]
            })
        );
        assert!(
            records.iter().all(|record| record.kind != "entry"),
            "zero openings synthesize no entries"
        );
        assert_eq!(records.len(), 7);
    }

    #[test]
    fn reservation_row_tax_pricing_matches_the_ts_g3_golden() {
        let mut records = ts_engine_records();
        let (guests, types, rates, rooms) = reservation_maps();
        let row = ImportReservationRow {
            room_key: None,
            arrival: "2026-01-02",
            departure: "2026-01-04",
            adults: 2,
            opening_invoice_id: None,
            opening_due: 0,
            opening_advance: 250,
            opening_advance_tax: 0,
            opening_deposit: 0,
            ..ts_reservation_row()
        };
        plan_import_reservation_row(
            &mut records,
            &row,
            &ts_guests_definition(),
            &guests,
            &types,
            &rates,
            &rooms,
            &ts_row_ctx(PricingConfig {
                tax_bps: 700,
                service_bps: 1000,
                tax_inclusive: false,
            }),
        )
        .unwrap();
        let stay = &records[6];
        assert_eq!(stay.version, 1, "no assign: manual rewrite never touches");
        assert_eq!(
            stay.data["prices"],
            json!([
                {"date": "2026-01-02", "net": 100000, "service": 10000, "tax": 7700, "total": 117700},
                {"date": "2026-01-03", "net": 100000, "service": 10000, "tax": 7700, "total": 117700}
            ])
        );
        assert_eq!(records[4].version, 1);
        assert_eq!(records[5].data["advance"], json!(250));
        assert_eq!(records.len(), 8, "one advance entry appended");
    }

    fn standalone_create_input(quote: Option<String>) -> ReservationCreateInput {
        ReservationCreateInput {
            guest_id: Some("guest-1".into()),
            guest: None,
            source: "legacy".into(),
            campaign_code: String::new(),
            external_ref: "res1".into(),
            group_name: String::new(),
            notes: String::new(),
            block_id: String::new(),
            payment_pending: false,
            quote,
            rooms: vec![ReservationLineInput {
                type_id: "type-1".into(),
                rate_id: "rate-1".into(),
                arrival: "2026-01-02".into(),
                departure: "2026-01-05".into(),
                adults: 1,
                child_ages: Vec::new(),
                quantity: 1,
            }],
        }
    }

    fn standalone_ctx() -> ReservationContext<'static> {
        ReservationContext {
            business_date: "2026-01-01",
            property_id: "prop-1",
            currency: "THB",
            user_id: "user-1",
            now: 42,
            pricing: PricingConfig::default(),
            booking_policy: None,
            deadline_port: &JiffLocalDeadline,
        }
    }

    fn standalone_uuids() -> Vec<String> {
        (0..4)
            .map(|ordinal| import_command_id("batch-1", "reservations", "res1", ordinal))
            .collect()
    }

    const QUOTE_STRING: &str = "{\"propertyId\":\"prop-1\",\"currency\":\"THB\",\"lines\":[{\"typeId\":\"type-1\",\"rateId\":\"rate-1\",\"arrival\":\"2026-01-02\",\"departure\":\"2026-01-05\",\"adults\":1,\"childAges\":[],\"quantity\":1,\"roomName\":\"Std\",\"rateName\":\"Base\",\"inclusions\":\"\",\"nights\":[{\"date\":\"2026-01-02\",\"net\":100000,\"service\":0,\"tax\":0,\"total\":100000},{\"date\":\"2026-01-03\",\"net\":100000,\"service\":0,\"tax\":0,\"total\":100000},{\"date\":\"2026-01-04\",\"net\":100000,\"service\":0,\"tax\":0,\"total\":100000}],\"total\":300000,\"dueNow\":0,\"dueAtHotel\":300000,\"collection\":{\"method\":\"pay_at_hotel\",\"depositPercent\":30,\"changesAllowed\":true}}],\"total\":300000,\"dueNow\":0,\"dueAtHotel\":300000}";

    #[test]
    fn reservation_create_quote_verification_matches_the_ts_goldens() {
        let uuid_strings = standalone_uuids();
        let uuids: Vec<&str> = uuid_strings.iter().map(String::as_str).collect();
        // QUOTE_BAD: stale quote string collects before any insert.
        let mut records = ts_engine_records();
        let error = plan_reservation_create(
            &mut records,
            &standalone_create_input(Some("bogus".into())),
            &uuids,
            &standalone_ctx(),
        )
        .unwrap_err();
        assert_eq!(error.code, "PMS_QUOTE_CHANGED");
        assert_eq!(
            error.message,
            "Price or policy changed. Review a fresh quote before confirming"
        );
        assert!(!error.abort);
        assert_eq!(records.len(), 4);
        // QUOTE_OK: the verbatim TS quote string confirms.
        let mut records = ts_engine_records();
        let id = plan_reservation_create(
            &mut records,
            &standalone_create_input(Some(QUOTE_STRING.into())),
            &uuids,
            &standalone_ctx(),
        )
        .unwrap();
        assert_eq!(id, "pms-import-5f752f89f0b3b43e8e0232ea0eef59add5690188");
        assert_eq!(records[4].version, 1);
        assert_eq!(
            records[4].data["history"],
            json!([{"at": 42, "actor": "user-1", "action": "Reservation confirmed"}])
        );
        assert_eq!(records[6].data["roomId"], json!(""));
        assert_eq!(records[6].data["segments"], json!([]));
    }

    // Booking-policy quote goldens (2026-12-10, bun run against the
    // retained TS `bookingQuote`/`localDeadline`
    // (`pms-booking-domain.ts:170-271`) on a snapshot mirroring
    // `ts_engine_records`/`standalone_ctx` with config taxBps 700):
    // - QUOTE_B: booking (2 days, 12:00) only, pay-at-hotel, dueNow 0;
    //   the same string verifies with `published: false` too
    //   (`roomPolicy` keys on `config.booking` presence alone).
    // - QUOTE_C: rate collection overrides (1 day, 23:59, 20% fee,
    //   deposit method) — dueNow 96300 flips the earliest policy online.
    // - QUOTE_D: 0-day deadline clamped to checkIn 14:00.
    // Inputs are the assertions' inputs; strings are quoted verbatim.
    const QUOTE_B: &str = "{\"propertyId\":\"prop-1\",\"currency\":\"THB\",\"lines\":[{\"typeId\":\"type-1\",\"rateId\":\"rate-1\",\"arrival\":\"2026-01-02\",\"departure\":\"2026-01-05\",\"adults\":1,\"childAges\":[],\"quantity\":1,\"roomName\":\"Std\",\"rateName\":\"Base\",\"inclusions\":\"\",\"policy\":{\"deadline\":1767157200000,\"timezone\":\"Asia/Bangkok\",\"payment\":\"pay_at_hotel\",\"feeTaxBps\":700,\"text\":\"Free cancellation until 2025-12-31 12:00 (Asia/Bangkok). After this deadline, contact the hotel. Pay at the hotel.\"},\"nights\":[{\"date\":\"2026-01-02\",\"net\":100000,\"service\":0,\"tax\":7000,\"total\":107000},{\"date\":\"2026-01-03\",\"net\":100000,\"service\":0,\"tax\":7000,\"total\":107000},{\"date\":\"2026-01-04\",\"net\":100000,\"service\":0,\"tax\":7000,\"total\":107000}],\"total\":321000,\"dueNow\":0,\"dueAtHotel\":321000,\"collection\":{\"method\":\"pay_at_hotel\",\"depositPercent\":30,\"changesAllowed\":true}}],\"total\":321000,\"dueNow\":0,\"dueAtHotel\":321000,\"policy\":{\"deadline\":1767157200000,\"timezone\":\"Asia/Bangkok\",\"payment\":\"pay_at_hotel\",\"feeTaxBps\":700,\"text\":\"Free cancellation until 2025-12-31 12:00 (Asia/Bangkok). After this deadline, contact the hotel. Pay at the hotel.\"}}";
    const QUOTE_C: &str = "{\"propertyId\":\"prop-1\",\"currency\":\"THB\",\"lines\":[{\"typeId\":\"type-1\",\"rateId\":\"rate-1\",\"arrival\":\"2026-01-02\",\"departure\":\"2026-01-05\",\"adults\":1,\"childAges\":[],\"quantity\":1,\"roomName\":\"Std\",\"rateName\":\"Base\",\"inclusions\":\"\",\"policy\":{\"deadline\":1767286740000,\"timezone\":\"Asia/Bangkok\",\"payment\":\"online\",\"collection\":{\"method\":\"deposit\",\"depositPercent\":30,\"changesAllowed\":true,\"cancellationsAllowed\":true,\"cancellationDays\":1,\"cancellationTime\":\"23:59\",\"cancellationFeePercent\":20},\"feeTaxBps\":700,\"text\":\"Cancellation fee 20% of the accepted stay total until 2026-01-01 23:59 (Asia/Bangkok). After this deadline, contact the hotel. Pay the amount due now online; the remaining balance is due at the hotel. Room advances are separate from damage deposits.\"},\"nights\":[{\"date\":\"2026-01-02\",\"net\":100000,\"service\":0,\"tax\":7000,\"total\":107000},{\"date\":\"2026-01-03\",\"net\":100000,\"service\":0,\"tax\":7000,\"total\":107000},{\"date\":\"2026-01-04\",\"net\":100000,\"service\":0,\"tax\":7000,\"total\":107000}],\"total\":321000,\"dueNow\":96300,\"dueAtHotel\":224700,\"collection\":{\"method\":\"deposit\",\"depositPercent\":30,\"changesAllowed\":true,\"cancellationsAllowed\":true,\"cancellationDays\":1,\"cancellationTime\":\"23:59\",\"cancellationFeePercent\":20}}],\"total\":321000,\"dueNow\":96300,\"dueAtHotel\":224700,\"policy\":{\"deadline\":1767286740000,\"timezone\":\"Asia/Bangkok\",\"payment\":\"online\",\"collection\":{\"method\":\"deposit\",\"depositPercent\":30,\"changesAllowed\":true,\"cancellationsAllowed\":true,\"cancellationDays\":1,\"cancellationTime\":\"23:59\",\"cancellationFeePercent\":20},\"feeTaxBps\":700,\"text\":\"Cancellation fee 20% of the accepted stay total until 2026-01-01 23:59 (Asia/Bangkok). After this deadline, contact the hotel. Pay the amount due now online; the remaining balance is due at the hotel. Room advances are separate from damage deposits.\"}}";
    const QUOTE_D: &str = "{\"propertyId\":\"prop-1\",\"currency\":\"THB\",\"lines\":[{\"typeId\":\"type-1\",\"rateId\":\"rate-1\",\"arrival\":\"2026-01-02\",\"departure\":\"2026-01-05\",\"adults\":1,\"childAges\":[],\"quantity\":1,\"roomName\":\"Std\",\"rateName\":\"Base\",\"inclusions\":\"\",\"policy\":{\"deadline\":1767337200000,\"timezone\":\"Asia/Bangkok\",\"payment\":\"pay_at_hotel\",\"feeTaxBps\":700,\"text\":\"Free cancellation until 2026-01-02 14:00 (Asia/Bangkok). After this deadline, contact the hotel. Pay at the hotel.\"},\"nights\":[{\"date\":\"2026-01-02\",\"net\":100000,\"service\":0,\"tax\":7000,\"total\":107000},{\"date\":\"2026-01-03\",\"net\":100000,\"service\":0,\"tax\":7000,\"total\":107000},{\"date\":\"2026-01-04\",\"net\":100000,\"service\":0,\"tax\":7000,\"total\":107000}],\"total\":321000,\"dueNow\":0,\"dueAtHotel\":321000,\"collection\":{\"method\":\"pay_at_hotel\",\"depositPercent\":30,\"changesAllowed\":true}}],\"total\":321000,\"dueNow\":0,\"dueAtHotel\":321000,\"policy\":{\"deadline\":1767337200000,\"timezone\":\"Asia/Bangkok\",\"payment\":\"pay_at_hotel\",\"feeTaxBps\":700,\"text\":\"Free cancellation until 2026-01-02 14:00 (Asia/Bangkok). After this deadline, contact the hotel. Pay at the hotel.\"}}";

    fn policy_facts(days: i64, time: &'static str) -> BookingPolicyFacts<'static> {
        BookingPolicyFacts {
            timezone: "Asia/Bangkok",
            check_in: "14:00",
            cancellation_days: days,
            cancellation_time: time,
        }
    }

    fn policy_ctx<'a>(
        facts: BookingPolicyFacts<'a>,
        port: &'a dyn LocalDeadlinePort,
    ) -> ReservationContext<'a> {
        ReservationContext {
            pricing: PricingConfig {
                tax_bps: 700,
                service_bps: 0,
                tax_inclusive: false,
            },
            booking_policy: Some(facts),
            deadline_port: port,
            ..standalone_ctx()
        }
    }

    fn records_with_collection() -> Vec<PmsRecord> {
        let mut records = ts_engine_records();
        records[2].data["collection"] = json!({
            "method": "deposit", "depositPercent": 30, "changesAllowed": true,
            "cancellationsAllowed": true, "cancellationDays": 1,
            "cancellationTime": "23:59", "cancellationFeePercent": 20
        });
        records
    }

    #[test]
    fn reservation_create_booking_policy_quotes_match_the_ts_goldens() {
        let uuid_strings = standalone_uuids();
        let uuids: Vec<&str> = uuid_strings.iter().map(String::as_str).collect();
        let policy_b = json!({
            "deadline": 1767157200000_i64, "timezone": "Asia/Bangkok",
            "payment": "pay_at_hotel", "feeTaxBps": 700,
            "text": "Free cancellation until 2025-12-31 12:00 (Asia/Bangkok). After this deadline, contact the hotel. Pay at the hotel."
        });
        // QUOTE_B: booking-only policy verifies and stamps both records.
        let mut records = ts_engine_records();
        plan_reservation_create(
            &mut records,
            &standalone_create_input(Some(QUOTE_B.into())),
            &uuids,
            &policy_ctx(policy_facts(2, "12:00"), &JiffLocalDeadline),
        )
        .unwrap();
        assert_eq!(records[4].data["bookingPolicy"], policy_b);
        assert_eq!(records[6].data["bookingPolicy"], policy_b);
        // Deadline mismatch: one millisecond off collects as quote-changed
        // before any insert.
        let tampered = QUOTE_B.replacen("1767157200000", "1767157200001", 1);
        let mut records = ts_engine_records();
        let error = plan_reservation_create(
            &mut records,
            &standalone_create_input(Some(tampered)),
            &uuids,
            &policy_ctx(policy_facts(2, "12:00"), &JiffLocalDeadline),
        )
        .unwrap_err();
        assert_eq!(error.code, "PMS_QUOTE_CHANGED");
        assert!(!error.abort);
        assert_eq!(records.len(), 4);
        // The no-policy quote string no longer verifies once the property
        // carries booking settings: the computed quote prices a policy.
        let mut records = ts_engine_records();
        let error = plan_reservation_create(
            &mut records,
            &standalone_create_input(Some(QUOTE_STRING.into())),
            &uuids,
            &policy_ctx(policy_facts(2, "12:00"), &JiffLocalDeadline),
        )
        .unwrap_err();
        assert_eq!(error.code, "PMS_QUOTE_CHANGED");
        assert_eq!(records.len(), 4);
        // QUOTE_C: collection overrides win; dueNow flips payment online.
        let mut records = records_with_collection();
        plan_reservation_create(
            &mut records,
            &standalone_create_input(Some(QUOTE_C.into())),
            &uuids,
            &policy_ctx(policy_facts(2, "12:00"), &JiffLocalDeadline),
        )
        .unwrap();
        let policy_c = json!({
            "deadline": 1767286740000_i64, "timezone": "Asia/Bangkok",
            "payment": "online",
            "collection": {
                "method": "deposit", "depositPercent": 30, "changesAllowed": true,
                "cancellationsAllowed": true, "cancellationDays": 1,
                "cancellationTime": "23:59", "cancellationFeePercent": 20
            },
            "feeTaxBps": 700,
            "text": "Cancellation fee 20% of the accepted stay total until 2026-01-01 23:59 (Asia/Bangkok). After this deadline, contact the hotel. Pay the amount due now online; the remaining balance is due at the hotel. Room advances are separate from damage deposits."
        });
        assert_eq!(records[4].data["bookingPolicy"], policy_c);
        assert_eq!(records[6].data["bookingPolicy"], policy_c);
        // QUOTE_D: a 0-day deadline at 23:59 clamps to check-in 14:00.
        let mut records = ts_engine_records();
        plan_reservation_create(
            &mut records,
            &standalone_create_input(Some(QUOTE_D.into())),
            &uuids,
            &policy_ctx(policy_facts(0, "23:59"), &JiffLocalDeadline),
        )
        .unwrap();
        assert_eq!(
            records[6].data["bookingPolicy"]["deadline"],
            json!(1767337200000_i64)
        );
    }

    #[test]
    fn jiff_deadline_matches_ts_goldens_and_fails_closed() {
        let port = JiffLocalDeadline;
        // TS `localDeadline` goldens (bun harness against the retained
        // engine, 2026-12-10; same run as QUOTE_B above).
        for (date, time, zone, expected) in [
            ("2025-12-31", "12:00", "Asia/Bangkok", 1767157200000),
            ("2026-01-02", "14:00", "Asia/Bangkok", 1767337200000),
            ("2026-01-02", "12:00", "UTC", 1767355200000),
            ("2026-01-02", "12:00", "Etc/UTC", 1767355200000),
            ("2026-01-02", "12:00", "GMT", 1767355200000),
            ("2026-01-15", "12:00", "America/New_York", 1768496400000),
            ("2026-07-15", "12:00", "America/New_York", 1784131200000),
            // Autumn overlap resolves to the earlier instant (EDT).
            ("2026-11-01", "01:30", "America/New_York", 1793511000000),
            // 30-minute overlap (Lord Howe +11:00 -> +10:30).
            ("2026-04-05", "01:45", "Australia/Lord_Howe", 1775315700000),
            // Quarter-hour offset (+05:45).
            ("2026-01-02", "12:00", "Asia/Kathmandu", 1767334500000),
        ] {
            assert_eq!(
                port.local_deadline(date, time, zone).unwrap(),
                expected,
                "{date} {time} {zone}"
            );
        }
        // Spring gap, unknown zone, and malformed wall times fail closed
        // collect-class, exactly as the retained `need()` reports them.
        for (date, time, zone) in [
            ("2026-03-08", "02:30", "America/New_York"),
            ("2026-01-02", "12:00", "Nowhere/Nope"),
            ("2026-01-02", "25:00", "Asia/Bangkok"),
            ("2026-01-02", "9:00", "Asia/Bangkok"),
            ("2026-02-30", "12:00", "Asia/Bangkok"),
        ] {
            let error = port.local_deadline(date, time, zone).unwrap_err();
            assert_eq!(error.code, "PMS_POLICY_TIME", "{date} {time} {zone}");
            assert_eq!(
                error.message,
                "Cancellation time does not exist on this date; contact the hotel"
            );
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    /// Stub port returning canned instants, proving the planner consumes
    /// the port's deadline verbatim (the values mirror the TS goldens
    /// for Bangkok and the America/New_York overlap/gap above).
    struct GoldenDeadlinePort;

    impl LocalDeadlinePort for GoldenDeadlinePort {
        fn local_deadline(
            &self,
            date: &str,
            time: &str,
            timezone: &str,
        ) -> Result<i64, BusinessError> {
            match (date, time, timezone) {
                ("2025-12-31", "12:00", "Asia/Bangkok") => Ok(1767157200000),
                ("2026-11-01", "01:30", "America/New_York") => Ok(1793511000000),
                _ => Err(crate::domain::quote::policy_time_error()),
            }
        }
    }

    struct FailingDeadlinePort;

    impl LocalDeadlinePort for FailingDeadlinePort {
        fn local_deadline(
            &self,
            _date: &str,
            _time: &str,
            _timezone: &str,
        ) -> Result<i64, BusinessError> {
            Err(crate::domain::quote::policy_time_error())
        }
    }

    #[test]
    fn fake_deadline_port_drives_quote_verification() {
        let uuid_strings = standalone_uuids();
        let uuids: Vec<&str> = uuid_strings.iter().map(String::as_str).collect();
        let port = GoldenDeadlinePort;
        assert_eq!(
            port.local_deadline("2026-11-01", "01:30", "America/New_York")
                .unwrap(),
            1793511000000
        );
        let error = port
            .local_deadline("2026-03-08", "02:30", "America/New_York")
            .unwrap_err();
        assert_eq!(error.code, "PMS_POLICY_TIME");
        assert_eq!(
            error.message,
            "Cancellation time does not exist on this date; contact the hotel"
        );
        // The planner consumes the port's deadline verbatim: the TS
        // golden quote verifies through the fake port.
        let mut records = ts_engine_records();
        plan_reservation_create(
            &mut records,
            &standalone_create_input(Some(QUOTE_B.into())),
            &uuids,
            &policy_ctx(policy_facts(2, "12:00"), &port),
        )
        .unwrap();
        assert_eq!(
            records[6].data["bookingPolicy"]["deadline"],
            json!(1767157200000_i64)
        );
        // A failing port collects PMS_POLICY_TIME before any insert.
        let mut records = ts_engine_records();
        let error = plan_reservation_create(
            &mut records,
            &standalone_create_input(Some(QUOTE_B.into())),
            &uuids,
            &policy_ctx(policy_facts(2, "12:00"), &FailingDeadlinePort),
        )
        .unwrap_err();
        assert_eq!(error.code, "PMS_POLICY_TIME");
        assert!(!error.abort);
        assert_eq!(records.len(), 4);
    }

    #[test]
    fn reservation_create_new_york_deadline_uses_overlap_instant() {
        let uuid_strings = standalone_uuids();
        let uuids: Vec<&str> = uuid_strings.iter().map(String::as_str).collect();
        let ny_facts = |time: &'static str| BookingPolicyFacts {
            timezone: "America/New_York",
            check_in: "15:00",
            cancellation_days: 1,
            cancellation_time: time,
        };
        // Deadline wall time 2026-11-01 01:30 falls in the autumn overlap:
        // the stamped policy carries the earlier (EDT) instant the TS
        // engine resolves, through the real jiff port.
        let mut input = standalone_create_input(None);
        input.rooms[0].arrival = "2026-11-02".into();
        input.rooms[0].departure = "2026-11-05".into();
        let mut records = ts_engine_records();
        plan_reservation_create(
            &mut records,
            &input,
            &uuids,
            &policy_ctx(ny_facts("01:30"), &JiffLocalDeadline),
        )
        .unwrap();
        let policy = &records[6].data["bookingPolicy"];
        assert_eq!(policy["deadline"], json!(1793511000000_i64));
        assert_eq!(policy["timezone"], json!("America/New_York"));
        assert!(
            policy["text"]
                .as_str()
                .unwrap()
                .contains("until 2026-11-01 01:30 (America/New_York)")
        );
        // Deadline wall time 2026-03-08 02:30 is inside the spring gap:
        // collect-class PMS_POLICY_TIME before any insert.
        let mut input = standalone_create_input(None);
        input.rooms[0].arrival = "2026-03-09".into();
        input.rooms[0].departure = "2026-03-11".into();
        let mut records = ts_engine_records();
        let error = plan_reservation_create(
            &mut records,
            &input,
            &uuids,
            &policy_ctx(ny_facts("02:30"), &JiffLocalDeadline),
        )
        .unwrap_err();
        assert_eq!(error.code, "PMS_POLICY_TIME");
        assert!(!error.abort);
        assert_eq!(records.len(), 4);
    }

    #[test]
    fn import_reservation_row_stamps_booking_policy_like_ts() {
        let mut records = ts_engine_records();
        let (guests, types, rates, rooms) = reservation_maps();
        let mut ctx = ts_row_ctx(PricingConfig {
            tax_bps: 700,
            service_bps: 0,
            tax_inclusive: false,
        });
        ctx.booking_policy = Some(policy_facts(2, "12:00"));
        plan_import_reservation_row(
            &mut records,
            &ts_reservation_row(),
            &ts_guests_definition(),
            &guests,
            &types,
            &rates,
            &rooms,
            &ctx,
        )
        .unwrap();
        // The simulate row runs the same engine create: the earliest
        // (only) line policy stamps reservation and stay, as at
        // `pms-engine.ts:862,918`.
        let policy_b = json!({
            "deadline": 1767157200000_i64, "timezone": "Asia/Bangkok",
            "payment": "pay_at_hotel", "feeTaxBps": 700,
            "text": "Free cancellation until 2025-12-31 12:00 (Asia/Bangkok). After this deadline, contact the hotel. Pay at the hotel."
        });
        assert_eq!(records[4].data["bookingPolicy"], policy_b);
        assert_eq!(records[6].data["bookingPolicy"], policy_b);
    }

    #[test]
    fn reservation_create_missing_rate_and_overlong_stay_abort_like_ts() {
        let uuid_strings = standalone_uuids();
        let uuids: Vec<&str> = uuid_strings.iter().map(String::as_str).collect();
        // MISSING_RATE: plain record() Error escapes the TS row (abort).
        let mut records = ts_engine_records();
        let mut input = standalone_create_input(None);
        input.rooms[0].rate_id = "missing-rate".into();
        let error =
            plan_reservation_create(&mut records, &input, &uuids, &standalone_ctx()).unwrap_err();
        assert!(error.abort);
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(error.message, "PMS_RECORD_NOT_FOUND");
        assert_eq!(records.len(), 4);
        // TOO_LONG: dates() plain Error past 730 nights aborts likewise.
        let mut input = standalone_create_input(None);
        input.rooms[0].departure = "2028-01-10".into();
        let error =
            plan_reservation_create(&mut records, &input, &uuids, &standalone_ctx()).unwrap_err();
        assert!(error.abort);
        assert_eq!(error.code, "PMS_STAY_TOO_LONG");
        assert_eq!(error.message, "PMS_STAY_TOO_LONG");
        assert_eq!(records.len(), 4);
    }

    #[test]
    fn stay_assign_in_house_move_matches_the_ts_golden() {
        let mut records = ts_engine_records();
        records.push(record(
            "room-2",
            "room",
            2,
            1,
            json!({
                "number": "102", "typeId": "type-1", "building": "", "floor": "",
                "active": true, "cleanliness": "inspected", "dnd": false,
                "observedOccupied": null
            }),
        ));
        records.push(record(
            "res-1",
            "reservation",
            1,
            1,
            json!({
                "number": "PMS-X", "guestId": "guest-1", "source": "legacy",
                "campaignCode": "", "externalRef": "", "groupName": "", "notes": "",
                "state": "confirmed", "createdBy": "x",
                "history": [{"at": 1, "actor": "x", "action": "Reservation confirmed"}]
            }),
        ));
        records.push(record(
            "stay-1",
            "stay",
            3,
            1,
            json!({
                "reservationId": "res-1", "guestId": "guest-1", "typeId": "type-1",
                "rateId": "rate-1", "roomId": "room-1", "arrival": "2026-01-01",
                "departure": "2026-01-04", "adults": 1, "childAges": [],
                "state": "in_house", "checkedInAt": 9, "guestAccountId": "ga-1",
                "prices": [],
                "segments": [{"roomId": "room-1", "from": "2026-01-01", "to": "2026-01-04"}]
            }),
        ));
        records.push(record(
            "task-1",
            "task",
            1,
            1,
            json!({
                "roomCycle": 0, "roomId": "room-1", "type": "cleaning",
                "stayId": "", "date": "2026-01-01", "assigneeId": "",
                "priority": "normal", "state": "pending", "checklist": [],
                "checked": [], "notes": "", "completedBy": "", "inspectedBy": ""
            }),
        ));
        let id = plan_stay_assign(
            &mut records,
            &StayAssignInput {
                operation: StayAssignOperation::Assign,
                stay_id: "stay-1".into(),
                room_id: "room-2".into(),
                reason: String::new(),
            },
            "pms-import-ac9f0d2e87fcd3c76bd499cd3936b4dfe517dc86",
            "2026-01-01",
            "user-1",
            42,
        )
        .unwrap();
        assert_eq!(id, "stay-1");
        // ASSIGN_MOVE: old room dirtied to cycle 1, task superseded,
        // departure task minted, stay segment rewritten, history appended.
        let old_room = find_record(&records, "room", "room-1").unwrap();
        assert_eq!(old_room.version, 2);
        assert_eq!(old_room.data["cleanliness"], json!("dirty"));
        assert_eq!(old_room.data["cleaningCycle"], json!(1));
        let task = find_record(&records, "task", "task-1").unwrap();
        assert_eq!(task.version, 2);
        assert_eq!(task.data["state"], json!("superseded"));
        assert_eq!(
            records.last().unwrap(),
            &record(
                "pms-import-ac9f0d2e87fcd3c76bd499cd3936b4dfe517dc86",
                "task",
                1,
                42,
                json!({
                    "roomCycle": 1, "roomId": "room-1", "type": "departure",
                    "stayId": "stay-1", "date": "2026-01-01", "assigneeId": "",
                    "priority": "urgent", "state": "pending",
                    "checklist": ["Bathroom", "Bed and linen", "Floor and dust", "Minibar", "Equipment and safety"],
                    "checked": [], "notes": "", "completedBy": "", "inspectedBy": ""
                })
            )
        );
        let stay = find_record(&records, "stay", "stay-1").unwrap();
        assert_eq!(stay.version, 4);
        assert_eq!(stay.data["roomId"], json!("room-2"));
        assert_eq!(
            stay.data["segments"],
            json!([{"roomId": "room-2", "from": "2026-01-01", "to": "2026-01-04"}])
        );
        let reservation = find_record(&records, "reservation", "res-1").unwrap();
        assert_eq!(reservation.version, 2);
        assert_eq!(
            reservation.data["history"],
            json!([
                {"at": 1, "actor": "x", "action": "Reservation confirmed"},
                {"at": 42, "actor": "user-1", "action": "stay assign"}
            ])
        );
    }

    #[test]
    fn stay_assign_overlap_collects_like_the_ts_engine() {
        let mut records = ts_engine_records();
        records.push(stay_record(
            "stay-1",
            "type-1",
            "reserved",
            "2026-01-02",
            "2026-01-04",
            1,
            json!([]),
            json!([]),
        ));
        records.push(stay_record(
            "stay-2",
            "type-1",
            "reserved",
            "2026-01-02",
            "2026-01-04",
            1,
            json!([]),
            json!([{"roomId": "room-1", "from": "2026-01-02", "to": "2026-01-04"}]),
        ));
        let error = plan_stay_assign(
            &mut records,
            &StayAssignInput {
                operation: StayAssignOperation::Assign,
                stay_id: "stay-1".into(),
                room_id: "room-1".into(),
                reason: String::new(),
            },
            "unused-task",
            "2026-01-01",
            "user-1",
            42,
        )
        .unwrap_err();
        assert_eq!(error.code, "PMS_ROOM_OVERLAP");
        assert_eq!(error.message, "This room is assigned to another stay");
        assert!(!error.abort);
        assert_eq!(find_record(&records, "stay", "stay-1").unwrap().version, 1);
    }

    fn simulate_with_initial(
        initial: Vec<PmsRecord>,
        definition: ImportDefinition<'_>,
    ) -> Result<SimulateOutput, SimulateError> {
        simulate_import(
            initial,
            &SimulateInput {
                batch_id: "batch-1",
                cutover_date: "2026-01-01",
                business_date: "2026-01-01",
                now: 42,
                user_id: "user-1",
                source: "legacy",
                pricing: PricingConfig::default(),
                booking_policy: None,
                deadline_port: &JiffLocalDeadline,
                definition,
            },
        )
    }

    #[test]
    fn simulate_reservation_failures_collect_and_roll_back_like_ts() {
        let types = vec![ImportRoomTypeRow {
            key: "std",
            existing_id: None,
            name: "Standard",
            capacity: 2,
            amenities: "",
        }];
        let rooms = vec![ImportRoomRow {
            key: "r1",
            existing_id: None,
            number: "101",
            type_key: "std",
            building: "",
            floor: "",
        }];
        let guests = vec![ImportGuestRow {
            key: "g1",
            existing_id: None,
            party_id: None,
            name: "Guest One",
            email: "",
            phone: "",
        }];
        let definition = |reservations: &'static [ImportReservationRow<'static>],
                          rate_to: &'static str| {
            // Leaked only inside this test to satisfy the borrowed rows.
            let rates = vec![ImportRateRow {
                key: "base",
                existing_id: None,
                name: "Base",
                type_key: "std",
                from: "2026-01-01",
                to: rate_to,
                price_minor: 100_000,
            }];
            let rates: &'static [ImportRateRow<'static>] = Box::leak(rates.into_boxed_slice());
            (
                rates,
                ImportDefinition {
                    room_types: &types,
                    rooms: &rooms,
                    rates,
                    guests: &guests,
                    reservations,
                },
            )
        };
        let plain_row = |key: &'static str| ImportReservationRow {
            key,
            guest_key: "g1",
            type_key: "std",
            rate_key: "base",
            room_key: None,
            arrival: "2026-01-02",
            departure: "2026-01-05",
            adults: 1,
            state: "reserved",
            opening_invoice_id: None,
            opening_due: 0,
            opening_advance: 0,
            opening_advance_tax: 0,
            opening_deposit: 0,
        };

        // F_SOLD_OUT: second same-night reservation cannot quote.
        let rows: &'static [ImportReservationRow<'static>] =
            Box::leak(vec![plain_row("res1"), plain_row("res2")].into_boxed_slice());
        let (_, def) = definition(rows, "2026-12-31");
        let output = simulate_with_initial(Vec::new(), def).unwrap();
        assert_eq!(
            output.report.errors,
            vec![PreviewReportError {
                row: "reservations.res2".into(),
                code: "PMS_SOLD_OUT".into(),
                message: "Not enough rooms on 2026-01-02".into(),
            }]
        );
        assert_eq!(output.links.len(), 1);
        assert_eq!(output.records.len(), 7);

        // F_UNKNOWN_ROOM: room resolves after create; rollback erases it.
        let mut row = plain_row("res1");
        row.room_key = Some("nope");
        let rows: &'static [ImportReservationRow<'static>] =
            Box::leak(vec![row].into_boxed_slice());
        let (_, def) = definition(rows, "2026-12-31");
        let output = simulate_with_initial(Vec::new(), def).unwrap();
        assert_eq!(
            output.report.errors,
            vec![PreviewReportError {
                row: "reservations.res1".into(),
                code: "PMS_IMPORT_REFERENCE".into(),
                message: "Unknown rooms key: nope".into(),
            }]
        );
        assert!(output.links.is_empty());
        assert_eq!(output.records.len(), 4);

        // F_RATE_UNAVAILABLE: departure past the rate period + 1 day.
        let rows: &'static [ImportReservationRow<'static>] =
            Box::leak(vec![plain_row("res1")].into_boxed_slice());
        let (_, def) = definition(rows, "2026-01-02");
        let output = simulate_with_initial(Vec::new(), def).unwrap();
        assert_eq!(
            output.report.errors,
            vec![PreviewReportError {
                row: "reservations.res1".into(),
                code: "PMS_RATE_UNAVAILABLE".into(),
                message: "Rate is unavailable for these dates".into(),
            }]
        );
        assert_eq!(output.records.len(), 4);

        // F_DUP_EXTERNAL: pre-existing channel reference for res1.
        let pre = record(
            "res-old",
            "reservation",
            1,
            1,
            json!({
                "number": "OLD", "guestId": "g-old", "source": "legacy",
                "campaignCode": "", "externalRef": "res1", "groupName": "",
                "notes": "", "state": "confirmed", "createdBy": "x", "history": []
            }),
        );
        let rows: &'static [ImportReservationRow<'static>] =
            Box::leak(vec![plain_row("res1")].into_boxed_slice());
        let (_, def) = definition(rows, "2026-12-31");
        let output = simulate_with_initial(vec![pre], def).unwrap();
        assert_eq!(
            output.report.errors,
            vec![PreviewReportError {
                row: "reservations.res1".into(),
                code: "PMS_EXTERNAL_REF_EXISTS".into(),
                message: "A booking reference for this channel already exists".into(),
            }]
        );
        assert!(output.links.is_empty());
        assert_eq!(output.records.len(), 5);

        // Duplicate source key collects; the first row still links.
        let rows: &'static [ImportReservationRow<'static>] =
            Box::leak(vec![plain_row("res1"), plain_row("res1")].into_boxed_slice());
        let (_, def) = definition(rows, "2026-12-31");
        let output = simulate_with_initial(Vec::new(), def).unwrap();
        assert!(output.report.errors.iter().any(|error| {
            error.row == "reservations.res1"
                && error.code == "PMS_IMPORT_DUPLICATE"
                && error.message == "Duplicate source key: res1"
        }));
        assert_eq!(output.links.len(), 1);
    }

    #[test]
    fn parse_import_definition_projects_the_validated_rows() {
        let raw = json!({
            "propertyId": "p", "expectedVersion": 1, "cutoverDate": "2026-01-01",
            "source": "legacy", "currency": "THB",
            "roomTypes": [{"key": "std", "name": "Standard", "capacity": 2, "amenities": "tv"}],
            "rooms": [{"key": "r1", "number": "101", "typeKey": "std", "building": "Main"}],
            "rates": [{"key": "base", "name": "Base", "typeKey": "std",
                       "from": "2026-01-01", "to": "2026-12-31", "priceMinor": 100000}],
            "guests": [{"key": "g1", "name": "Guest One", "partyId": "party-1"}],
            "reservations": [{"key": "res1", "guestKey": "g1", "typeKey": "std", "rateKey": "base",
                              "roomKey": "r1", "arrival": "2026-01-02", "departure": "2026-01-05",
                              "adults": 1, "state": "reserved",
                              "opening": {"due": 0, "advance": 500, "advanceTax": 0, "deposit": 100}}]
        })
        .to_string();
        let owned = parse_import_definition(&raw).unwrap();
        assert_eq!(owned.source, "legacy");
        assert_eq!(owned.cutover_date, "2026-01-01");
        assert_eq!(owned.room_types[0].amenities, "tv");
        assert_eq!(owned.rooms[0].building, "Main");
        assert_eq!(owned.rooms[0].floor, "");
        assert_eq!(owned.guests[0].party_id.as_deref(), Some("party-1"));
        assert_eq!(owned.reservations[0].opening_deposit, 100);
        let borrowed = owned.borrowed_rows();
        let definition = borrowed.definition();
        assert_eq!(definition.room_types.len(), 1);
        assert_eq!(definition.reservations[0].key, "res1");
        // The projected rows simulate end to end.
        let output = simulate_import(
            Vec::new(),
            &SimulateInput {
                batch_id: "batch-1",
                cutover_date: &owned.cutover_date,
                business_date: &owned.cutover_date,
                now: 42,
                user_id: "user-1",
                source: &owned.source,
                pricing: PricingConfig::default(),
                booking_policy: None,
                deadline_port: &JiffLocalDeadline,
                definition,
            },
        )
        .unwrap();
        assert!(output.report.can_approve);
        assert_eq!(output.links.len(), 1);
        assert!(parse_import_definition("{}").is_err());
    }

    #[test]
    fn abort_errors_map_to_their_static_business_codes() {
        let error = existing_record_missing_error().abort_business_error();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        let error = SimulateError::invalid("Review the rate details").abort_business_error();
        assert_eq!(error.code, "PMS_IMPORT_SIMULATE_INVALID");
        assert_eq!(error.message, "Review the rate details");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let too_long = date_range("2026-01-01", "2029-01-01").unwrap_err();
        assert!(too_long.abort);
        let error = too_long.abort_business_error();
        assert_eq!(error.code, "PMS_STAY_TOO_LONG");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}
