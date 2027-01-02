//! PMS inventory configuration commands (`rate.save`, `rate.calendar`,
//! `item.save`).
//!
//! These rules are the retained transitions (`modules/pms/ui/src/lib/pms-engine.ts`)
//! reduced to owner facts: the property row, the referenced `room_type`
//! record, and the target `rate` or `item` record when the command names
//! one (including a rate's embedded `calendar`). They never read a
//! Finance party or a Commerce product/warehouse: the retained
//! application-level scope checks (`PMS_PARTY_INVALID`, `PMS_ITEM_SCOPE`)
//! stay composition duties (see the lane report). A command result is a
//! property receipt version, never a permission proof.
use super::pms_workspace_command::permission;
use super::room_board::{
    PmsBoardActor, PmsPropertyRow, PmsRecord, cp_len, ecma_trim, format_date, not_found,
    parse_date, record_not_found,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Retained `idField` limit (never trimmed) and `textField` limit (trimmed).
pub const MAX_ID: usize = 128;
pub const MAX_TEXT: usize = 2_000;
/// Retained `moneyField` bound (`0..=99999999999`) for every amount here.
pub const MAX_MONEY: i64 = 99_999_999_999;
/// Retained `childBandsSchema` array bound.
pub const MAX_CHILD_BANDS: usize = 18;
/// Retained `dates()` iteration cap: a calendar range spans at most this
/// many days (see Deviations in the lane report).
pub const MAX_CALENDAR_DAYS: i64 = 730;
/// Owner bound on stored `calendar` entries read for one rate.
pub const MAX_CALENDAR_ENTRIES: usize = 7_300;

/// The retained inventory configuration command family.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsInventoryOperation {
    RateSave,
    RateCalendar,
    ItemSave,
}

impl PmsInventoryOperation {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "rate.save" => Some(Self::RateSave),
            "rate.calendar" => Some(Self::RateCalendar),
            "item.save" => Some(Self::ItemSave),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::RateSave => "rate.save",
            Self::RateCalendar => "rate.calendar",
            Self::ItemSave => "item.save",
        }
    }

    /// Retained receipt, audit and outbox operation (`pms.${op}`).
    pub fn receipt_operation(self) -> &'static str {
        match self {
            Self::RateSave => "pms.rate.save",
            Self::RateCalendar => "pms.rate.calendar",
            Self::ItemSave => "pms.item.save",
        }
    }

    /// Retained `operationPermission` for this operation.
    pub fn permission(self) -> &'static str {
        permission(self.as_str())
    }

    /// Record family written by the command.
    pub fn aggregate(self) -> &'static str {
        match self {
            Self::RateSave | Self::RateCalendar => "rate",
            Self::ItemSave => "item",
        }
    }
}

/// Retained `rate.save` `market` enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsRateMarket {
    Public,
    Company,
    Agent,
}

impl PmsRateMarket {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "public" => Some(Self::Public),
            "company" => Some(Self::Company),
            "agent" => Some(Self::Agent),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Company => "company",
            Self::Agent => "agent",
        }
    }
}

/// Retained `collectionPolicySchema` `method` enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsCollectionMethod {
    Full,
    Deposit,
    PayAtHotel,
}

impl PmsCollectionMethod {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "full" => Some(Self::Full),
            "deposit" => Some(Self::Deposit),
            "pay_at_hotel" => Some(Self::PayAtHotel),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Deposit => "deposit",
            Self::PayAtHotel => "pay_at_hotel",
        }
    }
}

/// Retained `item.save` `kind` enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsItemKind {
    Minibar,
    Supply,
    Linen,
}

impl PmsItemKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "minibar" => Some(Self::Minibar),
            "supply" => Some(Self::Supply),
            "linen" => Some(Self::Linen),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minibar => "minibar",
            Self::Supply => "supply",
            Self::Linen => "linen",
        }
    }
}

/// One retained `childBands` entry. Ages and overlap are validated
/// against the retained `childBandsSchema` superRefine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PmsChildBand {
    pub min_age: i64,
    pub max_age: i64,
    pub price: i64,
}

/// Retained `collectionPolicySchema` input. `deposit_percent` and
/// `changes_allowed` carry the retained Zod defaults (`30` / `true`)
/// when absent; the plan materializes them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsCollectionPolicy {
    pub method: PmsCollectionMethod,
    pub deposit_percent: Option<i64>,
    pub changes_allowed: Option<bool>,
    pub cancellations_allowed: Option<bool>,
    pub cancellation_days: Option<i64>,
    pub cancellation_time: Option<String>,
    pub cancellation_fee_percent: Option<i64>,
}

/// Retained `rate.save` input. Fields arrive post-Zod: absent defaulted
/// values are materialized by composition; absent optionals are `None`.
#[derive(Clone, Debug)]
pub struct PmsRateSaveInput {
    pub id: Option<String>,
    pub name: String,
    pub type_id: String,
    pub from: String,
    pub to: String,
    pub price: i64,
    pub extra_adult: i64,
    pub child_bands: Option<Vec<PmsChildBand>>,
    pub collection: Option<PmsCollectionPolicy>,
    pub included_guests: i64,
    pub min_nights: i64,
    pub max_nights: i64,
    pub stop_sell: bool,
    pub closed_arrival: bool,
    pub closed_departure: bool,
    pub market: PmsRateMarket,
    pub party_id: String,
    pub package: String,
    pub active: bool,
}

/// Retained `rate.calendar` input.
#[derive(Clone, Debug)]
pub struct PmsRateCalendarInput {
    pub id: String,
    pub from: String,
    pub to: String,
    pub price: i64,
    pub stop_sell: bool,
    pub closed_arrival: bool,
    pub closed_departure: bool,
}

/// Retained `item.save` input (`name` is the retained `reason` field:
/// `textField.min(1)`).
#[derive(Clone, Debug)]
pub struct PmsItemSaveInput {
    pub id: Option<String>,
    pub name: String,
    pub kind: PmsItemKind,
    pub product_id: String,
    pub warehouse_id: String,
    pub price: i64,
}

/// One typed input per operation. The variant must match
/// [`PmsInventoryCommand::operation`].
#[derive(Clone, Debug)]
pub enum PmsInventoryInput {
    RateSave(Box<PmsRateSaveInput>),
    RateCalendar(PmsRateCalendarInput),
    ItemSave(PmsItemSaveInput),
}

impl PmsInventoryInput {
    /// Record id this command names as its write target, when it has one.
    pub fn target_id(&self) -> Option<&str> {
        match self {
            Self::RateSave(input) => input.id.as_deref(),
            Self::RateCalendar(input) => Some(&input.id),
            Self::ItemSave(input) => input.id.as_deref(),
        }
    }
}

/// One retained inventory configuration command against the current
/// property snapshot.
#[derive(Clone, Debug)]
pub struct PmsInventoryCommand {
    pub operation: PmsInventoryOperation,
    pub property_id: String,
    /// Current `pms_properties.version`. Required: this family never
    /// accepts a stale property snapshot.
    pub expected_version: i64,
    pub input: PmsInventoryInput,
}

impl PmsInventoryCommand {
    pub fn operation(&self) -> PmsInventoryOperation {
        self.operation
    }

    /// Retained `.trim()` boundaries for texts. Ids, dates and the
    /// collection time (which has no retained trim) are never trimmed.
    pub fn normalize(&mut self) {
        match &mut self.input {
            PmsInventoryInput::RateSave(input) => {
                input.name = ecma_trim(&input.name).to_owned();
                input.party_id = ecma_trim(&input.party_id).to_owned();
                input.package = ecma_trim(&input.package).to_owned();
            }
            PmsInventoryInput::RateCalendar(_) => {}
            PmsInventoryInput::ItemSave(input) => {
                input.name = ecma_trim(&input.name).to_owned();
            }
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let matches = matches!(
            (self.operation, &self.input),
            (
                PmsInventoryOperation::RateSave,
                PmsInventoryInput::RateSave(_)
            ) | (
                PmsInventoryOperation::RateCalendar,
                PmsInventoryInput::RateCalendar(_)
            ) | (
                PmsInventoryOperation::ItemSave,
                PmsInventoryInput::ItemSave(_)
            )
        );
        if !matches || !valid_id(&self.property_id) || self.expected_version < 1 {
            return Err(invalid());
        }
        match &self.input {
            PmsInventoryInput::RateSave(input) => {
                if input.id.as_deref().is_some_and(|id| !valid_id(id))
                    || !valid_text(&input.name)
                    || !valid_id(&input.type_id)
                    || parse_date(&input.from).is_none()
                    || parse_date(&input.to).is_none()
                    || !(1..=MAX_MONEY).contains(&input.price)
                    || !(0..=MAX_MONEY).contains(&input.extra_adult)
                    || !(1..=50).contains(&input.included_guests)
                    || !(1..=730).contains(&input.min_nights)
                    || !(1..=730).contains(&input.max_nights)
                    || cp_len(ecma_trim(&input.party_id)) > MAX_TEXT
                    || cp_len(ecma_trim(&input.package)) > MAX_TEXT
                    || input
                        .child_bands
                        .as_deref()
                        .is_some_and(|bands| !valid_child_bands(bands))
                    || input
                        .collection
                        .as_ref()
                        .is_some_and(|policy| !valid_collection(policy))
                {
                    return Err(invalid());
                }
            }
            PmsInventoryInput::RateCalendar(input) => {
                if !valid_id(&input.id)
                    || parse_date(&input.from).is_none()
                    || parse_date(&input.to).is_none()
                    || !(1..=MAX_MONEY).contains(&input.price)
                {
                    return Err(invalid());
                }
            }
            PmsInventoryInput::ItemSave(input) => {
                if input.id.as_deref().is_some_and(|id| !valid_id(id))
                    || !valid_text(&input.name)
                    || !valid_id(&input.product_id)
                    || !valid_id(&input.warehouse_id)
                    || !(0..=MAX_MONEY).contains(&input.price)
                {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && cp_len(value) <= MAX_ID && !value.chars().any(char::is_control)
}

fn valid_text(value: &str) -> bool {
    (1..=MAX_TEXT).contains(&cp_len(ecma_trim(value)))
}

/// Retained `childBandsSchema`: at most 18 bands, ages `0..=17`,
/// `minAge <= maxAge`, no age covered twice, prices are money fields.
fn valid_child_bands(bands: &[PmsChildBand]) -> bool {
    if bands.len() > MAX_CHILD_BANDS {
        return false;
    }
    let mut seen = [false; 18];
    for band in bands {
        if !(0..=17).contains(&band.min_age)
            || !(0..=17).contains(&band.max_age)
            || !(0..=MAX_MONEY).contains(&band.price)
            || band.min_age > band.max_age
        {
            return false;
        }
        for age in band.min_age..=band.max_age {
            if seen[age as usize] {
                return false;
            }
            seen[age as usize] = true;
        }
    }
    true
}

/// Retained `collectionPolicySchema` bounds (post-default deposit and
/// changes flags are materialized by the plan).
fn valid_collection(policy: &PmsCollectionPolicy) -> bool {
    policy
        .deposit_percent
        .is_none_or(|value| (1..=99).contains(&value))
        && policy
            .cancellation_days
            .is_none_or(|value| (0..=365).contains(&value))
        && policy
            .cancellation_fee_percent
            .is_none_or(|value| (0..=100).contains(&value))
        && policy
            .cancellation_time
            .as_deref()
            .is_none_or(valid_clock_time)
}

/// Retained `^([01]\d|2[0-3]):[0-5]\d$` shape.
fn valid_clock_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && value[..2].parse::<i64>().is_ok_and(|hour| hour <= 23)
        && value[3..].parse::<i64>().is_ok_and(|minute| minute <= 59)
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_INVENTORY_REQUEST_INVALID",
        "Use one bounded inventory action with the current hotel version.",
    )
}

pub fn record_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_INVENTORY_RECORD_INVALID",
        "The inventory record could not be read safely.",
    )
}

pub fn read_limit(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_INVENTORY_READ_LIMIT",
        message,
    )
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn version_conflict() -> BusinessError {
    conflict(
        "PMS_VERSION_CONFLICT",
        "Hotel data changed. Load the latest version and review again.",
    )
}

fn invalid_dates(message: &'static str) -> BusinessError {
    conflict("PMS_INVALID_DATES", message)
}

/// Owner command context. The board actor supplies Company/branch scope,
/// permissions, module and work-context expiry; the assignment facts are
/// retained receipt evidence without granting anything.
#[derive(Clone, Debug)]
pub struct PmsInventoryActor {
    pub board: PmsBoardActor,
    pub assignment_id: String,
    pub role: String,
    pub revision: i64,
    pub assignment_version: i64,
}

impl PmsInventoryActor {
    /// Mirror of the retained workspace gate (read permission, module,
    /// branch area, unexpired work context) followed by the retained
    /// `operationPermission` for this operation.
    pub fn require_command(
        &self,
        operation: PmsInventoryOperation,
        now: i64,
    ) -> Result<(), BusinessError> {
        let board = &self.board;
        if !board.has("pms.read") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        if !board.modules.iter().any(|module| module == "pms") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MODULE_FORBIDDEN",
                "Hotels are unavailable to the selected role.",
            ));
        }
        if board.department_id.is_some() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PMS_BRANCH_REQUIRED",
                "Select a company or branch area.",
            ));
        }
        if now >= board.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        if !board.has(operation.permission()) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        if self.assignment_id.is_empty()
            || cp_len(&self.assignment_id) > 200
            || self.assignment_id.chars().any(char::is_control)
            || self.role.is_empty()
            || cp_len(&self.role) > 200
            || self.role.chars().any(char::is_control)
            || self.revision < 0
            || self.assignment_version < 1
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PMS_COMMAND_CONTEXT_INVALID",
                "Your selected work context cannot submit this hotel action.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsInventoryResult {
    /// Written record id, matching retained `resultId`.
    pub id: String,
    pub property_id: String,
    pub version: i64,
}

/// Authoritative owner snapshot loaded under the property row lock.
#[derive(Clone, Debug)]
pub struct PmsInventoryFacts {
    pub property: PmsPropertyRow,
    /// Referenced room type (`rate.save`), when loaded.
    pub room_type: Option<PmsRecord>,
    /// Target rate record (`rate.save` update / `rate.calendar`).
    pub rate: Option<PmsRecord>,
    /// Target item record (`item.save` update).
    pub item: Option<PmsRecord>,
}

impl PmsInventoryFacts {
    pub fn empty(property: PmsPropertyRow) -> Self {
        Self {
            property,
            room_type: None,
            rate: None,
            item: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PmsInventoryPlan {
    pub result: PmsInventoryResult,
    /// Updated rate/item record (never also a created record).
    pub record: Option<PmsRecord>,
    /// New rate/item record this command created.
    pub new_record: Option<PmsRecord>,
    /// Property version after this command. Audit/outbox rows use this.
    pub property_version: i64,
}

/// One validated stored `calendar` day of a rate record.
#[derive(Clone, Debug)]
struct CalendarDay {
    date: String,
    price: i64,
    stop_sell: bool,
    closed_arrival: bool,
    closed_departure: bool,
}

fn calendar_day(value: &serde_json::Value) -> Result<CalendarDay, BusinessError> {
    let data = value.as_object().ok_or_else(record_invalid)?;
    let date = data
        .get("date")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(record_invalid)?;
    if parse_date(date).is_none() {
        return Err(record_invalid());
    }
    let price = data
        .get("price")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(record_invalid)?;
    if !(0..=MAX_MONEY).contains(&price) {
        return Err(record_invalid());
    }
    let flag = |key: &'static str| {
        data.get(key)
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(record_invalid)
    };
    Ok(CalendarDay {
        date: date.to_owned(),
        price,
        stop_sell: flag("stopSell")?,
        closed_arrival: flag("closedArrival")?,
        closed_departure: flag("closedDeparture")?,
    })
}

/// Bounded stored `calendar` entries of one rate record, each validated.
/// An absent key (rates never given calendar overrides) reads empty.
fn stored_calendar(record: &PmsRecord) -> Result<Vec<CalendarDay>, BusinessError> {
    if record.kind != "rate" {
        return Err(record_invalid());
    }
    let data = record.data.as_object().ok_or_else(record_invalid)?;
    let Some(value) = data.get("calendar") else {
        return Ok(Vec::new());
    };
    let entries = value.as_array().ok_or_else(record_invalid)?;
    if entries.len() > MAX_CALENDAR_ENTRIES {
        return Err(read_limit(
            "The rate has more calendar days than this command can read.",
        ));
    }
    entries.iter().map(calendar_day).collect()
}

/// Validate one stored `childBands` value before it is carried forward.
fn check_stored_child_bands(value: &serde_json::Value) -> Result<(), BusinessError> {
    let entries = value.as_array().ok_or_else(record_invalid)?;
    let mut bands = Vec::with_capacity(entries.len());
    for entry in entries {
        let data = entry.as_object().ok_or_else(record_invalid)?;
        let field = |key: &'static str| {
            data.get(key)
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(record_invalid)
        };
        bands.push(PmsChildBand {
            min_age: field("minAge")?,
            max_age: field("maxAge")?,
            price: field("price")?,
        });
    }
    if valid_child_bands(&bands) {
        Ok(())
    } else {
        Err(record_invalid())
    }
}

/// Validate one stored `collection` value before it is carried forward.
/// Unknown keys survive untouched, exactly as the retained spread does.
fn check_stored_collection(value: &serde_json::Value) -> Result<(), BusinessError> {
    let data = value.as_object().ok_or_else(record_invalid)?;
    let method_ok = data
        .get("method")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|method| PmsCollectionMethod::parse(method).is_some());
    if !method_ok {
        return Err(record_invalid());
    }
    let int_ok = |key: &'static str, range: std::ops::RangeInclusive<i64>| {
        data.get(key)
            .is_none_or(|value| value.as_i64().is_some_and(|n| range.contains(&n)))
    };
    let bool_ok = |key: &'static str| data.get(key).is_none_or(serde_json::Value::is_boolean);
    let time_ok = data
        .get("cancellationTime")
        .is_none_or(|value| value.as_str().is_some_and(valid_clock_time));
    if int_ok("depositPercent", 1..=99)
        && int_ok("cancellationDays", 0..=365)
        && int_ok("cancellationFeePercent", 0..=100)
        && bool_ok("changesAllowed")
        && bool_ok("cancellationsAllowed")
        && time_ok
    {
        Ok(())
    } else {
        Err(record_invalid())
    }
}

fn child_bands_value(bands: &[PmsChildBand]) -> serde_json::Value {
    serde_json::Value::Array(
        bands
            .iter()
            .map(|band| {
                serde_json::json!({
                    "minAge": band.min_age,
                    "maxAge": band.max_age,
                    "price": band.price,
                })
            })
            .collect(),
    )
}

fn collection_value(policy: &PmsCollectionPolicy) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    object.insert("method".into(), serde_json::json!(policy.method.as_str()));
    object.insert(
        "depositPercent".into(),
        serde_json::json!(policy.deposit_percent.unwrap_or(30)),
    );
    object.insert(
        "changesAllowed".into(),
        serde_json::json!(policy.changes_allowed.unwrap_or(true)),
    );
    if let Some(value) = policy.cancellations_allowed {
        object.insert("cancellationsAllowed".into(), serde_json::json!(value));
    }
    if let Some(value) = policy.cancellation_days {
        object.insert("cancellationDays".into(), serde_json::json!(value));
    }
    if let Some(value) = &policy.cancellation_time {
        object.insert("cancellationTime".into(), serde_json::json!(value));
    }
    if let Some(value) = policy.cancellation_fee_percent {
        object.insert("cancellationFeePercent".into(), serde_json::json!(value));
    }
    serde_json::Value::Object(object)
}

fn calendar_value(days: &[CalendarDay]) -> serde_json::Value {
    serde_json::Value::Array(
        days.iter()
            .map(|day| {
                serde_json::json!({
                    "date": day.date,
                    "price": day.price,
                    "stopSell": day.stop_sell,
                    "closedArrival": day.closed_arrival,
                    "closedDeparture": day.closed_departure,
                })
            })
            .collect(),
    )
}

/// Deterministic identity for a record this family creates. The retained
/// engine mints a UUID; deriving it from the retained command key keeps
/// one key on one record.
fn created_record_id(
    prefix: &'static str,
    key: &CommandKey,
    property_id: &str,
    scope: &str,
) -> String {
    let digest = Sha256::digest(
        format!("pms-{prefix}-create:{}:{property_id}:{scope}", key.as_str()).as_bytes(),
    );
    format!("pms-{prefix}-{}", hex::encode(&digest[..16]))
}

fn touch(record: &mut PmsRecord, now: i64) {
    record.version += 1;
    record.updated_at = now;
}

fn rate_object(
    record: &mut PmsRecord,
) -> Result<&mut serde_json::Map<String, serde_json::Value>, BusinessError> {
    if record.kind != "rate" {
        return Err(record_invalid());
    }
    record.data.as_object_mut().ok_or_else(record_invalid)
}

fn item_object(
    record: &mut PmsRecord,
) -> Result<&mut serde_json::Map<String, serde_json::Value>, BusinessError> {
    if record.kind != "item" {
        return Err(record_invalid());
    }
    record.data.as_object_mut().ok_or_else(record_invalid)
}

/// Stored `item` text field the update guard compares.
fn stored_item_text(
    data: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
) -> Result<String, BusinessError> {
    let value = data
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(record_invalid)?;
    if value.is_empty() || cp_len(value) > MAX_TEXT {
        return Err(record_invalid());
    }
    Ok(value.to_owned())
}

/// Plan one retained inventory configuration command. The property row is
/// already locked and `command.expected_version` must match it. Every
/// stored fact is validated before any row is written.
pub fn plan_inventory(
    actor: &PmsInventoryActor,
    key: &CommandKey,
    facts: &PmsInventoryFacts,
    command: &PmsInventoryCommand,
    now: i64,
) -> Result<PmsInventoryPlan, BusinessError> {
    let mut command = command.clone();
    command.normalize();
    command.validate()?;
    let command = &command;
    if facts.property.id != command.property_id
        || facts.property.company_id != actor.board.company_id
        || actor
            .board
            .branch_id
            .as_ref()
            .is_some_and(|branch| branch != &facts.property.branch_id)
        || facts.property.business_date.chars().count() != 10
        || parse_date(&facts.property.business_date).is_none()
        || facts.property.version < 1
    {
        return Err(not_found());
    }
    if facts.property.version != command.expected_version {
        return Err(version_conflict());
    }
    // Retained pre-switch gates: day close blocks every operation here;
    // hotel setup blocks every operation except `*.save`.
    match facts.property.state.as_str() {
        "open" => {}
        "closing" => {
            return Err(conflict(
                "PMS_DAY_CLOSING",
                "Day close is in progress. Please wait for it to finish",
            ));
        }
        "setup" if command.operation != PmsInventoryOperation::RateCalendar => {}
        "setup" => {
            return Err(conflict(
                "PMS_SETUP_REQUIRED",
                "Review readiness and open the hotel first",
            ));
        }
        _ => return Err(record_invalid()),
    }
    let property_version = facts.property.version + 1;
    let mut plan = PmsInventoryPlan {
        result: PmsInventoryResult {
            id: String::new(),
            property_id: facts.property.id.clone(),
            version: property_version,
        },
        record: None,
        new_record: None,
        property_version,
    };
    match &command.input {
        PmsInventoryInput::RateSave(input) => {
            let room_type = facts.room_type.as_ref().ok_or_else(record_not_found)?;
            if room_type.kind != "room_type" || room_type.id != input.type_id {
                return Err(record_invalid());
            }
            if input.to.as_str() < input.from.as_str() || input.max_nights < input.min_nights {
                return Err(invalid_dates("Invalid rate period or number of nights"));
            }
            let child_bands = input.child_bands.as_deref().map(child_bands_value);
            let collection = input.collection.as_ref().map(collection_value);
            let build_data = |id: Option<&str>| {
                let mut data = serde_json::Map::new();
                if let Some(id) = id {
                    data.insert("id".into(), serde_json::json!(id));
                }
                data.insert("name".into(), serde_json::json!(input.name));
                data.insert("typeId".into(), serde_json::json!(input.type_id));
                data.insert("from".into(), serde_json::json!(input.from));
                data.insert("to".into(), serde_json::json!(input.to));
                data.insert("price".into(), serde_json::json!(input.price));
                data.insert("extraAdult".into(), serde_json::json!(input.extra_adult));
                if let Some(value) = &child_bands {
                    data.insert("childBands".into(), value.clone());
                }
                if let Some(value) = &collection {
                    data.insert("collection".into(), value.clone());
                }
                data.insert(
                    "includedGuests".into(),
                    serde_json::json!(input.included_guests),
                );
                data.insert("minNights".into(), serde_json::json!(input.min_nights));
                data.insert("maxNights".into(), serde_json::json!(input.max_nights));
                data.insert("stopSell".into(), serde_json::json!(input.stop_sell));
                data.insert(
                    "closedArrival".into(),
                    serde_json::json!(input.closed_arrival),
                );
                data.insert(
                    "closedDeparture".into(),
                    serde_json::json!(input.closed_departure),
                );
                data.insert("market".into(), serde_json::json!(input.market.as_str()));
                data.insert("partyId".into(), serde_json::json!(input.party_id));
                data.insert("package".into(), serde_json::json!(input.package));
                data.insert("active".into(), serde_json::json!(input.active));
                data
            };
            match &input.id {
                None => {
                    let id = created_record_id("rate", key, &facts.property.id, &input.name);
                    plan.new_record = Some(PmsRecord {
                        id: id.clone(),
                        kind: "rate".to_owned(),
                        version: 1,
                        updated_at: now,
                        data: serde_json::Value::Object(build_data(None)),
                    });
                    plan.result.id = id;
                }
                Some(id) => {
                    let mut record = facts.rate.clone().ok_or_else(record_not_found)?;
                    // Retained update replaces data wholesale, carrying the
                    // stored calendar always and childBands/collection when
                    // the input omits them. Carried values are validated
                    // before they are written back.
                    let stored = record.data.as_object().ok_or_else(record_invalid)?.clone();
                    let calendar = stored_calendar(&record)?;
                    let mut data = build_data(Some(id));
                    if child_bands.is_none()
                        && let Some(value) = stored.get("childBands") {
                            check_stored_child_bands(value)?;
                            data.insert("childBands".into(), value.clone());
                        }
                    if stored.contains_key("calendar") {
                        data.insert("calendar".into(), calendar_value(&calendar));
                    }
                    if collection.is_none()
                        && let Some(value) = stored.get("collection") {
                            check_stored_collection(value)?;
                            data.insert("collection".into(), value.clone());
                        }
                    record.data = serde_json::Value::Object(data);
                    touch(&mut record, now);
                    plan.result.id = record.id.clone();
                    plan.record = Some(record);
                }
            }
        }
        PmsInventoryInput::RateCalendar(input) => {
            let mut record = facts.rate.clone().ok_or_else(record_not_found)?;
            if input.to.as_str() < input.from.as_str() {
                return Err(invalid_dates("Invalid rate period"));
            }
            let from_days = parse_date(&input.from).ok_or_else(record_invalid)?;
            let to_days = parse_date(&input.to).ok_or_else(record_invalid)?;
            let count = to_days - from_days + 1;
            if count > MAX_CALENDAR_DAYS {
                return Err(invalid_dates("Invalid rate period"));
            }
            let mut days: Vec<CalendarDay> = stored_calendar(&record)?
                .into_iter()
                .filter(|day| {
                    let stored = parse_date(&day.date).unwrap_or(i64::MIN);
                    !(from_days..=to_days).contains(&stored)
                })
                .collect();
            for offset in 0..count {
                days.push(CalendarDay {
                    date: format_date(from_days + offset),
                    price: input.price,
                    stop_sell: input.stop_sell,
                    closed_arrival: input.closed_arrival,
                    closed_departure: input.closed_departure,
                });
            }
            if days.len() > MAX_CALENDAR_ENTRIES {
                return Err(read_limit(
                    "The rate would have more calendar days than this command can write.",
                ));
            }
            {
                let data = rate_object(&mut record)?;
                data.insert("calendar".into(), calendar_value(&days));
            }
            touch(&mut record, now);
            plan.result.id = record.id.clone();
            plan.record = Some(record);
        }
        PmsInventoryInput::ItemSave(input) if input.id.is_none() => {
            let id = created_record_id("item", key, &facts.property.id, &input.name);
            plan.new_record = Some(PmsRecord {
                id: id.clone(),
                kind: "item".to_owned(),
                version: 1,
                updated_at: now,
                data: serde_json::json!({
                    "name": input.name,
                    "kind": input.kind.as_str(),
                    "productId": input.product_id,
                    "warehouseId": input.warehouse_id,
                    "price": input.price,
                    "clean": 0,
                    "issued": 0,
                    "laundry": 0,
                    "lost": 0,
                }),
            });
            plan.result.id = id;
        }
        PmsInventoryInput::ItemSave(input) => {
            let mut record = facts.item.clone().ok_or_else(record_not_found)?;
            let item_id = record.id.clone();
            {
                let data = item_object(&mut record)?;
                let stored_kind = stored_item_text(data, "kind")?;
                let stored_product = stored_item_text(data, "productId")?;
                let stored_warehouse = stored_item_text(data, "warehouseId")?;
                if stored_product != input.product_id
                    || stored_warehouse != input.warehouse_id
                    || stored_kind != input.kind.as_str()
                {
                    return Err(conflict(
                        "PMS_ITEM_IN_USE",
                        "Create a new record to change the product, warehouse, or type",
                    ));
                }
                // Retained update assigns the parsed input over stored
                // data: stock counters survive, and the parsed `id`
                // lands in data as well.
                data.insert("name".into(), serde_json::json!(input.name));
                data.insert("kind".into(), serde_json::json!(input.kind.as_str()));
                data.insert("productId".into(), serde_json::json!(input.product_id));
                data.insert("warehouseId".into(), serde_json::json!(input.warehouse_id));
                data.insert("price".into(), serde_json::json!(input.price));
                data.insert("id".into(), serde_json::json!(item_id));
            }
            touch(&mut record, now);
            plan.result.id = record.id.clone();
            plan.record = Some(record);
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 5_000;

    fn actor(user: &str) -> PmsInventoryActor {
        PmsInventoryActor {
            board: PmsBoardActor {
                user_id: user.into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions: vec!["pms.read".into(), "pms.configure".into()],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "manager".into(),
            revision: 1,
            assignment_version: 1,
        }
    }

    fn property(state: &str) -> PmsPropertyRow {
        PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "north".into(),
            name: "Hotel".into(),
            business_date: "2026-11-04".into(),
            state: state.into(),
            config_json: json!({ "approvedBy": "reviewer" }).to_string(),
            version: 1,
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("inventory-command-01").unwrap()
    }

    fn room_type() -> PmsRecord {
        PmsRecord {
            id: "type-1".into(),
            kind: "room_type".into(),
            version: 2,
            updated_at: 1,
            data: json!({ "name": "Standard", "capacity": 2, "amenities": "" }),
        }
    }

    fn rate_record() -> PmsRecord {
        PmsRecord {
            id: "rate-1".into(),
            kind: "rate".into(),
            version: 3,
            updated_at: 1,
            data: json!({
                "name": "Standard nightly", "typeId": "type-1",
                "from": "2026-09-01", "to": "2026-12-31", "price": 10000,
                "extraAdult": 0, "includedGuests": 2, "minNights": 1,
                "maxNights": 365, "stopSell": false, "closedArrival": false,
                "closedDeparture": false, "market": "public", "partyId": "",
                "package": "", "active": true,
                "childBands": [{ "minAge": 0, "maxAge": 12, "price": 0 }],
                "collection": { "method": "deposit", "depositPercent": 30,
                    "changesAllowed": true },
                "calendar": [
                    { "date": "2026-12-24", "price": 9000, "stopSell": true,
                      "closedArrival": false, "closedDeparture": false },
                    { "date": "2026-12-25", "price": 9000, "stopSell": false,
                      "closedArrival": false, "closedDeparture": false },
                    { "date": "2026-12-31", "price": 9000, "stopSell": false,
                      "closedArrival": true, "closedDeparture": false },
                ],
            }),
        }
    }

    fn item_record() -> PmsRecord {
        PmsRecord {
            id: "item-1".into(),
            kind: "item".into(),
            version: 4,
            updated_at: 1,
            data: json!({
                "name": "Water", "kind": "minibar", "productId": "prod-1",
                "warehouseId": "wh-1", "price": 1000,
                "clean": 3, "issued": 2, "laundry": 1, "lost": 0,
            }),
        }
    }

    fn rate_input(id: Option<&str>) -> PmsRateSaveInput {
        PmsRateSaveInput {
            id: id.map(str::to_owned),
            name: " Standard flexible ".into(),
            type_id: "type-1".into(),
            from: "2026-10-01".into(),
            to: "2027-09-30".into(),
            price: 12000,
            extra_adult: 500,
            child_bands: None,
            collection: None,
            included_guests: 2,
            min_nights: 1,
            max_nights: 365,
            stop_sell: false,
            closed_arrival: false,
            closed_departure: false,
            market: PmsRateMarket::Public,
            party_id: String::new(),
            package: String::new(),
            active: true,
        }
    }

    fn command(operation: PmsInventoryOperation, input: PmsInventoryInput) -> PmsInventoryCommand {
        PmsInventoryCommand {
            operation,
            property_id: "property".into(),
            expected_version: 1,
            input,
        }
    }

    fn rate_save_command(id: Option<&str>) -> PmsInventoryCommand {
        command(
            PmsInventoryOperation::RateSave,
            PmsInventoryInput::RateSave(Box::new(rate_input(id))),
        )
    }

    fn calendar_command() -> PmsInventoryCommand {
        command(
            PmsInventoryOperation::RateCalendar,
            PmsInventoryInput::RateCalendar(PmsRateCalendarInput {
                id: "rate-1".into(),
                from: "2026-12-25".into(),
                to: "2026-12-26".into(),
                price: 15000,
                stop_sell: true,
                closed_arrival: false,
                closed_departure: true,
            }),
        )
    }

    fn item_input(id: Option<&str>) -> PmsItemSaveInput {
        PmsItemSaveInput {
            id: id.map(str::to_owned),
            name: " Sparkling water ".into(),
            kind: PmsItemKind::Minibar,
            product_id: "prod-1".into(),
            warehouse_id: "wh-1".into(),
            price: 1200,
        }
    }

    fn facts() -> PmsInventoryFacts {
        let mut facts = PmsInventoryFacts::empty(property("open"));
        facts.room_type = Some(room_type());
        facts.rate = Some(rate_record());
        facts.item = Some(item_record());
        facts
    }

    #[test]
    fn rate_save_create_materializes_defaults_and_omits_optionals() {
        let mut facts = PmsInventoryFacts::empty(property("open"));
        facts.room_type = Some(room_type());
        let mut input = rate_input(None);
        input.collection = Some(PmsCollectionPolicy {
            method: PmsCollectionMethod::Deposit,
            deposit_percent: None,
            changes_allowed: None,
            cancellations_allowed: Some(false),
            cancellation_days: Some(2),
            cancellation_time: Some("14:00".into()),
            cancellation_fee_percent: Some(50),
        });
        let plan = plan_inventory(
            &actor("manager"),
            &key(),
            &facts,
            &command(
                PmsInventoryOperation::RateSave,
                PmsInventoryInput::RateSave(Box::new(input)),
            ),
            NOW,
        )
        .unwrap();
        let record = plan.new_record.unwrap();
        assert_eq!(record.kind, "rate");
        assert_eq!(record.data["name"], "Standard flexible");
        assert_eq!(record.data["extraAdult"], 500);
        assert!(record.data.get("id").is_none());
        assert!(record.data.get("childBands").is_none());
        assert!(record.data.get("calendar").is_none());
        assert_eq!(record.data["collection"]["depositPercent"], 30);
        assert_eq!(record.data["collection"]["changesAllowed"], true);
        assert_eq!(record.data["collection"]["cancellationTime"], "14:00");
        assert!(plan.result.id.starts_with("pms-rate-"));
        assert!(plan.record.is_none());
    }

    #[test]
    fn rate_save_update_carries_calendar_bands_and_collection() {
        let mut input = rate_input(Some("rate-1"));
        input.child_bands = Some(vec![PmsChildBand {
            min_age: 0,
            max_age: 6,
            price: 0,
        }]);
        let plan = plan_inventory(
            &actor("manager"),
            &key(),
            &facts(),
            &command(
                PmsInventoryOperation::RateSave,
                PmsInventoryInput::RateSave(Box::new(input)),
            ),
            NOW,
        )
        .unwrap();
        let record = plan.record.unwrap();
        assert_eq!(record.version, 4);
        assert_eq!(record.data["id"], "rate-1");
        assert_eq!(record.data["price"], 12000);
        assert_eq!(record.data["childBands"][0]["maxAge"], 6);
        assert_eq!(record.data["collection"]["method"], "deposit");
        let calendar = record.data["calendar"].as_array().unwrap();
        assert_eq!(calendar.len(), 3);
        assert_eq!(calendar[0]["date"], "2026-12-24");
        assert_eq!(plan.result.id, "rate-1");
        assert!(plan.new_record.is_none());
    }

    #[test]
    fn rate_calendar_replaces_only_the_requested_days() {
        let plan = plan_inventory(
            &actor("manager"),
            &key(),
            &facts(),
            &calendar_command(),
            NOW,
        )
        .unwrap();
        let record = plan.record.unwrap();
        let calendar = record.data["calendar"].as_array().unwrap();
        let dates: Vec<&str> = calendar
            .iter()
            .map(|day| day["date"].as_str().unwrap())
            .collect();
        assert_eq!(
            dates,
            ["2026-12-24", "2026-12-31", "2026-12-25", "2026-12-26"]
        );
        assert_eq!(calendar[2]["price"], 15000);
        assert_eq!(calendar[2]["stopSell"], true);
        assert_eq!(calendar[2]["closedDeparture"], true);
        assert_eq!(calendar[0]["price"], 9000);
        assert_eq!(plan.result.id, "rate-1");
    }

    #[test]
    fn item_save_create_update_and_in_use_guard() {
        let created = plan_inventory(
            &actor("manager"),
            &key(),
            &facts(),
            &command(
                PmsInventoryOperation::ItemSave,
                PmsInventoryInput::ItemSave(item_input(None)),
            ),
            NOW,
        )
        .unwrap();
        let record = created.new_record.unwrap();
        assert_eq!(record.kind, "item");
        assert_eq!(record.data["name"], "Sparkling water");
        assert_eq!(record.data["clean"], 0);
        assert!(created.result.id.starts_with("pms-item-"));
        let updated = plan_inventory(
            &actor("manager"),
            &key(),
            &facts(),
            &command(
                PmsInventoryOperation::ItemSave,
                PmsInventoryInput::ItemSave(item_input(Some("item-1"))),
            ),
            NOW,
        )
        .unwrap();
        let record = updated.record.unwrap();
        assert_eq!(record.version, 5);
        assert_eq!(record.data["name"], "Sparkling water");
        assert_eq!(record.data["price"], 1200);
        assert_eq!(record.data["clean"], 3);
        assert_eq!(record.data["id"], "item-1");
        let mut moved = item_input(Some("item-1"));
        moved.product_id = "prod-2".into();
        let blocked = plan_inventory(
            &actor("manager"),
            &key(),
            &facts(),
            &command(
                PmsInventoryOperation::ItemSave,
                PmsInventoryInput::ItemSave(moved),
            ),
            NOW,
        )
        .unwrap_err();
        assert_eq!(blocked.code, "PMS_ITEM_IN_USE");
    }

    #[test]
    fn bounds_dates_and_property_gates() {
        assert_eq!(
            PmsInventoryOperation::RateSave.permission(),
            "pms.configure"
        );
        assert_eq!(
            PmsInventoryOperation::RateCalendar.permission(),
            "pms.configure"
        );
        assert_eq!(
            PmsInventoryOperation::ItemSave.permission(),
            "pms.configure"
        );
        let mut reversed = rate_input(None);
        reversed.from = "2027-01-01".into();
        assert!(
            command(
                PmsInventoryOperation::RateSave,
                PmsInventoryInput::RateSave(Box::new(reversed)),
            )
            .validate()
            .is_ok()
        );
        let mut bad_period = rate_input(None);
        bad_period.to = "2026-09-30".into();
        let err = plan_inventory(
            &actor("manager"),
            &key(),
            &facts(),
            &command(
                PmsInventoryOperation::RateSave,
                PmsInventoryInput::RateSave(Box::new(bad_period)),
            ),
            NOW,
        )
        .unwrap_err();
        assert_eq!(err.code, "PMS_INVALID_DATES");
        let mut overlapping = rate_input(None);
        overlapping.child_bands = Some(vec![
            PmsChildBand {
                min_age: 0,
                max_age: 10,
                price: 0,
            },
            PmsChildBand {
                min_age: 5,
                max_age: 17,
                price: 0,
            },
        ]);
        assert!(rate_save_with(overlapping).validate().is_err());
        let mut wide = calendar_command();
        if let PmsInventoryInput::RateCalendar(input) = &mut wide.input {
            input.from = "2026-01-01".into();
            input.to = "2028-06-01".into();
        }
        let err = plan_inventory(&actor("manager"), &key(), &facts(), &wide, NOW).unwrap_err();
        assert_eq!(err.code, "PMS_INVALID_DATES");
        let setup = PmsInventoryFacts {
            room_type: Some(room_type()),
            rate: Some(rate_record()),
            item: Some(item_record()),
            ..PmsInventoryFacts::empty(property("setup"))
        };
        assert!(
            plan_inventory(
                &actor("manager"),
                &key(),
                &setup,
                &rate_save_command(None),
                NOW
            )
            .is_ok()
        );
        let blocked = plan_inventory(&actor("manager"), &key(), &setup, &calendar_command(), NOW)
            .unwrap_err();
        assert_eq!(blocked.code, "PMS_SETUP_REQUIRED");
        let closing = PmsInventoryFacts {
            room_type: Some(room_type()),
            rate: Some(rate_record()),
            item: Some(item_record()),
            ..PmsInventoryFacts::empty(property("closing"))
        };
        let blocked = plan_inventory(
            &actor("manager"),
            &key(),
            &closing,
            &command(
                PmsInventoryOperation::ItemSave,
                PmsInventoryInput::ItemSave(item_input(None)),
            ),
            NOW,
        )
        .unwrap_err();
        assert_eq!(blocked.code, "PMS_DAY_CLOSING");
    }

    fn rate_save_with(input: PmsRateSaveInput) -> PmsInventoryCommand {
        command(
            PmsInventoryOperation::RateSave,
            PmsInventoryInput::RateSave(Box::new(input)),
        )
    }
}
