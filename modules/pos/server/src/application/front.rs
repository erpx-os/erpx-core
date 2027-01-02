//! Front catch-all POS executors (census G1, G17, P18–P21).
//!
//! Owner-local equivalents of the TS native client's pre-flight and
//! post-flight checks (`modules/pos/ui/.../native-pos-cash.ts`):
//! command-key pattern, permission matrix, branch/department
//! refusals, bounded raw-body parse and receipt fences. Composition
//! (lead S0) mints [`PosActor`] / [`CashMovementActor`] from the
//! verified Front session, opens the Holding transaction, supplies
//! the repositories/ports below, applies the purchase/context-echo
//! checks owned with the session, and maps the returned receipt
//! [`serde_json::Value`] to the `FrontCatchAllBackend` replies.
//! Nothing here depends on work-projection types.
#![allow(clippy::too_many_arguments)]
use crate::adapters::native_room_charges::application::{PosRoomChargeReader, filter_stage, read};
use crate::adapters::native_room_charges::domain::{
    RoomChargeDecisionInput, RoomChargeQuery, room_charge_decisions,
};
use crate::application::cash_movement::{CashMovementRepository, create_cash_movement};
use crate::application::commands::{
    PosCommandRepository, PosFinancePort, PosHospitalityPort, PosInventoryPort,
    PosOrganizationPort, execute_pos_command,
};
use crate::application::images::{PosImageStorePort, ServedPosImage, pos_product_image};
use crate::domain::cash_movement::{
    CashMovementActor, CreateCashMovement, valid_uuid as cash_valid_uuid,
};
use crate::domain::commands::{
    OPERATION_CUSTOMER_CREATE, PosActor, PosCatalogSnapshot, PosCommand, PosCommandInput,
    PosOperation, PosResult, PosStockRow, valid_uuid,
};
use crate::domain::front::{
    FrontPosContext, front_context_keys_exact, front_native_command, parse_front_pos_context,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, RecordId, TimestampMillis,
};
use serde_json::Value;

/// Mirrors `nativePosCashAvailable()` (`ERPX_NATIVE_POS_CASH_CONFIG`
/// present). In-process, binding presence is the configuration:
/// composition returns true only when the POS backends and pools are
/// bound, so unbound mounts keep the route's 503
/// `NATIVE_POS_COMMAND_REQUIRED`.
pub fn front_native_available(configured: bool) -> bool {
    configured
}

/// TS client request-invalid wire (`NATIVE_POS_CASH_REQUEST_INVALID`
/// through `nativePosCashFailure`): key pattern, unknown operation,
/// malformed/oversize raw body and cash body shape.
fn cash_request_invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_CASH_REQUEST_INVALID",
        "Review the cash amount and reason.",
    )
}

/// TS client response-invalid wire, mapped to 503.
fn response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_POS_CASH_UNAVAILABLE",
        "The native POS cash command is unavailable.",
    )
}

/// TS `keyPattern` (`/^[a-zA-Z0-9:_.-]{8,180}$/`). [`CommandKey`]
/// enforces the identical rule; the front wire keeps the TS
/// client's code and message instead of the holdings-surface
/// `COMMAND_KEY_REQUIRED`.
pub fn validate_front_key(key: &str) -> Result<CommandKey, BusinessError> {
    CommandKey::new(key).map_err(|_| cash_request_invalid())
}

fn has(permissions: &[String], permission: &str) -> bool {
    permissions.iter().any(|held| held == permission)
}

/// TS `command()` permission mapping (`native-pos-cash.ts:757-761`),
/// before the any-of overrides for `connection.*` and
/// `exception.retry`.
pub fn front_native_permission(operation: &str) -> &'static str {
    match operation {
        "kitchen.start" | "kitchen.ready" | "kitchen.cancel" => "pos.kitchen",
        "settings.save" | "accounting.prepare" | "settings.service_policy" => {
            "pos.accounting.prepare"
        }
        "accounting.approve" => "pos.accounting.approve",
        "payment.verify_transfer" | "exception.attach_provider" => "finance.approve",
        "settings.operations"
        | "settings.schedules"
        | "table.create"
        | "register.save"
        | "catalog.save" => "pos.configure",
        "shift.review"
        | "cash.approve"
        | "refund.approve"
        | "refund.reject"
        | "sale.approve_discount"
        | "room_charge_reversal.approve_pos"
        | "room_charge_reversal.reject_pos" => "pos.approve",
        other if other.starts_with("settlement.") => "finance.approve",
        _ => "pos.sell",
    }
}

fn permission_denied(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "POS_PERMISSION_REQUIRED", message)
}

/// TS `command()` gate order (`native-pos-cash.ts:762-779`):
/// kitchen-cancel approval, Company-scope branch refusals, permitted
/// permission, POS module, department. Expiry is judged by the owner
/// (`require_scope` inside `execute_pos_command`), exactly as the TS
/// client deferred it to the native response.
pub fn front_native_permission_gate(
    actor: &PosActor,
    operation: &str,
) -> Result<(), BusinessError> {
    if operation == "kitchen.cancel" && !has(&actor.permissions, "pos.approve") {
        return Err(permission_denied(
            "Kitchen cancellation requires approval access.",
        ));
    }
    if operation.starts_with("connection.") && actor.branch_id.is_some() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "POS_COMPANY_SETTINGS",
            "Connect Stripe from the Company area.",
        ));
    }
    if (operation.starts_with("settlement.") || operation.starts_with("exception."))
        && actor.branch_id.is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "POS_COMPANY_SETTINGS",
            "Reconcile Stripe records from the Company area.",
        ));
    }
    let permitted = if operation.starts_with("connection.") {
        has(&actor.permissions, "pos.payments.configure")
            || has(&actor.permissions, "finance.approve")
    } else if operation == "exception.retry" {
        has(&actor.permissions, "pos.approve") || has(&actor.permissions, "finance.approve")
    } else {
        has(&actor.permissions, front_native_permission(operation))
    };
    if !permitted {
        return Err(permission_denied(
            "Your selected role does not grant this POS command.",
        ));
    }
    if !has(&actor.modules, "pos") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "POS_MODULE_FORBIDDEN",
            "Your current role cannot access POS.",
        ));
    }
    if actor.department_id.is_some() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "POS_BRANCH_REQUIRED",
            "Select a Company or branch for POS.",
        ));
    }
    Ok(())
}

/// TS `cash()` gate order, minus expiry (deferred to the owner
/// inside `create_cash_movement`): `pos.sell`, POS module,
/// department.
fn front_cash_permission_gate(actor: &CashMovementActor) -> Result<(), BusinessError> {
    if !has(&actor.permissions, "pos.sell") {
        return Err(permission_denied(
            "Your selected role does not grant POS selling access.",
        ));
    }
    if !has(&actor.modules, "pos") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "POS_MODULE_FORBIDDEN",
            "Your current role cannot access POS.",
        ));
    }
    if actor.department_id.is_some() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "POS_BRANCH_REQUIRED",
            "Select a Company or branch for POS.",
        ));
    }
    Ok(())
}

/// TS `context(value, actor)` echo check (`native-pos-cash.ts:377-427`),
/// mapped by `nativePosCashFailure`: malformed shape answers the
/// 503 unavailable wire; any field drift answers 409
/// `WORK_CONTEXT_CHANGED`. Composition calls this with the context
/// rendered from its minted selection after the owner transaction.
pub fn require_front_context_echo(
    expected: &FrontPosContext,
    actual: &Value,
) -> Result<(), BusinessError> {
    if !front_context_keys_exact(actual) {
        return Err(response_invalid());
    }
    let changed = || {
        BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before retrying.",
        )
    };
    let Some(parsed) = parse_front_pos_context(actual) else {
        return Err(changed());
    };
    if parsed.expires_at < 1 || !expected.matches_echo(&parsed) {
        return Err(changed());
    }
    Ok(())
}

/// Receipt fences mirroring the TS client's `commandReceipt`
/// generated-id and Company-id checks plus the holdings HTTP
/// layer's Company-scope check (`commands_http.rs` execute_inner):
/// the owner already proved acknowledgement inside
/// `execute_pos_command`, so only corrupt-store shapes fail here.
fn validate_native_receipt(
    command: &PosCommand,
    result: &PosResult,
    company_id: &str,
) -> Result<(), BusinessError> {
    if result.id.is_empty() || result.id.chars().count() > 200 {
        return Err(response_invalid());
    }
    if result.version.is_some_and(|version| version < 1) {
        return Err(response_invalid());
    }
    let generated = matches!(
        command.operation,
        PosOperation::ShiftOpen
            | PosOperation::SaleCreate
            | PosOperation::SaleSplit
            | PosOperation::PaymentCreate
            | PosOperation::TableCreate
            | PosOperation::RefundRequest
            | PosOperation::RoomChargeReversalRequest
    ) || matches!(
        &command.input,
        PosCommandInput::RegisterSave(input) if input.id.is_none()
    );
    if generated && !valid_uuid(&result.id) {
        return Err(response_invalid());
    }
    let company_scoped = matches!(
        command.operation,
        PosOperation::SettingsSave
            | PosOperation::AccountingPrepare
            | PosOperation::SettingsSchedules
            | PosOperation::SettingsServicePolicy
            | PosOperation::AccountingApprove
    );
    if company_scoped && result.id != company_id {
        return Err(response_invalid());
    }
    Ok(())
}

/// Front native command leg (P19): key pattern, closed-set and
/// permission/store-scope gates in TS client order, bounded raw
/// body, owner parse and execute, receipt fences. Returns the
/// receipt data value (the TS client's narrowed receipt shape is
/// the owner's `PosResult` wire). `cash.create` never reaches this
/// executor; composition routes it to [`execute_front_cash_create`].
pub async fn execute_front_native_command<R, F, I, H, O>(
    actor: &PosActor,
    operation: &str,
    key: &str,
    raw_body: &str,
    catalog: Option<&PosCatalogSnapshot>,
    stock: Option<&[PosStockRow]>,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    hospitality: &mut H,
    organization: &mut O,
    now: TimestampMillis,
) -> Result<Value, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
    H: PosHospitalityPort,
    O: PosOrganizationPort,
{
    let key = validate_front_key(key).map_err(R::Error::from)?;
    if !front_native_command(operation) {
        return Err(cash_request_invalid().into());
    }
    let Some(operation_kind) = PosOperation::parse(operation) else {
        return Err(cash_request_invalid().into());
    };
    front_native_permission_gate(actor, operation).map_err(R::Error::from)?;
    if raw_body.chars().count() > 64 * 1024 {
        return Err(cash_request_invalid().into());
    }
    let value: Value = serde_json::from_slice(raw_body.as_bytes())
        .map_err(|_| R::Error::from(cash_request_invalid()))?;
    let command = PosCommand::parse(operation_kind, key, &value).map_err(R::Error::from)?;
    let result = execute_pos_command(
        actor,
        &command,
        repository,
        catalog,
        stock,
        finance,
        inventory,
        hospitality,
        organization,
        now,
    )
    .await?;
    validate_native_receipt(&command, &result, actor.company_id.as_str())
        .map_err(R::Error::from)?;
    Ok(result.to_wire())
}

const CASH_BODY_LIMIT: usize = 8 * 1024;
const AMOUNT_LIMIT: i64 = 99_999_999_999;

/// TS `body()` shape (`native-pos-cash.ts:212-239`) minus the bounds
/// the owner re-validates with its own wire: exact keys, 8 KiB,
/// identifier, integer versions, non-zero bounded amount, reason
/// byte bound. Amount/version bounds are repeated here because the
/// TS client judged them before transport; the domain validation
/// inside `create_cash_movement` remains the holdings-surface
/// authority for out-of-shape values that pass this parse.
fn parse_front_cash_body(
    raw_body: &str,
    key: CommandKey,
) -> Result<CreateCashMovement, BusinessError> {
    if raw_body.chars().count() > CASH_BODY_LIMIT {
        return Err(cash_request_invalid());
    }
    let value: Value =
        serde_json::from_slice(raw_body.as_bytes()).map_err(|_| cash_request_invalid())?;
    let Some(object) = value.as_object() else {
        return Err(cash_request_invalid());
    };
    if object.len() != 4
        || !object.contains_key("id")
        || !object.contains_key("expectedVersion")
        || !object.contains_key("amountMinor")
        || !object.contains_key("reason")
    {
        return Err(cash_request_invalid());
    }
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.chars().count() <= 200)
        .ok_or_else(cash_request_invalid)?;
    let shift_id = RecordId::new(id).map_err(|_| cash_request_invalid())?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|version| *version >= 1)
        .ok_or_else(cash_request_invalid)?;
    let amount_minor = object
        .get("amountMinor")
        .and_then(Value::as_i64)
        .filter(|amount| *amount != 0 && amount.abs() <= AMOUNT_LIMIT)
        .ok_or_else(cash_request_invalid)?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .filter(|reason| reason.chars().count() <= 1_000)
        .ok_or_else(cash_request_invalid)?;
    Ok(CreateCashMovement {
        key,
        shift_id,
        expected_version,
        amount_minor,
        reason: reason.to_owned(),
    })
}

/// Front `cash.create` leg (P19 cash exception): key pattern,
/// `pos.sell`/module/department gates, bounded exact body, owner
/// cash-movement execution, exact `{id}` uuid receipt.
pub async fn execute_front_cash_create<R: CashMovementRepository>(
    actor: &CashMovementActor,
    key: &str,
    raw_body: &str,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Value, R::Error> {
    let key = validate_front_key(key).map_err(R::Error::from)?;
    front_cash_permission_gate(actor).map_err(R::Error::from)?;
    let command = parse_front_cash_body(raw_body, key).map_err(R::Error::from)?;
    let receipt = create_cash_movement(actor, &command, repository, now).await?;
    if !cash_valid_uuid(&receipt.id) {
        return Err(response_invalid().into());
    }
    Ok(receipt.to_wire())
}

/// Front POS writer leg (P20): `customer.create` only on the front
/// surface. Every other operation is refused with the route's
/// forbidden wire before any repository access; composition routes
/// native-required operations to [`execute_front_native_command`]
/// and the PMS reversal decisions to
/// [`execute_front_pms_room_charge`]. Permission is the owner's
/// `pos.sell` gate inside `execute_pos_command`, as in the TS
/// writer's fallthrough.
pub async fn execute_front_pos_command<R, F, I, H, O>(
    actor: &PosActor,
    operation: &str,
    body: &Value,
    key: &str,
    catalog: Option<&PosCatalogSnapshot>,
    stock: Option<&[PosStockRow]>,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    hospitality: &mut H,
    organization: &mut O,
    now: TimestampMillis,
) -> Result<Value, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
    H: PosHospitalityPort,
    O: PosOrganizationPort,
{
    if operation != OPERATION_CUSTOMER_CREATE {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FRONT_COMMAND_FORBIDDEN",
            "Configuration and approvals are handled in ERPX.",
        )
        .into());
    }
    let key = CommandKey::new(key).map_err(R::Error::from)?;
    let command =
        PosCommand::parse(PosOperation::CustomerCreate, key, body).map_err(R::Error::from)?;
    let result = execute_pos_command(
        actor,
        &command,
        repository,
        catalog,
        stock,
        finance,
        inventory,
        hospitality,
        organization,
        now,
    )
    .await?;
    if !valid_uuid(&result.id) {
        return Err(response_invalid().into());
    }
    Ok(result.to_wire())
}

/// Front PMS room-charge decision leg (P18). Binds through the POS
/// reversal workflow: `approve_pms`/`reject_pms` parse as
/// `RoomChargeReversalReview` and execute via
/// `room_charge_reversal_review`, whose PMS-approve branch runs the
/// `sale.reverse_room_charge` rewrite internally
/// (`execute_room_charge_reversal`, TS pos-core.ts:1214-1217).
/// Binding the front leg to the bare `sale.reverse_room_charge`
/// operation instead would always fail the workflow gate
/// (`POS_REVERSAL_WORKFLOW_REQUIRED`; domain `commands.rs:836`,
/// application `sale_reverse_room_charge`), so it is refused here.
pub async fn execute_front_pms_room_charge<R, F, I, H, O>(
    actor: &PosActor,
    operation: &str,
    body: &Value,
    key: &str,
    catalog: Option<&PosCatalogSnapshot>,
    stock: Option<&[PosStockRow]>,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    hospitality: &mut H,
    organization: &mut O,
    now: TimestampMillis,
) -> Result<Value, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
    H: PosHospitalityPort,
    O: PosOrganizationPort,
{
    let operation_kind = match operation {
        "room_charge_reversal.approve_pms" => PosOperation::RoomChargeReversalApprovePms,
        "room_charge_reversal.reject_pms" => PosOperation::RoomChargeReversalRejectPms,
        _ => {
            return Err(BusinessError::invalid(
                "POS_COMMAND_INVALID",
                "Review the POS command fields.",
            )
            .into());
        }
    };
    let key = CommandKey::new(key).map_err(R::Error::from)?;
    let command = PosCommand::parse(operation_kind, key, body).map_err(R::Error::from)?;
    let result = execute_pos_command(
        actor,
        &command,
        repository,
        catalog,
        stock,
        finance,
        inventory,
        hospitality,
        organization,
        now,
    )
    .await?;
    Ok(result.to_wire())
}

/// Build the queue read query from composition-resolved Front facts
/// (permissions, department flag, purchase axes) exactly as the
/// native room-charge HTTP layer derives its decisions
/// (`room_charge_decisions`).
pub fn front_room_charge_query(
    company: String,
    branch: Option<String>,
    property: Option<String>,
    input: &RoomChargeDecisionInput,
) -> RoomChargeQuery {
    let (actor, package) = room_charge_decisions(input);
    RoomChargeQuery {
        company,
        branch,
        property,
        actor,
        package,
    }
}

/// Front room-charge reversal queue leg (G1): owner read plus the
/// retained post-read stage filter (`row.stage === app`). The
/// ingress applies the same filter to the returned rows; passing
/// the app stage here keeps the `LIMIT 100` read semantics intact
/// (the stage is never pushed into SQL).
pub async fn execute_front_room_charges<R: PosRoomChargeReader + ?Sized>(
    reader: &R,
    query: &RoomChargeQuery,
    stage: &str,
) -> Result<Vec<Value>, BusinessError> {
    Ok(filter_stage(read(reader, query).await?, stage))
}

/// Front product-image leg (G17). Gate order mirrors the TS adapter
/// (`posProductImage`): `pos.read` permission first (also module,
/// expiry and department refusal via the owner `require_read`),
/// then the purchased-capability gate composition resolved for
/// `pos.sales` history (denial error supplied verbatim, e.g. the
/// commercial `PACKAGE_REQUIRED` wire), then the owner serve path.
/// The front route never passes an original variant, so the
/// preview bytes are served (`original = false`), matching the TS
/// default.
pub async fn serve_front_pos_image<S: PosImageStorePort>(
    store: &mut S,
    actor: &PosActor,
    purchase: Result<(), BusinessError>,
    now: TimestampMillis,
    image_id: &str,
) -> Result<ServedPosImage, BusinessError> {
    actor.require_read(now)?;
    purchase?;
    pos_product_image(store, actor, now, image_id, false).await
}

/// Raw-reply headers for [`serve_front_pos_image`], mirroring the
/// TS adapter response and `images_http::served_response`:
/// content type/length, private no-store, nosniff and the
/// sandboxed CSP. Composition maps them to the ingress raw reply.
pub fn front_pos_image_headers(served: &ServedPosImage) -> Vec<(String, String)> {
    vec![
        ("content-type".to_owned(), served.media_type.clone()),
        ("content-length".to_owned(), served.size.to_string()),
        ("cache-control".to_owned(), "private, no-store".to_owned()),
        ("x-content-type-options".to_owned(), "nosniff".to_owned()),
        (
            "content-security-policy".to_owned(),
            "default-src 'none'".to_owned(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::cash_movement::CashMovementFuture;
    use crate::application::commands::PosFuture;
    use crate::domain::commands::{
        PosBankTransaction, PosBootstrapCommerceSettings, PosBootstrapWarehouse, PosCashMovement,
        PosConsumptionPart, PosFulfillment, PosFulfillmentInsert, PosFulfillmentReturnFacts,
        PosFulfillmentSplitFacts, PosFulfillmentStock, PosInvoiceAllocationRequest,
        PosInvoiceRequest, PosJournalRequest, PosLine, PosLineDetail, PosLineDiscountRow,
        PosLineInsert, PosLineSplitRow, PosPayment, PosPaymentInsert, PosPaymentRefundRow,
        PosReceiptRequest, PosRefund, PosRefundDetail, PosRefundLineRow, PosRefundPaymentRequest,
        PosRegister, PosReturnPart, PosSale, PosSaleMoneyRequest, PosSettings, PosSettledPayment,
        PosShift, RefundRequestInput, SaleCreateInput, source_invalid,
    };
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };
    use serde_json::json;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
    const KEY: &str = "command-key-0001";
    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn actor(permissions: &[&str], branch: Option<&str>) -> PosActor {
        PosActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: branch.map(|value| RecordId::new(value).unwrap()),
            department_id: None,
            assignment_id: AssignmentId::new("assign-1").unwrap(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: vec!["pos".to_owned()],
            expires_at: NOW.get() + 60_000,
        }
    }

    fn cash_actor(permissions: &[&str]) -> CashMovementActor {
        CashMovementActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: AssignmentId::new("assign-1").unwrap(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: vec!["pos".to_owned()],
            expires_at: NOW.get() + 60_000,
        }
    }

    #[test]
    fn key_pattern_matches_ts_client() {
        assert!(validate_front_key(KEY).is_ok());
        assert!(validate_front_key("a:b_c-d.e1234567").is_ok());
        for bad in ["short", "has space in key", "slash/key/12345"] {
            let error = validate_front_key(bad).unwrap_err();
            assert_eq!(error.code, "POS_CASH_REQUEST_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        assert!(front_native_available(true));
        assert!(!front_native_available(false));
    }

    #[test]
    fn permission_mapping_matches_ts_command() {
        assert_eq!(front_native_permission("kitchen.start"), "pos.kitchen");
        assert_eq!(front_native_permission("kitchen.cancel"), "pos.kitchen");
        assert_eq!(front_native_permission("kitchen.send"), "pos.sell");
        assert_eq!(
            front_native_permission("settings.save"),
            "pos.accounting.prepare"
        );
        assert_eq!(
            front_native_permission("accounting.prepare"),
            "pos.accounting.prepare"
        );
        assert_eq!(
            front_native_permission("accounting.approve"),
            "pos.accounting.approve"
        );
        assert_eq!(
            front_native_permission("payment.verify_transfer"),
            "finance.approve"
        );
        assert_eq!(
            front_native_permission("settlement.match"),
            "finance.approve"
        );
        assert_eq!(
            front_native_permission("exception.attach_provider"),
            "finance.approve"
        );
        assert_eq!(front_native_permission("catalog.save"), "pos.configure");
        assert_eq!(front_native_permission("table.create"), "pos.configure");
        assert_eq!(front_native_permission("shift.review"), "pos.approve");
        assert_eq!(
            front_native_permission("room_charge_reversal.reject_pos"),
            "pos.approve"
        );
        assert_eq!(front_native_permission("sale.create"), "pos.sell");
        assert_eq!(
            front_native_permission("room_charge_reversal.request"),
            "pos.sell"
        );
    }

    #[test]
    fn native_gate_refuses_in_ts_order() {
        // kitchen.cancel needs approval access on top of pos.kitchen.
        let error = front_native_permission_gate(&actor(&["pos.kitchen"], None), "kitchen.cancel")
            .unwrap_err();
        assert_eq!(error.code, "POS_PERMISSION_REQUIRED");
        assert_eq!(
            error.message,
            "Kitchen cancellation requires approval access."
        );

        // Company-scope branch refusals precede the permission failure.
        let branched = actor(&[], Some("branch-1"));
        let error = front_native_permission_gate(&branched, "connection.create").unwrap_err();
        assert_eq!(error.code, "POS_COMPANY_SETTINGS");
        assert_eq!(error.message, "Connect Stripe from the Company area.");
        let error = front_native_permission_gate(&branched, "settlement.refresh").unwrap_err();
        assert_eq!(error.code, "POS_COMPANY_SETTINGS");
        assert_eq!(
            error.message,
            "Reconcile Stripe records from the Company area."
        );

        // Plain permission, module and department refusals.
        let error =
            front_native_permission_gate(&actor(&["pos.sell"], None), "kitchen.start").unwrap_err();
        assert_eq!(error.code, "POS_PERMISSION_REQUIRED");
        let mut no_module = actor(&["pos.sell"], None);
        no_module.modules.clear();
        let error = front_native_permission_gate(&no_module, "sale.create").unwrap_err();
        assert_eq!(error.code, "POS_MODULE_FORBIDDEN");
        let mut department = actor(&["pos.sell"], None);
        department.department_id = Some(RecordId::new("dept-1").unwrap());
        let error = front_native_permission_gate(&department, "sale.create").unwrap_err();
        assert_eq!(error.code, "POS_BRANCH_REQUIRED");

        // Any-of duties pass their gates.
        assert!(
            front_native_permission_gate(
                &actor(&["pos.payments.configure"], None),
                "connection.refresh"
            )
            .is_ok()
        );
        assert!(
            front_native_permission_gate(&actor(&["finance.approve"], None), "exception.retry")
                .is_ok()
        );
        assert!(
            front_native_permission_gate(&actor(&["pos.approve"], None), "exception.retry").is_ok()
        );
    }

    fn expected_context() -> FrontPosContext {
        FrontPosContext {
            user_id: "user-1".into(),
            holding_id: "h001".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            branch_slug: Some("branch".into()),
            department_slug: None,
            assignment_id: "assign-1".into(),
            assignment_version: 3,
            revision: 7,
            role: "cashier".into(),
            assignment_scope_kind: "branch".into(),
            modules: vec!["pos".into()],
            permissions: vec!["pos.sell".into()],
            expires_at: NOW.get() + 60_000,
        }
    }

    fn context_value() -> Value {
        json!({
            "userId": "user-1",
            "holdingId": "h001",
            "companyId": "company-1",
            "branchId": "branch-1",
            "departmentId": null,
            "branchSlug": "branch",
            "departmentSlug": null,
            "assignmentId": "assign-1",
            "assignmentVersion": 3,
            "revision": 7,
            "role": "cashier",
            "assignmentScopeKind": "branch",
            "modules": ["pos"],
            "permissions": ["pos.sell"],
            "expiresAt": NOW.get() + 60_000,
        })
    }

    #[test]
    fn context_echo_invalid_vs_changed() {
        let expected = expected_context();
        assert!(require_front_context_echo(&expected, &context_value()).is_ok());

        let mut missing = context_value();
        missing.as_object_mut().unwrap().remove("role");
        let error = require_front_context_echo(&expected, &missing).unwrap_err();
        assert_eq!(error.code, "NATIVE_POS_CASH_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);

        let mut changed = context_value();
        changed["role"] = json!("manager");
        let error = require_front_context_echo(&expected, &changed).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            error.message,
            "Your work role changed. Reload and review before retrying."
        );

        let mut stale = context_value();
        stale["expiresAt"] = json!(0);
        let error = require_front_context_echo(&expected, &stale).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    struct CashFake {
        movement_id: String,
    }

    impl CashMovementRepository for CashFake {
        type Error = BusinessError;

        fn digest<'a>(&'a mut self, _: &'a str) -> CashMovementFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok(HASH.to_owned()) })
        }
        fn receipt<'a>(
            &'a mut self,
            _: &'a str,
        ) -> CashMovementFuture<'a, Option<crate::domain::cash_movement::CashReceipt>, Self::Error>
        {
            Box::pin(async move { Ok(None) })
        }
        fn shift<'a>(
            &'a mut self,
            _: &'a CompanyId,
            _: &'a str,
        ) -> CashMovementFuture<'a, Option<crate::domain::cash_movement::CashShift>, Self::Error>
        {
            Box::pin(async move {
                Ok(Some(crate::domain::cash_movement::CashShift {
                    id: "shift-1".into(),
                    company_id: "company-1".into(),
                    branch_id: "branch-1".into(),
                    business_date: "2026-12-16".into(),
                    state: "open".into(),
                    version: 2,
                }))
            })
        }
        fn setup_exists<'a>(
            &'a mut self,
            _: &'a CompanyId,
        ) -> CashMovementFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn day_writable<'a>(
            &'a mut self,
            _: &'a CompanyId,
            _: &'a str,
            _: &'a str,
        ) -> CashMovementFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn insert_movement<'a>(
            &'a mut self,
            _: &'a crate::domain::cash_movement::ValidatedCashMovement,
            _: &'a UserId,
            _: TimestampMillis,
        ) -> CashMovementFuture<'a, String, Self::Error> {
            let id = self.movement_id.clone();
            Box::pin(async move { Ok(id) })
        }
        fn bump_shift<'a>(
            &'a mut self,
            _: &'a str,
            _: i64,
        ) -> CashMovementFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn insert_receipt<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a CompanyId,
            _: &'a str,
            _: &'a str,
            _: TimestampMillis,
        ) -> CashMovementFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn audit<'a>(
            &'a mut self,
            _: &'a CashMovementActor,
            _: &'a crate::domain::cash_movement::ValidatedCashMovement,
            _: &'a crate::domain::cash_movement::CashMovementReceipt,
            _: TimestampMillis,
        ) -> CashMovementFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }
        fn readback<'a>(
            &'a mut self,
            movement_id: &'a str,
            _: &'a str,
        ) -> CashMovementFuture<
            'a,
            Option<crate::domain::cash_movement::CashMovementReadback>,
            Self::Error,
        > {
            let id = movement_id.to_owned();
            Box::pin(async move {
                Ok(Some(crate::domain::cash_movement::CashMovementReadback {
                    id,
                    shift_id: "shift-1".into(),
                    amount_minor: 5_000,
                    reason: "Float top-up".into(),
                    approved_by: None,
                    created_at: NOW.get(),
                    shift_version: 3,
                    shift_state: "open".into(),
                }))
            })
        }
    }

    #[tokio::test]
    async fn cash_create_happy_and_gates() {
        let body =
            r#"{"id":"shift-1","expectedVersion":2,"amountMinor":5000,"reason":"Float top-up"}"#;
        let mut repo = CashFake {
            movement_id: "123e4567-e89b-42d3-a456-426614174001".into(),
        };
        let value =
            execute_front_cash_create(&cash_actor(&["pos.sell"]), KEY, body, &mut repo, NOW)
                .await
                .unwrap();
        assert_eq!(value, json!({"id": "123e4567-e89b-42d3-a456-426614174001"}));

        let error =
            execute_front_cash_create(&cash_actor(&["pos.read"]), KEY, body, &mut repo, NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "POS_PERMISSION_REQUIRED");
        assert_eq!(
            error.message,
            "Your selected role does not grant POS selling access."
        );

        let mut department = cash_actor(&["pos.sell"]);
        department.department_id = Some(RecordId::new("dept-1").unwrap());
        let error = execute_front_cash_create(&department, KEY, body, &mut repo, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_BRANCH_REQUIRED");

        for bad in [
            r#"{"id":"shift-1","expectedVersion":2,"amountMinor":0,"reason":"Float"}"#,
            r#"{"id":"shift-1","expectedVersion":2,"amountMinor":5000,"reason":"Float","extra":1}"#,
            "not json",
        ] {
            let error =
                execute_front_cash_create(&cash_actor(&["pos.sell"]), KEY, bad, &mut repo, NOW)
                    .await
                    .unwrap_err();
            assert_eq!(error.code, "POS_CASH_REQUEST_INVALID", "{bad}");
        }
    }

    struct RoomProbe {
        rows: Vec<crate::adapters::native_room_charges::domain::RoomChargeRow>,
    }

    impl PosRoomChargeReader for RoomProbe {
        fn rows<'a>(
            &'a self,
            _: &'a RoomChargeQuery,
        ) -> crate::adapters::native_room_charges::application::RoomChargeFuture<
            'a,
            Vec<crate::adapters::native_room_charges::domain::RoomChargeRow>,
        > {
            let rows = self.rows.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    fn room_row(
        id: &str,
        state: &str,
    ) -> crate::adapters::native_room_charges::domain::RoomChargeRow {
        crate::adapters::native_room_charges::domain::RoomChargeRow {
            id: id.into(),
            company_id: "company-1".into(),
            branch_id: "branch-1".into(),
            sale_id: "sale-1".into(),
            property_id: "prop-1".into(),
            sale_version: 2,
            property_version: 3,
            restock_line_ids_json: None,
            number: "POS-1".into(),
            state: state.into(),
            version: 1,
            reason: "Wrong room".into(),
            amount_minor: 10_000,
            requested_by: "requester".into(),
            pos_approved_by: None,
            created_by: "cashier".into(),
            charged_by: None,
            updated_at: NOW.get(),
            source_current: true,
        }
    }

    #[tokio::test]
    async fn room_charges_filter_stage_and_gates() {
        use crate::adapters::native_room_charges::domain::RoomChargeDecisionInput;
        let reader = RoomProbe {
            rows: vec![
                room_row("rc-pos", "requested"),
                room_row("rc-pms", "pos_approved"),
            ],
        };
        let input = RoomChargeDecisionInput {
            user_id: "reviewer".into(),
            person_user_ids: vec![],
            pos_approve: true,
            pms_approve: false,
            department: false,
            enforced: false,
            axes: vec![],
        };
        let query = front_room_charge_query(
            "company-1".into(),
            Some("branch-1".into()),
            Some("prop-1".into()),
            &input,
        );
        let rows = execute_front_room_charges(&reader, &query, "pos")
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], "rc-pos");
        assert_eq!(rows[0]["canAct"], true);

        let rows = execute_front_room_charges(&reader, &query, "pms")
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["canAct"], false);
        assert_eq!(
            rows[0]["reasonDisabled"],
            "The selected assignment requires pms.approve."
        );

        let mut department = input;
        department.department = true;
        let query = front_room_charge_query("company-1".into(), None, None, &department);
        let error = execute_front_room_charges(&reader, &query, "pos")
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_BRANCH_REQUIRED");
    }

    struct ImageFake {
        bytes: Vec<u8>,
        source_calls: usize,
    }

    impl PosImageStorePort for ImageFake {
        fn require_image_source<'a>(
            &'a mut self,
            _: &'a PosActor,
            _: &'a str,
        ) -> crate::application::commands::PosFuture<'a, crate::application::images::ImageSourceFacts>
        {
            self.source_calls += 1;
            let digest = crate::domain::images::sha256_hex(&self.bytes);
            Box::pin(async move {
                Ok(crate::application::images::ImageSourceFacts {
                    product_id: "product-1".into(),
                    object_key: "obj".into(),
                    thumbnail_key: "thumb".into(),
                    mime_type: "image/png".into(),
                    sha256: digest.clone(),
                    thumbnail_checksum_sha256: digest,
                    attachment_source_id: "source-1".into(),
                    attachment_link_id: "link-1".into(),
                    attachment_set_id: "set-1".into(),
                })
            })
        }
        fn read_file<'a>(
            &'a mut self,
            object_key: &'a str,
        ) -> crate::application::commands::PosFuture<'a, Option<Vec<u8>>> {
            let bytes = (object_key == "thumb").then(|| self.bytes.clone());
            Box::pin(async move { Ok(bytes) })
        }
        fn record_access<'a>(
            &'a mut self,
            _: &'a PosActor,
            _: &'a crate::application::images::ImageSourceFacts,
            _: bool,
        ) -> crate::application::commands::PosFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    #[tokio::test]
    async fn front_image_preview_gate_order() {
        let png = vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];
        let mut store = ImageFake {
            bytes: png.clone(),
            source_calls: 0,
        };
        let served = serve_front_pos_image(
            &mut store,
            &actor(&["pos.read"], Some("branch-1")),
            Ok(()),
            NOW,
            "pos-image-x",
        )
        .await
        .unwrap();
        assert_eq!(served.bytes, png);
        assert_eq!(served.media_type, "image/webp");
        let headers = front_pos_image_headers(&served);
        assert!(headers.contains(&(
            "content-security-policy".into(),
            "default-src 'none'".into()
        )));
        assert!(headers.contains(&("cache-control".into(), "private, no-store".into())));

        let mut store = ImageFake {
            bytes: png.clone(),
            source_calls: 0,
        };
        let denial = BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "This package does not permit the requested work.",
        );
        let error = serve_front_pos_image(
            &mut store,
            &actor(&["pos.read"], Some("branch-1")),
            Err(denial),
            NOW,
            "pos-image-x",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert_eq!(store.source_calls, 0);

        let mut store = ImageFake {
            bytes: png,
            source_calls: 0,
        };
        let error = serve_front_pos_image(
            &mut store,
            &actor(&["pos.sell"], Some("branch-1")),
            Ok(()),
            NOW,
            "pos-image-x",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "POS_PERMISSION_REQUIRED");
        assert_eq!(store.source_calls, 0);
    }

    struct Ports;

    #[allow(unused_variables)]
    impl PosFinancePort for Ports {
        fn open_period<'a>(
            &'a mut self,
            company: &'a CompanyId,
            date: &'a str,
        ) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn post_journal<'a>(
            &'a mut self,
            request: &'a PosJournalRequest,
        ) -> PosFuture<'a, Option<String>> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn party_exists<'a>(
            &'a mut self,
            company: &'a CompanyId,
            party_id: &'a str,
        ) -> PosFuture<'a, bool> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn record_receipt<'a>(&'a mut self, request: &'a PosReceiptRequest) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn record_invoice<'a>(&'a mut self, request: &'a PosInvoiceRequest) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn bank_transaction<'a>(
            &'a mut self,
            company: &'a CompanyId,
            id: &'a str,
        ) -> PosFuture<'a, Option<PosBankTransaction>> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn attach_bank_payment<'a>(
            &'a mut self,
            bank_transaction_id: &'a str,
            finance_payment_id: &'a str,
        ) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn record_refund_payment<'a>(
            &'a mut self,
            request: &'a PosRefundPaymentRequest,
        ) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn capture_sale_money<'a>(
            &'a mut self,
            request: &'a PosSaleMoneyRequest,
        ) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn allocate_invoice<'a>(
            &'a mut self,
            request: &'a PosInvoiceAllocationRequest,
        ) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
    }

    #[allow(unused_variables)]
    impl PosInventoryPort for Ports {
        fn queue_consumption<'a>(
            &'a mut self,
            parts: &'a [PosConsumptionPart],
        ) -> PosFuture<'a, i64> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn queue_return<'a>(&'a mut self, parts: &'a [PosReturnPart]) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
    }

    #[allow(unused_variables)]
    impl PosHospitalityPort for Ports {
        fn hotel_day_open<'a>(
            &'a mut self,
            company: &'a CompanyId,
            property_id: &'a str,
            branch_id: &'a str,
            date: &'a str,
        ) -> PosFuture<'a, bool> {
            Box::pin(async { Ok(false) })
        }
        fn room_charge_exists<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool> {
            Box::pin(async { Ok(false) })
        }
    }

    #[allow(unused_variables)]
    impl PosOrganizationPort for Ports {
        fn issuer_name<'a>(&'a mut self, company: &'a CompanyId) -> PosFuture<'a, String> {
            Box::pin(async { Ok("Issuer".to_owned()) })
        }
    }

    /// Receipt-replay fake: digest is fixed and the stored receipt
    /// (matching hash, owner-shaped result) short-circuits business
    /// execution exactly as the production idempotency replay does.
    /// Remaining required methods fail closed like the trait defaults.
    struct ReplayRepo {
        result_json: Option<String>,
    }

    #[allow(unused_variables)]
    impl PosCommandRepository for ReplayRepo {
        type Error = BusinessError;

        fn digest<'a>(&'a mut self, value: &'a str) -> PosFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok(HASH.to_owned()) })
        }
        fn receipt<'a>(
            &'a mut self,
            key: &'a str,
        ) -> PosFuture<'a, Option<crate::domain::commands::PosReceipt>, Self::Error> {
            let result_json = self.result_json.clone();
            Box::pin(async move {
                Ok(
                    result_json.map(|result_json| crate::domain::commands::PosReceipt {
                        request_hash: HASH.to_owned(),
                        result_json,
                    }),
                )
            })
        }
        fn insert_receipt<'a>(
            &'a mut self,
            key: &'a str,
            company: &'a CompanyId,
            request_hash: &'a str,
            result_json: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn audit<'a>(
            &'a mut self,
            actor: &'a PosActor,
            operation: &'a str,
            record_id: &'a str,
            input: &'a str,
            result: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }
        fn new_id(&mut self) -> PosFuture<'_, String, Self::Error> {
            Box::pin(async move { Ok("123e4567-e89b-42d3-a456-426614174002".to_owned()) })
        }
        fn business_date<'a>(
            &'a mut self,
            company: &'a CompanyId,
            now: TimestampMillis,
        ) -> PosFuture<'a, String, Self::Error> {
            Box::pin(async move { Err(source_invalid().into()) })
        }
        fn settings<'a>(
            &'a mut self,
            company: &'a CompanyId,
        ) -> PosFuture<'a, Option<PosSettings>, Self::Error> {
            Box::pin(async move {
                Ok(Some(PosSettings {
                    enabled: true,
                    currency: "THB".into(),
                    cashier_discount_bps: 0,
                    accounts_json: "{}".into(),
                    accounting_approved_by: Some("finance".into()),
                    accounting_prepared_by: None,
                    catalogue_schedules_json: "[]".into(),
                    version: 1,
                }))
            })
        }
        fn pos_customer_duplicate_name<'a>(
            &'a mut self,
            company: &'a CompanyId,
            name: &'a str,
            phone_digits: &'a str,
            email: &'a str,
        ) -> PosFuture<'a, Option<String>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_pos_customer<'a>(
            &'a mut self,
            customer_id: &'a str,
            company: &'a CompanyId,
            code: &'a str,
            name: &'a str,
            currency: &'a str,
            phone: Option<&'a str>,
            email: Option<&'a str>,
            address_json: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_company_exists<'a>(
            &'a mut self,
            company: &'a CompanyId,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_settings_exists<'a>(
            &'a mut self,
            company: &'a CompanyId,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_registers<'a>(
            &'a mut self,
            company: &'a CompanyId,
            mode: &'a str,
        ) -> PosFuture<'a, Vec<PosRegister>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_commerce_settings<'a>(
            &'a mut self,
            company: &'a CompanyId,
        ) -> PosFuture<'a, Option<PosBootstrapCommerceSettings>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_chart_currency<'a>(
            &'a mut self,
            chart_id: &'a str,
            company: &'a CompanyId,
        ) -> PosFuture<'a, Option<String>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_account_exists<'a>(
            &'a mut self,
            account_id: &'a str,
            company: &'a CompanyId,
            chart_id: &'a str,
            category: &'a str,
            currency: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_warehouse_in_branch<'a>(
            &'a mut self,
            warehouse_id: &'a str,
            company: &'a CompanyId,
            branch_id: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_warehouses<'a>(
            &'a mut self,
            company: &'a CompanyId,
        ) -> PosFuture<'a, Vec<PosBootstrapWarehouse>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_bank_accounts<'a>(
            &'a mut self,
            company: &'a CompanyId,
            chart_id: &'a str,
            currency: &'a str,
        ) -> PosFuture<'a, Vec<String>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_account_code_exists<'a>(
            &'a mut self,
            chart_id: &'a str,
            code: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_bootstrap_account<'a>(
            &'a mut self,
            account_id: &'a str,
            chart_id: &'a str,
            company: &'a CompanyId,
            code: &'a str,
            name: &'a str,
            category: &'a str,
            currency: Option<&'a str>,
            is_control: bool,
            control_kind: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bootstrap_register_name_exists<'a>(
            &'a mut self,
            company: &'a CompanyId,
            branch_id: &'a str,
            name: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_bootstrap_settings<'a>(
            &'a mut self,
            company: &'a CompanyId,
            currency: &'a str,
            accounts_json: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_bootstrap_register<'a>(
            &'a mut self,
            register_id: &'a str,
            company: &'a CompanyId,
            branch_id: &'a str,
            warehouse_id: &'a str,
            name: &'a str,
            mode: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn prepare_bootstrap_accounting<'a>(
            &'a mut self,
            company: &'a CompanyId,
            accounts_json: &'a str,
            prepared_by: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn same_person<'a>(
            &'a mut self,
            company: &'a CompanyId,
            left: &'a str,
            right: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn save_operational_settings<'a>(
            &'a mut self,
            company: &'a CompanyId,
            expected_version: i64,
            enabled: bool,
            cashier_discount_bps: i64,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn approve_accounting<'a>(
            &'a mut self,
            company: &'a CompanyId,
            approved_by: &'a str,
            expected_version: i64,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn table_name_exists<'a>(
            &'a mut self,
            register_id: &'a str,
            name: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_table<'a>(
            &'a mut self,
            id: &'a str,
            register_id: &'a str,
            name: &'a str,
            seats: i64,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn approve_discount<'a>(
            &'a mut self,
            sale_id: &'a str,
            expected_version: i64,
            approved_by: &'a str,
            reason: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn register<'a>(
            &'a mut self,
            company: &'a CompanyId,
            register_id: &'a str,
        ) -> PosFuture<'a, Option<PosRegister>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn shift<'a>(
            &'a mut self,
            company: &'a CompanyId,
            shift_id: &'a str,
        ) -> PosFuture<'a, Option<PosShift>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn shift_open_exists<'a>(
            &'a mut self,
            register_id: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn day_writable<'a>(
            &'a mut self,
            company: &'a CompanyId,
            branch_id: &'a str,
            business_date: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_shift<'a>(
            &'a mut self,
            id: &'a str,
            register: &'a PosRegister,
            actor: &'a PosActor,
            opening_minor: i64,
            business_date: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn open_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn unapproved_cash<'a>(
            &'a mut self,
            shift_id: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn cash_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn cash_refunds<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn approved_movements<'a>(
            &'a mut self,
            shift_id: &'a str,
        ) -> PosFuture<'a, i64, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn close_shift<'a>(
            &'a mut self,
            shift_id: &'a str,
            expected_version: i64,
            counted_minor: i64,
            expected_minor: i64,
            variance_minor: i64,
            denominations: Option<&'a str>,
            actor: &'a PosActor,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn cash_movement<'a>(
            &'a mut self,
            shift_id: &'a str,
            movement_id: &'a str,
        ) -> PosFuture<'a, Option<PosCashMovement>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn approve_cash<'a>(
            &'a mut self,
            movement_id: &'a str,
            expected_version: i64,
            actor: &'a PosActor,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bump_shift<'a>(
            &'a mut self,
            shift_id: &'a str,
            expected_version: i64,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn review_shift<'a>(
            &'a mut self,
            shift_id: &'a str,
            expected_version: i64,
            actor: &'a PosActor,
            reason: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_posting<'a>(
            &'a mut self,
            source_key: &'a str,
            company: &'a CompanyId,
            journal_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale<'a>(
            &'a mut self,
            company: &'a CompanyId,
            sale_id: &'a str,
        ) -> PosFuture<'a, Option<PosSale>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_lines<'a>(
            &'a mut self,
            sale_id: &'a str,
        ) -> PosFuture<'a, Vec<PosLine>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn payment_started<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn set_sale_state<'a>(
            &'a mut self,
            sale_id: &'a str,
            expected_version: i64,
            state: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_fulfillments<'a>(
            &'a mut self,
            sale_id: &'a str,
        ) -> PosFuture<'a, Vec<PosFulfillment>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn fulfillment_shared<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
            sale_id: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn cancel_fulfillment<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn cancel_sale<'a>(
            &'a mut self,
            sale_id: &'a str,
            expected_version: i64,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn table_exists<'a>(
            &'a mut self,
            register_id: &'a str,
            table_id: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_sale<'a>(
            &'a mut self,
            id: &'a str,
            shift: &'a PosShift,
            register: &'a PosRegister,
            settings: &'a PosSettings,
            input: &'a SaleCreateInput,
            number: &'a str,
            issuer_json: &'a str,
            actor: &'a PosActor,
            business_date: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_fulfillment<'a>(
            &'a mut self,
            fulfillment: &'a PosFulfillmentInsert,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_line<'a>(
            &'a mut self,
            line: &'a PosLineInsert,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn refresh_sale<'a>(
            &'a mut self,
            sale_id: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_line<'a>(
            &'a mut self,
            sale_id: &'a str,
            line_id: &'a str,
        ) -> PosFuture<'a, Option<PosLineDetail>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn update_fulfillment<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
            quantity_milli: i64,
            note: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn update_line<'a>(
            &'a mut self,
            line_id: &'a str,
            quantity_milli: i64,
            discount_minor: i64,
            subtotal_minor: i64,
            tax_minor: i64,
            note: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn set_sale_party<'a>(
            &'a mut self,
            sale_id: &'a str,
            party_id: Option<&'a str>,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn set_sale_table<'a>(
            &'a mut self,
            sale_id: &'a str,
            table_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn delete_reservations<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn delete_line<'a>(&'a mut self, line_id: &'a str) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_lines_discount<'a>(
            &'a mut self,
            sale_id: &'a str,
        ) -> PosFuture<'a, Vec<PosLineDiscountRow>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn update_line_discount<'a>(
            &'a mut self,
            line_id: &'a str,
            discount_minor: i64,
            bill_discount_minor: i64,
            subtotal_minor: i64,
            tax_minor: i64,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn move_lines<'a>(
            &'a mut self,
            target_id: &'a str,
            source_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn mark_merged<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_line_split<'a>(
            &'a mut self,
            sale_id: &'a str,
            line_id: &'a str,
        ) -> PosFuture<'a, Option<PosLineSplitRow>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn fulfillment_split<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
        ) -> PosFuture<'a, Option<PosFulfillmentSplitFacts>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn create_split_sale<'a>(
            &'a mut self,
            target_id: &'a str,
            source_id: &'a str,
            number: &'a str,
            user: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn move_line_to_sale<'a>(
            &'a mut self,
            target_id: &'a str,
            line_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn create_split_fulfillment<'a>(
            &'a mut self,
            new_id: &'a str,
            source_id: &'a str,
            quantity_milli: i64,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn reduce_fulfillment<'a>(
            &'a mut self,
            source_id: &'a str,
            quantity_milli: i64,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn create_split_line<'a>(
            &'a mut self,
            new_line_id: &'a str,
            target_id: &'a str,
            new_fulfillment_id: &'a str,
            source_line_id: &'a str,
            quantity_milli: i64,
            discount_minor: i64,
            bill_discount_minor: i64,
            subtotal_minor: i64,
            tax_minor: i64,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn reduce_line<'a>(
            &'a mut self,
            line_id: &'a str,
            quantity_milli: i64,
            subtotal_minor: i64,
            tax_minor: i64,
            discount_minor: i64,
            bill_discount_minor: i64,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn payment_reserved<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_gross<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_fulfillment_stock<'a>(
            &'a mut self,
            sale_id: &'a str,
        ) -> PosFuture<'a, Vec<PosFulfillmentStock>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_payment<'a>(
            &'a mut self,
            payment: &'a PosPaymentInsert,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn settle_payment<'a>(
            &'a mut self,
            payment_id: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn attach_finance_payment<'a>(
            &'a mut self,
            payment_id: &'a str,
            finance_payment_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn reserve_stock<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
            warehouse_id: &'a str,
            product_id: &'a str,
            quantity_milli: i64,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn mark_fulfillment_reserved<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bump_payment_pending<'a>(
            &'a mut self,
            sale_id: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_paid_total<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_pending_payments<'a>(
            &'a mut self,
            sale_id: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn delete_reservation<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
            product_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_stock_move<'a>(
            &'a mut self,
            id: &'a str,
            company_id: &'a str,
            fulfillment_id: &'a str,
            warehouse_id: &'a str,
            product_id: &'a str,
            quantity_milli: i64,
            value_minor: i64,
            movement_date: &'a str,
            source_number: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn mark_fulfillment_delivered<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
            cost_minor: i64,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn complete_sale<'a>(
            &'a mut self,
            sale_id: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn attach_invoice<'a>(
            &'a mut self,
            sale_id: &'a str,
            invoice_id: &'a str,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn payment<'a>(
            &'a mut self,
            company: &'a CompanyId,
            payment_id: &'a str,
        ) -> PosFuture<'a, Option<PosPayment>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn cancel_payment<'a>(
            &'a mut self,
            payment_id: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn reopen_sale<'a>(
            &'a mut self,
            sale_id: &'a str,
            state: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn refund_detail<'a>(
            &'a mut self,
            company: &'a CompanyId,
            refund_id: &'a str,
        ) -> PosFuture<'a, Option<PosRefundDetail>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_succeeded_payments<'a>(
            &'a mut self,
            sale_id: &'a str,
        ) -> PosFuture<'a, Vec<PosPaymentRefundRow>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_settled_payments<'a>(
            &'a mut self,
            sale_id: &'a str,
        ) -> PosFuture<'a, Vec<PosSettledPayment>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn refund_line<'a>(
            &'a mut self,
            sale_id: &'a str,
            line_id: &'a str,
        ) -> PosFuture<'a, Option<PosRefundLineRow>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn fulfillment_return_facts<'a>(
            &'a mut self,
            fulfillment_id: &'a str,
        ) -> PosFuture<'a, Option<PosFulfillmentReturnFacts>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn update_line_return<'a>(
            &'a mut self,
            line_id: &'a str,
            quantity_milli: i64,
            value_minor: i64,
            tax_minor: i64,
            cost_minor: i64,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_stock_return<'a>(
            &'a mut self,
            id: &'a str,
            company_id: &'a str,
            fulfillment_id: &'a str,
            warehouse_id: &'a str,
            product_id: &'a str,
            quantity_milli: i64,
            value_minor: i64,
            movement_date: &'a str,
            source_id: &'a str,
            source_number: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_refund_payment<'a>(
            &'a mut self,
            id: &'a str,
            refund_id: &'a str,
            payment_id: &'a str,
            amount_minor: i64,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn bump_payment_refunded<'a>(
            &'a mut self,
            payment_id: &'a str,
            amount_minor: i64,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn complete_refund<'a>(
            &'a mut self,
            refund_id: &'a str,
            actor_id: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn company_hotel_registers<'a>(
            &'a mut self,
            company: &'a CompanyId,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn prepared_day_close<'a>(
            &'a mut self,
            company: &'a CompanyId,
            branch_id: &'a str,
            business_date: &'a str,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn insert_refund<'a>(
            &'a mut self,
            id: &'a str,
            sale: &'a PosSale,
            input: &'a RefundRequestInput,
            kind: &'a str,
            lines_json: &'a str,
            amount_minor: i64,
            tax_minor: i64,
            accounting_date: &'a str,
            actor: &'a PosActor,
            now: TimestampMillis,
        ) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn refund<'a>(
            &'a mut self,
            company: &'a CompanyId,
            refund_id: &'a str,
        ) -> PosFuture<'a, Option<PosRefund>, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn sale_open_refunds<'a>(
            &'a mut self,
            company: &'a CompanyId,
            sale_id: &'a str,
        ) -> PosFuture<'a, Vec<PosRefundDetail>, Self::Error> {
            let _ = (company, sale_id);
            Box::pin(async { Err(source_invalid().into()) })
        }
        fn reject_refund<'a>(
            &'a mut self,
            refund_id: &'a str,
            expected_version: i64,
            actor: &'a PosActor,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async { Err(source_invalid().into()) })
        }
    }

    #[tokio::test]
    async fn native_command_replay_and_refusals() {
        let (mut pf, mut pi, mut ph, mut po) = (Ports, Ports, Ports, Ports);
        let mut repo = ReplayRepo {
            result_json: Some(
                r#"{"id":"pay-1","version":2,"queued":true,"operation":"payment.retry"}"#.into(),
            ),
        };
        let value = execute_front_native_command(
            &actor(&["pos.sell"], None),
            "payment.retry",
            KEY,
            r#"{"id":"pay-1","expectedVersion":1}"#,
            None,
            None,
            &mut repo,
            &mut pf,
            &mut pi,
            &mut ph,
            &mut po,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(
            value,
            json!({"id": "pay-1", "version": 2, "queued": true, "operation": "payment.retry"})
        );

        // Key pattern and closed set refuse before the repository.
        for (operation, key) in [("payment.retry", "short"), ("customer.create", KEY)] {
            let (mut pf, mut pi, mut ph, mut po) = (Ports, Ports, Ports, Ports);
            let mut repo = ReplayRepo { result_json: None };
            let error = execute_front_native_command(
                &actor(&["pos.sell"], None),
                operation,
                key,
                "{}",
                None,
                None,
                &mut repo,
                &mut pf,
                &mut pi,
                &mut ph,
                &mut po,
                NOW,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "POS_CASH_REQUEST_INVALID", "{operation}");
        }

        // Company-scope refusal keeps the TS client message.
        let (mut pf, mut pi, mut ph, mut po) = (Ports, Ports, Ports, Ports);
        let mut repo = ReplayRepo { result_json: None };
        let error = execute_front_native_command(
            &actor(&["finance.approve"], Some("branch-1")),
            "settlement.refresh",
            KEY,
            "{}",
            None,
            None,
            &mut repo,
            &mut pf,
            &mut pi,
            &mut ph,
            &mut po,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "POS_COMPANY_SETTINGS");
        assert_eq!(
            error.message,
            "Reconcile Stripe records from the Company area."
        );
    }

    #[tokio::test]
    async fn customer_create_only_on_front_writer_leg() {
        let (mut pf, mut pi, mut ph, mut po) = (Ports, Ports, Ports, Ports);
        let mut repo = ReplayRepo {
            result_json: Some(
                r#"{"id":"123e4567-e89b-42d3-a456-426614174000","name":"Malee"}"#.into(),
            ),
        };
        let value = execute_front_pos_command(
            &actor(&["pos.sell"], None),
            "customer.create",
            &json!({"name": "Malee"}),
            KEY,
            None,
            None,
            &mut repo,
            &mut pf,
            &mut pi,
            &mut ph,
            &mut po,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(
            value,
            json!({"id": "123e4567-e89b-42d3-a456-426614174000", "name": "Malee"})
        );

        let (mut pf, mut pi, mut ph, mut po) = (Ports, Ports, Ports, Ports);
        let mut repo = ReplayRepo { result_json: None };
        let error = execute_front_pos_command(
            &actor(&["pos.sell"], None),
            "sale.create",
            &json!({}),
            KEY,
            None,
            None,
            &mut repo,
            &mut pf,
            &mut pi,
            &mut ph,
            &mut po,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "FRONT_COMMAND_FORBIDDEN");
    }

    #[tokio::test]
    async fn pms_decisions_bind_through_reversal_workflow() {
        // pms.approve is the workflow gate: a pos.sell-only actor is
        // refused by the owner before any repository read, proving
        // the leg executes the review workflow rather than the bare
        // sale.reverse_room_charge operation.
        let (mut pf, mut pi, mut ph, mut po) = (Ports, Ports, Ports, Ports);
        let mut repo = ReplayRepo { result_json: None };
        let error = execute_front_pms_room_charge(
            &actor(&["pos.sell"], None),
            "room_charge_reversal.approve_pms",
            &json!({"id": "rc-1", "expectedVersion": 1, "reason": "Verified charge"}),
            KEY,
            None,
            None,
            &mut repo,
            &mut pf,
            &mut pi,
            &mut ph,
            &mut po,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "POS_PERMISSION_REQUIRED");

        // Non-PMS operations never reach the workflow.
        let (mut pf, mut pi, mut ph, mut po) = (Ports, Ports, Ports, Ports);
        let mut repo = ReplayRepo { result_json: None };
        let error = execute_front_pms_room_charge(
            &actor(&["pms.approve"], None),
            "room_charge_reversal.request",
            &json!({}),
            KEY,
            None,
            None,
            &mut repo,
            &mut pf,
            &mut pi,
            &mut ph,
            &mut po,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "POS_COMMAND_INVALID");
    }

    #[tokio::test]
    async fn refund_request_without_receipt_fails_closed_on_front() {
        let mut repo = ReplayRepo { result_json: None };
        let company = CompanyId::new("company-1").unwrap();
        let error = repo.sale_open_refunds(&company, "s1").await.unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");

        let (mut pf, mut pi, mut ph, mut po) = (Ports, Ports, Ports, Ports);
        let mut repo = ReplayRepo { result_json: None };
        let error = execute_front_native_command(
            &actor(&["pos.sell"], None),
            "refund.request",
            KEY,
            r#"{"id":"s1","expectedVersion":1,"reason":"Duplicate check","lines":[{"lineId":"l1","quantityMilli":1000,"restock":false}]}"#,
            None,
            None,
            &mut repo,
            &mut pf,
            &mut pi,
            &mut ph,
            &mut po,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
    }
}
