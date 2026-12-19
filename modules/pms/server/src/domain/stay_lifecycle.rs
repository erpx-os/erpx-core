//! PMS stay lifecycle command facts: reservation no-show, stay
//! cancel/no-show, guest reassignment, guest-account routing, check-in,
//! checkout and checkout preview.
//!
//! These rules are the retained `pms-engine.ts` transitions for those
//! operations reduced to owner facts: the property row, the target stay (or
//! reservation), its sibling stays, the guest account and its bounded
//! entries/refunds, the stay room and its tasks. They never read a Finance
//! journal, a cash/card settlement or a People/Commercial projection.
//!
//! Finance-funded paths fail closed exactly as the landed guest-account
//! family does: a cancellation/no-show fee refuses with
//! `PMS_FEE_ACCOUNT_REQUIRED`, an advance allocation refuses with
//! `PMS_GUEST_PAYMENT_PORT_REQUIRED`, and a credit balance at checkout
//! refuses with `PMS_GUEST_CREDIT_REQUIRES_FINANCE`. A command result is a
//! property receipt version, never a permission or an authorization proof.
use super::guest_account::price_amounts;
use super::room_board::{
    PmsPropertyRow, PmsRecord, cp_len, ecma_trim, format_date, not_found, parse_date,
    record_not_found,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const MAX_STAYS: usize = 4_000;
pub const MAX_BLOCKS: usize = 1_000;
pub const MAX_TASKS: usize = 1_000;
pub const MAX_ENTRIES: usize = 1_000;
pub const MAX_REFUNDS: usize = 500;
pub const MAX_SEGMENTS: usize = 200;
pub const MAX_PRICES: usize = 730;
/// Retained `idField` limit (never trimmed) and `textField` limit (trimmed).
pub const MAX_ID: usize = 128;
pub const MAX_TEXT: usize = 2_000;
/// Retained `moneyField` bound (`0..=99999999999`).
pub const MAX_MONEY: i64 = 99_999_999_999;

/// The retained stay-lifecycle command family covered by this owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsStayLifecycleOperation {
    ReservationNoShow,
    StayCancel,
    StayNoShow,
    StayGuest,
    StayRouteGuestAccount,
    StayCheckIn,
    StayCheckOut,
    StayPreviewCheckout,
}

impl PmsStayLifecycleOperation {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "reservation.no_show" => Some(Self::ReservationNoShow),
            "stay.cancel" => Some(Self::StayCancel),
            "stay.no_show" => Some(Self::StayNoShow),
            "stay.guest" => Some(Self::StayGuest),
            "stay.route_guest_account" => Some(Self::StayRouteGuestAccount),
            "stay.check_in" => Some(Self::StayCheckIn),
            "stay.check_out" => Some(Self::StayCheckOut),
            "stay.preview_checkout" => Some(Self::StayPreviewCheckout),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReservationNoShow => "reservation.no_show",
            Self::StayCancel => "stay.cancel",
            Self::StayNoShow => "stay.no_show",
            Self::StayGuest => "stay.guest",
            Self::StayRouteGuestAccount => "stay.route_guest_account",
            Self::StayCheckIn => "stay.check_in",
            Self::StayCheckOut => "stay.check_out",
            Self::StayPreviewCheckout => "stay.preview_checkout",
        }
    }

    /// Retained `operationPermission`: `reservation.*` needs
    /// `pms.reservations`; every `stay.*` needs `pms.frontdesk`.
    pub fn permission(self) -> &'static str {
        match self {
            Self::ReservationNoShow => "pms.reservations",
            _ => "pms.frontdesk",
        }
    }

    /// Record family written by the command.
    pub fn aggregate(self) -> &'static str {
        match self {
            Self::ReservationNoShow => "reservation",
            _ => "stay",
        }
    }

    fn history_action(self) -> &'static str {
        match self {
            Self::ReservationNoShow => "reservation no-show",
            Self::StayCancel => "stay cancel",
            Self::StayNoShow => "stay no-show",
            Self::StayGuest => "stay guest",
            Self::StayRouteGuestAccount => "stay route guest account",
            Self::StayCheckIn => "stay check-in",
            Self::StayCheckOut => "stay check-out",
            Self::StayPreviewCheckout => "stay preview checkout",
        }
    }
}

/// Retained void input (`reservation.no_show`, `stay.cancel`,
/// `stay.no_show`). `fee` is retained only to refuse the Finance-funded
/// fee path explicitly; this owner command never posts a fee.
#[derive(Clone, Debug)]
pub struct PmsStayVoidInput {
    pub id: String,
    pub reason: String,
    pub fee: i64,
    pub expected_version: Option<i64>,
}

/// Retained `stay.guest` input.
#[derive(Clone, Debug)]
pub struct PmsStayGuestInput {
    pub stay_id: String,
    pub guest_id: String,
}

/// Retained `stay.route_guest_account` input.
#[derive(Clone, Debug)]
pub struct PmsStayRouteInput {
    pub stay_id: String,
    pub guest_account_id: String,
}

/// Retained `stay.check_in` / `stay.preview_checkout` input.
#[derive(Clone, Debug)]
pub struct PmsStayRefInput {
    pub stay_id: String,
}

/// Retained `stay.check_out` input.
#[derive(Clone, Debug)]
pub struct PmsStayCheckOutInput {
    pub stay_id: String,
    pub late_fee: i64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub enum PmsStayLifecycleInput {
    ReservationNoShow(PmsStayVoidInput),
    StayCancel(PmsStayVoidInput),
    StayNoShow(PmsStayVoidInput),
    StayGuest(PmsStayGuestInput),
    StayRouteGuestAccount(PmsStayRouteInput),
    StayCheckIn(PmsStayRefInput),
    StayCheckOut(PmsStayCheckOutInput),
    StayPreviewCheckout(PmsStayRefInput),
}

impl PmsStayLifecycleInput {
    fn operation(&self) -> PmsStayLifecycleOperation {
        match self {
            Self::ReservationNoShow(_) => PmsStayLifecycleOperation::ReservationNoShow,
            Self::StayCancel(_) => PmsStayLifecycleOperation::StayCancel,
            Self::StayNoShow(_) => PmsStayLifecycleOperation::StayNoShow,
            Self::StayGuest(_) => PmsStayLifecycleOperation::StayGuest,
            Self::StayRouteGuestAccount(_) => PmsStayLifecycleOperation::StayRouteGuestAccount,
            Self::StayCheckIn(_) => PmsStayLifecycleOperation::StayCheckIn,
            Self::StayCheckOut(_) => PmsStayLifecycleOperation::StayCheckOut,
            Self::StayPreviewCheckout(_) => PmsStayLifecycleOperation::StayPreviewCheckout,
        }
    }

    /// Stay id this command names. Absent only for `reservation.no_show`.
    pub fn stay_id(&self) -> Option<&str> {
        match self {
            Self::ReservationNoShow(_) => None,
            Self::StayCancel(input) | Self::StayNoShow(input) => Some(&input.id),
            Self::StayGuest(input) => Some(&input.stay_id),
            Self::StayRouteGuestAccount(input) => Some(&input.stay_id),
            Self::StayCheckIn(input) | Self::StayPreviewCheckout(input) => Some(&input.stay_id),
            Self::StayCheckOut(input) => Some(&input.stay_id),
        }
    }

    /// Guest account id this command names, when it selects one directly.
    pub fn guest_account_id(&self) -> Option<&str> {
        match self {
            Self::StayRouteGuestAccount(input) => Some(&input.guest_account_id),
            _ => None,
        }
    }

    /// Optional current record version guard carried by void inputs.
    pub fn expected_record_version(&self) -> Option<i64> {
        match self {
            Self::ReservationNoShow(input) | Self::StayCancel(input) | Self::StayNoShow(input) => {
                input.expected_version
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PmsStayLifecycleCommand {
    pub operation: PmsStayLifecycleOperation,
    pub property_id: String,
    /// Current `pms_properties.version`. Required: this command family never
    /// accepts a stale property snapshot.
    pub expected_version: i64,
    /// Optional current `pms_records.version` for the target stay. Only the
    /// void inputs carry one today; other operations leave it `None`.
    pub expected_stay_version: Option<i64>,
    pub input: PmsStayLifecycleInput,
}

impl PmsStayLifecycleCommand {
    pub fn operation(&self) -> PmsStayLifecycleOperation {
        self.operation
    }

    /// Retained Zod normalization: `textField` reasons are stored trimmed.
    pub fn normalize(&mut self) {
        match &mut self.input {
            PmsStayLifecycleInput::ReservationNoShow(input)
            | PmsStayLifecycleInput::StayCancel(input)
            | PmsStayLifecycleInput::StayNoShow(input) => {
                input.reason = ecma_trim(&input.reason).to_owned();
            }
            PmsStayLifecycleInput::StayCheckOut(input) => {
                input.reason = ecma_trim(&input.reason).to_owned();
            }
            _ => {}
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.input.operation() != self.operation
            || !valid_id(&self.property_id)
            || self.expected_version < 1
            || self
                .expected_stay_version
                .is_some_and(|version| version < 1)
        {
            return Err(invalid());
        }
        match &self.input {
            PmsStayLifecycleInput::ReservationNoShow(input)
            | PmsStayLifecycleInput::StayCancel(input)
            | PmsStayLifecycleInput::StayNoShow(input) => {
                if !valid_id(&input.id)
                    || !(1..=MAX_TEXT).contains(&cp_len(&input.reason))
                    || input.expected_version.is_some_and(|version| version < 1)
                    || !(0..=MAX_MONEY).contains(&input.fee)
                {
                    return Err(invalid());
                }
            }
            PmsStayLifecycleInput::StayGuest(input) => {
                if !valid_id(&input.stay_id) || !valid_id(&input.guest_id) {
                    return Err(invalid());
                }
            }
            PmsStayLifecycleInput::StayRouteGuestAccount(input) => {
                if !valid_id(&input.stay_id) || !valid_id(&input.guest_account_id) {
                    return Err(invalid());
                }
            }
            PmsStayLifecycleInput::StayCheckIn(input)
            | PmsStayLifecycleInput::StayPreviewCheckout(input) => {
                if !valid_id(&input.stay_id) {
                    return Err(invalid());
                }
            }
            PmsStayLifecycleInput::StayCheckOut(input) => {
                if !valid_id(&input.stay_id)
                    || !(0..=MAX_MONEY).contains(&input.late_fee)
                    || cp_len(&input.reason) > MAX_TEXT
                {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }
}

/// Retained `idField`: one to 128 Unicode scalars, never trimmed.
fn valid_id(value: &str) -> bool {
    !value.is_empty() && cp_len(value) <= MAX_ID && !value.chars().any(char::is_control)
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_STAY_LIFECYCLE_REQUEST_INVALID",
        "Use one bounded hotel stay action with the current hotel version.",
    )
}

pub fn record_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_STAY_LIFECYCLE_RECORD_INVALID",
        "The hotel stay could not be read safely.",
    )
}

pub fn read_limit(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_STAY_LIFECYCLE_READ_LIMIT",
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

/// Explicit fail-closed contract for the retained advance allocation path,
/// mirroring the guest-account family.
fn payment_port_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_GUEST_PAYMENT_PORT_REQUIRED",
        "Advance allocation needs the Finance guest-payment port; submit it after the payment provider posts.",
    )
}

fn credit_requires_finance() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_GUEST_CREDIT_REQUIRES_FINANCE",
        "A credit balance needs the Finance credit-note and advance port.",
    )
}

/// Owner command context. The board actor supplies Company/branch scope,
/// permissions, module and work-context expiry; receipt/audit facts add the
/// selected assignment identity without granting anything.
#[derive(Clone, Debug)]
pub struct PmsStayLifecycleActor {
    pub board: super::room_board::PmsBoardActor,
    pub assignment_id: String,
    pub role: String,
    pub revision: i64,
    pub assignment_version: i64,
}

impl PmsStayLifecycleActor {
    /// Mirror of the retained workspace gate (read permission, module,
    /// branch area, unexpired work context) followed by the retained
    /// `operationPermission` for the operation.
    pub fn require_command(
        &self,
        operation: PmsStayLifecycleOperation,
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
pub struct PmsStayLifecycleResult {
    pub id: String,
    pub property_id: String,
    pub version: i64,
}

/// Authoritative owner snapshot loaded under the property row lock. Every
/// field is loaded only when the operation needs it; the planner refuses a
/// missing record the retained engine would have read.
#[derive(Clone, Debug, Default)]
pub struct PmsStayLifecycleFacts {
    pub property: Option<PmsPropertyRow>,
    /// Target stay for every `stay.*` operation.
    pub stay: Option<PmsRecord>,
    /// Target reservation for `reservation.no_show`; parent reservation for
    /// stay operations.
    pub reservation: Option<PmsRecord>,
    /// Target guest for `stay.guest`.
    pub guest: Option<PmsRecord>,
    /// Stay guest account, or the routed-to account for
    /// `stay.route_guest_account`.
    pub account: Option<PmsRecord>,
    /// Every stay of the parent/target reservation, any state.
    pub stays: Vec<PmsRecord>,
    /// Reserved/in-house stays of the property (check-in overlap set).
    pub availability_stays: Vec<PmsRecord>,
    /// Active maintenance blocks (check-in set).
    pub blocks: Vec<PmsRecord>,
    /// Stay room record for check-in/checkout.
    pub room: Option<PmsRecord>,
    /// Tasks of the stay room (checkout departure set).
    pub tasks: Vec<PmsRecord>,
    /// Entries of the guest account (night-charge dedup set).
    pub entries: Vec<PmsRecord>,
    /// Refunds of the guest account (`noRefund` guard set).
    pub refunds: Vec<PmsRecord>,
}

#[derive(Clone, Debug)]
pub struct PmsStayLifecyclePlan {
    pub stay: Option<PmsRecord>,
    /// Updated sibling stays (`reservation.no_show` voids every stay).
    pub sibling_stays: Vec<PmsRecord>,
    pub reservation: Option<PmsRecord>,
    pub account: Option<PmsRecord>,
    pub new_entries: Vec<PmsRecord>,
    pub room: Option<PmsRecord>,
    pub superseded_tasks: Vec<PmsRecord>,
    pub departure_task: Option<PmsRecord>,
    /// Property version after this command. Audit/outbox rows use this.
    pub property_version: i64,
    pub result: PmsStayLifecycleResult,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Segment {
    room_id: String,
    from: String,
    to: String,
}

#[derive(Clone, Debug)]
struct StayBits {
    state: String,
    room_id: String,
    arrival: String,
    departure: String,
    reservation_id: String,
    guest_account_id: String,
    segments: Vec<Segment>,
}

#[derive(Clone, Debug)]
struct Price {
    date: String,
    net: i64,
    service: i64,
    tax: i64,
    total: i64,
}

#[derive(Clone, Debug)]
struct RoomBits {
    active: bool,
    type_id: String,
    cleanliness: String,
    cleaning_cycle: i64,
}

#[derive(Clone, Debug)]
struct AccountBits {
    state: String,
    due: i64,
    advance: i64,
    advance_tax: i64,
    deposit: i64,
    refund_reserved: i64,
    deposit_refund_reserved: i64,
    invoice_id: String,
    reservation_id: String,
}

impl AccountBits {
    fn is_open(&self) -> bool {
        matches!(self.state.as_str(), "open" | "credit")
    }

    fn advance_available(&self) -> i64 {
        self.advance - self.refund_reserved
    }
}

fn text(data: &Value, key: &'static str) -> Result<String, BusinessError> {
    data.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(record_invalid)
}

fn opt_text(data: &Value, key: &'static str) -> String {
    data.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn integer(data: &Value, key: &'static str) -> Result<i64, BusinessError> {
    data.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(record_invalid)
}

fn opt_integer(data: &Value, key: &'static str) -> Result<i64, BusinessError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Number(value)) => value.as_i64().ok_or_else(record_invalid),
        Some(_) => Err(record_invalid()),
    }
}

fn object(data: &Value) -> Result<&serde_json::Map<String, Value>, BusinessError> {
    data.as_object().ok_or_else(record_invalid)
}

fn valid_money(value: i64) -> bool {
    (0..=MAX_MONEY).contains(&value)
}

fn touch(record: &mut PmsRecord, now: i64) {
    record.version += 1;
    record.updated_at = now;
}

fn check_expected(record: &PmsRecord, expected: Option<i64>) -> Result<(), BusinessError> {
    if record.version < 1 || expected.is_some_and(|version| version != record.version) {
        return Err(version_conflict());
    }
    Ok(())
}

fn stay_bits(record: &PmsRecord) -> Result<StayBits, BusinessError> {
    if record.kind != "stay" {
        return Err(record_invalid());
    }
    let data = object(&record.data)?;
    let state = text(&record.data, "state")?;
    let arrival = text(&record.data, "arrival")?;
    let departure = text(&record.data, "departure")?;
    if !matches!(
        state.as_str(),
        "reserved" | "in_house" | "checked_out" | "cancelled" | "no_show"
    ) || arrival.chars().count() != 10
        || departure.chars().count() != 10
        || parse_date(&arrival).is_none()
        || parse_date(&departure).is_none()
    {
        return Err(record_invalid());
    }
    let segments = match data.get("segments") {
        Some(Value::Array(values)) => {
            if values.len() > MAX_SEGMENTS {
                return Err(record_invalid());
            }
            let mut parsed = Vec::with_capacity(values.len());
            for value in values {
                let segment = Segment {
                    room_id: text(value, "roomId")?,
                    from: text(value, "from")?,
                    to: text(value, "to")?,
                };
                if segment.room_id.is_empty()
                    || segment.from.chars().count() != 10
                    || segment.to.chars().count() != 10
                    || parse_date(&segment.from).is_none()
                    || parse_date(&segment.to).is_none()
                    || segment.from > segment.to
                {
                    return Err(record_invalid());
                }
                parsed.push(segment);
            }
            parsed
        }
        Some(_) => return Err(record_invalid()),
        None => Vec::new(),
    };
    Ok(StayBits {
        state,
        room_id: opt_text(&record.data, "roomId"),
        arrival,
        departure,
        reservation_id: text(&record.data, "reservationId")?,
        guest_account_id: text(&record.data, "guestAccountId")?,
        segments,
    })
}

fn stay_prices(record: &PmsRecord) -> Result<Vec<Price>, BusinessError> {
    match record.data.get("prices") {
        Some(Value::Array(values)) => {
            if values.len() > MAX_PRICES {
                return Err(record_invalid());
            }
            let mut prices = Vec::with_capacity(values.len());
            for value in values {
                let price = Price {
                    date: text(value, "date")?,
                    net: integer(value, "net")?,
                    service: integer(value, "service")?,
                    tax: integer(value, "tax")?,
                    total: integer(value, "total")?,
                };
                if price.date.chars().count() != 10
                    || parse_date(&price.date).is_none()
                    || !valid_money(price.net)
                    || !valid_money(price.service)
                    || !valid_money(price.tax)
                    || !valid_money(price.total)
                {
                    return Err(record_invalid());
                }
                prices.push(price);
            }
            Ok(prices)
        }
        _ => Err(record_invalid()),
    }
}

fn room_bits(record: &PmsRecord) -> Result<RoomBits, BusinessError> {
    if record.kind != "room" {
        return Err(record_invalid());
    }
    object(&record.data)?;
    let active = record
        .data
        .get("active")
        .and_then(Value::as_bool)
        .ok_or_else(record_invalid)?;
    let cleanliness = text(&record.data, "cleanliness")?;
    if !matches!(cleanliness.as_str(), "dirty" | "clean" | "inspected") {
        return Err(record_invalid());
    }
    Ok(RoomBits {
        active,
        type_id: text(&record.data, "typeId")?,
        cleanliness,
        cleaning_cycle: opt_integer(&record.data, "cleaningCycle")?,
    })
}

fn account_bits(record: &PmsRecord) -> Result<AccountBits, BusinessError> {
    if record.kind != "guest_account" {
        return Err(record_invalid());
    }
    object(&record.data)?;
    let bits = AccountBits {
        state: text(&record.data, "state")?,
        due: integer(&record.data, "due")?,
        advance: integer(&record.data, "advance")?,
        advance_tax: opt_integer(&record.data, "advanceTax")?,
        deposit: integer(&record.data, "deposit")?,
        refund_reserved: opt_integer(&record.data, "refundReserved")?,
        deposit_refund_reserved: opt_integer(&record.data, "depositRefundReserved")?,
        invoice_id: opt_text(&record.data, "invoiceId"),
        reservation_id: opt_text(&record.data, "reservationId"),
    };
    let _ = bits.advance_tax;
    if !valid_money(bits.due)
        || !valid_money(bits.advance)
        || !valid_money(bits.deposit)
        || bits.refund_reserved < 0
        || bits.deposit_refund_reserved < 0
        || !matches!(bits.state.as_str(), "open" | "credit" | "closed")
    {
        return Err(record_invalid());
    }
    // `advanceTax` is validated when present; allocation itself is refused
    // before it is ever read for a posting.
    Ok(bits)
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PropertyConfig {
    #[serde(default)]
    tax_bps: i64,
    #[serde(default)]
    service_bps: i64,
    #[serde(default)]
    tax_inclusive: bool,
}

fn property_config(property: &PmsPropertyRow) -> Result<PropertyConfig, BusinessError> {
    let config: PropertyConfig =
        serde_json::from_str(&property.config_json).map_err(|_| record_invalid())?;
    if !(0..=10_000).contains(&config.tax_bps) || !(0..=10_000).contains(&config.service_bps) {
        return Err(record_invalid());
    }
    Ok(config)
}

fn require_approved_chart(property: &PmsPropertyRow) -> Result<(), BusinessError> {
    let value: Value = serde_json::from_str(&property.config_json).map_err(|_| record_invalid())?;
    let approved = value
        .get("approvedBy")
        .and_then(Value::as_str)
        .is_some_and(|value| !ecma_trim(value).is_empty());
    if !approved {
        return Err(conflict(
            "PMS_SETUP_REQUIRED",
            "Have Finance approve the chart of accounts first",
        ));
    }
    Ok(())
}

fn no_refund(account: &AccountBits, refunds: &[PmsRecord]) -> Result<(), BusinessError> {
    if account.refund_reserved > 0 || account.deposit_refund_reserved > 0 {
        return Err(conflict(
            "PMS_REFUND_PENDING",
            "Complete pending refunds first",
        ));
    }
    for refund in refunds {
        if refund.kind != "refund" {
            return Err(record_invalid());
        }
        object(&refund.data)?;
        let state = text(&refund.data, "state")?;
        if matches!(state.as_str(), "requested" | "approved") {
            return Err(conflict(
                "PMS_REFUND_PENDING",
                "Complete pending refunds first",
            ));
        }
    }
    Ok(())
}

/// Retained `dirty(room)` plus its departure-task supersede set.
fn dirty_room(
    room: &RoomBits,
    record: &PmsRecord,
    tasks: &[PmsRecord],
    stay_id: &str,
    business_date: &str,
    now: i64,
) -> Result<(PmsRecord, Vec<PmsRecord>, Option<PmsRecord>), BusinessError> {
    let cycle = room.cleaning_cycle + 1;
    let mut room = record.clone();
    object(&room.data)?;
    room.data["cleanliness"] = Value::String("dirty".to_owned());
    room.data["cleaningCycle"] = Value::from(cycle);
    room.data["dnd"] = Value::Bool(false);
    touch(&mut room, now);
    let mut superseded = Vec::new();
    for task in tasks {
        if task.kind != "task" {
            return Err(record_invalid());
        }
        let state = text(&task.data, "state")?;
        let kind = text(&task.data, "type")?;
        if !matches!(state.as_str(), "done" | "superseded") && kind != "maintenance" {
            let mut task = task.clone();
            task.data["state"] = Value::String("superseded".to_owned());
            touch(&mut task, now);
            superseded.push(task);
        }
    }
    let existing = tasks.iter().any(|task| {
        opt_text(&task.data, "roomId") == record.id
            && opt_text(&task.data, "type") == "departure"
            && opt_text(&task.data, "date") == business_date
            && opt_text(&task.data, "stayId") == stay_id
            && opt_integer(&task.data, "roomCycle").unwrap_or(0) == cycle
    });
    let departure = if existing {
        None
    } else {
        Some(PmsRecord {
            id: departure_task_id(stay_id, business_date, cycle),
            kind: "task".to_owned(),
            version: 1,
            updated_at: now,
            data: serde_json::json!({
                "roomCycle": cycle,
                "roomId": record.id.clone(),
                "type": "departure",
                "stayId": stay_id,
                "date": business_date,
                "assigneeId": "",
                "priority": "urgent",
                "state": "pending",
                "checklist": [
                    "Bathroom",
                    "Bed and linen",
                    "Floor and dust",
                    "Minibar",
                    "Equipment and safety"
                ],
                "checked": [],
                "notes": "",
                "completedBy": "",
                "inspectedBy": ""
            }),
        })
    };
    Ok((room, superseded, departure))
}

fn departure_task_id(stay: &str, business_date: &str, cycle: i64) -> String {
    let digest =
        Sha256::digest(format!("pms-departure-task:{stay}:{business_date}:{cycle}").as_bytes());
    format!("pms-task-{}", hex::encode(&digest[..16]))
}

fn created_entry_id(key: &CommandKey, property_id: &str, scope: &str) -> String {
    let digest = Sha256::digest(
        format!("pms-entry-create:{}:{property_id}:{scope}", key.as_str()).as_bytes(),
    );
    format!("pms-entry-{}", hex::encode(&digest[..16]))
}

struct EntryRecord<'a> {
    id: String,
    account_id: &'a str,
    business_date: &'a str,
    description: &'a str,
    totals: (i64, i64, i64, i64),
    stay_id: &'a str,
    source_key: &'a str,
    user_id: &'a str,
    now: i64,
}

fn entry_record(entry: EntryRecord<'_>) -> PmsRecord {
    let EntryRecord {
        id,
        account_id,
        business_date,
        description,
        totals,
        stay_id,
        source_key,
        user_id,
        now,
    } = entry;
    PmsRecord {
        id,
        kind: "entry".to_owned(),
        version: 1,
        updated_at: now,
        data: serde_json::json!({
            "guestAccountId": account_id,
            "stayId": stay_id,
            "date": business_date,
            "kind": "charge",
            "description": description,
            "net": totals.0,
            "service": totals.1,
            "tax": totals.2,
            "total": totals.3,
            "method": "",
            "reference": "",
            "sourceKey": source_key,
            "originalId": "",
            "shiftId": "",
            "actorId": user_id,
            "at": now,
        }),
    }
}

/// One retained `charge()` application against the loaded account facts.
/// Mirrors the retained guard order and the guest-account family refusals;
/// mutates the working account record/facts and appends the entry.
#[allow(clippy::too_many_arguments)]
fn apply_charge(
    key: &CommandKey,
    property: &PmsPropertyRow,
    account_record: &mut PmsRecord,
    account: &mut AccountBits,
    refunds: &[PmsRecord],
    description: String,
    totals: (i64, i64, i64, i64),
    stay_id: &str,
    source_key: &str,
    user_id: &str,
    now: i64,
    new_entries: &mut Vec<PmsRecord>,
) -> Result<(), BusinessError> {
    if !account.is_open() {
        return Err(conflict("PMS_GUEST_ACCOUNT_CLOSED", "The bill is closed"));
    }
    no_refund(account, refunds)?;
    if !account.invoice_id.is_empty() {
        return Err(conflict(
            "PMS_INVOICE_ISSUED",
            "An invoice has been issued. Add new items to a new bill",
        ));
    }
    if totals.3 == 0 {
        return Err(conflict(
            "PMS_ZERO_CHARGE",
            "The charge must be greater than zero",
        ));
    }
    let due_after = account
        .due
        .checked_add(totals.3)
        .filter(|value| valid_money(*value))
        .ok_or_else(record_invalid)?;
    // Retained `allocate()` would consume the advance here; that Finance
    // effect is refused instead of faking a settled balance.
    if account.advance_available() > 0 && due_after > 0 {
        return Err(payment_port_required());
    }
    require_approved_chart(property)?;
    let entry_id = created_entry_id(
        key,
        &property.id,
        &format!("{source_key}:{}", account_record.id),
    );
    account.due = due_after;
    account_record.data["due"] = Value::from(due_after);
    new_entries.push(entry_record(EntryRecord {
        id: entry_id,
        account_id: &account_record.id.clone(),
        business_date: &property.business_date,
        description: &description,
        totals,
        stay_id,
        source_key,
        user_id,
        now,
    }));
    Ok(())
}

/// Retained `postNights(stay, until)`: charge every stored night price
/// before `until` whose `night:{stay}:{date}` source entry is absent.
struct PostNights<'a> {
    key: &'a CommandKey,
    property: &'a PmsPropertyRow,
    facts: &'a PmsStayLifecycleFacts,
    stay_record: &'a PmsRecord,
    account_record: &'a mut PmsRecord,
    account: &'a mut AccountBits,
    until: &'a str,
    user_id: &'a str,
    now: i64,
    new_entries: &'a mut Vec<PmsRecord>,
}

fn post_nights(nights: PostNights<'_>) -> Result<(), BusinessError> {
    let PostNights {
        key,
        property,
        facts,
        stay_record,
        account_record,
        account,
        until,
        user_id,
        now,
        new_entries,
    } = nights;
    for price in stay_prices(stay_record)? {
        if price.date.as_str() >= until {
            continue;
        }
        let source_key = format!("night:{}:{}", stay_record.id, price.date);
        let prior =
            facts.entries.iter().any(|entry| {
                entry.kind == "entry" && opt_text(&entry.data, "sourceKey") == source_key
            }) || new_entries
                .iter()
                .any(|entry| opt_text(&entry.data, "sourceKey") == source_key);
        if prior {
            continue;
        }
        apply_charge(
            key,
            property,
            account_record,
            account,
            &facts.refunds,
            format!("Room charge {}", price.date),
            (price.net, price.service, price.tax, price.total),
            &stay_record.id,
            &source_key,
            user_id,
            now,
            new_entries,
        )?;
    }
    Ok(())
}

fn checkout_until(business_date: &str, arrival: &str) -> Result<String, BusinessError> {
    if business_date == arrival {
        let days = parse_date(business_date).ok_or_else(record_invalid)?;
        Ok(format_date(days + 1))
    } else {
        Ok(business_date.to_owned())
    }
}

fn terminal(state: &str) -> bool {
    !matches!(state, "reserved" | "in_house")
}

fn sibling_state(
    record: &PmsRecord,
    replacement: Option<(&str, &str)>,
) -> Result<String, BusinessError> {
    if record.kind != "stay" {
        return Err(record_invalid());
    }
    if let Some((id, state)) = replacement
        && record.id == id
    {
        return Ok(state.to_owned());
    }
    text(&record.data, "state")
}

fn push_history(
    record: &mut PmsRecord,
    operation: PmsStayLifecycleOperation,
    user_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    object(&record.data)?;
    let mut history = match record.data.get("history") {
        Some(Value::Array(values)) => values.clone(),
        Some(_) => return Err(record_invalid()),
        None => Vec::new(),
    };
    history.push(serde_json::json!({
        "at": now,
        "actor": user_id,
        "action": operation.history_action(),
    }));
    record.data["history"] = Value::Array(history);
    Ok(())
}

fn base_plan(property: &PmsPropertyRow, result_id: String) -> PmsStayLifecyclePlan {
    let property_version = property.version + 1;
    PmsStayLifecyclePlan {
        stay: None,
        sibling_stays: Vec::new(),
        reservation: None,
        account: None,
        new_entries: Vec::new(),
        room: None,
        superseded_tasks: Vec::new(),
        departure_task: None,
        property_version,
        result: PmsStayLifecycleResult {
            id: result_id,
            property_id: property.id.clone(),
            version: property_version,
        },
    }
}

/// Plan one retained stay-lifecycle command. The property row is already
/// locked and `command.expected_version` must match it. Every stored fact is
/// validated before any row is written, so malformed owner data fails
/// closed instead of inventing availability or balances.
pub fn plan_stay_lifecycle(
    actor: &PmsStayLifecycleActor,
    key: &CommandKey,
    facts: &PmsStayLifecycleFacts,
    command: &PmsStayLifecycleCommand,
    now: i64,
) -> Result<PmsStayLifecyclePlan, BusinessError> {
    command.validate()?;
    let property = facts.property.as_ref().ok_or_else(record_not_found)?;
    if property.id != command.property_id
        || property.company_id != actor.board.company_id
        || actor
            .board
            .branch_id
            .as_ref()
            .is_some_and(|branch| branch != &property.branch_id)
        || property.business_date.chars().count() != 10
        || parse_date(&property.business_date).is_none()
        || property.version < 1
    {
        return Err(not_found());
    }
    if property.version != command.expected_version {
        return Err(version_conflict());
    }
    match property.state.as_str() {
        "open" => {}
        "closing" => {
            return Err(conflict(
                "PMS_DAY_CLOSING",
                "Day close is in progress. Please wait for it to finish.",
            ));
        }
        "setup" => {
            return Err(conflict(
                "PMS_SETUP_REQUIRED",
                "Review readiness and open the hotel first.",
            ));
        }
        _ => return Err(record_invalid()),
    }
    if facts.stays.len() > MAX_STAYS
        || facts.availability_stays.len() > MAX_STAYS
        || facts.blocks.len() > MAX_BLOCKS
        || facts.tasks.len() > MAX_TASKS
        || facts.entries.len() > MAX_ENTRIES
        || facts.refunds.len() > MAX_REFUNDS
    {
        return Err(read_limit(
            "The hotel has more stay facts than this command can read.",
        ));
    }
    match &command.input {
        PmsStayLifecycleInput::ReservationNoShow(input) => {
            plan_reservation_no_show(actor, facts, property, input, now)
        }
        PmsStayLifecycleInput::StayCancel(input) | PmsStayLifecycleInput::StayNoShow(input) => {
            plan_stay_void(actor, facts, property, command.operation(), input, now)
        }
        PmsStayLifecycleInput::StayGuest(input) => plan_stay_guest(facts, property, input, now),
        PmsStayLifecycleInput::StayRouteGuestAccount(input) => {
            plan_stay_route(facts, property, input, now)
        }
        PmsStayLifecycleInput::StayCheckIn(input) => {
            plan_check_in(actor, facts, property, input, now)
        }
        PmsStayLifecycleInput::StayPreviewCheckout(input) => {
            plan_preview(actor, key, facts, property, input, now)
        }
        PmsStayLifecycleInput::StayCheckOut(input) => {
            plan_check_out(actor, key, facts, property, input, now)
        }
    }
}

fn target_stay<'a>(
    facts: &'a PmsStayLifecycleFacts,
    stay_id: &str,
    expected: Option<i64>,
) -> Result<(&'a PmsRecord, StayBits), BusinessError> {
    let stay = facts
        .stay
        .as_ref()
        .filter(|stay| stay.id == stay_id)
        .ok_or_else(record_not_found)?;
    check_expected(stay, expected)?;
    Ok((stay, stay_bits(stay)?))
}

fn parent_reservation(
    facts: &PmsStayLifecycleFacts,
) -> Result<&PmsRecord, BusinessError> {
    let reservation = facts.reservation.as_ref().ok_or_else(record_not_found)?;
    if reservation.kind != "reservation" {
        return Err(record_invalid());
    }
    object(&reservation.data)?;
    Ok(reservation)
}

fn fee_refused() -> BusinessError {
    conflict(
        "PMS_FEE_ACCOUNT_REQUIRED",
        "Finance must approve separate cancellation and no-show fee accounting",
    )
}

fn plan_reservation_no_show(
    actor: &PmsStayLifecycleActor,
    facts: &PmsStayLifecycleFacts,
    property: &PmsPropertyRow,
    input: &PmsStayVoidInput,
    now: i64,
) -> Result<PmsStayLifecyclePlan, BusinessError> {
    let mut reservation = parent_reservation(facts)?.clone();
    if reservation.id != input.id {
        return Err(record_not_found());
    }
    check_expected(&reservation, input.expected_version)?;
    if text(&reservation.data, "state")? != "confirmed" {
        return Err(conflict(
            "PMS_RESERVATION_CLOSED",
            "Booking is not confirmed",
        ));
    }
    let mut stays = Vec::new();
    for stay in &facts.stays {
        let bits = stay_bits(stay)?;
        if bits.reservation_id != reservation.id {
            return Err(record_invalid());
        }
        if bits.state != "reserved" {
            return Err(conflict(
                "PMS_ALREADY_CHECKED_IN",
                "Handle the checked-in stay first",
            ));
        }
        if bits.arrival > property.business_date {
            return Err(conflict("PMS_TOO_EARLY", "The stay date has not arrived"));
        }
        let mut stay = stay.clone();
        object(&stay.data)?;
        stay.data["state"] = Value::String("no_show".to_owned());
        touch(&mut stay, now);
        stays.push(stay);
    }
    if input.fee > 0 {
        return Err(fee_refused());
    }
    let notes = opt_text(&reservation.data, "notes");
    reservation.data["notes"] = Value::String(format!("{notes}\n{}", input.reason));
    reservation.data["state"] = Value::String("no_show".to_owned());
    push_history(
        &mut reservation,
        PmsStayLifecycleOperation::ReservationNoShow,
        &actor.board.user_id,
        now,
    )?;
    touch(&mut reservation, now);
    let mut plan = base_plan(property, reservation.id.clone());
    plan.reservation = Some(reservation);
    // Sibling stays ride in `stays` via the plan stay slot reuse below: the
    // adapter persists every updated stay of a void/no-show plan.
    plan.sibling_stays = stays;
    Ok(plan)
}

fn plan_stay_void(
    _actor: &PmsStayLifecycleActor,
    facts: &PmsStayLifecycleFacts,
    property: &PmsPropertyRow,
    operation: PmsStayLifecycleOperation,
    input: &PmsStayVoidInput,
    now: i64,
) -> Result<PmsStayLifecyclePlan, BusinessError> {
    let (stay_record, bits) = target_stay(facts, &input.id, input.expected_version)?;
    if bits.state != "reserved" {
        return Err(conflict(
            "PMS_ALREADY_CHECKED_IN",
            "Only rooms that have not checked in can be cancelled",
        ));
    }
    let new_state = if operation == PmsStayLifecycleOperation::StayNoShow {
        "no_show"
    } else {
        "cancelled"
    };
    if operation == PmsStayLifecycleOperation::StayNoShow && bits.arrival > property.business_date {
        return Err(conflict("PMS_TOO_EARLY", "The stay date has not arrived"));
    }
    if input.fee > 0 {
        return Err(fee_refused());
    }
    let mut stay = stay_record.clone();
    stay.data["state"] = Value::String(new_state.to_owned());
    touch(&mut stay, now);
    let reservation = parent_reservation(facts)?.clone();
    if reservation.id != bits.reservation_id {
        return Err(record_not_found());
    }
    let mut plan = base_plan(property, stay.id.clone());
    plan.stay = Some(stay);
    let mut all_terminal = true;
    let mut any_checked_out = false;
    if facts.stays.is_empty() {
        return Err(record_invalid());
    }
    for sibling in &facts.stays {
        let state = sibling_state(sibling, Some((&input.id, new_state)))?;
        if !terminal(&state) {
            all_terminal = false;
        }
        if state == "checked_out" {
            any_checked_out = true;
        }
    }
    if all_terminal {
        let mut reservation = reservation;
        let state = if any_checked_out {
            "completed"
        } else {
            new_state
        };
        reservation.data["state"] = Value::String(state.to_owned());
        touch(&mut reservation, now);
        plan.reservation = Some(reservation);
    }
    Ok(plan)
}

fn plan_stay_guest(
    facts: &PmsStayLifecycleFacts,
    property: &PmsPropertyRow,
    input: &PmsStayGuestInput,
    now: i64,
) -> Result<PmsStayLifecyclePlan, BusinessError> {
    let (stay_record, bits) = target_stay(facts, &input.stay_id, None)?;
    let guest = facts
        .guest
        .as_ref()
        .filter(|guest| guest.id == input.guest_id && guest.kind == "guest")
        .ok_or_else(record_not_found)?;
    object(&guest.data)?;
    if !matches!(bits.state.as_str(), "reserved" | "in_house") {
        return Err(conflict("PMS_STAY_CLOSED", "The stay is closed"));
    }
    let mut stay = stay_record.clone();
    stay.data["guestId"] = Value::String(input.guest_id.clone());
    touch(&mut stay, now);
    let mut plan = base_plan(property, stay.id.clone());
    plan.stay = Some(stay);
    Ok(plan)
}

fn plan_stay_route(
    facts: &PmsStayLifecycleFacts,
    property: &PmsPropertyRow,
    input: &PmsStayRouteInput,
    now: i64,
) -> Result<PmsStayLifecyclePlan, BusinessError> {
    let (stay_record, bits) = target_stay(facts, &input.stay_id, None)?;
    let account_record = facts
        .account
        .as_ref()
        .filter(|account| account.id == input.guest_account_id)
        .ok_or_else(record_not_found)?;
    let account = account_bits(account_record)?;
    if !account.is_open() {
        return Err(conflict("PMS_GUEST_ACCOUNT_CLOSED", "The bill is closed"));
    }
    if !matches!(bits.state.as_str(), "reserved" | "in_house")
        || bits.reservation_id != account.reservation_id
        || !account.invoice_id.is_empty()
    {
        return Err(conflict(
            "PMS_ROUTING_INVALID",
            "Select an open bill in the same booking",
        ));
    }
    let mut stay = stay_record.clone();
    stay.data["guestAccountId"] = Value::String(input.guest_account_id.clone());
    touch(&mut stay, now);
    let mut plan = base_plan(property, stay.id.clone());
    plan.stay = Some(stay);
    Ok(plan)
}

/// Retained `checkRoom` for the stay's assigned room.
fn check_room(
    facts: &PmsStayLifecycleFacts,
    stay_id: &str,
    type_id: &str,
    from: &str,
    to: &str,
    clean: bool,
) -> Result<(), BusinessError> {
    let room_record = facts.room.as_ref().ok_or_else(record_not_found)?;
    let room = room_bits(room_record)?;
    let room_id = room_record.id.clone();
    if !room.active || room.type_id != type_id {
        return Err(conflict(
            "PMS_ROOM_TYPE",
            "Room type does not match or the room is inactive.",
        ));
    }
    for block in &facts.blocks {
        if block.kind != "block" {
            return Err(record_invalid());
        }
        let kind = text(&block.data, "kind")?;
        let state = text(&block.data, "state")?;
        let block_room = opt_text(&block.data, "roomId");
        let block_from = text(&block.data, "from")?;
        if block_from.chars().count() != 10 || parse_date(&block_from).is_none() {
            return Err(record_invalid());
        }
        if kind == "maintenance"
            && state == "active"
            && block_room == room_id
            && block_from.as_str() < to
        {
            return Err(conflict("PMS_ROOM_BLOCKED", "Room is under maintenance."));
        }
    }
    for other in &facts.availability_stays {
        if other.id == stay_id {
            continue;
        }
        let other_bits = stay_bits(other)?;
        if !matches!(other_bits.state.as_str(), "reserved" | "in_house") {
            continue;
        }
        for segment in other_bits.segments {
            if segment.room_id == room_id
                && segment.from.as_str() < to
                && segment.to.as_str() > from
            {
                return Err(conflict(
                    "PMS_ROOM_OVERLAP",
                    "This room is assigned to another stay.",
                ));
            }
        }
        if clean && other_bits.state == "in_house" && other_bits.room_id == room_id {
            return Err(conflict(
                "PMS_ROOM_NOT_READY",
                "Room has not passed inspection or has a guest.",
            ));
        }
    }
    if clean && room.cleanliness != "inspected" {
        return Err(conflict(
            "PMS_ROOM_NOT_READY",
            "Room has not passed inspection or has a guest.",
        ));
    }
    Ok(())
}

fn plan_check_in(
    _actor: &PmsStayLifecycleActor,
    facts: &PmsStayLifecycleFacts,
    property: &PmsPropertyRow,
    input: &PmsStayRefInput,
    now: i64,
) -> Result<PmsStayLifecyclePlan, BusinessError> {
    let (stay_record, bits) = target_stay(facts, &input.stay_id, None)?;
    let reservation = parent_reservation(facts)?;
    if reservation.id != bits.reservation_id {
        return Err(record_not_found());
    }
    if text(&reservation.data, "state")? != "confirmed" {
        return Err(conflict(
            "PMS_PAYMENT_PENDING",
            "Confirm the reservation payment before check-in",
        ));
    }
    if bits.state != "reserved" || bits.arrival != property.business_date {
        return Err(conflict(
            "PMS_ARRIVAL_DATE",
            "Check-in is allowed on the stay date according to the business date",
        ));
    }
    if bits.room_id.is_empty() {
        return Err(record_not_found());
    }
    let type_id = text(&stay_record.data, "typeId")?;
    check_room(
        facts,
        &input.stay_id,
        &type_id,
        &bits.arrival.clone(),
        &bits.departure.clone(),
        true,
    )?;
    let mut stay = stay_record.clone();
    stay.data["state"] = Value::String("in_house".to_owned());
    stay.data["checkedInAt"] = Value::from(now);
    touch(&mut stay, now);
    let mut plan = base_plan(property, stay.id.clone());
    plan.stay = Some(stay);
    Ok(plan)
}

fn open_account(facts: &PmsStayLifecycleFacts) -> Result<(PmsRecord, AccountBits), BusinessError> {
    let record = facts.account.clone().ok_or_else(record_not_found)?;
    let account = account_bits(&record)?;
    if !account.is_open() {
        return Err(conflict("PMS_GUEST_ACCOUNT_CLOSED", "The bill is closed"));
    }
    Ok((record, account))
}

fn plan_preview(
    actor: &PmsStayLifecycleActor,
    key: &CommandKey,
    facts: &PmsStayLifecycleFacts,
    property: &PmsPropertyRow,
    input: &PmsStayRefInput,
    now: i64,
) -> Result<PmsStayLifecyclePlan, BusinessError> {
    let (stay_record, bits) = target_stay(facts, &input.stay_id, None)?;
    if bits.state != "in_house" {
        return Err(conflict("PMS_NOT_IN_HOUSE", "Check in first"));
    }
    let (mut account_record, mut account) = open_account(facts)?;
    if account_record.id != bits.guest_account_id {
        return Err(record_not_found());
    }
    let until = checkout_until(&property.business_date, &bits.arrival)?;
    let mut plan = base_plan(property, stay_record.id.clone());
    post_nights(PostNights {
        key,
        property,
        facts,
        stay_record,
        account_record: &mut account_record,
        account: &mut account,
        until: &until,
        user_id: &actor.board.user_id,
        now,
        new_entries: &mut plan.new_entries,
    })?;
    if !plan.new_entries.is_empty() {
        touch(&mut account_record, now);
        plan.account = Some(account_record);
    }
    Ok(plan)
}

fn plan_check_out(
    actor: &PmsStayLifecycleActor,
    key: &CommandKey,
    facts: &PmsStayLifecycleFacts,
    property: &PmsPropertyRow,
    input: &PmsStayCheckOutInput,
    now: i64,
) -> Result<PmsStayLifecyclePlan, BusinessError> {
    let (stay_record, bits) = target_stay(facts, &input.stay_id, None)?;
    if bits.state != "in_house" {
        return Err(conflict("PMS_NOT_IN_HOUSE", "Check in first"));
    }
    let (mut account_record, mut account) = open_account(facts)?;
    if account_record.id != bits.guest_account_id {
        return Err(record_not_found());
    }
    let until = checkout_until(&property.business_date, &bits.arrival)?;
    let mut plan = base_plan(property, stay_record.id.clone());
    post_nights(PostNights {
        key,
        property,
        facts,
        stay_record,
        account_record: &mut account_record,
        account: &mut account,
        until: &until,
        user_id: &actor.board.user_id,
        now,
        new_entries: &mut plan.new_entries,
    })?;
    if input.late_fee > 0 {
        let config = property_config(property)?;
        let totals = price_amounts(
            input.late_fee,
            config.tax_bps,
            config.service_bps,
            config.tax_inclusive,
        )?;
        apply_charge(
            key,
            property,
            &mut account_record,
            &mut account,
            &facts.refunds,
            format!("Late checkout {}", input.reason),
            totals,
            "",
            "",
            &actor.board.user_id,
            now,
            &mut plan.new_entries,
        )?;
    }
    if account.due != 0 && account.state != "credit" {
        return Err(conflict(
            "PMS_BALANCE_DUE",
            "Settle the balance or approve credit before checkout",
        ));
    }
    if account.state == "credit" {
        return Err(credit_requires_finance());
    }
    // The retained checkout re-reads the account as open after posting;
    // the working facts already carry the posted due.
    if account.advance != 0 || account.deposit != 0 {
        return Err(conflict(
            "PMS_DEPOSIT_REMAINS",
            "Refund or allocate the remaining balance before checkout",
        ));
    }
    if !plan.new_entries.is_empty() {
        touch(&mut account_record, now);
    }
    plan.account = Some(account_record);
    let mut stay = stay_record.clone();
    stay.data["state"] = Value::String("checked_out".to_owned());
    stay.data["departure"] = Value::String(until.clone());
    stay.data["checkedOutAt"] = Value::from(now);
    let segments: Vec<Value> = bits
        .segments
        .iter()
        .map(|segment| {
            serde_json::json!({
                "roomId": segment.room_id,
                "from": segment.from,
                "to": if segment.to > until { until.clone() } else { segment.to.clone() },
            })
        })
        .collect();
    if segments.len() > MAX_SEGMENTS {
        return Err(record_invalid());
    }
    stay.data["segments"] = Value::Array(segments);
    touch(&mut stay, now);
    plan.stay = Some(stay);
    if bits.room_id.is_empty() {
        return Err(record_not_found());
    }
    let room_record = facts.room.as_ref().ok_or_else(record_not_found)?;
    if room_record.id != bits.room_id {
        return Err(record_not_found());
    }
    let room = room_bits(room_record)?;
    let (dirty, superseded, departure) = dirty_room(
        &room,
        room_record,
        &facts.tasks,
        &input.stay_id,
        &property.business_date,
        now,
    )?;
    plan.room = Some(dirty);
    plan.superseded_tasks = superseded;
    plan.departure_task = departure;
    let reservation = parent_reservation(facts)?.clone();
    if reservation.id != bits.reservation_id {
        return Err(record_not_found());
    }
    let mut all_terminal = true;
    for sibling in &facts.stays {
        let state = sibling_state(sibling, Some((&input.stay_id, "checked_out")))?;
        if !terminal(&state) {
            all_terminal = false;
        }
    }
    if all_terminal {
        let mut reservation = reservation;
        reservation.data["state"] = Value::String("completed".to_owned());
        touch(&mut reservation, now);
        plan.reservation = Some(reservation);
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::room_board::PmsBoardActor;

    const NOW: i64 = 1_700_000_000_000;

    fn actor() -> PmsStayLifecycleActor {
        PmsStayLifecycleActor {
            board: PmsBoardActor {
                user_id: "user-1".to_owned(),
                company_id: "comp-1".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                department_id: None,
                permissions: vec![
                    "pms.read".to_owned(),
                    "pms.reservations".to_owned(),
                    "pms.frontdesk".to_owned(),
                ],
                modules: vec!["pms".to_owned()],
                expires_at: NOW + 60_000,
            },
            assignment_id: "asg-1".to_owned(),
            role: "frontdesk".to_owned(),
            revision: 1,
            assignment_version: 1,
        }
    }

    fn property() -> PmsPropertyRow {
        PmsPropertyRow {
            id: "prop-1".to_owned(),
            company_id: "comp-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            name: "Hotel".to_owned(),
            business_date: "2026-12-15".to_owned(),
            state: "open".to_owned(),
            config_json: r#"{"approvedBy":"fin-1","taxBps":1000,"serviceBps":500}"#.to_owned(),
            version: 7,
        }
    }

    fn record(id: &str, kind: &str, data: Value) -> PmsRecord {
        PmsRecord {
            id: id.to_owned(),
            kind: kind.to_owned(),
            version: 3,
            updated_at: NOW,
            data,
        }
    }

    fn stay(state: &str) -> PmsRecord {
        record(
            "stay-1",
            "stay",
            serde_json::json!({
                "state": state,
                "typeId": "type-1",
                "roomId": "room-1",
                "arrival": "2026-12-15",
                "departure": "2026-12-17",
                "reservationId": "res-1",
                "guestAccountId": "acct-1",
                "guestId": "guest-1",
                "rateId": "rate-1",
                "adults": 2,
                "childAges": [],
                "segments": [{"roomId": "room-1", "from": "2026-12-15", "to": "2026-12-17"}],
                "prices": [
                    {"date": "2026-12-15", "net": 1000, "service": 50, "tax": 105, "total": 1155},
                    {"date": "2026-12-16", "net": 1000, "service": 50, "tax": 105, "total": 1155}
                ]
            }),
        )
    }

    fn reservation(state: &str) -> PmsRecord {
        record(
            "res-1",
            "reservation",
            serde_json::json!({"state": state, "notes": "note", "guestId": "guest-1"}),
        )
    }

    fn account(due: i64, advance: i64, deposit: i64) -> PmsRecord {
        record(
            "acct-1",
            "guest_account",
            serde_json::json!({
                "state": "open", "due": due, "advance": advance, "advanceTax": 0,
                "deposit": deposit, "reservationId": "res-1", "guestId": "guest-1",
                "name": "Bill", "partyId": ""
            }),
        )
    }

    fn room(cleanliness: &str) -> PmsRecord {
        record(
            "room-1",
            "room",
            serde_json::json!({
                "active": true, "typeId": "type-1", "cleanliness": cleanliness,
                "cleaningCycle": 2, "dnd": false
            }),
        )
    }

    fn key() -> CommandKey {
        CommandKey::new("key-0001").unwrap()
    }

    fn command(input: PmsStayLifecycleInput) -> PmsStayLifecycleCommand {
        PmsStayLifecycleCommand {
            operation: input.operation(),
            property_id: "prop-1".to_owned(),
            expected_version: 7,
            expected_stay_version: None,
            input,
        }
    }

    fn void_input(id: &str, fee: i64) -> PmsStayVoidInput {
        PmsStayVoidInput {
            id: id.to_owned(),
            reason: "guest cancelled".to_owned(),
            fee,
            expected_version: None,
        }
    }

    #[test]
    fn check_in_requires_confirmed_reservation_and_inspected_room() {
        let cmd = command(PmsStayLifecycleInput::StayCheckIn(PmsStayRefInput {
            stay_id: "stay-1".to_owned(),
        }));
        let mut facts = PmsStayLifecycleFacts {
            property: Some(property()),
            stay: Some(stay("reserved")),
            reservation: Some(reservation("confirmed")),
            room: Some(room("inspected")),
            stays: vec![stay("reserved")],
            availability_stays: vec![stay("reserved")],
            ..Default::default()
        };
        let plan = plan_stay_lifecycle(&actor(), &key(), &facts, &cmd, NOW).unwrap();
        assert_eq!(
            plan.stay.unwrap().data["state"],
            serde_json::json!("in_house")
        );
        facts.room = Some(room("dirty"));
        let err = plan_stay_lifecycle(&actor(), &key(), &facts, &cmd, NOW).unwrap_err();
        assert_eq!(err.code, "PMS_ROOM_NOT_READY");
        facts.room = Some(room("inspected"));
        facts.reservation = Some(reservation("payment_pending"));
        let err = plan_stay_lifecycle(&actor(), &key(), &facts, &cmd, NOW).unwrap_err();
        assert_eq!(err.code, "PMS_PAYMENT_PENDING");
    }

    #[test]
    fn stay_cancel_voids_and_completes_parent_and_refuses_fee() {
        let cmd = command(PmsStayLifecycleInput::StayCancel(void_input("stay-1", 0)));
        let facts = PmsStayLifecycleFacts {
            property: Some(property()),
            stay: Some(stay("reserved")),
            reservation: Some(reservation("confirmed")),
            stays: vec![stay("reserved")],
            ..Default::default()
        };
        let plan = plan_stay_lifecycle(&actor(), &key(), &facts, &cmd, NOW).unwrap();
        assert_eq!(
            plan.stay.unwrap().data["state"],
            serde_json::json!("cancelled")
        );
        assert_eq!(
            plan.reservation.unwrap().data["state"],
            serde_json::json!("cancelled")
        );
        let fee_cmd = command(PmsStayLifecycleInput::StayCancel(void_input("stay-1", 500)));
        let err = plan_stay_lifecycle(&actor(), &key(), &facts, &fee_cmd, NOW).unwrap_err();
        assert_eq!(err.code, "PMS_FEE_ACCOUNT_REQUIRED");
        let in_house = PmsStayLifecycleFacts {
            stay: Some(stay("in_house")),
            ..facts.clone()
        };
        let err = plan_stay_lifecycle(&actor(), &key(), &in_house, &cmd, NOW).unwrap_err();
        assert_eq!(err.code, "PMS_ALREADY_CHECKED_IN");
    }

    #[test]
    fn reservation_no_show_voids_every_stay() {
        let cmd = command(PmsStayLifecycleInput::ReservationNoShow(void_input(
            "res-1", 0,
        )));
        let facts = PmsStayLifecycleFacts {
            property: Some(property()),
            reservation: Some(reservation("confirmed")),
            stays: vec![stay("reserved")],
            ..Default::default()
        };
        let plan = plan_stay_lifecycle(&actor(), &key(), &facts, &cmd, NOW).unwrap();
        assert_eq!(plan.sibling_stays.len(), 1);
        assert_eq!(
            plan.sibling_stays[0].data["state"],
            serde_json::json!("no_show")
        );
        assert_eq!(
            plan.reservation.unwrap().data["state"],
            serde_json::json!("no_show")
        );
    }

    #[test]
    fn checkout_posts_nights_then_refuses_balance_and_advance() {
        let cmd = command(PmsStayLifecycleInput::StayCheckOut(PmsStayCheckOutInput {
            stay_id: "stay-1".to_owned(),
            late_fee: 0,
            reason: String::new(),
        }));
        let facts = PmsStayLifecycleFacts {
            property: Some(property()),
            stay: Some(stay("in_house")),
            reservation: Some(reservation("confirmed")),
            account: Some(account(0, 0, 0)),
            room: Some(room("inspected")),
            stays: vec![stay("in_house")],
            ..Default::default()
        };
        // Same-day arrival: until is next day, so the arrival night posts
        // and leaves a balance due.
        let err = plan_stay_lifecycle(&actor(), &key(), &facts, &cmd, NOW).unwrap_err();
        assert_eq!(err.code, "PMS_BALANCE_DUE");
        let advance = PmsStayLifecycleFacts {
            account: Some(account(0, 5_000, 0)),
            ..facts.clone()
        };
        let err = plan_stay_lifecycle(&actor(), &key(), &advance, &cmd, NOW).unwrap_err();
        assert_eq!(err.code, "PMS_GUEST_PAYMENT_PORT_REQUIRED");
        // A pre-posted night entry is deduped by source key.
        let mut entry = record(
            "entry-1",
            "entry",
            serde_json::json!({
                "guestAccountId": "acct-1", "stayId": "stay-1", "kind": "charge",
                "sourceKey": "night:stay-1:2026-12-15", "total": 1155
            }),
        );
        entry.version = 1;
        let posted = PmsStayLifecycleFacts {
            account: Some(account(1155, 0, 0)),
            entries: vec![entry],
            ..facts.clone()
        };
        let err = plan_stay_lifecycle(&actor(), &key(), &posted, &cmd, NOW).unwrap_err();
        assert_eq!(err.code, "PMS_BALANCE_DUE");
    }

    #[test]
    fn preview_posts_nights_without_closing_stay() {
        let cmd = command(PmsStayLifecycleInput::StayPreviewCheckout(
            PmsStayRefInput {
                stay_id: "stay-1".to_owned(),
            },
        ));
        let facts = PmsStayLifecycleFacts {
            property: Some(property()),
            stay: Some(stay("in_house")),
            reservation: Some(reservation("confirmed")),
            account: Some(account(0, 0, 0)),
            stays: vec![stay("in_house")],
            ..Default::default()
        };
        let plan = plan_stay_lifecycle(&actor(), &key(), &facts, &cmd, NOW).unwrap();
        assert_eq!(plan.new_entries.len(), 1);
        assert_eq!(
            plan.new_entries[0].data["sourceKey"],
            serde_json::json!("night:stay-1:2026-12-15")
        );
        assert!(plan.stay.is_none());
        assert_eq!(plan.account.unwrap().data["due"], serde_json::json!(1155));
    }

    #[test]
    fn guest_and_route_reassign_within_booking() {
        let guest_cmd = command(PmsStayLifecycleInput::StayGuest(PmsStayGuestInput {
            stay_id: "stay-1".to_owned(),
            guest_id: "guest-2".to_owned(),
        }));
        let facts = PmsStayLifecycleFacts {
            property: Some(property()),
            stay: Some(stay("reserved")),
            guest: Some(record(
                "guest-2",
                "guest",
                serde_json::json!({"name": "Two"}),
            )),
            stays: vec![stay("reserved")],
            ..Default::default()
        };
        let plan = plan_stay_lifecycle(&actor(), &key(), &facts, &guest_cmd, NOW).unwrap();
        assert_eq!(
            plan.stay.unwrap().data["guestId"],
            serde_json::json!("guest-2")
        );
        let route_cmd = command(PmsStayLifecycleInput::StayRouteGuestAccount(
            PmsStayRouteInput {
                stay_id: "stay-1".to_owned(),
                guest_account_id: "acct-1".to_owned(),
            },
        ));
        let routed = PmsStayLifecycleFacts {
            account: Some(account(0, 0, 0)),
            ..facts.clone()
        };
        let plan = plan_stay_lifecycle(&actor(), &key(), &routed, &route_cmd, NOW).unwrap();
        assert_eq!(
            plan.stay.unwrap().data["guestAccountId"],
            serde_json::json!("acct-1")
        );
    }

    #[test]
    fn operation_parse_and_permission_mirror_registry() {
        for (value, permission) in [
            ("reservation.no_show", "pms.reservations"),
            ("stay.cancel", "pms.frontdesk"),
            ("stay.no_show", "pms.frontdesk"),
            ("stay.guest", "pms.frontdesk"),
            ("stay.route_guest_account", "pms.frontdesk"),
            ("stay.check_in", "pms.frontdesk"),
            ("stay.check_out", "pms.frontdesk"),
            ("stay.preview_checkout", "pms.frontdesk"),
        ] {
            let op = PmsStayLifecycleOperation::parse(value).unwrap();
            assert_eq!(op.as_str(), value);
            assert_eq!(op.permission(), permission);
            assert_eq!(
                crate::domain::pms_workspace_command::permission(value),
                permission
            );
        }
        assert!(PmsStayLifecycleOperation::parse("stay.upgrade").is_none());
        assert!(PmsStayLifecycleOperation::parse("stay.change_dates").is_none());
    }
}
