//! PMS stock-record and lost-property commands.
//!
//! These rules are the retained `minibar.charge`, `supply.consume`,
//! `linen.*` and `lost.*` transitions (`modules/pms/ui/src/lib/pms-engine.ts`)
//! reduced to owner facts: the property row, the named `item` record and its
//! counters, the optional room/guest/lost records, and — for a minibar
//! charge — the open guest account it posts to. Stock effects travel on the
//! plan (the PostgreSQL adapter records them on the outbox payload) for the
//! composition stock port; this module posts no stock itself.
use super::guest_account::{MAX_MONEY, price_amounts};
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
/// Retained movement `quantity` bound.
pub const MAX_QUANTITY: i64 = 100_000;
/// Bounded refund facts read for the retained `noRefund` guard.
pub const MAX_REFUNDS: usize = 500;

/// The retained stock-record / lost-property command family.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsRecordsOperation {
    MinibarCharge,
    SupplyConsume,
    LinenReceive,
    LinenIssue,
    LinenReturn,
    LinenWash,
    LinenClean,
    LinenLoss,
    LostSave,
    LostRelease,
}

impl PmsRecordsOperation {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "minibar.charge" => Some(Self::MinibarCharge),
            "supply.consume" => Some(Self::SupplyConsume),
            "linen.receive" => Some(Self::LinenReceive),
            "linen.issue" => Some(Self::LinenIssue),
            "linen.return" => Some(Self::LinenReturn),
            "linen.wash" => Some(Self::LinenWash),
            "linen.clean" => Some(Self::LinenClean),
            "linen.loss" => Some(Self::LinenLoss),
            "lost.save" => Some(Self::LostSave),
            "lost.release" => Some(Self::LostRelease),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MinibarCharge => "minibar.charge",
            Self::SupplyConsume => "supply.consume",
            Self::LinenReceive => "linen.receive",
            Self::LinenIssue => "linen.issue",
            Self::LinenReturn => "linen.return",
            Self::LinenWash => "linen.wash",
            Self::LinenClean => "linen.clean",
            Self::LinenLoss => "linen.loss",
            Self::LostSave => "lost.save",
            Self::LostRelease => "lost.release",
        }
    }

    /// Retained receipt, audit and outbox operation (`pms.${op}`).
    pub fn receipt_operation(self) -> &'static str {
        match self {
            Self::MinibarCharge => "pms.minibar.charge",
            Self::SupplyConsume => "pms.supply.consume",
            Self::LinenReceive => "pms.linen.receive",
            Self::LinenIssue => "pms.linen.issue",
            Self::LinenReturn => "pms.linen.return",
            Self::LinenWash => "pms.linen.wash",
            Self::LinenClean => "pms.linen.clean",
            Self::LinenLoss => "pms.linen.loss",
            Self::LostSave => "pms.lost.save",
            Self::LostRelease => "pms.lost.release",
        }
    }

    /// Retained `operationPermission` for this operation.
    pub fn permission(self) -> &'static str {
        permission(self.as_str())
    }

    /// Record family written by the command.
    pub fn aggregate(self) -> &'static str {
        match self {
            Self::LostSave | Self::LostRelease => "lost",
            _ => "movement",
        }
    }

    fn is_movement(self) -> bool {
        !matches!(self, Self::LostSave | Self::LostRelease)
    }
}

/// Retained lost-release `state` enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsLostReleaseState {
    Returned,
    Disposed,
}

impl PmsLostReleaseState {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "returned" => Some(Self::Returned),
            "disposed" => Some(Self::Disposed),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Returned => "returned",
            Self::Disposed => "disposed",
        }
    }
}

/// Retained movement input shared by `minibar.charge`, `supply.consume` and
/// the `linen.*` operations. Text fields arrive post-Zod (defaulted `""`).
#[derive(Clone, Debug)]
pub struct PmsMovementInput {
    pub item_id: String,
    pub quantity: i64,
    pub room_id: String,
    pub guest_account_id: String,
    pub reason: String,
}

/// Retained `lost.save` input.
#[derive(Clone, Debug)]
pub struct PmsLostSaveInput {
    pub id: Option<String>,
    pub description: String,
    pub room_id: String,
    pub guest_id: String,
    pub location: String,
    pub notes: String,
    pub found_date: String,
}

/// Retained `lost.release` input.
#[derive(Clone, Debug)]
pub struct PmsLostReleaseInput {
    pub id: String,
    pub state: PmsLostReleaseState,
    pub notes: String,
}

/// One typed input per operation. The variant must match
/// [`PmsRecordsCommand::operation`].
#[derive(Clone, Debug)]
pub enum PmsRecordsInput {
    Movement(PmsMovementInput),
    LostSave(PmsLostSaveInput),
    LostRelease(PmsLostReleaseInput),
}

impl PmsRecordsInput {
    /// Item record this command names, when it is a movement.
    pub fn item_id(&self) -> Option<&str> {
        match self {
            Self::Movement(input) => Some(&input.item_id),
            _ => None,
        }
    }
}

/// One retained stock-record / lost-property command against the current
/// property snapshot.
#[derive(Clone, Debug)]
pub struct PmsRecordsCommand {
    pub operation: PmsRecordsOperation,
    pub property_id: String,
    /// Current `pms_properties.version`. Required: this family never
    /// accepts a stale property snapshot.
    pub expected_version: i64,
    pub input: PmsRecordsInput,
}

impl PmsRecordsCommand {
    pub fn operation(&self) -> PmsRecordsOperation {
        self.operation
    }

    /// Retained `.trim()` boundaries for the defaulted texts. Ids are
    /// never trimmed.
    pub fn normalize(&mut self) {
        match &mut self.input {
            PmsRecordsInput::Movement(input) => {
                input.room_id = ecma_trim(&input.room_id).to_owned();
                input.guest_account_id = ecma_trim(&input.guest_account_id).to_owned();
                input.reason = ecma_trim(&input.reason).to_owned();
            }
            PmsRecordsInput::LostSave(input) => {
                input.description = ecma_trim(&input.description).to_owned();
                input.guest_id = ecma_trim(&input.guest_id).to_owned();
                input.location = ecma_trim(&input.location).to_owned();
                input.notes = ecma_trim(&input.notes).to_owned();
            }
            PmsRecordsInput::LostRelease(input) => {
                input.notes = ecma_trim(&input.notes).to_owned();
            }
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let matches = match &self.input {
            PmsRecordsInput::Movement(_) => self.operation.is_movement(),
            PmsRecordsInput::LostSave(_) => self.operation == PmsRecordsOperation::LostSave,
            PmsRecordsInput::LostRelease(_) => self.operation == PmsRecordsOperation::LostRelease,
        };
        if !matches || !valid_id(&self.property_id) || self.expected_version < 1 {
            return Err(invalid());
        }
        match &self.input {
            PmsRecordsInput::Movement(input) => {
                if !valid_id(&input.item_id)
                    || !(1..=MAX_QUANTITY).contains(&input.quantity)
                    || cp_len(ecma_trim(&input.room_id)) > MAX_TEXT
                    || cp_len(ecma_trim(&input.guest_account_id)) > MAX_TEXT
                    || cp_len(ecma_trim(&input.reason)) > MAX_TEXT
                {
                    return Err(invalid());
                }
            }
            PmsRecordsInput::LostSave(input) => {
                if input.id.as_deref().is_some_and(|id| !valid_id(id))
                    || !valid_reason(&input.description)
                    || !valid_id(&input.room_id)
                    || cp_len(ecma_trim(&input.guest_id)) > MAX_TEXT
                    || !valid_reason(&input.location)
                    || cp_len(ecma_trim(&input.notes)) > MAX_TEXT
                    || parse_date(&input.found_date).is_none()
                {
                    return Err(invalid());
                }
            }
            PmsRecordsInput::LostRelease(input) => {
                if !valid_id(&input.id) || !valid_reason(&input.notes) {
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

fn valid_reason(value: &str) -> bool {
    (1..=MAX_TEXT).contains(&cp_len(ecma_trim(value)))
}

fn valid_money(value: i64) -> bool {
    (0..=MAX_MONEY).contains(&value)
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_RECORDS_REQUEST_INVALID",
        "Use one bounded stock or lost-property action with the current hotel version.",
    )
}

pub fn record_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_RECORDS_RECORD_INVALID",
        "The stock or lost-property record could not be read safely.",
    )
}

pub fn read_limit(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "PMS_RECORDS_READ_LIMIT", message)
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
pub struct PmsRecordsActor {
    pub board: PmsBoardActor,
    pub assignment_id: String,
    pub role: String,
    pub revision: i64,
    pub assignment_version: i64,
}

impl PmsRecordsActor {
    /// Mirror of the retained workspace gate (read permission, module,
    /// branch area, unexpired work context) followed by the retained
    /// `operationPermission` for this operation.
    pub fn require_command(
        &self,
        operation: PmsRecordsOperation,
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
pub struct PmsRecordsResult {
    /// Movement record id (movement operations) or lost record id
    /// (`lost.save`/`lost.release`), matching retained `resultId`.
    pub id: String,
    pub property_id: String,
    pub version: i64,
}

/// Retained stock effect of one movement (`Effects.stock` entry). The
/// adapter records it on the outbox payload; composition posts it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsStockEffect {
    pub id: String,
    pub item_id: String,
    pub product_id: String,
    pub warehouse_id: String,
    pub quantity_milli: i64,
    pub date: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsLinenPool {
    pub item_id: String,
    pub property_id: String,
    pub fresh_units: i64,
    pub deducted_units: i64,
    pub legacy_deducted_units: i64,
    pub version: i64,
}

/// Authoritative owner snapshot loaded under the property row lock.
#[derive(Clone, Debug)]
pub struct PmsRecordsFacts {
    pub property: PmsPropertyRow,
    /// Target `item` record for movement operations.
    pub item: Option<PmsRecord>,
    /// Named room record, when the command names one.
    pub room: Option<PmsRecord>,
    /// Named guest record (`lost.save` with a guest), when any.
    pub guest: Option<PmsRecord>,
    /// Target `lost` record, when the command names one.
    pub lost: Option<PmsRecord>,
    /// Guest account a minibar charge posts to.
    pub account: Option<PmsRecord>,
    /// Bounded `requested`/`approved` refund facts for the retained
    /// `noRefund` guard on the minibar account.
    pub account_refunds: Vec<PmsRecord>,
    /// Existing entry retained for this movement's minibar source key.
    pub source_entry: Option<PmsRecord>,
    pub linen_pool: Option<PmsLinenPool>,
}

impl PmsRecordsFacts {
    pub fn empty(property: PmsPropertyRow) -> Self {
        Self {
            property,
            item: None,
            room: None,
            guest: None,
            lost: None,
            account: None,
            account_refunds: Vec::new(),
            source_entry: None,
            linen_pool: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PmsRecordsPlan {
    pub result: PmsRecordsResult,
    /// Updated item record (movement operations; counter touch included).
    pub item: Option<PmsRecord>,
    /// Updated lost record (`lost.save` update / `lost.release`).
    pub lost: Option<PmsRecord>,
    /// Updated guest account (minibar charge only).
    pub account: Option<PmsRecord>,
    /// New movement record, or new lost record (`lost.save` create).
    pub new_record: Option<PmsRecord>,
    /// New charge entry (`minibar.charge` only, absent on source replay).
    pub new_entry: Option<PmsRecord>,
    /// Stock effect for composition to post, when the retained engine
    /// emits one.
    pub stock_effect: Option<PmsStockEffect>,
    pub linen_pool: Option<PmsLinenPool>,
    /// Provider source key to retain for the new entry.
    pub source_key: Option<String>,
    /// Property version after this command. Audit/outbox rows use this.
    pub property_version: i64,
}

/// Deterministic identity for a record this family creates. The retained
/// engine mints a UUID; deriving it from the retained command key keeps one
/// key on one record.
fn created_record_id(prefix: &str, key: &CommandKey, property_id: &str, scope: &str) -> String {
    let digest = Sha256::digest(
        format!("pms-{prefix}-create:{}:{property_id}:{scope}", key.as_str()).as_bytes(),
    );
    format!("pms-{prefix}-{}", hex::encode(&digest[..16]))
}

/// Deterministic movement id for one command. The PostgreSQL adapter
/// derives the same id to load the retained minibar source entry.
pub fn movement_id(key: &CommandKey, property_id: &str, item_id: &str) -> String {
    created_record_id("movement", key, property_id, item_id)
}

fn touch(record: &mut PmsRecord, now: i64) {
    record.version += 1;
    record.updated_at = now;
}

fn text_field(
    data: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
) -> Result<String, BusinessError> {
    let value = data
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(record_invalid)?;
    if value.is_empty() || cp_len(value) > 200 || value.chars().any(char::is_control) {
        return Err(record_invalid());
    }
    Ok(value.to_owned())
}

fn money_field(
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

#[derive(Clone, Debug)]
struct ItemFacts {
    name: String,
    kind: String,
    product_id: String,
    warehouse_id: String,
    price: i64,
    clean: i64,
    issued: i64,
    laundry: i64,
    lost: i64,
}

impl ItemFacts {
    fn read(record: &PmsRecord) -> Result<Self, BusinessError> {
        if record.kind != "item" {
            return Err(record_invalid());
        }
        let data = record.data.as_object().ok_or_else(record_invalid)?;
        let kind = text_field(data, "kind")?;
        if !matches!(kind.as_str(), "minibar" | "supply" | "linen") {
            return Err(record_invalid());
        }
        Ok(Self {
            name: text_field(data, "name")?,
            kind,
            product_id: text_field(data, "productId")?,
            warehouse_id: text_field(data, "warehouseId")?,
            price: money_field(data, "price")?,
            clean: money_field(data, "clean")?,
            issued: money_field(data, "issued")?,
            laundry: money_field(data, "laundry")?,
            lost: money_field(data, "lost")?,
        })
    }
}

fn object(
    record: &mut PmsRecord,
) -> Result<&mut serde_json::Map<String, serde_json::Value>, BusinessError> {
    record.data.as_object_mut().ok_or_else(record_invalid)
}

fn set_counter(
    data: &mut serde_json::Map<String, serde_json::Value>,
    key: &'static str,
    value: i64,
) {
    data.insert(key.into(), serde_json::Value::from(value));
}

fn linen_short(message: &'static str) -> BusinessError {
    conflict("PMS_LINEN_SHORT", message)
}

fn linen_pool_deduction(clean: i64, fresh: i64, quantity: i64) -> i64 {
    quantity.saturating_sub(clean.saturating_sub(fresh)).max(0)
}

fn linen_pool_for(
    facts: &PmsRecordsFacts,
    item_id: &str,
    clean: i64,
) -> Result<PmsLinenPool, BusinessError> {
    let pool = facts.linen_pool.clone().ok_or_else(record_invalid)?;
    if pool.item_id != item_id
        || pool.property_id != facts.property.id
        || pool.fresh_units < 0
        || pool.fresh_units > clean
        || pool.deducted_units < pool.legacy_deducted_units
        || pool.legacy_deducted_units < 0
        || pool.version < 1
    {
        return Err(record_invalid());
    }
    Ok(pool)
}

/// Plan one retained stock-record / lost-property command. The property row
/// is already locked and `command.expected_version` must match it. Every
/// stored fact is validated before any row is written.
pub fn plan_records(
    actor: &PmsRecordsActor,
    key: &CommandKey,
    facts: &PmsRecordsFacts,
    command: &PmsRecordsCommand,
    now: i64,
) -> Result<PmsRecordsPlan, BusinessError> {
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
        "setup" if command.operation.as_str().ends_with(".save") => {}
        "setup" => {
            return Err(conflict(
                "PMS_SETUP_REQUIRED",
                "Review readiness and open the hotel first",
            ));
        }
        _ => return Err(record_invalid()),
    }
    let property_version = facts.property.version + 1;
    let mut plan = PmsRecordsPlan {
        result: PmsRecordsResult {
            id: String::new(),
            property_id: facts.property.id.clone(),
            version: property_version,
        },
        item: None,
        lost: None,
        account: None,
        new_record: None,
        new_entry: None,
        stock_effect: None,
        linen_pool: None,
        source_key: None,
        property_version,
    };
    match &command.input {
        PmsRecordsInput::Movement(input) => {
            plan_movement(actor, key, facts, command.operation, input, now, &mut plan)?;
        }
        PmsRecordsInput::LostSave(input) => {
            plan_lost_save(actor, key, facts, input, now, &mut plan)?;
        }
        PmsRecordsInput::LostRelease(input) => {
            plan_lost_release(actor, facts, input, now, &mut plan)?;
        }
    }
    Ok(plan)
}

#[allow(clippy::too_many_arguments)]
fn plan_movement(
    actor: &PmsRecordsActor,
    key: &CommandKey,
    facts: &PmsRecordsFacts,
    operation: PmsRecordsOperation,
    input: &PmsMovementInput,
    now: i64,
    plan: &mut PmsRecordsPlan,
) -> Result<(), BusinessError> {
    let mut item = facts.item.clone().ok_or_else(record_not_found)?;
    let item_facts = ItemFacts::read(&item)?;
    if !input.room_id.is_empty() && facts.room.is_none() {
        return Err(record_not_found());
    }
    let expected_kind = match operation {
        PmsRecordsOperation::MinibarCharge => "minibar",
        PmsRecordsOperation::SupplyConsume => "supply",
        _ => "linen",
    };
    if item_facts.kind != expected_kind {
        return Err(conflict("PMS_ITEM_TYPE", "Record type does not match"));
    }
    let quantity = input.quantity;
    let (clean, issued, laundry, lost) = match operation {
        PmsRecordsOperation::LinenReceive => (
            item_facts.clean + quantity,
            item_facts.issued,
            item_facts.laundry,
            item_facts.lost,
        ),
        PmsRecordsOperation::LinenIssue => {
            if item_facts.clean < quantity {
                return Err(linen_short("Insufficient clean linen"));
            }
            (
                item_facts.clean - quantity,
                item_facts.issued + quantity,
                item_facts.laundry,
                item_facts.lost,
            )
        }
        PmsRecordsOperation::LinenReturn | PmsRecordsOperation::LinenWash => {
            if item_facts.issued < quantity {
                return Err(linen_short("Insufficient linen issued"));
            }
            (
                item_facts.clean,
                item_facts.issued - quantity,
                item_facts.laundry + quantity,
                item_facts.lost,
            )
        }
        PmsRecordsOperation::LinenClean => {
            if item_facts.laundry < quantity {
                return Err(linen_short("Insufficient linen sent to laundry"));
            }
            (
                item_facts.clean + quantity,
                item_facts.issued,
                item_facts.laundry - quantity,
                item_facts.lost,
            )
        }
        PmsRecordsOperation::LinenLoss => {
            if item_facts.issued < quantity || input.reason.is_empty() {
                return Err(linen_short("Enter the reason and quantity issued"));
            }
            (
                item_facts.clean,
                item_facts.issued - quantity,
                item_facts.laundry,
                item_facts.lost + quantity,
            )
        }
        _ => (
            item_facts.clean,
            item_facts.issued,
            item_facts.laundry,
            item_facts.lost,
        ),
    };
    for value in [clean, issued, laundry, lost] {
        if !valid_money(value) {
            return Err(record_invalid());
        }
    }
    let movement_id = movement_id(key, &facts.property.id, &input.item_id);
    plan.new_record = Some(PmsRecord {
        id: movement_id.clone(),
        kind: "movement".to_owned(),
        version: 1,
        updated_at: now,
        data: serde_json::json!({
            "itemId": input.item_id,
            "roomId": input.room_id,
            "kind": operation.as_str(),
            "quantity": quantity,
            "reason": input.reason,
            "date": facts.property.business_date,
            "at": now,
        }),
    });
    plan.result.id = movement_id.clone();
    if operation == PmsRecordsOperation::MinibarCharge {
        plan_minibar_charge(
            actor,
            key,
            facts,
            &item_facts,
            input,
            &movement_id,
            now,
            plan,
        )?;
    }
    let mut linen_deduction = 0;
    if matches!(
        operation,
        PmsRecordsOperation::LinenReceive
            | PmsRecordsOperation::LinenIssue
            | PmsRecordsOperation::LinenReturn
            | PmsRecordsOperation::LinenWash
            | PmsRecordsOperation::LinenClean
            | PmsRecordsOperation::LinenLoss
    ) {
        let mut pool = linen_pool_for(facts, &input.item_id, item_facts.clean)?;
        match operation {
            PmsRecordsOperation::LinenReceive => {
                pool.fresh_units = pool
                    .fresh_units
                    .checked_add(quantity)
                    .ok_or_else(record_invalid)?;
                pool.version += 1;
            }
            PmsRecordsOperation::LinenIssue => {
                linen_deduction =
                    linen_pool_deduction(item_facts.clean, pool.fresh_units, quantity);
                pool.fresh_units -= linen_deduction;
                pool.deducted_units = pool
                    .deducted_units
                    .checked_add(linen_deduction)
                    .ok_or_else(record_invalid)?;
                if linen_deduction > 0 {
                    pool.version += 1;
                }
            }
            _ => {}
        }
        plan.linen_pool = Some(pool);
    }
    if matches!(
        operation,
        PmsRecordsOperation::MinibarCharge | PmsRecordsOperation::SupplyConsume
    ) {
        plan.stock_effect = Some(PmsStockEffect {
            id: movement_id,
            item_id: input.item_id.clone(),
            product_id: item_facts.product_id.clone(),
            warehouse_id: item_facts.warehouse_id.clone(),
            quantity_milli: -quantity * 1000,
            date: facts.property.business_date.clone(),
            description: operation.as_str().to_owned(),
        });
    } else if operation == PmsRecordsOperation::LinenIssue && linen_deduction > 0 {
        plan.stock_effect = Some(PmsStockEffect {
            id: movement_id,
            item_id: input.item_id.clone(),
            product_id: item_facts.product_id.clone(),
            warehouse_id: item_facts.warehouse_id.clone(),
            quantity_milli: -linen_deduction * 1000,
            date: facts.property.business_date.clone(),
            description: operation.as_str().to_owned(),
        });
    }
    {
        let data = object(&mut item)?;
        set_counter(data, "clean", clean);
        set_counter(data, "issued", issued);
        set_counter(data, "laundry", laundry);
        set_counter(data, "lost", lost);
        if let Some(pool) = &plan.linen_pool {
            set_counter(data, "fresh", pool.fresh_units);
        }
    }
    touch(&mut item, now);
    plan.item = Some(item);
    Ok(())
}

/// Minibar charge leg: the retained `charge()` reduced to the owner facts,
/// mirroring the Rust guest-account charge path. Advance allocation stays
/// with the payment port: an account with available advance fails closed
/// instead of allocating here.
#[allow(clippy::too_many_arguments)]
fn plan_minibar_charge(
    actor: &PmsRecordsActor,
    key: &CommandKey,
    facts: &PmsRecordsFacts,
    item: &ItemFacts,
    input: &PmsMovementInput,
    movement_id: &str,
    now: i64,
    plan: &mut PmsRecordsPlan,
) -> Result<(), BusinessError> {
    let mut account_record = facts.account.clone().ok_or_else(record_not_found)?;
    let data = account_record
        .data
        .as_object()
        .ok_or_else(record_invalid)?
        .clone();
    let text = |key: &'static str| -> Result<String, BusinessError> {
        let value = data
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if cp_len(&value) > 200 {
            return Err(record_invalid());
        }
        Ok(value)
    };
    let money = |key: &'static str| -> Result<i64, BusinessError> {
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
    };
    let state = text("state")?;
    if state != "open" && state != "credit" {
        return Err(conflict("PMS_GUEST_ACCOUNT_CLOSED", "The bill is closed"));
    }
    let refund_reserved = money("refundReserved")?;
    let deposit_refund_reserved = money("depositRefundReserved")?;
    if refund_reserved > 0 || deposit_refund_reserved > 0 || !facts.account_refunds.is_empty() {
        return Err(conflict(
            "PMS_REFUND_PENDING",
            "Complete pending refunds first",
        ));
    }
    let source_key = format!("minibar:{movement_id}");
    if let Some(prior) = &facts.source_entry {
        if prior.kind != "entry" {
            return Err(record_invalid());
        }
        // Retained `charge()` replay: the movement and stock legs already
        // landed on this plan; the duplicate entry is not posted again.
        return Ok(());
    }
    if !text("invoiceId")?.is_empty() {
        return Err(conflict(
            "PMS_INVOICE_ISSUED",
            "An invoice has been issued. Add new items to a new bill",
        ));
    }
    let due = money("due")?;
    let advance = money("advance")?;
    if advance.saturating_sub(refund_reserved) > 0 {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PMS_PAYMENT_PORT_REQUIRED",
            "The retained result is unavailable.",
        ));
    }
    let config: serde_json::Value =
        serde_json::from_str(&facts.property.config_json).map_err(|_| record_invalid())?;
    let approved = config
        .get("approvedBy")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|value| !ecma_trim(value).is_empty());
    if !approved {
        return Err(conflict(
            "PMS_SETUP_REQUIRED",
            "Have Finance approve the chart of accounts first",
        ));
    }
    let gross = item
        .price
        .checked_mul(input.quantity)
        .ok_or_else(record_invalid)?;
    if gross == 0 {
        return Err(conflict(
            "PMS_ZERO_CHARGE",
            "The charge must be greater than zero",
        ));
    }
    let (tax_bps, service_bps, tax_inclusive) = (
        config
            .get("taxBps")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0),
        config
            .get("serviceBps")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0),
        config
            .get("taxInclusive")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
    );
    let (net, service, tax, total) = price_amounts(gross, tax_bps, service_bps, tax_inclusive)?;
    let new_due = due.checked_add(total).ok_or_else(record_invalid)?;
    if !valid_money(new_due) {
        return Err(record_invalid());
    }
    let entry_id = created_record_id("entry", key, &facts.property.id, movement_id);
    {
        let data = object(&mut account_record)?;
        data.insert("due".into(), serde_json::Value::from(new_due));
    }
    touch(&mut account_record, now);
    plan.account = Some(account_record);
    plan.new_entry = Some(PmsRecord {
        id: entry_id,
        kind: "entry".to_owned(),
        version: 1,
        updated_at: now,
        data: serde_json::json!({
            "guestAccountId": input.guest_account_id,
            "stayId": "",
            "date": facts.property.business_date,
            "kind": "charge",
            "description": format!("{} \u{00d7} {}", item.name, input.quantity),
            "net": net,
            "service": service,
            "tax": tax,
            "total": total,
            "method": "",
            "reference": "",
            "sourceKey": source_key,
            "originalId": "",
            "shiftId": "",
            "actorId": actor.board.user_id,
            "at": now,
        }),
    });
    plan.source_key = Some(source_key);
    Ok(())
}

fn lost_state(record: &PmsRecord) -> Result<String, BusinessError> {
    if record.kind != "lost" {
        return Err(record_invalid());
    }
    let data = record.data.as_object().ok_or_else(record_invalid)?;
    let state = data
        .get("state")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(record_invalid)?;
    if !matches!(state, "stored" | "returned" | "disposed") {
        return Err(record_invalid());
    }
    Ok(state.to_owned())
}

fn plan_lost_save(
    _actor: &PmsRecordsActor,
    key: &CommandKey,
    facts: &PmsRecordsFacts,
    input: &PmsLostSaveInput,
    now: i64,
    plan: &mut PmsRecordsPlan,
) -> Result<(), BusinessError> {
    if facts.room.is_none() {
        return Err(record_not_found());
    }
    if !input.guest_id.is_empty() && facts.guest.is_none() {
        return Err(record_not_found());
    }
    match &input.id {
        Some(_) => {
            let mut record = facts.lost.clone().ok_or_else(record_not_found)?;
            if lost_state(&record)? != "stored" {
                return Err(conflict(
                    "PMS_LOST_CLOSED",
                    "This item has already been returned or disposed of",
                ));
            }
            let lost_id = record.id.clone();
            {
                let data = object(&mut record)?;
                data.insert("description".into(), serde_json::json!(input.description));
                data.insert("roomId".into(), serde_json::json!(input.room_id));
                data.insert("guestId".into(), serde_json::json!(input.guest_id));
                data.insert("location".into(), serde_json::json!(input.location));
                data.insert("notes".into(), serde_json::json!(input.notes));
                data.insert("foundDate".into(), serde_json::json!(input.found_date));
                data.insert("id".into(), serde_json::json!(lost_id));
            }
            touch(&mut record, now);
            plan.result.id = record.id.clone();
            plan.lost = Some(record);
        }
        None => {
            let id = created_record_id("lost", key, &facts.property.id, &input.room_id);
            plan.new_record = Some(PmsRecord {
                id: id.clone(),
                kind: "lost".to_owned(),
                version: 1,
                updated_at: now,
                data: serde_json::json!({
                    "description": input.description,
                    "roomId": input.room_id,
                    "guestId": input.guest_id,
                    "location": input.location,
                    "notes": input.notes,
                    "foundDate": input.found_date,
                    "state": "stored",
                    "releasedBy": "",
                }),
            });
            plan.result.id = id;
        }
    }
    Ok(())
}

fn plan_lost_release(
    actor: &PmsRecordsActor,
    facts: &PmsRecordsFacts,
    input: &PmsLostReleaseInput,
    now: i64,
    plan: &mut PmsRecordsPlan,
) -> Result<(), BusinessError> {
    let mut record = facts.lost.clone().ok_or_else(record_not_found)?;
    if lost_state(&record)? != "stored" {
        return Err(conflict("PMS_LOST_CLOSED", "This record is complete"));
    }
    let lost_id = record.id.clone();
    {
        let data = object(&mut record)?;
        data.insert("id".into(), serde_json::json!(lost_id));
        data.insert("state".into(), serde_json::json!(input.state.as_str()));
        data.insert("notes".into(), serde_json::json!(input.notes));
        data.insert("releasedBy".into(), serde_json::json!(actor.board.user_id));
    }
    touch(&mut record, now);
    plan.result.id = record.id.clone();
    plan.lost = Some(record);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::room_board::PmsBoardActor;
    use serde_json::json;

    const NOW: i64 = 5_000;

    fn actor() -> PmsRecordsActor {
        PmsRecordsActor {
            board: PmsBoardActor {
                user_id: "desk".into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions: vec![
                    "pms.read".into(),
                    "pms.housekeeping".into(),
                    "pms.cashier".into(),
                ],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "desk".into(),
            revision: 1,
            assignment_version: 1,
        }
    }

    fn property() -> PmsPropertyRow {
        PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "north".into(),
            name: "Hotel".into(),
            business_date: "2026-11-04".into(),
            state: "open".into(),
            config_json: json!({ "approvedBy": "reviewer", "taxBps": 1000, "serviceBps": 0, "taxInclusive": false }).to_string(),
            version: 1,
        }
    }

    fn item(kind: &str) -> PmsRecord {
        PmsRecord {
            id: "item-1".into(),
            kind: "item".into(),
            version: 3,
            updated_at: 1,
            data: json!({ "name": "Towel", "kind": kind, "productId": "prod-1",
                "warehouseId": "wh-1", "price": 500, "clean": 10, "issued": 4,
                "laundry": 2, "lost": 0 }),
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("records-command-0001").unwrap()
    }

    fn pool(fresh: i64, deducted: i64, legacy: i64) -> PmsLinenPool {
        PmsLinenPool {
            item_id: "item-1".into(),
            property_id: "property".into(),
            fresh_units: fresh,
            deducted_units: deducted,
            legacy_deducted_units: legacy,
            version: 1,
        }
    }

    fn linen_facts(fresh: i64, deducted: i64, legacy: i64) -> PmsRecordsFacts {
        let mut facts = PmsRecordsFacts::empty(property());
        facts.item = Some(item("linen"));
        facts.linen_pool = Some(pool(fresh, deducted, legacy));
        facts
    }

    fn linen_command(
        operation: PmsRecordsOperation,
        quantity: i64,
        reason: &str,
    ) -> PmsRecordsCommand {
        let mut command = movement(operation);
        if let PmsRecordsInput::Movement(input) = &mut command.input {
            input.quantity = quantity;
            input.reason = reason.to_owned();
        }
        command
    }

    fn movement(op: PmsRecordsOperation) -> PmsRecordsCommand {
        PmsRecordsCommand {
            operation: op,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsRecordsInput::Movement(PmsMovementInput {
                item_id: "item-1".into(),
                quantity: 3,
                room_id: String::new(),
                guest_account_id: String::new(),
                reason: String::new(),
            }),
        }
    }

    #[test]
    fn linen_issue_moves_counters_and_creates_movement() {
        let facts = linen_facts(5, 5, 5);
        let plan = plan_records(
            &actor(),
            &key(),
            &facts,
            &movement(PmsRecordsOperation::LinenIssue),
            NOW,
        )
        .unwrap();
        let updated = plan.item.clone().unwrap();
        assert_eq!(updated.data["clean"], json!(7));
        assert_eq!(updated.data["issued"], json!(7));
        assert_eq!(updated.data["fresh"], json!(5));
        assert_eq!(updated.version, 4);
        let movement = plan.new_record.clone().unwrap();
        assert_eq!(movement.kind, "movement");
        assert_eq!(movement.data["kind"], json!("linen.issue"));
        assert!(plan.stock_effect.is_none());
        assert_eq!(plan.linen_pool, Some(pool(5, 5, 5)));
    }

    #[test]
    fn linen_issue_excess_over_charged_clean_deducts_fresh_once() {
        let facts = linen_facts(5, 5, 5);
        let plan = plan_records(
            &actor(),
            &key(),
            &facts,
            &linen_command(PmsRecordsOperation::LinenIssue, 7, ""),
            NOW,
        )
        .unwrap();
        let updated = plan.item.clone().unwrap();
        assert_eq!(updated.data["clean"], json!(3));
        assert_eq!(updated.data["issued"], json!(11));
        assert_eq!(updated.data["fresh"], json!(3));
        let movement = plan.new_record.clone().unwrap();
        let stock = plan.stock_effect.clone().unwrap();
        assert_eq!(stock.id, movement.id);
        assert_eq!(stock.item_id, "item-1");
        assert_eq!(stock.product_id, "prod-1");
        assert_eq!(stock.warehouse_id, "wh-1");
        assert_eq!(stock.quantity_milli, -2000);
        assert_eq!(stock.date, "2026-11-04");
        assert_eq!(stock.description, "linen.issue");
        let mut expected = pool(3, 7, 5);
        expected.version = 2;
        assert_eq!(plan.linen_pool, Some(expected));
    }

    #[test]
    fn linen_issue_of_already_charged_units_writes_no_stock() {
        let facts = linen_facts(0, 16, 16);
        let plan = plan_records(
            &actor(),
            &key(),
            &facts,
            &linen_command(PmsRecordsOperation::LinenIssue, 3, ""),
            NOW,
        )
        .unwrap();
        let updated = plan.item.clone().unwrap();
        assert_eq!(updated.data["clean"], json!(7));
        assert_eq!(updated.data["issued"], json!(7));
        assert_eq!(updated.data["fresh"], json!(0));
        assert!(plan.stock_effect.is_none());
        assert_eq!(plan.linen_pool, Some(pool(0, 16, 16)));
    }

    #[test]
    fn linen_receive_adds_fresh_without_stock() {
        let facts = linen_facts(5, 5, 5);
        let plan = plan_records(
            &actor(),
            &key(),
            &facts,
            &linen_command(PmsRecordsOperation::LinenReceive, 3, ""),
            NOW,
        )
        .unwrap();
        let updated = plan.item.clone().unwrap();
        assert_eq!(updated.data["clean"], json!(13));
        assert_eq!(updated.data["issued"], json!(4));
        assert_eq!(updated.data["laundry"], json!(2));
        assert_eq!(updated.data["lost"], json!(0));
        assert_eq!(updated.data["fresh"], json!(8));
        assert_eq!(updated.version, 4);
        let movement = plan.new_record.clone().unwrap();
        assert_eq!(movement.kind, "movement");
        assert_eq!(movement.data["kind"], json!("linen.receive"));
        assert!(plan.stock_effect.is_none());
        let mut expected = pool(8, 5, 5);
        expected.version = 2;
        assert_eq!(plan.linen_pool, Some(expected));
    }

    #[test]
    fn linen_custody_moves_without_stock_and_keep_pool() {
        let cases = [
            (PmsRecordsOperation::LinenReturn, 3, "", (10, 1, 5, 0)),
            (PmsRecordsOperation::LinenWash, 3, "", (10, 1, 5, 0)),
            (PmsRecordsOperation::LinenClean, 2, "", (12, 4, 0, 0)),
            (PmsRecordsOperation::LinenLoss, 1, "weeks", (10, 3, 2, 1)),
        ];
        for (operation, quantity, reason, counters) in cases {
            let facts = linen_facts(5, 5, 5);
            let plan = plan_records(
                &actor(),
                &key(),
                &facts,
                &linen_command(operation, quantity, reason),
                NOW,
            )
            .unwrap();
            let updated = plan.item.clone().unwrap();
            assert_eq!(updated.data["clean"], json!(counters.0));
            assert_eq!(updated.data["issued"], json!(counters.1));
            assert_eq!(updated.data["laundry"], json!(counters.2));
            assert_eq!(updated.data["lost"], json!(counters.3));
            assert_eq!(updated.data["fresh"], json!(5));
            assert_eq!(updated.version, 4);
            let movement = plan.new_record.clone().unwrap();
            assert_eq!(movement.data["kind"], json!(operation.as_str()));
            assert!(plan.stock_effect.is_none());
            assert_eq!(plan.linen_pool, Some(pool(5, 5, 5)));
        }
    }

    #[test]
    fn linen_pool_missing_or_inconsistent_facts_fail() {
        let mut facts = PmsRecordsFacts::empty(property());
        facts.item = Some(item("linen"));
        let error = plan_records(
            &actor(),
            &key(),
            &facts,
            &linen_command(PmsRecordsOperation::LinenReceive, 1, ""),
            NOW,
        )
        .unwrap_err();
        assert_eq!(error.code, "PMS_RECORDS_RECORD_INVALID");
        let facts = linen_facts(11, 5, 5);
        let error = plan_records(
            &actor(),
            &key(),
            &facts,
            &linen_command(PmsRecordsOperation::LinenIssue, 1, ""),
            NOW,
        )
        .unwrap_err();
        assert_eq!(error.code, "PMS_RECORDS_RECORD_INVALID");
    }

    #[test]
    fn linen_shortfall_and_kind_mismatch_fail() {
        let mut facts = PmsRecordsFacts::empty(property());
        facts.item = Some(item("linen"));
        let mut command = movement(PmsRecordsOperation::LinenIssue);
        if let PmsRecordsInput::Movement(input) = &mut command.input {
            input.quantity = 11;
        }
        let error = plan_records(&actor(), &key(), &facts, &command, NOW).unwrap_err();
        assert_eq!(error.code, "PMS_LINEN_SHORT");
        let error = plan_records(
            &actor(),
            &key(),
            &facts,
            &movement(PmsRecordsOperation::MinibarCharge),
            NOW,
        )
        .unwrap_err();
        assert_eq!(error.code, "PMS_ITEM_TYPE");
    }

    #[test]
    fn minibar_charge_posts_entry_due_and_stock() {
        let mut facts = PmsRecordsFacts::empty(property());
        facts.item = Some(item("minibar"));
        facts.account = Some(PmsRecord {
            id: "account-1".into(),
            kind: "guest_account".into(),
            version: 2,
            updated_at: 1,
            data: json!({ "state": "open", "due": 100, "advance": 0, "deposit": 0,
                "refundReserved": 0, "depositRefundReserved": 0, "invoiceId": "" }),
        });
        let mut command = movement(PmsRecordsOperation::MinibarCharge);
        if let PmsRecordsInput::Movement(input) = &mut command.input {
            input.guest_account_id = "account-1".into();
            input.quantity = 2;
        }
        let plan = plan_records(&actor(), &key(), &facts, &command, NOW).unwrap();
        // gross 1000, tax 10% exclusive -> total 1100.
        let entry = plan.new_entry.unwrap();
        assert_eq!(entry.data["total"], json!(1100));
        assert_eq!(entry.data["description"], json!("Towel \u{00d7} 2"));
        assert_eq!(plan.account.unwrap().data["due"], json!(1200));
        let stock = plan.stock_effect.unwrap();
        assert_eq!(stock.quantity_milli, -2000);
        assert_eq!(stock.product_id, "prod-1");
        assert!(
            plan.source_key
                .unwrap()
                .starts_with("minibar:pms-movement-")
        );
    }

    #[test]
    fn lost_save_then_release_states() {
        let mut facts = PmsRecordsFacts::empty(property());
        facts.room = Some(PmsRecord {
            id: "room-1".into(),
            kind: "room".into(),
            version: 1,
            updated_at: 1,
            data: json!({}),
        });
        let save = PmsRecordsCommand {
            operation: PmsRecordsOperation::LostSave,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsRecordsInput::LostSave(PmsLostSaveInput {
                id: None,
                description: "Umbrella".into(),
                room_id: "room-1".into(),
                guest_id: String::new(),
                location: "Lobby".into(),
                notes: String::new(),
                found_date: "2026-11-04".into(),
            }),
        };
        let plan = plan_records(&actor(), &key(), &facts, &save, NOW).unwrap();
        let created = plan.new_record.unwrap();
        assert_eq!(created.kind, "lost");
        assert_eq!(created.data["state"], json!("stored"));

        facts.lost = Some(created);
        let release = PmsRecordsCommand {
            operation: PmsRecordsOperation::LostRelease,
            property_id: "property".into(),
            expected_version: 1,
            input: PmsRecordsInput::LostRelease(PmsLostReleaseInput {
                id: "lost-1".into(),
                state: PmsLostReleaseState::Returned,
                notes: "Handed to guest".into(),
            }),
        };
        // The stored record id is key-derived; point the input at it.
        let mut release = release;
        if let PmsRecordsInput::LostRelease(input) = &mut release.input {
            input.id = facts.lost.as_ref().unwrap().id.clone();
        }
        let plan = plan_records(&actor(), &key(), &facts, &release, NOW).unwrap();
        let updated = plan.lost.unwrap();
        assert_eq!(updated.data["state"], json!("returned"));
        assert_eq!(updated.data["releasedBy"], json!("desk"));
    }
}
