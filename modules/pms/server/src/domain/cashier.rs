//! PMS cashier credit and shift commands.
//!
//! These rules are the retained `credit.request`, `credit.approve`,
//! `credit.reject`, `shift.open`, `shift.close`, `shift.review` and
//! `cash.move` transitions (`modules/pms/ui/src/lib/pms-engine.ts`)
//! reduced to owner facts: the property row, the target `credit` or
//! `shift` record, and (for `shift.open`) the actor's open shifts. They
//! never read a Finance journal or a People projection; the approver
//! independence check uses the linked-person aliases composition binds
//! on the actor, mirroring the retained `samePerson`.
//!
//! Journal posting stays a Finance port: `cash.move` and a nonzero
//! `shift.review` variance carry their balanced posting lines on the
//! plan (and the outbox payload) instead of writing journals here, and
//! both fail closed with `PMS_SETUP_REQUIRED` while the property chart
//! is unapproved, exactly as the retained `post()` gate does. A command
//! result is a property receipt version, never a permission proof.
use super::pms_workspace_command::permission;
use super::room_board::{
    PmsBoardActor, PmsPropertyRow, PmsRecord, cp_len, ecma_trim, not_found, parse_date,
    record_not_found,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Retained `idField` limit (never trimmed) and `textField` limit (trimmed).
pub const MAX_ID: usize = 128;
pub const MAX_TEXT: usize = 2_000;
/// Retained `moneyField` (`0..=99999999999`) bound for every cash amount.
pub const MAX_MONEY: i64 = 99_999_999_999;
/// Retained `cash.move` amount bound (`-999999999..=999999999`, nonzero).
pub const MAX_CASH_MOVE: i64 = 999_999_999;
/// Bounded open-shift facts read for the `shift.open` guard.
pub const MAX_OPEN_SHIFTS: usize = 500;
/// Bounded retained cash movements on one shift record.
pub const MAX_MOVEMENTS: usize = 500;

/// The retained cashier credit/shift command family.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsCashierOperation {
    CreditRequest,
    CreditApprove,
    CreditReject,
    ShiftOpen,
    ShiftClose,
    ShiftReview,
    CashMove,
}

impl PmsCashierOperation {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "credit.request" => Some(Self::CreditRequest),
            "credit.approve" => Some(Self::CreditApprove),
            "credit.reject" => Some(Self::CreditReject),
            "shift.open" => Some(Self::ShiftOpen),
            "shift.close" => Some(Self::ShiftClose),
            "shift.review" => Some(Self::ShiftReview),
            "cash.move" => Some(Self::CashMove),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::CreditRequest => "credit.request",
            Self::CreditApprove => "credit.approve",
            Self::CreditReject => "credit.reject",
            Self::ShiftOpen => "shift.open",
            Self::ShiftClose => "shift.close",
            Self::ShiftReview => "shift.review",
            Self::CashMove => "cash.move",
        }
    }

    /// Retained receipt, audit and outbox operation (`pms.${op}`).
    pub fn receipt_operation(self) -> &'static str {
        match self {
            Self::CreditRequest => "pms.credit.request",
            Self::CreditApprove => "pms.credit.approve",
            Self::CreditReject => "pms.credit.reject",
            Self::ShiftOpen => "pms.shift.open",
            Self::ShiftClose => "pms.shift.close",
            Self::ShiftReview => "pms.shift.review",
            Self::CashMove => "pms.cash.move",
        }
    }

    /// Retained `operationPermission` for this operation.
    pub fn permission(self) -> &'static str {
        permission(self.as_str())
    }

    /// Record family written by the command.
    pub fn aggregate(self) -> &'static str {
        match self {
            Self::CreditRequest | Self::CreditApprove | Self::CreditReject => "credit",
            Self::ShiftOpen | Self::ShiftClose | Self::ShiftReview | Self::CashMove => "shift",
        }
    }

    /// Whether the retained transition posts a journal line pair.
    pub fn posts(self) -> bool {
        matches!(self, Self::CashMove | Self::ShiftReview)
    }
}

/// Retained `credit.request` input.
#[derive(Clone, Debug)]
pub struct PmsCreditRequestInput {
    pub party_id: String,
    pub limit: i64,
    pub terms: i64,
}

/// Retained `credit.approve` / `credit.reject` input.
#[derive(Clone, Debug)]
pub struct PmsCreditDecisionInput {
    pub credit_id: String,
}

/// Retained `shift.open` input.
#[derive(Clone, Debug)]
pub struct PmsShiftOpenInput {
    pub name: String,
    pub opening: i64,
}

/// Retained `shift.close` input.
#[derive(Clone, Debug)]
pub struct PmsShiftCloseInput {
    pub shift_id: String,
    pub counted: i64,
    pub handover: String,
}

/// Retained `shift.review` input.
#[derive(Clone, Debug)]
pub struct PmsShiftReviewInput {
    pub shift_id: String,
}

/// Retained `cash.move` input.
#[derive(Clone, Debug)]
pub struct PmsCashMoveInput {
    pub shift_id: String,
    pub amount: i64,
    pub reason: String,
}

/// One typed input per operation. The variant must match
/// [`PmsCashierCommand::operation`].
#[derive(Clone, Debug)]
pub enum PmsCashierInput {
    CreditRequest(PmsCreditRequestInput),
    CreditDecision(PmsCreditDecisionInput),
    ShiftOpen(PmsShiftOpenInput),
    ShiftClose(PmsShiftCloseInput),
    ShiftReview(PmsShiftReviewInput),
    CashMove(PmsCashMoveInput),
}

impl PmsCashierInput {
    fn operation(&self) -> PmsCashierOperation {
        match self {
            Self::CreditRequest(_) => PmsCashierOperation::CreditRequest,
            Self::CreditDecision(_) => unreachable!("decision operation is carried by the command"),
            Self::ShiftOpen(_) => PmsCashierOperation::ShiftOpen,
            Self::ShiftClose(_) => PmsCashierOperation::ShiftClose,
            Self::ShiftReview(_) => PmsCashierOperation::ShiftReview,
            Self::CashMove(_) => PmsCashierOperation::CashMove,
        }
    }

    /// Record id this command names, when the retained input names one.
    pub fn target_id(&self) -> Option<&str> {
        match self {
            Self::CreditRequest(_) | Self::ShiftOpen(_) => None,
            Self::CreditDecision(input) => Some(&input.credit_id),
            Self::ShiftClose(input) => Some(&input.shift_id),
            Self::ShiftReview(input) => Some(&input.shift_id),
            Self::CashMove(input) => Some(&input.shift_id),
        }
    }
}

/// One retained cashier command against the current property snapshot.
#[derive(Clone, Debug)]
pub struct PmsCashierCommand {
    pub operation: PmsCashierOperation,
    pub property_id: String,
    /// Current `pms_properties.version`. Required: this family never
    /// accepts a stale property snapshot.
    pub expected_version: i64,
    pub input: PmsCashierInput,
}

impl PmsCashierCommand {
    pub fn operation(&self) -> PmsCashierOperation {
        self.operation
    }

    /// Retained `.trim()` boundaries for names, reasons and handover.
    /// Ids are never trimmed.
    pub fn normalize(&mut self) {
        match &mut self.input {
            PmsCashierInput::CreditRequest(_) | PmsCashierInput::CreditDecision(_) => {}
            PmsCashierInput::ShiftOpen(input) => {
                input.name = ecma_trim(&input.name).to_owned();
            }
            PmsCashierInput::ShiftClose(input) => {
                input.handover = ecma_trim(&input.handover).to_owned();
            }
            PmsCashierInput::ShiftReview(_) => {}
            PmsCashierInput::CashMove(input) => {
                input.reason = ecma_trim(&input.reason).to_owned();
            }
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let input_operation = match &self.input {
            PmsCashierInput::CreditDecision(_) => self.operation,
            other => other.operation(),
        };
        if input_operation != self.operation
            || !matches!(
                self.operation,
                PmsCashierOperation::CreditApprove | PmsCashierOperation::CreditReject
            ) == matches!(self.input, PmsCashierInput::CreditDecision(_))
            || !valid_id(&self.property_id)
            || self.expected_version < 1
        {
            return Err(invalid());
        }
        match &self.input {
            PmsCashierInput::CreditRequest(input) => {
                if !valid_id(&input.party_id)
                    || !(1..=MAX_MONEY).contains(&input.limit)
                    || !(1..=365).contains(&input.terms)
                {
                    return Err(invalid());
                }
            }
            PmsCashierInput::CreditDecision(input) => {
                if !valid_id(&input.credit_id) {
                    return Err(invalid());
                }
            }
            PmsCashierInput::ShiftOpen(input) => {
                if !valid_text(&input.name) || !valid_money(input.opening) {
                    return Err(invalid());
                }
            }
            PmsCashierInput::ShiftClose(input) => {
                if !valid_id(&input.shift_id)
                    || !valid_money(input.counted)
                    || cp_len(ecma_trim(&input.handover)) > MAX_TEXT
                {
                    return Err(invalid());
                }
            }
            PmsCashierInput::ShiftReview(input) => {
                if !valid_id(&input.shift_id) {
                    return Err(invalid());
                }
            }
            PmsCashierInput::CashMove(input) => {
                if !valid_id(&input.shift_id)
                    || input.amount == 0
                    || input.amount.unsigned_abs() > MAX_CASH_MOVE as u64
                    || !valid_text(&input.reason)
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

fn valid_money(value: i64) -> bool {
    (0..=MAX_MONEY).contains(&value)
}

fn valid_signed_money(value: i64) -> bool {
    value.unsigned_abs() <= MAX_MONEY.unsigned_abs()
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_CASHIER_REQUEST_INVALID",
        "Use one bounded cashier action with the current hotel version.",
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

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn version_conflict() -> BusinessError {
    conflict(
        "PMS_VERSION_CONFLICT",
        "Hotel data changed. Load the latest version and review again.",
    )
}

fn setup_required() -> BusinessError {
    conflict(
        "PMS_SETUP_REQUIRED",
        "Have Finance approve the chart of accounts first",
    )
}

/// Owner command context. The board actor supplies Company/branch scope,
/// permissions, module and work-context expiry; `person_ids` are the
/// actor's linked-person aliases composition binds for the retained
/// `samePerson` independence check; the assignment facts are retained
/// receipt evidence without granting anything.
#[derive(Clone, Debug)]
pub struct PmsCashierActor {
    pub board: PmsBoardActor,
    pub assignment_id: String,
    pub role: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub person_ids: Vec<String>,
}

impl PmsCashierActor {
    /// Mirror of the retained workspace gate (read permission, module,
    /// branch area, unexpired work context) followed by the retained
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
pub struct PmsCashierResult {
    pub id: String,
    pub property_id: String,
    pub version: i64,
    pub state: String,
    /// Shift cash after this command; `0` for credit commands.
    pub cash: i64,
}

/// One balanced journal pair the retained engine posts for this command.
/// Carried on the plan for the Finance posting port; never written to a
/// PMS journal here.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsCashierPosting {
    pub source: String,
    pub date: String,
    pub lines: Vec<PmsCashierPostingLine>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsCashierPostingLine {
    pub account: &'static str,
    pub debit: i64,
    pub credit: i64,
}

/// Authoritative owner snapshot loaded under the property row lock.
#[derive(Clone, Debug)]
pub struct PmsCashierFacts {
    pub property: PmsPropertyRow,
    /// Target credit record (`credit.approve` / `credit.reject`).
    pub credit: Option<PmsRecord>,
    /// Target shift record (`shift.close` / `shift.review` / `cash.move`).
    pub shift: Option<PmsRecord>,
    /// Open shifts owned by the actor (`shift.open` guard), bounded.
    pub open_shifts: Vec<PmsRecord>,
}

impl PmsCashierFacts {
    pub fn empty(property: PmsPropertyRow) -> Self {
        Self {
            property,
            credit: None,
            shift: None,
            open_shifts: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PmsCashierPlan {
    pub result: PmsCashierResult,
    /// Updated target record (never also a created record).
    pub record: Option<PmsRecord>,
    /// New credit/shift record this command created.
    pub new_record: Option<PmsRecord>,
    /// Balanced journal pair for the Finance posting port, when the
    /// retained transition posts one.
    pub posting: Option<PmsCashierPosting>,
    /// Property version after this command. Audit/outbox rows use this.
    pub property_version: i64,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct CreditFacts {
    party_id: String,
    limit: i64,
    terms: i64,
    state: String,
    requested_by: String,
    approved_by: String,
}

impl CreditFacts {
    fn read(record: &PmsRecord) -> Result<Self, BusinessError> {
        if record.kind != "credit" {
            return Err(record_invalid());
        }
        let data = record.data.as_object().ok_or_else(record_invalid)?;
        let state = text(data, "state")?;
        if !matches!(state.as_str(), "requested" | "approved" | "rejected") {
            return Err(record_invalid());
        }
        Ok(Self {
            party_id: text(data, "partyId")?,
            limit: money(data, "limit")?,
            terms: {
                let terms = data
                    .get("terms")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(record_invalid)?;
                if !(1..=365).contains(&terms) {
                    return Err(record_invalid());
                }
                terms
            },
            state,
            requested_by: text(data, "requestedBy")?,
            approved_by: optional_text(data, "approvedBy"),
        })
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct ShiftFacts {
    name: String,
    user_id: String,
    date: String,
    state: String,
    opening: i64,
    cash: i64,
    counted: i64,
    variance: i64,
    movements: Vec<serde_json::Value>,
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
        let movements = data
            .get("movements")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(record_invalid)?;
        if movements.len() > MAX_MOVEMENTS {
            return Err(read_limit(
                "The shift has more cash movements than this command can read.",
            ));
        }
        for movement in movements {
            let movement = movement.as_object().ok_or_else(record_invalid)?;
            let amount = movement
                .get("amount")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(record_invalid)?;
            if amount == 0 || amount.unsigned_abs() > MAX_CASH_MOVE as u64 {
                return Err(record_invalid());
            }
            text(movement, "reason")?;
            movement
                .get("at")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(record_invalid)?;
        }
        Ok(Self {
            name: text(data, "name")?,
            user_id: text(data, "userId")?,
            date: text(data, "date")?,
            state,
            opening: money(data, "opening")?,
            cash: money(data, "cash")?,
            counted: money(data, "counted")?,
            variance: signed_money(data, "variance")?,
            movements: movements.clone(),
        })
    }

    /// Retained `shift(id)` gate: open, owned by the actor, today.
    fn require_open_for(
        &self,
        actor: &PmsCashierActor,
        business_date: &str,
    ) -> Result<(), BusinessError> {
        if self.state != "open" || self.user_id != actor.board.user_id || self.date != business_date
        {
            return Err(conflict(
                "PMS_SHIFT_REQUIRED",
                "Open your shift for the current business date first",
            ));
        }
        Ok(())
    }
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

fn touch(record: &mut PmsRecord, now: i64) {
    record.version += 1;
    record.updated_at = now;
}

fn object(
    record: &mut PmsRecord,
) -> Result<&mut serde_json::Map<String, serde_json::Value>, BusinessError> {
    record.data.as_object_mut().ok_or_else(record_invalid)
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

fn pair(debit: &'static str, credit: &'static str, amount: i64) -> Vec<PmsCashierPostingLine> {
    vec![
        PmsCashierPostingLine {
            account: debit,
            debit: amount,
            credit: 0,
        },
        PmsCashierPostingLine {
            account: credit,
            debit: 0,
            credit: amount,
        },
    ]
}

/// Plan one retained cashier command. The property row is already locked
/// and `command.expected_version` must match it. Every stored fact is
/// validated before any row is written.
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
    if facts.open_shifts.len() > MAX_OPEN_SHIFTS {
        return Err(read_limit(
            "The actor has more open shifts than this command can read.",
        ));
    }
    let property_version = facts.property.version + 1;
    let mut plan = PmsCashierPlan {
        result: PmsCashierResult {
            id: String::new(),
            property_id: facts.property.id.clone(),
            version: property_version,
            state: String::new(),
            cash: 0,
        },
        record: None,
        new_record: None,
        posting: None,
        property_version,
    };
    match &command.input {
        PmsCashierInput::CreditRequest(input) => {
            let id = created_record_id("credit", key, &facts.property.id, &input.party_id);
            plan.new_record = Some(PmsRecord {
                id: id.clone(),
                kind: "credit".to_owned(),
                version: 1,
                updated_at: now,
                data: serde_json::json!({
                    "partyId": input.party_id,
                    "limit": input.limit,
                    "terms": input.terms,
                    "state": "requested",
                    "requestedBy": actor.board.user_id,
                    "approvedBy": "",
                }),
            });
            plan.result.id = id;
            plan.result.state = "requested".to_owned();
        }
        PmsCashierInput::CreditDecision(_input) => {
            let mut record = facts.credit.clone().ok_or_else(record_not_found)?;
            let existing = CreditFacts::read(&record)?;
            if existing.state != "requested" || !actor.independent(&existing.requested_by) {
                return Err(conflict(
                    "PMS_INDEPENDENT_APPROVER",
                    "The credit approver must be different",
                ));
            }
            let state = if command.operation == PmsCashierOperation::CreditApprove {
                "approved"
            } else {
                "rejected"
            };
            {
                let data = object(&mut record)?;
                data["state"] = serde_json::Value::String(state.to_owned());
                data["approvedBy"] = serde_json::Value::String(actor.board.user_id.clone());
            }
            touch(&mut record, now);
            plan.result.id = record.id.clone();
            plan.result.state = state.to_owned();
            plan.record = Some(record);
        }
        PmsCashierInput::ShiftOpen(input) => {
            for open in &facts.open_shifts {
                let existing = ShiftFacts::read(open)?;
                if existing.user_id == actor.board.user_id && existing.state == "open" {
                    return Err(conflict("PMS_SHIFT_OPEN", "You already have an open shift"));
                }
            }
            let id = created_record_id("shift", key, &facts.property.id, &actor.board.user_id);
            plan.new_record = Some(PmsRecord {
                id: id.clone(),
                kind: "shift".to_owned(),
                version: 1,
                updated_at: now,
                data: serde_json::json!({
                    "name": input.name,
                    "userId": actor.board.user_id,
                    "date": facts.property.business_date,
                    "state": "open",
                    "opening": input.opening,
                    "cash": input.opening,
                    "counted": 0,
                    "variance": 0,
                    "handover": "",
                    "reviewedBy": "",
                    "movements": [],
                }),
            });
            plan.result.id = id;
            plan.result.state = "open".to_owned();
            plan.result.cash = input.opening;
        }
        PmsCashierInput::ShiftClose(input) => {
            let mut record = facts.shift.clone().ok_or_else(record_not_found)?;
            let existing = ShiftFacts::read(&record)?;
            existing.require_open_for(actor, &facts.property.business_date)?;
            let variance = input
                .counted
                .checked_sub(existing.cash)
                .ok_or_else(record_invalid)?;
            {
                let data = object(&mut record)?;
                data["counted"] = serde_json::json!(input.counted);
                data["variance"] = serde_json::json!(variance);
                data["handover"] = serde_json::Value::String(input.handover.clone());
                data["state"] = serde_json::Value::String("closed".to_owned());
            }
            touch(&mut record, now);
            plan.result.id = record.id.clone();
            plan.result.state = "closed".to_owned();
            plan.result.cash = existing.cash;
            plan.record = Some(record);
        }
        PmsCashierInput::ShiftReview(_input) => {
            let mut record = facts.shift.clone().ok_or_else(record_not_found)?;
            let existing = ShiftFacts::read(&record)?;
            if existing.state != "closed" || !actor.independent(&existing.user_id) {
                return Err(conflict(
                    "PMS_INDEPENDENT_APPROVER",
                    "A different reviewer must review the shift total",
                ));
            }
            if existing.variance != 0 {
                require_chart(&facts.property)?;
                let (debit, credit, amount) = if existing.variance > 0 {
                    ("cash", "cashDifference", existing.variance)
                } else {
                    (
                        "cashDifference",
                        "cash",
                        existing.variance.checked_neg().ok_or_else(record_invalid)?,
                    )
                };
                plan.posting = Some(PmsCashierPosting {
                    source: format!("{}:variance", record.id),
                    date: facts.property.business_date.clone(),
                    lines: pair(debit, credit, amount),
                });
            }
            {
                let data = object(&mut record)?;
                data["state"] = serde_json::Value::String("reviewed".to_owned());
                data["reviewedBy"] = serde_json::Value::String(actor.board.user_id.clone());
            }
            touch(&mut record, now);
            plan.result.id = record.id.clone();
            plan.result.state = "reviewed".to_owned();
            plan.result.cash = existing.cash;
            plan.record = Some(record);
        }
        PmsCashierInput::CashMove(input) => {
            let mut record = facts.shift.clone().ok_or_else(record_not_found)?;
            let existing = ShiftFacts::read(&record)?;
            existing.require_open_for(actor, &facts.property.business_date)?;
            let cash = existing
                .cash
                .checked_add(input.amount)
                .ok_or_else(record_invalid)?;
            if cash < 0 {
                return Err(conflict("PMS_CASH_SHORT", "Insufficient shift cash"));
            }
            if existing.movements.len() >= MAX_MOVEMENTS {
                return Err(read_limit(
                    "The shift has more cash movements than this command can read.",
                ));
            }
            require_chart(&facts.property)?;
            let (debit, credit, amount) = if input.amount > 0 {
                ("cash", "bank", input.amount)
            } else {
                ("bank", "cash", -input.amount)
            };
            let source_id = created_record_id("cash-move", key, &facts.property.id, &record.id);
            plan.posting = Some(PmsCashierPosting {
                source: format!("{source_id}:cash-transfer"),
                date: facts.property.business_date.clone(),
                lines: pair(debit, credit, amount),
            });
            {
                let data = object(&mut record)?;
                data["cash"] = serde_json::json!(cash);
                let movements = data
                    .get_mut("movements")
                    .and_then(serde_json::Value::as_array_mut)
                    .ok_or_else(record_invalid)?;
                movements.push(serde_json::json!({
                    "amount": input.amount,
                    "reason": input.reason,
                    "at": now,
                }));
            }
            touch(&mut record, now);
            plan.result.id = record.id.clone();
            plan.result.state = "open".to_owned();
            plan.result.cash = cash;
            plan.record = Some(record);
        }
    }
    Ok(plan)
}

/// Retained `post()` setup gate: a posting needs an approved chart.
fn require_chart(property: &PmsPropertyRow) -> Result<(), BusinessError> {
    let config: serde_json::Value =
        serde_json::from_str(&property.config_json).map_err(|_| record_invalid())?;
    let approved = config
        .get("approvedBy")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if approved.is_empty() {
        return Err(setup_required());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 5_000;

    fn actor(user: &str) -> PmsCashierActor {
        PmsCashierActor {
            board: PmsBoardActor {
                user_id: user.into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions: vec![
                    "pms.read".into(),
                    "pms.cashier".into(),
                    "pms.approve".into(),
                ],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "cashier".into(),
            revision: 1,
            assignment_version: 1,
            person_ids: Vec::new(),
        }
    }

    fn property(approved_by: &str) -> PmsPropertyRow {
        PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "north".into(),
            name: "Hotel".into(),
            business_date: "2026-11-04".into(),
            state: "open".into(),
            config_json: json!({ "approvedBy": approved_by }).to_string(),
            version: 1,
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("cashier-command-0001").unwrap()
    }

    fn credit_record(state: &str, requested_by: &str) -> PmsRecord {
        PmsRecord {
            id: "credit-1".into(),
            kind: "credit".into(),
            version: 1,
            updated_at: 1,
            data: json!({
                "partyId": "party-1", "limit": 1000, "terms": 30,
                "state": state, "requestedBy": requested_by, "approvedBy": "",
            }),
        }
    }

    fn shift_record(state: &str, cash: i64, variance: i64) -> PmsRecord {
        PmsRecord {
            id: "shift-1".into(),
            kind: "shift".into(),
            version: 2,
            updated_at: 1,
            data: json!({
                "name": "Morning", "userId": "cashier", "date": "2026-11-04",
                "state": state, "opening": 500, "cash": cash, "counted": 0,
                "variance": variance, "handover": "", "reviewedBy": "",
                "movements": [],
            }),
        }
    }

    fn command(operation: PmsCashierOperation, input: PmsCashierInput) -> PmsCashierCommand {
        PmsCashierCommand {
            operation,
            property_id: "property".into(),
            expected_version: 1,
            input,
        }
    }

    #[test]
    fn credit_request_creates_requested_record() {
        let actor = actor("cashier");
        let facts = PmsCashierFacts::empty(property("reviewer"));
        let plan = plan_cashier(
            &actor,
            &key(),
            &facts,
            &command(
                PmsCashierOperation::CreditRequest,
                PmsCashierInput::CreditRequest(PmsCreditRequestInput {
                    party_id: "party-1".into(),
                    limit: 1000,
                    terms: 30,
                }),
            ),
            NOW,
        )
        .unwrap();
        let record = plan.new_record.unwrap();
        assert_eq!(record.kind, "credit");
        assert_eq!(record.data["state"], "requested");
        assert_eq!(record.data["requestedBy"], "cashier");
        assert_eq!(plan.result.state, "requested");
        assert!(plan.posting.is_none());
    }

    #[test]
    fn credit_decision_requires_requested_and_independent() {
        let mut facts = PmsCashierFacts::empty(property("reviewer"));
        facts.credit = Some(credit_record("requested", "cashier"));
        let decision = |op: PmsCashierOperation| {
            command(
                op,
                PmsCashierInput::CreditDecision(PmsCreditDecisionInput {
                    credit_id: "credit-1".into(),
                }),
            )
        };
        let self_approval = plan_cashier(
            &actor("cashier"),
            &key(),
            &facts,
            &decision(PmsCashierOperation::CreditApprove),
            NOW,
        )
        .unwrap_err();
        assert_eq!(self_approval.code, "PMS_INDEPENDENT_APPROVER");
        let plan = plan_cashier(
            &actor("manager"),
            &key(),
            &facts,
            &decision(PmsCashierOperation::CreditReject),
            NOW,
        )
        .unwrap();
        assert_eq!(plan.result.state, "rejected");
        assert_eq!(
            plan.record.unwrap().data["approvedBy"],
            serde_json::json!("manager")
        );
        facts.credit = Some(credit_record("approved", "cashier"));
        let decided = plan_cashier(
            &actor("manager"),
            &key(),
            &facts,
            &decision(PmsCashierOperation::CreditApprove),
            NOW,
        )
        .unwrap_err();
        assert_eq!(decided.code, "PMS_INDEPENDENT_APPROVER");
    }

    #[test]
    fn shift_open_guard_and_create() {
        let actor = actor("cashier");
        let open = command(
            PmsCashierOperation::ShiftOpen,
            PmsCashierInput::ShiftOpen(PmsShiftOpenInput {
                name: " Morning ".into(),
                opening: 500,
            }),
        );
        let mut facts = PmsCashierFacts::empty(property("reviewer"));
        facts.open_shifts = vec![shift_record("open", 500, 0)];
        let blocked = plan_cashier(&actor, &key(), &facts, &open, NOW).unwrap_err();
        assert_eq!(blocked.code, "PMS_SHIFT_OPEN");
        facts.open_shifts.clear();
        let plan = plan_cashier(&actor, &key(), &facts, &open, NOW).unwrap();
        let record = plan.new_record.unwrap();
        assert_eq!(record.data["name"], "Morning");
        assert_eq!(record.data["cash"], 500);
        assert_eq!(record.data["date"], "2026-11-04");
        assert_eq!(plan.result.cash, 500);
    }

    #[test]
    fn cash_move_posts_moves_and_guards() {
        let actor = actor("cashier");
        let mut facts = PmsCashierFacts::empty(property("reviewer"));
        facts.shift = Some(shift_record("open", 500, 0));
        let move_input = |amount: i64| {
            command(
                PmsCashierOperation::CashMove,
                PmsCashierInput::CashMove(PmsCashMoveInput {
                    shift_id: "shift-1".into(),
                    amount,
                    reason: "Bank drop".into(),
                }),
            )
        };
        let plan = plan_cashier(&actor, &key(), &facts, &move_input(-200), NOW).unwrap();
        assert_eq!(plan.result.cash, 300);
        let posting = plan.posting.unwrap();
        assert_eq!(posting.lines[0].account, "bank");
        assert_eq!(posting.lines[0].debit, 200);
        assert_eq!(posting.lines[1].account, "cash");
        assert_eq!(posting.lines[1].credit, 200);
        let record = plan.record.unwrap();
        assert_eq!(record.data["movements"][0]["amount"], -200);
        assert_eq!(record.data["movements"][0]["at"], NOW);
        let short = plan_cashier(&actor, &key(), &facts, &move_input(-501), NOW).unwrap_err();
        assert_eq!(short.code, "PMS_CASH_SHORT");
        facts.property = property("");
        let unapproved = plan_cashier(&actor, &key(), &facts, &move_input(100), NOW).unwrap_err();
        assert_eq!(unapproved.code, "PMS_SETUP_REQUIRED");
    }

    #[test]
    fn shift_close_variance_and_independent_review() {
        let mut facts = PmsCashierFacts::empty(property("reviewer"));
        facts.shift = Some(shift_record("open", 500, 0));
        let close = command(
            PmsCashierOperation::ShiftClose,
            PmsCashierInput::ShiftClose(PmsShiftCloseInput {
                shift_id: "shift-1".into(),
                counted: 450,
                handover: "Next shift".into(),
            }),
        );
        let closed = plan_cashier(&actor("cashier"), &key(), &facts, &close, NOW).unwrap();
        assert_eq!(closed.result.state, "closed");
        assert_eq!(closed.record.unwrap().data["variance"], -50);
        facts.shift = Some(shift_record("closed", 500, -50));
        let review = command(
            PmsCashierOperation::ShiftReview,
            PmsCashierInput::ShiftReview(PmsShiftReviewInput {
                shift_id: "shift-1".into(),
            }),
        );
        let self_review =
            plan_cashier(&actor("cashier"), &key(), &facts, &review, NOW).unwrap_err();
        assert_eq!(self_review.code, "PMS_INDEPENDENT_APPROVER");
        let reviewed = plan_cashier(&actor("manager"), &key(), &facts, &review, NOW).unwrap();
        let posting = reviewed.posting.unwrap();
        assert_eq!(posting.lines[0].account, "cashDifference");
        assert_eq!(posting.lines[0].debit, 50);
        assert_eq!(posting.lines[1].account, "cash");
        facts.shift = Some(shift_record("closed", 500, 0));
        let no_variance = plan_cashier(&actor("manager"), &key(), &facts, &review, NOW).unwrap();
        assert!(no_variance.posting.is_none());
        assert_eq!(no_variance.result.state, "reviewed");
    }

    #[test]
    fn bounds_and_permissions() {
        assert_eq!(
            PmsCashierOperation::CreditApprove.permission(),
            "pms.approve"
        );
        assert_eq!(PmsCashierOperation::ShiftReview.permission(), "pms.approve");
        assert_eq!(PmsCashierOperation::CashMove.permission(), "pms.cashier");
        assert_eq!(
            PmsCashierOperation::CreditRequest.permission(),
            "pms.cashier"
        );
        let bad_terms = command(
            PmsCashierOperation::CreditRequest,
            PmsCashierInput::CreditRequest(PmsCreditRequestInput {
                party_id: "party-1".into(),
                limit: 1,
                terms: 0,
            }),
        );
        assert_eq!(
            bad_terms.validate().unwrap_err().code,
            "PMS_CASHIER_REQUEST_INVALID"
        );
        let zero_move = command(
            PmsCashierOperation::CashMove,
            PmsCashierInput::CashMove(PmsCashMoveInput {
                shift_id: "shift-1".into(),
                amount: 0,
                reason: "x".into(),
            }),
        );
        assert!(zero_move.validate().is_err());
        let mismatched = command(
            PmsCashierOperation::ShiftOpen,
            PmsCashierInput::CashMove(PmsCashMoveInput {
                shift_id: "shift-1".into(),
                amount: 1,
                reason: "x".into(),
            }),
        );
        assert!(mismatched.validate().is_err());
    }
}
