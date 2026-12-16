//! PMS property configuration commands.
//!
//! These rules are the retained property/accounting/booking configuration
//! transitions (`modules/pms/ui/src/lib/pms-engine.ts` cases over the
//! property `config` document, plus the `property.create` branch in
//! `modules/pms/server/src/application/pms.ts`) reduced to owner facts:
//! the property row (including `configJson`), bounded readiness facts,
//! and for `booking.save` the named rate/room-type records. Finance
//! chart/account validation, the accounting bootstrap account creation,
//! party/product references and the booking publish gates stay behind
//! the application ports in `application/property.rs`; this module
//! executes no cross-owner read. A command result is a property receipt
//! version, never a permission proof.
use super::pms_workspace_command::permission;
use super::room_board::{
    PmsBoardActor, PmsPropertyRow, PmsRecord, cp_len, ecma_trim, not_found, parse_date,
    record_not_found,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Retained `idField` limit (never trimmed).
pub const MAX_ID: usize = 128;
/// Retained `textField` limit (trimmed).
pub const MAX_TEXT: usize = 2_000;
/// Retained `property.create` name limit (trimmed, create-only schema).
pub const MAX_CREATE_NAME: usize = 200;
/// Retained booking contact email limit.
pub const MAX_EMAIL: usize = 254;
/// Owner bound on bootstrap account override pairs. The retained record
/// is unbounded here; the Finance port rejects unknown categories.
pub const MAX_BOOTSTRAP_ACCOUNTS: usize = 32;
/// Retained `pmsAccountKeys` in declaration order.
pub const ACCOUNT_KEYS: [&str; 14] = [
    "cash",
    "bank",
    "edc",
    "receivable",
    "advance",
    "deposit",
    "revenue",
    "service",
    "tax",
    "prepaidTax",
    "inventory",
    "consumption",
    "commission",
    "cashDifference",
];

/// The retained property configuration command family.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsPropertyOperation {
    PropertyCreate,
    PropertySave,
    PropertyEnable,
    AccountingSave,
    AccountingApprove,
    AccountingBootstrap,
    BookingSave,
    BookingRetryEmail,
    BookingFeesPrepare,
    BookingFeesApprove,
    OnlineAccountingPrepare,
    OnlineAccountingApprove,
}

impl PmsPropertyOperation {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "property.create" => Some(Self::PropertyCreate),
            "property.save" => Some(Self::PropertySave),
            "property.enable" => Some(Self::PropertyEnable),
            "accounting.save" => Some(Self::AccountingSave),
            "accounting.approve" => Some(Self::AccountingApprove),
            "accounting.bootstrap" => Some(Self::AccountingBootstrap),
            "booking.save" => Some(Self::BookingSave),
            "booking.retry_email" => Some(Self::BookingRetryEmail),
            "booking_fees.prepare" => Some(Self::BookingFeesPrepare),
            "booking_fees.approve" => Some(Self::BookingFeesApprove),
            "online_accounting.prepare" => Some(Self::OnlineAccountingPrepare),
            "online_accounting.approve" => Some(Self::OnlineAccountingApprove),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PropertyCreate => "property.create",
            Self::PropertySave => "property.save",
            Self::PropertyEnable => "property.enable",
            Self::AccountingSave => "accounting.save",
            Self::AccountingApprove => "accounting.approve",
            Self::AccountingBootstrap => "accounting.bootstrap",
            Self::BookingSave => "booking.save",
            Self::BookingRetryEmail => "booking.retry_email",
            Self::BookingFeesPrepare => "booking_fees.prepare",
            Self::BookingFeesApprove => "booking_fees.approve",
            Self::OnlineAccountingPrepare => "online_accounting.prepare",
            Self::OnlineAccountingApprove => "online_accounting.approve",
        }
    }

    /// Retained receipt, audit and outbox operation (`pms.${op}`).
    pub fn receipt_operation(self) -> &'static str {
        match self {
            Self::PropertyCreate => "pms.property.create",
            Self::PropertySave => "pms.property.save",
            Self::PropertyEnable => "pms.property.enable",
            Self::AccountingSave => "pms.accounting.save",
            Self::AccountingApprove => "pms.accounting.approve",
            Self::AccountingBootstrap => "pms.accounting.bootstrap",
            Self::BookingSave => "pms.booking.save",
            Self::BookingRetryEmail => "pms.booking.retry_email",
            Self::BookingFeesPrepare => "pms.booking_fees.prepare",
            Self::BookingFeesApprove => "pms.booking_fees.approve",
            Self::OnlineAccountingPrepare => "pms.online_accounting.prepare",
            Self::OnlineAccountingApprove => "pms.online_accounting.approve",
        }
    }

    /// Retained `operationPermission` for this operation.
    pub fn permission(self) -> &'static str {
        permission(self.as_str())
    }

    /// Record family written by the command.
    pub fn aggregate(self) -> &'static str {
        "property"
    }

    pub fn is_create(self) -> bool {
        self == Self::PropertyCreate
    }
}

/// The fourteen retained chart account assignments (`pmsAccountKeys`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsAccountIds {
    pub cash: String,
    pub bank: String,
    pub edc: String,
    pub receivable: String,
    pub advance: String,
    pub deposit: String,
    pub revenue: String,
    pub service: String,
    pub tax: String,
    pub prepaid_tax: String,
    pub inventory: String,
    pub consumption: String,
    pub commission: String,
    pub cash_difference: String,
}

impl PmsAccountIds {
    /// `(retained key, account id)` pairs in declaration order.
    pub fn pairs(&self) -> [(&'static str, &str); 14] {
        [
            ("cash", &self.cash),
            ("bank", &self.bank),
            ("edc", &self.edc),
            ("receivable", &self.receivable),
            ("advance", &self.advance),
            ("deposit", &self.deposit),
            ("revenue", &self.revenue),
            ("service", &self.service),
            ("tax", &self.tax),
            ("prepaidTax", &self.prepaid_tax),
            ("inventory", &self.inventory),
            ("consumption", &self.consumption),
            ("commission", &self.commission),
            ("cashDifference", &self.cash_difference),
        ]
    }

    pub fn values(&self) -> [&str; 14] {
        [
            self.cash.as_str(),
            self.bank.as_str(),
            self.edc.as_str(),
            self.receivable.as_str(),
            self.advance.as_str(),
            self.deposit.as_str(),
            self.revenue.as_str(),
            self.service.as_str(),
            self.tax.as_str(),
            self.prepaid_tax.as_str(),
            self.inventory.as_str(),
            self.consumption.as_str(),
            self.commission.as_str(),
            self.cash_difference.as_str(),
        ]
    }

    pub fn object(&self) -> Value {
        let mut map = Map::new();
        for (key, value) in self.pairs() {
            map.insert(key.to_owned(), Value::String(value.to_owned()));
        }
        Value::Object(map)
    }
}

/// Retained `property.create` input (post-Zod shape; `name` trimmed).
#[derive(Clone, Debug)]
pub struct PmsPropertyCreateInput {
    pub name: String,
    pub branch_id: String,
    pub business_date: String,
}

/// Retained `property.save` input.
#[derive(Clone, Debug)]
pub struct PmsPropertySaveInput {
    pub name: String,
    pub country: String,
    pub timezone: String,
    pub check_in: String,
    pub check_out: String,
    pub cancellation_policy: String,
}

/// Retained `accounting.save` input (also the bootstrap prepared shape).
#[derive(Clone, Debug)]
pub struct PmsAccountingSaveInput {
    pub chart_id: String,
    pub accounts: PmsAccountIds,
    pub tax_bps: i64,
    pub service_bps: i64,
    pub tax_inclusive: bool,
    pub advance_tax: bool,
}

/// Retained `accounting.bootstrap` input before Finance preparation.
/// `finance_reviewed` is the retained literal-`true` acknowledgement.
#[derive(Clone, Debug)]
pub struct PmsAccountingBootstrapInput {
    pub chart_id: String,
    pub accounts: Vec<(String, String)>,
    pub tax_bps: i64,
    pub service_bps: i64,
    pub tax_inclusive: bool,
    pub advance_tax: bool,
    pub finance_reviewed: bool,
}

/// One retained booking image (`publicationId` + `alt`).
#[derive(Clone, Debug)]
pub struct PmsBookingImageInput {
    pub publication_id: String,
    pub alt: String,
}

/// One retained `booking.save` room content entry.
#[derive(Clone, Debug)]
pub struct PmsRoomContentInput {
    pub type_id: String,
    pub description: String,
    pub images: Option<Vec<PmsBookingImageInput>>,
    pub beds: Option<String>,
    pub size_sqm: Option<f64>,
    pub amenities: Option<String>,
}

/// Retained `booking.save` settings (`bookingSettingsSchema`).
#[derive(Clone, Debug)]
pub struct PmsBookingSettingsInput {
    pub published: bool,
    pub description: String,
    pub address: String,
    pub contact_email: String,
    pub contact_phone: String,
    pub cancellation_days: i64,
    pub cancellation_time: String,
    pub images: Option<Vec<PmsBookingImageInput>>,
    pub room_content: Vec<PmsRoomContentInput>,
    pub rate_ids: Vec<String>,
}

/// Retained `booking.retry_email` input.
#[derive(Clone, Debug)]
pub struct PmsBookingRetryInput {
    pub id: String,
}

/// Retained `booking_fees.prepare` input.
#[derive(Clone, Debug)]
pub struct PmsBookingFeesPrepareInput {
    pub account: String,
}

/// Retained `online_accounting.prepare` input.
#[derive(Clone, Debug)]
pub struct PmsOnlineAccountingPrepareInput {
    pub refund_payable: String,
    pub unallocated: String,
}

/// One typed input per operation. The variant must match
/// [`PmsPropertyCommand::operation`]. `AccountingBootstrap` normally
/// reaches the planner rewritten to `AccountingSave` by the Finance
/// preparation port; the planner accepts either shape.
#[derive(Clone, Debug)]
pub enum PmsPropertyInput {
    Create(PmsPropertyCreateInput),
    PropertySave(PmsPropertySaveInput),
    AccountingSave(PmsAccountingSaveInput),
    AccountingBootstrap(PmsAccountingBootstrapInput),
    BookingSave(PmsBookingSettingsInput),
    BookingRetryEmail(PmsBookingRetryInput),
    BookingFeesPrepare(PmsBookingFeesPrepareInput),
    BookingFeesApprove,
    OnlineAccountingPrepare(PmsOnlineAccountingPrepareInput),
    OnlineAccountingApprove,
    AccountingApprove,
    PropertyEnable,
}

impl PmsPropertyInput {
    /// Rate ids a `booking.save` names (bounded record load).
    pub fn booking_rate_ids(&self) -> Vec<String> {
        match self {
            Self::BookingSave(input) => input.rate_ids.clone(),
            _ => Vec::new(),
        }
    }

    /// Room-type ids a `booking.save` names (bounded record load).
    pub fn booking_type_ids(&self) -> Vec<String> {
        match self {
            Self::BookingSave(input) => input
                .room_content
                .iter()
                .map(|room| room.type_id.clone())
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// One retained property configuration command. For `property.create`
/// `property_id` is empty and `expected_version` is ignored (the id is
/// derived from the command key, as retained); every other operation
/// names the current property and its snapshot version.
#[derive(Clone, Debug)]
pub struct PmsPropertyCommand {
    pub operation: PmsPropertyOperation,
    pub property_id: String,
    pub expected_version: i64,
    pub input: PmsPropertyInput,
}

impl PmsPropertyCommand {
    pub fn operation(&self) -> PmsPropertyOperation {
        self.operation
    }

    /// Retained `.trim()` boundaries. Ids, the country, the check-in/out
    /// times, the cancellation time and the contact email (none of which
    /// carry a retained trim) are never trimmed.
    pub fn normalize(&mut self) {
        match &mut self.input {
            PmsPropertyInput::Create(input) => {
                input.name = ecma_trim(&input.name).to_owned();
            }
            PmsPropertyInput::PropertySave(input) => {
                input.name = ecma_trim(&input.name).to_owned();
                input.timezone = ecma_trim(&input.timezone).to_owned();
                input.cancellation_policy = ecma_trim(&input.cancellation_policy).to_owned();
            }
            PmsPropertyInput::BookingSave(input) => {
                input.description = ecma_trim(&input.description).to_owned();
                input.address = ecma_trim(&input.address).to_owned();
                input.contact_phone = ecma_trim(&input.contact_phone).to_owned();
                if let Some(images) = &mut input.images {
                    for image in images.iter_mut() {
                        image.alt = ecma_trim(&image.alt).to_owned();
                    }
                }
                for room in input.room_content.iter_mut() {
                    room.description = ecma_trim(&room.description).to_owned();
                    if let Some(images) = &mut room.images {
                        for image in images.iter_mut() {
                            image.alt = ecma_trim(&image.alt).to_owned();
                        }
                    }
                    if let Some(beds) = &mut room.beds {
                        *beds = ecma_trim(beds).to_owned();
                    }
                    if let Some(amenities) = &mut room.amenities {
                        *amenities = ecma_trim(amenities).to_owned();
                    }
                }
            }
            _ => {}
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let matches = matches!(
            (self.operation, &self.input),
            (
                PmsPropertyOperation::PropertyCreate,
                PmsPropertyInput::Create(_)
            ) | (
                PmsPropertyOperation::PropertySave,
                PmsPropertyInput::PropertySave(_)
            ) | (
                PmsPropertyOperation::AccountingSave,
                PmsPropertyInput::AccountingSave(_)
            ) | (
                PmsPropertyOperation::AccountingBootstrap,
                PmsPropertyInput::AccountingBootstrap(_)
            ) | (
                PmsPropertyOperation::AccountingBootstrap,
                PmsPropertyInput::AccountingSave(_)
            ) | (
                PmsPropertyOperation::BookingSave,
                PmsPropertyInput::BookingSave(_)
            ) | (
                PmsPropertyOperation::BookingRetryEmail,
                PmsPropertyInput::BookingRetryEmail(_)
            ) | (
                PmsPropertyOperation::BookingFeesPrepare,
                PmsPropertyInput::BookingFeesPrepare(_)
            ) | (
                PmsPropertyOperation::BookingFeesApprove,
                PmsPropertyInput::BookingFeesApprove
            ) | (
                PmsPropertyOperation::OnlineAccountingPrepare,
                PmsPropertyInput::OnlineAccountingPrepare(_)
            ) | (
                PmsPropertyOperation::OnlineAccountingApprove,
                PmsPropertyInput::OnlineAccountingApprove
            ) | (
                PmsPropertyOperation::AccountingApprove,
                PmsPropertyInput::AccountingApprove
            ) | (
                PmsPropertyOperation::PropertyEnable,
                PmsPropertyInput::PropertyEnable
            )
        );
        if !matches {
            return Err(invalid());
        }
        if self.operation.is_create() {
            if !self.property_id.is_empty() {
                return Err(invalid());
            }
        } else if !valid_id(&self.property_id) || self.expected_version < 1 {
            return Err(invalid());
        }
        match &self.input {
            PmsPropertyInput::Create(input) => {
                if !(1..=MAX_CREATE_NAME).contains(&cp_len(ecma_trim(&input.name)))
                    || !valid_id(&input.branch_id)
                    || parse_date(&input.business_date).is_none()
                {
                    return Err(invalid());
                }
            }
            PmsPropertyInput::PropertySave(input) => {
                if !valid_text(&input.name)
                    || cp_len(&input.country) != 2
                    || !valid_text(&input.timezone)
                    || !valid_hh_mm(&input.check_in)
                    || !valid_hh_mm(&input.check_out)
                    || cp_len(ecma_trim(&input.cancellation_policy)) > MAX_TEXT
                {
                    return Err(invalid());
                }
            }
            PmsPropertyInput::AccountingSave(input) => {
                if !valid_id(&input.chart_id)
                    || input.accounts.values().iter().any(|id| !valid_id(id))
                    || !(0..=10_000).contains(&input.tax_bps)
                    || !(0..=10_000).contains(&input.service_bps)
                {
                    return Err(invalid());
                }
            }
            PmsPropertyInput::AccountingBootstrap(input) => {
                if !valid_id(&input.chart_id)
                    || !input.finance_reviewed
                    || !(0..=10_000).contains(&input.tax_bps)
                    || !(0..=10_000).contains(&input.service_bps)
                    || input.accounts.len() > MAX_BOOTSTRAP_ACCOUNTS
                    || input.accounts.iter().any(|(key, value)| {
                        cp_len(key) > MAX_ID
                            || key.chars().any(char::is_control)
                            || (!value.is_empty() && !valid_id(value))
                    })
                {
                    return Err(invalid());
                }
            }
            PmsPropertyInput::BookingSave(input) => validate_booking(input)?,
            PmsPropertyInput::BookingRetryEmail(input) => {
                if !valid_id(&input.id) {
                    return Err(invalid());
                }
            }
            PmsPropertyInput::BookingFeesPrepare(input) => {
                if !valid_id(&input.account) {
                    return Err(invalid());
                }
            }
            PmsPropertyInput::OnlineAccountingPrepare(input) => {
                if !valid_id(&input.refund_payable) || !valid_id(&input.unallocated) {
                    return Err(invalid());
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn validate_booking(input: &PmsBookingSettingsInput) -> Result<(), BusinessError> {
    let bad = !(1..=3_000).contains(&cp_len(ecma_trim(&input.description)))
        || !(1..=500).contains(&cp_len(ecma_trim(&input.address)))
        || cp_len(&input.contact_email) > MAX_EMAIL
        || !valid_email(&input.contact_email)
        || !(1..=80).contains(&cp_len(ecma_trim(&input.contact_phone)))
        || !(0..=365).contains(&input.cancellation_days)
        || !valid_cancellation_time(&input.cancellation_time)
        || input.images.as_ref().is_some_and(|images| {
            images.len() > 12 || images.iter().any(|image| !valid_image(image))
        })
        || input.room_content.len() > 200
        || input.room_content.iter().any(|room| {
            !valid_id(&room.type_id)
                || !(1..=2_000).contains(&cp_len(ecma_trim(&room.description)))
                || room.images.as_ref().is_some_and(|images| {
                    images.len() > 12 || images.iter().any(|image| !valid_image(image))
                })
                || room
                    .beds
                    .as_deref()
                    .is_some_and(|beds| cp_len(ecma_trim(beds)) > 200)
                || room
                    .size_sqm
                    .is_some_and(|size| !size.is_finite() || size <= 0.0 || size > 10_000.0)
                || room
                    .amenities
                    .as_deref()
                    .is_some_and(|amenities| cp_len(ecma_trim(amenities)) > 2_000)
        })
        || input.rate_ids.len() > 200
        || input.rate_ids.iter().any(|id| !valid_id(id));
    if bad {
        return Err(invalid());
    }
    Ok(())
}

fn valid_image(image: &PmsBookingImageInput) -> bool {
    valid_id(&image.publication_id) && (1..=500).contains(&cp_len(ecma_trim(&image.alt)))
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && cp_len(value) <= MAX_ID && !value.chars().any(char::is_control)
}

fn valid_text(value: &str) -> bool {
    (1..=MAX_TEXT).contains(&cp_len(ecma_trim(value)))
}

/// Retained `^\d{2}:\d{2}$` (no hour/minute range check, as retained).
fn valid_hh_mm(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 5
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b':'
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
}

/// Retained cancellation-time regex `^([01]\d|2[0-3]):[0-5]\d$`.
fn valid_cancellation_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && (bytes[0] - b'0') * 10 + (bytes[1] - b'0') <= 23
        && (bytes[3] - b'0') <= 5
}

/// Mirror of `domain/guest.rs::valid_email` (retained `z.email()` is wider).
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

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_PROPERTY_REQUEST_INVALID",
        "Use one bounded property configuration action with the current hotel version.",
    )
}

pub fn record_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_PROPERTY_RECORD_INVALID",
        "The property configuration could not be read safely.",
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

/// Owner command context. The board actor supplies Company/branch scope,
/// permissions, module and work-context expiry; `person_ids` are the
/// actor's linked-person aliases composition binds for the retained
/// `samePerson` independence check (mirroring `domain/cashier.rs`);
/// the assignment facts are retained receipt evidence without granting
/// anything.
#[derive(Clone, Debug)]
pub struct PmsPropertyActor {
    pub board: PmsBoardActor,
    pub assignment_id: String,
    pub role: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub person_ids: Vec<String>,
}

impl PmsPropertyActor {
    /// Mirror of the retained workspace gate (read permission, module,
    /// branch area, unexpired work context) followed by the retained
    /// `operationPermission` for this operation.
    pub fn require_command(
        &self,
        operation: PmsPropertyOperation,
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
            || self.person_ids.len() > 100
            || self
                .person_ids
                .iter()
                .any(|id| id.is_empty() || cp_len(id) > 200 || id.chars().any(char::is_control))
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PMS_COMMAND_CONTEXT_INVALID",
                "Your selected work context cannot submit this hotel action.",
            ));
        }
        Ok(())
    }

    /// Retained `samePerson(actor, other)`: own id or a linked alias.
    pub fn same_person(&self, other: &str) -> bool {
        self.board.user_id == other || self.person_ids.iter().any(|id| id == other)
    }

    /// Retained `actor.independent(other)`.
    pub fn independent(&self, other: &str) -> bool {
        !self.same_person(other)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsPropertyResult {
    /// Property id for every operation in this family, matching retained
    /// `resultId` (the property id, also for `booking.retry_email`).
    pub id: String,
    pub property_id: String,
    pub version: i64,
}

/// Bounded readiness facts (`readiness` in the retained read model).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PmsPropertyReadiness {
    pub has_room_types: bool,
    pub has_active_rooms: bool,
    pub has_active_rates: bool,
}

/// Authoritative owner snapshot loaded under the property row lock.
#[derive(Clone, Debug)]
pub struct PmsPropertyFacts {
    pub property: PmsPropertyRow,
    /// Any guest-account `entry` record exists (accounting freeze fact).
    pub has_entries: bool,
    /// A `payment_pending` online booking payment exists for the hotel.
    pub booking_payment_pending: bool,
    pub readiness: PmsPropertyReadiness,
    /// Rate records named by a `booking.save` (empty for other operations).
    pub rates: Vec<PmsRecord>,
    /// Room-type records named by a `booking.save`.
    pub room_types: Vec<PmsRecord>,
}

/// New-property row facts for `property.create` (adapter INSERT).
#[derive(Clone, Debug)]
pub struct PmsPropertyCreatePlan {
    pub company_id: String,
    pub branch_id: String,
    pub created_by: String,
}

/// One planned property row write. `create` is `Some` only for
/// `property.create`; the adapter then inserts instead of updating.
#[derive(Clone, Debug)]
pub struct PmsPropertyPlan {
    pub result: PmsPropertyResult,
    pub property_version: i64,
    pub name: String,
    pub business_date: String,
    pub state: String,
    pub config_json: String,
    /// Booking email id a `booking.retry_email` re-queues (adapter write).
    pub retry_email_id: Option<String>,
    pub create: Option<PmsPropertyCreatePlan>,
}

/// Chart facts the Finance setup validation port consumes (retained
/// `validSetup` inputs read from the planned config document).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsPropertySetupValidation {
    pub currency: String,
    pub chart_id: String,
    pub accounts: PmsAccountIds,
    pub booking_fees_account: Option<String>,
    pub online_refund_payable: Option<String>,
    pub online_unallocated: Option<String>,
}

/// Extract the setup-validation facts from a config document.
pub fn setup_validation(config_json: &str) -> Result<PmsPropertySetupValidation, BusinessError> {
    let config: Value = serde_json::from_str(config_json).map_err(|_| record_invalid())?;
    let map = config.as_object().ok_or_else(record_invalid)?;
    Ok(PmsPropertySetupValidation {
        currency: cfg_text(map, "currency")?,
        chart_id: cfg_text(map, "chartId")?,
        accounts: read_accounts(map)?,
        booking_fees_account: nested_text(map, "bookingFees", "account")?,
        online_refund_payable: nested_text(map, "onlineAccounting", "refundPayable")?,
        online_unallocated: nested_text(map, "onlineAccounting", "unallocated")?,
    })
}

/// Retained `property-${hash(key).slice(0,32)}` id derivation: SHA-256
/// hex of the command key, first 32 characters (exact retained shape).
pub fn created_property_id(key: &CommandKey) -> String {
    let digest = Sha256::digest(key.as_str().as_bytes());
    format!("property-{}", hex::encode(digest)[..32].to_owned())
}

/// Retained `defaultConfig` document for a new property.
pub fn default_config_json() -> String {
    let mut accounts = Map::new();
    for key in ACCOUNT_KEYS {
        accounts.insert(key.to_owned(), Value::String(String::new()));
    }
    Value::Object(Map::from_iter([
        ("country".into(), Value::String("TH".into())),
        ("currency".into(), Value::String("THB".into())),
        ("minorUnit".into(), serde_json::json!(2)),
        ("timezone".into(), Value::String("Asia/Bangkok".into())),
        ("checkIn".into(), Value::String("14:00".into())),
        ("checkOut".into(), Value::String("12:00".into())),
        ("cancellationPolicy".into(), Value::String(String::new())),
        ("chartId".into(), Value::String(String::new())),
        ("accounts".into(), Value::Object(accounts)),
        ("taxBps".into(), serde_json::json!(0)),
        ("serviceBps".into(), serde_json::json!(0)),
        ("taxInclusive".into(), Value::Bool(false)),
        ("advanceTax".into(), Value::Bool(true)),
        ("preparedBy".into(), Value::String(String::new())),
        ("approvedBy".into(), Value::Null),
        ("revision".into(), serde_json::json!(1)),
    ]))
    .to_string()
}

fn config_object(property: &PmsPropertyRow) -> Result<Map<String, Value>, BusinessError> {
    let config: Value =
        serde_json::from_str(&property.config_json).map_err(|_| record_invalid())?;
    config.as_object().cloned().ok_or_else(record_invalid)
}

/// String config field: absent reads as `""` (retained `undefined`
/// semantics); a present non-string is corrupt stored data.
fn cfg_text(map: &Map<String, Value>, key: &str) -> Result<String, BusinessError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => {
            if cp_len(value) > MAX_TEXT {
                return Err(record_invalid());
            }
            Ok(value.clone())
        }
        Some(_) => Err(record_invalid()),
    }
}

/// Nullable string config field (`approvedBy` shape).
fn cfg_nullable_text(map: &Map<String, Value>, key: &str) -> Result<String, BusinessError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(record_invalid()),
    }
}

fn nested_text(
    map: &Map<String, Value>,
    outer: &str,
    inner: &str,
) -> Result<Option<String>, BusinessError> {
    match map.get(outer) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(nested)) => Ok(Some(cfg_text(nested, inner)?)),
        Some(_) => Err(record_invalid()),
    }
}

fn read_accounts(map: &Map<String, Value>) -> Result<PmsAccountIds, BusinessError> {
    let object = match map.get("accounts") {
        None | Some(Value::Null) => return Ok(empty_accounts()),
        Some(Value::Object(object)) => object,
        Some(_) => return Err(record_invalid()),
    };
    let read = |key: &str| cfg_text(object, key);
    Ok(PmsAccountIds {
        cash: read("cash")?,
        bank: read("bank")?,
        edc: read("edc")?,
        receivable: read("receivable")?,
        advance: read("advance")?,
        deposit: read("deposit")?,
        revenue: read("revenue")?,
        service: read("service")?,
        tax: read("tax")?,
        prepaid_tax: read("prepaidTax")?,
        inventory: read("inventory")?,
        consumption: read("consumption")?,
        commission: read("commission")?,
        cash_difference: read("cashDifference")?,
    })
}

fn empty_accounts() -> PmsAccountIds {
    PmsAccountIds {
        cash: String::new(),
        bank: String::new(),
        edc: String::new(),
        receivable: String::new(),
        advance: String::new(),
        deposit: String::new(),
        revenue: String::new(),
        service: String::new(),
        tax: String::new(),
        prepaid_tax: String::new(),
        inventory: String::new(),
        consumption: String::new(),
        commission: String::new(),
        cash_difference: String::new(),
    }
}

fn valid_timezone(value: &str) -> bool {
    jiff::tz::TimeZone::get(value).is_ok()
}

/// Retained `readinessFromFacts` issue list, in retained order.
fn readiness_issues(
    config: &Map<String, Value>,
    readiness: &PmsPropertyReadiness,
) -> Result<Vec<&'static str>, BusinessError> {
    let accounts = read_accounts(config)?;
    let approved_by = cfg_nullable_text(config, "approvedBy")?;
    let chart_id = cfg_text(config, "chartId")?;
    let currency = cfg_text(config, "currency")?;
    let minor_unit = config
        .get("minorUnit")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    let mut issues = Vec::new();
    if !readiness.has_room_types {
        issues.push("Add a room type");
    }
    if !readiness.has_active_rooms {
        issues.push("Add rooms");
    }
    if !readiness.has_active_rates {
        issues.push("Add a rate plan");
    }
    if approved_by.is_empty() {
        issues.push("Have Finance approve the setup");
    }
    if chart_id.is_empty() || accounts.values().iter().any(|id| id.is_empty()) {
        issues.push("Complete the chart of accounts setup");
    }
    if currency != "THB" || minor_unit != 2 {
        issues.push("The pilot supports THB");
    }
    Ok(issues)
}

fn settings_value(input: &PmsBookingSettingsInput) -> Value {
    let image_list = |images: &[PmsBookingImageInput]| {
        Value::Array(
            images
                .iter()
                .map(|image| {
                    serde_json::json!({
                        "publicationId": image.publication_id,
                        "alt": image.alt,
                    })
                })
                .collect(),
        )
    };
    let mut map = Map::from_iter([
        ("published".into(), Value::Bool(input.published)),
        (
            "description".into(),
            Value::String(input.description.clone()),
        ),
        ("address".into(), Value::String(input.address.clone())),
        (
            "contactEmail".into(),
            Value::String(input.contact_email.clone()),
        ),
        (
            "contactPhone".into(),
            Value::String(input.contact_phone.clone()),
        ),
        (
            "cancellationDays".into(),
            serde_json::json!(input.cancellation_days),
        ),
        (
            "cancellationTime".into(),
            Value::String(input.cancellation_time.clone()),
        ),
    ]);
    if let Some(images) = &input.images {
        map.insert("images".into(), image_list(images));
    }
    let room_content = input
        .room_content
        .iter()
        .map(|room| {
            let mut entry = Map::from_iter([
                ("typeId".into(), Value::String(room.type_id.clone())),
                (
                    "description".into(),
                    Value::String(room.description.clone()),
                ),
            ]);
            if let Some(room_images) = &room.images {
                entry.insert("images".into(), image_list(room_images));
            }
            if let Some(beds) = &room.beds {
                entry.insert("beds".into(), Value::String(beds.clone()));
            }
            if let Some(size) = room.size_sqm {
                entry.insert(
                    "sizeSqm".into(),
                    serde_json::Number::from_f64(size)
                        .map(Value::Number)
                        .unwrap_or(Value::Null),
                );
            }
            if let Some(amenities) = &room.amenities {
                entry.insert("amenities".into(), Value::String(amenities.clone()));
            }
            Value::Object(entry)
        })
        .collect();
    map.insert("roomContent".into(), Value::Array(room_content));
    map.insert(
        "rateIds".into(),
        Value::Array(
            input
                .rate_ids
                .iter()
                .map(|id| Value::String(id.clone()))
                .collect(),
        ),
    );
    Value::Object(map)
}

/// Plan `property.create`: the retained key-derived id, `setup` state,
/// version 1 and the retained default config. Branch existence and
/// actor-branch scope are application port checks (retained order:
/// replay, branch mismatch 404, branch-in-company 422).
pub fn plan_property_create(
    actor: &PmsPropertyActor,
    key: &CommandKey,
    command: &PmsPropertyCommand,
) -> Result<PmsPropertyPlan, BusinessError> {
    let mut command = command.clone();
    command.normalize();
    command.validate()?;
    let PmsPropertyInput::Create(input) = &command.input else {
        return Err(invalid());
    };
    let id = created_property_id(key);
    Ok(PmsPropertyPlan {
        result: PmsPropertyResult {
            id: id.clone(),
            property_id: id,
            version: 1,
        },
        property_version: 1,
        name: input.name.clone(),
        business_date: input.business_date.clone(),
        state: "setup".to_owned(),
        config_json: default_config_json(),
        retry_email_id: None,
        create: Some(PmsPropertyCreatePlan {
            company_id: actor.board.company_id.clone(),
            branch_id: input.branch_id.clone(),
            created_by: actor.board.user_id.clone(),
        }),
    })
}

/// Plan one retained property configuration command against an existing
/// property. The property row is already locked and
/// `command.expected_version` must match it. Every stored fact is
/// validated before the row is written; cross-owner checks run in the
/// application between planning and commit, in retained order.
pub fn plan_property(
    actor: &PmsPropertyActor,
    facts: &PmsPropertyFacts,
    command: &PmsPropertyCommand,
) -> Result<PmsPropertyPlan, BusinessError> {
    let mut command = command.clone();
    command.normalize();
    command.validate()?;
    let command = &command;
    if command.operation.is_create()
        || facts.property.id != command.property_id
        || facts.property.company_id != actor.board.company_id
        || actor
            .board
            .branch_id
            .as_ref()
            .is_some_and(|branch| branch != &facts.property.branch_id)
        || facts.property.business_date.len() != 10
        || parse_date(&facts.property.business_date).is_none()
        || facts.property.version < 1
    {
        return Err(not_found());
    }
    if facts.property.version != command.expected_version {
        return Err(version_conflict());
    }
    // Retained pre-switch gates: day close blocks every operation here;
    // hotel setup blocks every operation except `*.save` and the
    // retained setup-path list. `accounting.bootstrap` plans as
    // `accounting.save`, so it follows the `*.save` exemption.
    let operation = command.operation;
    match facts.property.state.as_str() {
        "open" => {}
        "closing" => {
            return Err(conflict(
                "PMS_DAY_CLOSING",
                "Day close is in progress. Please wait for it to finish",
            ));
        }
        "setup"
            if matches!(
                operation,
                PmsPropertyOperation::PropertySave
                    | PmsPropertyOperation::AccountingSave
                    | PmsPropertyOperation::AccountingBootstrap
                    | PmsPropertyOperation::BookingSave
                    | PmsPropertyOperation::PropertyEnable
                    | PmsPropertyOperation::AccountingApprove
                    | PmsPropertyOperation::BookingFeesPrepare
                    | PmsPropertyOperation::BookingFeesApprove
                    | PmsPropertyOperation::OnlineAccountingPrepare
                    | PmsPropertyOperation::OnlineAccountingApprove
            ) => {}
        "setup" => {
            return Err(conflict(
                "PMS_SETUP_REQUIRED",
                "Review readiness and open the hotel first",
            ));
        }
        _ => return Err(record_invalid()),
    }
    let mut config = config_object(&facts.property)?;
    let accounts = read_accounts(&config)?;
    let mut name = facts.property.name.clone();
    let mut state = facts.property.state.clone();
    let mut retry_email_id: Option<String> = None;
    match &command.input {
        PmsPropertyInput::PropertySave(input) => {
            if !valid_timezone(&input.timezone) {
                return Err(conflict("PMS_INVALID_STATE", "Invalid timezone"));
            }
            name = input.name.clone();
            config.insert("country".into(), Value::String(input.country.clone()));
            config.insert("timezone".into(), Value::String(input.timezone.clone()));
            config.insert("checkIn".into(), Value::String(input.check_in.clone()));
            config.insert("checkOut".into(), Value::String(input.check_out.clone()));
            config.insert(
                "cancellationPolicy".into(),
                Value::String(input.cancellation_policy.clone()),
            );
        }
        PmsPropertyInput::AccountingSave(input) => {
            plan_accounting_save(actor, facts, &mut config, input)?;
            state = "setup".to_owned();
        }
        PmsPropertyInput::AccountingBootstrap(_) => {
            return Err(invalid());
        }
        PmsPropertyInput::BookingSave(input) => {
            plan_booking_save(facts, &mut config, input)?;
        }
        PmsPropertyInput::BookingRetryEmail(input) => {
            retry_email_id = Some(input.id.clone());
        }
        PmsPropertyInput::BookingFeesPrepare(input) => {
            let approved = nested_text(&config, "bookingFees", "approvedBy")?.unwrap_or_default();
            if !approved.is_empty() || accounts.values().contains(&input.account.as_str()) {
                return Err(conflict(
                    "PMS_FEE_ACCOUNT_INVALID",
                    "Choose a separate cancellation revenue account before approval",
                ));
            }
            config.insert(
                "bookingFees".into(),
                serde_json::json!({
                    "account": input.account,
                    "preparedBy": actor.board.user_id,
                    "approvedBy": null,
                }),
            );
        }
        PmsPropertyInput::BookingFeesApprove => {
            // Retained truthiness: the nested object must exist and its
            // preparer (absent/empty reads as independent) must differ.
            let prepared = match config.get("bookingFees") {
                Some(Value::Object(nested)) => cfg_text(nested, "preparedBy")?,
                None | Some(Value::Null) => String::new(),
                Some(_) => return Err(record_invalid()),
            };
            let present = matches!(config.get("bookingFees"), Some(Value::Object(_)));
            if !present || (!prepared.is_empty() && actor.same_person(&prepared)) {
                return Err(conflict(
                    "PMS_INDEPENDENT_APPROVER",
                    "A different Finance user must approve cancellation accounting",
                ));
            }
            let fees = config
                .get_mut("bookingFees")
                .and_then(Value::as_object_mut)
                .ok_or_else(record_invalid)?;
            fees.insert(
                "approvedBy".into(),
                Value::String(actor.board.user_id.clone()),
            );
        }
        PmsPropertyInput::OnlineAccountingPrepare(input) => {
            let approved =
                nested_text(&config, "onlineAccounting", "approvedBy")?.unwrap_or_default();
            if input.refund_payable == input.unallocated
                || accounts.values().contains(&input.refund_payable.as_str())
                || accounts.values().contains(&input.unallocated.as_str())
            {
                return Err(conflict(
                    "PMS_ACCOUNTS_DISTINCT",
                    "Use distinct liability accounts for refunds and unallocated receipts",
                ));
            }
            if !approved.is_empty() {
                return Err(conflict(
                    "PMS_ACCOUNTING_IN_USE",
                    "Approved online mappings are immutable",
                ));
            }
            config.insert(
                "onlineAccounting".into(),
                serde_json::json!({
                    "refundPayable": input.refund_payable,
                    "unallocated": input.unallocated,
                    "preparedBy": actor.board.user_id,
                    "approvedBy": null,
                }),
            );
        }
        PmsPropertyInput::OnlineAccountingApprove => {
            let prepared = match config.get("onlineAccounting") {
                Some(Value::Object(nested)) => cfg_text(nested, "preparedBy")?,
                None | Some(Value::Null) => String::new(),
                Some(_) => return Err(record_invalid()),
            };
            let present = matches!(config.get("onlineAccounting"), Some(Value::Object(_)));
            if !present || (!prepared.is_empty() && actor.same_person(&prepared)) {
                return Err(conflict(
                    "PMS_INDEPENDENT_APPROVER",
                    "A different Finance user must approve the online liability accounts",
                ));
            }
            let online = config
                .get_mut("onlineAccounting")
                .and_then(Value::as_object_mut)
                .ok_or_else(record_invalid)?;
            online.insert(
                "approvedBy".into(),
                Value::String(actor.board.user_id.clone()),
            );
        }
        PmsPropertyInput::AccountingApprove => {
            let prepared = cfg_text(&config, "preparedBy")?;
            if prepared.is_empty() || !actor.independent(&prepared) {
                return Err(conflict(
                    "PMS_INDEPENDENT_APPROVER",
                    "The approver must be different from the account configurator",
                ));
            }
            let chart_id = cfg_text(&config, "chartId")?;
            if chart_id.is_empty() || accounts.values().iter().any(|id| id.is_empty()) {
                return Err(conflict("PMS_SETUP_REQUIRED", "Complete the account setup"));
            }
            config.insert(
                "approvedBy".into(),
                Value::String(actor.board.user_id.clone()),
            );
        }
        PmsPropertyInput::PropertyEnable => {
            let issues = readiness_issues(&config, &facts.readiness)?;
            if !issues.is_empty() {
                let message = issues.join(" · ");
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "PMS_SETUP_REQUIRED",
                    Box::leak(message.into_boxed_str()) as &'static str,
                ));
            }
            state = "open".to_owned();
        }
        PmsPropertyInput::Create(_) => return Err(invalid()),
    }
    let property_version = facts.property.version + 1;
    Ok(PmsPropertyPlan {
        result: PmsPropertyResult {
            id: facts.property.id.clone(),
            property_id: facts.property.id.clone(),
            version: property_version,
        },
        property_version,
        name,
        business_date: facts.property.business_date.clone(),
        state,
        config_json: Value::Object(config).to_string(),
        retry_email_id,
        create: None,
    })
}

fn plan_accounting_save(
    actor: &PmsPropertyActor,
    facts: &PmsPropertyFacts,
    config: &mut Map<String, Value>,
    input: &PmsAccountingSaveInput,
) -> Result<(), BusinessError> {
    if facts.has_entries {
        return Err(conflict(
            "PMS_ACCOUNTING_IN_USE",
            "The account is already active. Use the same hotel and approved chart",
        ));
    }
    let revision = config
        .get("revision")
        .and_then(Value::as_i64)
        .ok_or_else(record_invalid)?;
    config.insert("chartId".into(), Value::String(input.chart_id.clone()));
    config.insert("accounts".into(), input.accounts.object());
    config.insert("taxBps".into(), serde_json::json!(input.tax_bps));
    config.insert("serviceBps".into(), serde_json::json!(input.service_bps));
    config.insert("taxInclusive".into(), Value::Bool(input.tax_inclusive));
    config.insert("advanceTax".into(), Value::Bool(input.advance_tax));
    config.insert(
        "preparedBy".into(),
        Value::String(actor.board.user_id.clone()),
    );
    config.insert("approvedBy".into(), Value::Null);
    config.insert("revision".into(), serde_json::json!(revision + 1));
    Ok(())
}

fn plan_booking_save(
    facts: &PmsPropertyFacts,
    config: &mut Map<String, Value>,
    input: &PmsBookingSettingsInput,
) -> Result<(), BusinessError> {
    let rate = |id: &str| -> Result<&PmsRecord, BusinessError> {
        facts
            .rates
            .iter()
            .find(|record| record.kind == "rate" && record.id == id)
            .ok_or_else(record_not_found)
    };
    for id in &input.rate_ids {
        let market = rate(id)?
            .data
            .get("market")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if market != "public" {
            return Err(conflict(
                "PMS_PRIVATE_RATE",
                "Only public rates can be published",
            ));
        }
    }
    for room in &input.room_content {
        if !facts
            .room_types
            .iter()
            .any(|record| record.kind == "room_type" && record.id == room.type_id)
        {
            return Err(record_not_found());
        }
    }
    if input.published {
        let issues = readiness_issues(config, &facts.readiness)?;
        if facts.property.state != "open" || !issues.is_empty() {
            return Err(conflict(
                "PMS_SETUP_REQUIRED",
                "Open the hotel before publishing",
            ));
        }
        if input.rate_ids.is_empty() || input.room_content.is_empty() {
            return Err(conflict(
                "PMS_CONTENT_REQUIRED",
                "Select public rates and describe rooms",
            ));
        }
        for id in &input.rate_ids {
            let type_id = rate(id)?
                .data
                .get("typeId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !input
                .room_content
                .iter()
                .any(|room| room.type_id == type_id)
            {
                return Err(conflict(
                    "PMS_CONTENT_REQUIRED",
                    "Describe every published room type",
                ));
            }
        }
    }
    config.insert("booking".into(), settings_value(input));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 5_000;

    fn make_actor(user: &str, permissions: &[&str]) -> PmsPropertyActor {
        PmsPropertyActor {
            board: PmsBoardActor {
                user_id: user.into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions: permissions
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect(),
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "manager".into(),
            revision: 1,
            assignment_version: 1,
            person_ids: vec!["person-desk".into()],
        }
    }

    fn account_ids(prefix: &str) -> PmsAccountIds {
        let make = |key: &str| format!("{prefix}-{key}");
        PmsAccountIds {
            cash: make("cash"),
            bank: make("bank"),
            edc: make("edc"),
            receivable: make("receivable"),
            advance: make("advance"),
            deposit: make("deposit"),
            revenue: make("revenue"),
            service: make("service"),
            tax: make("tax"),
            prepaid_tax: make("prepaidTax"),
            inventory: make("inventory"),
            consumption: make("consumption"),
            commission: make("commission"),
            cash_difference: make("cashDifference"),
        }
    }

    fn config(approved_by: Option<&str>) -> serde_json::Value {
        let mut value = serde_json::from_str::<serde_json::Value>(&default_config_json()).unwrap();
        value["chartId"] = json!("chart-1");
        value["accounts"] = account_ids("acct").object();
        value["preparedBy"] = json!("preparer");
        value["approvedBy"] = approved_by.map_or(Value::Null, |who| json!(who));
        value
    }

    fn property(state: &str, config: serde_json::Value) -> PmsPropertyRow {
        PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "north".into(),
            name: "Hotel".into(),
            business_date: "2026-11-04".into(),
            state: state.into(),
            config_json: config.to_string(),
            version: 3,
        }
    }

    fn make_facts(state: &str, config: serde_json::Value) -> PmsPropertyFacts {
        PmsPropertyFacts {
            property: property(state, config),
            has_entries: false,
            booking_payment_pending: false,
            readiness: PmsPropertyReadiness {
                has_room_types: true,
                has_active_rooms: true,
                has_active_rates: true,
            },
            rates: Vec::new(),
            room_types: Vec::new(),
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("property-command-0001").unwrap()
    }

    fn command(operation: PmsPropertyOperation, input: PmsPropertyInput) -> PmsPropertyCommand {
        PmsPropertyCommand {
            operation,
            property_id: "property".into(),
            expected_version: 3,
            input,
        }
    }

    fn save_input() -> PmsAccountingSaveInput {
        PmsAccountingSaveInput {
            chart_id: "chart-2".into(),
            accounts: account_ids("new"),
            tax_bps: 700,
            service_bps: 1000,
            tax_inclusive: false,
            advance_tax: true,
        }
    }

    #[test]
    fn create_plan_derives_id_and_default_config() {
        let actor = make_actor("manager", &["pms.configure"]);
        let command = PmsPropertyCommand {
            operation: PmsPropertyOperation::PropertyCreate,
            property_id: String::new(),
            expected_version: 0,
            input: PmsPropertyInput::Create(PmsPropertyCreateInput {
                name: "  Seaside  ".into(),
                branch_id: "north".into(),
                business_date: "2026-11-04".into(),
            }),
        };
        let plan = plan_property_create(&actor, &key(), &command).unwrap();
        assert_eq!(plan.result.id, created_property_id(&key()));
        assert!(plan.result.id.starts_with("property-"));
        assert_eq!(plan.result.version, 1);
        assert_eq!(plan.state, "setup");
        assert_eq!(plan.name, "Seaside");
        let stored: serde_json::Value = serde_json::from_str(&plan.config_json).unwrap();
        assert_eq!(stored["timezone"], "Asia/Bangkok");
        assert_eq!(stored["currency"], "THB");
        assert_eq!(stored["revision"], 1);
        assert_eq!(stored["approvedBy"], Value::Null);
        assert_eq!(stored["accounts"]["cash"], "");
        let create = plan.create.unwrap();
        assert_eq!(create.branch_id, "north");
        assert_eq!(create.company_id, "company");
    }

    #[test]
    fn property_save_updates_fields_and_validates_timezone() {
        let actor = make_actor("manager", &["pms.configure"]);
        let facts = make_facts("setup", config(None));
        let input = PmsPropertyInput::PropertySave(PmsPropertySaveInput {
            name: "  New Name ".into(),
            country: "TH".into(),
            timezone: " Asia/Bangkok ".into(),
            check_in: "15:00".into(),
            check_out: "11:00".into(),
            cancellation_policy: " Free ".into(),
        });
        let plan = plan_property(
            &actor,
            &facts,
            &command(PmsPropertyOperation::PropertySave, input),
        )
        .unwrap();
        assert_eq!(plan.name, "New Name");
        assert_eq!(plan.result.version, 4);
        let stored: serde_json::Value = serde_json::from_str(&plan.config_json).unwrap();
        assert_eq!(stored["timezone"], "Asia/Bangkok");
        assert_eq!(stored["checkIn"], "15:00");
        assert_eq!(stored["cancellationPolicy"], "Free");
        // Unrelated config keys survive the retained spread.
        assert_eq!(stored["chartId"], "chart-1");
        assert_eq!(stored["accounts"]["cash"], "acct-cash");
        let bad_tz = plan_property(
            &actor,
            &facts,
            &command(
                PmsPropertyOperation::PropertySave,
                PmsPropertyInput::PropertySave(PmsPropertySaveInput {
                    name: "X".into(),
                    country: "TH".into(),
                    timezone: "Mars/Olympus".into(),
                    check_in: "15:00".into(),
                    check_out: "11:00".into(),
                    cancellation_policy: String::new(),
                }),
            ),
        )
        .unwrap_err();
        assert_eq!(bad_tz.code, "PMS_INVALID_STATE");
        let bad_time = command(
            PmsPropertyOperation::PropertySave,
            PmsPropertyInput::PropertySave(PmsPropertySaveInput {
                name: "X".into(),
                country: "TH".into(),
                timezone: "Asia/Bangkok".into(),
                check_in: "3pm".into(),
                check_out: "11:00".into(),
                cancellation_policy: String::new(),
            }),
        );
        assert!(bad_time.validate().is_err());
    }

    #[test]
    fn accounting_save_resets_and_approve_requires_independence() {
        let preparer = make_actor("preparer", &["pms.accounting.prepare"]);
        let facts = make_facts("open", config(Some("approver")));
        let plan = plan_property(
            &preparer,
            &facts,
            &command(
                PmsPropertyOperation::AccountingSave,
                PmsPropertyInput::AccountingSave(save_input()),
            ),
        )
        .unwrap();
        assert_eq!(plan.state, "setup");
        let stored: serde_json::Value = serde_json::from_str(&plan.config_json).unwrap();
        assert_eq!(stored["chartId"], "chart-2");
        assert_eq!(stored["preparedBy"], "preparer");
        assert_eq!(stored["approvedBy"], Value::Null);
        assert_eq!(stored["revision"], 2);
        let mut frozen = facts.clone();
        frozen.has_entries = true;
        let frozen_err = plan_property(
            &preparer,
            &frozen,
            &command(
                PmsPropertyOperation::AccountingSave,
                PmsPropertyInput::AccountingSave(save_input()),
            ),
        )
        .unwrap_err();
        assert_eq!(frozen_err.code, "PMS_ACCOUNTING_IN_USE");
        let approver = make_actor("approver", &["pms.accounting.approve"]);
        let approved = plan_property(
            &approver,
            &facts,
            &command(
                PmsPropertyOperation::AccountingApprove,
                PmsPropertyInput::AccountingApprove,
            ),
        )
        .unwrap();
        let stored: serde_json::Value = serde_json::from_str(&approved.config_json).unwrap();
        assert_eq!(stored["approvedBy"], "approver");
        let same = plan_property(
            &preparer,
            &facts,
            &command(
                PmsPropertyOperation::AccountingApprove,
                PmsPropertyInput::AccountingApprove,
            ),
        )
        .unwrap_err();
        assert_eq!(same.code, "PMS_INDEPENDENT_APPROVER");
        let mut incomplete = config(Some("approver"));
        incomplete["accounts"]["cash"] = json!("");
        let incomplete_err = plan_property(
            &approver,
            &make_facts("setup", incomplete),
            &command(
                PmsPropertyOperation::AccountingApprove,
                PmsPropertyInput::AccountingApprove,
            ),
        )
        .unwrap_err();
        assert_eq!(incomplete_err.code, "PMS_SETUP_REQUIRED");
    }

    #[test]
    fn fees_and_online_prepare_approve_guards() {
        let preparer = make_actor("preparer", &["pms.accounting.prepare"]);
        let approver = make_actor("approver", &["pms.accounting.approve"]);
        let facts = make_facts("setup", config(None));
        let clash = plan_property(
            &preparer,
            &facts,
            &command(
                PmsPropertyOperation::BookingFeesPrepare,
                PmsPropertyInput::BookingFeesPrepare(PmsBookingFeesPrepareInput {
                    account: "acct-cash".into(),
                }),
            ),
        )
        .unwrap_err();
        assert_eq!(clash.code, "PMS_FEE_ACCOUNT_INVALID");
        let prepared = plan_property(
            &preparer,
            &facts,
            &command(
                PmsPropertyOperation::BookingFeesPrepare,
                PmsPropertyInput::BookingFeesPrepare(PmsBookingFeesPrepareInput {
                    account: "fee-acct".into(),
                }),
            ),
        )
        .unwrap();
        let stored: serde_json::Value = serde_json::from_str(&prepared.config_json).unwrap();
        assert_eq!(stored["bookingFees"]["account"], "fee-acct");
        assert_eq!(stored["bookingFees"]["approvedBy"], Value::Null);
        let with_facts = make_facts("setup", stored);
        let approved = plan_property(
            &approver,
            &with_facts,
            &command(
                PmsPropertyOperation::BookingFeesApprove,
                PmsPropertyInput::BookingFeesApprove,
            ),
        )
        .unwrap();
        let stored: serde_json::Value = serde_json::from_str(&approved.config_json).unwrap();
        assert_eq!(stored["bookingFees"]["approvedBy"], "approver");
        let dup = plan_property(
            &preparer,
            &facts,
            &command(
                PmsPropertyOperation::OnlineAccountingPrepare,
                PmsPropertyInput::OnlineAccountingPrepare(PmsOnlineAccountingPrepareInput {
                    refund_payable: "same".into(),
                    unallocated: "same".into(),
                }),
            ),
        )
        .unwrap_err();
        assert_eq!(dup.code, "PMS_ACCOUNTS_DISTINCT");
        let online = plan_property(
            &preparer,
            &facts,
            &command(
                PmsPropertyOperation::OnlineAccountingPrepare,
                PmsPropertyInput::OnlineAccountingPrepare(PmsOnlineAccountingPrepareInput {
                    refund_payable: "refund-acct".into(),
                    unallocated: "unalloc-acct".into(),
                }),
            ),
        )
        .unwrap();
        let stored: serde_json::Value = serde_json::from_str(&online.config_json).unwrap();
        assert_eq!(stored["onlineAccounting"]["refundPayable"], "refund-acct");
        let self_approve = plan_property(
            &preparer,
            &make_facts("setup", stored),
            &command(
                PmsPropertyOperation::OnlineAccountingApprove,
                PmsPropertyInput::OnlineAccountingApprove,
            ),
        )
        .unwrap_err();
        assert_eq!(self_approve.code, "PMS_INDEPENDENT_APPROVER");
    }

    #[test]
    fn property_enable_readiness() {
        let actor = make_actor("manager", &["pms.configure"]);
        let ready = make_facts("setup", config(Some("approver")));
        let plan = plan_property(
            &actor,
            &ready,
            &command(
                PmsPropertyOperation::PropertyEnable,
                PmsPropertyInput::PropertyEnable,
            ),
        )
        .unwrap();
        assert_eq!(plan.state, "open");
        let mut not_ready = make_facts("setup", config(None));
        not_ready.readiness.has_active_rates = false;
        let err = plan_property(
            &actor,
            &not_ready,
            &command(
                PmsPropertyOperation::PropertyEnable,
                PmsPropertyInput::PropertyEnable,
            ),
        )
        .unwrap_err();
        assert_eq!(err.code, "PMS_SETUP_REQUIRED");
        assert!(err.message.contains("Add a rate plan"));
        assert!(err.message.contains("Have Finance approve the setup"));
    }

    #[test]
    fn booking_save_gates_and_storage() {
        let actor = make_actor("manager", &["pms.configure"]);
        let mut facts = make_facts("open", config(Some("approver")));
        facts.rates = vec![PmsRecord {
            id: "rate-1".into(),
            kind: "rate".into(),
            version: 1,
            updated_at: 1,
            data: json!({ "market": "public", "typeId": "type-1", "active": true }),
        }];
        facts.room_types = vec![PmsRecord {
            id: "type-1".into(),
            kind: "room_type".into(),
            version: 1,
            updated_at: 1,
            data: json!({ "name": "Deluxe", "capacity": 2, "amenities": "" }),
        }];
        let settings = PmsBookingSettingsInput {
            published: true,
            description: "Nice hotel".into(),
            address: "1 Beach Road".into(),
            contact_email: "stay@example.com".into(),
            contact_phone: "555".into(),
            cancellation_days: 7,
            cancellation_time: "18:00".into(),
            images: None,
            room_content: vec![PmsRoomContentInput {
                type_id: "type-1".into(),
                description: " Sea view ".into(),
                images: None,
                beds: None,
                size_sqm: Some(42.5),
                amenities: None,
            }],
            rate_ids: vec!["rate-1".into()],
        };
        let plan = plan_property(
            &actor,
            &facts,
            &command(
                PmsPropertyOperation::BookingSave,
                PmsPropertyInput::BookingSave(settings),
            ),
        )
        .unwrap();
        let stored: serde_json::Value = serde_json::from_str(&plan.config_json).unwrap();
        assert_eq!(stored["booking"]["published"], true);
        assert_eq!(
            stored["booking"]["roomContent"][0]["description"],
            "Sea view"
        );
        assert_eq!(stored["booking"]["roomContent"][0]["sizeSqm"], 42.5);
        assert!(stored["booking"].get("images").is_none());
        let private = plan_property(
            &actor,
            &make_facts("open", config(Some("approver"))),
            &command(
                PmsPropertyOperation::BookingSave,
                PmsPropertyInput::BookingSave(PmsBookingSettingsInput {
                    published: false,
                    description: "Nice hotel".into(),
                    address: "1 Beach Road".into(),
                    contact_email: "stay@example.com".into(),
                    contact_phone: "555".into(),
                    cancellation_days: 7,
                    cancellation_time: "18:00".into(),
                    images: None,
                    room_content: Vec::new(),
                    rate_ids: vec!["rate-9".into()],
                }),
            ),
        )
        .unwrap_err();
        assert_eq!(private.code, "PMS_RECORD_NOT_FOUND");
    }

    #[test]
    fn gates_permissions_and_retry() {
        assert_eq!(
            PmsPropertyOperation::PropertyCreate.permission(),
            "pms.configure"
        );
        assert_eq!(
            PmsPropertyOperation::AccountingBootstrap.permission(),
            "pms.accounting.prepare"
        );
        assert_eq!(
            PmsPropertyOperation::AccountingApprove.permission(),
            "pms.accounting.approve"
        );
        assert_eq!(
            PmsPropertyOperation::OnlineAccountingPrepare.permission(),
            "pms.accounting.prepare"
        );
        let actor = make_actor("manager", &["pms.configure"]);
        let closing = make_facts("closing", config(Some("approver")));
        let blocked = plan_property(
            &actor,
            &closing,
            &command(
                PmsPropertyOperation::PropertySave,
                PmsPropertyInput::PropertySave(PmsPropertySaveInput {
                    name: "X".into(),
                    country: "TH".into(),
                    timezone: "Asia/Bangkok".into(),
                    check_in: "15:00".into(),
                    check_out: "11:00".into(),
                    cancellation_policy: String::new(),
                }),
            ),
        )
        .unwrap_err();
        assert_eq!(blocked.code, "PMS_DAY_CLOSING");
        let setup = make_facts("setup", config(Some("approver")));
        let retry_setup = plan_property(
            &actor,
            &setup,
            &command(
                PmsPropertyOperation::BookingRetryEmail,
                PmsPropertyInput::BookingRetryEmail(PmsBookingRetryInput {
                    id: "email-1".into(),
                }),
            ),
        )
        .unwrap_err();
        assert_eq!(retry_setup.code, "PMS_SETUP_REQUIRED");
        let open = make_facts("open", config(Some("approver")));
        let retry = plan_property(
            &actor,
            &open,
            &command(
                PmsPropertyOperation::BookingRetryEmail,
                PmsPropertyInput::BookingRetryEmail(PmsBookingRetryInput {
                    id: "email-1".into(),
                }),
            ),
        )
        .unwrap();
        assert_eq!(retry.retry_email_id.as_deref(), Some("email-1"));
        assert_eq!(retry.result.id, "property");
        assert_eq!(retry.result.version, 4);
        let denied_actor = make_actor("manager", &["pms.read"]);
        assert!(
            denied_actor
                .require_command(PmsPropertyOperation::PropertySave, NOW)
                .is_err()
        );
        let _ = NOW;
    }
}
