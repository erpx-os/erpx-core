//! Native POS register-session, bill, void and refund commands.
//!
//! The repository owns POS tables only. Finance journals, periods, parties,
//! Commerce/Inventory stock and PMS room-charge facts are explicit ports; no
//! cross-owner SQL is constructed here.
#![allow(clippy::too_many_arguments)]
use crate::domain::commands::{
    AccountingApproveInput, BOOTSTRAP_ACCOUNT_SPECS, BOOTSTRAP_COMMERCE_DEFAULTS, CashApproveInput,
    CatalogImageInput, CatalogSaveInput, CustomerCreateInput, PaymentCancelTransferInput,
    PaymentCreateInput, PaymentVerifyTransferInput, PosAcknowledgement, PosActor,
    PosBankTransaction, PosCashMovement, PosCatalogSnapshot, PosCommand, PosCommandInput,
    PosConsumptionPart, PosFulfillment, PosFulfillmentInsert, PosFulfillmentReturnFacts,
    PosFulfillmentSplitFacts, PosFulfillmentStock, PosInvoiceAllocation,
    PosInvoiceAllocationRequest, PosInvoiceLine, PosInvoiceRequest, PosJournalLine,
    PosJournalRequest, PosLine, PosLineDetail, PosLineDiscountRow, PosLineInsert,
    PosLineOptionsUpdate, PosLineSplitRow, PosOperation, PosPayment, PosPaymentInsert,
    PosPaymentRefundRow, PosReceipt, PosReceiptRequest, PosRefund, PosRefundDetail,
    PosRefundLineRow, PosRefundPaymentRequest, PosRegister, PosResult, PosReturnPart, PosSale,
    PosSaleMoneyRequest, PosSettings, PosSettledPayment, PosShift, PosStockRow, RefundApproveInput,
    RefundRejectInput, RefundRequestInput, RegisterSaveInput, SaleAddInput,
    SaleApproveDiscountInput, SaleCreateInput, SaleCustomerInput, SaleDiscountInput,
    SaleMergeInput, SaleMoveTableInput, SaleRemoveInput, SaleSplitInput, SaleUpdateLineInput,
    PosBootstrapAccount, PosBootstrapCommerceSettings, PosBootstrapWarehouse, SaleVersionInput,
    SettingsBootstrapInput, SettingsOperationsInput, SettingsSaveInput, SettingsSchedulesInput,
    ShiftCloseInput, ShiftOpenInput, ShiftReviewInput, StripePaymentActionInput, TableCreateInput,
    accounting_review_required, conflict, day_closed, idempotency_conflict, image_unavailable,
    independent_review, not_found, parse_receipt_result, period_closed, request_invalid,
    setup_required,
    source_invalid, valid_uuid, version_conflict,
};
use crate::domain::commands::{
    ExceptionAttachProviderInput, ExceptionRetryInput, KitchenInput, PosExceptionJob,
    PosFulfillmentReservation, PosKitchenFulfillment, PosPmsPropertyFacts, PosPmsSourceFacts,
    PosRefundPaymentFacts, PosRoomChargeApplyRequest, PosRoomChargeApplyResult,
    PosRoomChargeLineFacts, PosRoomChargeReversalRequestFacts, PosRoomChargeReverseRequest,
    PosRoomChargeReverseResult, PosSettlementFacts, PosStripeConnectionFacts,
    RoomChargeReversalRequestInput, RoomChargeReversalReviewInput, SaleChargeToRoomInput,
    SaleReverseRoomChargeInput, SettlementMapExternalInput, SettlementMatchInput,
    SettlementRefreshInput,
};
use crate::domain::commands::{PosCatalogProduct, PosSaleDocumentRequest};
use crate::domain::commands::{SaleGuestsInput, SettingsServicePolicyInput, StripeSaleCompletion};
use crate::domain::options::{apply_modifiers_to_recipe, select_modifiers_with_policy};
use crate::domain::service_policy::{
    PosRefundChargeBasis, PosSaleCharge, PosServiceChargeAmounts, PosServicePolicy,
    refund_service_charge,
};
use erpx_platform_shared_server::public::RecordId;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use std::future::Future;

pub type PosFuture<'a, T, E = BusinessError> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PosCommandRepository: Send {
    type Error: From<BusinessError> + Send;

    fn queue_stripe_connection<'a>(
        &'a mut self,
        actor: &'a PosActor,
        operation: PosOperation,
        legacy_job_id: Option<&'a str>,
        livemode: bool,
        now: TimestampMillis,
    ) -> PosFuture<'a, String, Self::Error> {
        let _ = (actor, operation, legacy_job_id, livemode, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn queue_stripe_action<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a StripePaymentActionInput,
        operation: PosOperation,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (actor, input, operation, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn queue_native_stripe_refund<'a>(
        &'a mut self,
        actor: &'a PosActor,
        refund_id: &'a str,
        refund_payment_id: &'a str,
        payment_id: &'a str,
        amount: i64,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (actor, refund_id, refund_payment_id, payment_id, amount, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn require_native_stripe_refund<'a>(
        &'a mut self,
        payment: &'a crate::domain::stripe::StripePaymentSnapshot,
        refund_payment_id: &'a str,
        provider_id: &'a str,
        amount: i64,
    ) -> PosFuture<'a, crate::domain::stripe::StripeRefundPaymentFacts, Self::Error> {
        let _ = (payment, refund_payment_id, provider_id, amount);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn settle_native_refund<'a>(
        &'a mut self,
        refund_payment_id: &'a str,
        finance_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (refund_payment_id, finance_id, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn require_native_stripe_paid<'a>(
        &'a mut self,
        payment: &'a crate::domain::stripe::StripePaymentSnapshot,
        session: &'a str,
        intent: &'a str,
        paid_at: i64,
    ) -> PosFuture<'a, crate::domain::stripe::StripePaidPaymentFacts, Self::Error> {
        let _ = (payment, session, intent, paid_at);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn native_stripe_enabled(&self) -> bool {
        false
    }
    fn native_stripe_connection<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, crate::domain::stripe::StripeConnectionSnapshot, Self::Error> {
        let _ = company;
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_STRIPE_NOT_CONFIGURED",
                "The native Stripe provider is not configured.",
            )
            .into())
        })
    }
    fn queue_stripe_checkout<'a>(
        &'a mut self,
        actor: &'a PosActor,
        sale: &'a PosSale,
        payment_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (actor, sale, payment_id, now);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_STRIPE_NOT_CONFIGURED",
                "The native Stripe checkout worker is not configured.",
            )
            .into())
        })
    }
    fn kitchen_fulfillment<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosKitchenFulfillment>, Self::Error> {
        let _ = (company, id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn fulfillment_reservations<'a>(
        &'a mut self,
        id: &'a str,
    ) -> PosFuture<'a, Vec<PosFulfillmentReservation>, Self::Error> {
        let _ = id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn transition_kitchen<'a>(
        &'a mut self,
        f: &'a PosKitchenFulfillment,
        state: &'a str,
        cost: i64,
        reserved: bool,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (f, state, cost, reserved);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn insert_kitchen_stock_move<'a>(
        &'a mut self,
        id: &'a str,
        f: &'a PosKitchenFulfillment,
        part: &'a PosConsumptionPart,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (id, f, part, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn digest<'a>(&'a mut self, value: &'a str) -> PosFuture<'a, String, Self::Error>;
    fn receipt<'a>(&'a mut self, key: &'a str) -> PosFuture<'a, Option<PosReceipt>, Self::Error>;
    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        company: &'a CompanyId,
        request_hash: &'a str,
        result_json: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn audit<'a>(
        &'a mut self,
        actor: &'a PosActor,
        operation: &'a str,
        record_id: &'a str,
        input: &'a str,
        result: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error>;
    fn new_id(&mut self) -> PosFuture<'_, String, Self::Error>;
    fn business_date<'a>(
        &'a mut self,
        company: &'a CompanyId,
        now: TimestampMillis,
    ) -> PosFuture<'a, String, Self::Error>;
    fn business_local_time<'a>(
        &'a mut self,
        company: &'a CompanyId,
        now: TimestampMillis,
    ) -> PosFuture<'a, crate::domain::schedule::PosMenuLocalTime, Self::Error> {
        let _ = (company, now);
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "POS_SCHEDULE_CLOCK_UNAVAILABLE",
                "The Company menu clock is unavailable.",
            )
            .into())
        })
    }
    fn save_schedule_profiles<'a>(
        &'a mut self,
        company: &'a CompanyId,
        input: &'a SettingsSchedulesInput,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (company, input);
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "POS_SCHEDULE_SETTINGS_UNAVAILABLE",
                "Menu schedule settings are unavailable.",
            )
            .into())
        })
    }
    fn save_service_policy<'a>(
        &'a mut self,
        company: &'a CompanyId,
        input: &'a SettingsServicePolicyInput,
        actor: &'a PosActor,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (company, input, actor);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_SERVICE_POLICY_UNAVAILABLE",
                "Company pricing policy is unavailable.",
            )
            .into())
        })
    }
    fn invoice_menu_lines<'a>(
        &'a mut self,
        sale_id: &'a str,
        revenue_account: &'a str,
    ) -> PosFuture<'a, Vec<PosInvoiceLine>, Self::Error> {
        let _ = (sale_id, revenue_account);
        Box::pin(async { Ok(Vec::new()) })
    }
    fn service_policy<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, PosServicePolicy, Self::Error> {
        let _ = company;
        Box::pin(async { Ok(PosServicePolicy::default()) })
    }
    fn sale_charge<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Option<PosSaleCharge>, Self::Error> {
        let _ = sale_id;
        Box::pin(async { Ok(None) })
    }
    fn set_sale_guests<'a>(
        &'a mut self,
        input: &'a SaleGuestsInput,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (input, now);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_GUESTS_UNAVAILABLE",
                "Guest count changes are unavailable.",
            )
            .into())
        })
    }
    fn refund_charge_basis<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Option<PosRefundChargeBasis>, Self::Error> {
        let _ = sale_id;
        Box::pin(async { Ok(None) })
    }
    fn save_refund_charge<'a>(
        &'a mut self,
        refund_id: &'a str,
        sale_id: &'a str,
        amounts: &'a PosServiceChargeAmounts,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (refund_id, sale_id, now);
        let positive = amounts.total_minor != 0;
        Box::pin(async move {
            if positive {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "POS_REFUND_CHARGE_UNAVAILABLE",
                    "The gratuity refund source is unavailable.",
                )
                .into())
            } else {
                Ok(())
            }
        })
    }
    fn refund_charge<'a>(
        &'a mut self,
        refund_id: &'a str,
    ) -> PosFuture<'a, Option<(PosServiceChargeAmounts, String)>, Self::Error> {
        let _ = refund_id;
        Box::pin(async { Ok(None) })
    }
    fn same_person<'a>(
        &'a mut self,
        company: &'a CompanyId,
        left: &'a str,
        right: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;

    fn settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, Option<PosSettings>, Self::Error>;
    /// Persist the operational settings policy at the exact read version.
    /// Queue a POS-owned immutable document for the post-Finance phase of this
    /// transaction. Adapters without native capture must fail closed.
    fn queue_sale_document<'a>(
        &'a mut self,
        _: &'a PosSaleDocumentRequest,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "POS_RECEIPT_CAPTURE_UNAVAILABLE",
                "Native receipt capture is unavailable.",
            )
            .into())
        })
    }
    fn save_catalog<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a CatalogSaveInput,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (actor, input);
        Box::pin(async {
            Err(BusinessError::invalid(
                "POS_SETUP_SOURCES_REQUIRED",
                "Native catalogue setup is unavailable.",
            )
            .into())
        })
    }
    /// Current catalog version for `catalog.image` (TS pos-core.ts:1279
    /// `readPosCatalog1` row lock). `None` means no catalog row exists.
    fn catalog_image_version<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
    ) -> PosFuture<'a, Option<i64>, Self::Error> {
        let _ = (company, product_id);
        Box::pin(async { Ok(None) })
    }
    /// TS `readPosRegisterCatalog1` branch membership (pos-core.ts:1283).
    fn catalog_in_branch<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        product_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (company, branch_id, product_id);
        Box::pin(async { Ok(false) })
    }
    /// TS `requirePosImageSource(actor, imageId, productId, commandKey)`
    /// (pos-image-source.ts:67-84): authorize the product image target and
    /// bind a draft set/link, or require an already bound File Source.
    /// Fail-closed until the composition files binding port is bound.
    fn require_catalog_image_source<'a>(
        &'a mut self,
        actor: &'a PosActor,
        product_id: &'a str,
        image_id: &'a str,
        command_key: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (actor, product_id, image_id, command_key);
        Box::pin(async {
            Err(image_unavailable("Product image has no current bound File Source.").into())
        })
    }
    /// TS `writePosCatalog1` (core_writeposcatalog1_271) guarded by the
    /// version read above: set `image_id` and bump the catalog version.
    fn set_catalog_image<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
        image_id: &'a str,
        expected_version: i64,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (company, product_id, image_id, expected_version);
        Box::pin(async { Ok(false) })
    }
    /// TS `readFinanceParties3` duplicate probe for `customer.create`
    /// (pos-daily.ts:188, finance_rd_pos_customer_by_contact): the matching
    /// active customer name, if any. Default fails closed.
    fn pos_customer_duplicate_name<'a>(
        &'a mut self,
        company: &'a CompanyId,
        name: &'a str,
        phone_digits: &'a str,
        email: &'a str,
    ) -> PosFuture<'a, Option<String>, Self::Error> {
        let _ = (company, name, phone_digits, email);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// TS `writeFinanceParties1` (pos-daily.ts:194, finance_pos_party):
    /// insert the POS-created Finance customer party. Default fails closed.
    #[allow(clippy::too_many_arguments)]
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
        let _ = (
            customer_id, company, code, name, currency, phone, email, address_json, now,
        );
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// `settings.bootstrap` source reads/writes (TS pos-core.ts:1058-1163).
    /// Every default fails closed until composition binds the PG repository.
    fn bootstrap_company_exists<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = company;
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn bootstrap_settings_exists<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = company;
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn bootstrap_registers<'a>(
        &'a mut self,
        company: &'a CompanyId,
        mode: &'a str,
    ) -> PosFuture<'a, Vec<PosRegister>, Self::Error> {
        let _ = (company, mode);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn bootstrap_commerce_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, Option<PosBootstrapCommerceSettings>, Self::Error> {
        let _ = company;
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn bootstrap_chart_currency<'a>(
        &'a mut self,
        chart_id: &'a str,
        company: &'a CompanyId,
    ) -> PosFuture<'a, Option<String>, Self::Error> {
        let _ = (chart_id, company);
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
        let _ = (account_id, company, chart_id, category, currency);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn bootstrap_warehouse_in_branch<'a>(
        &'a mut self,
        warehouse_id: &'a str,
        company: &'a CompanyId,
        branch_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (warehouse_id, company, branch_id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn bootstrap_warehouses<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, Vec<PosBootstrapWarehouse>, Self::Error> {
        let _ = company;
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn bootstrap_bank_accounts<'a>(
        &'a mut self,
        company: &'a CompanyId,
        chart_id: &'a str,
        currency: &'a str,
    ) -> PosFuture<'a, Vec<String>, Self::Error> {
        let _ = (company, chart_id, currency);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn bootstrap_account_code_exists<'a>(
        &'a mut self,
        chart_id: &'a str,
        code: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (chart_id, code);
        Box::pin(async { Err(source_invalid().into()) })
    }
    #[allow(clippy::too_many_arguments)]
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
        let _ = (
            account_id,
            chart_id,
            company,
            code,
            name,
            category,
            currency,
            is_control,
            control_kind,
            now,
        );
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn bootstrap_register_name_exists<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        name: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (company, branch_id, name);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn insert_bootstrap_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
        currency: &'a str,
        accounts_json: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (company, currency, accounts_json);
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
        let _ = (register_id, company, branch_id, warehouse_id, name, mode);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn prepare_bootstrap_accounting<'a>(
        &'a mut self,
        company: &'a CompanyId,
        accounts_json: &'a str,
        prepared_by: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (company, accounts_json, prepared_by);
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn save_register<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a RegisterSaveInput,
        id: &'a str,
        branch: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (actor, input, id, branch);
        Box::pin(async {
            Err(BusinessError::invalid(
                "POS_SETUP_SOURCES_REQUIRED",
                "Native sales point setup is unavailable.",
            )
            .into())
        })
    }
    fn save_settings<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a SettingsSaveInput,
        enabled: bool,
        cashier_discount_bps: i64,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (actor, input, enabled, cashier_discount_bps);
        Box::pin(async {
            Err(BusinessError::invalid(
                "POS_SETUP_SOURCES_REQUIRED",
                "Native POS setup is unavailable.",
            )
            .into())
        })
    }
    fn save_operational_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
        expected_version: i64,
        enabled: bool,
        cashier_discount_bps: i64,
    ) -> PosFuture<'a, bool, Self::Error>;
    /// Record the independent accounting approval at the exact read version.
    fn approve_accounting<'a>(
        &'a mut self,
        company: &'a CompanyId,
        approved_by: &'a str,
        expected_version: i64,
    ) -> PosFuture<'a, bool, Self::Error>;
    /// A restaurant table name is unique within its register.
    fn table_name_exists<'a>(
        &'a mut self,
        register_id: &'a str,
        name: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn insert_table<'a>(
        &'a mut self,
        id: &'a str,
        register_id: &'a str,
        name: &'a str,
        seats: i64,
    ) -> PosFuture<'a, (), Self::Error>;
    /// Record the independent discount approval on the current bill version.
    fn approve_discount<'a>(
        &'a mut self,
        sale_id: &'a str,
        expected_version: i64,
        approved_by: &'a str,
        reason: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn register<'a>(
        &'a mut self,
        company: &'a CompanyId,
        register_id: &'a str,
    ) -> PosFuture<'a, Option<PosRegister>, Self::Error>;
    fn shift<'a>(
        &'a mut self,
        company: &'a CompanyId,
        shift_id: &'a str,
    ) -> PosFuture<'a, Option<PosShift>, Self::Error>;
    fn shift_open_exists<'a>(
        &'a mut self,
        register_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn day_writable<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        business_date: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn insert_shift<'a>(
        &'a mut self,
        id: &'a str,
        register: &'a PosRegister,
        actor: &'a PosActor,
        opening_minor: i64,
        business_date: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error>;
    fn open_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, bool, Self::Error>;
    fn unapproved_cash<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, bool, Self::Error>;
    fn cash_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error>;
    fn cash_refunds<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error>;
    fn approved_movements<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error>;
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
    ) -> PosFuture<'a, bool, Self::Error>;
    fn cash_movement<'a>(
        &'a mut self,
        shift_id: &'a str,
        movement_id: &'a str,
    ) -> PosFuture<'a, Option<PosCashMovement>, Self::Error>;
    fn approve_cash<'a>(
        &'a mut self,
        movement_id: &'a str,
        expected_version: i64,
        actor: &'a PosActor,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn bump_shift<'a>(
        &'a mut self,
        shift_id: &'a str,
        expected_version: i64,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn review_shift<'a>(
        &'a mut self,
        shift_id: &'a str,
        expected_version: i64,
        actor: &'a PosActor,
        reason: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn insert_posting<'a>(
        &'a mut self,
        source_key: &'a str,
        company: &'a CompanyId,
        journal_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;

    fn sale<'a>(
        &'a mut self,
        company: &'a CompanyId,
        sale_id: &'a str,
    ) -> PosFuture<'a, Option<PosSale>, Self::Error>;
    fn sale_lines<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, Vec<PosLine>, Self::Error>;
    fn payment_started<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool, Self::Error>;
    fn set_sale_state<'a>(
        &'a mut self,
        sale_id: &'a str,
        expected_version: i64,
        state: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn sale_fulfillments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosFulfillment>, Self::Error>;
    fn fulfillment_shared<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        sale_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn cancel_fulfillment<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn cancel_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        expected_version: i64,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn table_exists<'a>(
        &'a mut self,
        register_id: &'a str,
        table_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;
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
    ) -> PosFuture<'a, (), Self::Error>;
    fn insert_fulfillment<'a>(
        &'a mut self,
        fulfillment: &'a PosFulfillmentInsert,
    ) -> PosFuture<'a, (), Self::Error>;
    fn insert_line<'a>(&'a mut self, line: &'a PosLineInsert) -> PosFuture<'a, (), Self::Error>;
    fn refresh_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn sale_line<'a>(
        &'a mut self,
        sale_id: &'a str,
        line_id: &'a str,
    ) -> PosFuture<'a, Option<PosLineDetail>, Self::Error>;
    fn replace_line_options<'a>(
        &'a mut self,
        input: &'a PosLineOptionsUpdate,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = input;
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "POS_OPTIONS_UNAVAILABLE",
                "Native line option replacement is unavailable.",
            )
            .into())
        })
    }
    fn update_fulfillment<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        quantity_milli: i64,
        note: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn update_line<'a>(
        &'a mut self,
        line_id: &'a str,
        quantity_milli: i64,
        discount_minor: i64,
        subtotal_minor: i64,
        tax_minor: i64,
        note: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn set_sale_party<'a>(
        &'a mut self,
        sale_id: &'a str,
        party_id: Option<&'a str>,
    ) -> PosFuture<'a, (), Self::Error>;
    fn set_sale_table<'a>(
        &'a mut self,
        sale_id: &'a str,
        table_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn delete_reservations<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn delete_line<'a>(&'a mut self, line_id: &'a str) -> PosFuture<'a, (), Self::Error>;
    fn sale_lines_discount<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosLineDiscountRow>, Self::Error>;
    fn update_line_discount<'a>(
        &'a mut self,
        line_id: &'a str,
        discount_minor: i64,
        bill_discount_minor: i64,
        subtotal_minor: i64,
        tax_minor: i64,
    ) -> PosFuture<'a, (), Self::Error>;
    fn move_lines<'a>(
        &'a mut self,
        target_id: &'a str,
        source_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn mark_merged<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, (), Self::Error>;
    fn sale_line_split<'a>(
        &'a mut self,
        sale_id: &'a str,
        line_id: &'a str,
    ) -> PosFuture<'a, Option<PosLineSplitRow>, Self::Error>;
    fn fulfillment_split<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, Option<PosFulfillmentSplitFacts>, Self::Error>;
    fn create_split_sale<'a>(
        &'a mut self,
        target_id: &'a str,
        source_id: &'a str,
        number: &'a str,
        user: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error>;
    fn move_line_to_sale<'a>(
        &'a mut self,
        target_id: &'a str,
        line_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn create_split_fulfillment<'a>(
        &'a mut self,
        new_id: &'a str,
        source_id: &'a str,
        quantity_milli: i64,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error>;
    fn reduce_fulfillment<'a>(
        &'a mut self,
        source_id: &'a str,
        quantity_milli: i64,
    ) -> PosFuture<'a, (), Self::Error>;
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
    ) -> PosFuture<'a, (), Self::Error>;
    fn reduce_line<'a>(
        &'a mut self,
        line_id: &'a str,
        quantity_milli: i64,
        subtotal_minor: i64,
        tax_minor: i64,
        discount_minor: i64,
        bill_discount_minor: i64,
    ) -> PosFuture<'a, (), Self::Error>;
    fn payment_reserved<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error>;
    fn sale_gross<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error>;
    fn sale_fulfillment_stock<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosFulfillmentStock>, Self::Error>;
    fn insert_payment<'a>(
        &'a mut self,
        payment: &'a PosPaymentInsert,
    ) -> PosFuture<'a, (), Self::Error>;
    fn settle_payment<'a>(
        &'a mut self,
        payment_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error>;
    fn attach_finance_payment<'a>(
        &'a mut self,
        payment_id: &'a str,
        finance_payment_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn reserve_stock<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        warehouse_id: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
    ) -> PosFuture<'a, (), Self::Error>;
    fn mark_fulfillment_reserved<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn bump_payment_pending<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn sale_paid_total<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error>;
    fn sale_pending_payments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn delete_reservation<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        product_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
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
    ) -> PosFuture<'a, (), Self::Error>;
    fn mark_fulfillment_delivered<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        cost_minor: i64,
    ) -> PosFuture<'a, (), Self::Error>;
    fn complete_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn attach_invoice<'a>(
        &'a mut self,
        sale_id: &'a str,
        invoice_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error>;
    fn payment<'a>(
        &'a mut self,
        company: &'a CompanyId,
        payment_id: &'a str,
    ) -> PosFuture<'a, Option<PosPayment>, Self::Error>;
    fn cancel_payment<'a>(
        &'a mut self,
        payment_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error>;
    fn reopen_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        state: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn refund_detail<'a>(
        &'a mut self,
        company: &'a CompanyId,
        refund_id: &'a str,
    ) -> PosFuture<'a, Option<PosRefundDetail>, Self::Error>;
    fn sale_succeeded_payments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosPaymentRefundRow>, Self::Error>;
    /// Read the settled payments of the sale together with the Finance receipt
    /// each one must allocate to the completed invoice.
    fn sale_settled_payments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosSettledPayment>, Self::Error>;
    fn refund_line<'a>(
        &'a mut self,
        sale_id: &'a str,
        line_id: &'a str,
    ) -> PosFuture<'a, Option<PosRefundLineRow>, Self::Error>;
    fn fulfillment_return_facts<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, Option<PosFulfillmentReturnFacts>, Self::Error>;
    fn update_line_return<'a>(
        &'a mut self,
        line_id: &'a str,
        quantity_milli: i64,
        value_minor: i64,
        tax_minor: i64,
        cost_minor: i64,
    ) -> PosFuture<'a, (), Self::Error>;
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
    ) -> PosFuture<'a, (), Self::Error>;
    fn insert_refund_payment<'a>(
        &'a mut self,
        id: &'a str,
        refund_id: &'a str,
        payment_id: &'a str,
        amount_minor: i64,
    ) -> PosFuture<'a, (), Self::Error>;
    fn bump_payment_refunded<'a>(
        &'a mut self,
        payment_id: &'a str,
        amount_minor: i64,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error>;
    fn complete_refund<'a>(
        &'a mut self,
        refund_id: &'a str,
        actor_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn company_hotel_registers<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, bool, Self::Error>;
    fn prepared_day_close<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        business_date: &'a str,
    ) -> PosFuture<'a, bool, Self::Error>;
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
    ) -> PosFuture<'a, (), Self::Error>;
    fn refund<'a>(
        &'a mut self,
        company: &'a CompanyId,
        refund_id: &'a str,
    ) -> PosFuture<'a, Option<PosRefund>, Self::Error>;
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
    ) -> PosFuture<'a, bool, Self::Error>;
    /// Lock the exception-state job for attach/retry handling (TS
    /// `readPosJobs2`, pos-core.ts:1522/1546). `None` is outside the
    /// exception queue, exactly as the retained scope requires.
    fn exception_job<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosExceptionJob>, Self::Error> {
        let _ = (company, id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Bind the verified provider id to the unbound refund payment behind
    /// the job; `false` means it is already bound (TS :1527-1530).
    fn bind_refund_payment_provider<'a>(
        &'a mut self,
        record_id: &'a str,
        provider_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (record_id, provider_id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Bind the verified provider id to the unbound payment behind the job;
    /// `false` means it is already bound (TS :1532-1535).
    fn bind_payment_provider<'a>(
        &'a mut self,
        record_id: &'a str,
        provider_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (record_id, provider_id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Queue the native provider check for the just-bound payment (TS
    /// `enqueue check_payment`, :1536). The adapter rebuilds the native
    /// check work from the stored payment facts, never from client input.
    fn enqueue_exception_check_payment<'a>(
        &'a mut self,
        actor: &'a PosActor,
        exception_job_id: &'a str,
        payment_id: &'a str,
        provider_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (actor, exception_job_id, payment_id, provider_id, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Joined refund/payment facts for the instruction email correction
    /// gate (TS `readPosRefundPayments3`, :1556).
    fn refund_payment_facts<'a>(
        &'a mut self,
        record_id: &'a str,
        company: &'a CompanyId,
    ) -> PosFuture<'a, Option<PosRefundPaymentFacts>, Self::Error> {
        let _ = (record_id, company);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Bump the refund version after an instruction email correction so
    /// the corrected revision is the one reviewers reload (TS :1567).
    fn touch_refund<'a>(&'a mut self, refund_id: &'a str) -> PosFuture<'a, (), Self::Error> {
        let _ = refund_id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Reset a failed refund payment for a fresh provider attempt;
    /// `false` means it was not in the failed state (TS :1570-1574).
    fn retry_failed_refund_payment<'a>(
        &'a mut self,
        record_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = record_id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Requeue the exception job with its merged payload. Attach keeps the
    /// stored last error (TS :1540); retry clears it (TS :1575).
    fn reset_exception_job<'a>(
        &'a mut self,
        job_id: &'a str,
        payload_json: &'a str,
        clear_last_error: bool,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (job_id, payload_json, clear_last_error);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Ready-connection facts for `settlement.refresh` (TS
    /// `readPosConnections2`, pos-core.ts:1464); `None` is unconnected.
    fn stripe_connection_facts<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, Option<PosStripeConnectionFacts>, Self::Error> {
        let _ = company;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Enqueue the native balance-sync job for the verified ready
    /// connection and return its sync id (TS :1469-1471).
    fn queue_stripe_balance_sync<'a>(
        &'a mut self,
        actor: &'a PosActor,
        input: &'a SettlementRefreshInput,
        account_id: &'a str,
        livemode: bool,
        now: TimestampMillis,
    ) -> PosFuture<'a, String, Self::Error> {
        let _ = (actor, input, account_id, livemode, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// The unmapped settlement row locked for `settlement.map_external`
    /// (TS `readPosSettlements1`, core_readpossettlements1lock_553).
    fn unmapped_settlement<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosSettlementFacts>, Self::Error> {
        let _ = (company, id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Whether any settlement row already carries this journal (TS
    /// `readPosSettlements2`, pos_stripe_settlement_by_journal).
    fn settlement_by_journal<'a>(
        &'a mut self,
        journal_id: &'a str,
    ) -> PosFuture<'a, Option<String>, Self::Error> {
        let _ = journal_id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// The paid payout settlement row locked for `settlement.match` (TS
    /// `readPosSettlements3`, core_readpossettlements3lock_554).
    fn paid_payout_settlement<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosSettlementFacts>, Self::Error> {
        let _ = (company, id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Persist the mapped/paid journal link (TS `writePosSettlements1`,
    /// core_writepossettlements1_441).
    fn mark_settlement_journal<'a>(
        &'a mut self,
        state: &'a str,
        journal_id: &'a str,
        id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (state, journal_id, id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Persist the confirmed bank transaction link (TS
    /// `writePosSettlements2`, core_writepossettlements2_452).
    fn link_settlement_bank<'a>(
        &'a mut self,
        bank_transaction_id: &'a str,
        settlement_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (bank_transaction_id, settlement_id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Whether a reversal request is already pending for this sale (TS
    /// `pendingReversal`, pos_core_keyed_pending_reversal_request).
    fn pending_reversal_request<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = sale_id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Whether a completed room-charge reversal already exists (TS
    /// `readPosRoomChargeReversals1`, pos_core_keyed_reversal_by_sale).
    fn room_charge_reversal_by_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = sale_id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Whether any POS payment row exists for this sale (TS
    /// `readPosPayments6`/`readPosPayments7`, pos_sale_child_payment_id /
    /// pos_sale_child_payment_first_id). Distinct from `payment_started`:
    /// a room-charged bill must carry no payment row at all.
    fn sale_has_any_payment<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = sale_id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Insert the reversal request row (TS `saveReversalRequest`,
    /// core_savereversalrequest_41).
    fn insert_reversal_request<'a>(
        &'a mut self,
        request: &'a PosRoomChargeReversalRequestFacts,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (request, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// The reversal request row locked for review (TS `reversalRequest`,
    /// core_reversalrequestlock_545).
    fn reversal_request_locked<'a>(
        &'a mut self,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosRoomChargeReversalRequestFacts>, Self::Error> {
        let _ = id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Advance the reversal request stage and record the reviewer (TS
    /// `reviewReversalRequest`, core_reviewreversalrequest_42).
    fn review_reversal_request<'a>(
        &'a mut self,
        id: &'a str,
        state: &'a str,
        actor_id: &'a str,
        reason: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (id, state, actor_id, reason, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// The actor who charged this sale to a room (TS `readPosAudit1`,
    /// pos_audit_actor_charge_to_room).
    fn sale_charge_actor<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Option<String>, Self::Error> {
        let _ = sale_id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Sale lines joined with fulfillment cost facts (TS `readPosLines2`,
    /// pos_sale_child_lines_fulfillment_detail).
    fn room_charge_lines<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosRoomChargeLineFacts>, Self::Error> {
        let _ = sale_id;
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Restocked quantity already recorded before one line in its
    /// fulfillment (TS `readPosLines3`, pos_child_tail_lines_sum).
    fn line_returned_before<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        line_id: &'a str,
    ) -> PosFuture<'a, i64, Self::Error> {
        let _ = (fulfillment_id, line_id);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Insert the completed room-charge reversal row (TS
    /// `writePosRoomChargeReversals1`, core_writeposroomchargereversals1_365).
    #[allow(clippy::too_many_arguments)]
    fn insert_room_charge_reversal<'a>(
        &'a mut self,
        sale_id: &'a str,
        company: &'a CompanyId,
        property_id: &'a str,
        original_entry_id: &'a str,
        reversal_entry_id: &'a str,
        reason: &'a str,
        restocked_lines_json: &'a str,
        restored_cost_minor: i64,
        wasted_cost_minor: i64,
        actor_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        let _ = (
            sale_id,
            company,
            property_id,
            original_entry_id,
            reversal_entry_id,
            reason,
            restocked_lines_json,
            restored_cost_minor,
            wasted_cost_minor,
            actor_id,
            now,
        );
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Close the room-charged sale (TS `writePosSales7`,
    /// core_writepossales7_389).
    fn complete_room_charge_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (sale_id, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
    /// Touch the reversed sale version after correction (TS
    /// `writePosSales6`, core_writepossales6_369).
    fn touch_sale_after_reversal<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        let _ = (sale_id, now);
        Box::pin(async { Err(source_invalid().into()) })
    }
}

pub trait PosFinancePort: Send {
    fn validate_provider_account<'a>(
        &'a mut self,
        company: &'a CompanyId,
        accounts: &'a str,
        currency: &'a str,
    ) -> PosFuture<'a, ()> {
        let _ = (company, accounts, currency);
        Box::pin(async {
            Err(BusinessError::invalid(
                "POS_STRIPE_FINANCE_SOURCE_REQUIRED",
                "The Stripe clearing account needs native Finance validation.",
            ))
        })
    }
    fn validate_service_policy_account<'a>(
        &'a mut self,
        company: &'a CompanyId,
        chart: &'a str,
        currency: &'a str,
        account: &'a str,
    ) -> PosFuture<'a, ()> {
        let _ = (company, chart, currency, account);
        Box::pin(async {
            Err(BusinessError::invalid(
                "POS_POLICY_FINANCE_SOURCE_REQUIRED",
                "The gratuity revenue account needs Finance validation.",
            ))
        })
    }
    /// Validate the exact Company/chart/accounts and Commerce currency snapshot
    /// prepared by composition on the command transaction.
    fn validate_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
        input: &'a SettingsSaveInput,
    ) -> PosFuture<'a, ()> {
        let _ = (company, input);
        Box::pin(async {
            Err(BusinessError::invalid(
                "POS_SETUP_SOURCES_REQUIRED",
                "Native POS setup sources are unavailable.",
            ))
        })
    }
    fn open_period<'a>(&'a mut self, company: &'a CompanyId, date: &'a str) -> PosFuture<'a, ()>;
    fn post_journal<'a>(
        &'a mut self,
        request: &'a PosJournalRequest,
    ) -> PosFuture<'a, Option<String>>;
    fn party_exists<'a>(
        &'a mut self,
        company: &'a CompanyId,
        party_id: &'a str,
    ) -> PosFuture<'a, bool>;
    /// Record the Finance receipt row for a settled POS payment. The journal
    /// itself is posted separately on the same owner transaction.
    fn record_receipt<'a>(&'a mut self, request: &'a PosReceiptRequest) -> PosFuture<'a, ()>;
    /// Retain the exact Finance invoice facts for the completed POS sale.
    fn record_invoice<'a>(&'a mut self, request: &'a PosInvoiceRequest) -> PosFuture<'a, ()>;
    /// Read the current imported bank transaction for transfer verification.
    fn bank_transaction<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosBankTransaction>>;
    /// Mark the verified bank transaction as matched to the Finance payment.
    fn attach_bank_payment<'a>(
        &'a mut self,
        bank_transaction_id: &'a str,
        finance_payment_id: &'a str,
    ) -> PosFuture<'a, ()>;
    /// Net of the posted manual journal on the Stripe clearing account, or
    /// `None` when no such journal exists (TS `readFinanceJournals1`,
    /// finance_rd_pos_manual_journal_net). Composition supplies the native
    /// Finance read; the default fails closed.
    fn manual_journal_net<'a>(
        &'a mut self,
        company: &'a CompanyId,
        journal_id: &'a str,
        currency: &'a str,
        stripe_account: &'a str,
    ) -> PosFuture<'a, Option<i64>> {
        let _ = (company, journal_id, currency, stripe_account);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_SETTLEMENT_FINANCE_SOURCE_REQUIRED",
                "The settlement journal needs native Finance validation.",
            ))
        })
    }
    /// Net debit-minus-credit of one journal on one account, zero when the
    /// journal carries no such line (TS `readFinanceJournalLines1/2`,
    /// finance_rd_pos_journal_line_net).
    fn journal_line_net<'a>(
        &'a mut self,
        journal_id: &'a str,
        account: &'a str,
    ) -> PosFuture<'a, i64> {
        let _ = (journal_id, account);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_SETTLEMENT_FINANCE_SOURCE_REQUIRED",
                "The settlement journal needs native Finance validation.",
            ))
        })
    }
    /// Whether a Finance bank-match target already claims a line of this
    /// journal (TS `readFinanceBankMatchTargets1`,
    /// finance_rd_pos_bank_match_target_line).
    fn bank_match_target_exists<'a>(&'a mut self, journal_id: &'a str) -> PosFuture<'a, bool> {
        let _ = journal_id;
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_SETTLEMENT_FINANCE_SOURCE_REQUIRED",
                "The settlement journal needs native Finance validation.",
            ))
        })
    }
    /// Mark the bank transaction matched to the payout settlement (TS
    /// `writeFinanceBankTransactions2`, owner write `pos_bank_match_payout`).
    fn match_bank_payout<'a>(
        &'a mut self,
        bank_transaction_id: &'a str,
        settlement_id: &'a str,
    ) -> PosFuture<'a, ()> {
        let _ = (bank_transaction_id, settlement_id);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_SETTLEMENT_FINANCE_SOURCE_REQUIRED",
                "The settlement match needs the native Finance write.",
            ))
        })
    }
    /// Record the settled refund payment row for an approved POS refund.
    fn record_refund_payment<'a>(
        &'a mut self,
        request: &'a PosRefundPaymentRequest,
    ) -> PosFuture<'a, ()>;
    /// Capture the immutable money evidence for the completed sale. The
    /// snapshot row belongs to Finance; a sale without its evidence cannot be
    /// refunded later, so the completion must state the exact source.
    fn capture_sale_money<'a>(&'a mut self, request: &'a PosSaleMoneyRequest) -> PosFuture<'a, ()>;
    /// Capture the reversal money evidence for a corrected room charge,
    /// naming the original sale evidence it reverses (TS
    /// `capturePosReversal` / `snapshotMoneyReversal`). Composition supplies
    /// the native Finance write; the default fails closed.
    fn capture_reversal_money<'a>(
        &'a mut self,
        request: &'a PosSaleMoneyRequest,
        original_source_type: &'a str,
        original_source_id: &'a str,
        original_amount_kind: &'a str,
    ) -> PosFuture<'a, ()> {
        let _ = (
            request,
            original_source_type,
            original_source_id,
            original_amount_kind,
        );
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_ROOM_CHARGE_FINANCE_SOURCE_REQUIRED",
                "The room-charge reversal needs native Finance money evidence.",
            ))
        })
    }
    /// Allocate the settled POS payments to the completed sale invoice. The
    /// allocation rows belong to Finance and must reference the exact payment
    /// and invoice identities the POS owner already recorded.
    fn allocate_invoice<'a>(
        &'a mut self,
        request: &'a PosInvoiceAllocationRequest,
    ) -> PosFuture<'a, ()>;
}
pub trait PosInventoryPort: Send {
    fn update_catalog_price<'a>(
        &'a mut self,
        company: &'a CompanyId,
        product_id: &'a str,
        price_minor: i64,
        expected_version: i64,
    ) -> PosFuture<'a, ()> {
        let _ = (company, product_id, price_minor, expected_version);
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "POS_PRICE_UPDATE_UNAVAILABLE",
                "Native product price changes are unavailable.",
            ))
        })
    }

    fn setup_products<'a>(
        &'a mut self,
        company: &'a CompanyId,
        ids: &'a [String],
    ) -> PosFuture<'a, Vec<String>> {
        let _ = (company, ids);
        Box::pin(async {
            Err(BusinessError::invalid(
                "POS_SETUP_SOURCES_REQUIRED",
                "Native product setup sources are unavailable.",
            ))
        })
    }
    fn setup_warehouse<'a>(
        &'a mut self,
        company: &'a CompanyId,
        warehouse: &'a str,
    ) -> PosFuture<'a, Option<String>> {
        let _ = (company, warehouse);
        Box::pin(async {
            Err(BusinessError::invalid(
                "POS_SETUP_SOURCES_REQUIRED",
                "Native warehouse setup sources are unavailable.",
            ))
        })
    }
    /// Queue the precise Inventory consumption facts and return the snapshot
    /// cost the owner transaction must reproduce exactly.
    fn require_consumption_date<'a>(
        &'a mut self,
        company: &'a CompanyId,
        parts: &'a [PosConsumptionPart],
        date: &'a str,
    ) -> PosFuture<'a, ()> {
        let _ = (company, parts, date);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_INVENTORY_DATE_REQUIRED",
                "The Inventory movement date source is required.",
            ))
        })
    }
    fn queue_consumption<'a>(&'a mut self, parts: &'a [PosConsumptionPart]) -> PosFuture<'a, i64>;
    /// Queue the exact Inventory return facts for a restocked refund line.
    fn queue_return<'a>(&'a mut self, parts: &'a [PosReturnPart]) -> PosFuture<'a, ()>;
}
pub trait PosHospitalityPort: Send {
    fn hotel_day_open<'a>(
        &'a mut self,
        company: &'a CompanyId,
        property_id: &'a str,
        branch_id: &'a str,
        date: &'a str,
    ) -> PosFuture<'a, bool>;
    fn room_charge_exists<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool>;
    /// PMS property day facts for a property in this Company (TS
    /// `readPmsProperties2`, pos_workspace_pms_property). Composition
    /// supplies the PMS read; the default fails closed.
    fn pms_property<'a>(
        &'a mut self,
        company: &'a CompanyId,
        property_id: &'a str,
    ) -> PosFuture<'a, Option<PosPmsPropertyFacts>> {
        let _ = (company, property_id);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_ROOM_CHARGE_SOURCE_REQUIRED",
                "The hotel property facts need native PMS validation.",
            ))
        })
    }
    /// The PMS property linked to one POS room-charge source key in a
    /// branch (TS `readPmsSources1`, pos_workspace_pms_source_property).
    fn pms_source_property<'a>(
        &'a mut self,
        company: &'a CompanyId,
        source_key: &'a str,
        branch_id: &'a str,
    ) -> PosFuture<'a, Option<PosPmsSourceFacts>> {
        let _ = (company, source_key, branch_id);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_ROOM_CHARGE_SOURCE_REQUIRED",
                "The linked hotel charge needs native PMS validation.",
            ))
        })
    }
    /// Apply the guest-account charge inside the POS transaction (TS PMS
    /// `applyPosRoomCharge`). Composition supplies the PMS writer.
    fn apply_room_charge<'a>(
        &'a mut self,
        actor: &'a PosActor,
        request: &'a PosRoomChargeApplyRequest,
    ) -> PosFuture<'a, PosRoomChargeApplyResult> {
        let _ = (actor, request);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_ROOM_CHARGE_SOURCE_REQUIRED",
                "The room charge needs the native PMS guest-account writer.",
            ))
        })
    }
    /// Reverse the guest-account charge inside the POS transaction (TS PMS
    /// `reversePosRoomCharge`). Composition supplies the PMS writer.
    fn reverse_room_charge<'a>(
        &'a mut self,
        actor: &'a PosActor,
        request: &'a PosRoomChargeReverseRequest,
    ) -> PosFuture<'a, PosRoomChargeReverseResult> {
        let _ = (actor, request);
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_ROOM_CHARGE_SOURCE_REQUIRED",
                "The room-charge reversal needs the native PMS guest-account writer.",
            ))
        })
    }
}
pub trait PosOrganizationPort: Send {
    fn issuer_name<'a>(&'a mut self, company: &'a CompanyId) -> PosFuture<'a, String>;
}

struct Accounts {
    chart_id: String,
    cash: String,
    cash_transfer: String,
    cash_difference: String,
}
struct PaymentAccounts {
    chart_id: String,
    cash: String,
    bank: String,
    edc: String,
    receivable: String,
    advance: String,
}
fn accounts(settings: &PosSettings) -> Result<Accounts, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(&settings.accounts_json).map_err(|_| {
        request_invalid(
            "POS_ACCOUNT_INVALID",
            "Configured POS accounts are invalid.",
        )
    })?;
    let text = |name: &str| {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    Ok(Accounts {
        chart_id: text("chartId").ok_or_else(|| {
            request_invalid("POS_ACCOUNT_INVALID", "Configured POS chart is invalid.")
        })?,
        cash: text("cash").ok_or_else(|| {
            request_invalid(
                "POS_ACCOUNT_INVALID",
                "Configured POS cash account is invalid.",
            )
        })?,
        cash_transfer: text("cashTransfer").ok_or_else(|| {
            request_invalid(
                "POS_ACCOUNT_INVALID",
                "Configured POS cash-transfer account is invalid.",
            )
        })?,
        cash_difference: text("cashDifference").ok_or_else(|| {
            request_invalid(
                "POS_ACCOUNT_INVALID",
                "Configured POS cash-difference account is invalid.",
            )
        })?,
    })
}
fn payment_accounts(settings: &PosSettings) -> Result<PaymentAccounts, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(&settings.accounts_json).map_err(|_| {
        request_invalid(
            "POS_ACCOUNT_INVALID",
            "Configured POS accounts are invalid.",
        )
    })?;
    let text = |name: &str| {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                request_invalid(
                    "POS_ACCOUNT_INVALID",
                    "Configured POS accounts are incomplete.",
                )
            })
    };
    Ok(PaymentAccounts {
        chart_id: text("chartId")?,
        cash: text("cash")?,
        bank: text("bank")?,
        edc: text("edc")?,
        receivable: text("receivable")?,
        advance: text("advance")?,
    })
}

fn scope_shift(actor: &PosActor, shift: &PosShift) -> Result<(), BusinessError> {
    if shift.company_id != actor.company_id.as_str()
        || actor
            .branch_id
            .as_ref()
            .is_some_and(|branch| shift.branch_id != branch.as_str())
    {
        return Err(not_found());
    }
    Ok(())
}
fn scope_register(actor: &PosActor, register: &PosRegister) -> Result<(), BusinessError> {
    if register.company_id != actor.company_id.as_str()
        || actor
            .branch_id
            .as_ref()
            .is_some_and(|branch| register.branch_id != branch.as_str())
    {
        return Err(not_found());
    }
    Ok(())
}
fn scope_sale(actor: &PosActor, sale: &PosSale) -> Result<(), BusinessError> {
    if sale.company_id != actor.company_id.as_str()
        || actor
            .branch_id
            .as_ref()
            .is_some_and(|branch| sale.branch_id != branch.as_str())
    {
        return Err(not_found());
    }
    Ok(())
}
fn scope_refund(actor: &PosActor, refund: &PosRefund) -> Result<(), BusinessError> {
    if refund.company_id != actor.company_id.as_str()
        || actor
            .branch_id
            .as_ref()
            .is_some_and(|branch| refund.branch_id != branch.as_str())
    {
        return Err(not_found());
    }
    Ok(())
}
fn version_matches(actual: i64, expected: i64) -> Result<(), BusinessError> {
    if actual != expected {
        return Err(version_conflict());
    }
    Ok(())
}
fn scaled(amount: i64, numerator: i64, denominator: i64) -> Result<i64, BusinessError> {
    if amount < 0 || numerator < 0 || denominator <= 0 {
        return Err(request_invalid(
            "POS_COMMAND_INVALID",
            "Review the POS money calculation.",
        ));
    }
    let value = (i128::from(amount) * i128::from(numerator) + i128::from(denominator / 2))
        / i128::from(denominator);
    i64::try_from(value)
        .map_err(|_| request_invalid("POS_COMMAND_INVALID", "The POS money amount is too large."))
}
fn portion(total: i64, previous: i64, quantity: i64, whole: i64) -> Result<i64, BusinessError> {
    if previous < 0 || quantity <= 0 || previous + quantity > whole {
        return Err(request_invalid(
            "POS_REFUND_QUANTITY",
            "Refund quantity exceeds the original item.",
        ));
    }
    Ok(scaled(total, previous + quantity, whole)? - scaled(total, previous, whole)?)
}

struct JournalRequest {
    account_debit: String,
    account_credit: String,
    amount: i64,
}

async fn post_pair<R, F>(
    repo: &mut R,
    finance: &mut F,
    actor: &PosActor,
    settings: &PosSettings,
    branch_id: &str,
    business_date: &str,
    source_key: &str,
    source_id: &str,
    pair: JournalRequest,
    now: TimestampMillis,
) -> Result<(), R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    if pair.amount == 0 {
        return Ok(());
    }
    let accounts = accounts(settings).map_err(R::Error::from)?;
    let request = PosJournalRequest {
        company_id: actor.company_id.clone(),
        branch_id: Some(RecordId::new(branch_id).map_err(|_| source_invalid())?),
        chart_id: accounts.chart_id,
        currency: settings.currency.clone(),
        business_date: business_date.to_owned(),
        source_key: source_key.to_owned(),
        source_id: source_id.to_owned(),
        actor_id: actor.user_id.clone(),
        lines: vec![
            PosJournalLine {
                account_id: pair.account_debit,
                debit: pair.amount,
                credit: 0,
            },
            PosJournalLine {
                account_id: pair.account_credit,
                debit: 0,
                credit: pair.amount,
            },
        ],
        now,
    };
    if let Some(journal) = finance
        .post_journal(&request)
        .await
        .map_err(R::Error::from)?
    {
        repo.insert_posting(source_key, &actor.company_id, &journal)
            .await?;
    }
    Ok(())
}

pub async fn execute_pos_command<R, F, I, H, O>(
    actor: &PosActor,
    command: &PosCommand,
    repository: &mut R,
    catalog: Option<&PosCatalogSnapshot>,
    stock: Option<&[PosStockRow]>,
    finance: &mut F,
    inventory: &mut I,
    hospitality: &mut H,
    organization: &mut O,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
    H: PosHospitalityPort,
    O: PosOrganizationPort,
{
    let stripe_completion = command.stripe_completion();
    if stripe_completion.is_some()
        && (actor.user_id.as_str() != "system:stripe"
            || actor.assignment_id.as_str() != "system:stripe")
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "POS_STRIPE_WORKER_REQUIRED",
            "Use the Stripe worker to complete a queued sale.",
        )
        .into());
    }
    match command.operation {
        PosOperation::ConnectionCreate | PosOperation::ConnectionRefresh => {
            actor.require_provider_configure(now)?;
            actor.require_company_settings()?;
        }
        PosOperation::KitchenStart | PosOperation::KitchenReady => actor.require_kitchen(now)?,
        PosOperation::KitchenCancel => {
            actor.require_kitchen(now)?;
            actor.require_approve(now)?;
        }
        PosOperation::SettingsSave
        | PosOperation::AccountingPrepare
        | PosOperation::SettingsServicePolicy => actor.require_accounting_prepare(now)?,
        PosOperation::AccountingApprove => actor.require_accounting_approve(now)?,
        PosOperation::PaymentVerifyTransfer => actor.require_finance_approve(now)?,
        PosOperation::ShiftReview
        | PosOperation::CashApprove
        | PosOperation::RefundApprove
        | PosOperation::RefundReject
        | PosOperation::SaleApproveDiscount => {
            actor.require_approve(now)?;
        }
        PosOperation::CatalogSave
        | PosOperation::CatalogImage
        | PosOperation::RegisterSave
        | PosOperation::SettingsOperations
        | PosOperation::SettingsSchedules
        | PosOperation::TableCreate => {
            actor.require_configure(now)?;
        }
        PosOperation::ExceptionAttachProvider => actor.require_finance_approve(now)?,
        // TS permissionFor (pos-core.ts:998): settlement.* is finance.approve.
        PosOperation::SettlementRefresh
        | PosOperation::SettlementMapExternal
        | PosOperation::SettlementMatch => actor.require_finance_approve(now)?,
        // TS permissionFor (pos-core.ts:988-993): reversal request and
        // charge-to-room are pos.sell, POS review is pos.approve, PMS
        // review is pms.approve, direct reversal is finance.approve.
        PosOperation::RoomChargeReversalRequest | PosOperation::SaleChargeToRoom => {
            actor.require_sell(now)?;
        }
        PosOperation::RoomChargeReversalApprovePos | PosOperation::RoomChargeReversalRejectPos => {
            actor.require_approve(now)?;
        }
        PosOperation::RoomChargeReversalApprovePms | PosOperation::RoomChargeReversalRejectPms => {
            actor.require_pms_approve(now)?;
        }
        PosOperation::SaleReverseRoomCharge => actor.require_finance_approve(now)?,
        // TS pos-core.ts:1549 requires pos.approve or finance.approve by
        // the stored job kind; the handler enforces it after the job read.
        PosOperation::ExceptionRetry => {}
        // TS pos-core.ts:991,1014-1017: accounting.prepare + configure +
        // finance.write. CustomerCreate falls through to pos.sell (:998).
        PosOperation::SettingsBootstrap => {
            actor.require_accounting_prepare(now)?;
            actor.require_configure(now)?;
            actor.require_finance_write(now)?;
        }
        PosOperation::CustomerCreate => actor.require_sell(now)?,
        _ => actor.require_sell(now)?,
    }
    let identity = command.receipt_identity(actor);
    let hash = repository.digest(&identity).await?;
    if hash.chars().count() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(source_invalid().into());
    }
    if let Some(receipt) = repository.receipt(command.key.as_str()).await? {
        if receipt.request_hash != hash {
            return Err(idempotency_conflict().into());
        }
        let result = parse_receipt_result(&receipt.result_json)?;
        if !result.acknowledges(command) {
            return Err(source_invalid().into());
        }
        return Ok(result);
    }
    let result = match &command.input {
        PosCommandInput::StripeConnection {
            livemode,
            legacy_job_id,
        } => {
            let id = repository
                .queue_stripe_connection(
                    actor,
                    command.operation,
                    legacy_job_id.as_deref(),
                    *livemode,
                    now,
                )
                .await?;
            if !valid_uuid(&id) {
                return Err(source_invalid().into());
            }
            PosResult::new(id, None).acknowledged(PosAcknowledgement::ProviderQueued {
                operation: command.operation.as_str().into(),
            })
        }
        PosCommandInput::StripePaymentAction(input) => {
            let payment = repository
                .payment(&actor.company_id, &input.id)
                .await?
                .ok_or_else(not_found)?;
            let sale = repository
                .sale(&actor.company_id, &payment.sale_id)
                .await?
                .ok_or_else(not_found)?;
            scope_sale(actor, &sale)?;
            version_matches(payment.version, input.expected_version)?;
            if !matches!(payment.method.as_str(), "stripe_card" | "stripe_promptpay") {
                return Err(request_invalid(
                    "POS_TENDER_UNAVAILABLE",
                    "Use the native tender-specific payment command.",
                )
                .into());
            }
            // TS pos-core.ts:1452-1455: a payer email may only be supplied
            // on a PromptPay retry; adapter enforces no-provider/no-payer/
            // exception-job against the stored payment and original job.
            if input.payer_email.is_some()
                && (command.operation != PosOperation::PaymentRetry
                    || payment.method != "stripe_promptpay")
            {
                return Err(conflict(
                    "POS_PAYMENT_LOCKED",
                    "Review the original payment before changing the payer details.",
                )
                .into());
            }
            if payment.state == "succeeded" {
                return Err(conflict(
                    "POS_REFUND_REQUIRED",
                    "Refund a completed provider payment through independent review.",
                )
                .into());
            }
            if !matches!(
                payment.state.as_str(),
                "requested" | "pending" | "exception"
            ) {
                return Err(conflict(
                    "POS_PAYMENT_LOCKED",
                    "Start a new payment only after the original is confirmed closed.",
                )
                .into());
            }
            repository
                .queue_stripe_action(actor, input, command.operation, now)
                .await?;
            PosResult::new(input.id.clone(), Some(input.expected_version + 1)).acknowledged(
                PosAcknowledgement::ProviderQueued {
                    operation: command.operation.as_str().into(),
                },
            )
        }
        PosCommandInput::Kitchen(input) => {
            kitchen(
                actor,
                command.operation,
                input,
                stock,
                repository,
                finance,
                inventory,
                hospitality,
                now,
            )
            .await?
        }
        PosCommandInput::ShiftOpen(input) => {
            shift_open(actor, input, repository, finance, hospitality, now).await?
        }
        PosCommandInput::ShiftClose(input) => shift_close(actor, input, repository, now).await?,
        PosCommandInput::ShiftReview(input) => {
            shift_review(actor, input, repository, finance, now).await?
        }
        PosCommandInput::CashApprove(input) => {
            cash_approve(actor, input, repository, finance, now).await?
        }
        PosCommandInput::SaleAdd(input) => sale_add(actor, input, catalog, repository, now).await?,
        PosCommandInput::SaleUpdateLine(input) => {
            sale_update_line(actor, input, catalog, repository, now).await?
        }
        PosCommandInput::SaleCustomer(input) => {
            sale_customer(actor, input, repository, finance, now).await?
        }
        PosCommandInput::SaleMoveTable(input) => {
            sale_move_table(actor, input, repository, now).await?
        }
        PosCommandInput::SaleRemove(input) => sale_remove(actor, input, repository, now).await?,
        PosCommandInput::SaleDiscount(input) => {
            sale_discount(actor, input, repository, now).await?
        }
        PosCommandInput::SaleMerge(input) => sale_merge(actor, input, repository, now).await?,
        PosCommandInput::SaleSplit(input) => sale_split(actor, input, repository, now).await?,
        PosCommandInput::PaymentCreate(input) => {
            payment_create(actor, input, stock, repository, finance, now).await?
        }
        PosCommandInput::PaymentVerifyTransfer(input) => {
            payment_verify_transfer(actor, input, repository, finance, now).await?
        }
        PosCommandInput::PaymentCancelTransfer(input) => {
            payment_cancel_transfer(actor, input, repository, now).await?
        }
        PosCommandInput::SaleComplete(input) => {
            sale_complete(
                actor,
                input,
                stripe_completion,
                stock,
                repository,
                finance,
                inventory,
                now,
            )
            .await?
        }
        PosCommandInput::SaleCreate(input) => {
            sale_create(
                actor,
                input,
                repository,
                finance,
                hospitality,
                organization,
                now,
            )
            .await?
        }
        PosCommandInput::SaleVersion(input) => {
            sale_version(actor, command.operation, input, repository, now).await?
        }
        PosCommandInput::RefundRequest(input) => {
            refund_request(actor, input, repository, hospitality, now).await?
        }
        PosCommandInput::RefundApprove(input) => {
            refund_approve(actor, input, repository, finance, inventory, now).await?
        }
        PosCommandInput::RefundReject(input) => refund_reject(actor, input, repository).await?,
        PosCommandInput::CatalogSave(input) => {
            catalog_save(actor, input, repository, inventory).await?
        }
        PosCommandInput::CatalogImage(input) => {
            catalog_image(actor, input, repository, command.key.as_str()).await?
        }
        PosCommandInput::RegisterSave(input) => {
            register_save(actor, input, repository, inventory).await?
        }
        PosCommandInput::SettingsSave(input) => {
            settings_save(actor, input, repository, finance).await?
        }
        PosCommandInput::SettingsSchedules(input) => {
            actor.require_company_settings()?;
            if !repository
                .save_schedule_profiles(&actor.company_id, input)
                .await?
            {
                return Err(version_conflict().into());
            }
            PosResult::new(
                actor.company_id.as_str().to_owned(),
                Some(input.expected_version + 1),
            )
        }
        PosCommandInput::SettingsServicePolicy(input) => {
            settings_service_policy(actor, input, repository, finance).await?
        }
        PosCommandInput::SaleGuests(input) => sale_guests(actor, input, repository, now).await?,
        PosCommandInput::SettingsOperations(input) => {
            settings_operations(actor, input, repository).await?
        }
        PosCommandInput::AccountingApprove(input) => {
            accounting_approve(actor, input, repository, finance).await?
        }
        PosCommandInput::TableCreate(input) => table_create(actor, input, repository).await?,
        PosCommandInput::SaleApproveDiscount(input) => {
            sale_approve_discount(actor, input, repository).await?
        }
        PosCommandInput::ExceptionAttachProvider(input) => {
            exception_attach_provider(actor, input, repository, finance, now).await?
        }
        PosCommandInput::ExceptionRetry(input) => {
            exception_retry(actor, input, repository, finance, now).await?
        }
        PosCommandInput::SettlementRefresh(input) => {
            settlement_refresh(actor, input, repository, finance, now).await?
        }
        PosCommandInput::SettlementMapExternal(input) => {
            settlement_map_external(actor, input, repository, finance).await?
        }
        PosCommandInput::SettlementMatch(input) => {
            settlement_match(actor, input, repository, finance).await?
        }
        PosCommandInput::RoomChargeReversalRequest(input) => {
            room_charge_reversal_request(actor, input, repository, hospitality, now).await?
        }
        PosCommandInput::RoomChargeReversalReview(input) => {
            room_charge_reversal_review(
                actor,
                command.operation,
                input,
                repository,
                finance,
                inventory,
                hospitality,
                now,
            )
            .await?
        }
        PosCommandInput::SaleChargeToRoom(input) => {
            sale_charge_to_room(
                actor,
                input,
                stock,
                repository,
                finance,
                inventory,
                hospitality,
                now,
            )
            .await?
        }
        PosCommandInput::SaleReverseRoomCharge(input) => {
            sale_reverse_room_charge(actor, input, repository).await?
        }
        PosCommandInput::CustomerCreate(input) => {
            customer_create(actor, input, repository, now).await?
        }
        PosCommandInput::SettingsBootstrap(input) => {
            settings_bootstrap(actor, input, repository, now).await?
        }
    };
    if !result.acknowledges(command) {
        return Err(source_invalid().into());
    }
    let result_json = serde_json::to_string(&result.to_wire()).map_err(|_| source_invalid())?;
    if !repository
        .insert_receipt(
            command.key.as_str(),
            &actor.company_id,
            &hash,
            &result_json,
            now,
        )
        .await?
    {
        return Err(idempotency_conflict().into());
    }
    repository
        .audit(
            actor,
            command.operation(),
            &result.id,
            &command.canonical_input,
            &result_json,
            now,
        )
        .await?;
    Ok(result)
}

async fn shift_open<R, F, H>(
    actor: &PosActor,
    input: &ShiftOpenInput,
    repository: &mut R,
    finance: &mut F,
    hospitality: &mut H,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    H: PosHospitalityPort,
{
    let settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    if settings
        .accounting_approved_by
        .as_deref()
        .is_none_or(str::is_empty)
    {
        return Err(accounting_review_required().into());
    }
    if !settings.enabled {
        return Err(conflict("POS_DISABLED", "POS transactions are not enabled.").into());
    }
    let register = repository
        .register(&actor.company_id, &input.register_id)
        .await?
        .ok_or_else(not_found)?;
    scope_register(actor, &register)?;
    if !register.active {
        return Err(conflict("POS_REGISTER_DISABLED", "Sales point is disabled.").into());
    }
    if repository.shift_open_exists(&register.id).await? {
        return Err(conflict(
            "POS_REGISTER_OPEN",
            "Close the current shift before opening another.",
        )
        .into());
    }
    let business_date = repository.business_date(&actor.company_id, now).await?;
    if let Some(property_id) = &register.property_id
        && !hospitality
            .hotel_day_open(
                &actor.company_id,
                property_id,
                &register.branch_id,
                &business_date,
            )
            .await?
    {
        return Err(conflict(
            "POS_HOTEL_DAY_CLOSED",
            "Finish or recover the hotel day close before opening a restaurant cash session.",
        )
        .into());
    }
    if !repository
        .day_writable(&actor.company_id, &register.branch_id, &business_date)
        .await?
    {
        return Err(day_closed().into());
    }
    finance
        .open_period(&actor.company_id, &business_date)
        .await
        .map_err(|_| R::Error::from(period_closed()))?;
    let id = repository.new_id().await?;
    if !valid_uuid(&id) {
        return Err(source_invalid().into());
    }
    repository
        .insert_shift(
            &id,
            &register,
            actor,
            input.opening_minor,
            &business_date,
            now,
        )
        .await?;
    Ok(PosResult::new(id, None))
}

async fn shift_close<R>(
    actor: &PosActor,
    input: &ShiftCloseInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let shift = repository
        .shift(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_shift(actor, &shift)?;
    version_matches(shift.version, input.expected_version)?;
    if shift.state != "open" {
        return Err(request_invalid("POS_SHIFT_INVALID", "Cash session is closed.").into());
    }
    if repository.open_sales(&shift.id).await? {
        return Err(conflict(
            "POS_OPEN_SALES",
            "Close or cancel open bills before closing the cash session.",
        )
        .into());
    }
    if repository.unapproved_cash(&shift.id).await? {
        return Err(conflict(
            "POS_CASH_REVIEW_PENDING",
            "There are unapproved cash movements.",
        )
        .into());
    }
    let expected = shift.opening_minor + repository.cash_sales(&shift.id).await?
        - repository.cash_refunds(&shift.id).await?
        + repository.approved_movements(&shift.id).await?;
    let variance = input.counted_minor - expected;
    let denominations = input.denominations.as_ref().map(|values| {
        format!(
            "{{{}}}",
            values
                .iter()
                .map(|(denomination, quantity)| format!(
                    "{}:{}",
                    serde_json::to_string(&denomination.to_string()).unwrap(),
                    quantity
                ))
                .collect::<Vec<_>>()
                .join(",")
        )
    });
    if !repository
        .close_shift(
            &shift.id,
            input.expected_version,
            input.counted_minor,
            expected,
            variance,
            denominations.as_deref(),
            actor,
            now,
        )
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(shift.id, Some(input.expected_version + 1)))
}

async fn shift_review<R, F>(
    actor: &PosActor,
    input: &ShiftReviewInput,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    let shift = repository
        .shift(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_shift(actor, &shift)?;
    version_matches(shift.version, input.expected_version)?;
    if shift.state != "closed" {
        return Err(conflict(
            "POS_SHIFT_INVALID",
            "Only a closed cash session can be reviewed.",
        )
        .into());
    }
    if repository
        .same_person(&actor.company_id, actor.user_id.as_str(), &shift.opened_by)
        .await?
    {
        return Err(independent_review().into());
    }
    if let Some(closed_by) = shift.closed_by.as_deref()
        && repository
            .same_person(&actor.company_id, actor.user_id.as_str(), closed_by)
            .await?
    {
        return Err(independent_review().into());
    }
    let settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    let variance = shift.variance_minor.ok_or_else(source_invalid)?;
    if variance != 0 {
        let accounts = accounts(&settings)?;
        let (debit, credit) = if variance > 0 {
            (accounts.cash, accounts.cash_difference)
        } else {
            (accounts.cash_difference, accounts.cash)
        };
        post_pair(
            repository,
            finance,
            actor,
            &settings,
            &shift.branch_id,
            &shift.business_date,
            &format!("shift:{}", shift.id),
            &shift.id,
            JournalRequest {
                account_debit: debit,
                account_credit: credit,
                amount: variance.unsigned_abs() as i64,
            },
            now,
        )
        .await?;
    }
    if !repository
        .review_shift(&shift.id, input.expected_version, actor, &input.reason)
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(shift.id, Some(input.expected_version + 1)))
}

async fn cash_approve<R, F>(
    actor: &PosActor,
    input: &CashApproveInput,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    let shift = repository
        .shift(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_shift(actor, &shift)?;
    version_matches(shift.version, input.expected_version)?;
    if shift.state != "open" {
        return Err(conflict("POS_SHIFT_CLOSED", "Cash session is closed.").into());
    }
    let movement = repository
        .cash_movement(&shift.id, &input.movement_id)
        .await?
        .ok_or_else(independent_review)?;
    if movement.approved_by.is_some() {
        return Err(independent_review().into());
    }
    if repository
        .same_person(
            &actor.company_id,
            actor.user_id.as_str(),
            &movement.created_by,
        )
        .await?
    {
        return Err(independent_review().into());
    }
    let settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    let accounts = accounts(&settings)?;
    let (debit, credit) = if movement.amount_minor > 0 {
        (accounts.cash, accounts.cash_transfer)
    } else {
        (accounts.cash_transfer, accounts.cash)
    };
    post_pair(
        repository,
        finance,
        actor,
        &settings,
        &shift.branch_id,
        &shift.business_date,
        &format!("cash:{}", movement.id),
        &shift.id,
        JournalRequest {
            account_debit: debit,
            account_credit: credit,
            amount: movement.amount_minor.unsigned_abs() as i64,
        },
        now,
    )
    .await?;
    if !repository
        .approve_cash(&movement.id, input.expected_version, actor)
        .await?
    {
        return Err(version_conflict().into());
    }
    if !repository
        .bump_shift(&shift.id, input.expected_version)
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(shift.id, Some(input.expected_version + 1)))
}

async fn sale_create<R, F, H, O>(
    actor: &PosActor,
    input: &SaleCreateInput,
    repository: &mut R,
    finance: &mut F,
    hospitality: &mut H,
    organization: &mut O,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    H: PosHospitalityPort,
    O: PosOrganizationPort,
{
    let shift = repository
        .shift(&actor.company_id, &input.shift_id)
        .await?
        .ok_or_else(not_found)?;
    scope_shift(actor, &shift)?;
    if shift.state != "open" {
        return Err(conflict("POS_SHIFT_CLOSED", "Cash session is closed.").into());
    }
    let settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    if settings
        .accounting_approved_by
        .as_deref()
        .is_none_or(str::is_empty)
    {
        return Err(accounting_review_required().into());
    }
    if !settings.enabled {
        return Err(conflict("POS_DISABLED", "New transactions are temporarily paused.").into());
    }
    validate_current_service_policy(actor, &settings, repository, finance).await?;
    if let Some(currency) = &input.currency
        && currency != &settings.currency
    {
        return Err(request_invalid(
            "POS_CURRENCY_SETUP_REQUIRED",
            "The selected currency needs POS register, payment and pricing setup first.",
        )
        .into());
    }
    let register = repository
        .register(&actor.company_id, &shift.register_id)
        .await?
        .ok_or_else(not_found)?;
    scope_register(actor, &register)?;
    if !register.active {
        return Err(conflict("POS_REGISTER_DISABLED", "Sales point is disabled.").into());
    }
    let business_date = repository.business_date(&actor.company_id, now).await?;
    if shift.business_date != business_date {
        return Err(conflict(
            "POS_SHIFT_DATE",
            "Close the previous business day cash session before selling.",
        )
        .into());
    }
    if let Some(property_id) = &register.property_id
        && !hospitality
            .hotel_day_open(
                &actor.company_id,
                property_id,
                &register.branch_id,
                &business_date,
            )
            .await?
    {
        return Err(conflict(
            "POS_HOTEL_DAY_CLOSED",
            "Finish or recover the hotel day close before selling.",
        )
        .into());
    }
    if !repository
        .day_writable(&actor.company_id, &register.branch_id, &business_date)
        .await?
    {
        return Err(day_closed().into());
    }
    let retail = input.service_mode == "retail";
    if retail != (register.mode == "retail") {
        return Err(
            request_invalid("POS_MODE_INVALID", "Mode does not match the sales point.").into(),
        );
    }
    if let Some(table_id) = &input.table_id
        && !repository.table_exists(&register.id, table_id).await?
    {
        return Err(
            request_invalid("POS_TABLE_INVALID", "Table is not at this sales point.").into(),
        );
    }
    if let Some(party_id) = &input.party_id
        && !finance
            .party_exists(&actor.company_id, party_id)
            .await
            .map_err(R::Error::from)?
    {
        return Err(request_invalid("POS_CUSTOMER_INVALID", "Customer is not available.").into());
    }
    let id = repository.new_id().await?;
    if !valid_uuid(&id) {
        return Err(source_invalid().into());
    }
    let number = format!(
        "POS-{}-{}",
        business_date.replace('-', ""),
        id.chars().take(8).collect::<String>().to_ascii_uppercase()
    );
    let issuer = organization
        .issuer_name(&actor.company_id)
        .await
        .map_err(R::Error::from)?;
    let issuer_json = serde_json::json!({
        "companyName": issuer,
        "registerName": register.name,
        "branchId": register.branch_id,
    })
    .to_string();
    repository
        .insert_sale(
            &id,
            &shift,
            &register,
            &settings,
            input,
            &number,
            &issuer_json,
            actor,
            &business_date,
            now,
        )
        .await?;
    Ok(PosResult::new(id, None))
}

async fn validate_current_service_policy<R: PosCommandRepository, F: PosFinancePort>(
    actor: &PosActor,
    settings: &PosSettings,
    repository: &mut R,
    finance: &mut F,
) -> Result<(), R::Error> {
    let policy = repository.service_policy(&actor.company_id).await?;
    if policy.enabled {
        let account = policy
            .revenue_account_id
            .as_deref()
            .ok_or_else(source_invalid)?;
        if account == sale_accounts(settings)?.revenue {
            return Err(request_invalid(
                "POS_SERVICE_CHARGE_ACCOUNT_INVALID",
                "Mandatory gratuity requires a separate revenue account.",
            )
            .into());
        }
        finance
            .validate_service_policy_account(
                &actor.company_id,
                &settings_chart_id(settings)?,
                &settings.currency,
                account,
            )
            .await
            .map_err(R::Error::from)?;
    }
    Ok(())
}

async fn settings_service_policy<R: PosCommandRepository, F: PosFinancePort>(
    actor: &PosActor,
    input: &SettingsServicePolicyInput,
    repository: &mut R,
    finance: &mut F,
) -> Result<PosResult, R::Error> {
    actor.require_company_settings()?;
    let settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    version_matches(settings.version, input.expected_version)?;
    input.policy.validate()?;
    if input.policy.enabled {
        let account = input
            .policy
            .revenue_account_id
            .as_deref()
            .ok_or_else(source_invalid)?;
        if account == sale_accounts(&settings)?.revenue {
            return Err(request_invalid(
                "POS_SERVICE_CHARGE_ACCOUNT_INVALID",
                "Choose a separate reviewed revenue account for mandatory gratuity.",
            )
            .into());
        }
        finance
            .validate_service_policy_account(
                &actor.company_id,
                &settings_chart_id(&settings)?,
                &settings.currency,
                account,
            )
            .await
            .map_err(R::Error::from)?;
    }
    if !repository
        .save_service_policy(&actor.company_id, input, actor)
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(
        actor.company_id.as_str().to_owned(),
        Some(input.expected_version + 1),
    )
    .acknowledged(PosAcknowledgement::Prepared))
}
async fn sale_guests<R: PosCommandRepository>(
    actor: &PosActor,
    input: &SaleGuestsInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error> {
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !["open", "held"].contains(&sale.state.as_str())
        || repository.payment_started(&sale.id).await?
    {
        return Err(conflict(
            "POS_PAYMENT_STARTED",
            "Guest count is locked after payment starts.",
        )
        .into());
    }
    if !repository.set_sale_guests(input, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(sale.id, Some(input.expected_version + 1)))
}

async fn sale_version<R>(
    actor: &PosActor,
    operation: PosOperation,
    input: &SaleVersionInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !["open", "held"].contains(&sale.state.as_str()) {
        return Err(conflict("POS_SALE_LOCKED", "This bill cannot be edited.").into());
    }
    if repository.payment_started(&sale.id).await? {
        return Err(conflict("POS_PAYMENT_STARTED", "This bill already has a payment.").into());
    }
    if operation == PosOperation::SaleCancel {
        for fulfillment in repository.sale_fulfillments(&sale.id).await? {
            if !["draft", "queued", "cancelled"].contains(&fulfillment.state.as_str()) {
                return Err(conflict(
                    "POS_KITCHEN_ACTIVE",
                    "Cancel the kitchen task and record waste before cancelling the bill.",
                )
                .into());
            }
            if repository
                .fulfillment_shared(&fulfillment.id, &sale.id)
                .await?
            {
                return Err(conflict(
                    "POS_SHARED_KITCHEN",
                    "This kitchen item is on a separate bill. Handle the item first.",
                )
                .into());
            }
            repository.cancel_fulfillment(&fulfillment.id).await?;
        }
        if !repository
            .cancel_sale(&sale.id, input.expected_version, now)
            .await?
        {
            return Err(version_conflict().into());
        }
    } else {
        let state = if operation == PosOperation::SaleHold {
            "held"
        } else {
            "open"
        };
        if !repository
            .set_sale_state(&sale.id, input.expected_version, state, now)
            .await?
        {
            return Err(version_conflict().into());
        }
    }
    Ok(PosResult::new(sale.id, Some(input.expected_version + 1)))
}

fn same_refund_intent(
    kind: &str,
    stored: &PosRefundDetail,
    intent: &[(String, i64, bool)],
    amount_minor: i64,
) -> Result<bool, BusinessError> {
    if stored.kind != kind {
        return Ok(false);
    }
    if kind == "advance" {
        return Ok(stored.amount_minor == amount_minor);
    }
    let mut lines: Vec<(String, i64, bool)> = refund_parts(&stored.lines_json)?
        .iter()
        .map(|part| {
            (
                part.line_id.clone(),
                part.quantity_milli,
                part.restock,
            )
        })
        .collect();
    lines.sort();
    Ok(lines == intent)
}

async fn refund_request<R, H>(
    actor: &PosActor,
    input: &RefundRequestInput,
    repository: &mut R,
    hospitality: &mut H,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    H: PosHospitalityPort,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    let business_date = repository.business_date(&actor.company_id, now).await?;
    if !repository
        .day_writable(&actor.company_id, &sale.branch_id, &business_date)
        .await?
    {
        return Err(day_closed().into());
    }
    if repository
        .prepared_day_close(&actor.company_id, &sale.branch_id, &sale.business_date)
        .await?
    {
        return Err(conflict(
            "POS_DAY_REVIEW_PENDING",
            "Finance must confirm the original day close before a refund can change its source records.",
        )
        .into());
    }
    if hospitality
        .room_charge_exists(&sale.id)
        .await
        .map_err(R::Error::from)?
    {
        return Err(conflict(
            "POS_ROOM_CHARGE_REVERSAL",
            "Reverse this charge on the hotel guest account; it has no POS payment to refund.",
        )
        .into());
    }
    if !["completed", "payment_pending"].contains(&sale.state.as_str()) {
        return Err(conflict("POS_REFUND_SALE", "Bill has no payment.").into());
    }
    if input
        .lines
        .iter()
        .map(|line| line.line_id.as_str())
        .collect::<std::collections::HashSet<_>>()
        .len()
        != input.lines.len()
    {
        return Err(request_invalid("POS_DUPLICATE_LINE", "Duplicate refund item.").into());
    }
    let advance = sale.state != "completed";
    let lines = repository.sale_lines(&sale.id).await?;
    let mut amount = 0i64;
    let mut tax = 0i64;
    let mut snapshots = Vec::new();
    if advance {
        if input.amount_minor.is_none() || !input.lines.is_empty() {
            return Err(request_invalid(
                "POS_ADVANCE_REFUND",
                "Enter an advance payment refund amount without selecting items.",
            )
            .into());
        }
        amount = input.amount_minor.unwrap_or(0);
        if amount == 0 {
            return Err(request_invalid(
                "POS_REFUND_EMPTY",
                "Select an item with a refund amount.",
            )
            .into());
        }
    } else {
        for part in &input.lines {
            let line = lines
                .iter()
                .find(|line| line.id == part.line_id)
                .ok_or_else(|| {
                    request_invalid(
                        "POS_REFUND_QUANTITY",
                        "Refund quantity exceeds the original item.",
                    )
                })?;
            if line.returned_milli + part.quantity_milli > line.quantity_milli {
                return Err(request_invalid(
                    "POS_REFUND_QUANTITY",
                    "Refund quantity exceeds the original item.",
                )
                .into());
            }
            let subtotal = portion(
                line.subtotal_minor,
                line.returned_milli,
                part.quantity_milli,
                line.quantity_milli,
            )?;
            let line_tax = portion(
                line.tax_minor,
                line.returned_milli,
                part.quantity_milli,
                line.quantity_milli,
            )?;
            amount += subtotal + line_tax;
            tax += line_tax;
            snapshots.push(format!(
                "{{\"lineId\":{},\"quantityMilli\":{},\"restock\":{},\"subtotalMinor\":{},\"taxMinor\":{},\"previousReturned\":{}}}",
                serde_json::to_string(&part.line_id).unwrap(),
                part.quantity_milli,
                part.restock,
                subtotal,
                line_tax,
                line.returned_milli
            ));
        }
        if amount <= 0 {
            return Err(request_invalid(
                "POS_REFUND_EMPTY",
                "Select an item with a refund amount.",
            )
            .into());
        }
    }
    let kind = if advance { "advance" } else { "sale" };
    let mut intent: Vec<(String, i64, bool)> = input
        .lines
        .iter()
        .map(|line| (line.line_id.clone(), line.quantity_milli, line.restock))
        .collect();
    intent.sort();
    for stored in repository
        .sale_open_refunds(&actor.company_id, &sale.id)
        .await?
    {
        if stored.sale_id != sale.id {
            continue;
        }
        if stored.company_id != actor.company_id.as_str() {
            return Err(source_invalid().into());
        }
        if !matches!(
            stored.state.as_str(),
            "requested" | "approved" | "processing" | "exception"
        ) {
            continue;
        }
        if same_refund_intent(kind, &stored, &intent, amount)? {
            return Err(conflict(
                "POS_REFUND_PENDING",
                "An identical refund request is already pending for this bill.",
            )
            .into());
        }
    }
    let charge = if !advance {
        match repository.refund_charge_basis(&sale.id).await? {
            Some(source) => Some(refund_service_charge(&source, amount - tax)?),
            None => None,
        }
    } else {
        None
    };
    if let Some(charge) = &charge {
        amount = amount
            .checked_add(charge.total_minor)
            .filter(|v| *v <= 9_007_199_254_740_991)
            .ok_or_else(source_invalid)?;
        tax = tax
            .checked_add(charge.tax_minor)
            .ok_or_else(source_invalid)?;
    }
    let id = repository.new_id().await?;
    if !valid_uuid(&id) {
        return Err(source_invalid().into());
    }
    let snapshots = format!("[{}]", snapshots.join(","));
    repository
        .insert_refund(
            &id,
            &sale,
            input,
            if advance { "advance" } else { "sale" },
            &snapshots,
            amount,
            tax,
            &business_date,
            actor,
            now,
        )
        .await?;
    if let Some(charge) = charge {
        repository
            .save_refund_charge(&id, &sale.id, &charge, now)
            .await?;
    }
    Ok(PosResult::new(id, None))
}

async fn refund_reject<R>(
    actor: &PosActor,
    input: &RefundRejectInput,
    repository: &mut R,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let refund = repository
        .refund(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_refund(actor, &refund)?;
    version_matches(refund.version, input.expected_version)?;
    if refund.state != "requested" {
        return Err(independent_review().into());
    }
    if repository
        .same_person(
            &actor.company_id,
            actor.user_id.as_str(),
            &refund.requested_by,
        )
        .await?
    {
        return Err(independent_review().into());
    }
    if !repository
        .reject_refund(&refund.id, input.expected_version, actor)
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(refund.id, None))
}

async fn catalog_save<R: PosCommandRepository, I: PosInventoryPort>(
    actor: &PosActor,
    input: &CatalogSaveInput,
    repository: &mut R,
    inventory: &mut I,
) -> Result<PosResult, R::Error> {
    actor.require_company_settings()?;
    let mut ids = input.ingredient_ids.clone();
    ids.push(input.product_id.clone());
    ids.sort();
    ids.dedup();
    let active = inventory.setup_products(&actor.company_id, &ids).await?;
    if !active.contains(&input.product_id) {
        return Err(
            request_invalid("POS_PRODUCT_INVALID", "Choose an active Company product.").into(),
        );
    }
    if input.ingredient_ids.iter().any(|id| !active.contains(id)) {
        return Err(request_invalid(
            "POS_INGREDIENT_INVALID",
            "Ingredients must be active Company products.",
        )
        .into());
    }
    if let Some(schedule) = &input.schedule_json {
        let rule = crate::domain::schedule::PosMenuSchedule::parse(schedule)?;
        if let Some(id) = &rule.profile_id {
            let settings = repository
                .settings(&actor.company_id)
                .await?
                .ok_or_else(setup_required)?;
            let profiles = crate::domain::schedule::parse_menu_schedule_profiles(
                &settings.catalogue_schedules_json,
            )?;
            if !profiles.contains_key(id) {
                return Err(request_invalid(
                    "POS_SCHEDULE_PROFILE_REQUIRED",
                    "Choose an existing Company menu schedule profile.",
                )
                .into());
            }
        }
    }
    if let (Some(price), Some(version)) = (input.price_minor, input.expected_product_version) {
        inventory
            .update_catalog_price(&actor.company_id, &input.product_id, price, version)
            .await?;
    }
    if !repository.save_catalog(actor, input).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(
        input.product_id.clone(),
        Some(input.expected_version + 1),
    ))
}

/// TS pos-core.ts:1276-1287. Permission is `pos.configure` via
/// `permissionFor` (`catalog*` prefix, pos-core.ts:996), enforced by the
/// caller before dispatch.
async fn catalog_image<R: PosCommandRepository>(
    actor: &PosActor,
    input: &CatalogImageInput,
    repository: &mut R,
    command_key: &str,
) -> Result<PosResult, R::Error> {
    let current = repository
        .catalog_image_version(&actor.company_id, &input.product_id)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "POS_PRODUCT_INVALID",
                "Catalog not found.",
            )
        })?;
    if current != input.expected_version {
        return Err(version_conflict().into());
    }
    if let Some(branch_id) = &actor.branch_id
        && !repository
            .catalog_in_branch(&actor.company_id, branch_id.as_str(), &input.product_id)
            .await?
    {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "POS_PRODUCT_INVALID",
            "Catalog is outside this Branch.",
        )
        .into());
    }
    repository
        .require_catalog_image_source(actor, &input.product_id, &input.image_id, command_key)
        .await?;
    if !repository
        .set_catalog_image(
            &actor.company_id,
            &input.product_id,
            &input.image_id,
            input.expected_version,
        )
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(input.product_id.clone(), None).acknowledged(
        PosAcknowledgement::CatalogImage {
            image_id: input.image_id.clone(),
        },
    ))
}

/// TS pos-daily.ts:186-196. Permission is `pos.sell` via `permissionFor`
/// fallthrough (pos-core.ts:998), enforced by the caller before dispatch.
/// The TS duplicate message interpolates the existing name; the crate error
/// type carries only static messages, so the name is omitted.
async fn customer_create<R: PosCommandRepository>(
    actor: &PosActor,
    input: &CustomerCreateInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error> {
    let phone_digits: String = input
        .phone
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect();
    if repository
        .pos_customer_duplicate_name(&actor.company_id, &input.name, &phone_digits, &input.email)
        .await?
        .is_some()
    {
        return Err(BusinessError::invalid(
            "POS_CUSTOMER_DUPLICATE",
            "พบลูกค้าที่อาจซ้ำ กรุณาค้นหาและเลือกลูกค้าเดิม",
        )
        .into());
    }
    let customer_id = repository.new_id().await?;
    let settings = repository.settings(&actor.company_id).await?;
    let Some(settings) = settings else {
        return Err(
            conflict("POS_SETUP_REQUIRED", "Configure POS before creating customers").into(),
        );
    };
    let code = format!(
        "POS-{}",
        customer_id.get(..8).unwrap_or(&customer_id)
    );
    let address_json = input
        .address
        .as_ref()
        .map_or_else(|| "{}".to_owned(), |address| address.to_json());
    repository
        .insert_pos_customer(
            &customer_id,
            &actor.company_id,
            &code,
            &input.name,
            &settings.currency,
            (!input.phone.is_empty()).then_some(input.phone.as_str()),
            (!input.email.is_empty()).then_some(input.email.as_str()),
            &address_json,
            now,
        )
        .await?;
    Ok(PosResult::new(customer_id, None).acknowledged(
        PosAcknowledgement::CustomerCreated {
            name: input.name.clone(),
        },
    ))
}

/// TS pos-core.ts:1058-1163 `bootstrapRetail`, step order preserved.
/// Permissions (accounting.prepare + configure + finance.write) are enforced
/// by the caller before dispatch.
async fn settings_bootstrap<R: PosCommandRepository>(
    actor: &PosActor,
    input: &SettingsBootstrapInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error> {
    actor.require_company_settings()?;
    let company = &actor.company_id;
    if !repository.bootstrap_company_exists(company).await? {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "POS_COMPANY_SETTINGS",
            "Company workspace not found",
        )
        .into());
    }
    if repository.bootstrap_settings_exists(company).await? {
        return Err(conflict(
            "POS_ALREADY_CONFIGURED",
            "POS is already configured. Review the detailed POS settings instead.",
        )
        .into());
    }
    let registers = repository.bootstrap_registers(company, &input.mode).await?;
    let Some(commerce) = repository.bootstrap_commerce_settings(company).await? else {
        return Err(conflict(
            "POS_COMMERCE_SETUP_REQUIRED",
            "Set up Commerce and Finance before configuring POS",
        )
        .into());
    };
    let chart_id = commerce.chart_id.clone();
    let currency = commerce.currency.clone();
    let Some(base_currency) = repository
        .bootstrap_chart_currency(&chart_id, company)
        .await?
    else {
        return Err(conflict(
            "POS_COMMERCE_CHART_REQUIRED",
            "Select an active Commerce chart of accounts in Finance first",
        )
        .into());
    };
    if base_currency != currency {
        return Err(BusinessError::invalid(
            "POS_CURRENCY_MISMATCH",
            "Commerce currency must match the chart base currency",
        )
        .into());
    }
    let mut accounts: Vec<(&'static str, String)> = vec![("chartId", chart_id.clone())];
    for default in BOOTSTRAP_COMMERCE_DEFAULTS {
        let account_id = commerce.account_id(default.field);
        let valid = !account_id.is_empty()
            && repository
                .bootstrap_account_exists(account_id, company, &chart_id, default.category, &currency)
                .await?;
        if !valid {
            let message = match default.label {
                "Cash" => "Review the Commerce Cash account in Finance before setting up POS",
                "POS receivables" => {
                    "Review the Commerce POS receivables account in Finance before setting up POS"
                }
                "Revenue" => {
                    "Review the Commerce Revenue account in Finance before setting up POS"
                }
                "Output tax" => {
                    "Review the Commerce Output tax account in Finance before setting up POS"
                }
                "Inventory" => {
                    "Review the Commerce Inventory account in Finance before setting up POS"
                }
                _ => "Review the Commerce Cost of sales account in Finance before setting up POS",
            };
            return Err(conflict("POS_COMMERCE_ACCOUNT_INVALID", message).into());
        }
        accounts.push((default.key, account_id.to_owned()));
    }
    let mut register_id = String::new();
    let mut register_name = String::new();
    let warehouse_id: String;
    let branch_id: String;
    let mut reuse_register = false;
    if !registers.is_empty() {
        let active: Vec<&PosRegister> = registers.iter().filter(|row| row.active).collect();
        if active.is_empty() {
            return Err(conflict(
                "POS_RETAIL_REGISTER_EXISTS",
                "An existing retail register is inactive. Reactivate it in Advanced POS settings first.",
            )
            .into());
        }
        if active.len() > 1 && input.register_id.is_none() {
            return Err(BusinessError::invalid(
                "POS_REGISTER_SELECTION_REQUIRED",
                "Choose which active retail register will use the new POS settings",
            )
            .into());
        }
        let existing = match &input.register_id {
            Some(chosen) => active.iter().find(|row| &row.id == chosen),
            None if active.len() == 1 => Some(&active[0]),
            None => None,
        };
        let Some(existing) = existing else {
            return Err(BusinessError::invalid(
                "POS_REGISTER_INVALID",
                "Choose an active retail register in this Company",
            )
            .into());
        };
        register_id = existing.id.clone();
        register_name = existing.name.clone();
        warehouse_id = existing.warehouse_id.clone();
        branch_id = existing.branch_id.clone();
        reuse_register = true;
        if let Some(chosen) = &input.warehouse_id
            && chosen != &warehouse_id
        {
            return Err(BusinessError::invalid(
                "POS_WAREHOUSE_INVALID",
                "The selected register already uses a different warehouse",
            )
            .into());
        }
        if !repository
            .bootstrap_warehouse_in_branch(&warehouse_id, company, &branch_id)
            .await?
        {
            return Err(conflict(
                "POS_WAREHOUSE_INVALID",
                "The selected register must use an active warehouse in its branch",
            )
            .into());
        }
    } else {
        if input.register_id.is_some() {
            return Err(BusinessError::invalid(
                "POS_REGISTER_INVALID",
                "Choose an active retail register in this Company",
            )
            .into());
        }
        let warehouses = repository.bootstrap_warehouses(company).await?;
        if warehouses.is_empty() {
            return Err(conflict(
                "POS_WAREHOUSE_REQUIRED",
                "Add an active warehouse in Commerce before setting up POS",
            )
            .into());
        }
        warehouse_id = match &input.warehouse_id {
            Some(chosen) => chosen.clone(),
            None if warehouses.len() == 1 => warehouses[0].id.clone(),
            None => String::new(),
        };
        let warehouse = warehouses.iter().find(|row| row.id == warehouse_id);
        if warehouses.len() > 1 && input.warehouse_id.is_none() {
            return Err(BusinessError::invalid(
                "POS_WAREHOUSE_SELECTION_REQUIRED",
                "Choose the warehouse this retail register will use",
            )
            .into());
        }
        let Some(warehouse) = warehouse else {
            return Err(BusinessError::invalid(
                "POS_WAREHOUSE_INVALID",
                "Choose an active warehouse in this Company",
            )
            .into());
        };
        branch_id = warehouse.branch_id.clone();
    }
    let bank_accounts = repository
        .bootstrap_bank_accounts(company, &chart_id, &currency)
        .await?;
    let mut bank_account_id = String::new();
    if bank_accounts.len() > 1 && input.bank_account_id.is_none() {
        return Err(BusinessError::invalid(
            "POS_BANK_ACCOUNT_SELECTION_REQUIRED",
            "Choose which bank account POS transfers will use",
        )
        .into());
    }
    if !bank_accounts.is_empty() {
        bank_account_id = input
            .bank_account_id
            .clone()
            .unwrap_or_else(|| bank_accounts[0].clone());
        if !bank_accounts.iter().any(|id| id == &bank_account_id) {
            return Err(BusinessError::invalid(
                "POS_BANK_ACCOUNT_INVALID",
                "Choose an active bank account in the Commerce chart and currency",
            )
            .into());
        }
    } else if input.bank_account_id.is_some() {
        return Err(BusinessError::invalid(
            "POS_BANK_ACCOUNT_INVALID",
            "No eligible Finance bank account is available for POS transfers",
        )
        .into());
    }
    let mut created: Vec<PosBootstrapAccount> = Vec::new();
    for spec in BOOTSTRAP_ACCOUNT_SPECS {
        if spec.key == "bank" && !bank_account_id.is_empty() {
            accounts.push(("bank", bank_account_id.clone()));
            continue;
        }
        let mut code = spec.code.to_owned();
        let mut suffix = 2;
        while repository
            .bootstrap_account_code_exists(&chart_id, &code)
            .await?
        {
            code = format!("{}-{}", spec.code, suffix);
            suffix += 1;
        }
        let account_id = repository.new_id().await?;
        let is_bank = spec.control_kind == "bank";
        repository
            .insert_bootstrap_account(
                &account_id,
                &chart_id,
                company,
                &code,
                spec.name,
                spec.category,
                is_bank.then_some(currency.as_str()),
                is_bank,
                spec.control_kind,
                now,
            )
            .await?;
        accounts.push((spec.key, account_id.clone()));
        created.push(PosBootstrapAccount {
            id: account_id,
            code,
            name: spec.name.to_owned(),
            category: spec.category.to_owned(),
        });
    }
    if !reuse_register {
        register_id = repository.new_id().await?;
        let base_name = input
            .register_name
            .clone()
            .unwrap_or_else(|| format!("Main {} register", input.mode));
        register_name = base_name.clone();
        let mut suffix = 2;
        while repository
            .bootstrap_register_name_exists(company, &branch_id, &register_name)
            .await?
        {
            register_name = format!("{base_name} {suffix}");
            suffix += 1;
        }
    }
    let mut map = serde_json::Map::new();
    for (key, value) in &accounts {
        map.insert((*key).to_owned(), serde_json::json!(value));
    }
    let accounts_json =
        serde_json::to_string(&serde_json::Value::Object(map)).map_err(|_| source_invalid())?;
    repository
        .insert_bootstrap_settings(company, &currency, &accounts_json)
        .await?;
    if !reuse_register {
        repository
            .insert_bootstrap_register(
                &register_id,
                company,
                &branch_id,
                &warehouse_id,
                &register_name,
                &input.mode,
            )
            .await?;
    }
    repository
        .prepare_bootstrap_accounting(company, &accounts_json, actor.user_id.as_str())
        .await?;
    let bank = accounts
        .iter()
        .find(|(key, _)| *key == "bank")
        .map_or_else(String::new, |(_, value)| value.clone());
    Ok(PosResult::new(actor.company_id.as_str().to_owned(), None).acknowledged(
        PosAcknowledgement::SettingsBootstrapped {
            mode: input.mode.clone(),
            register_id,
            register_name,
            warehouse_id,
            bank_account_id: bank,
            register_reused: reuse_register,
            accounts_created: created,
        },
    ))
}

async fn register_save<R: PosCommandRepository, I: PosInventoryPort>(
    actor: &PosActor,
    input: &RegisterSaveInput,
    repository: &mut R,
    inventory: &mut I,
) -> Result<PosResult, R::Error> {
    let branch = inventory
        .setup_warehouse(&actor.company_id, &input.warehouse_id)
        .await?
        .ok_or_else(|| {
            request_invalid(
                "POS_WAREHOUSE_INVALID",
                "Choose an active Company warehouse.",
            )
        })?;
    if actor
        .branch_id
        .as_ref()
        .is_some_and(|id| id.as_str() != branch)
    {
        return Err(not_found().into());
    }
    let id = match &input.id {
        Some(id) => {
            let register = repository
                .register(&actor.company_id, id)
                .await?
                .ok_or_else(not_found)?;
            scope_register(actor, &register)?;
            if repository.shift_open_exists(id).await? {
                return Err(conflict(
                    "POS_REGISTER_OPEN",
                    "Close the shift before editing the sales point.",
                )
                .into());
            }
            id.clone()
        }
        None => repository.new_id().await?,
    };
    if !repository.save_register(actor, input, &id, &branch).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(id, Some(input.expected_version + 1)))
}

async fn settings_save<R: PosCommandRepository, F: PosFinancePort>(
    actor: &PosActor,
    input: &SettingsSaveInput,
    repository: &mut R,
    finance: &mut F,
) -> Result<PosResult, R::Error> {
    actor.require_company_settings()?;
    let old = repository.settings(&actor.company_id).await?;
    if old.as_ref().map_or(0, |settings| settings.version) != input.expected_version {
        return Err(version_conflict().into());
    }
    finance.validate_settings(&actor.company_id, input).await?;
    let policy = repository.service_policy(&actor.company_id).await?;
    if policy.enabled {
        let account = policy
            .revenue_account_id
            .as_deref()
            .ok_or_else(source_invalid)?;
        let accounts: serde_json::Value =
            serde_json::from_str(&input.accounts_json).map_err(|_| source_invalid())?;
        if accounts["revenue"].as_str() == Some(account) {
            return Err(request_invalid(
                "POS_SERVICE_CHARGE_ACCOUNT_INVALID",
                "Mandatory gratuity requires a separate revenue account.",
            )
            .into());
        }
        finance
            .validate_service_policy_account(
                &actor.company_id,
                accounts["chartId"].as_str().ok_or_else(source_invalid)?,
                &input.currency,
                account,
            )
            .await
            .map_err(R::Error::from)?;
    }

    let configure = actor
        .permissions
        .iter()
        .any(|permission| permission == "pos.configure");
    let enabled = if configure {
        input.enabled
    } else {
        old.as_ref().is_some_and(|settings| settings.enabled)
    };
    let discount = if configure {
        input.cashier_discount_bps
    } else {
        old.as_ref()
            .map_or(0, |settings| settings.cashier_discount_bps)
    };
    if !repository
        .save_settings(actor, input, enabled, discount)
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(
        actor.company_id.as_str().to_owned(),
        Some(input.expected_version + 1),
    )
    .acknowledged(PosAcknowledgement::Prepared))
}

async fn settings_operations<R>(
    actor: &PosActor,
    input: &SettingsOperationsInput,
    repository: &mut R,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    actor.require_company_settings()?;
    let settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    version_matches(settings.version, input.expected_version)?;
    if !repository
        .save_operational_settings(
            &actor.company_id,
            input.expected_version,
            input.enabled,
            input.cashier_discount_bps,
        )
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(
        actor.company_id.as_str().to_owned(),
        Some(input.expected_version + 1),
    ))
}

async fn accounting_approve<R, F>(
    actor: &PosActor,
    input: &AccountingApproveInput,
    repository: &mut R,
    finance: &mut F,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    actor.require_company_settings()?;
    let settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    version_matches(settings.version, input.expected_version)?;
    let prepared_by = settings
        .accounting_prepared_by
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(accounting_review_required)?;
    if repository
        .same_person(&actor.company_id, actor.user_id.as_str(), prepared_by)
        .await?
    {
        return Err(independent_review().into());
    }
    validate_current_service_policy(actor, &settings, repository, finance).await?;
    if !repository
        .approve_accounting(
            &actor.company_id,
            actor.user_id.as_str(),
            input.expected_version,
        )
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(
        actor.company_id.as_str().to_owned(),
        Some(input.expected_version + 1),
    )
    .acknowledged(PosAcknowledgement::AccountingApproved))
}

async fn table_create<R>(
    actor: &PosActor,
    input: &TableCreateInput,
    repository: &mut R,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let register = repository
        .register(&actor.company_id, &input.register_id)
        .await?
        .ok_or_else(not_found)?;
    scope_register(actor, &register)?;
    if repository
        .table_name_exists(&register.id, &input.name)
        .await?
    {
        return Err(request_invalid(
            "POS_TABLE_NAME_EXISTS",
            "A table with this name already exists at this register.",
        )
        .into());
    }
    let id = repository.new_id().await?;
    if !valid_uuid(&id) {
        return Err(source_invalid().into());
    }
    repository
        .insert_table(&id, &register.id, &input.name, input.seats)
        .await?;
    Ok(PosResult::new(id, None))
}

async fn sale_approve_discount<R>(
    actor: &PosActor,
    input: &SaleApproveDiscountInput,
    repository: &mut R,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    let requester = sale
        .discount_requested_by
        .as_deref()
        .unwrap_or(&sale.created_by);
    if repository
        .same_person(&actor.company_id, actor.user_id.as_str(), requester)
        .await?
    {
        return Err(independent_review().into());
    }
    if !repository
        .approve_discount(
            &sale.id,
            input.expected_version,
            actor.user_id.as_str(),
            &input.reason,
        )
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(sale.id, None))
}

/// Parse the stored job payload as an object. TS `json()` throws on
/// malformed JSON; the native port fails closed instead (pos-core.ts:1540).
fn exception_payload_object(
    payload_json: &str,
) -> Result<serde_json::Map<String, serde_json::Value>, BusinessError> {
    let value: serde_json::Value =
        serde_json::from_str(payload_json).map_err(|_| source_invalid())?;
    value.as_object().cloned().ok_or_else(source_invalid)
}

/// Merge the resolution fields into the stored payload, preserving every
/// other stored field exactly as TS object spread does (:1540/:1575).
fn finish_exception_payload(
    mut payload: serde_json::Map<String, serde_json::Value>,
    accounting_date: &str,
    reason: &str,
    user_id: &str,
    refund_instructions_attempts: Option<&[String]>,
    // Outer `None` preserves the stored value untouched (attach spread);
    // `Some(None)` drops the key, as JSON.stringify drops `undefined`.
    provider_attempt_started_at: Option<Option<i64>>,
) -> Result<String, BusinessError> {
    if let Some(attempts) = refund_instructions_attempts {
        payload.insert(
            "refundInstructionsAttempts".into(),
            serde_json::Value::Array(
                attempts
                    .iter()
                    .map(|email| serde_json::json!({ "email": email }))
                    .collect(),
            ),
        );
    }
    match provider_attempt_started_at {
        Some(Some(started_at)) => {
            payload.insert(
                "providerAttemptStartedAt".into(),
                serde_json::json!(started_at),
            );
        }
        Some(None) => {
            payload.remove("providerAttemptStartedAt");
        }
        None => {}
    }
    payload.insert(
        "accountingDate".into(),
        serde_json::Value::String(accounting_date.to_owned()),
    );
    payload.insert(
        "resolutionReason".into(),
        serde_json::Value::String(reason.to_owned()),
    );
    payload.insert(
        "resolvedBy".into(),
        serde_json::Value::String(user_id.to_owned()),
    );
    serde_json::to_string(&serde_json::Value::Object(payload)).map_err(|_| source_invalid())
}

/// Stored refund instruction attempts (TS :1561). Absent or null means no
/// prior correction; any other malformed shape is a corrupt payload.
fn payload_attempt_emails(
    payload: &serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<String>, BusinessError> {
    match payload.get("refundInstructionsAttempts") {
        None | Some(serde_json::Value::Null) => Ok(Vec::new()),
        Some(serde_json::Value::Array(entries)) => entries
            .iter()
            .map(|entry| {
                entry
                    .as_object()
                    .and_then(|object| object.get("email"))
                    .and_then(serde_json::Value::as_str)
                    .filter(|email| !email.is_empty() && email.chars().count() <= 254)
                    .map(str::to_owned)
                    .ok_or_else(source_invalid)
            })
            .collect(),
        Some(_) => Err(source_invalid()),
    }
}

/// Retained TS job kinds plus the native kinds whose `record_id` is the
/// payment or refund-payment id (verified at the native enqueue sites).
/// Native check/cancel action records embed the payment id in their
/// payload snapshot instead; `exception_payment_id` derives it.
fn exception_is_refund_kind(kind: &str) -> bool {
    matches!(
        kind,
        "refund" | "stripe_native_refund" | "stripe_native_check_refund"
    )
}
fn exception_is_checkout_kind(kind: &str) -> bool {
    matches!(
        kind,
        "checkout"
            | "stripe_native_checkout"
            | "stripe_native_promptpay"
            | "stripe_native_check_payment"
            | "stripe_native_cancel"
    )
}
/// Payment id behind an exception job. Legacy kinds store it as the job
/// record; native action kinds store `{payment}:action:{version}` records
/// (adapters/commands.rs queue_stripe_action) and embed the payment in
/// their strict payload snapshot. Derive fail-closed from that snapshot.
fn exception_payment_id(actor: &PosActor, job: &PosExceptionJob) -> Result<String, BusinessError> {
    if !matches!(
        job.kind.as_str(),
        "stripe_native_check_payment" | "stripe_native_cancel"
    ) {
        return Ok(job.record_id.clone());
    }
    let payload: serde_json::Value = serde_json::from_str(&job.payload_json).map_err(|_| {
        request_invalid(
            "POS_PROVIDER_TYPE",
            "Reference does not match the record type.",
        )
    })?;
    let payment = payload
        .get("work")
        .and_then(|work| work.get("payment"))
        .ok_or_else(|| {
            request_invalid(
                "POS_PROVIDER_TYPE",
                "Reference does not match the record type.",
            )
        })?;
    if payment.get("companyId").and_then(serde_json::Value::as_str)
        != Some(actor.company_id.as_str())
    {
        return Err(request_invalid(
            "POS_PROVIDER_TYPE",
            "Reference does not match the record type.",
        ));
    }
    payment
        .get("paymentId")
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty() && id.chars().count() <= 200)
        .map(str::to_owned)
        .ok_or_else(|| {
            request_invalid(
                "POS_PROVIDER_TYPE",
                "Reference does not match the record type.",
            )
        })
}
fn exception_is_native_kind(kind: &str) -> bool {
    kind.starts_with("stripe_native_")
}

async fn exception_attach_provider<R, F>(
    actor: &PosActor,
    input: &ExceptionAttachProviderInput,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    // TS pos-core.ts:1519-1526, in the retained order.
    actor.require_company_settings()?;
    let job = repository
        .exception_job(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    actor.require_finance_approve(now)?;
    finance
        .open_period(&actor.company_id, &input.accounting_date)
        .await?;
    if exception_is_refund_kind(&job.kind)
        && (input.provider_id.starts_with("re_") || input.provider_id.starts_with("pyr_"))
    {
        if !repository
            .bind_refund_payment_provider(&job.record_id, &input.provider_id)
            .await?
        {
            return Err(conflict(
                "POS_PROVIDER_ALREADY_BOUND",
                "Record is already linked to Stripe.",
            )
            .into());
        }
    } else if exception_is_checkout_kind(&job.kind) && input.provider_id.starts_with("cs_") {
        let payment_id = exception_payment_id(actor, &job)?;
        if !repository
            .bind_payment_provider(&payment_id, &input.provider_id)
            .await?
        {
            return Err(conflict(
                "POS_PROVIDER_ALREADY_BOUND",
                "Record is already linked to Stripe.",
            )
            .into());
        }
        repository
            .enqueue_exception_check_payment(actor, &job.id, &payment_id, &input.provider_id, now)
            .await?;
    } else {
        return Err(request_invalid(
            "POS_PROVIDER_TYPE",
            "Reference does not match the record type.",
        )
        .into());
    }
    // Native payloads are strict worker contracts (deny_unknown_fields);
    // requeue them byte-identical and let the command audit carry the
    // resolution. Legacy TS payloads take the retained merge (:1540).
    let payload = if exception_is_native_kind(&job.kind) {
        job.payload_json.clone()
    } else {
        finish_exception_payload(
            exception_payload_object(&job.payload_json)?,
            &input.accounting_date,
            &input.reason,
            actor.user_id.as_str(),
            None,
            None,
        )?
    };
    repository
        .reset_exception_job(&job.id, &payload, false)
        .await?;
    Ok(PosResult::new(job.id, None))
}

async fn exception_retry<R, F>(
    actor: &PosActor,
    input: &ExceptionRetryInput,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    // TS pos-core.ts:1544-1575, in the retained order.
    actor.require_company_settings()?;
    let job = repository
        .exception_job(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    if exception_is_refund_kind(&job.kind) {
        actor.require_approve(now)?;
    } else {
        actor.require_finance_approve(now)?;
    }
    finance
        .open_period(&actor.company_id, &input.accounting_date)
        .await?;
    let native = exception_is_native_kind(&job.kind);
    let payload = if native {
        serde_json::Map::new()
    } else {
        exception_payload_object(&job.payload_json)?
    };
    // Native corrections live in the strict Refund payload field; only
    // the create-refund kind can carry them (a check-refund job already
    // has a provider refund, so its email lock below still applies).
    let mut native_attempts: Option<Vec<String>> = None;
    if native
        && let Ok(parsed) =
            serde_json::from_str::<crate::application::stripe::StripeWorkPayload>(&job.payload_json)
        && parsed.validate().is_ok()
        && let crate::application::stripe::StripeWork::Refund {
            refund_instructions_attempts: attempts,
            ..
        } = &parsed.work
    {
        native_attempts = Some(attempts.clone());
    }
    let mut native_corrected_payload: Option<String> = None;
    let mut refund_instructions_attempts: Option<Vec<String>> = None;
    if let Some(email) = &input.refund_instructions_email {
        actor.require_finance_approve(now)?;
        if native && native_attempts.is_none() {
            return Err(conflict(
                "POS_PROVIDER_LOOKUP_REQUIRED",
                "Review the refund with Stripe before another email correction.",
            )
            .into());
        }
        let email_locked = || {
            conflict(
                "POS_REFUND_EMAIL_LOCKED",
                "Only an approved PromptPay refund with a rejected instruction email and no provider refund can be corrected.",
            )
        };
        let facts = repository
            .refund_payment_facts(&job.record_id, &actor.company_id)
            .await?
            .ok_or_else(email_locked)?;
        if !exception_is_refund_kind(&job.kind)
            || job.last_error.as_deref() != Some("POS_PROVIDER_REFUND_EMAIL_RESTRICTED")
            || facts.method != "stripe_promptpay"
            || facts.provider_id.is_some()
            || facts.payout_state != "requested"
            || facts.refund_state != "processing"
        {
            return Err(email_locked().into());
        }
        if input.expected_refund_version != Some(facts.refund_version) {
            return Err(version_conflict().into());
        }
        let mut attempts = if native {
            native_attempts.clone().ok_or_else(|| {
                conflict(
                    "POS_PROVIDER_LOOKUP_REQUIRED",
                    "Review the refund with Stripe before another email correction.",
                )
            })?
        } else {
            payload_attempt_emails(&payload)?
        };
        if attempts.len() >= 10 {
            return Err(conflict(
                "POS_PROVIDER_LOOKUP_REQUIRED",
                "Review the refund with Stripe before another email correction.",
            )
            .into());
        }
        let current = attempts.last().or(facts.payer_email.as_ref());
        if current == Some(email) {
            return Err(conflict(
                "POS_REFUND_EMAIL_UNCHANGED",
                "The instruction email is unchanged. Retry without a replacement after Stripe permits that recipient.",
            )
            .into());
        }
        attempts.push(email.clone());
        refund_instructions_attempts = Some(attempts);
        repository.touch_refund(&facts.refund_id).await?;
        if native {
            // Rewrite the strict native payload with the appended
            // correction; every other field stays byte-equivalent in
            // meaning and the worker replays attempts in order.
            let mut parsed = serde_json::from_str::<crate::application::stripe::StripeWorkPayload>(
                &job.payload_json,
            )
            .map_err(|_| {
                conflict(
                    "POS_PROVIDER_LOOKUP_REQUIRED",
                    "Review the refund with Stripe before another email correction.",
                )
            })?;
            match &mut parsed.work {
                crate::application::stripe::StripeWork::Refund {
                    refund_instructions_attempts: stored,
                    ..
                } => stored.push(email.clone()),
                _ => {
                    return Err(conflict(
                        "POS_PROVIDER_LOOKUP_REQUIRED",
                        "Review the refund with Stripe before another email correction.",
                    )
                    .into());
                }
            }
            parsed.validate()?;
            native_corrected_payload =
                Some(serde_json::to_string(&parsed).map_err(|_| source_invalid())?);
        }
    }
    let mut provider_attempt_started_at = payload
        .get("providerAttemptStartedAt")
        .and_then(serde_json::Value::as_i64);
    if exception_is_refund_kind(&job.kind)
        && repository
            .retry_failed_refund_payment(&job.record_id)
            .await?
    {
        provider_attempt_started_at = Some(now.get());
    }
    let merged = if native {
        native_corrected_payload.unwrap_or_else(|| job.payload_json.clone())
    } else {
        finish_exception_payload(
            payload,
            &input.accounting_date,
            &input.reason,
            actor.user_id.as_str(),
            refund_instructions_attempts.as_deref(),
            Some(provider_attempt_started_at),
        )?
    };
    repository
        .reset_exception_job(&job.id, &merged, true)
        .await?;
    Ok(PosResult::new(job.id, None))
}

async fn settlement_refresh<R, F>(
    actor: &PosActor,
    input: &SettlementRefreshInput,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    // TS pos-core.ts:1461-1471, in the retained order. The command gate
    // already required finance.approve (permissionFor, :998); the worker
    // revalidates it before any provider read.
    actor.require_company_settings()?;
    let connection = repository
        .stripe_connection_facts(&actor.company_id)
        .await?
        .ok_or_else(|| {
            conflict(
                "POS_CONNECTION_MISSING",
                "Connect the company Stripe account first.",
            )
        })?;
    version_matches(connection.version, input.expected_version)?;
    finance
        .open_period(&actor.company_id, &input.accounting_date)
        .await?;
    let sync_id = repository
        .queue_stripe_balance_sync(
            actor,
            input,
            &connection.account_id,
            connection.livemode,
            now,
        )
        .await?;
    if !valid_uuid(&sync_id) {
        return Err(source_invalid().into());
    }
    Ok(
        PosResult::new(sync_id, None).acknowledged(PosAcknowledgement::ProviderQueued {
            operation: PosOperation::SettlementRefresh.as_str().into(),
        }),
    )
}

async fn settlement_map_external<R, F>(
    actor: &PosActor,
    input: &SettlementMapExternalInput,
    repository: &mut R,
    finance: &mut F,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    // TS pos-core.ts:1473-1495, in the retained order. The command gate
    // already required finance.approve (permissionFor, :998).
    actor.require_company_settings()?;
    let item = repository
        .unmapped_settlement(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    version_matches(item.version, input.expected_version)?;
    let settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    let accounts: serde_json::Value =
        serde_json::from_str(&settings.accounts_json).map_err(|_| source_invalid())?;
    let account = |name: &str| {
        accounts
            .get(name)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let details: serde_json::Value =
        serde_json::from_str(&item.details_json).map_err(|_| source_invalid())?;
    let net = details
        .get("net")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(source_invalid)?;
    let journal_net = finance
        .manual_journal_net(
            &actor.company_id,
            &input.journal_id,
            &item.currency,
            &account("stripe"),
        )
        .await?;
    if journal_net != Some(net)
        || repository
            .settlement_by_journal(&input.journal_id)
            .await?
            .is_some()
    {
        return Err(conflict(
            "POS_EXTERNAL_JOURNAL_MISMATCH",
            "Select an approved journal with the matching net amount in the Stripe receivables account, and one that has not already been matched.",
        )
        .into());
    }
    let manual_payout = item.kind == "payout"
        && details
            .get("manualPayout")
            .and_then(serde_json::Value::as_bool)
            == Some(true);
    let state = if manual_payout {
        let bank_net = finance
            .journal_line_net(&input.journal_id, &account("bank"))
            .await?;
        let status = details
            .get("status")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if status != "paid" || net != -item.amount_minor || bank_net != item.amount_minor {
            return Err(conflict(
                "POS_EXTERNAL_JOURNAL_MISMATCH",
                "The approved manual payout journal must debit the configured bank account for the verified net payout amount.",
            )
            .into());
        }
        "paid"
    } else {
        "mapped"
    };
    repository
        .mark_settlement_journal(state, &input.journal_id, &item.id)
        .await?;
    Ok(PosResult::new(item.id, None))
}

async fn settlement_match<R, F>(
    actor: &PosActor,
    input: &SettlementMatchInput,
    repository: &mut R,
    finance: &mut F,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    // TS pos-core.ts:1497-1517, in the retained order. The command gate
    // already required finance.approve (permissionFor, :998).
    actor.require_company_settings()?;
    let settlement = repository
        .paid_payout_settlement(&actor.company_id, &input.id)
        .await?;
    let settlement = match settlement {
        Some(settlement) if settlement.bank_transaction_id.is_none() => settlement,
        _ => return Err(conflict("POS_PAYOUT_MATCHED", "Unreconciled payout not found.").into()),
    };
    version_matches(settlement.version, input.expected_version)?;
    let journal_id = settlement.journal_id.clone().unwrap_or_default();
    if finance.bank_match_target_exists(&journal_id).await? {
        return Err(conflict(
            "POS_CASH_JOURNAL_ALREADY_MATCHED",
            "Reverse the confirmed Finance bank match before confirming this payout bank evidence.",
        )
        .into());
    }
    let bank = finance
        .bank_transaction(&actor.company_id, &input.bank_transaction_id)
        .await?;
    let bank = match bank {
        Some(bank)
            if bank.version == input.bank_version
                && (bank.match_status == "unmatched" || bank.match_status == "proposed")
                && bank.currency == settlement.currency
                && bank.amount_minor == settlement.amount_minor =>
        {
            bank
        }
        _ => {
            return Err(conflict(
                "POS_BANK_MISMATCH",
                "Bank amount, currency, or status does not match the payout.",
            )
            .into());
        }
    };
    let bank_net = finance
        .journal_line_net(&journal_id, &bank.bank_account)
        .await?;
    if bank_net != settlement.amount_minor {
        return Err(conflict(
            "POS_BANK_ACCOUNT",
            "Bank account net amount must match the account receiving the payout.",
        )
        .into());
    }
    finance.match_bank_payout(&bank.id, &settlement.id).await?;
    repository
        .link_settlement_bank(&bank.id, &settlement.id)
        .await?;
    Ok(PosResult::new(settlement.id, None))
}

fn scope_reversal_request(
    actor: &PosActor,
    request: &PosRoomChargeReversalRequestFacts,
) -> Result<(), BusinessError> {
    if request.company_id != actor.company_id.as_str()
        || actor
            .branch_id
            .as_ref()
            .is_some_and(|branch| request.branch_id != branch.as_str())
    {
        return Err(not_found());
    }
    Ok(())
}

fn waste_account(accounts_json: &str) -> Result<String, BusinessError> {
    let value: serde_json::Value =
        serde_json::from_str(accounts_json).map_err(|_| source_invalid())?;
    value
        .get("waste")
        .and_then(serde_json::Value::as_str)
        .filter(|account| !account.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            request_invalid(
                "POS_ACCOUNT_INVALID",
                "Configured POS accounts are incomplete.",
            )
        })
}

fn room_charge_restock_valid(lines: &[PosRoomChargeLineFacts], ids: &[String]) -> bool {
    ids.iter().all(|id| {
        lines.iter().any(|line| {
            line.id == *id && line.kind == "stock" && line.fulfillment_state == "delivered"
        })
    })
}

async fn room_charge_reversal_request<R, H>(
    actor: &PosActor,
    input: &RoomChargeReversalRequestInput,
    repository: &mut R,
    hospitality: &mut H,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    H: PosHospitalityPort,
{
    // TS pos-core.ts:1170-1189, in the retained order. The command gate
    // already required pos.sell (permissionFor, :990).
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    let source_key = format!("pos:{}:{}", sale.id, sale.id);
    let source = hospitality
        .pms_source_property(&actor.company_id, &source_key, &sale.branch_id)
        .await
        .map_err(R::Error::from)?;
    let property = hospitality
        .pms_property(&actor.company_id, &input.property_id)
        .await
        .map_err(R::Error::from)?;
    let property = match (&source, &property) {
        (Some(source), Some(property))
            if source.property_id == input.property_id && property.branch_id == sale.branch_id =>
        {
            property
        }
        _ => {
            return Err(conflict(
                "POS_ROOM_CHARGE_MISSING",
                "The linked hotel charge was not found.",
            )
            .into());
        }
    };
    if property.version != input.expected_property_version {
        return Err(conflict(
            "PMS_VERSION_CONFLICT",
            "Hotel data changed. Reload and request again.",
        )
        .into());
    }
    if sale.state != "completed"
        || repository.room_charge_reversal_by_sale(&sale.id).await?
        || repository.sale_has_any_payment(&sale.id).await?
    {
        return Err(conflict(
            "POS_ROOM_CHARGE_REVERSED",
            "Only an unreversed full room charge can be requested.",
        )
        .into());
    }
    if repository.pending_reversal_request(&sale.id).await? {
        return Err(conflict(
            "POS_REVERSAL_PENDING",
            "Review or reject the existing reversal request first.",
        )
        .into());
    }
    let lines = repository.room_charge_lines(&sale.id).await?;
    let duplicate = input.restock_line_ids.iter().any(|id| {
        input
            .restock_line_ids
            .iter()
            .filter(|other| *other == id)
            .count()
            > 1
    });
    if duplicate || !room_charge_restock_valid(&lines, &input.restock_line_ids) {
        return Err(request_invalid(
            "POS_RETURN_NOT_STOCK",
            "Select each delivered stock item at most once.",
        )
        .into());
    }
    let request_id = repository.new_id().await?;
    if !valid_uuid(&request_id) {
        return Err(source_invalid().into());
    }
    let restocked_json =
        serde_json::to_string(&input.restock_line_ids).map_err(|_| source_invalid())?;
    repository
        .insert_reversal_request(
            &PosRoomChargeReversalRequestFacts {
                id: request_id.clone(),
                sale_id: sale.id.clone(),
                company_id: actor.company_id.as_str().to_owned(),
                branch_id: sale.branch_id.clone(),
                property_id: input.property_id.clone(),
                sale_version: input.expected_version,
                property_version: input.expected_property_version,
                amount_minor: sale.total_minor,
                reason: input.reason.clone(),
                restock_line_ids_json: restocked_json,
                state: "requested".to_owned(),
                requested_by: actor.user_id.as_str().to_owned(),
                pos_approved_by: None,
                version: 1,
            },
            now,
        )
        .await?;
    Ok(
        PosResult::new(request_id, Some(1)).acknowledged(PosAcknowledgement::RoomChargeRequested {
            sale_id: sale.id.clone(),
        }),
    )
}

struct RoomAccounts {
    chart_id: String,
    inventory: String,
    waste: String,
    cogs: String,
}

async fn assert_hotel_and_pos_day<R, H>(
    actor: &PosActor,
    repository: &mut R,
    hospitality: &mut H,
    sale: &PosSale,
    date: &str,
) -> Result<(), R::Error>
where
    R: PosCommandRepository,
    H: PosHospitalityPort,
{
    // TS assertHotelDay + assertPosDayWritable (pos-core.ts:1332-1333).
    let register = repository
        .register(&actor.company_id, &sale.register_id)
        .await?;
    if let Some(property_id) = register.and_then(|register| register.property_id)
        && !hospitality
            .hotel_day_open(&actor.company_id, &property_id, &sale.branch_id, date)
            .await
            .map_err(R::Error::from)?
    {
        return Err(day_closed().into());
    }
    if !repository
        .day_writable(&actor.company_id, &sale.branch_id, date)
        .await?
    {
        return Err(day_closed().into());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn execute_room_charge_reversal<R, F, I, H>(
    actor: &PosActor,
    sale: &PosSale,
    request: &PosRoomChargeReversalRequestFacts,
    approved_reason: &str,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    hospitality: &mut H,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
    H: PosHospitalityPort,
{
    // TS sale.reverse_room_charge execution (pos-core.ts:1334-1376) reached
    // through the approve_pms rewrite (:1214-1217). The caller already
    // verified the sale still matches the request snapshot.
    if repository
        .prepared_day_close(&actor.company_id, &sale.branch_id, &sale.business_date)
        .await?
    {
        return Err(conflict(
            "POS_DAY_REVIEW_PENDING",
            "Finance must confirm the original day close before a room-charge correction can change its source records.",
        )
        .into());
    }
    let today = repository.business_date(&actor.company_id, now).await?;
    assert_hotel_and_pos_day(actor, repository, hospitality, sale, &today).await?;
    if sale.state != "completed" || repository.room_charge_reversal_by_sale(&sale.id).await? {
        return Err(conflict(
            "POS_ROOM_CHARGE_REVERSED",
            "This room charge is already reversed or the bill is not complete.",
        )
        .into());
    }
    if repository.sale_has_any_payment(&sale.id).await? {
        return Err(conflict(
            "POS_ROOM_CHARGE_PAYMENT",
            "This bill has POS payments and cannot use room-charge reversal.",
        )
        .into());
    }
    let source_key = format!("pos:{}:{}", sale.id, sale.id);
    let source = hospitality
        .pms_source_property(&actor.company_id, &source_key, &sale.branch_id)
        .await
        .map_err(R::Error::from)?;
    if source.as_ref().map(|source| source.property_id.as_str())
        != Some(request.property_id.as_str())
    {
        return Err(conflict(
            "POS_ROOM_CHARGE_MISSING",
            "The linked hotel charge was not found.",
        )
        .into());
    }
    let restock_line_ids: Vec<String> =
        serde_json::from_str(&request.restock_line_ids_json).map_err(|_| source_invalid())?;
    if restock_line_ids
        .iter()
        .any(|id| restock_line_ids.iter().filter(|other| *other == id).count() > 1)
    {
        return Err(
            request_invalid("POS_DUPLICATE_LINE", "Select each restocked line once.").into(),
        );
    }
    let lines = repository.room_charge_lines(&sale.id).await?;
    if !room_charge_restock_valid(&lines, &restock_line_ids) {
        return Err(request_invalid(
            "POS_RETURN_NOT_STOCK",
            "Only delivered stock items can be restocked.",
        )
        .into());
    }
    let reversal = hospitality
        .reverse_room_charge(
            actor,
            &PosRoomChargeReverseRequest {
                property_id: request.property_id.clone(),
                source_key: source_key.clone(),
                expected_property_version: request.property_version,
                reason: request.reason.clone(),
                total: sale.total_minor,
            },
        )
        .await
        .map_err(R::Error::from)?;
    let date = reversal.business_date.clone();
    assert_hotel_and_pos_day(actor, repository, hospitality, sale, &date).await?;
    finance
        .open_period(&actor.company_id, &date)
        .await
        .map_err(R::Error::from)?;
    let mut settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    settings.accounts_json = sale.accounts_json.clone();
    let base = refund_accounts(&settings)?;
    let accounts = RoomAccounts {
        chart_id: base.chart_id,
        inventory: base.inventory,
        waste: waste_account(&sale.accounts_json)?,
        cogs: base.cogs,
    };
    let mut restored = 0i64;
    let mut wasted = 0i64;
    for line in &lines {
        let prior = repository
            .line_returned_before(&line.fulfillment_id, &line.id)
            .await?;
        let cost = portion(
            line.fulfillment_cost,
            prior,
            line.quantity_milli,
            line.fulfillment_quantity,
        )?;
        if restock_line_ids.contains(&line.id) {
            inventory
                .queue_return(&[crate::domain::commands::PosReturnPart {
                    fulfillment_id: line.fulfillment_id.clone(),
                    warehouse_id: line.warehouse_id.clone(),
                    product_id: line.product_id.clone(),
                    quantity_milli: line.quantity_milli,
                    expected_value_minor: cost,
                }])
                .await
                .map_err(R::Error::from)?;
            let move_id = repository.new_id().await?;
            if !valid_uuid(&move_id) {
                return Err(source_invalid().into());
            }
            repository
                .insert_stock_return(
                    &move_id,
                    actor.company_id.as_str(),
                    &line.fulfillment_id,
                    &line.warehouse_id,
                    &line.product_id,
                    line.quantity_milli,
                    cost,
                    &date,
                    &sale.id,
                    &sale.number,
                    now,
                )
                .await?;
            restored = restored.checked_add(cost).ok_or_else(|| {
                request_invalid("POS_COMMAND_INVALID", "Review the POS money amount.")
            })?;
        } else {
            wasted = wasted.checked_add(cost).ok_or_else(|| {
                request_invalid("POS_COMMAND_INVALID", "Review the POS money amount.")
            })?;
        }
    }
    if restored > 0 || wasted > 0 {
        let mut journal_lines = Vec::new();
        if restored > 0 {
            journal_lines.push(PosJournalLine {
                account_id: accounts.inventory.clone(),
                debit: restored,
                credit: 0,
            });
            journal_lines.push(PosJournalLine {
                account_id: accounts.cogs.clone(),
                debit: 0,
                credit: restored,
            });
        }
        if wasted > 0 {
            journal_lines.push(PosJournalLine {
                account_id: accounts.waste.clone(),
                debit: wasted,
                credit: 0,
            });
            journal_lines.push(PosJournalLine {
                account_id: accounts.cogs.clone(),
                debit: 0,
                credit: wasted,
            });
        }
        finance
            .post_journal(&PosJournalRequest {
                company_id: actor.company_id.clone(),
                branch_id: Some(
                    RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?,
                ),
                chart_id: accounts.chart_id.clone(),
                currency: sale.currency.clone(),
                business_date: date.clone(),
                source_key: format!("room-reversal:{}", sale.id),
                source_id: sale.id.clone(),
                actor_id: actor.user_id.clone(),
                lines: journal_lines,
                now,
            })
            .await
            .map_err(R::Error::from)?;
    }
    let restocked_json = serde_json::to_string(&restock_line_ids).map_err(|_| source_invalid())?;
    repository
        .insert_room_charge_reversal(
            &sale.id,
            &actor.company_id,
            &request.property_id,
            &reversal.entry_id,
            &reversal.reversal_entry_id,
            &request.reason,
            &restocked_json,
            restored,
            wasted,
            actor.user_id.as_str(),
            now,
        )
        .await?;
    finance
        .capture_reversal_money(
            &PosSaleMoneyRequest {
                company_id: actor.company_id.clone(),
                source_type: "pos_room_charge_reversal".to_owned(),
                source_id: sale.id.clone(),
                amount_kind: "total".to_owned(),
                transaction_date: date.clone(),
                currency: sale.currency.clone(),
                currency_scale: 2,
                amount_units: sale.total_minor,
                now,
            },
            "pos_sale",
            &sale.id,
            "total",
        )
        .await
        .map_err(R::Error::from)?;
    repository.touch_sale_after_reversal(&sale.id, now).await?;
    repository
        .review_reversal_request(
            &request.id,
            "approved",
            actor.user_id.as_str(),
            approved_reason,
            now,
        )
        .await?;
    Ok(PosResult::new(request.id.clone(), None).acknowledged(
        PosAcknowledgement::RoomChargeReversed {
            sale_id: sale.id.clone(),
            reversal_entry_id: reversal.reversal_entry_id.clone(),
            restored_cost_minor: restored,
            wasted_cost_minor: wasted,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
async fn room_charge_reversal_review<R, F, I, H>(
    actor: &PosActor,
    operation: PosOperation,
    input: &RoomChargeReversalReviewInput,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    hospitality: &mut H,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
    H: PosHospitalityPort,
{
    // TS pos-core.ts:1191-1217, in the retained order. The command gate
    // already required pos.approve (POS stages) or pms.approve (PMS stages).
    let request = repository
        .reversal_request_locked(&input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_reversal_request(actor, &request)?;
    version_matches(request.version, input.expected_version)?;
    let pms = matches!(
        operation,
        PosOperation::RoomChargeReversalApprovePms | PosOperation::RoomChargeReversalRejectPms
    );
    let reject = matches!(
        operation,
        PosOperation::RoomChargeReversalRejectPos | PosOperation::RoomChargeReversalRejectPms
    );
    if (!pms && request.state != "requested") || (pms && request.state != "pos_approved") {
        return Err(conflict(
            "POS_REVERSAL_STAGE",
            "Complete POS approval before PMS approval.",
        )
        .into());
    }
    let sale = repository
        .sale(&actor.company_id, &request.sale_id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    let charge_actor = repository.sale_charge_actor(&sale.id).await?;
    let same_requested = repository
        .same_person(
            &actor.company_id,
            actor.user_id.as_str(),
            &request.requested_by,
        )
        .await?;
    let same_creator = repository
        .same_person(&actor.company_id, actor.user_id.as_str(), &sale.created_by)
        .await?;
    let same_charge = match &charge_actor {
        Some(other) => {
            repository
                .same_person(&actor.company_id, actor.user_id.as_str(), other)
                .await?
        }
        None => false,
    };
    let same_pos_approver = match (&request.pos_approved_by, pms) {
        (Some(other), true) => {
            repository
                .same_person(&actor.company_id, actor.user_id.as_str(), other)
                .await?
        }
        _ => false,
    };
    if same_requested || same_creator || same_charge || same_pos_approver {
        return Err(independent_review().into());
    }
    if reject {
        repository
            .review_reversal_request(
                &input.id,
                "rejected",
                actor.user_id.as_str(),
                &input.reason,
                now,
            )
            .await?;
        return Ok(
            PosResult::new(input.id.clone(), Some(input.expected_version + 1)).acknowledged(
                PosAcknowledgement::RoomChargeReviewed {
                    sale_id: sale.id.clone(),
                    state: "rejected".to_owned(),
                },
            ),
        );
    }
    if sale.version != request.sale_version || sale.total_minor != request.amount_minor {
        return Err(conflict(
            "POS_REVERSAL_STALE",
            "The bill changed. Reject this request and request again.",
        )
        .into());
    }
    let property = hospitality
        .pms_property(&actor.company_id, &request.property_id)
        .await
        .map_err(R::Error::from)?;
    match &property {
        Some(property)
            if property.version == request.property_version && property.state == "open" => {}
        _ => {
            return Err(conflict(
                "POS_REVERSAL_STALE",
                "Hotel data changed. Reject this request and request again.",
            )
            .into());
        }
    }
    if !pms {
        repository
            .review_reversal_request(
                &input.id,
                "pos_approved",
                actor.user_id.as_str(),
                &input.reason,
                now,
            )
            .await?;
        return Ok(
            PosResult::new(input.id.clone(), Some(input.expected_version + 1)).acknowledged(
                PosAcknowledgement::RoomChargeReviewed {
                    sale_id: sale.id.clone(),
                    state: "pos_approved".to_owned(),
                },
            ),
        );
    }
    execute_room_charge_reversal(
        actor,
        &sale,
        &request,
        &input.reason,
        repository,
        finance,
        inventory,
        hospitality,
        now,
    )
    .await
}

async fn sale_reverse_room_charge<R>(
    actor: &PosActor,
    input: &SaleReverseRoomChargeInput,
    repository: &mut R,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    // TS pos-core.ts:1328-1329: a direct call has no approved reversal id
    // (only the approve_pms rewrite sets one), so it always fails here.
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    Err(conflict(
        "POS_REVERSAL_WORKFLOW_REQUIRED",
        "Independent POS and PMS approvals are required.",
    )
    .into())
}

#[allow(clippy::too_many_arguments)]
async fn sale_charge_to_room<R, F, I, H>(
    actor: &PosActor,
    input: &SaleChargeToRoomInput,
    stock: Option<&[PosStockRow]>,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    hospitality: &mut H,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
    H: PosHospitalityPort,
{
    // TS pos-core.ts:1380-1430, in the retained order (the production pilot
    // gate at :1381 has no environment port in the native application; see
    // the lane report). The command gate already required pos.sell.
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    assert_hotel_and_pos_day(
        actor,
        repository,
        hospitality,
        &sale,
        &sale.business_date.clone(),
    )
    .await?;
    if !matches!(sale.state.as_str(), "open" | "held") {
        return Err(conflict(
            "POS_SALE_LOCKED",
            "Only an unpaid bill can be charged to a room.",
        )
        .into());
    }
    let linked_register = repository
        .register(&actor.company_id, &sale.register_id)
        .await?;
    match &linked_register {
        Some(register)
            if register.mode == "restaurant"
                && register.property_id.as_deref() == Some(input.property_id.as_str()) => {}
        _ => {
            return Err(conflict(
                "POS_ROOM_CHARGE_REGISTER",
                "Only restaurant bills can be charged to a room.",
            )
            .into());
        }
    }
    let shift = repository.shift(&actor.company_id, &sale.shift_id).await?;
    match &shift {
        Some(shift) if shift.state == "open" => {}
        _ => {
            return Err(conflict("POS_SHIFT_CLOSED", "Cash session is closed.").into());
        }
    }
    let settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    if settings
        .accounting_approved_by
        .as_deref()
        .is_none_or(|approved| approved.is_empty())
    {
        return Err(accounting_review_required().into());
    }
    if !settings.enabled {
        return Err(conflict("POS_DISABLED", "New transactions are temporarily paused.").into());
    }
    if repository.sale_has_any_payment(&sale.id).await? {
        return Err(conflict(
            "POS_PAYMENT_STARTED",
            "Room charge requires the full unpaid bill.",
        )
        .into());
    }
    let lines = repository.sale_lines(&sale.id).await?;
    if lines.is_empty() {
        return Err(request_invalid("POS_EMPTY_SALE", "Add items before closing the bill.").into());
    }
    let gross = repository.sale_gross(&sale.id).await?;
    if sale.discount_minor > scaled(gross, settings.cashier_discount_bps, 10_000)?
        && sale.discount_approved_by.is_none()
    {
        return Err(conflict(
            "POS_DISCOUNT_APPROVAL",
            "This discount must be approved before room charge.",
        )
        .into());
    }
    finance
        .open_period(&actor.company_id, &sale.business_date)
        .await
        .map_err(R::Error::from)?;
    let property = hospitality
        .pms_property(&actor.company_id, &input.property_id)
        .await
        .map_err(R::Error::from)?;
    match &property {
        Some(property) if property.branch_id == sale.branch_id => {}
        _ => {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "POS_PROPERTY_SCOPE",
                "Select a hotel in this restaurant branch.",
            )
            .into());
        }
    }
    let property = property.ok_or_else(source_invalid)?;
    if property.business_date != sale.business_date {
        return Err(conflict(
            "POS_BUSINESS_DATE",
            "Restaurant and hotel business dates must match.",
        )
        .into());
    }
    consume_room_charge_fulfillments(actor, &sale, stock, repository, finance, inventory, now)
        .await?;
    let applied = hospitality
        .apply_room_charge(
            actor,
            &PosRoomChargeApplyRequest {
                sale_id: sale.id.clone(),
                branch_id: sale.branch_id.clone(),
                property_id: input.property_id.clone(),
                stay_id: input.stay_id.clone(),
                currency: sale.currency.clone(),
                description: format!("Restaurant bill {}", sale.number),
                net: sale.subtotal_minor,
                tax: sale.tax_minor,
                total: sale.total_minor,
                expected_property_version: input.expected_property_version,
            },
        )
        .await
        .map_err(R::Error::from)?;
    finance
        .capture_sale_money(&PosSaleMoneyRequest {
            company_id: actor.company_id.clone(),
            source_type: "pos_sale".to_owned(),
            source_id: sale.id.clone(),
            amount_kind: "total".to_owned(),
            transaction_date: sale.business_date.clone(),
            currency: sale.currency.clone(),
            currency_scale: 2,
            amount_units: sale.total_minor,
            now,
        })
        .await
        .map_err(R::Error::from)?;
    if !repository.complete_room_charge_sale(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    // TS capturePosReceipt writes a room-charge receipt snapshot with no
    // invoice; the native document request still requires one, so document
    // capture stays a lead/composition gap (see lane report).
    Ok(
        PosResult::new(sale.id.clone(), None).acknowledged(PosAcknowledgement::RoomChargeCharged {
            property_id: input.property_id.clone(),
            stay_id: input.stay_id.clone(),
            guest_account_entry_id: applied.entry_id,
        }),
    )
}

#[allow(clippy::too_many_arguments)]
async fn consume_room_charge_fulfillments<R, F, I>(
    actor: &PosActor,
    sale: &PosSale,
    stock: Option<&[PosStockRow]>,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    now: TimestampMillis,
) -> Result<(), R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
{
    // TS pos-core.ts:1409-1419 (room-charge consume loop); the per-item
    // consumption mirrors sale_complete's stock discipline.
    let mut settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    settings.accounts_json = sale.accounts_json.clone();
    let accounts = sale_accounts(&settings)?;
    let chart_id = settings_chart_id(&settings)?;
    let fulfillments = repository.sale_fulfillment_stock(&sale.id).await?;
    let mut availability: std::collections::HashMap<(String, String), (i64, i64, i64)> =
        std::collections::HashMap::new();
    for row in stock.unwrap_or(&[]) {
        availability.insert(
            (row.warehouse_id.clone(), row.product_id.clone()),
            (row.quantity_milli, row.reserved_milli, row.value_minor),
        );
    }
    for fulfillment in &fulfillments {
        if fulfillment.state == "cancelled" {
            return Err(conflict(
                "POS_ITEM_CANCELLED",
                "Remove cancelled items before closing the bill.",
            )
            .into());
        }
        if fulfillment.kind == "recipe" && fulfillment.state != "delivered" {
            return Err(conflict(
                "POS_SEND_KITCHEN",
                "Deliver kitchen items before charging the room.",
            )
            .into());
        }
        if fulfillment.kind == "recipe" || fulfillment.state == "delivered" {
            continue;
        }
        let parts = ingredients(&fulfillment.recipe_json, fulfillment.quantity_milli)?;
        let own = if fulfillment.reserved {
            repository.fulfillment_reservations(&fulfillment.id).await?
        } else {
            Vec::new()
        };
        if fulfillment.reserved
            && (own.len() != parts.len()
                || parts.iter().any(|(id, qty)| {
                    !own.iter().any(|r| {
                        r.warehouse_id == fulfillment.warehouse_id
                            && r.product_id == *id
                            && r.quantity_milli == *qty
                    })
                }))
        {
            return Err(conflict(
                "POS_STOCK_CHANGED",
                "The bill's ingredient reservation changed.",
            )
            .into());
        }
        let mut consumption = Vec::new();
        let mut cost = 0i64;
        for (product_id, quantity) in parts {
            let key = (fulfillment.warehouse_id.clone(), product_id.clone());
            let (quantity_total, reserved, value) =
                availability.get(&key).copied().ok_or_else(|| {
                    conflict(
                        "POS_STOCK_UNAVAILABLE",
                        "Insufficient product or ingredients for this item.",
                    )
                })?;
            let own_quantity = if fulfillment.reserved { quantity } else { 0 };
            if reserved < own_quantity {
                return Err(
                    conflict("POS_STOCK_CHANGED", "The bill reservation is unavailable.").into(),
                );
            }
            let available = quantity_total.saturating_sub(reserved - own_quantity);
            if available < quantity || quantity_total <= 0 || value < 0 {
                return Err(conflict(
                    "POS_STOCK_UNAVAILABLE",
                    "Insufficient product or ingredients for this item.",
                )
                .into());
            }
            let part_value = if quantity_total == quantity {
                value
            } else {
                scaled(value, quantity, quantity_total)?
            };
            availability.insert(
                key,
                (
                    quantity_total - quantity,
                    reserved - own_quantity,
                    value - part_value,
                ),
            );
            cost = cost.checked_add(part_value).ok_or_else(|| {
                request_invalid("POS_STOCK_UNAVAILABLE", "Review the stock value.")
            })?;
            consumption.push(PosConsumptionPart {
                fulfillment_id: fulfillment.id.clone(),
                warehouse_id: fulfillment.warehouse_id.clone(),
                product_id,
                quantity_milli: quantity,
                expected_value_minor: part_value,
            });
        }
        if !consumption.is_empty() {
            inventory
                .require_consumption_date(&actor.company_id, &consumption, &sale.business_date)
                .await
                .map_err(R::Error::from)?;
            let expected = inventory
                .queue_consumption(&consumption)
                .await
                .map_err(R::Error::from)?;
            if expected != cost {
                return Err(conflict(
                    "POS_STOCK_CHANGED",
                    "Stock changed. Review it before closing the bill.",
                )
                .into());
            }
            for part in &consumption {
                repository
                    .delete_reservation(&part.fulfillment_id, &part.product_id)
                    .await?;
                let move_id = repository.new_id().await?;
                if !valid_uuid(&move_id) {
                    return Err(source_invalid().into());
                }
                repository
                    .insert_stock_move(
                        &move_id,
                        actor.company_id.as_str(),
                        &part.fulfillment_id,
                        &part.warehouse_id,
                        &part.product_id,
                        part.quantity_milli,
                        part.expected_value_minor,
                        &sale.business_date,
                        &format!("POS-{}", part.fulfillment_id),
                        now,
                    )
                    .await?;
            }
            if cost > 0 {
                finance
                    .post_journal(&PosJournalRequest {
                        company_id: actor.company_id.clone(),
                        branch_id: Some(
                            RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?,
                        ),
                        chart_id: chart_id.clone(),
                        currency: sale.currency.clone(),
                        business_date: sale.business_date.clone(),
                        source_key: format!("consume:{}", fulfillment.id),
                        source_id: fulfillment.id.clone(),
                        actor_id: actor.user_id.clone(),
                        lines: vec![
                            PosJournalLine {
                                account_id: accounts.cogs.clone(),
                                debit: cost,
                                credit: 0,
                            },
                            PosJournalLine {
                                account_id: accounts.inventory.clone(),
                                debit: 0,
                                credit: cost,
                            },
                        ],
                        now,
                    })
                    .await
                    .map_err(R::Error::from)?;
            }
        }
        repository
            .mark_fulfillment_delivered(&fulfillment.id, cost)
            .await?;
    }
    Ok(())
}

fn sale_amounts(
    quantity_milli: i64,
    price_minor: i64,
    tax_bps: i64,
    tax_inclusive: bool,
    discount_minor: i64,
) -> Result<(i64, i64), BusinessError> {
    let gross = scaled(price_minor, quantity_milli, 1000)?;
    if discount_minor > gross {
        return Err(request_invalid(
            "POS_DISCOUNT_AMOUNT",
            "The line discount exceeds the line amount.",
        ));
    }
    let discounted = gross - discount_minor;
    if tax_inclusive {
        let subtotal = scaled(discounted, 10_000, 10_000 + tax_bps)?;
        Ok((subtotal, discounted - subtotal))
    } else {
        let tax = scaled(discounted, tax_bps, 10_000)?;
        Ok((discounted, tax))
    }
}

fn recipe_parts(recipe_json: &str) -> Result<Vec<serde_json::Value>, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(recipe_json).map_err(|_| {
        request_invalid("POS_PRODUCT_INVALID", "The product recipe is unavailable.")
    })?;
    value
        .as_array()
        .cloned()
        .ok_or_else(|| request_invalid("POS_PRODUCT_INVALID", "The product recipe is unavailable."))
}

fn portion_of(total: i64, previous: i64, quantity: i64, whole: i64) -> Result<i64, BusinessError> {
    if previous < 0 || quantity <= 0 || previous + quantity > whole {
        return Err(request_invalid(
            "POS_SPLIT_INVALID",
            "Review the split quantity.",
        ));
    }
    let end = scaled(total, previous + quantity, whole)?;
    let start = scaled(total, previous, whole)?;
    end.checked_sub(start)
        .ok_or_else(|| request_invalid("POS_SPLIT_INVALID", "Review the split quantity."))
}

async fn ensure_menu_available<R: PosCommandRepository>(
    actor: &PosActor,
    product: &PosCatalogProduct,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<(), R::Error> {
    let rule = crate::domain::schedule::PosMenuSchedule::parse(&product.schedule_json)?;
    let profiles = if rule.profile_id.is_some() {
        let settings = repository
            .settings(&actor.company_id)
            .await?
            .ok_or_else(setup_required)?;
        crate::domain::schedule::parse_menu_schedule_profiles(&settings.catalogue_schedules_json)?
    } else {
        Default::default()
    };
    let local = if rule.requires_clock(&profiles) {
        Some(
            repository
                .business_local_time(&actor.company_id, now)
                .await?,
        )
    } else {
        None
    };
    if !rule.availability(&profiles, local)?.available {
        return Err(request_invalid(
            "POS_PRODUCT_UNAVAILABLE",
            "This menu is unavailable at the current store time. Review its schedule in settings.",
        )
        .into());
    }
    Ok(())
}

async fn sale_add<R>(
    actor: &PosActor,
    input: &SaleAddInput,
    catalog: Option<&PosCatalogSnapshot>,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !matches!(sale.state.as_str(), "open" | "held") {
        return Err(conflict(
            "POS_SALE_NOT_EDITABLE",
            "Only an open or held bill can change.",
        )
        .into());
    }
    let snapshot = catalog.ok_or_else(|| {
        request_invalid(
            "POS_PRODUCT_INVALID",
            "This product is not enabled for the sales point.",
        )
    })?;
    if snapshot.register_id != sale.register_id || snapshot.product.id != input.product_id {
        return Err(conflict(
            "POS_CATALOG_CHANGED",
            "The catalogue changed. Review the bill.",
        )
        .into());
    }
    let product = &snapshot.product;
    ensure_menu_available(actor, product, repository, now).await?;
    if input
        .expected_catalog_version
        .is_some_and(|version| version != product.catalog_version)
        || input
            .expected_price_minor
            .is_some_and(|price| price != product.price_minor)
    {
        return Err(conflict(
            "POS_CATALOG_CHANGED",
            "The catalogue price changed. Review the bill.",
        )
        .into());
    }
    let policy = repository.sale_charge(&sale.id).await?.map(|c| c.policy);
    let modifiers = select_modifiers_with_policy(
        &product.modifiers_json,
        &input.modifier_ids,
        input.modifier_selections.as_deref(),
        policy.as_ref().and_then(PosServicePolicy::substitution_fee),
    )?;
    let price = modifiers
        .iter()
        .try_fold(product.price_minor, |total, modifier| {
            total.checked_add(modifier.price_minor)
        })
        .ok_or_else(|| request_invalid("POS_COMMAND_INVALID", "Review the POS money fields."))?;
    let (subtotal, tax) = sale_amounts(
        input.quantity_milli,
        price,
        product.tax_bps,
        product.tax_inclusive,
        input.discount_minor,
    )?;
    if product.kind == "recipe" && sale.service_mode == "retail" {
        return Err(request_invalid(
            "POS_RESTAURANT_REQUIRED",
            "Prepared menus require a restaurant sales point.",
        )
        .into());
    }
    let recipe = match product.kind.as_str() {
        "stock" => vec![serde_json::json!({
            "productId": input.product_id,
            "quantityMilli": 1000,
        })],
        "recipe" => recipe_parts(&product.recipe_json)?,
        _ => Vec::new(),
    };
    let recipe = apply_modifiers_to_recipe(recipe, &modifiers)?;
    let register = repository
        .register(&actor.company_id, &sale.register_id)
        .await?
        .ok_or_else(not_found)?;
    let fulfillment_id = repository.new_id().await?;
    let line_id = repository.new_id().await?;
    if !valid_uuid(&fulfillment_id) || !valid_uuid(&line_id) {
        return Err(source_invalid().into());
    }
    let recipe_json = serde_json::to_string(&recipe).map_err(|_| source_invalid())?;
    let modifiers_json = serde_json::to_string(
        &modifiers
            .iter()
            .map(|modifier| modifier.value.clone())
            .collect::<Vec<_>>(),
    )
    .map_err(|_| source_invalid())?;
    repository
        .insert_fulfillment(&PosFulfillmentInsert {
            id: fulfillment_id.clone(),
            company_id: actor.company_id.as_str().to_owned(),
            branch_id: sale.branch_id.clone(),
            warehouse_id: register.warehouse_id.clone(),
            product_id: input.product_id.clone(),
            quantity_milli: input.quantity_milli,
            kind: product.kind.clone(),
            station: product.station.clone(),
            note: input.note.clone(),
            recipe_json,
            accounts_json: sale.accounts_json.clone(),
            currency: sale.currency.clone(),
            business_date: sale.business_date.clone(),
        })
        .await?;
    repository
        .insert_line(&PosLineInsert {
            id: line_id,
            sale_id: sale.id.clone(),
            fulfillment_id,
            product_id: input.product_id.clone(),
            name: product.name.clone(),
            quantity_milli: input.quantity_milli,
            price_minor: price,
            tax_bps: product.tax_bps,
            tax_inclusive: product.tax_inclusive,
            discount_minor: input.discount_minor,
            subtotal_minor: subtotal,
            tax_minor: tax,
            modifiers_json,
            note: input.note.clone(),
        })
        .await?;
    if !repository.refresh_sale(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(sale.id, Some(input.expected_version + 1)))
}

async fn sale_update_line<R>(
    actor: &PosActor,
    input: &SaleUpdateLineInput,
    catalog: Option<&PosCatalogSnapshot>,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !matches!(sale.state.as_str(), "open" | "held") {
        return Err(conflict(
            "POS_SALE_NOT_EDITABLE",
            "Only an open or held bill can change.",
        )
        .into());
    }
    let line = repository
        .sale_line(&sale.id, &input.line_id)
        .await?
        .ok_or_else(|| request_invalid("POS_LINE_INVALID", "Line is not on this bill."))?;
    if line.fulfillment_state != "draft" && input.quantity_milli != 0 {
        return Err(conflict(
            "POS_ITEM_IN_KITCHEN",
            "A line already sent to the kitchen cannot change quantity.",
        )
        .into());
    }
    if input.modifier_ids.is_none()
        && input.modifier_selections.is_none()
        && input.quantity_milli > line.quantity_milli
    {
        let product = &catalog
            .filter(|snapshot| {
                snapshot.register_id == sale.register_id && snapshot.product.id == line.product_id
            })
            .ok_or_else(|| {
                request_invalid(
                    "POS_PRODUCT_UNAVAILABLE",
                    "This menu is no longer available for additional quantities.",
                )
            })?
            .product;
        ensure_menu_available(actor, product, repository, now).await?;
    }
    if input.modifier_ids.is_some() || input.modifier_selections.is_some() {
        let product = &catalog
            .filter(|snapshot| {
                snapshot.register_id == sale.register_id && snapshot.product.id == line.product_id
            })
            .ok_or_else(|| {
                request_invalid(
                    "POS_PRODUCT_INVALID",
                    "This product is no longer available at the sales point.",
                )
            })?
            .product;
        ensure_menu_available(actor, product, repository, now).await?;
        if input.expected_price_minor != Some(product.price_minor)
            || input.expected_catalog_version != Some(product.catalog_version)
        {
            return Err(conflict(
                "POS_CATALOG_CHANGED",
                "The catalogue changed. Review the line options.",
            )
            .into());
        }
        if product.kind == "recipe" && sale.service_mode == "retail" {
            return Err(request_invalid(
                "POS_RESTAURANT_REQUIRED",
                "Prepared menus require a restaurant sales point.",
            )
            .into());
        }
        let policy = repository.sale_charge(&sale.id).await?.map(|c| c.policy);
        let modifiers = select_modifiers_with_policy(
            &product.modifiers_json,
            input.modifier_ids.as_deref().unwrap_or(&[]),
            input.modifier_selections.as_deref(),
            policy.as_ref().and_then(PosServicePolicy::substitution_fee),
        )?;
        let price = modifiers
            .iter()
            .try_fold(product.price_minor, |total, modifier| {
                total.checked_add(modifier.price_minor)
            })
            .filter(|price| *price <= 9_007_199_254_740_991)
            .ok_or_else(|| request_invalid("POS_MODIFIER_INVALID", "Review the option prices."))?;
        let discount = input
            .discount_minor
            .checked_add(line.bill_discount_minor)
            .ok_or_else(|| request_invalid("POS_COMMAND_INVALID", "Review the line discount."))?;
        let (subtotal, tax) = sale_amounts(
            input.quantity_milli,
            price,
            product.tax_bps,
            product.tax_inclusive,
            discount,
        )?;
        let recipe = match product.kind.as_str() {
            "stock" => vec![serde_json::json!({"productId":product.id,"quantityMilli":1000})],
            "recipe" => recipe_parts(&product.recipe_json)?,
            _ => Vec::new(),
        };
        let recipe = apply_modifiers_to_recipe(recipe, &modifiers)?;
        let modifiers_json = serde_json::to_string(
            &modifiers
                .iter()
                .map(|m| m.value.clone())
                .collect::<Vec<_>>(),
        )
        .map_err(|_| source_invalid())?;
        let recipe_json = serde_json::to_string(&recipe).map_err(|_| source_invalid())?;
        let replacement = PosLineOptionsUpdate {
            line_id: line.id.clone(),
            sale_id: sale.id.clone(),
            fulfillment_id: line.fulfillment_id.clone(),
            product_id: line.product_id.clone(),
            name: product.name.clone(),
            kind: product.kind.clone(),
            station: product.station.clone(),
            quantity_milli: input.quantity_milli,
            price_minor: price,
            tax_bps: product.tax_bps,
            tax_inclusive: product.tax_inclusive,
            discount_minor: discount,
            subtotal_minor: subtotal,
            tax_minor: tax,
            modifiers_json,
            recipe_json,
            note: input.note.clone(),
        };
        if !repository.replace_line_options(&replacement).await? {
            return Err(conflict(
                "POS_ITEM_IN_KITCHEN",
                "The item is already reserved for payment or kitchen work.",
            )
            .into());
        }
        if !repository.refresh_sale(&sale.id, now).await? {
            return Err(version_conflict().into());
        }
        return Ok(PosResult::new(sale.id, Some(input.expected_version + 1)));
    }
    if line.fulfillment_state == "draft" {
        repository
            .update_fulfillment(&line.fulfillment_id, input.quantity_milli, &input.note)
            .await?;
    }
    let (subtotal, tax) = sale_amounts(
        input.quantity_milli,
        line.price_minor,
        line.tax_bps,
        line.tax_inclusive,
        input
            .discount_minor
            .saturating_add(line.bill_discount_minor),
    )?;
    repository
        .update_line(
            &line.id,
            input.quantity_milli,
            input
                .discount_minor
                .saturating_add(line.bill_discount_minor),
            subtotal,
            tax,
            &input.note,
        )
        .await?;
    if !repository.refresh_sale(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(sale.id, Some(input.expected_version + 1)))
}

async fn sale_customer<R, F>(
    actor: &PosActor,
    input: &SaleCustomerInput,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !matches!(sale.state.as_str(), "open" | "held") {
        return Err(conflict(
            "POS_SALE_NOT_EDITABLE",
            "Only an open or held bill can change.",
        )
        .into());
    }
    if let Some(party) = input.party_id.as_deref()
        && !finance
            .party_exists(&actor.company_id, party)
            .await
            .map_err(R::Error::from)?
    {
        return Err(request_invalid("POS_CUSTOMER_INVALID", "Customer is not available.").into());
    }
    repository
        .set_sale_party(&sale.id, input.party_id.as_deref())
        .await?;
    if !repository.refresh_sale(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(sale.id, Some(input.expected_version + 1)))
}

async fn sale_move_table<R>(
    actor: &PosActor,
    input: &SaleMoveTableInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !matches!(sale.state.as_str(), "open" | "held") {
        return Err(conflict(
            "POS_SALE_NOT_EDITABLE",
            "Only an open or held bill can change.",
        )
        .into());
    }
    if !repository
        .table_exists(&sale.register_id, &input.table_id)
        .await?
    {
        return Err(
            request_invalid("POS_TABLE_INVALID", "Table is not at this sales point.").into(),
        );
    }
    repository.set_sale_table(&sale.id, &input.table_id).await?;
    if !repository.refresh_sale(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(sale.id, Some(input.expected_version + 1)))
}

async fn sale_remove<R>(
    actor: &PosActor,
    input: &SaleRemoveInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !matches!(sale.state.as_str(), "open" | "held") {
        return Err(conflict(
            "POS_SALE_NOT_EDITABLE",
            "Only an open or held bill can change.",
        )
        .into());
    }
    let line = repository
        .sale_line(&sale.id, &input.line_id)
        .await?
        .ok_or_else(|| request_invalid("POS_LINE_INVALID", "Line is not on this bill."))?;
    if !matches!(line.fulfillment_state.as_str(), "draft" | "cancelled") {
        return Err(conflict(
            "POS_ITEM_IN_KITCHEN",
            "Cancel the kitchen item before removing it from the bill.",
        )
        .into());
    }
    repository.delete_reservations(&line.fulfillment_id).await?;
    repository.delete_line(&line.id).await?;
    if !repository.refresh_sale(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(sale.id, Some(input.expected_version + 1)))
}

async fn sale_discount<R>(
    actor: &PosActor,
    input: &SaleDiscountInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !matches!(sale.state.as_str(), "open" | "held") {
        return Err(conflict(
            "POS_SALE_NOT_EDITABLE",
            "Only an open or held bill can change.",
        )
        .into());
    }
    let lines = repository.sale_lines_discount(&sale.id).await?;
    let weights = lines
        .iter()
        .map(|line| {
            scaled(line.price_minor, line.quantity_milli, 1000)
                .and_then(|amount| {
                    amount.checked_sub(line.discount_minor).ok_or_else(|| {
                        request_invalid("POS_DISCOUNT_AMOUNT", "Review the bill discount.")
                    })
                })
                .and_then(|amount| {
                    amount.checked_add(line.bill_discount_minor).ok_or_else(|| {
                        request_invalid("POS_DISCOUNT_AMOUNT", "Review the bill discount.")
                    })
                })
        })
        .collect::<Result<Vec<_>, BusinessError>>()?;
    let total = weights
        .iter()
        .try_fold(0i64, |total, weight| total.checked_add(*weight))
        .ok_or_else(|| request_invalid("POS_DISCOUNT_AMOUNT", "Review the bill discount."))?;
    if input.amount_minor > total {
        return Err(request_invalid(
            "POS_DISCOUNT_AMOUNT",
            "The discount exceeds the bill amount.",
        )
        .into());
    }
    let mut previous = 0i64;
    for (line, weight) in lines.iter().zip(weights.iter()) {
        let extra = if *weight > 0 && input.amount_minor > 0 {
            let end = previous + weight;
            scaled(input.amount_minor, end, total)? - scaled(input.amount_minor, previous, total)?
        } else {
            0
        };
        previous += weight;
        let discount = line
            .discount_minor
            .checked_sub(line.bill_discount_minor)
            .and_then(|base| base.checked_add(extra))
            .ok_or_else(|| request_invalid("POS_DISCOUNT_AMOUNT", "Review the bill discount."))?;
        let (subtotal, tax) = sale_amounts(
            line.quantity_milli,
            line.price_minor,
            line.tax_bps,
            line.tax_inclusive,
            discount,
        )?;
        repository
            .update_line_discount(&line.id, discount, extra, subtotal, tax)
            .await?;
    }
    if !repository.refresh_sale(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(sale.id, Some(input.expected_version + 1)))
}

async fn sale_merge<R>(
    actor: &PosActor,
    input: &SaleMergeInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let source = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &source)?;
    version_matches(source.version, input.expected_version)?;
    if !matches!(source.state.as_str(), "open" | "held")
        || repository.payment_started(&source.id).await?
    {
        return Err(conflict("POS_SALE_LOCKED", "This bill cannot be edited.").into());
    }
    if input.target_id == source.id {
        return Err(request_invalid("POS_MERGE_INVALID", "Select a different bill.").into());
    }
    let target = repository
        .sale(&actor.company_id, &input.target_id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &target)?;
    version_matches(target.version, input.target_version)?;
    if !matches!(target.state.as_str(), "open" | "held")
        || repository.payment_started(&target.id).await?
    {
        return Err(conflict("POS_SALE_LOCKED", "This bill cannot be edited.").into());
    }
    if target.register_id != source.register_id
        || target.shift_id != source.shift_id
        || target.party_id != source.party_id
    {
        return Err(request_invalid(
            "POS_MERGE_INVALID",
            "Bills must use the same sales point, cash session, and customer.",
        )
        .into());
    }
    let source_policy = repository.sale_charge(&source.id).await?.map(|c| c.policy);
    let target_policy = repository.sale_charge(&target.id).await?.map(|c| c.policy);
    if source_policy != target_policy || source.service_mode != target.service_mode {
        return Err(conflict("POS_MERGE_POLICY_CHANGED","These bills use different captured pricing policies or service modes. Close them separately.").into());
    }
    repository.move_lines(&target.id, &source.id).await?;
    repository.mark_merged(&source.id).await?;
    if !repository.refresh_sale(&source.id, now).await? {
        return Err(version_conflict().into());
    }
    if !repository.refresh_sale(&target.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(source.id, Some(input.expected_version + 1)))
}

async fn sale_split<R>(
    actor: &PosActor,
    input: &SaleSplitInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !matches!(sale.state.as_str(), "open" | "held")
        || repository.payment_started(&sale.id).await?
    {
        return Err(conflict("POS_SALE_LOCKED", "This bill cannot be edited.").into());
    }
    let line = repository
        .sale_line_split(&sale.id, &input.line_id)
        .await?
        .ok_or_else(|| request_invalid("POS_SPLIT_INVALID", "Invalid split quantity."))?;
    if input.quantity_milli > line.quantity_milli {
        return Err(request_invalid("POS_SPLIT_INVALID", "Invalid split quantity.").into());
    }
    let facts = repository
        .fulfillment_split(&line.fulfillment_id)
        .await?
        .ok_or_else(|| request_invalid("POS_SPLIT_INVALID", "Invalid split quantity."))?;
    let target_id = repository.new_id().await?;
    if !valid_uuid(&target_id) {
        return Err(source_invalid().into());
    }
    let number = format!("POS-{}", target_id[..8].to_uppercase());
    repository
        .create_split_sale(&target_id, &sale.id, &number, actor.user_id.as_str(), now)
        .await?;
    if input.quantity_milli == line.quantity_milli {
        repository.move_line_to_sale(&target_id, &line.id).await?;
    } else {
        let mut new_fulfillment_id = line.fulfillment_id.clone();
        if facts.kind != "recipe" || facts.state == "draft" {
            if facts.reserved {
                return Err(
                    conflict("POS_SPLIT_RESERVED", "Reserved items cannot be split yet.").into(),
                );
            }
            let created = repository.new_id().await?;
            if !valid_uuid(&created) {
                return Err(source_invalid().into());
            }
            repository
                .create_split_fulfillment(&created, &line.fulfillment_id, input.quantity_milli, now)
                .await?;
            repository
                .reduce_fulfillment(&line.fulfillment_id, input.quantity_milli)
                .await?;
            new_fulfillment_id = created;
        }
        let subtotal = portion_of(
            line.subtotal_minor,
            0,
            input.quantity_milli,
            line.quantity_milli,
        )?;
        let tax = portion_of(line.tax_minor, 0, input.quantity_milli, line.quantity_milli)?;
        let discount = portion_of(
            line.discount_minor,
            0,
            input.quantity_milli,
            line.quantity_milli,
        )?;
        let bill_discount = portion_of(
            line.bill_discount_minor,
            0,
            input.quantity_milli,
            line.quantity_milli,
        )?;
        let new_line_id = repository.new_id().await?;
        if !valid_uuid(&new_line_id) {
            return Err(source_invalid().into());
        }
        repository
            .create_split_line(
                &new_line_id,
                &target_id,
                &new_fulfillment_id,
                &line.id,
                input.quantity_milli,
                discount,
                bill_discount,
                subtotal,
                tax,
            )
            .await?;
        repository
            .reduce_line(
                &line.id,
                input.quantity_milli,
                subtotal,
                tax,
                discount,
                bill_discount,
            )
            .await?;
    }
    if !repository.refresh_sale(&target_id, now).await? {
        return Err(version_conflict().into());
    }
    if !repository.refresh_sale(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(target_id, None))
}

fn ingredients(
    recipe_json: &str,
    quantity_milli: i64,
) -> Result<Vec<(String, i64)>, BusinessError> {
    let invalid = || {
        request_invalid(
            "POS_PRODUCT_INVALID",
            "The product ingredient recipe is unavailable.",
        )
    };
    let value: serde_json::Value = serde_json::from_str(recipe_json).map_err(|_| invalid())?;
    let parts = value.as_array().ok_or_else(invalid)?;
    if quantity_milli <= 0 || parts.len() > 1000 {
        return Err(invalid());
    }
    let mut combined = std::collections::BTreeMap::<String, i64>::new();
    for part in parts {
        let id = part
            .get("productId")
            .and_then(serde_json::Value::as_str)
            .filter(|v| !v.is_empty() && v.chars().count() <= 128)
            .ok_or_else(invalid)?;
        let base = part
            .get("quantityMilli")
            .and_then(serde_json::Value::as_i64)
            .filter(|v| *v > 0)
            .ok_or_else(invalid)?;
        let conversion = match part.get("conversionMicros") {
            None => 1_000_000,
            Some(value) => value
                .as_i64()
                .filter(|v| (1..=1_000_000_000_000).contains(v))
                .ok_or_else(invalid)?,
        };
        let converted = scaled(base, conversion, 1_000_000)?;
        let amount = scaled(converted, quantity_milli, 1000)?;
        if amount <= 0
            || converted > crate::domain::read::MAX_SAFE_INTEGER
            || amount > crate::domain::read::MAX_SAFE_INTEGER
        {
            return Err(invalid());
        }
        let total = combined.entry(id.to_owned()).or_default();
        *total = total
            .checked_add(amount)
            .filter(|v| *v <= crate::domain::read::MAX_SAFE_INTEGER)
            .ok_or_else(invalid)?;
    }
    Ok(combined.into_iter().collect())
}

/// A strict one-hop transition. Frozen recipe quantities concern food, never guests.
async fn kitchen<R, F, I, H>(
    actor: &PosActor,
    operation: PosOperation,
    input: &KitchenInput,
    stock: Option<&[PosStockRow]>,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    hospitality: &mut H,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
    H: PosHospitalityPort,
{
    let f = repository
        .kitchen_fulfillment(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    if f.company_id != actor.company_id.as_str()
        || actor
            .branch_id
            .as_ref()
            .is_some_and(|b| b.as_str() != f.branch_id)
    {
        return Err(not_found().into());
    }
    version_matches(f.version, input.expected_version)?;
    if f.kind != "recipe" {
        return Err(
            request_invalid("POS_KITCHEN_ITEM", "This item is not a prepared food item.").into(),
        );
    }
    for property in &f.property_ids {
        if !hospitality
            .hotel_day_open(&actor.company_id, property, &f.branch_id, &f.business_date)
            .await
            .map_err(R::Error::from)?
        {
            return Err(day_closed().into());
        }
    }
    if !repository
        .day_writable(&actor.company_id, &f.branch_id, &f.business_date)
        .await?
    {
        return Err(day_closed().into());
    }
    let target = match (operation, f.state.as_str()) {
        (PosOperation::KitchenSend, "draft") => "queued",
        (PosOperation::KitchenStart, "queued") => "preparing",
        (PosOperation::KitchenReady, "preparing") => "ready",
        (PosOperation::KitchenDeliver, "ready") => "delivered",
        (PosOperation::KitchenCancel, "draft" | "queued" | "preparing" | "ready" | "delivered") => {
            "cancelled"
        }
        _ => {
            return Err(conflict(
                "POS_KITCHEN_TRANSITION",
                "Kitchen status changed. Refresh the item.",
            )
            .into());
        }
    };
    let mut cost = f.cost_minor;
    if cost < 0 {
        return Err(source_invalid().into());
    }
    let mut journal: Option<(&str, &str, &str, String)> = None;
    if matches!(
        operation,
        PosOperation::KitchenSend | PosOperation::KitchenStart
    ) {
        let required = ingredients(&f.recipe_json, f.quantity_milli)?;
        if required.is_empty() {
            return Err(request_invalid(
                "POS_KITCHEN_ITEM",
                "This prepared item needs an ingredient recipe.",
            )
            .into());
        }
        let own = repository.fulfillment_reservations(&f.id).await?;
        if f.reserved {
            if own.len() != required.len()
                || required.iter().any(|(id, qty)| {
                    !own.iter().any(|r| {
                        r.warehouse_id == f.warehouse_id
                            && r.product_id == *id
                            && r.quantity_milli == *qty
                    })
                })
            {
                return Err(conflict(
                    "POS_STOCK_CHANGED",
                    "The ingredient reservation changed. Review this item.",
                )
                .into());
            }
        } else if !own.is_empty() || operation == PosOperation::KitchenStart {
            return Err(conflict(
                "POS_STOCK_CHANGED",
                "The ingredient reservation is unavailable.",
            )
            .into());
        }
        let mut consumption = Vec::new();
        let mut new_cost = 0i64;
        for (product, qty) in required {
            let row = stock
                .unwrap_or(&[])
                .iter()
                .find(|r| r.warehouse_id == f.warehouse_id && r.product_id == product)
                .ok_or_else(|| {
                    conflict(
                        "POS_STOCK_UNAVAILABLE",
                        "Insufficient ingredients for this item.",
                    )
                })?;
            let own_qty = if f.reserved { qty } else { 0 };
            if row.quantity_milli <= 0
                || row.value_minor < 0
                || row.reserved_milli < own_qty
                || row
                    .quantity_milli
                    .saturating_sub(row.reserved_milli - own_qty)
                    < qty
            {
                return Err(conflict(
                    "POS_STOCK_UNAVAILABLE",
                    "Insufficient ingredients for this item.",
                )
                .into());
            }
            if operation == PosOperation::KitchenSend {
                if !f.reserved {
                    repository
                        .reserve_stock(&f.id, &f.warehouse_id, &product, qty)
                        .await?;
                }
            } else {
                let value = if row.quantity_milli == qty {
                    row.value_minor
                } else {
                    scaled(row.value_minor, qty, row.quantity_milli)?
                };
                new_cost = new_cost.checked_add(value).ok_or_else(source_invalid)?;
                consumption.push(PosConsumptionPart {
                    fulfillment_id: f.id.clone(),
                    warehouse_id: f.warehouse_id.clone(),
                    product_id: product,
                    quantity_milli: qty,
                    expected_value_minor: value,
                });
            }
        }
        if operation == PosOperation::KitchenStart {
            inventory
                .require_consumption_date(&actor.company_id, &consumption, &f.business_date)
                .await
                .map_err(R::Error::from)?;
            if inventory
                .queue_consumption(&consumption)
                .await
                .map_err(R::Error::from)?
                != new_cost
            {
                return Err(conflict(
                    "POS_STOCK_CHANGED",
                    "Stock valuation changed. Review the item.",
                )
                .into());
            }
            // Release only this fulfillment's rows before the real Inventory owner
            // consumes stock, within the same serializable unit and rollback boundary.
            repository.delete_reservations(&f.id).await?;
            for part in &consumption {
                let id = repository.new_id().await?;
                if !valid_uuid(&id) {
                    return Err(source_invalid().into());
                }
                repository
                    .insert_kitchen_stock_move(&id, &f, part, now)
                    .await?;
            }
            cost = new_cost;
            journal = Some(("consume", "wip", "inventory", f.business_date.clone()));
        }
    }
    if operation == PosOperation::KitchenDeliver {
        journal = Some((
            "deliver",
            "cogs",
            "wip",
            repository.business_date(&actor.company_id, now).await?,
        ));
    }
    if operation == PosOperation::KitchenCancel {
        if input.reason.as_ref().is_none_or(|v| v.trim().chars().count() < 3) {
            return Err(
                request_invalid("POS_REASON_REQUIRED", "Enter the cancellation reason.").into(),
            );
        }
        if f.paid_unreturned {
            return Err(conflict(
                "POS_REFUND_REQUIRED",
                "Refund the paid food item before cancelling it.",
            )
            .into());
        }
        if matches!(f.state.as_str(), "preparing" | "ready" | "delivered") {
            for user in f.creator_ids.iter().chain(f.starter_id.iter()) {
                if repository
                    .same_person(&actor.company_id, user, actor.user_id.as_str())
                    .await?
                {
                    return Err(independent_review().into());
                }
            }
            journal = Some((
                "waste",
                "waste",
                if f.state == "delivered" {
                    "cogs"
                } else {
                    "wip"
                },
                repository.business_date(&actor.company_id, now).await?,
            ));
        }
        repository.delete_reservations(&f.id).await?;
    }
    if let Some((source, debit, credit, date)) = journal
        && cost > 0
    {
            let accounts: serde_json::Value =
                serde_json::from_str(&f.accounts_json).map_err(|_| source_invalid())?;
            let account = |key: &str| {
                accounts
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(source_invalid)
            };
            finance
                .open_period(&actor.company_id, &date)
                .await
                .map_err(R::Error::from)?;
            finance
                .post_journal(&PosJournalRequest {
                    company_id: actor.company_id.clone(),
                    branch_id: Some(
                        RecordId::new(f.branch_id.as_str()).map_err(|_| source_invalid())?,
                    ),
                    chart_id: account("chartId")?,
                    currency: f.currency.clone(),
                    business_date: date,
                    source_key: format!("{source}:{}", f.id),
                    source_id: f.id.clone(),
                    actor_id: actor.user_id.clone(),
                    lines: vec![
                        PosJournalLine {
                            account_id: account(debit)?,
                            debit: cost,
                            credit: 0,
                        },
                        PosJournalLine {
                            account_id: account(credit)?,
                            debit: 0,
                            credit: cost,
                        },
                    ],
                    now,
                })
                .await
                .map_err(R::Error::from)?;
    }
    let reserved = target == "queued";
    if !repository
        .transition_kitchen(&f, target, cost, reserved)
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(
        PosResult::new(f.id, Some(input.expected_version + 1)).acknowledged(
            PosAcknowledgement::KitchenTransition {
                state: target.to_owned(),
            },
        ),
    )
}

async fn payment_create<R, F>(
    actor: &PosActor,
    input: &PaymentCreateInput,
    stock: Option<&[PosStockRow]>,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    let provider = matches!(input.method.as_str(), "stripe_card" | "stripe_promptpay");
    if provider && !repository.native_stripe_enabled() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "POS_TENDER_UNAVAILABLE",
            "The native Stripe provider is not mounted.",
        )
        .into());
    }
    if !["cash", "transfer", "edc", "stripe_card", "stripe_promptpay"]
        .contains(&input.method.as_str())
    {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Unavailable,
            "POS_TENDER_UNAVAILABLE",
            "This tender needs a provider that is not mounted yet.",
        )
        .into());
    }
    // TS pos-stripe.ts:884-886: PromptPay cannot start without a payer email.
    if input.method == "stripe_promptpay" && input.payer_email.is_none() {
        return Err(request_invalid(
            "POS_PROMPTPAY_EMAIL_REQUIRED",
            "Enter the payer email for PromptPay.",
        )
        .into());
    }
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if !matches!(sale.state.as_str(), "open" | "held" | "payment_pending") {
        return Err(conflict("POS_SALE_LOCKED", "Bill is not ready for payment.").into());
    }
    let mut settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    settings.accounts_json = sale.accounts_json.clone();
    if settings
        .accounting_approved_by
        .as_deref()
        .is_none_or(str::is_empty)
    {
        return Err(accounting_review_required().into());
    }
    if !settings.enabled {
        return Err(conflict("POS_DISABLED", "New transactions are temporarily paused.").into());
    }
    if provider {
        let captured: serde_json::Value =
            serde_json::from_str(&sale.accounts_json).map_err(|_| source_invalid())?;
        if captured
            .get("stripe")
            .and_then(serde_json::Value::as_str)
            .is_none_or(str::is_empty)
        {
            return Err(request_invalid(
                "POS_ACCOUNT_INVALID",
                "Configure the bill's Stripe clearing account before accepting payment.",
            )
            .into());
        }
        finance
            .validate_provider_account(&actor.company_id, &sale.accounts_json, &sale.currency)
            .await
            .map_err(R::Error::from)?;
        let connection = repository
            .native_stripe_connection(&actor.company_id)
            .await?;
        if connection.mode != crate::domain::stripe::StripeMode::Test {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "POS_STRIPE_LIVE_DISABLED",
                "This native provider is configured for sandbox payments.",
            )
            .into());
        }
        connection
            .profile
            .require_tender(&sale.currency, &input.method)?;
    }
    finance
        .open_period(&actor.company_id, &sale.business_date)
        .await
        .map_err(R::Error::from)?;
    let shift = repository
        .shift(&actor.company_id, &sale.shift_id)
        .await?
        .ok_or_else(|| conflict("POS_SHIFT_CLOSED", "Cash session is closed."))?;
    if shift.state != "open" {
        return Err(conflict("POS_SHIFT_CLOSED", "Cash session is closed.").into());
    }
    let gross = repository.sale_gross(&sale.id).await?;
    if sale.discount_minor > scaled(gross, settings.cashier_discount_bps, 10_000)?
        && sale.discount_approved_by.is_none()
    {
        return Err(conflict(
            "POS_DISCOUNT_APPROVAL",
            "This discount must be approved before payment.",
        )
        .into());
    }
    let reserved = repository.payment_reserved(&sale.id).await?;
    let outstanding = sale
        .total_minor
        .checked_sub(reserved)
        .ok_or_else(|| request_invalid("POS_PAYMENT_AMOUNT", "Review the payment amount."))?;
    if input.amount_minor > outstanding
        || input.tendered_minor < input.amount_minor
        || (input.method != "cash" && input.tendered_minor != input.amount_minor)
    {
        return Err(request_invalid(
            "POS_PAYMENT_AMOUNT",
            "Review the payment or tendered amount.",
        )
        .into());
    }
    if ["transfer", "edc"].contains(&input.method.as_str())
        && input.reference.trim().chars().count() < 2
    {
        return Err(
            request_invalid("POS_REFERENCE_REQUIRED", "Enter the payment reference.").into(),
        );
    }
    let fulfillments = repository.sale_fulfillment_stock(&sale.id).await?;
    let mut availability: std::collections::HashMap<(String, String), i64> =
        std::collections::HashMap::new();
    for row in stock.unwrap_or(&[]) {
        availability.insert(
            (row.warehouse_id.clone(), row.product_id.clone()),
            row.quantity_milli.saturating_sub(row.reserved_milli),
        );
    }
    let mut reserved_fulfillments = Vec::new();
    for fulfillment in &fulfillments {
        if fulfillment.state == "cancelled" {
            return Err(conflict(
                "POS_ITEM_CANCELLED",
                "Remove cancelled items before taking payment.",
            )
            .into());
        }
        if fulfillment.reserved
            || (fulfillment.kind == "recipe"
                && matches!(
                    fulfillment.state.as_str(),
                    "preparing" | "ready" | "delivered"
                ))
        {
            continue;
        }
        for (product_id, quantity) in
            ingredients(&fulfillment.recipe_json, fulfillment.quantity_milli)?
        {
            let key = (fulfillment.warehouse_id.clone(), product_id.clone());
            let available = availability.get(&key).copied().ok_or_else(|| {
                conflict(
                    "POS_STOCK_UNAVAILABLE",
                    "Insufficient product or ingredients for this item.",
                )
            })?;
            if available < quantity {
                return Err(conflict(
                    "POS_STOCK_UNAVAILABLE",
                    "Insufficient product or ingredients for this item.",
                )
                .into());
            }
            availability.insert(key, available - quantity);
            repository
                .reserve_stock(
                    &fulfillment.id,
                    &fulfillment.warehouse_id,
                    &product_id,
                    quantity,
                )
                .await?;
        }
        reserved_fulfillments.push(fulfillment.id.clone());
    }
    for fulfillment_id in reserved_fulfillments {
        repository
            .mark_fulfillment_reserved(&fulfillment_id)
            .await?;
    }
    let payment_id = repository.new_id().await?;
    if !valid_uuid(&payment_id) {
        return Err(source_invalid().into());
    }
    repository
        .insert_payment(&PosPaymentInsert {
            id: payment_id.clone(),
            sale_id: sale.id.clone(),
            company_id: actor.company_id.as_str().to_owned(),
            method: input.method.clone(),
            amount_minor: input.amount_minor,
            tendered_minor: input.tendered_minor,
            reference: input.reference.trim().to_owned(),
            payer_email: input.payer_email.clone(),
            created_by: actor.user_id.as_str().to_owned(),
            now,
        })
        .await?;
    if provider {
        repository
            .queue_stripe_checkout(actor, &sale, &payment_id, now)
            .await?;
    } else if input.method != "transfer" {
        let accounts = payment_accounts(&settings)?;
        let account = if input.method == "cash" {
            accounts.cash.clone()
        } else {
            accounts.edc.clone()
        };
        let credit = if sale.invoice_id.is_some() {
            accounts.receivable.clone()
        } else {
            accounts.advance.clone()
        };
        let finance_payment_id = repository.new_id().await?;
        if !valid_uuid(&finance_payment_id) {
            return Err(source_invalid().into());
        }
        let source_key = format!("receipt:{payment_id}");
        let journal_id = format!("journal-{source_key}");
        finance
            .record_receipt(&PosReceiptRequest {
                pos_payment_id: payment_id.clone(),
                finance_payment_id: finance_payment_id.clone(),
                company_id: actor.company_id.clone(),
                party_id: sale.party_id.clone(),
                number: format!("POS-R-{payment_id}"),
                payment_date: sale.business_date.clone(),
                currency: sale.currency.clone(),
                amount_minor: input.amount_minor,
                account_id: account.clone(),
                journal_id: journal_id.clone(),
                actor_id: actor.user_id.clone(),
                now,
            })
            .await
            .map_err(R::Error::from)?;
        finance
            .post_journal(&PosJournalRequest {
                company_id: actor.company_id.clone(),
                branch_id: Some(
                    RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?,
                ),
                chart_id: accounts.chart_id,
                currency: sale.currency.clone(),
                business_date: sale.business_date.clone(),
                source_key,
                source_id: sale.id.clone(),
                actor_id: actor.user_id.clone(),
                lines: vec![
                    PosJournalLine {
                        account_id: account,
                        debit: input.amount_minor,
                        credit: 0,
                    },
                    PosJournalLine {
                        account_id: credit,
                        debit: 0,
                        credit: input.amount_minor,
                    },
                ],
                now,
            })
            .await
            .map_err(R::Error::from)?;
        repository.settle_payment(&payment_id, now).await?;
    }
    if !repository.bump_payment_pending(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(payment_id, Some(sale.version + 1))
        .acknowledged(PosAcknowledgement::PaymentCreated { sale_id: sale.id }))
}

struct SaleAccounts {
    receivable: String,
    advance: String,
    revenue: String,
    output_tax: String,
    cogs: String,
    inventory: String,
}
fn sale_accounts(settings: &PosSettings) -> Result<SaleAccounts, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(&settings.accounts_json).map_err(|_| {
        request_invalid(
            "POS_ACCOUNT_INVALID",
            "Configured POS accounts are invalid.",
        )
    })?;
    let text = |name: &str| {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                request_invalid(
                    "POS_ACCOUNT_INVALID",
                    "Configured POS accounts are incomplete.",
                )
            })
    };
    Ok(SaleAccounts {
        receivable: text("receivable")?,
        advance: text("advance")?,
        revenue: text("revenue")?,
        output_tax: text("outputTax")?,
        cogs: text("cogs")?,
        inventory: text("inventory")?,
    })
}

async fn sale_complete<R, F, I>(
    actor: &PosActor,
    input: &SaleVersionInput,
    stripe_completion: Option<&StripeSaleCompletion>,
    stock: Option<&[PosStockRow]>,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
{
    let sale = repository
        .sale(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    version_matches(sale.version, input.expected_version)?;
    if sale.state == "completed" {
        return Ok(PosResult::new(sale.id, Some(sale.version)).acknowledged(
            PosAcknowledgement::SaleCompleted {
                invoice_id: sale.invoice_id,
            },
        ));
    }
    if !matches!(sale.state.as_str(), "open" | "held" | "payment_pending") {
        return Err(conflict("POS_SALE_LOCKED", "This bill cannot be closed.").into());
    }
    let accounting_date = stripe_completion
        .and_then(|completion| completion.accounting_date.as_deref())
        .unwrap_or(&sale.business_date);
    let mut settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    settings.accounts_json = sale.accounts_json.clone();
    finance
        .open_period(&actor.company_id, accounting_date)
        .await
        .map_err(R::Error::from)?;
    let lines = repository.sale_lines(&sale.id).await?;
    if lines.is_empty() {
        return Err(request_invalid("POS_EMPTY_SALE", "Add items before closing the bill.").into());
    }
    let paid = repository.sale_paid_total(&sale.id).await?;
    if paid != sale.total_minor {
        return Err(conflict("POS_NOT_PAID", "Payment is incomplete.").into());
    }
    if repository.sale_pending_payments(&sale.id).await? {
        return Err(conflict(
            "POS_PAYMENT_PENDING",
            "Wait for the payment result before closing the bill.",
        )
        .into());
    }
    let accounts = sale_accounts(&settings)?;
    let fulfillments = repository.sale_fulfillment_stock(&sale.id).await?;
    let mut availability: std::collections::HashMap<(String, String), (i64, i64, i64)> =
        std::collections::HashMap::new();
    for row in stock.unwrap_or(&[]) {
        availability.insert(
            (row.warehouse_id.clone(), row.product_id.clone()),
            (row.quantity_milli, row.reserved_milli, row.value_minor),
        );
    }
    for fulfillment in &fulfillments {
        if fulfillment.state == "cancelled" {
            return Err(conflict(
                "POS_ITEM_CANCELLED",
                "Remove cancelled items before closing the bill.",
            )
            .into());
        }
        if fulfillment.kind == "recipe" && fulfillment.state == "draft" {
            return Err(conflict(
                "POS_SEND_KITCHEN",
                "Send items to the kitchen before closing the bill.",
            )
            .into());
        }
        if fulfillment.kind == "recipe" || fulfillment.state == "delivered" {
            continue;
        }
        let parts = ingredients(&fulfillment.recipe_json, fulfillment.quantity_milli)?;
        let own = if fulfillment.reserved {
            repository.fulfillment_reservations(&fulfillment.id).await?
        } else {
            Vec::new()
        };
        if fulfillment.reserved
            && (own.len() != parts.len()
                || parts.iter().any(|(id, qty)| {
                    !own.iter().any(|r| {
                        r.warehouse_id == fulfillment.warehouse_id
                            && r.product_id == *id
                            && r.quantity_milli == *qty
                    })
                }))
        {
            return Err(conflict(
                "POS_STOCK_CHANGED",
                "The bill's ingredient reservation changed.",
            )
            .into());
        }
        let mut consumption = Vec::new();
        let mut cost = 0i64;
        for (product_id, quantity) in parts {
            let key = (fulfillment.warehouse_id.clone(), product_id.clone());
            let (quantity_total, reserved, value) =
                availability.get(&key).copied().ok_or_else(|| {
                    conflict(
                        "POS_STOCK_UNAVAILABLE",
                        "Insufficient product or ingredients for this item.",
                    )
                })?;
            let own_quantity = if fulfillment.reserved { quantity } else { 0 };
            if reserved < own_quantity {
                return Err(
                    conflict("POS_STOCK_CHANGED", "The bill reservation is unavailable.").into(),
                );
            }
            let available = quantity_total.saturating_sub(reserved - own_quantity);
            if available < quantity || quantity_total <= 0 || value < 0 {
                return Err(conflict(
                    "POS_STOCK_UNAVAILABLE",
                    "Insufficient product or ingredients for this item.",
                )
                .into());
            }
            let part_value = if quantity_total == quantity {
                value
            } else {
                scaled(value, quantity, quantity_total)?
            };
            availability.insert(
                key,
                (
                    quantity_total - quantity,
                    reserved - own_quantity,
                    value - part_value,
                ),
            );
            cost = cost.checked_add(part_value).ok_or_else(|| {
                request_invalid("POS_STOCK_UNAVAILABLE", "Review the stock value.")
            })?;
            consumption.push(PosConsumptionPart {
                fulfillment_id: fulfillment.id.clone(),
                warehouse_id: fulfillment.warehouse_id.clone(),
                product_id,
                quantity_milli: quantity,
                expected_value_minor: part_value,
            });
        }
        if !consumption.is_empty() {
            // TS `consume()` rejects backdated stock on every completion path:
            // require the same-transaction Inventory date check for the Stripe
            // accounting date and the ordinary sale business date alike.
            inventory
                .require_consumption_date(&actor.company_id, &consumption, accounting_date)
                .await
                .map_err(R::Error::from)?;
            let expected = inventory
                .queue_consumption(&consumption)
                .await
                .map_err(R::Error::from)?;
            if expected != cost {
                return Err(conflict(
                    "POS_STOCK_CHANGED",
                    "Stock changed. Review it before closing the bill.",
                )
                .into());
            }
            for part in &consumption {
                repository
                    .delete_reservation(&part.fulfillment_id, &part.product_id)
                    .await?;
                let move_id = repository.new_id().await?;
                if !valid_uuid(&move_id) {
                    return Err(source_invalid().into());
                }
                repository
                    .insert_stock_move(
                        &move_id,
                        actor.company_id.as_str(),
                        &part.fulfillment_id,
                        &part.warehouse_id,
                        &part.product_id,
                        part.quantity_milli,
                        part.expected_value_minor,
                        accounting_date,
                        &format!("POS-{}", part.fulfillment_id),
                        now,
                    )
                    .await?;
            }
            if cost > 0 {
                finance
                    .post_journal(&PosJournalRequest {
                        company_id: actor.company_id.clone(),
                        branch_id: Some(
                            RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?,
                        ),
                        chart_id: settings_chart_id(&settings)?,
                        currency: sale.currency.clone(),
                        business_date: accounting_date.to_owned(),
                        source_key: format!("consume:{}", fulfillment.id),
                        source_id: fulfillment.id.clone(),
                        actor_id: actor.user_id.clone(),
                        lines: vec![
                            PosJournalLine {
                                account_id: accounts.cogs.clone(),
                                debit: cost,
                                credit: 0,
                            },
                            PosJournalLine {
                                account_id: accounts.inventory.clone(),
                                debit: 0,
                                credit: cost,
                            },
                        ],
                        now,
                    })
                    .await
                    .map_err(R::Error::from)?;
            }
        }
        repository
            .mark_fulfillment_delivered(&fulfillment.id, cost)
            .await?;
    }
    let invoice_id = repository.new_id().await?;
    if !valid_uuid(&invoice_id) {
        return Err(source_invalid().into());
    }
    let journal_id = format!("journal-sale:{}", sale.id);
    let charge = repository.sale_charge(&sale.id).await?;
    let charge_net = charge.as_ref().map_or(0, |c| c.amounts.subtotal_minor);
    let item_net = sale
        .subtotal_minor
        .checked_sub(charge_net)
        .filter(|v| *v >= 0)
        .ok_or_else(source_invalid)?;
    finance
        .post_journal(&PosJournalRequest {
            company_id: actor.company_id.clone(),
            branch_id: Some(RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?),
            chart_id: settings_chart_id(&settings)?,
            currency: sale.currency.clone(),
            business_date: accounting_date.to_owned(),
            source_key: format!("sale:{}", sale.id),
            source_id: sale.id.clone(),
            actor_id: actor.user_id.clone(),
            lines: {
                let mut lines = vec![
                    PosJournalLine {
                        account_id: accounts.receivable.clone(),
                        debit: sale.total_minor,
                        credit: 0,
                    },
                    PosJournalLine {
                        account_id: accounts.revenue.clone(),
                        debit: 0,
                        credit: item_net,
                    },
                ];
                if charge_net > 0 {
                    lines.push(PosJournalLine {
                        account_id: charge
                            .as_ref()
                            .and_then(|c| c.policy.revenue_account_id.clone())
                            .ok_or_else(source_invalid)?,
                        debit: 0,
                        credit: charge_net,
                    });
                }
                lines.retain(|l| l.debit > 0 || l.credit > 0);
                if sale.tax_minor > 0 {
                    lines.push(PosJournalLine {
                        account_id: accounts.output_tax.clone(),
                        debit: 0,
                        credit: sale.tax_minor,
                    });
                }
                lines
            },
            now,
        })
        .await
        .map_err(R::Error::from)?;
    if paid > 0 {
        finance
            .post_journal(&PosJournalRequest {
                company_id: actor.company_id.clone(),
                branch_id: Some(
                    RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?,
                ),
                chart_id: settings_chart_id(&settings)?,
                currency: sale.currency.clone(),
                business_date: accounting_date.to_owned(),
                source_key: format!("allocate:{}", sale.id),
                source_id: sale.id.clone(),
                actor_id: actor.user_id.clone(),
                lines: vec![
                    PosJournalLine {
                        account_id: accounts.advance.clone(),
                        debit: paid,
                        credit: 0,
                    },
                    PosJournalLine {
                        account_id: accounts.receivable.clone(),
                        debit: 0,
                        credit: paid,
                    },
                ],
                now,
            })
            .await
            .map_err(R::Error::from)?;
    }
    let mut invoice_lines = repository
        .invoice_menu_lines(&sale.id, &accounts.revenue)
        .await?;
    if let Some(charge) = &charge
        && charge.amounts.total_minor > 0
    {
            invoice_lines.push(PosInvoiceLine{source_line_id:format!("charge:{}",sale.id),description:charge.label.clone(),quantity_milli:1000,unit_price_minor:if charge.policy.tax_inclusive{charge.amounts.total_minor}else{charge.amounts.subtotal_minor},tax_bps:charge.policy.tax_bps,subtotal_minor:charge.amounts.subtotal_minor,tax_minor:charge.amounts.tax_minor,account_id:charge.policy.revenue_account_id.clone().ok_or_else(source_invalid)?,source_snapshot:serde_json::json!({"kind":"pos_service_charge","saleId":sale.id,"policy":charge.policy,"guests":charge.guest_count,"baseMinor":charge.amounts.base_minor})});
    }
    finance
        .record_invoice(&PosInvoiceRequest {
            lines: invoice_lines,
            invoice_id: invoice_id.clone(),
            company_id: actor.company_id.clone(),
            party_id: sale.party_id.clone(),
            number: sale.number.clone(),
            invoice_date: accounting_date.to_owned(),
            currency: sale.currency.clone(),
            subtotal_minor: sale.subtotal_minor,
            tax_minor: sale.tax_minor,
            total_minor: sale.total_minor,
            receivable_account_id: accounts.receivable,
            revenue_account_id: accounts.revenue,
            tax_account_id: accounts.output_tax,
            journal_id,
            sale_id: sale.id.clone(),
            actor_id: actor.user_id.clone(),
            now,
        })
        .await
        .map_err(R::Error::from)?;
    // The settled payments allocate to the invoice they paid, and the sale
    // keeps the immutable money evidence a later refund must reverse.
    let settled = repository.sale_settled_payments(&sale.id).await?;
    let allocations = settled
        .into_iter()
        .filter_map(|payment| {
            payment
                .finance_payment_id
                .map(|finance_payment_id| PosInvoiceAllocation {
                    finance_payment_id,
                    amount_minor: payment.amount_minor - payment.refunded_minor,
                })
        })
        .collect::<Vec<_>>();
    if !allocations.is_empty() {
        finance
            .allocate_invoice(&PosInvoiceAllocationRequest {
                company_id: actor.company_id.clone(),
                invoice_id: invoice_id.clone(),
                party_id: sale.party_id.clone(),
                allocations,
                actor_id: actor.user_id.clone(),
                now,
            })
            .await
            .map_err(R::Error::from)?;
    }
    finance
        .capture_sale_money(&PosSaleMoneyRequest {
            company_id: actor.company_id.clone(),
            source_type: "pos_sale".to_owned(),
            source_id: sale.id.clone(),
            amount_kind: "total".to_owned(),
            transaction_date: sale.business_date.clone(),
            currency: sale.currency.clone(),
            currency_scale: 2,
            amount_units: sale.total_minor,
            now,
        })
        .await
        .map_err(R::Error::from)?;
    if !repository.complete_sale(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    repository
        .queue_sale_document(&PosSaleDocumentRequest {
            company_id: actor.company_id.clone(),
            branch_id: RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?,
            sale_id: sale.id.clone(),
            invoice_id: invoice_id.clone(),
            party_id: sale.party_id.clone(),
            currency: sale.currency.clone(),
            business_date: sale.business_date.clone(),
            invoice_date: accounting_date.to_owned(),
            subtotal_minor: sale.subtotal_minor,
            discount_minor: sale.discount_minor,
            tax_minor: sale.tax_minor,
            total_minor: sale.total_minor,
            now,
        })
        .await?;

    Ok(
        PosResult::new(sale.id, Some(sale.version + 1)).acknowledged(
            PosAcknowledgement::SaleCompleted {
                invoice_id: Some(invoice_id),
            },
        ),
    )
}

fn settings_chart_id(settings: &PosSettings) -> Result<String, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(&settings.accounts_json).map_err(|_| {
        request_invalid(
            "POS_ACCOUNT_INVALID",
            "Configured POS accounts are invalid.",
        )
    })?;
    value
        .get("chartId")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| request_invalid("POS_ACCOUNT_INVALID", "Configured POS chart is invalid."))
}

async fn payment_verify_transfer<R, F>(
    actor: &PosActor,
    input: &PaymentVerifyTransferInput,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
{
    let payment = repository
        .payment(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    version_matches(payment.version, input.expected_version)?;
    if payment.method != "transfer" || payment.state != "pending" {
        return Err(conflict(
            "POS_TRANSFER_STATE",
            "Only a pending bank transfer can be verified.",
        )
        .into());
    }
    let sale = repository
        .sale(&actor.company_id, &payment.sale_id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    if matches!(sale.state.as_str(), "cancelled" | "merged") {
        return Err(conflict(
            "POS_PAYMENT_EXCEPTION",
            "Payment for a cancelled bill requires review.",
        )
        .into());
    }
    if repository
        .same_person(
            &actor.company_id,
            actor.user_id.as_str(),
            &payment.created_by,
        )
        .await?
    {
        return Err(independent_review().into());
    }
    let mut settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    settings.accounts_json = sale.accounts_json.clone();
    let accounts = payment_accounts(&settings)?;
    finance
        .open_period(&actor.company_id, &sale.business_date)
        .await
        .map_err(R::Error::from)?;
    let bank = finance
        .bank_transaction(&actor.company_id, &input.bank_transaction_id)
        .await
        .map_err(R::Error::from)?
        .ok_or_else(|| {
            request_invalid(
                "POS_BANK_EVIDENCE_MISMATCH",
                "Match the exact imported bank transaction.",
            )
        })?;
    if bank.version != input.bank_version
        || !matches!(bank.match_status.as_str(), "unmatched" | "proposed")
        || bank.bank_account != accounts.bank
        || bank.currency != sale.currency
        || bank.amount_minor != payment.amount_minor
        || bank.external_id.trim() != payment.reference.trim()
        || bank.transaction_date < sale.business_date
    {
        return Err(request_invalid(
            "POS_BANK_EVIDENCE_MISMATCH",
            "Match the exact imported bank account, reference, date, currency, and amount.",
        )
        .into());
    }
    let finance_payment_id = repository.new_id().await?;
    if !valid_uuid(&finance_payment_id) {
        return Err(source_invalid().into());
    }
    let credit = if sale.invoice_id.is_some() {
        accounts.receivable.clone()
    } else {
        accounts.advance.clone()
    };
    let source_key = format!("receipt:{}", payment.id);
    let journal_id = format!("journal-{source_key}");
    finance
        .record_receipt(&PosReceiptRequest {
            pos_payment_id: payment.id.clone(),
            finance_payment_id: finance_payment_id.clone(),
            company_id: actor.company_id.clone(),
            party_id: sale.party_id.clone(),
            number: format!("POS-R-{}", payment.id),
            payment_date: bank.transaction_date.clone(),
            currency: sale.currency.clone(),
            amount_minor: payment.amount_minor,
            account_id: accounts.bank.clone(),
            journal_id,
            actor_id: actor.user_id.clone(),
            now,
        })
        .await
        .map_err(R::Error::from)?;
    finance
        .post_journal(&PosJournalRequest {
            company_id: actor.company_id.clone(),
            branch_id: Some(RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?),
            chart_id: accounts.chart_id,
            currency: sale.currency.clone(),
            business_date: sale.business_date.clone(),
            source_key,
            source_id: sale.id.clone(),
            actor_id: actor.user_id.clone(),
            lines: vec![
                PosJournalLine {
                    account_id: accounts.bank,
                    debit: payment.amount_minor,
                    credit: 0,
                },
                PosJournalLine {
                    account_id: credit,
                    debit: 0,
                    credit: payment.amount_minor,
                },
            ],
            now,
        })
        .await
        .map_err(R::Error::from)?;
    repository.settle_payment(&payment.id, now).await?;
    finance
        .attach_bank_payment(&bank.id, &finance_payment_id)
        .await
        .map_err(R::Error::from)?;
    if !repository.bump_payment_pending(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(
        PosResult::new(payment.id, Some(payment.version + 1)).acknowledged(
            PosAcknowledgement::TransferVerified {
                sale_id: sale.id,
                bank_transaction_id: bank.id,
            },
        ),
    )
}

async fn payment_cancel_transfer<R>(
    actor: &PosActor,
    input: &PaymentCancelTransferInput,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
{
    let payment = repository
        .payment(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    version_matches(payment.version, input.expected_version)?;
    if payment.method != "transfer" || payment.state != "pending" {
        return Err(conflict(
            "POS_TRANSFER_STATE",
            "Only a pending bank transfer can be cancelled.",
        )
        .into());
    }
    let sale = repository
        .sale(&actor.company_id, &payment.sale_id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    repository.cancel_payment(&payment.id, now).await?;
    let paid = repository.sale_paid_total(&sale.id).await?;
    let state = if paid > 0 { "payment_pending" } else { "open" };
    if !repository.reopen_sale(&sale.id, state, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(payment.id, Some(payment.version + 1))
        .acknowledged(PosAcknowledgement::TransferCancelled { sale_id: sale.id }))
}

struct RefundAccounts {
    chart_id: String,
    cash: String,
    bank: String,
    edc: String,
    revenue: String,
    advance: String,
    output_tax: String,
    refund: String,
    inventory: String,
    cogs: String,
}
fn refund_accounts(settings: &PosSettings) -> Result<RefundAccounts, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(&settings.accounts_json).map_err(|_| {
        request_invalid(
            "POS_ACCOUNT_INVALID",
            "Configured POS accounts are invalid.",
        )
    })?;
    let text = |name: &str| {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                request_invalid(
                    "POS_ACCOUNT_INVALID",
                    "Configured POS accounts are incomplete.",
                )
            })
    };
    Ok(RefundAccounts {
        chart_id: text("chartId")?,
        cash: text("cash")?,
        bank: text("bank")?,
        edc: text("edc")?,
        revenue: text("revenue")?,
        advance: text("advance")?,
        output_tax: text("outputTax")?,
        refund: text("refund")?,
        inventory: text("inventory")?,
        cogs: text("cogs")?,
    })
}

struct RefundPart {
    line_id: String,
    quantity_milli: i64,
    restock: bool,
    subtotal_minor: i64,
    tax_minor: i64,
    previous_returned: i64,
}
fn refund_parts(lines_json: &str) -> Result<Vec<RefundPart>, BusinessError> {
    let invalid = || {
        request_invalid(
            "POS_REFUND_CHANGED",
            "This refund changed. Create a new request.",
        )
    };
    let value: serde_json::Value = serde_json::from_str(lines_json).map_err(|_| invalid())?;
    let parts = value.as_array().ok_or_else(invalid)?;
    parts
        .iter()
        .map(|part| {
            let line_id = part
                .get("lineId")
                .and_then(|value| value.as_str())
                .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                .ok_or_else(invalid)?
                .to_owned();
            let quantity_milli = part
                .get("quantityMilli")
                .and_then(|value| value.as_i64())
                .filter(|value| *value > 0)
                .ok_or_else(invalid)?;
            let subtotal_minor = part
                .get("subtotalMinor")
                .and_then(|value| value.as_i64())
                .filter(|value| *value >= 0)
                .ok_or_else(invalid)?;
            let tax_minor = part
                .get("taxMinor")
                .and_then(|value| value.as_i64())
                .filter(|value| *value >= 0)
                .ok_or_else(invalid)?;
            let previous_returned = part
                .get("previousReturned")
                .and_then(|value| value.as_i64())
                .filter(|value| *value >= 0)
                .ok_or_else(invalid)?;
            Ok(RefundPart {
                line_id,
                quantity_milli,
                restock: part
                    .get("restock")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false),
                subtotal_minor,
                tax_minor,
                previous_returned,
            })
        })
        .collect()
}

async fn refund_approve<R, F, I>(
    actor: &PosActor,
    input: &RefundApproveInput,
    repository: &mut R,
    finance: &mut F,
    inventory: &mut I,
    now: TimestampMillis,
) -> Result<PosResult, R::Error>
where
    R: PosCommandRepository,
    F: PosFinancePort,
    I: PosInventoryPort,
{
    let refund = repository
        .refund_detail(&actor.company_id, &input.id)
        .await?
        .ok_or_else(not_found)?;
    version_matches(refund.version, input.expected_version)?;
    if refund.state != "requested" {
        return Err(conflict(
            "POS_REFUND_CHANGED",
            "This refund already changed. Refresh the queue.",
        )
        .into());
    }
    let sale = repository
        .sale(&actor.company_id, &refund.sale_id)
        .await?
        .ok_or_else(not_found)?;
    scope_sale(actor, &sale)?;
    if repository
        .same_person(
            &actor.company_id,
            actor.user_id.as_str(),
            &refund.requested_by,
        )
        .await?
    {
        return Err(independent_review().into());
    }
    if (refund.kind == "sale" && sale.state != "completed")
        || (refund.kind == "advance" && sale.state == "completed")
    {
        return Err(conflict("POS_REFUND_CHANGED", "Bill status changed.").into());
    }
    let mut settings = repository
        .settings(&actor.company_id)
        .await?
        .ok_or_else(setup_required)?;
    settings.accounts_json = sale.accounts_json.clone();
    let accounts = refund_accounts(&settings)?;
    finance
        .open_period(&actor.company_id, &refund.accounting_date)
        .await
        .map_err(R::Error::from)?;
    let payments = repository.sale_succeeded_payments(&sale.id).await?;
    let available = payments
        .iter()
        .try_fold(0i64, |total, payment| {
            total.checked_add(payment.amount_minor - payment.refunded_minor)
        })
        .ok_or_else(|| {
            request_invalid(
                "POS_REFUND_EXCEEDED",
                "Refund exceeds the remaining payment amount.",
            )
        })?;
    if available < refund.amount_minor {
        return Err(request_invalid(
            "POS_REFUND_EXCEEDED",
            "Refund exceeds the remaining payment amount.",
        )
        .into());
    }
    if refund.kind == "sale" {
        for part in refund_parts(&refund.lines_json)? {
            let line = repository
                .refund_line(&sale.id, &part.line_id)
                .await?
                .ok_or_else(|| {
                    request_invalid(
                        "POS_REFUND_CHANGED",
                        "This item changed. Create a new refund request.",
                    )
                })?;
            if line.returned_milli != part.previous_returned
                || part.quantity_milli + line.returned_milli > line.quantity_milli
            {
                return Err(request_invalid(
                    "POS_REFUND_CHANGED",
                    "This item has already been refunded. Create a new request.",
                )
                .into());
            }
            let mut restored_cost = 0i64;
            if part.restock {
                let fulfillment = repository
                    .fulfillment_return_facts(&line.fulfillment_id)
                    .await?
                    .ok_or_else(|| {
                        request_invalid(
                            "POS_RETURN_NOT_STOCK",
                            "Only delivered items can be returned to inventory.",
                        )
                    })?;
                if fulfillment.kind != "stock" || fulfillment.state != "delivered" {
                    return Err(request_invalid(
                        "POS_RETURN_NOT_STOCK",
                        "Only delivered items can be returned to inventory.",
                    )
                    .into());
                }
                restored_cost = portion(
                    fulfillment.cost_minor,
                    line.returned_milli,
                    part.quantity_milli,
                    fulfillment.quantity_milli,
                )?;
                if restored_cost > 0 {
                    inventory
                        .queue_return(&[PosReturnPart {
                            fulfillment_id: fulfillment.fulfillment_id.clone(),
                            warehouse_id: fulfillment.warehouse_id.clone(),
                            product_id: fulfillment.product_id.clone(),
                            quantity_milli: part.quantity_milli,
                            expected_value_minor: restored_cost,
                        }])
                        .await
                        .map_err(R::Error::from)?;
                    let move_id = repository.new_id().await?;
                    if !valid_uuid(&move_id) {
                        return Err(source_invalid().into());
                    }
                    repository
                        .insert_stock_return(
                            &move_id,
                            actor.company_id.as_str(),
                            &line.fulfillment_id,
                            &fulfillment.warehouse_id,
                            &fulfillment.product_id,
                            part.quantity_milli,
                            restored_cost,
                            &refund.accounting_date,
                            &refund.id,
                            &sale.number,
                            now,
                        )
                        .await?;
                    finance
                        .post_journal(&PosJournalRequest {
                            company_id: actor.company_id.clone(),
                            branch_id: Some(
                                RecordId::new(sale.branch_id.as_str())
                                    .map_err(|_| source_invalid())?,
                            ),
                            chart_id: accounts.chart_id.clone(),
                            currency: sale.currency.clone(),
                            business_date: refund.accounting_date.clone(),
                            source_key: format!("return:{}:{}", refund.id, line.id),
                            source_id: refund.id.clone(),
                            actor_id: actor.user_id.clone(),
                            lines: vec![
                                PosJournalLine {
                                    account_id: accounts.inventory.clone(),
                                    debit: restored_cost,
                                    credit: 0,
                                },
                                PosJournalLine {
                                    account_id: accounts.cogs.clone(),
                                    debit: 0,
                                    credit: restored_cost,
                                },
                            ],
                            now,
                        })
                        .await
                        .map_err(R::Error::from)?;
                }
            }
            repository
                .update_line_return(
                    &line.id,
                    part.quantity_milli,
                    part.subtotal_minor + part.tax_minor,
                    part.tax_minor,
                    restored_cost,
                )
                .await?;
        }
    }
    let credit = if refund.kind == "advance" {
        accounts.advance.clone()
    } else {
        accounts.revenue.clone()
    };
    let charge = repository.refund_charge(&refund.id).await?;
    if refund.kind != "sale" && charge.is_some() {
        return Err(source_invalid().into());
    }
    let charge_net = charge.as_ref().map_or(0, |(c, _)| c.subtotal_minor);
    let item_net = (refund.amount_minor - refund.tax_minor)
        .checked_sub(charge_net)
        .filter(|v| *v >= 0)
        .ok_or_else(source_invalid)?;
    let mut refund_lines = Vec::new();
    if item_net > 0 {
        refund_lines.push(PosJournalLine {
            account_id: credit,
            debit: item_net,
            credit: 0,
        });
    }
    if let Some((amounts, account)) = charge
        && amounts.subtotal_minor > 0
    {
        refund_lines.push(PosJournalLine {
            account_id: account,
            debit: amounts.subtotal_minor,
            credit: 0,
        });
    }
    if refund.tax_minor > 0 {
        refund_lines.push(PosJournalLine {
            account_id: accounts.output_tax.clone(),
            debit: refund.tax_minor,
            credit: 0,
        });
    }
    refund_lines.push(PosJournalLine {
        account_id: accounts.refund.clone(),
        debit: 0,
        credit: refund.amount_minor,
    });
    finance
        .post_journal(&PosJournalRequest {
            company_id: actor.company_id.clone(),
            branch_id: Some(RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?),
            chart_id: accounts.chart_id.clone(),
            currency: sale.currency.clone(),
            business_date: refund.accounting_date.clone(),
            source_key: format!("refund:{}", refund.id),
            source_id: refund.id.clone(),
            actor_id: actor.user_id.clone(),
            lines: refund_lines,
            now,
        })
        .await
        .map_err(R::Error::from)?;
    if payments.iter().any(|payment| payment.method == "cash") {
        let Some(shift_id) = refund.payout_shift_id.as_deref() else {
            return Err(conflict(
                "POS_REFUND_SHIFT_REQUIRED",
                "Specify an open cash session for the cash refund payout.",
            )
            .into());
        };
        let shift = repository.shift(&actor.company_id, shift_id).await?;
        if shift.is_none_or(|shift| shift.state != "open") {
            return Err(conflict(
                "POS_REFUND_SHIFT_REQUIRED",
                "Specify an open cash session for the cash refund payout.",
            )
            .into());
        }
    }
    let mut remaining = refund.amount_minor;
    for payment in &payments {
        let available = payment.amount_minor - payment.refunded_minor;
        let amount = remaining.min(available);
        if amount <= 0 {
            continue;
        }
        if payment.method.starts_with("stripe_") {
            if !matches!(payment.method.as_str(), "stripe_card" | "stripe_promptpay")
                || !repository.native_stripe_enabled()
            {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "POS_REFUND_PROVIDER_UNAVAILABLE",
                    "The native refund provider is not configured.",
                )
                .into());
            }
            let refund_payment_id = repository.new_id().await?;
            if !valid_uuid(&refund_payment_id) {
                return Err(source_invalid().into());
            }
            repository
                .queue_native_stripe_refund(
                    actor,
                    &refund.id,
                    &refund_payment_id,
                    &payment.id,
                    amount,
                    now,
                )
                .await?;
            // Reserve the approved amount immediately; actual Finance payout only
            // follows verified provider success. A second request cannot spend it.
            repository
                .bump_payment_refunded(&payment.id, amount, now)
                .await?;
            remaining -= amount;
            continue;
        }
        let account = match payment.method.as_str() {
            "cash" => accounts.cash.clone(),
            "transfer" => accounts.bank.clone(),
            "edc" => accounts.edc.clone(),
            _ => {
                return Err(request_invalid(
                    "POS_REFUND_METHOD",
                    "This payment cannot be refunded yet.",
                )
                .into());
            }
        };
        let refund_payment_id = repository.new_id().await?;
        if !valid_uuid(&refund_payment_id) {
            return Err(source_invalid().into());
        }
        repository
            .insert_refund_payment(&refund_payment_id, &refund.id, &payment.id, amount)
            .await?;
        repository
            .bump_payment_refunded(&payment.id, amount, now)
            .await?;
        let finance_payment_id = repository.new_id().await?;
        if !valid_uuid(&finance_payment_id) {
            return Err(source_invalid().into());
        }
        let source_key = format!("refund-payment:{refund_payment_id}");
        let journal_id = format!("journal-{source_key}");
        finance
            .record_refund_payment(&PosRefundPaymentRequest {
                finance_payment_id,
                company_id: actor.company_id.clone(),
                party_id: sale.party_id.clone(),
                number: format!("POS-REF-{refund_payment_id}"),
                payment_date: refund.accounting_date.clone(),
                currency: sale.currency.clone(),
                amount_minor: amount,
                account_id: account.clone(),
                journal_id,
                actor_id: actor.user_id.clone(),
                now,
            })
            .await
            .map_err(R::Error::from)?;
        finance
            .post_journal(&PosJournalRequest {
                company_id: actor.company_id.clone(),
                branch_id: Some(
                    RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?,
                ),
                chart_id: accounts.chart_id.clone(),
                currency: sale.currency.clone(),
                business_date: refund.accounting_date.clone(),
                source_key,
                source_id: refund.id.clone(),
                actor_id: actor.user_id.clone(),
                lines: vec![
                    PosJournalLine {
                        account_id: accounts.refund.clone(),
                        debit: amount,
                        credit: 0,
                    },
                    PosJournalLine {
                        account_id: account,
                        debit: 0,
                        credit: amount,
                    },
                ],
                now,
            })
            .await
            .map_err(R::Error::from)?;
        remaining -= amount;
    }
    if remaining > 0 {
        return Err(request_invalid(
            "POS_REFUND_EXCEEDED",
            "Refund exceeds the remaining payment amount.",
        )
        .into());
    }
    if !repository
        .complete_refund(&refund.id, actor.user_id.as_str(), now)
        .await?
    {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(refund.id, Some(refund.version + 1)))
}

/// Settle only immutable, already-verified native provider evidence. A browser
/// callback or arbitrary paid timestamp cannot satisfy the repository source.
/// Composition flushes these real owner effects on this same Holding unit.
pub async fn settle_native_stripe_payment<R: PosCommandRepository, F: PosFinancePort>(
    payment: &crate::domain::stripe::StripePaymentSnapshot,
    evidence: &crate::domain::stripe::StripePaymentEvidence,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<PosResult, R::Error> {
    use crate::domain::stripe::StripePaymentEvidence;
    let StripePaymentEvidence::Paid {
        session_id,
        payment_intent_id,
        paid_at,
    } = evidence
    else {
        return Err(source_invalid().into());
    };
    payment.validate()?;
    let facts = repository
        .require_native_stripe_paid(payment, session_id, payment_intent_id, *paid_at)
        .await?;
    if facts.state == "succeeded" {
        if facts
            .finance_payment_id
            .as_deref()
            .is_none_or(|id| !valid_uuid(id))
        {
            return Err(source_invalid().into());
        }
        return Ok(PosResult::new(facts.id, Some(facts.version)));
    }
    if !matches!(facts.state.as_str(), "requested" | "pending" | "exception") {
        return Err(conflict(
            "POS_PAYMENT_EXCEPTION",
            "The paid provider attempt needs recovery before another charge.",
        )
        .into());
    }
    let company = CompanyId::new(payment.company_id.as_str()).map_err(|_| source_invalid())?;
    let sale = repository
        .sale(&company, &facts.sale_id)
        .await?
        .ok_or_else(not_found)?;
    if sale.branch_id != payment.branch_id
        || sale.currency != payment.currency
        || facts.amount_minor != payment.amount_minor
        || matches!(sale.state.as_str(), "cancelled" | "merged")
    {
        return Err(conflict(
            "POS_PAYMENT_EXCEPTION",
            "The verified money belongs to a bill requiring review.",
        )
        .into());
    }
    let date = repository
        .business_date(&company, TimestampMillis::new(*paid_at))
        .await?;
    finance
        .open_period(&company, &date)
        .await
        .map_err(R::Error::from)?;
    let accounts: serde_json::Value =
        serde_json::from_str(&sale.accounts_json).map_err(|_| source_invalid())?;
    let account = |key: &str| {
        accounts
            .get(key)
            .and_then(serde_json::Value::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                request_invalid(
                    "POS_ACCOUNT_INVALID",
                    "Review the bill's captured Stripe and customer accounts.",
                )
            })
    };
    let stripe = account("stripe")?;
    let credit = account(if sale.invoice_id.is_some() {
        "receivable"
    } else {
        "advance"
    })?;
    let finance_payment_id = repository.new_id().await?;
    if !valid_uuid(&finance_payment_id) {
        return Err(source_invalid().into());
    }
    let user = erpx_platform_shared_server::public::UserId::new("system:stripe")
        .map_err(|_| source_invalid())?;
    let source = format!("receipt:{}", facts.id);
    let journal = format!("journal-{source}");
    finance
        .record_receipt(&PosReceiptRequest {
            pos_payment_id: facts.id.clone(),
            finance_payment_id,
            company_id: company.clone(),
            party_id: sale.party_id.clone(),
            number: format!("POS-R-{}", facts.id),
            payment_date: date.clone(),
            currency: sale.currency.clone(),
            amount_minor: facts.amount_minor,
            account_id: stripe.clone(),
            journal_id: journal,
            actor_id: user.clone(),
            now,
        })
        .await
        .map_err(R::Error::from)?;
    finance
        .post_journal(&PosJournalRequest {
            company_id: company,
            branch_id: Some(RecordId::new(sale.branch_id.as_str()).map_err(|_| source_invalid())?),
            chart_id: account("chartId")?,
            currency: sale.currency.clone(),
            business_date: date,
            source_key: source,
            source_id: sale.id.clone(),
            actor_id: user,
            lines: vec![
                PosJournalLine {
                    account_id: stripe,
                    debit: facts.amount_minor,
                    credit: 0,
                },
                PosJournalLine {
                    account_id: credit,
                    debit: 0,
                    credit: facts.amount_minor,
                },
            ],
            now,
        })
        .await
        .map_err(R::Error::from)?;
    repository.settle_payment(&facts.id, now).await?;
    if !repository.bump_payment_pending(&sale.id, now).await? {
        return Err(version_conflict().into());
    }
    Ok(PosResult::new(facts.id, Some(facts.version + 1)))
}

/// Apply an immutable successful native refund proof. Approval already booked
/// the refund liability; this settles that liability through real Finance ports.
pub async fn settle_native_stripe_refund<R: PosCommandRepository, F: PosFinancePort>(
    payment: &crate::domain::stripe::StripePaymentSnapshot,
    refund_payment_id: &str,
    provider_id: &str,
    amount: i64,
    repository: &mut R,
    finance: &mut F,
    now: TimestampMillis,
) -> Result<(), R::Error> {
    let facts = repository
        .require_native_stripe_refund(payment, refund_payment_id, provider_id, amount)
        .await?;
    if facts.state == "succeeded" {
        if facts
            .finance_payment_id
            .as_deref()
            .is_none_or(|id| !valid_uuid(id))
        {
            return Err(source_invalid().into());
        }
        return Ok(());
    }
    if !matches!(facts.state.as_str(), "requested" | "pending") || facts.amount_minor != amount {
        return Err(source_invalid().into());
    }
    let company = CompanyId::new(&payment.company_id).map_err(|_| source_invalid())?;
    let refund = repository
        .refund_detail(&company, &facts.refund_id)
        .await?
        .ok_or_else(not_found)?;
    let sale = repository
        .sale(&company, &payment.sale_id)
        .await?
        .ok_or_else(not_found)?;
    if refund.sale_id != sale.id
        || refund.state != "processing"
        || sale.branch_id != payment.branch_id
        || sale.currency != payment.currency
    {
        return Err(source_invalid().into());
    }
    finance
        .open_period(&company, &refund.accounting_date)
        .await
        .map_err(R::Error::from)?;
    let a: serde_json::Value =
        serde_json::from_str(&sale.accounts_json).map_err(|_| source_invalid())?;
    let account = |key: &str| {
        a.get(key)
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or_else(source_invalid)
    };
    let stripe = account("stripe")?;
    let refund_account = account("refund")?;
    let chart = account("chartId")?;
    let id = repository.new_id().await?;
    if !valid_uuid(&id) {
        return Err(source_invalid().into());
    }
    let source = format!("refund-payment:{refund_payment_id}");
    let actor = erpx_platform_shared_server::public::UserId::new("system:stripe")
        .map_err(|_| source_invalid())?;
    finance
        .record_refund_payment(&PosRefundPaymentRequest {
            finance_payment_id: id.clone(),
            company_id: company.clone(),
            party_id: sale.party_id.clone(),
            number: format!("POS-REF-{refund_payment_id}"),
            payment_date: refund.accounting_date.clone(),
            currency: sale.currency.clone(),
            amount_minor: amount,
            account_id: stripe.clone(),
            journal_id: format!("journal-{source}"),
            actor_id: actor.clone(),
            now,
        })
        .await
        .map_err(R::Error::from)?;
    finance
        .post_journal(&PosJournalRequest {
            company_id: company,
            branch_id: Some(RecordId::new(&sale.branch_id).map_err(|_| source_invalid())?),
            chart_id: chart,
            currency: sale.currency,
            business_date: refund.accounting_date,
            source_key: source,
            source_id: refund.id,
            actor_id: actor,
            lines: vec![
                PosJournalLine {
                    account_id: refund_account,
                    debit: amount,
                    credit: 0,
                },
                PosJournalLine {
                    account_id: stripe,
                    debit: 0,
                    credit: amount,
                },
            ],
            now,
        })
        .await
        .map_err(R::Error::from)?;
    repository
        .settle_native_refund(refund_payment_id, &id, now)
        .await
}

#[cfg(test)]
mod customer_bootstrap_tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CommandKey, HoldingId, RecordId, UserId};

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    #[derive(Default)]
    #[allow(clippy::type_complexity)]
    struct FakeRepo {
        duplicate_name: Option<String>,
        duplicate_args: Vec<(String, String, String)>,
        settings_row: Option<PosSettings>,
        inserted_customer: Option<(String, String, String, String, Option<String>, Option<String>, String)>,
        ids: Vec<String>,
        company_exists: bool,
        settings_exists: bool,
        registers: Vec<PosRegister>,
        commerce: Option<PosBootstrapCommerceSettings>,
        chart_currency: Option<String>,
        valid_accounts: bool,
        warehouse_in_branch: bool,
        warehouses: Vec<PosBootstrapWarehouse>,
        bank_accounts: Vec<String>,
        existing_codes: Vec<String>,
        inserted_accounts: Vec<(String, String, String, String, Option<String>, bool, String)>,
        existing_register_names: Vec<String>,
        inserted_settings: Option<(String, String)>,
        inserted_register: Option<(String, String, String, String, String, String)>,
        prepared: Option<(String, String)>,
        chain: bool,
        business_date_value: Option<String>,
        day_writable_value: Option<bool>,
        inserted_shift: Option<(String, String, i64, String)>,
        receipts: Vec<(String, String, String)>,
        open_refunds: Vec<PosRefundDetail>,
    }

    fn id_queue(count: u64) -> Vec<String> {
        (1..=count)
            .map(|n| format!("00000000-0000-4000-8000-{n:012}"))
            .collect()
    }

    #[allow(unused_variables, clippy::useless_conversion)]
    impl PosCommandRepository for FakeRepo {
        type Error = BusinessError;

        fn digest<'a>(&'a mut self, value: &'a str) -> PosFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok("0".repeat(64)) })
        }
        fn receipt<'a>(&'a mut self, key: &'a str) -> PosFuture<'a, Option<PosReceipt>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn insert_receipt<'a>(
            &'a mut self,
            key: &'a str,
            company: &'a CompanyId,
            request_hash: &'a str,
            result_json: &'a str,
            now: TimestampMillis,
        ) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.receipts
                    .push((key.to_owned(), request_hash.to_owned(), result_json.to_owned()));
                Ok(true)
            })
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
            Box::pin(async move {
                Ok(self
                    .ids
                    .pop()
                    .unwrap_or_else(|| "00000000-0000-4000-8000-000000000999".to_owned()))
            })
        }
        fn settings<'a>(
            &'a mut self,
            company: &'a CompanyId,
        ) -> PosFuture<'a, Option<PosSettings>, Self::Error> {
            Box::pin(async move { Ok(self.settings_row.clone()) })
        }
        fn pos_customer_duplicate_name<'a>(
            &'a mut self,
            company: &'a CompanyId,
            name: &'a str,
            phone_digits: &'a str,
            email: &'a str,
        ) -> PosFuture<'a, Option<String>, Self::Error> {
            Box::pin(async move {
                self.duplicate_args
                    .push((name.to_owned(), phone_digits.to_owned(), email.to_owned()));
                Ok(self.duplicate_name.clone())
            })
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
            Box::pin(async move {
                self.inserted_customer = Some((
                    customer_id.to_owned(),
                    code.to_owned(),
                    name.to_owned(),
                    currency.to_owned(),
                    phone.map(str::to_owned),
                    email.map(str::to_owned),
                    address_json.to_owned(),
                ));
                Ok(())
            })
        }
        fn bootstrap_company_exists<'a>(&'a mut self, company: &'a CompanyId) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.company_exists) })
        }
        fn bootstrap_settings_exists<'a>(&'a mut self, company: &'a CompanyId) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.settings_exists) })
        }
        fn bootstrap_registers<'a>(&'a mut self, company: &'a CompanyId, mode: &'a str) -> PosFuture<'a, Vec<PosRegister>, Self::Error> {
            Box::pin(async move { Ok(self.registers.clone()) })
        }
        fn bootstrap_commerce_settings<'a>(&'a mut self, company: &'a CompanyId) -> PosFuture<'a, Option<PosBootstrapCommerceSettings>, Self::Error> {
            Box::pin(async move { Ok(self.commerce.clone()) })
        }
        fn bootstrap_chart_currency<'a>(&'a mut self, chart_id: &'a str, company: &'a CompanyId) -> PosFuture<'a, Option<String>, Self::Error> {
            Box::pin(async move { Ok(self.chart_currency.clone()) })
        }
        fn bootstrap_account_exists<'a>(&'a mut self, account_id: &'a str, company: &'a CompanyId, chart_id: &'a str, category: &'a str, currency: &'a str) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.valid_accounts) })
        }
        fn bootstrap_warehouse_in_branch<'a>(&'a mut self, warehouse_id: &'a str, company: &'a CompanyId, branch_id: &'a str) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.warehouse_in_branch) })
        }
        fn bootstrap_warehouses<'a>(&'a mut self, company: &'a CompanyId) -> PosFuture<'a, Vec<PosBootstrapWarehouse>, Self::Error> {
            Box::pin(async move { Ok(self.warehouses.clone()) })
        }
        fn bootstrap_bank_accounts<'a>(&'a mut self, company: &'a CompanyId, chart_id: &'a str, currency: &'a str) -> PosFuture<'a, Vec<String>, Self::Error> {
            Box::pin(async move { Ok(self.bank_accounts.clone()) })
        }
        fn bootstrap_account_code_exists<'a>(&'a mut self, chart_id: &'a str, code: &'a str) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.existing_codes.iter().any(|c| c == code)) })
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
            Box::pin(async move {
                self.inserted_accounts.push((
                    account_id.to_owned(),
                    code.to_owned(),
                    name.to_owned(),
                    category.to_owned(),
                    currency.map(str::to_owned),
                    is_control,
                    control_kind.to_owned(),
                ));
                Ok(())
            })
        }
        fn bootstrap_register_name_exists<'a>(&'a mut self, company: &'a CompanyId, branch_id: &'a str, name: &'a str) -> PosFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.existing_register_names.iter().any(|n| n == name)) })
        }
        fn insert_bootstrap_settings<'a>(&'a mut self, company: &'a CompanyId, currency: &'a str, accounts_json: &'a str) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.inserted_settings = Some((currency.to_owned(), accounts_json.to_owned()));
                if self.chain {
                    self.settings_row = Some(PosSettings {
                        enabled: true,
                        currency: currency.to_owned(),
                        cashier_discount_bps: 0,
                        accounts_json: accounts_json.to_owned(),
                        accounting_approved_by: None,
                        accounting_prepared_by: None,
                        catalogue_schedules_json: "{}".to_owned(),
                        version: 1,
                    });
                }
                Ok(())
            })
        }
        fn insert_bootstrap_register<'a>(&'a mut self, register_id: &'a str, company: &'a CompanyId, branch_id: &'a str, warehouse_id: &'a str, name: &'a str, mode: &'a str) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.inserted_register = Some((
                    register_id.to_owned(),
                    branch_id.to_owned(),
                    warehouse_id.to_owned(),
                    name.to_owned(),
                    mode.to_owned(),
                    company.as_str().to_owned(),
                ));
                if self.chain {
                    self.registers.push(PosRegister {
                        id: register_id.to_owned(),
                        company_id: company.as_str().to_owned(),
                        branch_id: branch_id.to_owned(),
                        warehouse_id: warehouse_id.to_owned(),
                        name: name.to_owned(),
                        mode: mode.to_owned(),
                        active: true,
                        property_id: None,
                    });
                }
                Ok(())
            })
        }
        fn prepare_bootstrap_accounting<'a>(&'a mut self, company: &'a CompanyId, accounts_json: &'a str, prepared_by: &'a str) -> PosFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.prepared = Some((accounts_json.to_owned(), prepared_by.to_owned()));
                if self.chain {
                    if let Some(row) = &mut self.settings_row {
                        row.accounts_json = accounts_json.to_owned();
                        row.accounting_prepared_by = Some(prepared_by.to_owned());
                        row.accounting_approved_by = None;
                    }
                }
                Ok(())
            })
        }
            fn business_date<'a>(
        &'a mut self,
        company: &'a CompanyId,
        now: TimestampMillis,
    ) -> PosFuture<'a, String, Self::Error> {
        Box::pin(async move {
            if self.chain {
                Ok(self.business_date_value.clone().unwrap_or_else(|| "2026-01-15".to_owned()))
            } else {
                Err(source_invalid().into())
            }
        })
    }
    fn same_person<'a>(
        &'a mut self,
        company: &'a CompanyId,
        left: &'a str,
        right: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            if self.chain { Ok(left == right) } else { Err(source_invalid().into()) }
        })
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
        Box::pin(async move {
            if !self.chain {
                Err(source_invalid().into())
            } else {
                match &mut self.settings_row {
                    Some(row) if row.version == expected_version => {
                        row.accounting_approved_by = Some(approved_by.to_owned());
                        row.version += 1;
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
        })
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
        Box::pin(async move {
            if self.chain {
                Ok(self.registers.iter().find(|row| row.id == register_id).cloned())
            } else {
                Err(source_invalid().into())
            }
        })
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
        Box::pin(async move {
            if self.inserted_shift.is_some() {
                Ok(true)
            } else if self.chain {
                Ok(false)
            } else {
                Err(source_invalid().into())
            }
        })
    }
    fn day_writable<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        business_date: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            if self.chain { Ok(self.day_writable_value.unwrap_or(false)) } else { Err(source_invalid().into()) }
        })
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
        Box::pin(async move {
            if self.chain {
                self.inserted_shift = Some((id.to_owned(), register.id.clone(), opening_minor, business_date.to_owned()));
                Ok(())
            } else {
                Err(source_invalid().into())
            }
        })
    }
    fn open_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn unapproved_cash<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn cash_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn cash_refunds<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
        Box::pin(async { Err(source_invalid().into()) })
    }
    fn approved_movements<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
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
    fn sale_lines<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, Vec<PosLine>, Self::Error> {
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
    fn insert_line<'a>(&'a mut self, line: &'a PosLineInsert) -> PosFuture<'a, (), Self::Error> {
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
    fn sale_open_refunds<'a>(
        &'a mut self,
        company: &'a CompanyId,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosRefundDetail>, Self::Error> {
        Box::pin(async move {
            let _ = company;
            Ok(self
                .open_refunds
                .iter()
                .filter(|refund| refund.sale_id == sale_id)
                .cloned()
                .collect())
        })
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
    fn reject_refund<'a>(
        &'a mut self,
        refund_id: &'a str,
        expected_version: i64,
        actor: &'a PosActor,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async { Err(source_invalid().into()) })
    }
    }

    struct FakeFinance {
        period_open: bool,
    }
    #[allow(unused_variables)]
    impl PosFinancePort for FakeFinance {
        fn open_period<'a>(&'a mut self, company: &'a CompanyId, date: &'a str) -> PosFuture<'a, ()> {
            Box::pin(async move {
                if self.period_open { Ok(()) } else { Err(source_invalid()) }
            })
        }
        fn post_journal<'a>(&'a mut self, request: &'a PosJournalRequest) -> PosFuture<'a, Option<String>> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn party_exists<'a>(&'a mut self, company: &'a CompanyId, party_id: &'a str) -> PosFuture<'a, bool> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn record_receipt<'a>(&'a mut self, request: &'a PosReceiptRequest) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn record_invoice<'a>(&'a mut self, request: &'a PosInvoiceRequest) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn bank_transaction<'a>(&'a mut self, company: &'a CompanyId, id: &'a str) -> PosFuture<'a, Option<PosBankTransaction>> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn attach_bank_payment<'a>(&'a mut self, bank_transaction_id: &'a str, finance_payment_id: &'a str) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn record_refund_payment<'a>(&'a mut self, request: &'a PosRefundPaymentRequest) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn capture_sale_money<'a>(&'a mut self, request: &'a PosSaleMoneyRequest) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn allocate_invoice<'a>(&'a mut self, request: &'a PosInvoiceAllocationRequest) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
    }

    struct FakeInventory;
    #[allow(unused_variables)]
    impl PosInventoryPort for FakeInventory {
        fn queue_consumption<'a>(&'a mut self, parts: &'a [PosConsumptionPart]) -> PosFuture<'a, i64> {
            Box::pin(async { Err(source_invalid()) })
        }
        fn queue_return<'a>(&'a mut self, parts: &'a [PosReturnPart]) -> PosFuture<'a, ()> {
            Box::pin(async { Err(source_invalid()) })
        }
    }

    struct FakeHospitality;
    #[allow(unused_variables)]
    impl PosHospitalityPort for FakeHospitality {
        fn hotel_day_open<'a>(&'a mut self, company: &'a CompanyId, property_id: &'a str, branch_id: &'a str, date: &'a str) -> PosFuture<'a, bool> {
            Box::pin(async { Ok(false) })
        }
        fn room_charge_exists<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool> {
            Box::pin(async { Ok(false) })
        }
    }

    struct FakeOrganization;
    #[allow(unused_variables)]
    impl PosOrganizationPort for FakeOrganization {
        fn issuer_name<'a>(&'a mut self, company: &'a CompanyId) -> PosFuture<'a, String> {
            Box::pin(async { Ok("Issuer".to_owned()) })
        }
    }

    fn actor(permissions: &[&str], branch: Option<&str>) -> PosActor {
        PosActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: branch.and_then(|b| RecordId::new(b).ok()),
            department_id: None,
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            modules: vec!["pos".to_owned()],
            expires_at: NOW.get() + 60_000,
        }
    }

    fn command(operation: PosOperation, value: serde_json::Value) -> PosCommand {
        PosCommand::parse(operation, CommandKey::new("customer-bootstrap-01").unwrap(), &value).unwrap()
    }

    async fn run(actor: &PosActor, repo: &mut FakeRepo, command: &PosCommand) -> Result<PosResult, BusinessError> {
        execute_pos_command(
            actor,
            command,
            repo,
            None,
            None,
            &mut FakeFinance { period_open: false },
            &mut FakeInventory,
            &mut FakeHospitality,
            &mut FakeOrganization,
            NOW,
        )
        .await
    }

    fn settings_row() -> PosSettings {
        PosSettings {
            enabled: true,
            currency: "THB".to_owned(),
            cashier_discount_bps: 0,
            accounts_json: "{}".to_owned(),
            accounting_approved_by: None,
            accounting_prepared_by: None,
            catalogue_schedules_json: "{}".to_owned(),
            version: 1,
        }
    }

    fn bootstrap_repo() -> FakeRepo {
        FakeRepo {
            company_exists: true,
            commerce: Some(PosBootstrapCommerceSettings {
                chart_id: "chart-1".to_owned(),
                currency: "THB".to_owned(),
                cash_account_id: "acc-cash".to_owned(),
                receivable_account_id: "acc-receivable".to_owned(),
                revenue_account_id: "acc-revenue".to_owned(),
                output_tax_account_id: "acc-tax".to_owned(),
                inventory_account_id: "acc-inventory".to_owned(),
                cogs_account_id: "acc-cogs".to_owned(),
            }),
            chart_currency: Some("THB".to_owned()),
            valid_accounts: true,
            warehouse_in_branch: true,
            warehouses: vec![PosBootstrapWarehouse {
                id: "wh-1".to_owned(),
                branch_id: "branch-1".to_owned(),
            }],
            ..Default::default()
        }
    }
    #[tokio::test]
    async fn customer_create_inserts_party_and_acknowledges() {
        let actor = actor(&["pos.sell"], None);
        let mut repo = FakeRepo {
            settings_row: Some(settings_row()),
            ids: vec!["123e4567-e89b-42d3-a456-426614174000".to_owned()],
            ..Default::default()
        };
        let cmd = command(
            PosOperation::CustomerCreate,
            serde_json::json!({
                "name": " Ann ",
                "phone": "081-234",
                "email": "ann@example.com",
                "address": {"line1": "1 Rd", "city": "Bangkok", "postalCode": "10110"}
            }),
        );
        let result = run(&actor, &mut repo, &cmd).await.unwrap();
        assert_eq!(result.id, "123e4567-e89b-42d3-a456-426614174000");
        assert_eq!(result.to_wire()["name"], "Ann");
        assert_eq!(
            repo.duplicate_args,
            vec![("Ann".to_owned(), "081234".to_owned(), "ann@example.com".to_owned())]
        );
        let (id, code, name, currency, phone, email, address) = repo.inserted_customer.unwrap();
        assert_eq!(id, "123e4567-e89b-42d3-a456-426614174000");
        assert_eq!(code, "POS-123e4567");
        assert_eq!(name, "Ann");
        assert_eq!(currency, "THB");
        assert_eq!(phone.as_deref(), Some("081-234"));
        assert_eq!(email.as_deref(), Some("ann@example.com"));
        let address: serde_json::Value = serde_json::from_str(&address).unwrap();
        assert_eq!(address["postalCode"], "10110");
        assert_eq!(address["countryCode"], "TH");
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn customer_duplicate_wins_before_settings_gate() {
        let actor = actor(&["pos.sell"], None);
        let mut repo = FakeRepo {
            duplicate_name: Some("Ann".to_owned()),
            ..Default::default()
        };
        let cmd = command(PosOperation::CustomerCreate, serde_json::json!({"name": "ann"}));
        let err = run(&actor, &mut repo, &cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_CUSTOMER_DUPLICATE");
        assert!(repo.inserted_customer.is_none());
    }

    fn stored_refund(kind: &str, lines_json: &str, amount_minor: i64) -> PosRefundDetail {
        PosRefundDetail {
            id: "r1".to_owned(),
            sale_id: "s1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: "b1".to_owned(),
            kind: kind.to_owned(),
            state: "requested".to_owned(),
            lines_json: lines_json.to_owned(),
            amount_minor,
            tax_minor: 0,
            accounting_date: "2026-12-17".to_owned(),
            requested_by: "u1".to_owned(),
            payout_shift_id: None,
            version: 1,
        }
    }

    #[test]
    fn same_sale_intent_matches_regardless_of_line_order() {
        let stored = stored_refund(
            "sale",
            "[{\"lineId\":\"l2\",\"quantityMilli\":1000,\"restock\":false,\"subtotalMinor\":10,\"taxMinor\":1,\"previousReturned\":0},{\"lineId\":\"l1\",\"quantityMilli\":2000,\"restock\":true,\"subtotalMinor\":20,\"taxMinor\":2,\"previousReturned\":0}]",
            33,
        );
        let intent = vec![("l1".to_owned(), 2000, true), ("l2".to_owned(), 1000, false)];
        assert!(same_refund_intent("sale", &stored, &intent, 33).unwrap());
        assert!(!same_refund_intent(
            "sale",
            &stored,
            &[("l1".to_owned(), 2000, true)],
            33
        )
        .unwrap());
        assert!(!same_refund_intent(
            "sale",
            &stored,
            &[("l1".to_owned(), 1000, true), ("l2".to_owned(), 1000, false)],
            33
        )
        .unwrap());
        assert!(!same_refund_intent(
            "sale",
            &stored,
            &[("l1".to_owned(), 2000, false), ("l2".to_owned(), 1000, false)],
            33
        )
        .unwrap());
    }

    #[test]
    fn corrupt_sale_intent_fails_closed() {
        let stored = stored_refund("sale", "not-json", 33);
        let error = same_refund_intent("sale", &stored, &[], 33).unwrap_err();
        assert_eq!(error.code, "POS_REFUND_CHANGED");
    }

    #[test]
    fn advance_intent_matches_only_same_amount() {
        let stored = stored_refund("advance", "[]", 500);
        assert!(same_refund_intent("advance", &stored, &[], 500).unwrap());
        assert!(!same_refund_intent("advance", &stored, &[], 400).unwrap());
        assert!(!same_refund_intent("sale", &stored, &[], 500).unwrap());
    }

    #[tokio::test]
    async fn customer_without_settings_requires_setup() {
        let actor = actor(&["pos.sell"], None);
        let mut repo = FakeRepo {
            ids: vec!["123e4567-e89b-42d3-a456-426614174000".to_owned()],
            ..Default::default()
        };
        let cmd = command(PosOperation::CustomerCreate, serde_json::json!({"name": "Ann"}));
        let err = run(&actor, &mut repo, &cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_SETUP_REQUIRED");
        assert!(repo.inserted_customer.is_none());
    }

    #[tokio::test]
    async fn customer_without_sell_permission_is_denied() {
        let actor = actor(&["pos.read"], None);
        let mut repo = FakeRepo::default();
        let cmd = command(PosOperation::CustomerCreate, serde_json::json!({"name": "Ann"}));
        let err = run(&actor, &mut repo, &cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_PERMISSION_REQUIRED");
        assert!(repo.duplicate_args.is_empty());
    }

    fn bootstrap_actor() -> PosActor {
        actor(&["pos.accounting.prepare", "pos.configure", "finance.write"], None)
    }

    #[tokio::test]
    async fn bootstrap_creates_accounts_register_and_settings() {
        let actor = bootstrap_actor();
        let mut repo = bootstrap_repo();
        repo.existing_codes = vec!["POS-BANK".to_owned()];
        repo.existing_register_names = vec!["Main retail register".to_owned()];
        repo.ids = id_queue(13);
        let cmd = command(PosOperation::SettingsBootstrap, serde_json::json!({}));
        let result = run(&actor, &mut repo, &cmd).await.unwrap();
        let wire = result.to_wire();
        assert_eq!(wire["id"], "company-1");
        assert_eq!(wire["mode"], "retail");
        assert_eq!(wire["registerReused"], false);
        assert_eq!(wire["warehouseId"], "wh-1");
        assert_eq!(wire["registerName"], "Main retail register 2");
        let created = wire["accountsCreated"].as_array().unwrap();
        assert_eq!(created.len(), 11);
        assert_eq!(created[0]["code"], "POS-BANK-2");
        assert_eq!(wire["bankAccountId"], created[0]["id"]);
        assert_eq!(repo.inserted_accounts.len(), 11);
        assert_eq!(repo.inserted_accounts[0].1, "POS-BANK-2");
        assert_eq!(repo.inserted_accounts[0].4.as_deref(), Some("THB"));
        assert!(repo.inserted_accounts[0].5);
        assert_eq!(repo.inserted_accounts[1].4, None);
        assert!(!repo.inserted_accounts[1].5);
        let (currency, accounts_json) = repo.inserted_settings.clone().unwrap();
        assert_eq!(currency, "THB");
        let accounts: serde_json::Value = serde_json::from_str(&accounts_json).unwrap();
        assert_eq!(accounts["chartId"], "chart-1");
        assert_eq!(accounts["cash"], "acc-cash");
        assert_eq!(accounts["bank"], wire["bankAccountId"]);
        let register = repo.inserted_register.clone().unwrap();
        assert_eq!(register.1, "branch-1");
        assert_eq!(register.2, "wh-1");
        assert_eq!(register.3, "Main retail register 2");
        assert_eq!(register.4, "retail");
        assert_eq!(repo.prepared.unwrap().1, "user-1");
    }

    #[tokio::test]
    async fn bootstrap_reuses_register_and_existing_bank_account() {
        let actor = bootstrap_actor();
        let mut repo = bootstrap_repo();
        repo.registers = vec![PosRegister {
            id: "reg-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: "branch-9".to_owned(),
            warehouse_id: "wh-9".to_owned(),
            name: "Front".to_owned(),
            mode: "retail".to_owned(),
            active: true,
            property_id: None,
        }];
        repo.bank_accounts = vec!["bank-9".to_owned()];
        repo.ids = id_queue(10);
        let cmd = command(PosOperation::SettingsBootstrap, serde_json::json!({}));
        let result = run(&actor, &mut repo, &cmd).await.unwrap();
        let wire = result.to_wire();
        assert_eq!(wire["registerReused"], true);
        assert_eq!(wire["registerId"], "reg-1");
        assert_eq!(wire["warehouseId"], "wh-9");
        assert_eq!(wire["bankAccountId"], "bank-9");
        assert_eq!(wire["accountsCreated"].as_array().unwrap().len(), 10);
        assert!(repo.inserted_register.is_none());
        assert!(repo.inserted_settings.is_some());
    }

    #[tokio::test]
    async fn bootstrap_rejects_already_configured_and_branch_actor() {
        let company_actor = bootstrap_actor();
        let mut repo = bootstrap_repo();
        repo.settings_exists = true;
        let cmd = command(PosOperation::SettingsBootstrap, serde_json::json!({}));
        let err = run(&company_actor, &mut repo, &cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_ALREADY_CONFIGURED");
        assert!(repo.inserted_settings.is_none());

        let branch_actor = actor(&["pos.accounting.prepare", "pos.configure", "finance.write"], Some("branch-1"));
        let mut repo = bootstrap_repo();
        let err = run(&branch_actor, &mut repo, &cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_COMPANY_SETTINGS");
    }

    #[tokio::test]
    async fn bootstrap_requires_finance_write_and_matching_currency() {
        let cmd = command(PosOperation::SettingsBootstrap, serde_json::json!({}));
        let actor = actor(&["pos.accounting.prepare", "pos.configure"], None);
        let mut repo = bootstrap_repo();
        let err = run(&actor, &mut repo, &cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_PERMISSION_REQUIRED");

        let mut repo = bootstrap_repo();
        repo.chart_currency = Some("USD".to_owned());
        let err = run(&bootstrap_actor(), &mut repo, &cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_CURRENCY_MISMATCH");
    }

    #[tokio::test]
    async fn bootstrap_selection_and_account_gates() {
        let actor = bootstrap_actor();
        let register = |id: &str, active: bool| PosRegister {
            id: id.to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            warehouse_id: "wh-1".to_owned(),
            name: id.to_owned(),
            mode: "retail".to_owned(),
            active,
            property_id: None,
        };
        let mut repo = bootstrap_repo();
        repo.registers = vec![register("reg-1", true), register("reg-2", true)];
        let cmd = command(PosOperation::SettingsBootstrap, serde_json::json!({}));
        let err = run(&actor, &mut repo, &cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_REGISTER_SELECTION_REQUIRED");

        let mut repo = bootstrap_repo();
        repo.valid_accounts = false;
        let err = run(&actor, &mut repo, &cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_COMMERCE_ACCOUNT_INVALID");
    }

    async fn run_period_open(actor: &PosActor, repo: &mut FakeRepo, command: &PosCommand) -> Result<PosResult, BusinessError> {
        execute_pos_command(
            actor,
            command,
            repo,
            None,
            None,
            &mut FakeFinance { period_open: true },
            &mut FakeInventory,
            &mut FakeHospitality,
            &mut FakeOrganization,
            NOW,
        )
        .await
    }

    #[tokio::test]
    async fn bootstrap_then_accounting_approve_then_shift_open_on_fresh_company() {
        let mut repo = bootstrap_repo();
        repo.chain = true;
        repo.business_date_value = Some("2026-01-15".to_owned());
        repo.day_writable_value = Some(true);
        repo.ids = id_queue(16);
        let seller = actor(&["pos.sell"], None);
        let pending = command(
            PosOperation::ShiftOpen,
            serde_json::json!({"registerId": "reg-pending", "openingMinor": 10000}),
        );
        let err = run_period_open(&seller, &mut repo, &pending).await.unwrap_err();
        assert_eq!(err.code, "POS_SETUP_REQUIRED");
        let boot = run_period_open(
            &bootstrap_actor(),
            &mut repo,
            &command(PosOperation::SettingsBootstrap, serde_json::json!({})),
        )
        .await
        .unwrap();
        let register_id = boot.to_wire()["registerId"].as_str().unwrap().to_owned();
        let open_cmd = command(
            PosOperation::ShiftOpen,
            serde_json::json!({"registerId": register_id.clone(), "openingMinor": 10000}),
        );
        let err = run_period_open(&seller, &mut repo, &open_cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_ACCOUNTING_REVIEW_REQUIRED");
        let version = repo.settings_row.as_ref().unwrap().version;
        let approve_cmd = command(
            PosOperation::AccountingApprove,
            serde_json::json!({"expectedVersion": version}),
        );
        let preparer = actor(&["pos.accounting.approve"], None);
        let err = run_period_open(&preparer, &mut repo, &approve_cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_INDEPENDENT_REVIEW");
        let mut approver = actor(&["pos.accounting.approve"], None);
        approver.user_id = UserId::new("user-2").unwrap();
        run_period_open(&approver, &mut repo, &approve_cmd).await.unwrap();
        assert_eq!(
            repo.settings_row.as_ref().unwrap().accounting_approved_by.as_deref(),
            Some("user-2")
        );
        let opened = run_period_open(&seller, &mut repo, &open_cmd).await.unwrap();
        assert_ne!(opened.id, "company-1");
        let shift = repo.inserted_shift.clone().unwrap();
        assert_eq!(shift.0, opened.id);
        assert_eq!(shift.1, register_id);
        assert_eq!(shift.2, 10000);
        assert_eq!(shift.3, "2026-01-15");
        let err = run_period_open(&seller, &mut repo, &open_cmd).await.unwrap_err();
        assert_eq!(err.code, "POS_REGISTER_OPEN");
    }
}

#[cfg(test)]
mod ingredients_tests {
    use super::*;

    #[test]
    fn applies_conversion_micros_per_part() {
        let recipe = r#"[{"productId":"p1","quantityMilli":1000,"conversionMicros":500000}]"#;
        assert_eq!(
            ingredients(recipe, 1000).unwrap(),
            vec![("p1".to_owned(), 500)]
        );
    }

    #[test]
    fn defaults_conversion_and_scales_by_quantity() {
        let recipe = r#"[{"productId":"p1","quantityMilli":250}]"#;
        assert_eq!(
            ingredients(recipe, 2000).unwrap(),
            vec![("p1".to_owned(), 500)]
        );
    }

    #[test]
    fn rounds_each_part_before_summing_duplicates() {
        let recipe =
            r#"[{"productId":"p1","quantityMilli":1},{"productId":"p1","quantityMilli":1}]"#;
        assert_eq!(
            ingredients(recipe, 500).unwrap(),
            vec![("p1".to_owned(), 2)]
        );
    }

    #[test]
    fn rejects_parts_below_precision() {
        let by_quantity = r#"[{"productId":"p1","quantityMilli":1}]"#;
        assert!(ingredients(by_quantity, 1).is_err());
        let by_conversion = r#"[{"productId":"p1","quantityMilli":1,"conversionMicros":499999}]"#;
        assert!(ingredients(by_conversion, 1000).is_err());
    }

    #[test]
    fn rejects_invalid_conversion_micros() {
        for recipe in [
            r#"[{"productId":"p1","quantityMilli":10,"conversionMicros":0}]"#,
            r#"[{"productId":"p1","quantityMilli":10,"conversionMicros":1000000000001}]"#,
            r#"[{"productId":"p1","quantityMilli":10,"conversionMicros":1.5}]"#,
            r#"[{"productId":"p1","quantityMilli":10,"conversionMicros":"500000"}]"#,
        ] {
            assert!(ingredients(recipe, 1000).is_err());
        }
    }

    #[test]
    fn sorts_by_product_and_sums_mixed_conversions() {
        let recipe = r#"[{"productId":"p2","quantityMilli":100},{"productId":"p1","quantityMilli":100,"conversionMicros":1500000},{"productId":"p1","quantityMilli":100}]"#;
        assert_eq!(
            ingredients(recipe, 1000).unwrap(),
            vec![("p1".to_owned(), 250), ("p2".to_owned(), 100)]
        );
    }
}
