//! Native POS command facts for register sessions, bills, voids and refunds.
//!
//! POS owns its shift, sale, line, fulfilment, refund, receipt and audit rows.
//! Cross-owner Finance, Inventory/Commerce and PMS effects are explicit ports;
//! this module never invents their SQL, stock movement or journal authority.
use crate::domain::options::{PosModifierSelection, parse_modifier_selections};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, FailureKind, HoldingId, RecordId,
    TimestampMillis, UserId,
};

pub const OPERATION_SHIFT_OPEN: &str = "shift.open";
pub const OPERATION_SHIFT_CLOSE: &str = "shift.close";
pub const OPERATION_SHIFT_REVIEW: &str = "shift.review";
pub const OPERATION_CASH_APPROVE: &str = "cash.approve";
pub const OPERATION_SALE_CREATE: &str = "sale.create";
pub const OPERATION_SALE_HOLD: &str = "sale.hold";
pub const OPERATION_SALE_RESUME: &str = "sale.resume";
pub const OPERATION_SALE_ADD: &str = "sale.add";
pub const OPERATION_SALE_UPDATE_LINE: &str = "sale.update_line";
pub const OPERATION_SALE_CUSTOMER: &str = "sale.customer";
pub const OPERATION_SALE_MOVE_TABLE: &str = "sale.move_table";
pub const OPERATION_SALE_REMOVE: &str = "sale.remove";
pub const OPERATION_SALE_DISCOUNT: &str = "sale.discount";
pub const OPERATION_SALE_MERGE: &str = "sale.merge";
pub const OPERATION_SALE_SPLIT: &str = "sale.split";
pub const OPERATION_PAYMENT_CREATE: &str = "payment.create";
pub const OPERATION_PAYMENT_VERIFY_TRANSFER: &str = "payment.verify_transfer";
pub const OPERATION_PAYMENT_CANCEL_TRANSFER: &str = "payment.cancel_transfer";
pub const OPERATION_SALE_COMPLETE: &str = "sale.complete";
pub const OPERATION_SALE_CANCEL: &str = "sale.cancel";
pub const OPERATION_REFUND_REQUEST: &str = "refund.request";
pub const OPERATION_REFUND_APPROVE: &str = "refund.approve";
pub const OPERATION_REFUND_REJECT: &str = "refund.reject";
pub const OPERATION_CATALOG_SAVE: &str = "catalog.save";
pub const OPERATION_CATALOG_IMAGE: &str = "catalog.image";
pub const OPERATION_REGISTER_SAVE: &str = "register.save";
pub const OPERATION_SETTINGS_SAVE: &str = "settings.save";
pub const OPERATION_SETTINGS_OPERATIONS: &str = "settings.operations";
pub const OPERATION_ACCOUNTING_APPROVE: &str = "accounting.approve";
pub const OPERATION_TABLE_CREATE: &str = "table.create";
pub const OPERATION_SALE_APPROVE_DISCOUNT: &str = "sale.approve_discount";
pub const OPERATION_CUSTOMER_CREATE: &str = "customer.create";
pub const OPERATION_SETTINGS_BOOTSTRAP: &str = "settings.bootstrap";

const AMOUNT_LIMIT: i64 = 99_999_999_999;
const REASON_MIN: usize = 3;
const REASON_MAX: usize = 1_000;
const DENOMINATIONS: [i64; 11] = [
    100_000, 50_000, 10_000, 5_000, 2_000, 1_000, 500, 200, 100, 50, 25,
];

#[derive(Clone, Debug)]
pub struct PosActor {
    pub user_id: UserId,
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub assignment_id: AssignmentId,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
}

impl PosActor {
    /// Internal system actor for reviewed durable-job drains (for example the
    /// Stripe `complete_sale` queue). Never constructed from HTTP headers:
    /// callers must supply a verified company/holding from the job manifest.
    /// `expires_at` is unbounded because a job is not a user work context.
    pub fn system(holding_id: HoldingId, company_id: CompanyId) -> Self {
        Self {
            user_id: UserId::new("system:stripe")
                .unwrap_or_else(|_| panic!("system:stripe is a valid identifier")),
            holding_id,
            company_id,
            branch_id: None,
            department_id: None,
            assignment_id: AssignmentId::new("system:stripe")
                .unwrap_or_else(|_| panic!("system:stripe is a valid identifier")),
            permissions: vec!["pos.sell".to_owned()],
            modules: vec!["pos".to_owned()],
            expires_at: i64::MAX,
        }
    }

    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
    fn has_module(&self, module: &str) -> bool {
        self.modules.iter().any(|value| value == module)
    }
    fn require_scope(&self, now: TimestampMillis, permission: &str) -> Result<(), BusinessError> {
        if !self.has(permission) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "POS_PERMISSION_REQUIRED",
                "Your selected role does not grant this POS command.",
            ));
        }
        if !self.has_module("pos") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "POS_MODULE_FORBIDDEN",
                "Your current role cannot access POS.",
            ));
        }
        if now.get() >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        if self.department_id.is_some() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "POS_BRANCH_REQUIRED",
                "Select a Company or branch for POS.",
            ));
        }
        Ok(())
    }
    pub fn require_provider_configure(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(
            now,
            if self.has("pos.payments.configure") {
                "pos.payments.configure"
            } else {
                "finance.approve"
            },
        )
    }
    pub fn require_kitchen(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "pos.kitchen")
    }
    pub fn require_sell(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "pos.sell")
    }
    pub fn require_approve(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "pos.approve")
    }
    pub fn require_finance_approve(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "finance.approve")
    }
    pub fn require_pms_approve(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "pms.approve")
    }
    pub fn require_room_charge(
        &self,
        now: TimestampMillis,
        pms: bool,
    ) -> Result<(), BusinessError> {
        self.require_sell(now)?;
        if !pms {
            return Err(room_charge_unavailable());
        }
        Ok(())
    }
    pub fn require_accounting_approve(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "pos.accounting.approve")
    }
    pub fn require_accounting_prepare(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "pos.accounting.prepare")
    }
    /// TS pos-core.ts:1016 `settings.bootstrap` also requires Finance write.
    pub fn require_finance_write(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "finance.write")
    }
    pub fn require_configure(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "pos.configure")
    }
    pub fn require_read(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        self.require_scope(now, "pos.read")
    }
    pub fn require_company_settings(&self) -> Result<(), BusinessError> {
        if self.branch_id.is_some() {
            return Err(company_settings_required());
        }
        Ok(())
    }
    pub fn fresh_setup_command(
        &self,
        shift: &PosCommand,
        register: &PosRegister,
        now: TimestampMillis,
    ) -> Result<Option<PosCommand>, BusinessError> {
        if shift.operation != PosOperation::ShiftOpen {
            return Ok(None);
        }
        let PosCommandInput::ShiftOpen(input) = &shift.input else {
            return Ok(None);
        };
        if input.register_id != register.id
            || register.company_id != self.company_id.as_str()
            || !register.active
        {
            return Ok(None);
        }
        if !matches!(register.mode.as_str(), "retail" | "restaurant") {
            return Err(request_invalid(
                "POS_COMMAND_INVALID",
                "Review the retail setup choices.",
            ));
        }
        self.require_company_settings()?;
        self.require_accounting_prepare(now)?;
        self.require_configure(now)?;
        self.require_finance_write(now)?;
        let base = shift.key.as_str();
        let key = if base.len() <= 172 {
            format!("{base}-setup")
        } else {
            format!("{}-setup-{}", &base[..153], &base[base.len() - 20..])
        };
        let key = CommandKey::new(key)?;
        let body = serde_json::json!({
            "mode": register.mode,
            "registerId": register.id,
            "warehouseId": register.warehouse_id,
        });
        PosCommand::parse(PosOperation::SettingsBootstrap, key, &body).map(Some)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PosOperation {
    ConnectionCreate,
    ConnectionRefresh,
    PaymentRetry,
    PaymentCancel,
    KitchenSend,
    KitchenStart,
    KitchenReady,
    KitchenDeliver,
    KitchenCancel,
    ShiftOpen,
    ShiftClose,
    ShiftReview,
    CashApprove,
    SaleCreate,
    SaleGuests,
    SaleAdd,
    SaleUpdateLine,
    SaleCustomer,
    SaleMoveTable,
    SaleRemove,
    SaleDiscount,
    SaleMerge,
    SaleSplit,
    PaymentCreate,
    PaymentVerifyTransfer,
    PaymentCancelTransfer,
    SaleComplete,
    SaleHold,
    SaleResume,
    SaleCancel,
    RefundRequest,
    RefundApprove,
    RefundReject,
    CatalogSave,
    CatalogImage,
    RegisterSave,
    SettingsSave,
    AccountingPrepare,
    SettingsOperations,
    SettingsSchedules,
    SettingsServicePolicy,
    AccountingApprove,
    TableCreate,
    SaleApproveDiscount,
    ExceptionAttachProvider,
    ExceptionRetry,
    SettlementRefresh,
    SettlementMapExternal,
    SettlementMatch,
    RoomChargeReversalRequest,
    RoomChargeReversalApprovePos,
    RoomChargeReversalRejectPos,
    RoomChargeReversalApprovePms,
    RoomChargeReversalRejectPms,
    SaleChargeToRoom,
    SaleReverseRoomCharge,
    CustomerCreate,
    SettingsBootstrap,
}

impl PosOperation {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "connection.create" => Self::ConnectionCreate,
            "connection.refresh" => Self::ConnectionRefresh,
            "payment.retry" => Self::PaymentRetry,
            "payment.cancel" => Self::PaymentCancel,
            "kitchen.send" => Self::KitchenSend,
            "kitchen.start" => Self::KitchenStart,
            "kitchen.ready" => Self::KitchenReady,
            "kitchen.deliver" => Self::KitchenDeliver,
            "kitchen.cancel" => Self::KitchenCancel,
            OPERATION_SHIFT_OPEN => Self::ShiftOpen,
            OPERATION_SHIFT_CLOSE => Self::ShiftClose,
            OPERATION_SHIFT_REVIEW => Self::ShiftReview,
            OPERATION_CASH_APPROVE => Self::CashApprove,
            OPERATION_SALE_CREATE => Self::SaleCreate,
            "sale.guests" => Self::SaleGuests,
            OPERATION_SALE_ADD => Self::SaleAdd,
            OPERATION_SALE_UPDATE_LINE => Self::SaleUpdateLine,
            OPERATION_SALE_CUSTOMER => Self::SaleCustomer,
            OPERATION_SALE_MOVE_TABLE => Self::SaleMoveTable,
            OPERATION_SALE_REMOVE => Self::SaleRemove,
            OPERATION_SALE_DISCOUNT => Self::SaleDiscount,
            OPERATION_SALE_MERGE => Self::SaleMerge,
            OPERATION_SALE_SPLIT => Self::SaleSplit,
            OPERATION_PAYMENT_CREATE => Self::PaymentCreate,
            OPERATION_PAYMENT_VERIFY_TRANSFER => Self::PaymentVerifyTransfer,
            OPERATION_PAYMENT_CANCEL_TRANSFER => Self::PaymentCancelTransfer,
            OPERATION_SALE_COMPLETE => Self::SaleComplete,
            OPERATION_SALE_HOLD => Self::SaleHold,
            OPERATION_SALE_RESUME => Self::SaleResume,
            OPERATION_SALE_CANCEL => Self::SaleCancel,
            OPERATION_REFUND_REQUEST => Self::RefundRequest,
            OPERATION_REFUND_APPROVE => Self::RefundApprove,
            OPERATION_REFUND_REJECT => Self::RefundReject,
            OPERATION_CATALOG_SAVE => Self::CatalogSave,
            OPERATION_CATALOG_IMAGE => Self::CatalogImage,
            OPERATION_REGISTER_SAVE => Self::RegisterSave,
            OPERATION_SETTINGS_SAVE => Self::SettingsSave,
            "accounting.prepare" => Self::AccountingPrepare,
            OPERATION_SETTINGS_OPERATIONS => Self::SettingsOperations,
            "settings.schedules" => Self::SettingsSchedules,
            "settings.service_policy" => Self::SettingsServicePolicy,
            OPERATION_ACCOUNTING_APPROVE => Self::AccountingApprove,
            OPERATION_TABLE_CREATE => Self::TableCreate,
            OPERATION_SALE_APPROVE_DISCOUNT => Self::SaleApproveDiscount,
            "exception.attach_provider" => Self::ExceptionAttachProvider,
            "exception.retry" => Self::ExceptionRetry,
            "settlement.refresh" => Self::SettlementRefresh,
            "settlement.map_external" => Self::SettlementMapExternal,
            "settlement.match" => Self::SettlementMatch,
            "room_charge_reversal.request" => Self::RoomChargeReversalRequest,
            "room_charge_reversal.approve_pos" => Self::RoomChargeReversalApprovePos,
            "room_charge_reversal.reject_pos" => Self::RoomChargeReversalRejectPos,
            "room_charge_reversal.approve_pms" => Self::RoomChargeReversalApprovePms,
            "room_charge_reversal.reject_pms" => Self::RoomChargeReversalRejectPms,
            "sale.charge_to_room" => Self::SaleChargeToRoom,
            "sale.reverse_room_charge" => Self::SaleReverseRoomCharge,
            OPERATION_CUSTOMER_CREATE => Self::CustomerCreate,
            OPERATION_SETTINGS_BOOTSTRAP => Self::SettingsBootstrap,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ConnectionCreate => "connection.create",
            Self::ConnectionRefresh => "connection.refresh",
            Self::PaymentRetry => "payment.retry",
            Self::PaymentCancel => "payment.cancel",
            Self::KitchenSend => "kitchen.send",
            Self::KitchenStart => "kitchen.start",
            Self::KitchenReady => "kitchen.ready",
            Self::KitchenDeliver => "kitchen.deliver",
            Self::KitchenCancel => "kitchen.cancel",
            Self::ShiftOpen => OPERATION_SHIFT_OPEN,
            Self::ShiftClose => OPERATION_SHIFT_CLOSE,
            Self::ShiftReview => OPERATION_SHIFT_REVIEW,
            Self::CashApprove => OPERATION_CASH_APPROVE,
            Self::SaleCreate => OPERATION_SALE_CREATE,
            Self::SaleGuests => "sale.guests",
            Self::SaleAdd => OPERATION_SALE_ADD,
            Self::SaleUpdateLine => OPERATION_SALE_UPDATE_LINE,
            Self::SaleCustomer => OPERATION_SALE_CUSTOMER,
            Self::SaleMoveTable => OPERATION_SALE_MOVE_TABLE,
            Self::SaleRemove => OPERATION_SALE_REMOVE,
            Self::SaleDiscount => OPERATION_SALE_DISCOUNT,
            Self::SaleMerge => OPERATION_SALE_MERGE,
            Self::SaleSplit => OPERATION_SALE_SPLIT,
            Self::PaymentCreate => OPERATION_PAYMENT_CREATE,
            Self::PaymentVerifyTransfer => OPERATION_PAYMENT_VERIFY_TRANSFER,
            Self::PaymentCancelTransfer => OPERATION_PAYMENT_CANCEL_TRANSFER,
            Self::SaleComplete => OPERATION_SALE_COMPLETE,
            Self::SaleHold => OPERATION_SALE_HOLD,
            Self::SaleResume => OPERATION_SALE_RESUME,
            Self::SaleCancel => OPERATION_SALE_CANCEL,
            Self::RefundRequest => OPERATION_REFUND_REQUEST,
            Self::RefundApprove => OPERATION_REFUND_APPROVE,
            Self::RefundReject => OPERATION_REFUND_REJECT,
            Self::CatalogSave => OPERATION_CATALOG_SAVE,
            Self::CatalogImage => OPERATION_CATALOG_IMAGE,
            Self::RegisterSave => OPERATION_REGISTER_SAVE,
            Self::SettingsSave => OPERATION_SETTINGS_SAVE,
            Self::AccountingPrepare => "accounting.prepare",
            Self::SettingsOperations => OPERATION_SETTINGS_OPERATIONS,
            Self::SettingsSchedules => "settings.schedules",
            Self::SettingsServicePolicy => "settings.service_policy",
            Self::AccountingApprove => OPERATION_ACCOUNTING_APPROVE,
            Self::TableCreate => OPERATION_TABLE_CREATE,
            Self::SaleApproveDiscount => OPERATION_SALE_APPROVE_DISCOUNT,
            Self::ExceptionAttachProvider => "exception.attach_provider",
            Self::ExceptionRetry => "exception.retry",
            Self::SettlementRefresh => "settlement.refresh",
            Self::SettlementMapExternal => "settlement.map_external",
            Self::SettlementMatch => "settlement.match",
            Self::RoomChargeReversalRequest => "room_charge_reversal.request",
            Self::RoomChargeReversalApprovePos => "room_charge_reversal.approve_pos",
            Self::RoomChargeReversalRejectPos => "room_charge_reversal.reject_pos",
            Self::RoomChargeReversalApprovePms => "room_charge_reversal.approve_pms",
            Self::RoomChargeReversalRejectPms => "room_charge_reversal.reject_pms",
            Self::SaleChargeToRoom => "sale.charge_to_room",
            Self::SaleReverseRoomCharge => "sale.reverse_room_charge",
            Self::CustomerCreate => OPERATION_CUSTOMER_CREATE,
            Self::SettingsBootstrap => OPERATION_SETTINGS_BOOTSTRAP,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShiftOpenInput {
    pub register_id: String,
    pub opening_minor: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShiftCloseInput {
    pub id: String,
    pub expected_version: i64,
    pub counted_minor: i64,
    pub denominations: Option<Vec<(i64, i64)>>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShiftReviewInput {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CashApproveInput {
    pub id: String,
    pub expected_version: i64,
    pub movement_id: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleCreateInput {
    pub shift_id: String,
    pub table_id: Option<String>,
    pub guests: i64,
    pub party_id: Option<String>,
    pub service_mode: String,
    pub currency: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleAddInput {
    pub id: String,
    pub expected_version: i64,
    pub product_id: String,
    pub quantity_milli: i64,
    pub modifier_ids: Vec<String>,
    pub modifier_selections: Option<Vec<PosModifierSelection>>,
    pub discount_minor: i64,
    pub note: String,
    pub expected_price_minor: Option<i64>,
    pub expected_catalog_version: Option<i64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleUpdateLineInput {
    pub id: String,
    pub expected_version: i64,
    pub line_id: String,
    pub quantity_milli: i64,
    pub discount_minor: i64,
    pub note: String,
    pub modifier_ids: Option<Vec<String>>,
    pub modifier_selections: Option<Vec<PosModifierSelection>>,
    pub expected_price_minor: Option<i64>,
    pub expected_catalog_version: Option<i64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleCustomerInput {
    pub id: String,
    pub expected_version: i64,
    pub party_id: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleMoveTableInput {
    pub id: String,
    pub expected_version: i64,
    pub table_id: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleRemoveInput {
    pub id: String,
    pub expected_version: i64,
    pub line_id: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleDiscountInput {
    pub id: String,
    pub expected_version: i64,
    pub amount_minor: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleMergeInput {
    pub id: String,
    pub expected_version: i64,
    pub target_id: String,
    pub target_version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleSplitInput {
    pub id: String,
    pub expected_version: i64,
    pub line_id: String,
    pub quantity_milli: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaymentCreateInput {
    pub id: String,
    pub expected_version: i64,
    pub method: String,
    pub amount_minor: i64,
    pub tendered_minor: i64,
    pub reference: String,
    pub payer_email: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaymentVerifyTransferInput {
    pub id: String,
    pub expected_version: i64,
    pub bank_transaction_id: String,
    pub bank_version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaymentCancelTransferInput {
    pub id: String,
    pub expected_version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleVersionInput {
    pub id: String,
    pub expected_version: i64,
}
/// payment.retry/cancel only (TS pos-core.ts:1444-1456): a PromptPay retry
/// may supply the missing payer email; card actions must not.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StripePaymentActionInput {
    pub id: String,
    pub expected_version: i64,
    pub payer_email: Option<String>,
}
pub(crate) fn valid_email(email: &str) -> bool {
    // TS pos-core.ts:1445 z.email() shape.
    email.chars().count() <= 254
        && !email.bytes().any(|b| b <= 0x20)
        && email.matches('@').count() == 1
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        })
}
fn payer_email(value: &serde_json::Value) -> Result<Option<String>, BusinessError> {
    match value.get("payerEmail") {
        None => Ok(None),
        Some(v) => match v.as_str() {
            Some("") => Ok(None),
            Some(email) if valid_email(email) => Ok(Some(email.to_owned())),
            _ => Err(request_invalid(
                "POS_COMMAND_INVALID",
                "Review the payer email.",
            )),
        },
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefundLineInput {
    pub line_id: String,
    pub quantity_milli: i64,
    pub restock: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefundRequestInput {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub lines: Vec<RefundLineInput>,
    pub amount_minor: Option<i64>,
    pub payout_shift_id: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefundApproveInput {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefundRejectInput {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogSaveInput {
    pub schedule_json: Option<String>,
    pub price_minor: Option<i64>,
    pub expected_product_version: Option<i64>,
    pub product_id: String,
    pub barcode: String,
    pub category: String,
    pub kind: String,
    pub station: String,
    pub recipe_json: String,
    pub modifiers_json: String,
    pub ingredient_ids: Vec<String>,
    pub tax_inclusive: bool,
    pub enabled: bool,
    pub register_ids: Option<Vec<String>>,
    pub image_specified: bool,
    pub expected_version: i64,
}
/// `catalog.image` (TS pos-core.ts:1276-1287): bind an uploaded product
/// image source to the catalog row at the exact read version.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogImageInput {
    pub product_id: String,
    pub image_id: String,
    pub expected_version: i64,
}
/// `customer.create` (TS pos-daily.ts:186-196): trimmed name/phone/address
/// facts; email is validated untrimmed like the TS zod union.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomerCreateInput {
    pub name: String,
    pub phone: String,
    pub email: String,
    pub address: Option<PosCustomerAddressInput>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosCustomerAddressInput {
    pub line1: String,
    pub line2: String,
    pub city: String,
    pub region: String,
    pub postal_code: String,
    pub country_code: String,
}
impl PosCustomerAddressInput {
    /// TS `JSON.stringify(p.address ?? {})` (pos-daily.ts:194).
    pub fn to_json(&self) -> String {
        serde_json::json!({
            "line1": self.line1,
            "line2": self.line2,
            "city": self.city,
            "region": self.region,
            "postalCode": self.postal_code,
            "countryCode": self.country_code,
        })
        .to_string()
    }
}
/// `settings.bootstrap` (TS pos-core.ts:1059): every field optional.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsBootstrapInput {
    pub register_id: Option<String>,
    pub warehouse_id: Option<String>,
    pub bank_account_id: Option<String>,
    pub mode: String,
    pub register_name: Option<String>,
}
/// Commerce settings facts for `settings.bootstrap` (TS
/// `readCommerceSettings1`, `commerce_lock_settings_row_update`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosBootstrapCommerceSettings {
    pub chart_id: String,
    pub currency: String,
    pub cash_account_id: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub output_tax_account_id: String,
    pub inventory_account_id: String,
    pub cogs_account_id: String,
}
impl PosBootstrapCommerceSettings {
    pub fn account_id(&self, field: &str) -> &str {
        match field {
            "cash_account_id" => &self.cash_account_id,
            "receivable_account_id" => &self.receivable_account_id,
            "revenue_account_id" => &self.revenue_account_id,
            "output_tax_account_id" => &self.output_tax_account_id,
            "inventory_account_id" => &self.inventory_account_id,
            _ => &self.cogs_account_id,
        }
    }
}
/// TS `posCommerceAccountDefaults` (pos-bootstrap.ts:3-15).
pub struct BootstrapCommerceDefault {
    pub key: &'static str,
    pub field: &'static str,
    pub label: &'static str,
    pub category: &'static str,
}
pub const BOOTSTRAP_COMMERCE_DEFAULTS: &[BootstrapCommerceDefault] = &[
    BootstrapCommerceDefault { key: "cash", field: "cash_account_id", label: "Cash", category: "asset" },
    BootstrapCommerceDefault { key: "receivable", field: "receivable_account_id", label: "POS receivables", category: "asset" },
    BootstrapCommerceDefault { key: "revenue", field: "revenue_account_id", label: "Revenue", category: "revenue" },
    BootstrapCommerceDefault { key: "outputTax", field: "output_tax_account_id", label: "Output tax", category: "liability" },
    BootstrapCommerceDefault { key: "inventory", field: "inventory_account_id", label: "Inventory", category: "asset" },
    BootstrapCommerceDefault { key: "cogs", field: "cogs_account_id", label: "Cost of sales", category: "expense" },
];
/// TS `posGeneratedAccountSpecs` (pos-bootstrap.ts:17-28).
pub struct BootstrapAccountSpec {
    pub key: &'static str,
    pub code: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub control_kind: &'static str,
}
pub const BOOTSTRAP_ACCOUNT_SPECS: &[BootstrapAccountSpec] = &[
    BootstrapAccountSpec { key: "bank", code: "POS-BANK", name: "POS bank deposits", category: "asset", control_kind: "bank" },
    BootstrapAccountSpec { key: "edc", code: "POS-EDC-CLEARING", name: "POS EDC clearing", category: "asset", control_kind: "none" },
    BootstrapAccountSpec { key: "stripe", code: "POS-STRIPE-CLEARING", name: "POS Stripe clearing", category: "asset", control_kind: "none" },
    BootstrapAccountSpec { key: "advance", code: "POS-CUSTOMER-ADVANCES", name: "POS customer advances", category: "liability", control_kind: "none" },
    BootstrapAccountSpec { key: "wip", code: "POS-WORK-IN-PROGRESS", name: "POS work in progress", category: "asset", control_kind: "none" },
    BootstrapAccountSpec { key: "waste", code: "POS-WASTE-EXPENSE", name: "POS waste expense", category: "expense", control_kind: "none" },
    BootstrapAccountSpec { key: "refund", code: "POS-CUSTOMER-REFUNDS", name: "POS customer refunds payable", category: "liability", control_kind: "none" },
    BootstrapAccountSpec { key: "fees", code: "POS-FEES", name: "POS fees and losses", category: "expense", control_kind: "none" },
    BootstrapAccountSpec { key: "cashDifference", code: "POS-CASH-VARIANCE", name: "POS cash variance", category: "expense", control_kind: "none" },
    BootstrapAccountSpec { key: "cashTransfer", code: "POS-CASH-TRANSFERS", name: "POS cash transfers", category: "asset", control_kind: "none" },
    BootstrapAccountSpec { key: "disputes", code: "POS-DISPUTES", name: "POS disputes pending", category: "asset", control_kind: "none" },
];
/// One active Commerce warehouse fact for `settings.bootstrap`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosBootstrapWarehouse {
    pub id: String,
    pub branch_id: String,
}
/// One Finance account created by `settings.bootstrap`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosBootstrapAccount {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegisterSaveInput {
    pub id: Option<String>,
    pub warehouse_id: String,
    pub name: String,
    pub mode: String,
    pub active: bool,
    pub expected_version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsSaveInput {
    pub enabled: bool,
    pub currency: String,
    pub timezone: String,
    pub cashier_discount_bps: i64,
    pub accounts_json: String,
    pub expected_version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsOperationsInput {
    pub expected_version: i64,
    pub enabled: bool,
    pub cashier_discount_bps: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsServicePolicyInput {
    pub expected_version: i64,
    pub policy: crate::domain::service_policy::PosServicePolicy,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleGuestsInput {
    pub id: String,
    pub expected_version: i64,
    pub guests: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsSchedulesInput {
    pub expected_version: i64,
    pub profiles_json: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountingApproveInput {
    pub expected_version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableCreateInput {
    pub register_id: String,
    pub name: String,
    pub seats: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleApproveDiscountInput {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
}
/// `exception.attach_provider` (TS pos-core.ts:1518-1542): bind a verified
/// provider reference to the payment or refund payment behind an exception
/// job, queue its provider check, and requeue the exception job.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExceptionAttachProviderInput {
    pub id: String,
    pub provider_id: String,
    pub accounting_date: String,
    pub reason: String,
}
/// `exception.retry` (TS pos-core.ts:1543-1577): requeue an exception job,
/// optionally correcting a rejected PromptPay refund instruction email.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExceptionRetryInput {
    pub id: String,
    pub accounting_date: String,
    pub reason: String,
    pub refund_instructions_email: Option<String>,
    pub expected_refund_version: Option<i64>,
}
/// `settlement.refresh` (TS pos-core.ts:1460-1472): queue a bounded
/// balance-transaction sync for the Company's ready Stripe connection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettlementRefreshInput {
    pub expected_version: i64,
    pub accounting_date: String,
    pub reason: String,
}
/// `settlement.map_external` (TS pos-core.ts:1473-1495): map an unmapped
/// settlement row to an approved manual Finance journal with the exact net.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettlementMapExternalInput {
    pub id: String,
    pub expected_version: i64,
    pub journal_id: String,
    pub reason: String,
}
/// `settlement.match` (TS pos-core.ts:1497-1517): confirm the imported bank
/// evidence for a paid payout settlement row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettlementMatchInput {
    pub id: String,
    pub expected_version: i64,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub reason: String,
}
/// One locked `pos_settlements` row behind the settlement map/match commands
/// (TS `readPosSettlements1`/`readPosSettlements3`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSettlementFacts {
    pub id: String,
    pub version: i64,
    pub kind: String,
    pub currency: String,
    pub amount_minor: i64,
    pub details_json: String,
    pub journal_id: Option<String>,
    pub bank_transaction_id: Option<String>,
}
/// `room_charge_reversal.request` (TS pos-core.ts:1171): ask for an
/// independent POS+PMS review before a completed room charge is reversed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoomChargeReversalRequestInput {
    pub id: String,
    pub expected_version: i64,
    pub property_id: String,
    pub expected_property_version: i64,
    pub reason: String,
    pub restock_line_ids: Vec<String>,
}
/// `room_charge_reversal.approve_pos|reject_pos|approve_pms|reject_pms`
/// (TS pos-core.ts:1191): one review stage of a reversal request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoomChargeReversalReviewInput {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
}
/// `sale.charge_to_room` (TS pos-core.ts:1383): close an open bill onto a
/// PMS guest account instead of taking POS payment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleChargeToRoomInput {
    pub id: String,
    pub expected_version: i64,
    pub property_id: String,
    pub stay_id: String,
    pub expected_property_version: i64,
}
/// `sale.reverse_room_charge` (TS pos-core.ts:1338): only reachable inside
/// the `approve_pms` rewrite; a direct call always fails the workflow gate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaleReverseRoomChargeInput {
    pub id: String,
    pub expected_version: i64,
    pub property_id: String,
    pub expected_property_version: i64,
    pub reason: String,
    pub restock_line_ids: Vec<String>,
}
/// One locked `pos_room_charge_reversal_requests` row (TS
/// `reversalRequest`, core_reversalrequestlock_545 narrowed).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRoomChargeReversalRequestFacts {
    pub id: String,
    pub sale_id: String,
    pub company_id: String,
    pub branch_id: String,
    pub property_id: String,
    pub sale_version: i64,
    pub property_version: i64,
    pub amount_minor: i64,
    pub reason: String,
    pub restock_line_ids_json: String,
    pub state: String,
    pub requested_by: String,
    pub pos_approved_by: Option<String>,
    pub version: i64,
}
/// PMS property day facts behind the room-charge cluster (TS
/// `readPmsProperties2`, pos_workspace_pms_property narrowed).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosPmsPropertyFacts {
    pub branch_id: String,
    pub business_date: String,
    pub version: i64,
    pub state: String,
}
/// Linked PMS room-charge source facts (TS `readPmsSources1`,
/// pos_workspace_pms_source_property narrowed to the property link).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosPmsSourceFacts {
    pub property_id: String,
}
/// One sale line joined with its fulfillment cost facts (TS
/// `readPosLines2`, pos_sale_child_lines_fulfillment_detail narrowed).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRoomChargeLineFacts {
    pub id: String,
    pub fulfillment_id: String,
    pub quantity_milli: i64,
    pub kind: String,
    pub fulfillment_state: String,
    pub fulfillment_cost: i64,
    pub fulfillment_quantity: i64,
    pub warehouse_id: String,
    pub product_id: String,
}
/// Exact guest-account charge the PMS owner must apply for
/// `sale.charge_to_room` (TS `applyPosRoomCharge` raw input).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRoomChargeApplyRequest {
    pub sale_id: String,
    pub branch_id: String,
    pub property_id: String,
    pub stay_id: String,
    pub currency: String,
    pub description: String,
    pub net: i64,
    pub tax: i64,
    pub total: i64,
    pub expected_property_version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRoomChargeApplyResult {
    pub entry_id: String,
    pub property_version: i64,
}
/// Exact guest-account reversal the PMS owner must apply for an approved
/// room-charge reversal (TS `reversePosRoomCharge` input).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRoomChargeReverseRequest {
    pub property_id: String,
    pub source_key: String,
    pub expected_property_version: i64,
    pub reason: String,
    pub total: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRoomChargeReverseResult {
    pub entry_id: String,
    pub reversal_entry_id: String,
    pub business_date: String,
}
/// Ready-connection facts behind `settlement.refresh` (TS
/// `readPosConnections2`, core_readposconnections2lock_552).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStripeConnectionFacts {
    pub account_id: String,
    pub livemode: bool,
    pub version: i64,
}
/// One exception-state `pos_jobs` row locked for attach/retry handling.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosExceptionJob {
    pub id: String,
    pub kind: String,
    pub record_id: String,
    pub state: String,
    pub last_error: Option<String>,
    pub payload_json: String,
}
/// Refund/payment facts joined for the refund instruction email correction
/// (TS `readPosRefundPayments3`, pos-core.ts:1556-1560).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRefundPaymentFacts {
    pub refund_id: String,
    pub refund_version: i64,
    pub refund_state: String,
    pub payout_state: String,
    pub provider_id: Option<String>,
    pub method: String,
    pub payer_email: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KitchenInput {
    pub id: String,
    pub expected_version: i64,
    pub reason: Option<String>,
}
/// Immutable fulfillment facts and actual linked POS authority, never client supplied.
#[derive(Clone, Debug)]
pub struct PosKitchenFulfillment {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub warehouse_id: String,
    pub quantity_milli: i64,
    pub kind: String,
    pub state: String,
    pub recipe_json: String,
    pub accounts_json: String,
    pub currency: String,
    pub business_date: String,
    pub cost_minor: i64,
    pub reserved: bool,
    pub version: i64,
    pub property_ids: Vec<String>,
    pub creator_ids: Vec<String>,
    pub starter_id: Option<String>,
    pub paid_unreturned: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosFulfillmentReservation {
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PosCommandInput {
    StripeConnection {
        livemode: bool,
        legacy_job_id: Option<String>,
    },
    StripePaymentAction(StripePaymentActionInput),
    Kitchen(KitchenInput),
    ShiftOpen(ShiftOpenInput),
    ShiftClose(ShiftCloseInput),
    ShiftReview(ShiftReviewInput),
    CashApprove(CashApproveInput),
    SaleCreate(SaleCreateInput),
    SaleGuests(SaleGuestsInput),
    SaleAdd(SaleAddInput),
    SaleUpdateLine(SaleUpdateLineInput),
    SaleCustomer(SaleCustomerInput),
    SaleMoveTable(SaleMoveTableInput),
    SaleRemove(SaleRemoveInput),
    SaleDiscount(SaleDiscountInput),
    SaleMerge(SaleMergeInput),
    SaleSplit(SaleSplitInput),
    PaymentCreate(PaymentCreateInput),
    PaymentVerifyTransfer(PaymentVerifyTransferInput),
    PaymentCancelTransfer(PaymentCancelTransferInput),
    SaleComplete(SaleVersionInput),
    SaleVersion(SaleVersionInput),
    RefundRequest(RefundRequestInput),
    RefundApprove(RefundApproveInput),
    RefundReject(RefundRejectInput),
    CatalogSave(CatalogSaveInput),
    CatalogImage(CatalogImageInput),
    RegisterSave(RegisterSaveInput),
    SettingsSave(SettingsSaveInput),
    SettingsOperations(SettingsOperationsInput),
    SettingsSchedules(SettingsSchedulesInput),
    SettingsServicePolicy(SettingsServicePolicyInput),
    AccountingApprove(AccountingApproveInput),
    TableCreate(TableCreateInput),
    SaleApproveDiscount(SaleApproveDiscountInput),
    ExceptionAttachProvider(ExceptionAttachProviderInput),
    ExceptionRetry(ExceptionRetryInput),
    SettlementRefresh(SettlementRefreshInput),
    SettlementMapExternal(SettlementMapExternalInput),
    SettlementMatch(SettlementMatchInput),
    RoomChargeReversalRequest(RoomChargeReversalRequestInput),
    RoomChargeReversalReview(RoomChargeReversalReviewInput),
    SaleChargeToRoom(SaleChargeToRoomInput),
    SaleReverseRoomCharge(SaleReverseRoomChargeInput),
    CustomerCreate(CustomerCreateInput),
    SettingsBootstrap(SettingsBootstrapInput),
}

#[derive(Clone, Debug)]
pub struct PosCommand {
    pub key: CommandKey,
    pub operation: PosOperation,
    pub input: PosCommandInput,
    pub canonical_input: String,
    stripe_completion: Option<StripeSaleCompletion>,
}

#[derive(Clone, Debug)]
pub(crate) struct StripeSaleCompletion {
    pub accounting_date: Option<String>,
}

fn catalog_label(
    value: &serde_json::Value,
    key: &str,
    maximum: usize,
) -> Result<String, BusinessError> {
    let label = match value.get(key) {
        None => "",
        Some(value) => value
            .as_str()
            .ok_or_else(|| request_invalid("POS_COMMAND_INVALID", "Review the menu labels."))?,
    };
    if label.chars().count() > maximum {
        return Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Review the menu labels.",
        ));
    }
    Ok(label.to_owned())
}

fn catalog_parts(
    value: &serde_json::Value,
    ids: &mut std::collections::BTreeSet<String>,
) -> Result<usize, BusinessError> {
    let parts = value
        .as_array()
        .filter(|parts| parts.len() <= 50)
        .ok_or_else(|| request_invalid("POS_RECIPE_REQUIRED", "Review the recipe ingredients."))?;
    for part in parts {
        object(
            part,
            &[
                "productId",
                "quantityMilli",
                "unitLabel",
                "conversionMicros",
            ],
            &["productId", "quantityMilli"],
        )?;
        ids.insert(text(part, "productId")?);
        if !(1..=999_999_999).contains(&integer(part, "quantityMilli")?) {
            return Err(request_invalid(
                "POS_RECIPE_REQUIRED",
                "Review ingredient quantities.",
            ));
        }
        if part.get("unitLabel").is_some() {
            catalog_label(part, "unitLabel", 40)?;
        }
        if part.get("conversionMicros").is_some()
            && !(1..=1_000_000_000_000).contains(&integer(part, "conversionMicros")?)
        {
            return Err(request_invalid(
                "POS_RECIPE_REQUIRED",
                "Review ingredient unit conversions.",
            ));
        }
    }
    Ok(parts.len())
}

fn catalog_choice(
    value: &serde_json::Value,
    ids: &mut std::collections::BTreeSet<String>,
    choices: &mut std::collections::BTreeSet<String>,
) -> Result<(i64, bool), BusinessError> {
    object(
        value,
        &[
            "id",
            "name",
            "priceMinor",
            "ingredients",
            "maximumQuantity",
            "substitution",
            "replacesProductIds",
        ],
        &["id", "name", "priceMinor"],
    )?;
    let id = text(value, "id")?;
    if !choices.insert(id) {
        return Err(request_invalid(
            "POS_MODIFIER_DUPLICATE",
            "Use unique modifier IDs.",
        ));
    }
    let name = text(value, "name")?;
    if name.chars().count() > 100 {
        return Err(request_invalid(
            "POS_MODIFIER_INVALID",
            "Review the option name.",
        ));
    }
    money(integer(value, "priceMinor")?)?;
    let maximum = if value.get("maximumQuantity").is_some() {
        integer(value, "maximumQuantity")?
    } else {
        1
    };
    if !(1..=99).contains(&maximum) {
        return Err(request_invalid(
            "POS_MODIFIER_INVALID",
            "Review the option quantity limit.",
        ));
    }
    let ingredients = match value.get("ingredients") {
        Some(parts) => catalog_parts(parts, ids)?,
        None => 0,
    };
    if ingredients > 30 {
        return Err(request_invalid(
            "POS_MODIFIER_INVALID",
            "Use at most 30 ingredients per modifier.",
        ));
    }
    if value
        .get("substitution")
        .is_some_and(|v| v.as_bool().is_none())
    {
        return Err(request_invalid(
            "POS_MODIFIER_INVALID",
            "Review substitution eligibility.",
        ));
    }
    if value
        .get("substitution")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        if maximum != 1 || ingredients == 0 {
            return Err(request_invalid(
                "POS_MODIFIER_INVALID",
                "A substitution needs one replacement choice with real ingredients.",
            ));
        }
        let replaced = value
            .get("replacesProductIds")
            .and_then(serde_json::Value::as_array)
            .filter(|ids| !ids.is_empty() && ids.len() <= 30)
            .ok_or_else(|| {
                request_invalid(
                    "POS_MODIFIER_INVALID",
                    "Choose the base ingredients this substitution replaces.",
                )
            })?;
        let mut seen = std::collections::BTreeSet::new();
        for id in replaced {
            let id = id
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or_else(source_invalid)?;
            if !seen.insert(id) {
                return Err(request_invalid(
                    "POS_MODIFIER_INVALID",
                    "Do not repeat a replaced ingredient.",
                ));
            }
        }
    } else if value
        .get("replacesProductIds")
        .is_some_and(|v| v.as_array().is_none_or(|ids| !ids.is_empty()))
    {
        return Err(request_invalid(
            "POS_MODIFIER_INVALID",
            "Only substitutions may replace ingredients.",
        ));
    }
    Ok((maximum, ingredients > 0))
}

fn parse_catalog(value: &serde_json::Value) -> Result<CatalogSaveInput, BusinessError> {
    object(
        value,
        &[
            "schedule",
            "priceMinor",
            "expectedProductVersion",
            "productId",
            "barcode",
            "category",
            "kind",
            "station",
            "recipe",
            "modifiers",
            "taxInclusive",
            "enabled",
            "registerIds",
            "imageId",
            "expectedVersion",
        ],
        &[
            "productId",
            "kind",
            "station",
            "recipe",
            "modifiers",
            "taxInclusive",
            "expectedVersion",
        ],
    )?;
    if value.get("imageId").is_some_and(|image| !image.is_null()) {
        return Err(request_invalid(
            "POS_IMAGE_SETUP_UNAVAILABLE",
            "Menu images require the native Files source validation.",
        ));
    }
    let product_id = text(value, "productId")?;
    let kind = text(value, "kind")?;
    let station = text(value, "station")?;
    let expected_version = integer(value, "expectedVersion")?;
    if !["stock", "recipe", "service"].contains(&kind.as_str())
        || station.chars().count() > 100
        || expected_version < 0
        || expected_version == i64::MAX
    {
        return Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Review the catalogue settings.",
        ));
    }
    let mut ingredient_ids = std::collections::BTreeSet::new();
    let recipe = &value["recipe"];
    if catalog_parts(recipe, &mut ingredient_ids)? == 0 && kind == "recipe" {
        return Err(request_invalid(
            "POS_RECIPE_REQUIRED",
            "Enter recipe ingredients.",
        ));
    }
    let modifiers = &value["modifiers"];
    let mut choice_ids = std::collections::BTreeSet::new();
    let mut ingredient_modifiers = false;
    if let Some(flat) = modifiers.as_array() {
        if flat.len() > 30 {
            return Err(request_invalid(
                "POS_MODIFIER_INVALID",
                "Use at most 30 modifiers.",
            ));
        }
        for choice in flat {
            ingredient_modifiers |= catalog_choice(choice, &mut ingredient_ids, &mut choice_ids)?.1;
        }
    } else {
        object(
            modifiers,
            &["version", "groups", "substitutionsAllowed"],
            &["version", "groups"],
        )?;
        if modifiers
            .get("substitutionsAllowed")
            .is_some_and(|v| v.as_bool().is_none())
        {
            return Err(request_invalid(
                "POS_MODIFIER_INVALID",
                "Review menu substitution eligibility.",
            ));
        }
        if integer(modifiers, "version")? != 2 {
            return Err(request_invalid(
                "POS_MODIFIER_INVALID",
                "Review the option format version.",
            ));
        }
        let groups = modifiers["groups"]
            .as_array()
            .filter(|groups| groups.len() <= 30)
            .ok_or_else(|| request_invalid("POS_MODIFIER_INVALID", "Review the option groups."))?;
        let mut group_ids = std::collections::BTreeSet::new();
        for group in groups {
            object(
                group,
                &["id", "name", "minSelections", "maxSelections", "choices"],
                &["id", "name", "minSelections", "maxSelections", "choices"],
            )?;
            if !group_ids.insert(text(group, "id")?) || text(group, "name")?.chars().count() > 100 {
                return Err(request_invalid(
                    "POS_MODIFIER_INVALID",
                    "Review the option group names.",
                ));
            }
            let minimum = integer(group, "minSelections")?;
            let maximum = integer(group, "maxSelections")?;
            if !(0..=99).contains(&minimum) || !(minimum..=99).contains(&maximum) {
                return Err(request_invalid(
                    "POS_MODIFIER_INVALID",
                    "Review option selection limits.",
                ));
            }
            let choices = group["choices"]
                .as_array()
                .filter(|choices| choices.len() <= 100)
                .ok_or_else(|| {
                    request_invalid("POS_MODIFIER_INVALID", "Review the group choices.")
                })?;
            let mut capacity = 0;
            for choice in choices {
                let (quantity, ingredients) =
                    catalog_choice(choice, &mut ingredient_ids, &mut choice_ids)?;
                capacity += quantity;
                ingredient_modifiers |= ingredients;
            }
            if minimum > capacity {
                return Err(request_invalid(
                    "POS_MODIFIER_INVALID",
                    "Required selections exceed the available choices.",
                ));
            }
        }
    }
    let allowed = modifiers
        .get("substitutionsAllowed")
        .and_then(serde_json::Value::as_bool)
        == Some(true);
    if allowed && kind != "recipe" {
        return Err(request_invalid(
            "POS_RECIPE_REQUIRED",
            "Substitutions require a recipe menu.",
        ));
    }
    let base_ids: std::collections::BTreeSet<&str> = recipe
        .as_array()
        .ok_or_else(source_invalid)?
        .iter()
        .filter_map(|p| p["productId"].as_str())
        .collect();
    let choices: Vec<&serde_json::Value> = if let Some(flat) = modifiers.as_array() {
        flat.iter().collect()
    } else {
        modifiers["groups"]
            .as_array()
            .ok_or_else(source_invalid)?
            .iter()
            .flat_map(|g| g["choices"].as_array().into_iter().flatten())
            .collect()
    };
    for choice in choices {
        if choice
            .get("substitution")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
            && choice["replacesProductIds"].as_array().is_none_or(|ids| {
                ids.iter()
                    .any(|id| id.as_str().is_none_or(|id| !base_ids.contains(id)))
            })
        {
            return Err(request_invalid(
                "POS_MODIFIER_INVALID",
                "Explicitly enable substitutions and choose existing base ingredients to replace.",
            ));
        }
    }
    if kind != "recipe" && ingredient_modifiers {
        return Err(request_invalid(
            "POS_RECIPE_REQUIRED",
            "Ingredient modifiers require a recipe menu.",
        ));
    }
    let register_ids = match value.get("registerIds") {
        None => None,
        Some(value) => {
            let ids = value
                .as_array()
                .filter(|ids| ids.len() <= 100)
                .ok_or_else(|| {
                    request_invalid("POS_COMMAND_INVALID", "Review the register selections.")
                })?;
            Some(
                ids.iter()
                    .map(|id| {
                        id.as_str()
                            .ok_or_else(|| {
                                request_invalid(
                                    "POS_COMMAND_INVALID",
                                    "Review the register selections.",
                                )
                            })
                            .and_then(identifier)
                    })
                    .collect::<Result<std::collections::BTreeSet<_>, _>>()?
                    .into_iter()
                    .collect(),
            )
        }
    };
    let schedule_json = value
        .get("schedule")
        .map(|value| {
            let rule = crate::domain::schedule::PosMenuSchedule::parse(&value.to_string())?;
            serde_json::to_string(&rule).map_err(|_| source_invalid())
        })
        .transpose()?;
    let price_minor = optional_money(value, "priceMinor")?;
    let expected_product_version = value
        .get("expectedProductVersion")
        .map(|v| {
            version(v.as_i64().ok_or_else(|| {
                request_invalid("POS_CATALOG_CHANGED", "Review the current product version.")
            })?)
        })
        .transpose()?;
    if price_minor.is_some() != expected_product_version.is_some() {
        return Err(request_invalid(
            "POS_CATALOG_CHANGED",
            "Review the current product version before changing the price.",
        ));
    }
    Ok(CatalogSaveInput {
        schedule_json,
        price_minor,
        expected_product_version,
        product_id,
        barcode: catalog_label(value, "barcode", 100)?.trim().to_owned(),
        category: catalog_label(value, "category", 100)?,
        kind,
        station,
        recipe_json: serde_json::to_string(recipe).map_err(|_| source_invalid())?,
        modifiers_json: serde_json::to_string(modifiers).map_err(|_| source_invalid())?,
        ingredient_ids: ingredient_ids.into_iter().collect(),
        tax_inclusive: boolean(value, "taxInclusive")?,
        enabled: if value.get("enabled").is_some() {
            boolean(value, "enabled")?
        } else {
            true
        },
        register_ids,
        image_specified: value.get("imageId").is_some(),
        expected_version,
    })
}

impl PosCommand {
    pub fn operation(&self) -> &'static str {
        self.operation.as_str()
    }
    pub fn receipt_input(&self) -> &str {
        &self.canonical_input
    }

    pub(crate) fn stripe_completion(&self) -> Option<&StripeSaleCompletion> {
        self.stripe_completion.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSettings {
    pub enabled: bool,
    pub currency: String,
    pub cashier_discount_bps: i64,
    pub accounts_json: String,
    pub accounting_approved_by: Option<String>,
    pub accounting_prepared_by: Option<String>,
    pub catalogue_schedules_json: String,
    pub version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRegister {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub warehouse_id: String,
    pub name: String,
    pub mode: String,
    pub active: bool,
    pub property_id: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosShift {
    pub id: String,
    pub register_id: String,
    pub company_id: String,
    pub branch_id: String,
    pub business_date: String,
    pub opened_by: String,
    pub opening_minor: i64,
    pub state: String,
    pub counted_minor: Option<i64>,
    pub expected_minor: Option<i64>,
    pub variance_minor: Option<i64>,
    pub closed_by: Option<String>,
    pub version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosCashMovement {
    pub id: String,
    pub shift_id: String,
    pub amount_minor: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSale {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub register_id: String,
    pub shift_id: String,
    pub number: String,
    pub party_id: Option<String>,
    pub issuer_json: String,
    pub currency: String,
    pub business_date: String,
    pub service_mode: String,
    pub state: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub discount_minor: i64,
    pub total_minor: i64,
    pub created_by: String,
    pub version: i64,
    pub accounts_json: String,
    pub discount_approved_by: Option<String>,
    pub discount_requested_by: Option<String>,
    pub invoice_id: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosPaymentInsert {
    pub id: String,
    pub sale_id: String,
    pub company_id: String,
    pub method: String,
    pub amount_minor: i64,
    pub tendered_minor: i64,
    pub reference: String,
    pub payer_email: Option<String>,
    pub created_by: String,
    pub now: TimestampMillis,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosReceiptRequest {
    pub pos_payment_id: String,
    pub finance_payment_id: String,
    pub company_id: CompanyId,
    pub party_id: Option<String>,
    pub number: String,
    pub payment_date: String,
    pub currency: String,
    pub amount_minor: i64,
    pub account_id: String,
    pub journal_id: String,
    pub actor_id: UserId,
    pub now: TimestampMillis,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStockRow {
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub reserved_milli: i64,
    pub value_minor: i64,
}
/// Exact immutable money evidence the POS owner requires for a completed
/// sale. Finance owns the snapshot row; POS only states which sale, kind and
/// amount the evidence must describe.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSaleMoneyRequest {
    pub company_id: CompanyId,
    pub source_type: String,
    pub source_id: String,
    pub amount_kind: String,
    pub transaction_date: String,
    pub currency: String,
    pub currency_scale: i64,
    pub amount_units: i64,
    pub now: TimestampMillis,
}
/// One settled POS payment allocated to the completed sale invoice.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosInvoiceAllocation {
    pub finance_payment_id: String,
    pub amount_minor: i64,
}
/// Exact Finance allocation facts for the completed POS sale invoice.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosInvoiceAllocationRequest {
    pub company_id: CompanyId,
    pub invoice_id: String,
    pub party_id: Option<String>,
    pub allocations: Vec<PosInvoiceAllocation>,
    pub actor_id: UserId,
    pub now: TimestampMillis,
}
/// One settled POS payment with the Finance receipt it must allocate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSettledPayment {
    pub id: String,
    pub finance_payment_id: Option<String>,
    pub amount_minor: i64,
    pub refunded_minor: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosPayment {
    pub id: String,
    pub sale_id: String,
    pub method: String,
    pub state: String,
    pub amount_minor: i64,
    pub reference: String,
    pub created_by: String,
    pub version: i64,
    pub finance_payment_id: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosBankTransaction {
    pub id: String,
    pub version: i64,
    pub match_status: String,
    pub bank_account: String,
    pub currency: String,
    pub amount_minor: i64,
    pub external_id: String,
    pub transaction_date: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRefundDetail {
    pub id: String,
    pub sale_id: String,
    pub company_id: String,
    pub branch_id: String,
    pub kind: String,
    pub state: String,
    pub lines_json: String,
    pub amount_minor: i64,
    pub tax_minor: i64,
    pub accounting_date: String,
    pub requested_by: String,
    pub payout_shift_id: Option<String>,
    pub version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosPaymentRefundRow {
    pub id: String,
    pub method: String,
    pub amount_minor: i64,
    pub refunded_minor: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRefundLineRow {
    pub id: String,
    pub fulfillment_id: String,
    pub quantity_milli: i64,
    pub returned_milli: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosFulfillmentReturnFacts {
    pub fulfillment_id: String,
    pub kind: String,
    pub state: String,
    pub quantity_milli: i64,
    pub cost_minor: i64,
    pub warehouse_id: String,
    pub product_id: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosReturnPart {
    pub fulfillment_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub expected_value_minor: i64,
}
#[derive(Clone, Debug)]
pub struct PosRefundPaymentRequest {
    pub finance_payment_id: String,
    pub company_id: CompanyId,
    pub party_id: Option<String>,
    pub number: String,
    pub payment_date: String,
    pub currency: String,
    pub amount_minor: i64,
    pub account_id: String,
    pub journal_id: String,
    pub actor_id: UserId,
    pub now: TimestampMillis,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosConsumptionPart {
    pub fulfillment_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub expected_value_minor: i64,
}
#[derive(Clone, Debug)]
pub struct PosInvoiceLine {
    pub source_line_id: String,
    pub description: String,
    pub quantity_milli: i64,
    pub unit_price_minor: i64,
    pub tax_bps: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub account_id: String,
    pub source_snapshot: serde_json::Value,
}
#[derive(Clone, Debug)]
pub struct PosInvoiceRequest {
    pub lines: Vec<PosInvoiceLine>,
    pub invoice_id: String,
    pub company_id: CompanyId,
    pub party_id: Option<String>,
    pub number: String,
    pub invoice_date: String,
    pub currency: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: String,
    pub journal_id: String,
    pub sale_id: String,
    pub actor_id: UserId,
    pub now: TimestampMillis,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosFulfillmentStock {
    pub id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub kind: String,
    pub recipe_json: String,
    pub state: String,
    pub reserved: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosCatalogSnapshot {
    pub register_id: String,
    pub product: PosCatalogProduct,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosCatalogProduct {
    pub schedule_json: String,
    pub id: String,
    pub name: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub tax_inclusive: bool,
    pub kind: String,
    pub station: String,
    pub recipe_json: String,
    pub modifiers_json: String,
    pub catalog_version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosFulfillmentInsert {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub kind: String,
    pub station: String,
    pub note: String,
    pub recipe_json: String,
    pub accounts_json: String,
    pub currency: String,
    pub business_date: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosLineInsert {
    pub id: String,
    pub sale_id: String,
    pub fulfillment_id: String,
    pub product_id: String,
    pub name: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub tax_inclusive: bool,
    pub discount_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub modifiers_json: String,
    pub note: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosLineDiscountRow {
    pub id: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub tax_inclusive: bool,
    pub discount_minor: i64,
    pub bill_discount_minor: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosLineSplitRow {
    pub id: String,
    pub fulfillment_id: String,
    pub quantity_milli: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub discount_minor: i64,
    pub bill_discount_minor: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosFulfillmentSplitFacts {
    pub kind: String,
    pub state: String,
    pub reserved: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosLineDetail {
    pub quantity_milli: i64,
    pub id: String,
    pub product_id: String,
    pub fulfillment_id: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub tax_inclusive: bool,
    pub discount_minor: i64,
    pub bill_discount_minor: i64,
    pub note: String,
    pub fulfillment_state: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosLine {
    pub id: String,
    pub sale_id: String,
    pub quantity_milli: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub returned_milli: i64,
    pub price_minor: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosFulfillment {
    pub id: String,
    pub state: String,
    pub kind: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosRefund {
    pub id: String,
    pub sale_id: String,
    pub company_id: String,
    pub branch_id: String,
    pub state: String,
    pub requested_by: String,
    pub version: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosReceipt {
    pub request_hash: String,
    pub result_json: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosJournalLine {
    pub account_id: String,
    pub debit: i64,
    pub credit: i64,
}
#[derive(Clone, Debug)]
pub struct PosJournalRequest {
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub chart_id: String,
    pub currency: String,
    pub business_date: String,
    pub source_key: String,
    pub source_id: String,
    pub actor_id: UserId,
    pub lines: Vec<PosJournalLine>,
    pub now: TimestampMillis,
}
/// Captured owner facts persisted with the original command receipt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PosAcknowledgement {
    ProviderQueued {
        operation: String,
    },
    KitchenTransition {
        state: String,
    },
    Prepared,
    AccountingApproved,
    PaymentCreated {
        sale_id: String,
    },
    TransferVerified {
        sale_id: String,
        bank_transaction_id: String,
    },
    TransferCancelled {
        sale_id: String,
    },
    SaleCompleted {
        invoice_id: Option<String>,
    },
    RoomChargeRequested {
        sale_id: String,
    },
    RoomChargeReviewed {
        sale_id: String,
        state: String,
    },
    RoomChargeCharged {
        property_id: String,
        stay_id: String,
        guest_account_entry_id: String,
    },
    RoomChargeReversed {
        sale_id: String,
        reversal_entry_id: String,
        restored_cost_minor: i64,
        wasted_cost_minor: i64,
    },
    CatalogImage {
        image_id: String,
    },
    CustomerCreated {
        name: String,
    },
    SettingsBootstrapped {
        mode: String,
        register_id: String,
        register_name: String,
        warehouse_id: String,
        bank_account_id: String,
        register_reused: bool,
        accounts_created: Vec<PosBootstrapAccount>,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosResult {
    pub id: String,
    pub version: Option<i64>,
    pub acknowledgement: Option<PosAcknowledgement>,
}
impl PosResult {
    pub fn new(id: String, version: Option<i64>) -> Self {
        Self {
            id,
            version,
            acknowledgement: None,
        }
    }
    pub fn acknowledged(mut self, acknowledgement: PosAcknowledgement) -> Self {
        self.acknowledgement = Some(acknowledgement);
        self
    }
    pub fn to_wire(&self) -> serde_json::Value {
        let mut value = serde_json::json!({"id":self.id});
        if let Some(version) = self.version {
            value["version"] = serde_json::json!(version);
        }
        match &self.acknowledgement {
            Some(PosAcknowledgement::ProviderQueued { operation }) => {
                value["queued"] = serde_json::json!(true);
                value["operation"] = serde_json::json!(operation);
            }
            Some(PosAcknowledgement::KitchenTransition { state }) => {
                value["state"] = serde_json::json!(state)
            }
            Some(PosAcknowledgement::Prepared) => value["state"] = serde_json::json!("prepared"),
            Some(PosAcknowledgement::AccountingApproved) => {
                value["state"] = serde_json::json!("approved")
            }
            Some(PosAcknowledgement::PaymentCreated { sale_id }) => {
                value["saleId"] = serde_json::json!(sale_id)
            }
            Some(PosAcknowledgement::TransferVerified {
                sale_id,
                bank_transaction_id,
            }) => {
                value["saleId"] = serde_json::json!(sale_id);
                value["state"] = serde_json::json!("succeeded");
                value["bankTransactionId"] = serde_json::json!(bank_transaction_id);
            }
            Some(PosAcknowledgement::TransferCancelled { sale_id }) => {
                value["saleId"] = serde_json::json!(sale_id);
                value["state"] = serde_json::json!("cancelled");
            }
            Some(PosAcknowledgement::SaleCompleted { invoice_id }) => {
                value["state"] = serde_json::json!("completed");
                value["invoiceId"] = serde_json::json!(invoice_id);
            }
            Some(PosAcknowledgement::RoomChargeRequested { sale_id }) => {
                value["saleId"] = serde_json::json!(sale_id);
                value["state"] = serde_json::json!("requested");
            }
            Some(PosAcknowledgement::RoomChargeReviewed { sale_id, state }) => {
                value["saleId"] = serde_json::json!(sale_id);
                value["state"] = serde_json::json!(state);
            }
            Some(PosAcknowledgement::RoomChargeCharged {
                property_id,
                stay_id,
                guest_account_entry_id,
            }) => {
                value["state"] = serde_json::json!("completed");
                value["tender"] = serde_json::json!("room_charge");
                value["propertyId"] = serde_json::json!(property_id);
                value["stayId"] = serde_json::json!(stay_id);
                value["guestAccountEntryId"] = serde_json::json!(guest_account_entry_id);
            }
            Some(PosAcknowledgement::CatalogImage { image_id }) => {
                value["imageId"] = serde_json::json!(image_id);
            }
            Some(PosAcknowledgement::CustomerCreated { name }) => {
                value["name"] = serde_json::json!(name);
            }
            Some(PosAcknowledgement::SettingsBootstrapped {
                mode,
                register_id,
                register_name,
                warehouse_id,
                bank_account_id,
                register_reused,
                accounts_created,
            }) => {
                value["mode"] = serde_json::json!(mode);
                value["registerId"] = serde_json::json!(register_id);
                value["registerName"] = serde_json::json!(register_name);
                value["warehouseId"] = serde_json::json!(warehouse_id);
                value["bankAccountId"] = serde_json::json!(bank_account_id);
                value["registerReused"] = serde_json::json!(register_reused);
                value["accountsCreated"] = serde_json::json!(
                    accounts_created
                        .iter()
                        .map(|account| serde_json::json!({
                            "id": account.id,
                            "code": account.code,
                            "name": account.name,
                            "category": account.category,
                        }))
                        .collect::<Vec<_>>()
                );
            }
            Some(PosAcknowledgement::RoomChargeReversed {
                sale_id,
                reversal_entry_id,
                restored_cost_minor,
                wasted_cost_minor,
            }) => {
                value["saleId"] = serde_json::json!(sale_id);
                value["state"] = serde_json::json!("room_charge_reversed");
                value["reversalEntryId"] = serde_json::json!(reversal_entry_id);
                value["restoredCostMinor"] = serde_json::json!(restored_cost_minor);
                value["wastedCostMinor"] = serde_json::json!(wasted_cost_minor);
            }
            None => {}
        }
        value
    }
    /// A receipt from another operation cannot be accepted as this result.
    pub fn acknowledges(&self, command: &PosCommand) -> bool {
        match (&command.input, &self.acknowledgement) {
            (
                PosCommandInput::StripeConnection { .. },
                Some(PosAcknowledgement::ProviderQueued { operation }),
            ) => {
                self.version.is_none()
                    && operation == command.operation.as_str()
                    && valid_uuid(&self.id)
            }
            (
                PosCommandInput::StripePaymentAction(input),
                Some(PosAcknowledgement::ProviderQueued { operation }),
            ) => {
                self.id == input.id
                    && self.version == input.expected_version.checked_add(1)
                    && operation == command.operation.as_str()
            }
            (
                PosCommandInput::StripeConnection { .. } | PosCommandInput::StripePaymentAction(_),
                _,
            ) => false,
            (
                PosCommandInput::SettlementRefresh(_),
                Some(PosAcknowledgement::ProviderQueued { operation }),
            ) => {
                self.version.is_none()
                    && operation == command.operation.as_str()
                    && valid_uuid(&self.id)
            }
            (PosCommandInput::SettlementRefresh(_), _) => false,
            (
                PosCommandInput::Kitchen(input),
                Some(PosAcknowledgement::KitchenTransition { state }),
            ) => {
                let expected = match command.operation {
                    PosOperation::KitchenSend => "queued",
                    PosOperation::KitchenStart => "preparing",
                    PosOperation::KitchenReady => "ready",
                    PosOperation::KitchenDeliver => "delivered",
                    PosOperation::KitchenCancel => "cancelled",
                    _ => return false,
                };
                self.id == input.id
                    && self.version == input.expected_version.checked_add(1)
                    && state == expected
            }
            (PosCommandInput::Kitchen(_), _) => false,
            (PosCommandInput::SettingsSave(_), Some(PosAcknowledgement::Prepared)) => true,
            (
                PosCommandInput::AccountingApprove(_),
                Some(PosAcknowledgement::AccountingApproved),
            ) => true,
            (
                PosCommandInput::PaymentCreate(input),
                Some(PosAcknowledgement::PaymentCreated { sale_id }),
            ) => sale_id == &input.id,
            (
                PosCommandInput::PaymentVerifyTransfer(input),
                Some(PosAcknowledgement::TransferVerified {
                    bank_transaction_id,
                    ..
                }),
            ) => self.id == input.id && bank_transaction_id == &input.bank_transaction_id,
            (
                PosCommandInput::PaymentCancelTransfer(input),
                Some(PosAcknowledgement::TransferCancelled { .. }),
            ) => self.id == input.id,
            (
                PosCommandInput::SaleComplete(input),
                Some(PosAcknowledgement::SaleCompleted { .. }),
            ) => self.id == input.id,
            (
                PosCommandInput::RoomChargeReversalRequest(input),
                Some(PosAcknowledgement::RoomChargeRequested { sale_id }),
            ) => sale_id == &input.id && self.version == Some(1),
            (
                PosCommandInput::RoomChargeReversalReview(input),
                Some(PosAcknowledgement::RoomChargeReviewed { state, .. }),
            ) => {
                let expected = match command.operation {
                    PosOperation::RoomChargeReversalApprovePos => "pos_approved",
                    PosOperation::RoomChargeReversalRejectPos
                    | PosOperation::RoomChargeReversalRejectPms => "rejected",
                    _ => return false,
                };
                self.id == input.id
                    && self.version == input.expected_version.checked_add(1)
                    && state == expected
            }
            (
                PosCommandInput::RoomChargeReversalReview(input),
                Some(PosAcknowledgement::RoomChargeReversed { .. }),
            ) => {
                command.operation == PosOperation::RoomChargeReversalApprovePms
                    && self.id == input.id
                    && self.version.is_none()
            }
            (
                PosCommandInput::SaleChargeToRoom(input),
                Some(PosAcknowledgement::RoomChargeCharged {
                    property_id,
                    stay_id,
                    ..
                }),
            ) => {
                self.id == input.id
                    && self.version.is_none()
                    && property_id == &input.property_id
                    && stay_id == &input.stay_id
            }
            (
                PosCommandInput::SaleReverseRoomCharge(input),
                Some(PosAcknowledgement::RoomChargeReversed { sale_id, .. }),
            ) => sale_id == &input.id && self.version.is_none(),
            (PosCommandInput::CatalogImage(input), Some(PosAcknowledgement::CatalogImage { image_id })) => {
                self.id == input.product_id && self.version.is_none() && image_id == &input.image_id
            }
            (
                PosCommandInput::CustomerCreate(input),
                Some(PosAcknowledgement::CustomerCreated { name }),
            ) => self.version.is_none() && valid_uuid(&self.id) && name == &input.name,
            (
                PosCommandInput::SettingsBootstrap(input),
                Some(PosAcknowledgement::SettingsBootstrapped {
                    mode,
                    register_id,
                    register_name: _,
                    warehouse_id,
                    bank_account_id,
                    register_reused,
                    accounts_created,
                }),
            ) => {
                self.version.is_none()
                    && mode == &input.mode
                    && !register_id.is_empty()
                    && register_id.chars().count() <= 200
                    && !warehouse_id.is_empty()
                    && warehouse_id.chars().count() <= 200
                    && !bank_account_id.is_empty()
                    && bank_account_id.chars().count() <= 200
                    && accounts_created.len() <= BOOTSTRAP_ACCOUNT_SPECS.len()
                    && (!*register_reused
                        || input
                            .register_id
                            .as_ref()
                            .is_none_or(|chosen| chosen == register_id))
            }
            (PosCommandInput::SettingsServicePolicy(input), Some(PosAcknowledgement::Prepared)) => {
                self.version == Some(input.expected_version + 1)
            }
            (
                PosCommandInput::SettingsSave(_)
                | PosCommandInput::SettingsServicePolicy(_)
                | PosCommandInput::AccountingApprove(_)
                | PosCommandInput::PaymentCreate(_)
                | PosCommandInput::PaymentVerifyTransfer(_)
                | PosCommandInput::PaymentCancelTransfer(_)
                | PosCommandInput::CatalogImage(_)
                | PosCommandInput::CustomerCreate(_)
                | PosCommandInput::SettingsBootstrap(_)
                | PosCommandInput::SaleComplete(_),
                _,
            ) => false,
            (_, None) => true,
            _ => false,
        }
    }
}

pub(crate) fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "POS_NOT_FOUND",
        "Record not found in this workspace.",
    )
}
/// TS `requirePosImageSource` failures (pos-image-source.ts:70,81).
pub(crate) fn image_unavailable(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "POS_IMAGE_UNAVAILABLE", message)
}
pub(crate) fn version_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_VERSION_CONFLICT",
        "Record changed. Load the latest data and try again.",
    )
}
pub(crate) fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SOURCE_INVALID",
        "The current POS source could not be verified.",
    )
}
pub(crate) fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "Command number is already used for other data.",
    )
}
pub(crate) fn request_invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}
pub(crate) fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
pub(crate) fn independent_review() -> BusinessError {
    conflict(
        "POS_INDEPENDENT_REVIEW",
        "A different manager must review this POS record.",
    )
}
pub(crate) fn company_settings_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_COMPANY_SETTINGS",
        "Review POS settings at Company scope.",
    )
}
pub(crate) fn accounting_review_required() -> BusinessError {
    conflict(
        "POS_ACCOUNTING_REVIEW_REQUIRED",
        "Finance must approve the POS posting accounts before selling.",
    )
}
pub(crate) fn room_charge_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_ROOM_CHARGE_UNAVAILABLE",
        "Room charges need a linked PMS property. Sell at the counter instead.",
    )
}
pub(crate) fn setup_required() -> BusinessError {
    conflict(
        "POS_SETUP_REQUIRED",
        "Configure POS accounts and sales points before use.",
    )
}
pub(crate) fn day_closed() -> BusinessError {
    conflict(
        "POS_DAY_CLOSED",
        "This business day is preparing to close. Use a current-day adjustment.",
    )
}
pub(crate) fn period_closed() -> BusinessError {
    conflict(
        "POS_PERIOD_CLOSED",
        "An open accounting period is required for this date.",
    )
}

pub fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.chars().count() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
}

pub(crate) fn valid_stripe_accounting_date(value: &str) -> bool {
    if !valid_date(value) {
        return false;
    }
    let Ok(year) = value[..4].parse::<u16>() else {
        return false;
    };
    let Ok(day) = value[8..].parse::<u8>() else {
        return false;
    };
    let days = match &value[5..7] {
        "01" | "03" | "05" | "07" | "08" | "10" | "12" => 31,
        "04" | "06" | "09" | "11" => 30,
        "02" => {
            28 + u8::from(
                year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)),
            )
        }
        _ => return false,
    };
    year > 0 && (1..=days).contains(&day)
}
pub fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if value.chars().count() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}
pub fn js_trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(character, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}
fn reason(value: &str) -> Result<String, BusinessError> {
    let value = js_trim(value);
    if !(REASON_MIN..=REASON_MAX).contains(&value.chars().count()) {
        return Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Enter a reason between 3 and 1000 characters.",
        ));
    }
    Ok(value.to_owned())
}
fn money(value: i64) -> Result<i64, BusinessError> {
    if !(0..=AMOUNT_LIMIT).contains(&value) {
        return Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Enter a valid POS money amount.",
        ));
    }
    Ok(value)
}
fn version(value: i64) -> Result<i64, BusinessError> {
    if value < 1 {
        return Err(version_conflict());
    }
    Ok(value)
}
fn identifier(value: &str) -> Result<String, BusinessError> {
    if value.is_empty() || value.chars().count() > 200 {
        return Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Choose a current POS record.",
        ));
    }
    Ok(value.to_owned())
}
fn text(value: &serde_json::Value, name: &str) -> Result<String, BusinessError> {
    value
        .get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| request_invalid("POS_COMMAND_INVALID", "Review the POS command fields."))
        .and_then(identifier)
}
fn optional_text(value: &serde_json::Value, name: &str) -> Result<Option<String>, BusinessError> {
    match value.get(name) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(value)) => identifier(value).map(Some),
        _ => Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Review the POS command fields.",
        )),
    }
}
fn integer(value: &serde_json::Value, name: &str) -> Result<i64, BusinessError> {
    value
        .get(name)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(|| request_invalid("POS_COMMAND_INVALID", "Review the POS command fields."))
}
fn boolean(value: &serde_json::Value, name: &str) -> Result<bool, BusinessError> {
    value
        .get(name)
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| request_invalid("POS_COMMAND_INVALID", "Review the POS command fields."))
}
fn object<'a>(
    value: &'a serde_json::Value,
    allowed: &[&str],
    required: &[&str],
) -> Result<&'a serde_json::Map<String, serde_json::Value>, BusinessError> {
    let Some(object) = value.as_object() else {
        return Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Use a POS command object.",
        ));
    };
    if !object.keys().all(|key| allowed.contains(&key.as_str()))
        || !required.iter().all(|key| object.contains_key(*key))
    {
        return Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Review the exact POS command fields.",
        ));
    }
    Ok(object)
}
fn attachments(value: &serde_json::Value) -> Result<(), BusinessError> {
    match value.get("attachmentSetIds") {
        None => Ok(()),
        Some(serde_json::Value::Array(values)) if values.is_empty() => Ok(()),
        Some(serde_json::Value::Array(values))
            if values.len() <= 20
                && values
                    .iter()
                    .all(|value| value.as_str().is_some_and(|value| !value.is_empty())) =>
        {
            Err(request_invalid(
                "POS_ATTACHMENT_NATIVE_PORT_REQUIRED",
                "Native POS attachment binding is not available yet.",
            ))
        }
        _ => Err(request_invalid(
            "POS_ATTACHMENT_INPUT",
            "Choose evidence for the current record revision.",
        )),
    }
}

fn parse_modifier_ids(
    value: Option<&serde_json::Value>,
) -> Result<Option<Vec<String>>, BusinessError> {
    let Some(value) = value else { return Ok(None) };
    let invalid = || {
        request_invalid(
            "POS_MODIFIER_INVALID",
            "Review the selected product options.",
        )
    };
    let entries = value.as_array().ok_or_else(invalid)?;
    let mut ids = Vec::new();
    for entry in entries {
        let id = entry
            .as_str()
            .filter(|id| !id.is_empty() && id.chars().count() <= 128)
            .ok_or_else(invalid)?;
        if !ids.iter().any(|current| current == id) {
            ids.push(id.to_owned());
        }
        if ids.len() > 30 {
            return Err(invalid());
        }
    }
    Ok(Some(ids))
}
fn counted_json(value: &[PosModifierSelection]) -> Result<String, BusinessError> {
    serde_json::to_string(value).map_err(|_| {
        request_invalid(
            "POS_MODIFIER_INVALID",
            "Review the selected product options.",
        )
    })
}
fn canonical(values: &[(&str, String)]) -> String {
    format!(
        "{{{}}}",
        values
            .iter()
            .map(|(key, value)| format!("{}:{value}", serde_json::to_string(key).unwrap()))
            .collect::<Vec<_>>()
            .join(",")
    )
}
fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap()
}
/// TS `z.array(z.string()).max(100).default([])` (pos-core.ts:1171,1338):
/// absent means no restock; every entry must be a current line id shape.
fn restock_line_ids(value: &serde_json::Value) -> Result<Vec<String>, BusinessError> {
    match value.get("restockLineIds") {
        None => Ok(Vec::new()),
        Some(serde_json::Value::Array(values)) if values.len() <= 100 => {
            let mut ids = Vec::with_capacity(values.len());
            for entry in values {
                let id = entry
                    .as_str()
                    .filter(|id| !id.is_empty() && id.chars().count() <= 200)
                    .ok_or_else(|| {
                        request_invalid("POS_COMMAND_INVALID", "Review the POS command fields.")
                    })?;
                ids.push(id.to_owned());
            }
            Ok(ids)
        }
        _ => Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Review the POS command fields.",
        )),
    }
}
fn restock_canonical(ids: &[String]) -> String {
    format!(
        "[{}]",
        ids.iter()
            .map(|id| json_string(id))
            .collect::<Vec<_>>()
            .join(",")
    )
}
fn optional_money(value: &serde_json::Value, key: &str) -> Result<Option<i64>, BusinessError> {
    match value.get(key) {
        None => Ok(None),
        Some(value) => Ok(Some(money(value.as_i64().ok_or_else(|| {
            request_invalid("POS_COMMAND_INVALID", "Review the POS money fields.")
        })?)?)),
    }
}
fn optional_note(value: &serde_json::Value, key: &str) -> Result<String, BusinessError> {
    match value.get(key) {
        None => Ok(String::new()),
        Some(value) => Ok(value
            .as_str()
            .filter(|value| value.chars().count() <= 500)
            .ok_or_else(|| request_invalid("POS_COMMAND_INVALID", "Review the line note."))?
            .to_owned()),
    }
}
fn optional_json(value: Option<&str>) -> String {
    value.map_or_else(|| "null".into(), json_string)
}
/// TS `z.string().trim().max(n)` field (pos-daily.ts:187, pos-core.ts:1059):
/// present strings are JS-trimmed, then bounded by character count.
fn bounded_trimmed(
    value: &serde_json::Value,
    name: &str,
    maximum: usize,
    code: &'static str,
    message: &'static str,
) -> Result<String, BusinessError> {
    let raw = value
        .get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| request_invalid(code, message))?;
    let trimmed = js_trim(raw);
    if trimmed.chars().count() > maximum {
        return Err(request_invalid(code, message));
    }
    Ok(trimmed.to_owned())
}
fn optional_bounded_trimmed(
    value: &serde_json::Value,
    name: &str,
    maximum: usize,
    code: &'static str,
    message: &'static str,
) -> Result<String, BusinessError> {
    match value.get(name) {
        None => Ok(String::new()),
        Some(_) => bounded_trimmed(value, name, maximum, code, message),
    }
}
fn lines_json(lines: &[RefundLineInput]) -> String {
    format!(
        "[{}]",
        lines
            .iter()
            .map(|line| format!(
                "{{\"lineId\":{},\"quantityMilli\":{},\"restock\":{}}}",
                json_string(&line.line_id),
                line.quantity_milli,
                line.restock
            ))
            .collect::<Vec<_>>()
            .join(",")
    )
}

impl PosCommand {
    /// Build a completion from the trusted Stripe job payload. Public requests
    /// continue to take only the sale ID and expected version.
    pub fn for_stripe_sale_completion(
        key: CommandKey,
        sale_id: &str,
        expected_version: i64,
        accounting_date: Option<&str>,
    ) -> Result<Self, BusinessError> {
        if accounting_date.is_some_and(|date| !valid_stripe_accounting_date(date)) {
            return Err(request_invalid(
                "POS_STRIPE_ACCOUNTING_DATE_INVALID",
                "The Stripe job's accounting date is invalid.",
            ));
        }
        let id = identifier(sale_id)?;
        let expected_version = version(expected_version)?;
        let mut receipt_fields = vec![
            ("id", json_string(&id)),
            ("expectedVersion", expected_version.to_string()),
        ];
        if let Some(date) = accounting_date {
            receipt_fields.push(("accountingDate", json_string(date)));
        }
        Ok(Self {
            key,
            operation: PosOperation::SaleComplete,
            input: PosCommandInput::SaleComplete(SaleVersionInput {
                id,
                expected_version,
            }),
            canonical_input: canonical(&receipt_fields),
            stripe_completion: Some(StripeSaleCompletion {
                accounting_date: accounting_date.map(str::to_owned),
            }),
        })
    }

    pub fn parse(
        operation: PosOperation,
        key: CommandKey,
        value: &serde_json::Value,
    ) -> Result<Self, BusinessError> {
        let (input, canonical_input) = match operation {
            PosOperation::ConnectionCreate | PosOperation::ConnectionRefresh => {
                if operation == PosOperation::ConnectionRefresh {
                    object(value, &["livemode", "legacyJobId"], &[])?;
                } else {
                    object(value, &["livemode"], &[])?;
                }
                if value.get("livemode").is_some_and(|v| v.as_bool().is_none()) {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the Stripe mode.",
                    ));
                }
                let legacy_job_id = value
                    .get("legacyJobId")
                    .map(|value| {
                        value.as_str().filter(|id| valid_uuid(id)).ok_or_else(|| {
                            request_invalid("POS_COMMAND_INVALID", "Choose a current POS job.")
                        })
                    })
                    .transpose()?
                    .map(str::to_owned);
                let livemode = if value.get("livemode").is_some() {
                    boolean(value, "livemode")?
                } else {
                    false
                };
                let canonical_input = match &legacy_job_id {
                    Some(id) => canonical(&[
                        ("livemode", livemode.to_string()),
                        ("legacyJobId", json_string(id)),
                    ]),
                    None => canonical(&[("livemode", livemode.to_string())]),
                };
                (
                    PosCommandInput::StripeConnection {
                        livemode,
                        legacy_job_id,
                    },
                    canonical_input,
                )
            }
            PosOperation::PaymentRetry | PosOperation::PaymentCancel => {
                object(
                    value,
                    &["id", "expectedVersion", "payerEmail"],
                    &["id", "expectedVersion"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                if expected_version >= 9_007_199_254_740_991 {
                    return Err(version_conflict());
                }
                // TS pos-core.ts:1452-1455 gates *use* of the email (retry +
                // PromptPay + no provider/payer + exception job) in the
                // application/adapter, not parsing.
                let payer_email = payer_email(value)?;
                let mut pairs = vec![
                    ("id", json_string(&id)),
                    ("expectedVersion", expected_version.to_string()),
                ];
                if let Some(email) = &payer_email {
                    pairs.push(("payerEmail", json_string(email)));
                }
                let bytes = canonical(&pairs);
                (
                    PosCommandInput::StripePaymentAction(StripePaymentActionInput {
                        id,
                        expected_version,
                        payer_email,
                    }),
                    bytes,
                )
            }
            PosOperation::ShiftOpen => {
                object(
                    value,
                    &["registerId", "openingMinor"],
                    &["registerId", "openingMinor"],
                )?;
                let register_id = text(value, "registerId")?;
                let opening_minor = money(integer(value, "openingMinor")?)?;
                (
                    PosCommandInput::ShiftOpen(ShiftOpenInput {
                        register_id: register_id.clone(),
                        opening_minor,
                    }),
                    canonical(&[
                        ("registerId", json_string(&register_id)),
                        ("openingMinor", opening_minor.to_string()),
                    ]),
                )
            }
            PosOperation::ShiftClose => {
                object(
                    value,
                    &["id", "expectedVersion", "countedMinor", "denominations"],
                    &["id", "expectedVersion", "countedMinor"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let counted_minor = money(integer(value, "countedMinor")?)?;
                let denominations = match value.get("denominations") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::Object(entries)) => {
                        let mut values = Vec::new();
                        for (key, value) in entries {
                            let denomination = key.parse::<i64>().map_err(|_| {
                                request_invalid(
                                    "POS_CASH_COUNT",
                                    "Review the counted denominations.",
                                )
                            })?;
                            let quantity = value.as_i64().ok_or_else(|| {
                                request_invalid(
                                    "POS_CASH_COUNT",
                                    "Review the counted denominations.",
                                )
                            })?;
                            if !DENOMINATIONS.contains(&denomination)
                                || !(0..=100_000).contains(&quantity)
                            {
                                return Err(request_invalid(
                                    "POS_CASH_COUNT",
                                    "Review the counted denominations.",
                                ));
                            }
                            values.push((denomination, quantity));
                        }
                        values.sort_by_key(|(denomination, _)| *denomination);
                        Some(values)
                    }
                    _ => {
                        return Err(request_invalid(
                            "POS_CASH_COUNT",
                            "Review the counted denominations.",
                        ));
                    }
                };
                if let Some(ref values) = denominations {
                    let total: i64 = values
                        .iter()
                        .try_fold(0i64, |total, (denomination, quantity)| {
                            total.checked_add(denomination.checked_mul(*quantity)?)
                        })
                        .ok_or_else(|| {
                            request_invalid("POS_CASH_COUNT", "Review the counted denominations.")
                        })?;
                    if total != counted_minor {
                        return Err(request_invalid(
                            "POS_CASH_COUNT",
                            "Denomination counts must match the counted amount.",
                        ));
                    }
                }
                let denomination_json = denominations.as_ref().map_or_else(
                    || "null".into(),
                    |values| {
                        format!(
                            "{{{}}}",
                            values
                                .iter()
                                .map(|(denomination, quantity)| format!(
                                    "{}:{}",
                                    json_string(&denomination.to_string()),
                                    quantity
                                ))
                                .collect::<Vec<_>>()
                                .join(",")
                        )
                    },
                );
                (
                    PosCommandInput::ShiftClose(ShiftCloseInput {
                        id: id.clone(),
                        expected_version,
                        counted_minor,
                        denominations,
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("countedMinor", counted_minor.to_string()),
                        ("denominations", denomination_json),
                    ]),
                )
            }
            PosOperation::ShiftReview => {
                object(
                    value,
                    &["id", "expectedVersion", "reason", "attachmentSetIds"],
                    &["id", "expectedVersion", "reason"],
                )?;
                attachments(value)?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let reason = reason(&text(value, "reason")?)?;
                (
                    PosCommandInput::ShiftReview(ShiftReviewInput {
                        id: id.clone(),
                        expected_version,
                        reason: reason.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("reason", json_string(&reason)),
                    ]),
                )
            }
            PosOperation::CashApprove => {
                object(
                    value,
                    &["id", "expectedVersion", "movementId"],
                    &["id", "expectedVersion", "movementId"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let movement_id = text(value, "movementId")?;
                (
                    PosCommandInput::CashApprove(CashApproveInput {
                        id: id.clone(),
                        expected_version,
                        movement_id: movement_id.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("movementId", json_string(&movement_id)),
                    ]),
                )
            }
            PosOperation::SaleCreate => {
                object(
                    value,
                    &[
                        "shiftId",
                        "tableId",
                        "guests",
                        "partyId",
                        "serviceMode",
                        "currency",
                    ],
                    &["shiftId", "guests", "serviceMode"],
                )?;
                let shift_id = text(value, "shiftId")?;
                let table_id = optional_text(value, "tableId")?;
                let guests = integer(value, "guests")?;
                if !(1..=100).contains(&guests) {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Choose between 1 and 100 guests.",
                    ));
                }
                let party_id = optional_text(value, "partyId")?;
                let service_mode = text(value, "serviceMode")?;
                if !["retail", "dine_in", "takeaway"].contains(&service_mode.as_str()) {
                    return Err(request_invalid(
                        "POS_MODE_INVALID",
                        "Mode does not match the sales point.",
                    ));
                }
                let currency = optional_text(value, "currency")?;
                if let Some(ref currency) = currency
                    && (currency.chars().count() != 3
                        || !currency.bytes().all(|byte| byte.is_ascii_uppercase()))
                {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the POS currency.",
                    ));
                }
                (
                    PosCommandInput::SaleCreate(SaleCreateInput {
                        shift_id: shift_id.clone(),
                        table_id: table_id.clone(),
                        guests,
                        party_id: party_id.clone(),
                        service_mode: service_mode.clone(),
                        currency: currency.clone(),
                    }),
                    canonical(&[
                        ("shiftId", json_string(&shift_id)),
                        ("tableId", optional_json(table_id.as_deref())),
                        ("guests", guests.to_string()),
                        ("partyId", optional_json(party_id.as_deref())),
                        ("serviceMode", json_string(&service_mode)),
                        ("currency", optional_json(currency.as_deref())),
                    ]),
                )
            }
            PosOperation::SaleAdd => {
                object(
                    value,
                    &[
                        "id",
                        "expectedVersion",
                        "productId",
                        "quantityMilli",
                        "modifierIds",
                        "modifierSelections",
                        "discountMinor",
                        "note",
                        "expectedPriceMinor",
                        "expectedCatalogVersion",
                    ],
                    &["id", "expectedVersion", "productId", "quantityMilli"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let product_id = text(value, "productId")?;
                let quantity_milli = integer(value, "quantityMilli")?;
                if !(1..=999_999_999).contains(&quantity_milli) {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the line quantity.",
                    ));
                }
                let modifier_ids =
                    parse_modifier_ids(value.get("modifierIds"))?.unwrap_or_default();
                let modifier_selections =
                    parse_modifier_selections(value.get("modifierSelections"))?;
                if modifier_selections.is_some() && !modifier_ids.is_empty() {
                    return Err(request_invalid(
                        "POS_MODIFIER_INVALID",
                        "Use one product option selection format.",
                    ));
                }
                let discount_minor = optional_money(value, "discountMinor")?.unwrap_or(0);
                let note = optional_note(value, "note")?;
                let expected_price_minor = optional_money(value, "expectedPriceMinor")?;
                let expected_catalog_version = match value.get("expectedCatalogVersion") {
                    None => None,
                    Some(value) => Some(version(value.as_i64().ok_or_else(|| {
                        request_invalid("POS_CATALOG_CHANGED", "Review the current catalogue.")
                    })?)?),
                };
                (
                    PosCommandInput::SaleAdd(SaleAddInput {
                        id: id.clone(),
                        expected_version,
                        product_id: product_id.clone(),
                        quantity_milli,
                        modifier_ids: modifier_ids.clone(),
                        modifier_selections: modifier_selections.clone(),
                        discount_minor,
                        note: note.clone(),
                        expected_price_minor,
                        expected_catalog_version,
                    }),
                    {
                        let mut fields = vec![
                            ("id", json_string(&id)),
                            ("expectedVersion", expected_version.to_string()),
                            ("productId", json_string(&product_id)),
                            ("quantityMilli", quantity_milli.to_string()),
                            (
                                "modifierIds",
                                format!(
                                    "[{}]",
                                    modifier_ids
                                        .iter()
                                        .map(|id| json_string(id))
                                        .collect::<Vec<_>>()
                                        .join(",")
                                ),
                            ),
                            ("discountMinor", discount_minor.to_string()),
                            ("note", json_string(&note)),
                            (
                                "expectedPriceMinor",
                                optional_json(
                                    expected_price_minor.map(|v| v.to_string()).as_deref(),
                                ),
                            ),
                            (
                                "expectedCatalogVersion",
                                optional_json(
                                    expected_catalog_version.map(|v| v.to_string()).as_deref(),
                                ),
                            ),
                        ];
                        if let Some(selections) = &modifier_selections {
                            fields.push(("modifierSelections", counted_json(selections)?));
                        }
                        canonical(&fields)
                    },
                )
            }
            PosOperation::SaleUpdateLine => {
                object(
                    value,
                    &[
                        "id",
                        "expectedVersion",
                        "lineId",
                        "quantityMilli",
                        "discountMinor",
                        "note",
                        "modifierIds",
                        "modifierSelections",
                        "expectedPriceMinor",
                        "expectedCatalogVersion",
                    ],
                    &[
                        "id",
                        "expectedVersion",
                        "lineId",
                        "quantityMilli",
                        "discountMinor",
                    ],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let line_id = text(value, "lineId")?;
                let quantity_milli = integer(value, "quantityMilli")?;
                if !(1..=999_999_999).contains(&quantity_milli) {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the line quantity.",
                    ));
                }
                let discount_minor = money(integer(value, "discountMinor")?)?;
                let note = optional_note(value, "note")?;
                let modifier_ids = parse_modifier_ids(value.get("modifierIds"))?;
                let modifier_selections =
                    parse_modifier_selections(value.get("modifierSelections"))?;
                if modifier_selections.is_some()
                    && modifier_ids.as_ref().is_some_and(|ids| !ids.is_empty())
                {
                    return Err(request_invalid(
                        "POS_MODIFIER_INVALID",
                        "Use one product option selection format.",
                    ));
                }
                let expected_price_minor = optional_money(value, "expectedPriceMinor")?;
                let expected_catalog_version = value
                    .get("expectedCatalogVersion")
                    .map(|v| {
                        version(v.as_i64().ok_or_else(|| {
                            request_invalid("POS_CATALOG_CHANGED", "Review the current catalogue.")
                        })?)
                    })
                    .transpose()?;
                if (modifier_ids.is_some() || modifier_selections.is_some())
                    && (expected_price_minor.is_none() || expected_catalog_version.is_none())
                {
                    return Err(request_invalid(
                        "POS_CATALOG_CHANGED",
                        "Review the current catalogue before changing options.",
                    ));
                }

                (
                    PosCommandInput::SaleUpdateLine(SaleUpdateLineInput {
                        id: id.clone(),
                        expected_version,
                        line_id: line_id.clone(),
                        quantity_milli,
                        discount_minor,
                        note: note.clone(),
                        modifier_ids: modifier_ids.clone(),
                        modifier_selections: modifier_selections.clone(),
                        expected_price_minor,
                        expected_catalog_version,
                    }),
                    {
                        let mut fields = vec![
                            ("id", json_string(&id)),
                            ("expectedVersion", expected_version.to_string()),
                            ("lineId", json_string(&line_id)),
                            ("quantityMilli", quantity_milli.to_string()),
                            ("discountMinor", discount_minor.to_string()),
                            ("note", json_string(&note)),
                        ];
                        if let Some(ids) = &modifier_ids {
                            fields.push((
                                "modifierIds",
                                serde_json::to_string(ids).map_err(|_| source_invalid())?,
                            ));
                        }
                        if let Some(selections) = &modifier_selections {
                            fields.push(("modifierSelections", counted_json(selections)?));
                        }
                        if let Some(price) = expected_price_minor {
                            fields.push(("expectedPriceMinor", price.to_string()));
                        }
                        if let Some(version) = expected_catalog_version {
                            fields.push(("expectedCatalogVersion", version.to_string()));
                        }
                        canonical(&fields)
                    },
                )
            }
            PosOperation::SaleCustomer => {
                object(
                    value,
                    &["id", "expectedVersion", "partyId"],
                    &["id", "expectedVersion"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let party_id = match value.get("partyId") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(value) => Some(
                        value
                            .as_str()
                            .filter(|value| !value.is_empty() && value.chars().count() <= 128)
                            .ok_or_else(|| {
                                request_invalid(
                                    "POS_CUSTOMER_INVALID",
                                    "Customer is not available.",
                                )
                            })?
                            .to_owned(),
                    ),
                };
                (
                    PosCommandInput::SaleCustomer(SaleCustomerInput {
                        id: id.clone(),
                        expected_version,
                        party_id: party_id.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("partyId", optional_json(party_id.as_deref())),
                    ]),
                )
            }
            PosOperation::SaleMoveTable => {
                object(
                    value,
                    &["id", "expectedVersion", "tableId"],
                    &["id", "expectedVersion", "tableId"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let table_id = text(value, "tableId")?;
                (
                    PosCommandInput::SaleMoveTable(SaleMoveTableInput {
                        id: id.clone(),
                        expected_version,
                        table_id: table_id.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("tableId", json_string(&table_id)),
                    ]),
                )
            }
            PosOperation::SaleRemove => {
                object(
                    value,
                    &["id", "expectedVersion", "lineId"],
                    &["id", "expectedVersion", "lineId"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let line_id = text(value, "lineId")?;
                (
                    PosCommandInput::SaleRemove(SaleRemoveInput {
                        id: id.clone(),
                        expected_version,
                        line_id: line_id.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("lineId", json_string(&line_id)),
                    ]),
                )
            }
            PosOperation::SaleDiscount => {
                object(
                    value,
                    &["id", "expectedVersion", "amountMinor"],
                    &["id", "expectedVersion", "amountMinor"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let amount_minor = money(integer(value, "amountMinor")?)?;
                (
                    PosCommandInput::SaleDiscount(SaleDiscountInput {
                        id: id.clone(),
                        expected_version,
                        amount_minor,
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("amountMinor", amount_minor.to_string()),
                    ]),
                )
            }
            PosOperation::SaleMerge => {
                object(
                    value,
                    &["id", "expectedVersion", "targetId", "targetVersion"],
                    &["id", "expectedVersion", "targetId", "targetVersion"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let target_id = text(value, "targetId")?;
                let target_version = version(integer(value, "targetVersion")?)?;
                (
                    PosCommandInput::SaleMerge(SaleMergeInput {
                        id: id.clone(),
                        expected_version,
                        target_id: target_id.clone(),
                        target_version,
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("targetId", json_string(&target_id)),
                        ("targetVersion", target_version.to_string()),
                    ]),
                )
            }
            PosOperation::SaleSplit => {
                object(
                    value,
                    &["id", "expectedVersion", "lineId", "quantityMilli"],
                    &["id", "expectedVersion", "lineId", "quantityMilli"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let line_id = text(value, "lineId")?;
                let quantity_milli = integer(value, "quantityMilli")?;
                if !(1..=999_999_999).contains(&quantity_milli) {
                    return Err(request_invalid(
                        "POS_SPLIT_INVALID",
                        "Review the split quantity.",
                    ));
                }
                (
                    PosCommandInput::SaleSplit(SaleSplitInput {
                        id: id.clone(),
                        expected_version,
                        line_id: line_id.clone(),
                        quantity_milli,
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("lineId", json_string(&line_id)),
                        ("quantityMilli", quantity_milli.to_string()),
                    ]),
                )
            }
            PosOperation::PaymentCreate => {
                object(
                    value,
                    &[
                        "id",
                        "expectedVersion",
                        "method",
                        "amountMinor",
                        "tenderedMinor",
                        "reference",
                        "payerEmail",
                    ],
                    &[
                        "id",
                        "expectedVersion",
                        "method",
                        "amountMinor",
                        "tenderedMinor",
                    ],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let method = text(value, "method")?;
                if !["cash", "transfer", "edc", "stripe_card", "stripe_promptpay"]
                    .contains(&method.as_str())
                {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the payment method.",
                    ));
                }
                let amount_minor = money(integer(value, "amountMinor")?)?;
                if amount_minor == 0 {
                    return Err(request_invalid(
                        "POS_PAYMENT_AMOUNT",
                        "Review the payment amount.",
                    ));
                }
                let tendered_minor = money(integer(value, "tenderedMinor")?)?;
                let reference = value
                    .get("reference")
                    .and_then(|value| value.as_str())
                    .filter(|value| value.chars().count() <= 150)
                    .unwrap_or("")
                    .to_owned();
                let payer_email = payer_email(value)?;
                let mut pairs = vec![
                    ("id", json_string(&id)),
                    ("expectedVersion", expected_version.to_string()),
                    ("method", json_string(&method)),
                    ("amountMinor", amount_minor.to_string()),
                    ("tenderedMinor", tendered_minor.to_string()),
                    ("reference", json_string(&reference)),
                ];
                if let Some(email) = &payer_email {
                    pairs.push(("payerEmail", json_string(email)));
                }
                (
                    PosCommandInput::PaymentCreate(PaymentCreateInput {
                        id,
                        expected_version,
                        method,
                        amount_minor,
                        tendered_minor,
                        reference,
                        payer_email,
                    }),
                    canonical(&pairs),
                )
            }
            PosOperation::PaymentVerifyTransfer => {
                object(
                    value,
                    &["id", "expectedVersion", "bankTransactionId", "bankVersion"],
                    &["id", "expectedVersion", "bankTransactionId", "bankVersion"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let bank_transaction_id = text(value, "bankTransactionId")?;
                let bank_version = version(integer(value, "bankVersion")?)?;
                (
                    PosCommandInput::PaymentVerifyTransfer(PaymentVerifyTransferInput {
                        id: id.clone(),
                        expected_version,
                        bank_transaction_id: bank_transaction_id.clone(),
                        bank_version,
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("bankTransactionId", json_string(&bank_transaction_id)),
                        ("bankVersion", bank_version.to_string()),
                    ]),
                )
            }
            PosOperation::PaymentCancelTransfer => {
                object(
                    value,
                    &["id", "expectedVersion"],
                    &["id", "expectedVersion"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                (
                    PosCommandInput::PaymentCancelTransfer(PaymentCancelTransferInput {
                        id: id.clone(),
                        expected_version,
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                    ]),
                )
            }
            PosOperation::SaleComplete => {
                object(
                    value,
                    &["id", "expectedVersion"],
                    &["id", "expectedVersion"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                (
                    PosCommandInput::SaleComplete(SaleVersionInput {
                        id: id.clone(),
                        expected_version,
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                    ]),
                )
            }
            PosOperation::SaleHold | PosOperation::SaleResume | PosOperation::SaleCancel => {
                object(
                    value,
                    &["id", "expectedVersion", "attachmentSetIds"],
                    &["id", "expectedVersion"],
                )?;
                attachments(value)?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                (
                    PosCommandInput::SaleVersion(SaleVersionInput {
                        id: id.clone(),
                        expected_version,
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                    ]),
                )
            }
            PosOperation::RefundApprove => {
                object(
                    value,
                    &["id", "expectedVersion", "reason", "attachmentSetIds"],
                    &["id", "expectedVersion", "reason"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let reason = reason(&text(value, "reason")?)?;
                (
                    PosCommandInput::RefundApprove(RefundApproveInput {
                        id: id.clone(),
                        expected_version,
                        reason: reason.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("reason", json_string(&reason)),
                    ]),
                )
            }
            PosOperation::RefundRequest => {
                object(
                    value,
                    &[
                        "id",
                        "expectedVersion",
                        "reason",
                        "lines",
                        "amountMinor",
                        "payoutShiftId",
                    ],
                    &["id", "expectedVersion", "reason", "lines"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let reason = reason(&text(value, "reason")?)?;
                let lines = value
                    .get("lines")
                    .and_then(serde_json::Value::as_array)
                    .ok_or_else(|| {
                        request_invalid("POS_COMMAND_INVALID", "Review the refund lines.")
                    })?
                    .iter()
                    .map(|line| {
                        object(
                            line,
                            &["lineId", "quantityMilli", "restock"],
                            &["lineId", "quantityMilli", "restock"],
                        )?;
                        let line_id = text(line, "lineId")?;
                        let quantity_milli = integer(line, "quantityMilli")?;
                        if quantity_milli <= 0 || quantity_milli > 999_999_999 {
                            return Err(request_invalid(
                                "POS_REFUND_QUANTITY",
                                "Refund quantity exceeds the original item.",
                            ));
                        }
                        Ok(RefundLineInput {
                            line_id,
                            quantity_milli,
                            restock: boolean(line, "restock")?,
                        })
                    })
                    .collect::<Result<Vec<_>, BusinessError>>()?;
                if lines.len() > 100 {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the refund lines.",
                    ));
                }
                let amount_minor = match value.get("amountMinor") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(value) => Some(money(value.as_i64().ok_or_else(|| {
                        request_invalid("POS_COMMAND_INVALID", "Review the refund amount.")
                    })?)?),
                };
                let payout_shift_id = optional_text(value, "payoutShiftId")?;
                (
                    PosCommandInput::RefundRequest(RefundRequestInput {
                        id: id.clone(),
                        expected_version,
                        reason: reason.clone(),
                        lines: lines.clone(),
                        amount_minor,
                        payout_shift_id: payout_shift_id.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("reason", json_string(&reason)),
                        ("lines", lines_json(&lines)),
                        (
                            "amountMinor",
                            amount_minor.map_or_else(|| "null".into(), |value| value.to_string()),
                        ),
                        ("payoutShiftId", optional_json(payout_shift_id.as_deref())),
                    ]),
                )
            }
            PosOperation::RefundReject => {
                object(
                    value,
                    &["id", "expectedVersion", "reason", "attachmentSetIds"],
                    &["id", "expectedVersion", "reason"],
                )?;
                attachments(value)?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let reason = reason(&text(value, "reason")?)?;
                (
                    PosCommandInput::RefundReject(RefundRejectInput {
                        id: id.clone(),
                        expected_version,
                        reason: reason.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("reason", json_string(&reason)),
                    ]),
                )
            }
            PosOperation::CatalogSave => {
                let input = parse_catalog(value)?;
                let canonical_input = serde_json::to_string(value).map_err(|_| source_invalid())?;
                (PosCommandInput::CatalogSave(input), canonical_input)
            }
            PosOperation::CatalogImage => {
                // TS pos-core.ts:1277: productId/imageId min(1), expectedVersion
                // positive int.
                object(
                    value,
                    &["productId", "imageId", "expectedVersion"],
                    &["productId", "imageId", "expectedVersion"],
                )?;
                let product_id = text(value, "productId")?;
                let image_id = text(value, "imageId")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                if expected_version >= 9_007_199_254_740_991 {
                    return Err(version_conflict());
                }
                (
                    PosCommandInput::CatalogImage(CatalogImageInput {
                        product_id: product_id.clone(),
                        image_id: image_id.clone(),
                        expected_version,
                    }),
                    canonical(&[
                        ("productId", json_string(&product_id)),
                        ("imageId", json_string(&image_id)),
                        ("expectedVersion", expected_version.to_string()),
                    ]),
                )
            }
            PosOperation::RegisterSave => {
                object(
                    value,
                    &[
                        "id",
                        "propertyId",
                        "warehouseId",
                        "name",
                        "mode",
                        "active",
                        "expectedVersion",
                    ],
                    &["warehouseId", "name", "mode"],
                )?;
                if value.get("propertyId").is_some() {
                    return Err(request_invalid(
                        "POS_PROPERTY_SETUP_UNAVAILABLE",
                        "Hotel register links require the native PMS setup port.",
                    ));
                }
                let id = if value.get("id").is_some() {
                    Some(text(value, "id")?)
                } else {
                    None
                };
                let warehouse_id = text(value, "warehouseId")?;
                let name = text(value, "name")?.trim().to_owned();
                let mode = text(value, "mode")?;
                let active = if value.get("active").is_some() {
                    boolean(value, "active")?
                } else {
                    true
                };
                let expected_version = if value.get("expectedVersion").is_some() {
                    integer(value, "expectedVersion")?
                } else {
                    0
                };
                if name.is_empty()
                    || name.chars().count() > 100
                    || !["retail", "restaurant"].contains(&mode.as_str())
                    || expected_version < 0
                    || expected_version == i64::MAX
                    || id.is_none() && expected_version != 0
                {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the sales point settings.",
                    ));
                }
                let canonical_input = canonical(&[
                    ("id", optional_json(id.as_deref())),
                    ("warehouseId", json_string(&warehouse_id)),
                    ("name", json_string(&name)),
                    ("mode", json_string(&mode)),
                    ("active", active.to_string()),
                    ("expectedVersion", expected_version.to_string()),
                ]);
                (
                    PosCommandInput::RegisterSave(RegisterSaveInput {
                        id,
                        warehouse_id,
                        name,
                        mode,
                        active,
                        expected_version,
                    }),
                    canonical_input,
                )
            }
            PosOperation::SettingsSave | PosOperation::AccountingPrepare => {
                object(
                    value,
                    &[
                        "enabled",
                        "currency",
                        "timezone",
                        "cashierDiscountBps",
                        "accounts",
                        "expectedVersion",
                    ],
                    &[
                        "enabled",
                        "currency",
                        "cashierDiscountBps",
                        "accounts",
                        "expectedVersion",
                    ],
                )?;
                let currency = text(value, "currency")?;
                let timezone = match value.get("timezone") {
                    None => "Asia/Bangkok".to_owned(),
                    Some(_) => text(value, "timezone")?,
                };
                let cashier_discount_bps = integer(value, "cashierDiscountBps")?;
                let expected_version = integer(value, "expectedVersion")?;
                if currency.chars().count() != 3
                    || !currency.bytes().all(|b| b.is_ascii_uppercase())
                    || timezone.chars().count() > 100
                    || timezone.is_empty()
                    || !(0..=10_000).contains(&cashier_discount_bps)
                    || expected_version < 0
                    || expected_version == i64::MAX
                {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the POS settings.",
                    ));
                }
                let accounts = value.get("accounts").ok_or_else(|| {
                    request_invalid("POS_ACCOUNT_INVALID", "Choose the POS accounts.")
                })?;
                let account_names = [
                    "chartId",
                    "cash",
                    "bank",
                    "edc",
                    "stripe",
                    "receivable",
                    "revenue",
                    "outputTax",
                    "inventory",
                    "cogs",
                    "advance",
                    "wip",
                    "waste",
                    "refund",
                    "fees",
                    "cashDifference",
                    "cashTransfer",
                    "disputes",
                ];
                object(accounts, &account_names, &account_names)?;
                for name in account_names {
                    text(accounts, name)?;
                }
                let accounts_json =
                    serde_json::to_string(accounts).map_err(|_| source_invalid())?;
                let input = SettingsSaveInput {
                    enabled: boolean(value, "enabled")?,
                    currency,
                    timezone,
                    cashier_discount_bps,
                    accounts_json,
                    expected_version,
                };
                let canonical_input = canonical(&[
                    ("enabled", input.enabled.to_string()),
                    ("currency", json_string(&input.currency)),
                    ("timezone", json_string(&input.timezone)),
                    ("cashierDiscountBps", input.cashier_discount_bps.to_string()),
                    ("accounts", input.accounts_json.clone()),
                    ("expectedVersion", input.expected_version.to_string()),
                ]);
                (PosCommandInput::SettingsSave(input), canonical_input)
            }
            PosOperation::SettingsServicePolicy => {
                object(
                    value,
                    &["expectedVersion", "policy"],
                    &["expectedVersion", "policy"],
                )?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let policy = crate::domain::service_policy::PosServicePolicy::parse(
                    &value["policy"].to_string(),
                )?;
                let canonical_input = serde_json::to_string(value).map_err(|_| source_invalid())?;
                (
                    PosCommandInput::SettingsServicePolicy(SettingsServicePolicyInput {
                        expected_version,
                        policy,
                    }),
                    canonical_input,
                )
            }
            PosOperation::KitchenSend
            | PosOperation::KitchenStart
            | PosOperation::KitchenReady
            | PosOperation::KitchenDeliver
            | PosOperation::KitchenCancel => {
                object(
                    value,
                    &["id", "expectedVersion", "reason"],
                    &["id", "expectedVersion"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                if expected_version >= 9_007_199_254_740_991 {
                    return Err(version_conflict());
                }
                let reason = match value.get("reason") {
                    None => None,
                    Some(serde_json::Value::String(v))
                        if (3..=500).contains(&js_trim(v).chars().count()) =>
                    {
                        Some(js_trim(v).to_owned())
                    }
                    _ => {
                        return Err(request_invalid(
                            "POS_REASON_REQUIRED",
                            "Enter a reason between 3 and 500 characters.",
                        ));
                    }
                };
                if operation == PosOperation::KitchenCancel && reason.is_none() {
                    return Err(request_invalid(
                        "POS_REASON_REQUIRED",
                        "Enter the cancellation reason.",
                    ));
                }
                let canonical_input = canonical(&[
                    ("id", json_string(&id)),
                    ("expectedVersion", expected_version.to_string()),
                    (
                        "reason",
                        reason.as_ref().map_or("null".into(), |v| json_string(v)),
                    ),
                ]);
                (
                    PosCommandInput::Kitchen(KitchenInput {
                        id,
                        expected_version,
                        reason,
                    }),
                    canonical_input,
                )
            }
            PosOperation::SaleGuests => {
                object(
                    value,
                    &["id", "expectedVersion", "guests"],
                    &["id", "expectedVersion", "guests"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let guests = integer(value, "guests")?;
                if !(1..=100).contains(&guests) {
                    return Err(request_invalid(
                        "POS_GUESTS_INVALID",
                        "Choose between 1 and 100 guests.",
                    ));
                }
                let canonical_input = serde_json::to_string(value).map_err(|_| source_invalid())?;
                (
                    PosCommandInput::SaleGuests(SaleGuestsInput {
                        id,
                        expected_version,
                        guests,
                    }),
                    canonical_input,
                )
            }
            PosOperation::SettingsSchedules => {
                object(
                    value,
                    &["expectedVersion", "profiles"],
                    &["expectedVersion", "profiles"],
                )?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let profiles = crate::domain::schedule::parse_menu_schedule_profiles(
                    &value["profiles"].to_string(),
                )?;
                let profiles_json =
                    serde_json::to_string(&profiles).map_err(|_| source_invalid())?;
                (
                    PosCommandInput::SettingsSchedules(SettingsSchedulesInput {
                        expected_version,
                        profiles_json: profiles_json.clone(),
                    }),
                    canonical(&[
                        ("expectedVersion", expected_version.to_string()),
                        ("profiles", profiles_json),
                    ]),
                )
            }
            PosOperation::SettingsOperations => {
                object(
                    value,
                    &["expectedVersion", "enabled", "cashierDiscountBps"],
                    &["expectedVersion", "enabled", "cashierDiscountBps"],
                )?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let enabled = boolean(value, "enabled")?;
                let cashier_discount_bps = integer(value, "cashierDiscountBps")?;
                if !(0..=10_000).contains(&cashier_discount_bps) {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the cashier discount limit.",
                    ));
                }
                (
                    PosCommandInput::SettingsOperations(SettingsOperationsInput {
                        expected_version,
                        enabled,
                        cashier_discount_bps,
                    }),
                    canonical(&[
                        ("expectedVersion", expected_version.to_string()),
                        ("enabled", enabled.to_string()),
                        ("cashierDiscountBps", cashier_discount_bps.to_string()),
                    ]),
                )
            }
            PosOperation::AccountingApprove => {
                object(value, &["expectedVersion"], &["expectedVersion"])?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                (
                    PosCommandInput::AccountingApprove(AccountingApproveInput { expected_version }),
                    canonical(&[("expectedVersion", expected_version.to_string())]),
                )
            }
            PosOperation::TableCreate => {
                object(
                    value,
                    &["registerId", "name", "seats"],
                    &["registerId", "name", "seats"],
                )?;
                let register_id = text(value, "registerId")?;
                let name = js_trim(&text(value, "name")?).to_owned();
                if !(1..=40).contains(&name.chars().count()) {
                    return Err(request_invalid(
                        "POS_TABLE_INVALID",
                        "Enter a table name between 1 and 40 characters.",
                    ));
                }
                let seats = integer(value, "seats")?;
                if !(1..=100).contains(&seats) {
                    return Err(request_invalid(
                        "POS_TABLE_INVALID",
                        "Enter between 1 and 100 seats.",
                    ));
                }
                (
                    PosCommandInput::TableCreate(TableCreateInput {
                        register_id: register_id.clone(),
                        name: name.clone(),
                        seats,
                    }),
                    canonical(&[
                        ("registerId", json_string(&register_id)),
                        ("name", json_string(&name)),
                        ("seats", seats.to_string()),
                    ]),
                )
            }
            PosOperation::SaleApproveDiscount => {
                object(
                    value,
                    &["id", "expectedVersion", "reason"],
                    &["id", "expectedVersion", "reason"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let reason = reason(&text(value, "reason")?)?;
                (
                    PosCommandInput::SaleApproveDiscount(SaleApproveDiscountInput {
                        id: id.clone(),
                        expected_version,
                        reason: reason.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("reason", json_string(&reason)),
                    ]),
                )
            }
            PosOperation::ExceptionAttachProvider => {
                // TS pos-core.ts:1521 zod shape; the provider-kind match
                // against the stored job stays in the application handler.
                object(
                    value,
                    &["id", "providerId", "accountingDate", "reason"],
                    &["id", "providerId", "accountingDate", "reason"],
                )?;
                let id = text(value, "id")?;
                let provider_id = text(value, "providerId")?;
                let provider_tail = ["re_", "pyr_", "cs_"]
                    .iter()
                    .find_map(|prefix| provider_id.strip_prefix(prefix))
                    .filter(|tail| {
                        !tail.is_empty()
                            && tail
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    });
                if provider_tail.is_none() {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the provider reference.",
                    ));
                }
                let accounting_date = text(value, "accountingDate")?;
                if !valid_stripe_accounting_date(&accounting_date) {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the accounting date.",
                    ));
                }
                let reason = reason(&text(value, "reason")?)?;
                (
                    PosCommandInput::ExceptionAttachProvider(ExceptionAttachProviderInput {
                        id: id.clone(),
                        provider_id: provider_id.clone(),
                        accounting_date: accounting_date.clone(),
                        reason: reason.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("providerId", json_string(&provider_id)),
                        ("accountingDate", json_string(&accounting_date)),
                        ("reason", json_string(&reason)),
                    ]),
                )
            }
            PosOperation::ExceptionRetry => {
                // TS pos-core.ts:1546 zod shape. The email correction gates
                // stay in the application handler against the stored facts.
                object(
                    value,
                    &[
                        "id",
                        "accountingDate",
                        "reason",
                        "refundInstructionsEmail",
                        "expectedRefundVersion",
                    ],
                    &["id", "accountingDate", "reason"],
                )?;
                let id = text(value, "id")?;
                let accounting_date = text(value, "accountingDate")?;
                if !valid_stripe_accounting_date(&accounting_date) {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the accounting date.",
                    ));
                }
                let reason = reason(&text(value, "reason")?)?;
                let refund_instructions_email = match value.get("refundInstructionsEmail") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(email) => {
                        let email = email.as_str().ok_or_else(|| {
                            request_invalid(
                                "POS_COMMAND_INVALID",
                                "Review the refund instruction email.",
                            )
                        })?;
                        if email.chars().count() > 254 || !valid_email(email) {
                            return Err(request_invalid(
                                "POS_COMMAND_INVALID",
                                "Review the refund instruction email.",
                            ));
                        }
                        Some(email.to_owned())
                    }
                };
                let expected_refund_version = match value.get("expectedRefundVersion") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(_) => Some(version(integer(value, "expectedRefundVersion")?)?),
                };
                let mut pairs = vec![
                    ("id", json_string(&id)),
                    ("accountingDate", json_string(&accounting_date)),
                    ("reason", json_string(&reason)),
                ];
                if let Some(email) = &refund_instructions_email {
                    pairs.push(("refundInstructionsEmail", json_string(email)));
                }
                if let Some(expected) = expected_refund_version {
                    pairs.push(("expectedRefundVersion", expected.to_string()));
                }
                (
                    PosCommandInput::ExceptionRetry(ExceptionRetryInput {
                        id,
                        accounting_date,
                        reason,
                        refund_instructions_email,
                        expected_refund_version,
                    }),
                    canonical(&pairs),
                )
            }
            PosOperation::SettlementRefresh => {
                // TS pos-core.ts:1463 zod shape. The branch gate runs
                // first in the retained order; parsing stays strict here.
                object(
                    value,
                    &["expectedVersion", "accountingDate", "reason"],
                    &["expectedVersion", "accountingDate", "reason"],
                )?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let accounting_date = text(value, "accountingDate")?;
                if !valid_stripe_accounting_date(&accounting_date) {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the accounting date.",
                    ));
                }
                let reason = reason(&text(value, "reason")?)?;
                (
                    PosCommandInput::SettlementRefresh(SettlementRefreshInput {
                        expected_version,
                        accounting_date: accounting_date.clone(),
                        reason: reason.clone(),
                    }),
                    canonical(&[
                        ("expectedVersion", expected_version.to_string()),
                        ("accountingDate", json_string(&accounting_date)),
                        ("reason", json_string(&reason)),
                    ]),
                )
            }
            PosOperation::SettlementMapExternal => {
                // TS pos-core.ts:1477 `base.extend({journalId, reason})`.
                object(
                    value,
                    &["id", "expectedVersion", "journalId", "reason"],
                    &["id", "expectedVersion", "journalId", "reason"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let journal_id = text(value, "journalId")?;
                let reason = reason(&text(value, "reason")?)?;
                (
                    PosCommandInput::SettlementMapExternal(SettlementMapExternalInput {
                        id: id.clone(),
                        expected_version,
                        journal_id: journal_id.clone(),
                        reason: reason.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("journalId", json_string(&journal_id)),
                        ("reason", json_string(&reason)),
                    ]),
                )
            }
            PosOperation::SettlementMatch => {
                // TS pos-core.ts:1501 `base.extend({bankTransactionId,
                // bankVersion, reason})`.
                object(
                    value,
                    &[
                        "id",
                        "expectedVersion",
                        "bankTransactionId",
                        "bankVersion",
                        "reason",
                    ],
                    &[
                        "id",
                        "expectedVersion",
                        "bankTransactionId",
                        "bankVersion",
                        "reason",
                    ],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let bank_transaction_id = text(value, "bankTransactionId")?;
                let bank_version = version(integer(value, "bankVersion")?)?;
                let reason = reason(&text(value, "reason")?)?;
                (
                    PosCommandInput::SettlementMatch(SettlementMatchInput {
                        id: id.clone(),
                        expected_version,
                        bank_transaction_id: bank_transaction_id.clone(),
                        bank_version,
                        reason: reason.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("bankTransactionId", json_string(&bank_transaction_id)),
                        ("bankVersion", bank_version.to_string()),
                        ("reason", json_string(&reason)),
                    ]),
                )
            }
            PosOperation::RoomChargeReversalRequest => {
                // TS pos-core.ts:1171 `base.extend({...}).strict()`.
                object(
                    value,
                    &[
                        "id",
                        "expectedVersion",
                        "propertyId",
                        "expectedPropertyVersion",
                        "reason",
                        "restockLineIds",
                    ],
                    &[
                        "id",
                        "expectedVersion",
                        "propertyId",
                        "expectedPropertyVersion",
                        "reason",
                    ],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let property_id = text(value, "propertyId")?;
                let expected_property_version =
                    version(integer(value, "expectedPropertyVersion")?)?;
                let reason = reason(&text(value, "reason")?)?;
                let restock_line_ids = restock_line_ids(value)?;
                (
                    PosCommandInput::RoomChargeReversalRequest(RoomChargeReversalRequestInput {
                        id: id.clone(),
                        expected_version,
                        property_id: property_id.clone(),
                        expected_property_version,
                        reason: reason.clone(),
                        restock_line_ids: restock_line_ids.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("propertyId", json_string(&property_id)),
                        (
                            "expectedPropertyVersion",
                            expected_property_version.to_string(),
                        ),
                        ("reason", json_string(&reason)),
                        ("restockLineIds", restock_canonical(&restock_line_ids)),
                    ]),
                )
            }
            PosOperation::RoomChargeReversalApprovePos
            | PosOperation::RoomChargeReversalRejectPos
            | PosOperation::RoomChargeReversalApprovePms
            | PosOperation::RoomChargeReversalRejectPms => {
                // TS pos-core.ts:1191 `base.extend({reason}).strict()`.
                object(
                    value,
                    &["id", "expectedVersion", "reason"],
                    &["id", "expectedVersion", "reason"],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let reason = reason(&text(value, "reason")?)?;
                (
                    PosCommandInput::RoomChargeReversalReview(RoomChargeReversalReviewInput {
                        id: id.clone(),
                        expected_version,
                        reason: reason.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("reason", json_string(&reason)),
                    ]),
                )
            }
            PosOperation::SaleChargeToRoom => {
                // TS pos-core.ts:1383 `base.extend({...})`.
                object(
                    value,
                    &[
                        "id",
                        "expectedVersion",
                        "propertyId",
                        "stayId",
                        "expectedPropertyVersion",
                    ],
                    &[
                        "id",
                        "expectedVersion",
                        "propertyId",
                        "stayId",
                        "expectedPropertyVersion",
                    ],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let property_id = text(value, "propertyId")?;
                let stay_id = text(value, "stayId")?;
                let expected_property_version =
                    version(integer(value, "expectedPropertyVersion")?)?;
                (
                    PosCommandInput::SaleChargeToRoom(SaleChargeToRoomInput {
                        id: id.clone(),
                        expected_version,
                        property_id: property_id.clone(),
                        stay_id: stay_id.clone(),
                        expected_property_version,
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("propertyId", json_string(&property_id)),
                        ("stayId", json_string(&stay_id)),
                        (
                            "expectedPropertyVersion",
                            expected_property_version.to_string(),
                        ),
                    ]),
                )
            }
            PosOperation::SaleReverseRoomCharge => {
                // TS pos-core.ts:1338 `base.extend({...})` (the rewritten
                // approve_pms input carries the same fields).
                object(
                    value,
                    &[
                        "id",
                        "expectedVersion",
                        "propertyId",
                        "expectedPropertyVersion",
                        "reason",
                        "restockLineIds",
                    ],
                    &[
                        "id",
                        "expectedVersion",
                        "propertyId",
                        "expectedPropertyVersion",
                        "reason",
                    ],
                )?;
                let id = text(value, "id")?;
                let expected_version = version(integer(value, "expectedVersion")?)?;
                let property_id = text(value, "propertyId")?;
                let expected_property_version =
                    version(integer(value, "expectedPropertyVersion")?)?;
                let reason = reason(&text(value, "reason")?)?;
                let restock_line_ids = restock_line_ids(value)?;
                (
                    PosCommandInput::SaleReverseRoomCharge(SaleReverseRoomChargeInput {
                        id: id.clone(),
                        expected_version,
                        property_id: property_id.clone(),
                        expected_property_version,
                        reason: reason.clone(),
                        restock_line_ids: restock_line_ids.clone(),
                    }),
                    canonical(&[
                        ("id", json_string(&id)),
                        ("expectedVersion", expected_version.to_string()),
                        ("propertyId", json_string(&property_id)),
                        (
                            "expectedPropertyVersion",
                            expected_property_version.to_string(),
                        ),
                        ("reason", json_string(&reason)),
                        ("restockLineIds", restock_canonical(&restock_line_ids)),
                    ]),
                )
            }
            PosOperation::CustomerCreate => {
                // TS pos-daily.ts:187 zod shape (name trimmed 1..200, phone
                // trimmed max 50, email untrimmed union, nullable address).
                object(value, &["name", "phone", "email", "address"], &["name"])?;
                let name = bounded_trimmed(
                    value,
                    "name",
                    200,
                    "POS_COMMAND_INVALID",
                    "Review the customer details.",
                )?;
                if name.is_empty() {
                    return Err(request_invalid(
                        "POS_COMMAND_INVALID",
                        "Review the customer details.",
                    ));
                }
                let phone = optional_bounded_trimmed(
                    value,
                    "phone",
                    50,
                    "POS_COMMAND_INVALID",
                    "Review the customer details.",
                )?;
                let email = match value.get("email") {
                    None => String::new(),
                    Some(raw) => {
                        let raw = raw.as_str().ok_or_else(|| {
                            request_invalid(
                                "POS_COMMAND_INVALID",
                                "Review the customer details.",
                            )
                        })?;
                        if !raw.is_empty() && !valid_email(raw) {
                            return Err(request_invalid(
                                "POS_COMMAND_INVALID",
                                "Review the customer details.",
                            ));
                        }
                        raw.to_owned()
                    }
                };
                let address = match value.get("address") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(raw) => {
                        object(
                            raw,
                            &["line1", "line2", "city", "region", "postalCode", "countryCode"],
                            &["line1", "city", "postalCode"],
                        )?;
                        let country_code = match raw.get("countryCode") {
                            None => "TH".to_owned(),
                            Some(value) if value.as_str() == Some("TH") => "TH".to_owned(),
                            Some(_) => {
                                return Err(request_invalid(
                                    "POS_COMMAND_INVALID",
                                    "Review the customer address.",
                                ))
                            }
                        };
                        Some(PosCustomerAddressInput {
                            line1: bounded_trimmed(raw, "line1", 200, "POS_COMMAND_INVALID", "Review the customer address.")?,
                            line2: optional_bounded_trimmed(raw, "line2", 200, "POS_COMMAND_INVALID", "Review the customer address.")?,
                            city: bounded_trimmed(raw, "city", 100, "POS_COMMAND_INVALID", "Review the customer address.")?,
                            region: optional_bounded_trimmed(raw, "region", 100, "POS_COMMAND_INVALID", "Review the customer address.")?,
                            postal_code: bounded_trimmed(raw, "postalCode", 30, "POS_COMMAND_INVALID", "Review the customer address.")?,
                            country_code,
                        })
                    }
                };
                let input = CustomerCreateInput {
                    name,
                    phone,
                    email,
                    address,
                };
                let canonical_input = canonical(&[
                    ("name", json_string(&input.name)),
                    ("phone", json_string(&input.phone)),
                    ("email", json_string(&input.email)),
                    (
                        "address",
                        input
                            .address
                            .as_ref()
                            .map_or_else(|| "null".into(), |a| a.to_json()),
                    ),
                ]);
                (PosCommandInput::CustomerCreate(input), canonical_input)
            }
            PosOperation::SettingsBootstrap => {
                // TS pos-core.ts:1059 strict zod shape; ids are untrimmed
                // min(1) strings, registerName is trimmed 1..200.
                object(
                    value,
                    &["registerId", "warehouseId", "bankAccountId", "mode", "registerName"],
                    &[],
                )?;
                let optional_id = |name: &str| -> Result<Option<String>, BusinessError> {
                    match value.get(name) {
                        None => Ok(None),
                        Some(_) => text(value, name).map(Some),
                    }
                };
                let register_id = optional_id("registerId")?;
                let warehouse_id = optional_id("warehouseId")?;
                let bank_account_id = optional_id("bankAccountId")?;
                let mode = match value.get("mode") {
                    None => "retail".to_owned(),
                    Some(value) => match value.as_str() {
                        Some(mode @ ("retail" | "restaurant")) => mode.to_owned(),
                        _ => {
                            return Err(request_invalid(
                                "POS_COMMAND_INVALID",
                                "Review the retail setup choices.",
                            ))
                        }
                    },
                };
                let register_name = match value.get("registerName") {
                    None => None,
                    Some(_) => {
                        let name = bounded_trimmed(
                            value,
                            "registerName",
                            200,
                            "POS_COMMAND_INVALID",
                            "Review the retail setup choices.",
                        )?;
                        if name.is_empty() {
                            return Err(request_invalid(
                                "POS_COMMAND_INVALID",
                                "Review the retail setup choices.",
                            ));
                        }
                        Some(name)
                    }
                };
                let input = SettingsBootstrapInput {
                    register_id,
                    warehouse_id,
                    bank_account_id,
                    mode,
                    register_name,
                };
                let canonical_input = canonical(&[
                    ("registerId", optional_json(input.register_id.as_deref())),
                    ("warehouseId", optional_json(input.warehouse_id.as_deref())),
                    ("bankAccountId", optional_json(input.bank_account_id.as_deref())),
                    ("mode", json_string(&input.mode)),
                    ("registerName", optional_json(input.register_name.as_deref())),
                ]);
                (PosCommandInput::SettingsBootstrap(input), canonical_input)
            }
        };
        Ok(Self {
            key,
            operation,
            input,
            canonical_input,
            stripe_completion: None,
        })
    }
    pub fn receipt_identity(&self, actor: &PosActor) -> String {
        let branch = actor
            .branch_id
            .as_ref()
            .map_or_else(|| "null".to_owned(), |value| json_string(value.as_str()));
        format!(
            "{{\"user\":{},\"assignment\":{},\"company\":{},\"branch\":{},\"operation\":{},\"input\":{}}}",
            json_string(actor.user_id.as_str()),
            json_string(actor.assignment_id.as_str()),
            json_string(actor.company_id.as_str()),
            branch,
            json_string(self.operation()),
            self.canonical_input,
        )
    }
}

pub fn parse_receipt_result(value: &str) -> Result<PosResult, BusinessError> {
    if value.chars().count() > 4_096 {
        return Err(source_invalid());
    }
    let parsed: serde_json::Value = serde_json::from_str(value).map_err(|_| source_invalid())?;
    let object = parsed.as_object().ok_or_else(source_invalid)?;
    let text = |name: &str| -> Result<String, BusinessError> {
        object
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .map(str::to_owned)
            .ok_or_else(source_invalid)
    };
    let id = text("id")?;
    let version = object
        .get("version")
        .map(|value| {
            value
                .as_i64()
                .filter(|v| *v >= 1 && *v <= 9_007_199_254_740_991)
                .ok_or_else(source_invalid)
        })
        .transpose()?;
    let exact = |extra: &[&str]| {
        object.len() == 1 + usize::from(version.is_some()) + extra.len()
            && object
                .keys()
                .all(|key| key == "id" || key == "version" || extra.contains(&key.as_str()))
    };
    let acknowledgement = if object.contains_key("queued") {
        if !exact(&["queued", "operation"])
            || object.get("queued").and_then(serde_json::Value::as_bool) != Some(true)
        {
            return Err(source_invalid());
        }
        let operation = text("operation")?;
        if ![
            "connection.create",
            "connection.refresh",
            "payment.retry",
            "payment.cancel",
            "settlement.refresh",
        ]
        .contains(&operation.as_str())
        {
            return Err(source_invalid());
        }
        Some(PosAcknowledgement::ProviderQueued { operation })
    } else {
        match object.get("state").and_then(serde_json::Value::as_str) {
            Some("prepared") if exact(&["state"]) && version.is_some() => {
                Some(PosAcknowledgement::Prepared)
            }
            Some("approved") if exact(&["state"]) && version.is_some() => {
                Some(PosAcknowledgement::AccountingApproved)
            }
            Some("succeeded")
                if exact(&["state", "saleId", "bankTransactionId"]) && version.is_some() =>
            {
                Some(PosAcknowledgement::TransferVerified {
                    sale_id: text("saleId")?,
                    bank_transaction_id: text("bankTransactionId")?,
                })
            }
            Some("cancelled") if exact(&["state", "saleId"]) && version.is_some() => {
                Some(PosAcknowledgement::TransferCancelled {
                    sale_id: text("saleId")?,
                })
            }
            Some(state @ ("queued" | "preparing" | "ready" | "delivered" | "cancelled"))
                if exact(&["state"]) && version.is_some() =>
            {
                Some(PosAcknowledgement::KitchenTransition {
                    state: state.to_owned(),
                })
            }
            Some("completed")
                if object.get("tender").and_then(serde_json::Value::as_str)
                    == Some("room_charge")
                    && exact(&[
                        "state",
                        "tender",
                        "propertyId",
                        "stayId",
                        "guestAccountEntryId",
                    ])
                    && version.is_none() =>
            {
                Some(PosAcknowledgement::RoomChargeCharged {
                    property_id: text("propertyId")?,
                    stay_id: text("stayId")?,
                    guest_account_entry_id: text("guestAccountEntryId")?,
                })
            }
            Some("requested") if exact(&["saleId", "state"]) && version.is_some() => {
                Some(PosAcknowledgement::RoomChargeRequested {
                    sale_id: text("saleId")?,
                })
            }
            Some(state @ ("pos_approved" | "rejected"))
                if exact(&["saleId", "state"]) && version.is_some() =>
            {
                Some(PosAcknowledgement::RoomChargeReviewed {
                    sale_id: text("saleId")?,
                    state: state.to_owned(),
                })
            }
            Some("room_charge_reversed")
                if exact(&[
                    "saleId",
                    "state",
                    "reversalEntryId",
                    "restoredCostMinor",
                    "wastedCostMinor",
                ]) && version.is_none() =>
            {
                let amount = |name: &str| -> Result<i64, BusinessError> {
                    object
                        .get(name)
                        .and_then(serde_json::Value::as_i64)
                        .filter(|value| (0..=9_007_199_254_740_991).contains(value))
                        .ok_or_else(source_invalid)
                };
                Some(PosAcknowledgement::RoomChargeReversed {
                    sale_id: text("saleId")?,
                    reversal_entry_id: text("reversalEntryId")?,
                    restored_cost_minor: amount("restoredCostMinor")?,
                    wasted_cost_minor: amount("wastedCostMinor")?,
                })
            }
            Some("completed") if exact(&["state", "invoiceId"]) && version.is_some() => {
                Some(PosAcknowledgement::SaleCompleted {
                    invoice_id: if object["invoiceId"].is_null() {
                        None
                    } else {
                        Some(text("invoiceId")?)
                    },
                })
            }
            None if !object.contains_key("state") && exact(&["saleId"]) && version.is_some() => {
                Some(PosAcknowledgement::PaymentCreated {
                    sale_id: text("saleId")?,
                })
            }
            None if !object.contains_key("state") && exact(&["imageId"]) && version.is_none() => {
                Some(PosAcknowledgement::CatalogImage {
                    image_id: text("imageId")?,
                })
            }
            None if !object.contains_key("state") && exact(&["name"]) && version.is_none() => {
                let name = object
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                    .ok_or_else(source_invalid)?;
                Some(PosAcknowledgement::CustomerCreated {
                    name: name.to_owned(),
                })
            }
            None
                if !object.contains_key("state")
                    && exact(&[
                        "mode",
                        "registerId",
                        "registerName",
                        "warehouseId",
                        "bankAccountId",
                        "registerReused",
                        "accountsCreated",
                    ])
                    && version.is_none() =>
            {
                let mode = text("mode")?;
                if !["retail", "restaurant"].contains(&mode.as_str()) {
                    return Err(source_invalid());
                }
                let register_name = object
                    .get("registerName")
                    .and_then(serde_json::Value::as_str)
                    .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                    .ok_or_else(source_invalid)?;
                let rows = object
                    .get("accountsCreated")
                    .and_then(serde_json::Value::as_array)
                    .filter(|rows| rows.len() <= BOOTSTRAP_ACCOUNT_SPECS.len())
                    .ok_or_else(source_invalid)?;
                let mut accounts_created = Vec::with_capacity(rows.len());
                for row in rows {
                    let item = row.as_object().ok_or_else(source_invalid)?;
                    if item.len() != 4
                        || !item
                            .keys()
                            .all(|key| ["id", "code", "name", "category"].contains(&key.as_str()))
                    {
                        return Err(source_invalid());
                    }
                    let field = |name: &str| -> Result<String, BusinessError> {
                        item.get(name)
                            .and_then(serde_json::Value::as_str)
                            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                            .map(str::to_owned)
                            .ok_or_else(source_invalid)
                    };
                    accounts_created.push(PosBootstrapAccount {
                        id: field("id")?,
                        code: field("code")?,
                        name: field("name")?,
                        category: field("category")?,
                    });
                }
                Some(PosAcknowledgement::SettingsBootstrapped {
                    mode,
                    register_id: text("registerId")?,
                    register_name: register_name.to_owned(),
                    warehouse_id: text("warehouseId")?,
                    bank_account_id: text("bankAccountId")?,
                    register_reused: object
                        .get("registerReused")
                        .and_then(serde_json::Value::as_bool)
                        .ok_or_else(source_invalid)?,
                    accounts_created,
                })
            }
            None if !object.contains_key("state") && exact(&[]) => None,
            _ => return Err(source_invalid()),
        }
    };
    Ok(PosResult {
        id,
        version,
        acknowledgement,
    })
}

#[derive(Clone, Debug)]
pub struct PosLineOptionsUpdate {
    pub line_id: String,
    pub sale_id: String,
    pub fulfillment_id: String,
    pub product_id: String,
    pub name: String,
    pub kind: String,
    pub station: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub tax_inclusive: bool,
    pub discount_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub modifiers_json: String,
    pub recipe_json: String,
    pub note: String,
}

/// POS-owned intent captured only by sale.complete. Composition persists the
/// immutable document after the exact Finance effects on this same unit.
#[derive(Clone, Debug)]
pub struct PosSaleDocumentRequest {
    pub company_id: CompanyId,
    pub branch_id: RecordId,
    pub sale_id: String,
    pub invoice_id: String,
    pub party_id: Option<String>,
    pub currency: String,
    pub business_date: String,
    pub invoice_date: String,
    pub subtotal_minor: i64,
    pub discount_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub now: TimestampMillis,
}
fn receipt_source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_RECEIPT_SOURCE_INVALID",
        "The immutable receipt source could not be verified.",
    )
}
/// Public receipt values are copied from scoped owner rows, never from live
/// catalogue/organization masters or a caller-provided receipt document.
pub fn build_pos_sale_document(
    request: &PosSaleDocumentRequest,
    sale: serde_json::Value,
    lines: Vec<serde_json::Value>,
    payments: Vec<serde_json::Value>,
    customer: Option<serde_json::Value>,
) -> Result<serde_json::Value, BusinessError> {
    use serde_json::{Value, json};
    const SAFE: i64 = 9_007_199_254_740_991;
    let number = |row: &Value, key: &str| {
        row.get(key)
            .and_then(Value::as_i64)
            .filter(|n| (0..=SAFE).contains(n))
            .ok_or_else(receipt_source_invalid)
    };
    if sale["id"] != request.sale_id
        || sale["company_id"] != request.company_id.as_str()
        || sale["branch_id"] != request.branch_id.as_str()
        || sale["state"] != "completed"
        || sale["invoice_id"] != request.invoice_id
        || sale["currency"] != request.currency
        || sale["business_date"] != request.business_date
        || sale["party_id"].as_str() != request.party_id.as_deref()
    {
        return Err(receipt_source_invalid());
    }
    for (key, expected) in [
        ("subtotal_minor", request.subtotal_minor),
        ("discount_minor", request.discount_minor),
        ("tax_minor", request.tax_minor),
        ("total_minor", request.total_minor),
    ] {
        if number(&sale, key)? != expected {
            return Err(receipt_source_invalid());
        }
    }
    if request.subtotal_minor.checked_add(request.tax_minor) != Some(request.total_minor)
        || lines.len() > 201
        || payments.len() > 100
    {
        return Err(receipt_source_invalid());
    }
    let issuer: Value = serde_json::from_str(
        sale["issuer_json"]
            .as_str()
            .ok_or_else(receipt_source_invalid)?,
    )
    .map_err(|_| receipt_source_invalid())?;
    if !issuer.is_object()
        || ["companyName", "registerName"]
            .iter()
            .any(|k| issuer[*k].as_str().is_none_or(|s| s.trim().is_empty()))
    {
        return Err(receipt_source_invalid());
    }
    let select = |row: &Value, keys: &[&str]| -> Value {
        Value::Object(
            keys.iter()
                .filter_map(|key| row.get(*key).map(|v| ((*key).to_owned(), v.clone())))
                .collect(),
        )
    };
    let issuer = select(
        &issuer,
        &[
            "companyName",
            "registerName",
            "companyId",
            "branchName",
            "address",
            "phone",
            "taxRegistration",
        ],
    );
    let customer = match (request.party_id.as_deref(), customer) {
        (None, None) => None,
        (Some(id), Some(row))
            if row["id"] == id
                && row["company_id"] == request.company_id.as_str()
                && row["name"].as_str().is_some_and(|n| !n.trim().is_empty()) =>
        {
            Some(select(
                &row,
                &[
                    "id",
                    "name",
                    "phone",
                    "notification_email",
                    "address_json",
                    "tax_registration",
                ],
            ))
        }
        _ => return Err(receipt_source_invalid()),
    };
    let mut frozen_lines = Vec::new();
    let mut subtotal = 0_i64;
    let mut tax = 0_i64;
    for line in lines {
        if line["sale_id"] != request.sale_id
            || line["id"].as_str().is_none()
            || line["name"].as_str().is_none()
            || number(&line, "quantity_milli")? == 0
        {
            return Err(receipt_source_invalid());
        }
        subtotal = subtotal
            .checked_add(number(&line, "subtotal_minor")?)
            .ok_or_else(receipt_source_invalid)?;
        tax = tax
            .checked_add(number(&line, "tax_minor")?)
            .ok_or_else(receipt_source_invalid)?;
        let options: Value = serde_json::from_str(
            line["modifiers_json"]
                .as_str()
                .ok_or_else(receipt_source_invalid)?,
        )
        .map_err(|_| receipt_source_invalid())?;
        let choices = options
            .as_array()
            .filter(|v| v.len() <= 100)
            .ok_or_else(receipt_source_invalid)?;
        let choices = choices
            .iter()
            .map(|choice| {
                if !choice.is_object()
                    || choice["id"].as_str().is_none()
                    || choice["name"].as_str().is_none()
                    || choice
                        .get("quantity")
                        .is_some_and(|v| v.as_i64().is_none_or(|n| !(1..=99).contains(&n)))
                    || choice
                        .get("priceMinor")
                        .and_then(Value::as_i64)
                        .is_none_or(|n| !(0..=SAFE).contains(&n))
                {
                    return Err(receipt_source_invalid());
                }
                Ok(select(
                    choice,
                    &[
                        "id",
                        "name",
                        "priceMinor",
                        "quantity",
                        "groupId",
                        "groupName",
                    ],
                ))
            })
            .collect::<Result<Vec<_>, BusinessError>>()?;
        let mut row = select(
            &line,
            &[
                "id",
                "sale_id",
                "product_id",
                "name",
                "quantity_milli",
                "price_minor",
                "tax_bps",
                "tax_inclusive",
                "discount_minor",
                "bill_discount_minor",
                "subtotal_minor",
                "tax_minor",
                "note",
            ],
        );
        row.as_object_mut()
            .ok_or_else(receipt_source_invalid)?
            .insert(
                "modifiers_json".into(),
                json!(serde_json::to_string(&choices).map_err(|_| receipt_source_invalid())?),
            );
        frozen_lines.push(row);
    }
    if subtotal != request.subtotal_minor || tax != request.tax_minor {
        return Err(receipt_source_invalid());
    }
    let mut paid = 0_i64;
    let mut frozen_payments = Vec::new();
    for payment in payments {
        if payment["sale_id"] != request.sale_id
            || payment["state"] != "succeeded"
            || payment["id"].as_str().is_none()
            || !matches!(
                payment["method"].as_str(),
                Some("cash" | "transfer" | "edc" | "stripe_card" | "stripe_promptpay")
            )
        {
            return Err(receipt_source_invalid());
        }
        let amount = number(&payment, "amount_minor")?;
        let returned = number(&payment, "refunded_minor")?;
        if returned > amount
            || payment["method"] == "cash" && number(&payment, "tendered_minor")? < amount
        {
            return Err(receipt_source_invalid());
        }
        paid = paid
            .checked_add(amount - returned)
            .ok_or_else(receipt_source_invalid)?;
        frozen_payments.push(select(
            &payment,
            &[
                "id",
                "sale_id",
                "method",
                "amount_minor",
                "tendered_minor",
                "reference",
                "refunded_minor",
            ],
        ));
    }
    if paid < request.total_minor {
        return Err(receipt_source_invalid());
    }
    let snapshot = json!({"schema":1,"saleId":request.sale_id,"number":sale["number"],"currency":request.currency,"businessDate":request.business_date,"issuer":issuer,"customer":customer,"lines":frozen_lines,"payments":frozen_payments,"subtotalMinor":request.subtotal_minor,"discountMinor":request.discount_minor,"taxMinor":request.tax_minor,"totalMinor":request.total_minor,"roomCharge":null});
    fn safe(value: &Value) -> bool {
        match value {
            Value::Number(n) => n
                .as_i64()
                .is_some_and(|n| (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&n)),
            Value::Array(rows) => rows.iter().all(safe),
            Value::Object(rows) => rows.values().all(safe),
            _ => true,
        }
    }
    if !safe(&snapshot) {
        return Err(receipt_source_invalid());
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> CommandKey {
        CommandKey::new("customer-bootstrap-01").unwrap()
    }
    fn customer_command(body: serde_json::Value) -> Result<PosCommand, BusinessError> {
        PosCommand::parse(PosOperation::CustomerCreate, key(), &body)
    }
    fn bootstrap_command(body: serde_json::Value) -> Result<PosCommand, BusinessError> {
        PosCommand::parse(PosOperation::SettingsBootstrap, key(), &body)
    }

    #[test]
    fn operations_parse_and_render() {
        assert_eq!(
            PosOperation::parse("customer.create"),
            Some(PosOperation::CustomerCreate)
        );
        assert_eq!(
            PosOperation::parse("settings.bootstrap"),
            Some(PosOperation::SettingsBootstrap)
        );
        assert_eq!(PosOperation::CustomerCreate.as_str(), "customer.create");
        assert_eq!(
            PosOperation::SettingsBootstrap.as_str(),
            "settings.bootstrap"
        );
    }

    #[test]
    fn customer_defaults_and_trims() {
        let command = customer_command(serde_json::json!({"name": "  Ann  "})).unwrap();
        let PosCommandInput::CustomerCreate(input) = &command.input else {
            panic!("customer input");
        };
        assert_eq!(input.name, "Ann");
        assert_eq!(input.phone, "");
        assert_eq!(input.email, "");
        assert_eq!(input.address, None);
    }

    #[test]
    fn customer_full_address_defaults_country() {
        let command = customer_command(serde_json::json!({
            "name": "Ann",
            "phone": " 081-234 ",
            "email": "ann@example.com",
            "address": {"line1": " 1 Rd ", "city": "Bangkok", "postalCode": "10110"}
        }))
        .unwrap();
        let PosCommandInput::CustomerCreate(input) = &command.input else {
            panic!("customer input");
        };
        assert_eq!(input.phone, "081-234");
        let address = input.address.as_ref().unwrap();
        assert_eq!(address.line1, "1 Rd");
        assert_eq!(address.line2, "");
        assert_eq!(address.region, "");
        assert_eq!(address.country_code, "TH");
        let parsed: serde_json::Value = serde_json::from_str(&address.to_json()).unwrap();
        assert_eq!(parsed["postalCode"], "10110");
        assert_eq!(parsed["countryCode"], "TH");
    }

    #[test]
    fn customer_rejects_bad_shapes() {
        for body in [
            serde_json::json!({}),
            serde_json::json!({"name": "   "}),
            serde_json::json!({"name": "x".repeat(201)}),
            serde_json::json!({"name": "Ann", "phone": "1".repeat(51)}),
            serde_json::json!({"name": "Ann", "email": "not-an-email"}),
            serde_json::json!({"name": "Ann", "email": " ann@example.com "}),
            serde_json::json!({"name": "Ann", "extra": 1}),
            serde_json::json!({"name": "Ann", "address": {"line1": "1", "postalCode": "10110"}}),
            serde_json::json!({"name": "Ann", "address": {"line1": "1", "city": "B", "postalCode": "1", "countryCode": "US"}}),
        ] {
            assert!(customer_command(body).is_err());
        }
        // Null address is the TS nullable default path.
        assert!(customer_command(serde_json::json!({"name": "Ann", "address": null})).is_ok());
    }

    #[test]
    fn bootstrap_defaults_and_choices() {
        let command = bootstrap_command(serde_json::json!({})).unwrap();
        let PosCommandInput::SettingsBootstrap(input) = &command.input else {
            panic!("bootstrap input");
        };
        assert_eq!(input.mode, "retail");
        assert_eq!(input.register_id, None);
        assert_eq!(input.warehouse_id, None);
        assert_eq!(input.bank_account_id, None);
        assert_eq!(input.register_name, None);
        let command = bootstrap_command(serde_json::json!({
            "mode": "restaurant",
            "registerName": "  Front  ",
            "warehouseId": "wh-1"
        }))
        .unwrap();
        let PosCommandInput::SettingsBootstrap(input) = &command.input else {
            panic!("bootstrap input");
        };
        assert_eq!(input.mode, "restaurant");
        assert_eq!(input.register_name.as_deref(), Some("Front"));
        assert_eq!(input.warehouse_id.as_deref(), Some("wh-1"));
    }

    #[test]
    fn bootstrap_rejects_bad_shapes() {
        for body in [
            serde_json::json!({"mode": "cafe"}),
            serde_json::json!({"registerName": "   "}),
            serde_json::json!({"registerId": ""}),
            serde_json::json!({"registerId": null}),
            serde_json::json!({"unknown": 1}),
        ] {
            assert!(bootstrap_command(body).is_err());
        }
    }

    #[test]
    fn customer_receipt_replay_and_acknowledgement() {
        let command = customer_command(serde_json::json!({"name": "Ann"})).unwrap();
        let result = parse_receipt_result(
            r#"{"id":"123e4567-e89b-42d3-a456-426614174000","name":"Ann"}"#,
        )
        .unwrap();
        assert!(result.acknowledges(&command));
        let wrong = parse_receipt_result(
            r#"{"id":"123e4567-e89b-42d3-a456-426614174000","name":"Bob"}"#,
        )
        .unwrap();
        assert!(!wrong.acknowledges(&command));
        let no_ack = PosResult::new("123e4567-e89b-42d3-a456-426614174000".into(), None);
        assert!(!no_ack.acknowledges(&command));
        assert!(parse_receipt_result(
            r#"{"id":"123e4567-e89b-42d3-a456-426614174000","name":"Ann","version":1}"#
        )
        .is_err());
    }

    #[test]
    fn bootstrap_receipt_replay_and_wire() {
        let command = bootstrap_command(serde_json::json!({})).unwrap();
        let result = PosResult::new("company-1".into(), None).acknowledged(
            PosAcknowledgement::SettingsBootstrapped {
                mode: "retail".into(),
                register_id: "123e4567-e89b-42d3-a456-426614174000".into(),
                register_name: "Main retail register".into(),
                warehouse_id: "wh-1".into(),
                bank_account_id: "bank-1".into(),
                register_reused: false,
                accounts_created: vec![PosBootstrapAccount {
                    id: "acc-1".into(),
                    code: "POS-BANK".into(),
                    name: "POS bank deposits".into(),
                    category: "asset".into(),
                }],
            },
        );
        let wire = result.to_wire();
        assert_eq!(wire["registerReused"], false);
        assert_eq!(wire["accountsCreated"][0]["code"], "POS-BANK");
        let replayed = parse_receipt_result(&wire.to_string()).unwrap();
        assert!(replayed.acknowledges(&command));
        let mut tampered = wire.clone();
        tampered["accountsCreated"][0]["extra"] = serde_json::json!(1);
        assert!(parse_receipt_result(&tampered.to_string()).is_err());
        let no_ack = PosResult::new("company-1".into(), None);
        assert!(!no_ack.acknowledges(&command));
    }

    fn setup_actor(permissions: &[&str]) -> PosActor {
        PosActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("co-1").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: AssignmentId::new("asg-1").unwrap(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: vec!["pos".to_owned()],
            expires_at: i64::MAX,
        }
    }
    fn setup_register() -> PosRegister {
        PosRegister {
            id: "reg-1".to_owned(),
            company_id: "co-1".to_owned(),
            branch_id: "br-1".to_owned(),
            warehouse_id: "wh-1".to_owned(),
            name: "Main retail register".to_owned(),
            mode: "restaurant".to_owned(),
            active: true,
            property_id: None,
        }
    }
    fn shift_open_command(key_text: &str) -> PosCommand {
        PosCommand::parse(
            PosOperation::ShiftOpen,
            CommandKey::new(key_text).unwrap(),
            &serde_json::json!({"registerId": "reg-1", "openingMinor": 0}),
        )
        .unwrap()
    }

    #[test]
    fn fresh_setup_producer_builds_bootstrap_for_existing_register() {
        let actor = setup_actor(&["pos.accounting.prepare", "pos.configure", "finance.write"]);
        let shift = shift_open_command("shift-open-0001");
        let produced = actor
            .fresh_setup_command(&shift, &setup_register(), TimestampMillis::new(1))
            .unwrap()
            .expect("producer must build a bootstrap command");
        assert_eq!(produced.operation, PosOperation::SettingsBootstrap);
        assert_eq!(produced.key.as_str(), "shift-open-0001-setup");
        let PosCommandInput::SettingsBootstrap(input) = &produced.input else {
            panic!("bootstrap input");
        };
        assert_eq!(input.mode, "restaurant");
        assert_eq!(input.register_id.as_deref(), Some("reg-1"));
        assert_eq!(input.warehouse_id.as_deref(), Some("wh-1"));
    }

    #[test]
    fn fresh_setup_producer_is_absent_without_matching_shift_and_register() {
        let actor = setup_actor(&["pos.accounting.prepare", "pos.configure", "finance.write"]);
        let shift = shift_open_command("shift-open-0001");
        let mut other_register = setup_register();
        other_register.id = "reg-2".to_owned();
        assert!(
            actor
                .fresh_setup_command(&shift, &other_register, TimestampMillis::new(1))
                .unwrap()
                .is_none()
        );
        let mut inactive = setup_register();
        inactive.active = false;
        assert!(
            actor
                .fresh_setup_command(&shift, &inactive, TimestampMillis::new(1))
                .unwrap()
                .is_none()
        );
        let bootstrap = bootstrap_command(serde_json::json!({})).unwrap();
        assert!(
            actor
                .fresh_setup_command(&bootstrap, &setup_register(), TimestampMillis::new(1))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn fresh_setup_producer_requires_bootstrap_duties() {
        let shift = shift_open_command("shift-open-0001");
        for permissions in [
            vec!["pos.sell"],
            vec!["pos.configure", "finance.write"],
            vec!["pos.accounting.prepare", "pos.configure"],
            vec!["pos.accounting.prepare", "finance.write"],
        ] {
            let actor = setup_actor(&permissions);
            assert!(
                actor
                    .fresh_setup_command(&shift, &setup_register(), TimestampMillis::new(1))
                    .is_err()
            );
        }
        let mut bad_mode = setup_register();
        bad_mode.mode = "cafe".to_owned();
        let actor = setup_actor(&["pos.accounting.prepare", "pos.configure", "finance.write"]);
        assert!(
            actor
                .fresh_setup_command(&shift, &bad_mode, TimestampMillis::new(1))
                .is_err()
        );
    }

    #[test]
    fn room_charge_requires_pms_but_selling_stays_open() {
        let actor = setup_actor(&["pos.sell"]);
        let now = TimestampMillis::new(1);
        let err = actor.require_room_charge(now, false).unwrap_err();
        assert_eq!(err.kind, FailureKind::Unavailable);
        assert_eq!(err.code, "POS_ROOM_CHARGE_UNAVAILABLE");
        assert!(actor.require_room_charge(now, true).is_ok());
        assert!(actor.require_sell(now).is_ok());
        let no_sell = setup_actor(&[]);
        let err = no_sell.require_room_charge(now, true).unwrap_err();
        assert_eq!(err.code, "POS_PERMISSION_REQUIRED");
    }

    #[test]
    fn fresh_setup_producer_key_stays_valid_for_long_shift_keys() {
        let actor = setup_actor(&["pos.accounting.prepare", "pos.configure", "finance.write"]);
        let long = format!("shift-{}", "x".repeat(180));
        let shift = PosCommand::parse(
            PosOperation::ShiftOpen,
            CommandKey::new(&long[..180.min(long.len())]).unwrap(),
            &serde_json::json!({"registerId": "reg-1", "openingMinor": 0}),
        )
        .unwrap();
        let produced = actor
            .fresh_setup_command(&shift, &setup_register(), TimestampMillis::new(1))
            .unwrap()
            .expect("producer must build a bootstrap command");
        assert!(produced.key.as_str().len() <= 180);
        assert!(produced.key.as_str().ends_with("-setup-xxxxxxxxxxxxxxxxxxxx"));
    }
}
