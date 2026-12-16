//! PMS staff-receipt cashier commands: retained `payment.receive` and
//! `payment.deposit` reduced to owner facts.
//!
//! The plan mirrors the retained engine case: open guest account, caller's
//! open shift for the business date, pending-refund guard, receipt entry
//! (`payment`/`deposit`), Finance posting pair (cash/bank/edc to
//! advance/deposit), advance-tax on the excess over due, advance allocation
//! against due with traced receipt funding, cash-shift increment for cash
//! tenders, and one receipt document effect. Finance journal posting and
//! document issuance are returned as declarative effects; this owner never
//! writes a Finance journal. The verified-bank-transfer engine branch is
//! reachable only through `payment.verify_transfer` (a separate aggregate)
//! and is not reproduced here: direct commands always run the shift check.
//!
//! One deliberate fail-closed boundary: when an advance allocation would
//! need to consume receipt funding whose budget depends on a corrected
//! (charge-reversed) allocation, the retained credit amount lives only in
//! Finance posted journals (snapshot-local hydration in TS). This domain
//! refuses with `PMS_CASHIER_RECEIPT_CREDIT_REQUIRED` instead of guessing
//! funding parts; affected accounts stay on the retained workspace until a
//! composition-side credit precompute lands (lead decision C2).
use super::room_board::{
    cp_len, ecma_trim, not_found, parse_date, record_not_found, PmsBoardActor, PmsPropertyRow,
    PmsRecord,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Retained `idField` limit (never trimmed) and `textField` limit (trimmed).
pub const MAX_ID: usize = 128;
pub const MAX_TEXT: usize = 2_000;
/// Retained `moneyField` (`0..=99999999999`) bound for every account amount.
pub const MAX_MONEY: i64 = 99_999_999_999;
/// Bounded per-account refund facts read by the retained `noRefund` guard.
pub const MAX_REFUNDS: usize = 500;
/// Bounded complete entry history read for receipt-funding allocation.
pub const MAX_ENTRIES: usize = 2_000;
/// Bounded `refundHolds` parts stored on one guest account.
pub const MAX_HOLDS: usize = 500;

/// The retained staff-receipt cashier family. Both operations share one
/// input shape in the retained engine; `Deposit` is the security pocket.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsCashierOperation {
    Receive,
    Deposit,
}

impl PmsCashierOperation {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "payment.receive" => Some(Self::Receive),
            "payment.deposit" => Some(Self::Deposit),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Receive => "payment.receive",
            Self::Deposit => "payment.deposit",
        }
    }

    /// Retained receipt, audit and outbox operation (`pms.${op}`).
    pub fn receipt_operation(self) -> &'static str {
        match self {
            Self::Receive => "pms.payment.receive",
            Self::Deposit => "pms.payment.deposit",
        }
    }

    /// Retained `operationPermission`: every `payment.*` operation needs
    /// `pms.cashier` (domain/pms-model.ts payment. branch). Composition
    /// still resolves and revalidates the permission.
    pub fn permission(self) -> &'static str {
        "pms.cashier"
    }

    /// Record family written by the command (the receipt entry).
    pub fn aggregate(self) -> &'static str {
        "entry"
    }
}

/// Retained tender enum (`z.enum(["cash","transfer","edc"])`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsCashierMethod {
    Cash,
    Transfer,
    Edc,
}

impl PmsCashierMethod {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "cash" => Some(Self::Cash),
            "transfer" => Some(Self::Transfer),
            "edc" => Some(Self::Edc),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Transfer => "transfer",
            Self::Edc => "edc",
        }
    }

    /// Property-config account key the receipt pair debits.
    pub fn account_key(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Transfer => "bank",
            Self::Edc => "edc",
        }
    }
}

/// Retained shared input of `payment.receive`/`payment.deposit`.
#[derive(Clone, Debug)]
pub struct PmsCashierInput {
    pub guest_account_id: String,
    pub amount: i64,
    pub method: PmsCashierMethod,
    pub reference: String,
    pub shift_id: String,
}

#[derive(Clone, Debug)]
pub struct PmsCashierCommand {
    pub operation: PmsCashierOperation,
    pub property_id: String,
    /// Current `pms_properties.version`. Required: this command family never
    /// accepts a stale property snapshot.
    pub expected_version: i64,
    pub input: PmsCashierInput,
}

impl PmsCashierCommand {
    pub fn operation(&self) -> PmsCashierOperation {
        self.operation
    }

    /// Retained `textField` trim for the reference. Ids are never trimmed.
    pub fn normalize(&mut self) {
        self.input.reference = ecma_trim(&self.input.reference).to_owned();
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.property_id)
            || self.expected_version < 1
            || !valid_id(&self.input.guest_account_id)
            || !(1..=MAX_MONEY).contains(&self.input.amount)
            || !valid_id(&self.input.shift_id)
            || !valid_reference(&self.input.reference)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && cp_len(value) <= MAX_ID && !value.chars().any(char::is_control)
}

/// Retained `textField.default("")`: trimmed, at most MAX_TEXT, may be empty.
fn valid_reference(value: &str) -> bool {
    let value = ecma_trim(value);
    cp_len(value) <= MAX_TEXT && !value.chars().any(char::is_control)
}

fn valid_money(value: i64) -> bool {
    (0..=MAX_MONEY).contains(&value)
}

fn valid_signed_money(value: i64) -> bool {
    value.unsigned_abs() <= MAX_MONEY.unsigned_abs()
}

fn checked_total(net: i64, service: i64, tax: i64) -> Option<i64> {
    net.checked_add(service)?.checked_add(tax)
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_CASHIER_REQUEST_INVALID",
        "Use one bounded staff receipt with the current hotel version.",
    )
}

pub fn record_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_CASHIER_RECORD_INVALID",
        "The cashier record could not be read safely.",
    )
}

pub fn read_limit(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "PMS_CASHIER_READ_LIMIT", message)
}

/// Explicit fail-closed contract for the correction-credit funding path
/// (see module docs). Never fabricates traced funding parts.
pub fn receipt_credit_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_CASHIER_RECEIPT_CREDIT_REQUIRED",
        "Receipt allocation needs Finance credit evidence that is not available here.",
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
/// permissions, module and work-context expiry; the assignment facts are
/// retained receipt evidence without granting anything.
#[derive(Clone, Debug)]
pub struct PmsCashierActor {
    pub board: PmsBoardActor,
    pub assignment_id: String,
    pub role: String,
    pub revision: i64,
    pub assignment_version: i64,
}

impl PmsCashierActor {
    /// Mirror of the retained workspace gate (read permission, module, branch
    /// area, unexpired work context) followed by the retained
    /// `operationPermission` for this operation.
    pub fn require_command(
        &self,
        operation: PmsCashierOperation,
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
pub struct PmsCashierResult {
    pub id: String,
    pub account_id: String,
    pub property_id: String,
    pub version: i64,
    pub state: String,
    pub due: i64,
    pub advance: i64,
    pub deposit: i64,
}

/// One Finance journal line. Accounts are the retained PMS account keys.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsCashierPostingLine {
    pub account: String,
    pub debit: i64,
    pub credit: i64,
}

/// One balanced Finance journal the caller must post as `source`
/// (retained `${entryId}:${suffix}`), mirroring `PmsPosting`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsCashierPosting {
    pub source: String,
    pub record_id: String,
    pub date: String,
    pub lines: Vec<PmsCashierPostingLine>,
}

/// Receipt document the caller must issue through the Finance owner.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsCashierDocument {
    pub id: String,
    pub kind: String,
    pub guest_account_id: String,
    pub entry_id: String,
    pub amount: i64,
}

/// Declarative Finance effects of one receipt command.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsCashierEffects {
    pub postings: Vec<PmsCashierPosting>,
    pub documents: Vec<PmsCashierDocument>,
}

/// Authoritative owner snapshot loaded under the property row lock. Every
/// list is bounded. `entries` is the account's complete entry history in
/// any order (the domain sorts); `refunds` is every refund record of the
/// account (states are judged by `no_refund` / pocket fallback).
#[derive(Clone, Debug)]
pub struct PmsCashierFacts {
    pub property: PmsPropertyRow,
    pub account: Option<PmsRecord>,
    pub shift: Option<PmsRecord>,
    pub entries: Vec<PmsRecord>,
    pub refunds: Vec<PmsRecord>,
}

impl PmsCashierFacts {
    pub fn empty(property: PmsPropertyRow) -> Self {
        Self {
            property,
            account: None,
            shift: None,
            entries: Vec::new(),
            refunds: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PmsCashierPlan {
    pub result: PmsCashierResult,
    /// Updated target account.
    pub account: Option<PmsRecord>,
    /// New receipt entry (`payment` or `deposit` kind).
    pub new_entry: Option<PmsRecord>,
    /// New advance-allocation entry (`payment.receive` with due only).
    pub new_allocation_entry: Option<PmsRecord>,
    /// Updated shift (`method == cash` only; cash is incremented).
    pub shift: Option<PmsRecord>,
    /// Declarative Finance effects posted by composition on this unit.
    pub effects: PmsCashierEffects,
    /// Property version after this command. Audit/outbox rows use this version.
    pub property_version: i64,
}

#[derive(Clone, Debug)]
struct RefundHold {
    entry_id: String,
    amount: i64,
    pocket: String,
}

#[derive(Clone, Debug)]
struct AccountFacts {
    state: String,
    due: i64,
    advance: i64,
    advance_tax: i64,
    deposit: i64,
    refund_reserved: i64,
    deposit_refund_reserved: i64,
    holds: Vec<RefundHold>,
}

impl AccountFacts {
    fn read(record: &PmsRecord) -> Result<Self, BusinessError> {
        if record.kind != "guest_account" {
            return Err(record_invalid());
        }
        let data = record.data.as_object().ok_or_else(record_invalid)?;
        if !valid_name_text(&text(data, "name")?) {
            return Err(record_invalid());
        }
        // Retained linkage fields must be present strings; they are preserved,
        // never rewritten by this command family.
        let _guest_id = text(data, "guestId")?;
        let _reservation_id = text(data, "reservationId")?;
        let state = text(data, "state")?;
        if !matches!(state.as_str(), "open" | "credit" | "closed") {
            return Err(record_invalid());
        }
        Ok(Self {
            state,
            due: money(data, "due")?,
            advance: money(data, "advance")?,
            advance_tax: money(data, "advanceTax")?,
            deposit: money(data, "deposit")?,
            refund_reserved: optional_money(data, "refundReserved")?,
            deposit_refund_reserved: optional_money(data, "depositRefundReserved")?,
            holds: refund_holds(data)?,
        })
    }

    fn is_open(&self) -> bool {
        matches!(self.state.as_str(), "open" | "credit")
    }
}

fn valid_name_text(value: &str) -> bool {
    (1..=MAX_TEXT).contains(&cp_len(ecma_trim(value)))
}

fn refund_holds(
    data: &serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<RefundHold>, BusinessError> {
    let Some(values) = data.get("refundHolds") else {
        return Ok(Vec::new());
    };
    let values = values.as_array().ok_or_else(record_invalid)?;
    if values.len() > MAX_HOLDS {
        return Err(record_invalid());
    }
    let mut holds = Vec::with_capacity(values.len());
    for value in values {
        let part = value.as_object().ok_or_else(record_invalid)?;
        let entry_id = text(part, "entryId")?;
        let pocket = text(part, "pocket")?;
        if !valid_id(&entry_id) || !matches!(pocket.as_str(), "advance" | "deposit") {
            return Err(record_invalid());
        }
        holds.push(RefundHold {
            entry_id,
            amount: money(part, "amount")?,
            pocket,
        });
    }
    Ok(holds)
}

#[derive(Clone, Debug)]
struct ShiftFacts {
    state: String,
    user_id: String,
    date: String,
    cash: i64,
}

impl ShiftFacts {
    fn read(record: &PmsRecord) -> Result<Self, BusinessError> {
        if record.kind != "shift" {
            return Err(record_invalid());
        }
        let data = record.data.as_object().ok_or_else(record_invalid)?;
        let state = text(data, "state")?;
        if !matches!(state.as_str(), "open" | "closed" | "reviewed") {
            return Err(record_invalid());
        }
        let cash = data
            .get("cash")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(record_invalid)?;
        if cash < 0 {
            return Err(record_invalid());
        }
        Ok(Self {
            state,
            user_id: text(data, "userId")?,
            date: text(data, "date")?,
            cash,
        })
    }
}

#[derive(Clone, Debug)]
struct EntryFacts {
    id: String,
    kind: String,
    description: String,
    total: i64,
    method: String,
    reference: String,
    at: i64,
    funding: Vec<(String, i64)>,
    refund_pocket: Option<String>,
    original_id: String,
}

impl EntryFacts {
    fn read(record: &PmsRecord) -> Result<Self, BusinessError> {
        if record.kind != "entry" {
            return Err(record_invalid());
        }
        let data = record.data.as_object().ok_or_else(record_invalid)?;
        let kind = text(data, "kind")?;
        if !matches!(
            kind.as_str(),
            "charge" | "payment" | "allocation" | "refund" | "adjustment" | "transfer" | "deposit"
        ) {
            return Err(record_invalid());
        }
        if !valid_id(&text(data, "guestAccountId")?) {
            return Err(record_invalid());
        }
        let net = signed_money(data, "net")?;
        let service = signed_money(data, "service")?;
        let tax = signed_money(data, "tax")?;
        let total = signed_money(data, "total")?;
        if checked_total(net, service, tax) != Some(total) {
            return Err(record_invalid());
        }
        let at = data
            .get("at")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(record_invalid)?;
        if at < 0 {
            return Err(record_invalid());
        }
        let refund_pocket = match data.get("refundPocket") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(pocket))
                if matches!(pocket.as_str(), "advance" | "deposit") =>
            {
                Some(pocket.clone())
            }
            Some(_) => return Err(record_invalid()),
        };
        Ok(Self {
            id: record.id.clone(),
            kind,
            description: text(data, "description")?,
            total,
            method: optional_text(data, "method"),
            reference: optional_text(data, "reference"),
            at,
            funding: funding_parts(data)?,
            refund_pocket,
            original_id: optional_text(data, "originalId"),
        })
    }
}

fn funding_parts(
    data: &serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<(String, i64)>, BusinessError> {
    let Some(values) = data.get("funding") else {
        return Ok(Vec::new());
    };
    let values = values.as_array().ok_or_else(record_invalid)?;
    let mut parts = Vec::with_capacity(values.len());
    for value in values {
        let part = value.as_object().ok_or_else(record_invalid)?;
        let entry_id = text(part, "entryId")?;
        let amount = money(part, "amount")?;
        if !valid_id(&entry_id) || amount <= 0 {
            return Err(record_invalid());
        }
        parts.push((entry_id, amount));
    }
    Ok(parts)
}

fn text(
    data: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
) -> Result<String, BusinessError> {
    data.get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(record_invalid)
}

fn optional_text(data: &serde_json::Map<String, serde_json::Value>, key: &'static str) -> String {
    data.get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn money(
    data: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
) -> Result<i64, BusinessError> {
    let value = data
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(record_invalid)?;
    if !valid_money(value) {
        return Err(record_invalid());
    }
    Ok(value)
}

fn signed_money(
    data: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
) -> Result<i64, BusinessError> {
    let value = data
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(record_invalid)?;
    if !valid_signed_money(value) {
        return Err(record_invalid());
    }
    Ok(value)
}

fn optional_money(
    data: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
) -> Result<i64, BusinessError> {
    match data.get(key) {
        None | Some(serde_json::Value::Null) => Ok(0),
        Some(serde_json::Value::Number(value)) => {
            let value = value.as_i64().ok_or_else(record_invalid)?;
            if !valid_money(value) {
                return Err(record_invalid());
            }
            Ok(value)
        }
        Some(_) => Err(record_invalid()),
    }
}

/// Retained `proportion(value, numerator, denominator)`: round-half-up
/// integer proportion (domain/pms-model.ts), overflow-safe via i128.
pub fn proportion(value: i64, numerator: i64, denominator: i64) -> Result<i64, BusinessError> {
    if value < 0 || numerator < 0 || denominator <= 0 {
        return Err(record_invalid());
    }
    let result = (i128::from(value) * i128::from(numerator) + i128::from(denominator) / 2)
        / i128::from(denominator);
    i64::try_from(result)
        .ok()
        .filter(|value| valid_money(*value))
        .ok_or_else(record_invalid)
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PropertyConfig {
    #[serde(default)]
    tax_bps: i64,
    #[serde(default)]
    advance_tax: bool,
}

fn property_config(property: &PmsPropertyRow) -> Result<PropertyConfig, BusinessError> {
    let config: PropertyConfig =
        serde_json::from_str(&property.config_json).map_err(|_| record_invalid())?;
    if !(0..=10_000).contains(&config.tax_bps) {
        return Err(record_invalid());
    }
    Ok(config)
}

fn require_approved_chart(property: &PmsPropertyRow) -> Result<(), BusinessError> {
    let value: serde_json::Value =
        serde_json::from_str(&property.config_json).map_err(|_| record_invalid())?;
    let approved = value
        .get("approvedBy")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|value| !ecma_trim(value).is_empty());
    if !approved {
        return Err(conflict(
            "PMS_SETUP_REQUIRED",
            "Have Finance approve the chart of accounts first",
        ));
    }
    Ok(())
}

fn open_account(facts: &PmsCashierFacts) -> Result<(PmsRecord, AccountFacts), BusinessError> {
    let record = facts.account.clone().ok_or_else(record_not_found)?;
    let account = AccountFacts::read(&record)?;
    if !account.is_open() {
        return Err(conflict("PMS_GUEST_ACCOUNT_CLOSED", "The bill is closed"));
    }
    Ok((record, account))
}

fn no_refund(account: &AccountFacts, refunds: &[PmsRecord]) -> Result<(), BusinessError> {
    if account.refund_reserved > 0 || account.deposit_refund_reserved > 0 {
        return Err(conflict(
            "PMS_REFUND_PENDING",
            "Complete pending refunds first",
        ));
    }
    for refund in refunds {
        let data = refund.data.as_object().ok_or_else(record_invalid)?;
        if refund.kind != "refund" {
            return Err(record_invalid());
        }
        let state = text(data, "state")?;
        if !matches!(
            state.as_str(),
            "requested" | "approved" | "rejected" | "paid"
        ) {
            return Err(record_invalid());
        }
        if matches!(state.as_str(), "requested" | "approved") {
            return Err(conflict(
                "PMS_REFUND_PENDING",
                "Complete pending refunds first",
            ));
        }
    }
    Ok(())
}

/// Retained `shift(id)` check (direct path only; see module docs).
fn require_shift(
    facts: &PmsCashierFacts,
    actor: &PmsCashierActor,
    shift_id: &str,
) -> Result<(PmsRecord, ShiftFacts), BusinessError> {
    let record = facts.shift.clone().ok_or_else(record_not_found)?;
    if record.id != shift_id {
        return Err(record_not_found());
    }
    let shift = ShiftFacts::read(&record)?;
    if shift.state != "open"
        || shift.user_id != actor.board.user_id
        || shift.date != facts.property.business_date
    {
        return Err(conflict(
            "PMS_SHIFT_REQUIRED",
            "Open your shift for the current business date first",
        ));
    }
    Ok((record, shift))
}

fn touch(record: &mut PmsRecord, now: i64) {
    record.version += 1;
    record.updated_at = now;
}

/// Deterministic identity for a record this family creates. The retained
/// engine mints a UUID; deriving it from the retained command key keeps one
/// key on one record. Scopes differ per created record kind (receipt entry,
/// allocation entry, receipt document) so ids never collide within a key.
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

fn account_result(
    id: String,
    account_id: String,
    property_id: &str,
    version: i64,
    facts: &AccountFacts,
) -> PmsCashierResult {
    PmsCashierResult {
        id,
        account_id,
        property_id: property_id.to_owned(),
        version,
        state: facts.state.clone(),
        due: facts.due,
        advance: facts.advance,
        deposit: facts.deposit,
    }
}

fn require_money(value: i64) -> Result<i64, BusinessError> {
    if !valid_money(value) {
        return Err(record_invalid());
    }
    Ok(value)
}

/// Insertion-ordered receipt budget map (retained JS `Map` semantics):
/// subtracting an unknown entry creates its (negative) budget slot.
fn subtract(budget: &mut Vec<(String, i64)>, parts: &[(String, i64)]) {
    for (entry_id, amount) in parts {
        match budget.iter_mut().find(|(id, _)| id == entry_id) {
            Some((_, balance)) => *balance -= amount,
            None => budget.push((entry_id.clone(), -amount)),
        }
    }
}

fn refund_pocket(entry: &EntryFacts, refunds: &[PmsRecord]) -> String {
    if let Some(pocket) = &entry.refund_pocket {
        return pocket.clone();
    }
    let pocket = refunds
        .iter()
        .find(|refund| refund.id == entry.original_id)
        .and_then(|refund| refund.data.as_object())
        .and_then(|data| data.get("pocket"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("advance");
    if matches!(pocket, "advance" | "deposit") {
        pocket.to_owned()
    } else {
        "advance".to_owned()
    }
}

/// Port of retained `availableReceiptSources(..., "advance")` WITHOUT the
/// correction-credit release loop (see module docs): deposit-application
/// and refund/liability funding subtractions, traced or FIFO allocation
/// subtractions, then `refundHolds`. The caller fails closed before this
/// when a correction-reversed allocation could change the budgets.
fn available_advance_sources(
    entries: &[EntryFacts],
    account: &AccountFacts,
    refunds: &[PmsRecord],
) -> Vec<(String, i64)> {
    let mut sorted: Vec<&EntryFacts> = entries.iter().collect();
    sorted.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id)));
    let mut advance: Vec<(String, i64)> = Vec::new();
    let mut deposit: Vec<(String, i64)> = Vec::new();
    for entry in &sorted {
        if entry.kind == "payment" && entry.reference != "deposit-application" {
            advance.push((entry.id.clone(), entry.total));
        } else if entry.kind == "deposit" {
            deposit.push((entry.id.clone(), entry.total));
        }
    }
    for entry in &sorted {
        if entry.reference == "deposit-application" {
            subtract(&mut deposit, &entry.funding);
        } else if entry.description == "payment.refund_liability"
            || (entry.kind == "refund" && entry.description != "payment.refund_settle")
        {
            let parts = entry.funding.clone();
            if refund_pocket(entry, refunds) == "deposit" {
                subtract(&mut deposit, &parts);
            } else {
                subtract(&mut advance, &parts);
            }
        } else if entry.kind == "allocation" && entry.description == "Allocate advance payment" {
            if !entry.funding.is_empty() {
                let parts = entry.funding.clone();
                subtract(&mut advance, &parts);
            } else {
                let mut remaining = entry.total;
                for (_, balance) in advance.iter_mut() {
                    let take = remaining.min((*balance).max(0));
                    *balance -= take;
                    remaining -= take;
                    if remaining == 0 {
                        break;
                    }
                }
            }
        }
    }
    let holds: Vec<(String, i64)> = account
        .holds
        .iter()
        .filter(|hold| hold.pocket == "advance")
        .map(|hold| (hold.entry_id.clone(), hold.amount))
        .collect();
    subtract(&mut advance, &holds);
    advance.retain(|(_, amount)| *amount > 0);
    advance
}

/// Retained `funding(...)` walk over the advance sources.
fn traced_funding(
    sources: &[(String, i64)],
    amount: i64,
) -> Result<Vec<(String, i64)>, BusinessError> {
    let mut remaining = amount;
    let mut parts = Vec::new();
    for (entry_id, available) in sources {
        let take = remaining.min(*available);
        if take > 0 {
            parts.push((entry_id.clone(), take));
            remaining -= take;
        }
        if remaining == 0 {
            break;
        }
    }
    if remaining != 0 {
        return Err(conflict(
            "PMS_RECEIPT_TRACE_REQUIRED",
            "Original payment receipts do not cover the full amount",
        ));
    }
    Ok(parts)
}

/// True when the history contains a charge-reversal adjustment whose
/// released allocation credit (Finance-hydrated in TS) could change the
/// advance budgets above.
fn needs_receipt_credit(entries: &[EntryFacts]) -> bool {
    entries
        .iter()
        .any(|entry| entry.kind == "adjustment" && entry.total < 0 && !entry.original_id.is_empty())
}

fn pair(debit: &str, credit: &str, amount: i64) -> Vec<PmsCashierPostingLine> {
    vec![
        PmsCashierPostingLine {
            account: debit.to_owned(),
            debit: amount,
            credit: 0,
        },
        PmsCashierPostingLine {
            account: credit.to_owned(),
            debit: 0,
            credit: amount,
        },
    ]
}

/// Retained `post()` zero-line filter: an all-zero journal is no posting.
/// Pairs built here are balanced by construction.
fn posting(
    source: String,
    record_id: &str,
    date: &str,
    lines: Vec<PmsCashierPostingLine>,
) -> Option<PmsCashierPosting> {
    let lines: Vec<PmsCashierPostingLine> = lines
        .into_iter()
        .filter(|line| line.debit != 0 || line.credit != 0)
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(PmsCashierPosting {
        source,
        record_id: record_id.to_owned(),
        date: date.to_owned(),
        lines,
    })
}

fn receipt_entry(
    id: String,
    input: &PmsCashierInput,
    operation: PmsCashierOperation,
    business_date: &str,
    actor_id: &str,
    now: i64,
) -> PmsRecord {
    let security = operation == PmsCashierOperation::Deposit;
    PmsRecord {
        id,
        kind: "entry".to_owned(),
        version: 1,
        updated_at: now,
        data: serde_json::json!({
            "guestAccountId": input.guest_account_id,
            "stayId": "",
            "date": business_date,
            "kind": if security { "deposit" } else { "payment" },
            "description": if security { "Damage deposit" } else { "Room payment" },
            "net": 0,
            "service": 0,
            "tax": 0,
            "total": input.amount,
            "method": input.method.as_str(),
            "reference": input.reference,
            "sourceKey": "",
            "originalId": "",
            "shiftId": input.shift_id,
            "actorId": actor_id,
            "at": now,
        }),
    }
}

fn allocation_entry(
    id: String,
    account_id: &str,
    business_date: &str,
    funding: &[(String, i64)],
    total: i64,
    tax: i64,
    actor_id: &str,
    now: i64,
) -> PmsRecord {
    PmsRecord {
        id,
        kind: "entry".to_owned(),
        version: 1,
        updated_at: now,
        data: serde_json::json!({
            "guestAccountId": account_id,
            "stayId": "",
            "date": business_date,
            "kind": "allocation",
            "description": "Allocate advance payment",
            "net": 0,
            "service": 0,
            "tax": tax,
            "total": total,
            "method": "",
            "reference": "",
            "sourceKey": "",
            "originalId": "",
            "shiftId": "",
            "actorId": actor_id,
            "at": now,
            "funding": funding
                .iter()
                .map(|(entry_id, amount)| serde_json::json!({"entryId": entry_id, "amount": amount}))
                .collect::<Vec<_>>(),
        }),
    }
}

/// Plan one retained staff-receipt command. The property row is already
/// locked and `command.expected_version` must match it. Every stored fact
/// is validated before any row is written, so malformed owner data fails
/// closed instead of inventing a balance.
pub fn plan_cashier(
    actor: &PmsCashierActor,
    key: &CommandKey,
    facts: &PmsCashierFacts,
    command: &PmsCashierCommand,
    now: i64,
) -> Result<PmsCashierPlan, BusinessError> {
    let mut command = command.clone();
    command.normalize();
    command.validate()?;
    let command = &command;
    let input = &command.input;
    if facts.property.id != command.property_id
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
    match facts.property.state.as_str() {
        "open" => {}
        "closing" => {
            return Err(conflict(
                "PMS_DAY_CLOSING",
                "Day close is in progress. Please wait for it to finish",
            ));
        }
        "setup" => {
            return Err(conflict(
                "PMS_SETUP_REQUIRED",
                "Review readiness and open the hotel first",
            ));
        }
        _ => return Err(record_invalid()),
    }
    if facts.entries.len() > MAX_ENTRIES || facts.refunds.len() > MAX_REFUNDS {
        return Err(read_limit(
            "The guest account has more receipt facts than this command can read.",
        ));
    }
    // Retained order: reference need before account/shift/refund guards.
    if input.method != PmsCashierMethod::Cash && input.reference.is_empty() {
        return Err(conflict(
            "PMS_REFERENCE_REQUIRED",
            "Enter the transfer or EDC reference",
        ));
    }
    let (mut account_record, account) = open_account(facts)?;
    if account_record.id != input.guest_account_id {
        return Err(record_not_found());
    }
    let (mut shift_record, shift) = require_shift(facts, actor, &input.shift_id)?;
    no_refund(&account, &facts.refunds)?;
    let mut entry_facts: Vec<EntryFacts> = facts
        .entries
        .iter()
        .map(EntryFacts::read)
        .collect::<Result<Vec<_>, _>>()?;
    require_approved_chart(&facts.property)?;
    let config = property_config(&facts.property)?;
    let property_version = facts.property.version + 1;
    let security = command.operation == PmsCashierOperation::Deposit;
    let entry_id = created_record_id("entry", key, &facts.property.id, &input.guest_account_id);
    let mut effects = PmsCashierEffects::default();
    effects.postings.push(
        posting(
            format!("{entry_id}:receipt"),
            &entry_id,
            &facts.property.business_date,
            pair(
                input.method.account_key(),
                if security { "deposit" } else { "advance" },
                input.amount,
            ),
        )
        .ok_or_else(record_invalid)?,
    );
    let mut after = account.clone();
    let mut allocation: Option<PmsRecord> = None;
    if security {
        after.deposit = require_money(
            after
                .deposit
                .checked_add(input.amount)
                .ok_or_else(record_invalid)?,
        )?;
    } else {
        let excess = (input.amount - account.due).max(0);
        let prepaid_tax = if config.advance_tax {
            proportion(excess, config.tax_bps, 10_000 + config.tax_bps)?
        } else {
            0
        };
        after.advance = require_money(
            after
                .advance
                .checked_add(input.amount)
                .ok_or_else(record_invalid)?,
        )?;
        after.advance_tax = require_money(
            after
                .advance_tax
                .checked_add(prepaid_tax)
                .ok_or_else(record_invalid)?,
        )?;
        if let Some(tax_posting) = posting(
            format!("{entry_id}:advance-tax"),
            &entry_id,
            &facts.property.business_date,
            pair("prepaidTax", "tax", prepaid_tax),
        ) {
            effects.postings.push(tax_posting);
        }
        // Retained allocate(): the new receipt entry is already in the
        // snapshot, so its own budget funds the allocation it triggers.
        let available = after.advance.saturating_sub(after.refund_reserved);
        let amount = after.due.min(available).max(0);
        if amount > 0 {
            if needs_receipt_credit(&entry_facts) {
                return Err(receipt_credit_required());
            }
            entry_facts.push(EntryFacts {
                id: entry_id.clone(),
                kind: "payment".to_owned(),
                description: "Room payment".to_owned(),
                total: input.amount,
                method: input.method.as_str().to_owned(),
                reference: input.reference.clone(),
                at: now,
                funding: Vec::new(),
                refund_pocket: None,
                original_id: String::new(),
            });
            let tax = if amount == after.advance {
                after.advance_tax
            } else {
                proportion(after.advance_tax, amount, after.advance)?
            };
            let sources = available_advance_sources(&entry_facts, &account, &facts.refunds);
            let funding = traced_funding(&sources, amount)?;
            let allocation_id = created_record_id(
                "entry",
                key,
                &facts.property.id,
                &format!("allocation:{}", input.guest_account_id),
            );
            if allocation_id == entry_id {
                return Err(record_invalid());
            }
            let mut lines = pair("advance", "receivable", amount);
            lines.extend(pair("tax", "prepaidTax", tax));
            effects.postings.push(
                posting(
                    format!("{allocation_id}:allocation"),
                    &allocation_id,
                    &facts.property.business_date,
                    lines,
                )
                .ok_or_else(record_invalid)?,
            );
            allocation = Some(allocation_entry(
                allocation_id,
                &input.guest_account_id,
                &facts.property.business_date,
                &funding,
                amount,
                tax,
                &actor.board.user_id,
                now,
            ));
            after.advance -= amount;
            after.advance_tax -= tax;
            after.due -= amount;
        }
    }
    account_record.data["due"] = serde_json::Value::from(after.due);
    account_record.data["advance"] = serde_json::Value::from(after.advance);
    account_record.data["advanceTax"] = serde_json::Value::from(after.advance_tax);
    account_record.data["deposit"] = serde_json::Value::from(after.deposit);
    // One touch: the retained engine touches twice when allocating, but the
    // Rust optimistic update binds version-1 (guest_account precedent).
    touch(&mut account_record, now);
    let mut shift_update: Option<PmsRecord> = None;
    if input.method == PmsCashierMethod::Cash {
        let cash = shift
            .cash
            .checked_add(input.amount)
            .ok_or_else(record_invalid)?;
        shift_record.data["cash"] = serde_json::Value::from(cash);
        touch(&mut shift_record, now);
        shift_update = Some(shift_record);
    }
    effects.documents.push(PmsCashierDocument {
        id: created_record_id("receipt", key, &facts.property.id, &input.guest_account_id),
        kind: "receipt".to_owned(),
        guest_account_id: input.guest_account_id.clone(),
        entry_id: entry_id.clone(),
        amount: input.amount,
    });
    let result = account_result(
        entry_id.clone(),
        input.guest_account_id.clone(),
        &facts.property.id,
        property_version,
        &after,
    );
    if result.id.is_empty() || result.account_id.is_empty() {
        return Err(record_invalid());
    }
    Ok(PmsCashierPlan {
        result,
        account: Some(account_record),
        new_entry: Some(receipt_entry(
            entry_id,
            input,
            command.operation,
            &facts.property.business_date,
            &actor.board.user_id,
            now,
        )),
        new_allocation_entry: allocation,
        shift: shift_update,
        effects,
        property_version,
    })
}
