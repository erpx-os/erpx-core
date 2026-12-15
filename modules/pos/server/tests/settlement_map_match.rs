//! Native `settlement.map_external` / `settlement.match` pins. They mirror
//! TS `application/pos-core.ts:1473-1517` (company-area Finance-approve
//! settlement reconciliation) against the native command ports; the Finance
//! journal/bank facts stay composition-supplied port reads.
#![allow(unused_variables)]
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, FailureKind, HoldingId, RecordId,
    TimestampMillis, UserId,
};
use erpx_pos_server::public::commands::{
    PosActor, PosBankTransaction, PosCashMovement, PosCommand, PosCommandRepository,
    PosConsumptionPart, PosExceptionJob, PosFinancePort, PosFulfillment, PosFulfillmentInsert,
    PosFulfillmentReturnFacts, PosFulfillmentSplitFacts, PosFulfillmentStock, PosFuture,
    PosHospitalityPort, PosInventoryPort, PosInvoiceAllocationRequest, PosInvoiceRequest,
    PosJournalRequest, PosLine, PosLineDetail, PosLineDiscountRow, PosLineInsert, PosLineSplitRow,
    PosOperation, PosOrganizationPort, PosPayment, PosPaymentInsert, PosPaymentRefundRow,
    PosReceipt, PosRefund, PosRefundDetail, PosRefundLineRow, PosRefundPaymentFacts,
    PosRefundPaymentRequest, PosRegister, PosReturnPart, PosSale, PosSaleMoneyRequest, PosSettings,
    PosSettledPayment, PosSettlementFacts, PosShift, PosStockRow, PosStripeConnectionFacts,
    RefundRequestInput, SaleCreateInput, SettlementRefreshInput, execute_pos_command,
};
use std::collections::HashMap;

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const KEY: &str = "settlement-map-match-0001";
const SYNC_ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

fn unused<T>() -> Result<T, BusinessError> {
    Err(BusinessError::new(
        FailureKind::Unavailable,
        "TEST_UNUSED",
        "Stub method has no scenario.",
    ))
}

#[derive(Default)]
struct FakeRepo {
    connection: Option<PosStripeConnectionFacts>,
    queue_calls: Vec<(String, bool, String)>,
    job: Option<PosExceptionJob>,
    bind_payment_result: bool,
    facts: Option<PosRefundPaymentFacts>,
    touched: Vec<String>,
    resets: Vec<(String, String, bool)>,
    enqueued_checks: Vec<(String, String, String)>,
    binds: Vec<String>,
    receipts: HashMap<String, PosReceipt>,
    facts_reads: usize,
    unmapped: Option<PosSettlementFacts>,
    paid: Option<PosSettlementFacts>,
    by_journal: Option<String>,
    marked: Vec<(String, String, String)>,
    linked: Vec<(String, String)>,
    settings_row: Option<PosSettings>,
}

fn settlement_facts(kind: &str, details_json: &str) -> PosSettlementFacts {
    PosSettlementFacts {
        id: "settlement-1".into(),
        version: 3,
        kind: kind.into(),
        currency: "THB".into(),
        amount_minor: 10_000,
        details_json: details_json.into(),
        journal_id: None,
        bank_transaction_id: None,
    }
}

fn scenario_settings() -> PosSettings {
    PosSettings {
        enabled: true,
        currency: "THB".into(),
        cashier_discount_bps: 0,
        accounts_json: r#"{"chartId":"chart","stripe":"stripe-clearing","bank":"bank-account"}"#
            .into(),
        accounting_approved_by: Some("finance".into()),
        accounting_prepared_by: Some("accountant".into()),
        catalogue_schedules_json: "{}".into(),
        version: 1,
    }
}

impl PosCommandRepository for FakeRepo {
    type Error = BusinessError;

    fn digest<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, String> {
        Box::pin(async move { Ok("0".repeat(64)) })
    }
    fn receipt<'a>(&'a mut self, key: &'a str) -> PosFuture<'a, Option<PosReceipt>> {
        let receipt = self.receipts.get(key).cloned();
        Box::pin(async move { Ok(receipt) })
    }
    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        _: &'a CompanyId,
        hash: &'a str,
        result_json: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        self.receipts.insert(
            key.to_owned(),
            PosReceipt {
                request_hash: hash.to_owned(),
                result_json: result_json.to_owned(),
            },
        );
        Box::pin(async move { Ok(true) })
    }
    fn audit<'a>(
        &'a mut self,
        _: &'a PosActor,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
    fn new_id(&mut self) -> PosFuture<'_, String> {
        Box::pin(async move { Ok(SYNC_ID.into()) })
    }
    fn stripe_connection_facts<'a>(
        &'a mut self,
        _: &'a CompanyId,
    ) -> PosFuture<'a, Option<PosStripeConnectionFacts>> {
        self.facts_reads += 1;
        let connection = self.connection.clone();
        Box::pin(async move { Ok(connection) })
    }
    fn queue_stripe_balance_sync<'a>(
        &'a mut self,
        _: &'a PosActor,
        input: &'a SettlementRefreshInput,
        account_id: &'a str,
        livemode: bool,
        _: TimestampMillis,
    ) -> PosFuture<'a, String> {
        self.queue_calls.push((
            account_id.to_owned(),
            livemode,
            format!("{}|{}", input.accounting_date, input.reason),
        ));
        Box::pin(async move { Ok(SYNC_ID.into()) })
    }
    fn exception_job<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosExceptionJob>> {
        let job = self.job.clone();
        Box::pin(async move { Ok(job) })
    }
    fn bind_payment_provider<'a>(
        &'a mut self,
        record_id: &'a str,
        provider_id: &'a str,
    ) -> PosFuture<'a, bool> {
        self.binds
            .push(format!("payment:{record_id}:{provider_id}"));
        let result = self.bind_payment_result;
        Box::pin(async move { Ok(result) })
    }
    fn enqueue_exception_check_payment<'a>(
        &'a mut self,
        _: &'a PosActor,
        exception_job_id: &'a str,
        payment_id: &'a str,
        provider_id: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.enqueued_checks.push((
            exception_job_id.to_owned(),
            payment_id.to_owned(),
            provider_id.to_owned(),
        ));
        Box::pin(async move { Ok(()) })
    }
    fn refund_payment_facts<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a CompanyId,
    ) -> PosFuture<'a, Option<PosRefundPaymentFacts>> {
        let facts = self.facts.clone();
        Box::pin(async move { Ok(facts) })
    }
    fn touch_refund<'a>(&'a mut self, refund_id: &'a str) -> PosFuture<'a, ()> {
        self.touched.push(refund_id.to_owned());
        Box::pin(async move { Ok(()) })
    }
    fn retry_failed_refund_payment<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn reset_exception_job<'a>(
        &'a mut self,
        job_id: &'a str,
        payload_json: &'a str,
        clear_last_error: bool,
    ) -> PosFuture<'a, ()> {
        self.resets
            .push((job_id.to_owned(), payload_json.to_owned(), clear_last_error));
        Box::pin(async move { Ok(()) })
    }
    fn business_date<'a>(
        &'a mut self,
        company: &'a CompanyId,
        now: TimestampMillis,
    ) -> PosFuture<'a, String, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn same_person<'a>(
        &'a mut self,
        company: &'a CompanyId,
        left: &'a str,
        right: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, Option<PosSettings>, Self::Error> {
        let settings = self.settings_row.clone();
        Box::pin(async move { Ok(settings) })
    }
    fn unmapped_settlement<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosSettlementFacts>, Self::Error> {
        let row = self.unmapped.clone();
        Box::pin(async move { Ok(row) })
    }
    fn settlement_by_journal<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Option<String>, Self::Error> {
        let row = self.by_journal.clone();
        Box::pin(async move { Ok(row) })
    }
    fn paid_payout_settlement<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosSettlementFacts>, Self::Error> {
        let row = self.paid.clone();
        Box::pin(async move { Ok(row) })
    }
    fn mark_settlement_journal<'a>(
        &'a mut self,
        state: &'a str,
        journal_id: &'a str,
        id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        self.marked
            .push((state.to_owned(), journal_id.to_owned(), id.to_owned()));
        Box::pin(async move { Ok(()) })
    }
    fn link_settlement_bank<'a>(
        &'a mut self,
        bank_transaction_id: &'a str,
        settlement_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        self.linked
            .push((bank_transaction_id.to_owned(), settlement_id.to_owned()));
        Box::pin(async move { Ok(()) })
    }
    fn save_operational_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
        expected_version: i64,
        enabled: bool,
        cashier_discount_bps: i64,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn approve_accounting<'a>(
        &'a mut self,
        company: &'a CompanyId,
        approved_by: &'a str,
        expected_version: i64,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn table_name_exists<'a>(
        &'a mut self,
        register_id: &'a str,
        name: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn insert_table<'a>(
        &'a mut self,
        id: &'a str,
        register_id: &'a str,
        name: &'a str,
        seats: i64,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn approve_discount<'a>(
        &'a mut self,
        sale_id: &'a str,
        expected_version: i64,
        approved_by: &'a str,
        reason: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn register<'a>(
        &'a mut self,
        company: &'a CompanyId,
        register_id: &'a str,
    ) -> PosFuture<'a, Option<PosRegister>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn shift<'a>(
        &'a mut self,
        company: &'a CompanyId,
        shift_id: &'a str,
    ) -> PosFuture<'a, Option<PosShift>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn shift_open_exists<'a>(
        &'a mut self,
        register_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn day_writable<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        business_date: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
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
        Box::pin(async move { unused() })
    }
    fn open_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn unapproved_cash<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn cash_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn cash_refunds<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn approved_movements<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
        Box::pin(async move { unused() })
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
        Box::pin(async move { unused() })
    }
    fn cash_movement<'a>(
        &'a mut self,
        shift_id: &'a str,
        movement_id: &'a str,
    ) -> PosFuture<'a, Option<PosCashMovement>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn approve_cash<'a>(
        &'a mut self,
        movement_id: &'a str,
        expected_version: i64,
        actor: &'a PosActor,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn bump_shift<'a>(
        &'a mut self,
        shift_id: &'a str,
        expected_version: i64,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn review_shift<'a>(
        &'a mut self,
        shift_id: &'a str,
        expected_version: i64,
        actor: &'a PosActor,
        reason: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn insert_posting<'a>(
        &'a mut self,
        source_key: &'a str,
        company: &'a CompanyId,
        journal_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale<'a>(
        &'a mut self,
        company: &'a CompanyId,
        sale_id: &'a str,
    ) -> PosFuture<'a, Option<PosSale>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_lines<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, Vec<PosLine>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn payment_started<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn set_sale_state<'a>(
        &'a mut self,
        sale_id: &'a str,
        expected_version: i64,
        state: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_fulfillments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosFulfillment>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn fulfillment_shared<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        sale_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn cancel_fulfillment<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn cancel_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        expected_version: i64,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn table_exists<'a>(
        &'a mut self,
        register_id: &'a str,
        table_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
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
        Box::pin(async move { unused() })
    }
    fn insert_fulfillment<'a>(
        &'a mut self,
        fulfillment: &'a PosFulfillmentInsert,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn insert_line<'a>(&'a mut self, line: &'a PosLineInsert) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn refresh_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_line<'a>(
        &'a mut self,
        sale_id: &'a str,
        line_id: &'a str,
    ) -> PosFuture<'a, Option<PosLineDetail>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn update_fulfillment<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        quantity_milli: i64,
        note: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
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
        Box::pin(async move { unused() })
    }
    fn set_sale_party<'a>(
        &'a mut self,
        sale_id: &'a str,
        party_id: Option<&'a str>,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn set_sale_table<'a>(
        &'a mut self,
        sale_id: &'a str,
        table_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn delete_reservations<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn delete_line<'a>(&'a mut self, line_id: &'a str) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_lines_discount<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosLineDiscountRow>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn update_line_discount<'a>(
        &'a mut self,
        line_id: &'a str,
        discount_minor: i64,
        bill_discount_minor: i64,
        subtotal_minor: i64,
        tax_minor: i64,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn move_lines<'a>(
        &'a mut self,
        target_id: &'a str,
        source_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn mark_merged<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_line_split<'a>(
        &'a mut self,
        sale_id: &'a str,
        line_id: &'a str,
    ) -> PosFuture<'a, Option<PosLineSplitRow>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn fulfillment_split<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, Option<PosFulfillmentSplitFacts>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn create_split_sale<'a>(
        &'a mut self,
        target_id: &'a str,
        source_id: &'a str,
        number: &'a str,
        user: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn move_line_to_sale<'a>(
        &'a mut self,
        target_id: &'a str,
        line_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn create_split_fulfillment<'a>(
        &'a mut self,
        new_id: &'a str,
        source_id: &'a str,
        quantity_milli: i64,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn reduce_fulfillment<'a>(
        &'a mut self,
        source_id: &'a str,
        quantity_milli: i64,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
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
        Box::pin(async move { unused() })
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
        Box::pin(async move { unused() })
    }
    fn payment_reserved<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_gross<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_fulfillment_stock<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosFulfillmentStock>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn insert_payment<'a>(
        &'a mut self,
        payment: &'a PosPaymentInsert,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn settle_payment<'a>(
        &'a mut self,
        payment_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn attach_finance_payment<'a>(
        &'a mut self,
        payment_id: &'a str,
        finance_payment_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn reserve_stock<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        warehouse_id: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn mark_fulfillment_reserved<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn bump_payment_pending<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_paid_total<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_pending_payments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn delete_reservation<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        product_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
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
        Box::pin(async move { unused() })
    }
    fn mark_fulfillment_delivered<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        cost_minor: i64,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn complete_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn attach_invoice<'a>(
        &'a mut self,
        sale_id: &'a str,
        invoice_id: &'a str,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn payment<'a>(
        &'a mut self,
        company: &'a CompanyId,
        payment_id: &'a str,
    ) -> PosFuture<'a, Option<PosPayment>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn cancel_payment<'a>(
        &'a mut self,
        payment_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn reopen_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        state: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn refund_detail<'a>(
        &'a mut self,
        company: &'a CompanyId,
        refund_id: &'a str,
    ) -> PosFuture<'a, Option<PosRefundDetail>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_succeeded_payments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosPaymentRefundRow>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn sale_settled_payments<'a>(
        &'a mut self,
        sale_id: &'a str,
    ) -> PosFuture<'a, Vec<PosSettledPayment>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn refund_line<'a>(
        &'a mut self,
        sale_id: &'a str,
        line_id: &'a str,
    ) -> PosFuture<'a, Option<PosRefundLineRow>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn fulfillment_return_facts<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, Option<PosFulfillmentReturnFacts>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn update_line_return<'a>(
        &'a mut self,
        line_id: &'a str,
        quantity_milli: i64,
        value_minor: i64,
        tax_minor: i64,
        cost_minor: i64,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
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
        Box::pin(async move { unused() })
    }
    fn insert_refund_payment<'a>(
        &'a mut self,
        id: &'a str,
        refund_id: &'a str,
        payment_id: &'a str,
        amount_minor: i64,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn bump_payment_refunded<'a>(
        &'a mut self,
        payment_id: &'a str,
        amount_minor: i64,
        now: TimestampMillis,
    ) -> PosFuture<'a, (), Self::Error> {
        Box::pin(async move { unused() })
    }
    fn complete_refund<'a>(
        &'a mut self,
        refund_id: &'a str,
        actor_id: &'a str,
        now: TimestampMillis,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn company_hotel_registers<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn prepared_day_close<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch_id: &'a str,
        business_date: &'a str,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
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
        Box::pin(async move { unused() })
    }
    fn refund<'a>(
        &'a mut self,
        company: &'a CompanyId,
        refund_id: &'a str,
    ) -> PosFuture<'a, Option<PosRefund>, Self::Error> {
        Box::pin(async move { unused() })
    }
    fn reject_refund<'a>(
        &'a mut self,
        refund_id: &'a str,
        expected_version: i64,
        actor: &'a PosActor,
    ) -> PosFuture<'a, bool, Self::Error> {
        Box::pin(async move { unused() })
    }
}

#[derive(Default)]
struct FakeFinance {
    opened_periods: Vec<String>,
    journal_net: Option<i64>,
    journal_net_calls: Vec<(String, String, String)>,
    line_nets: HashMap<String, i64>,
    target_exists: bool,
    bank: Option<PosBankTransaction>,
    matched_payouts: Vec<(String, String)>,
}

fn bank_transaction() -> PosBankTransaction {
    PosBankTransaction {
        id: "bank-1".into(),
        version: 2,
        match_status: "unmatched".into(),
        bank_account: "bank-account".into(),
        currency: "THB".into(),
        amount_minor: 10_000,
        external_id: "ext-1".into(),
        transaction_date: "2026-12-11".into(),
    }
}

impl PosFinancePort for FakeFinance {
    fn open_period<'a>(&'a mut self, _: &'a CompanyId, date: &'a str) -> PosFuture<'a, ()> {
        self.opened_periods.push(date.to_owned());
        Box::pin(async move { Ok(()) })
    }
    fn post_journal<'a>(
        &'a mut self,
        _: &'a erpx_pos_server::public::commands::PosJournalRequest,
    ) -> PosFuture<'a, Option<String>> {
        Box::pin(async move { unused() })
    }
    fn party_exists<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move { unused() })
    }
    fn record_receipt<'a>(
        &'a mut self,
        _: &'a erpx_pos_server::public::commands::PosReceiptRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
    fn record_invoice<'a>(
        &'a mut self,
        _: &'a erpx_pos_server::public::commands::PosInvoiceRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
    fn bank_transaction<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosBankTransaction>> {
        let bank = self.bank.clone();
        Box::pin(async move { Ok(bank) })
    }
    fn manual_journal_net<'a>(
        &'a mut self,
        _: &'a CompanyId,
        journal_id: &'a str,
        currency: &'a str,
        stripe_account: &'a str,
    ) -> PosFuture<'a, Option<i64>> {
        self.journal_net_calls.push((
            journal_id.to_owned(),
            currency.to_owned(),
            stripe_account.to_owned(),
        ));
        let net = self.journal_net;
        Box::pin(async move { Ok(net) })
    }
    fn journal_line_net<'a>(
        &'a mut self,
        journal_id: &'a str,
        account: &'a str,
    ) -> PosFuture<'a, i64> {
        let net = self
            .line_nets
            .get(&format!("{journal_id}|{account}"))
            .copied()
            .unwrap_or(0);
        Box::pin(async move { Ok(net) })
    }
    fn bank_match_target_exists<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        let exists = self.target_exists;
        Box::pin(async move { Ok(exists) })
    }
    fn match_bank_payout<'a>(
        &'a mut self,
        bank_transaction_id: &'a str,
        settlement_id: &'a str,
    ) -> PosFuture<'a, ()> {
        self.matched_payouts
            .push((bank_transaction_id.to_owned(), settlement_id.to_owned()));
        Box::pin(async move { Ok(()) })
    }
    fn attach_bank_payment<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
    fn record_refund_payment<'a>(
        &'a mut self,
        _: &'a erpx_pos_server::public::commands::PosRefundPaymentRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
    fn capture_sale_money<'a>(
        &'a mut self,
        _: &'a erpx_pos_server::public::commands::PosSaleMoneyRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
    fn allocate_invoice<'a>(
        &'a mut self,
        _: &'a erpx_pos_server::public::commands::PosInvoiceAllocationRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
}

struct FakeInventory;
impl PosInventoryPort for FakeInventory {
    fn queue_consumption<'a>(
        &'a mut self,
        _: &'a [erpx_pos_server::public::commands::PosConsumptionPart],
    ) -> PosFuture<'a, i64> {
        Box::pin(async move { unused() })
    }
    fn queue_return<'a>(
        &'a mut self,
        _: &'a [erpx_pos_server::public::commands::PosReturnPart],
    ) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
}
struct FakeHospitality;
impl PosHospitalityPort for FakeHospitality {
    fn hotel_day_open<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async move { unused() })
    }
    fn room_charge_exists<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move { unused() })
    }
}
struct FakeOrganization;
impl PosOrganizationPort for FakeOrganization {
    fn issuer_name<'a>(&'a mut self, _: &'a CompanyId) -> PosFuture<'a, String> {
        Box::pin(async move { unused() })
    }
}

fn actor(branch: bool, permissions: &[&str]) -> PosActor {
    PosActor {
        user_id: UserId::new("manager").unwrap(),
        holding_id: HoldingId::new("h004").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: if branch {
            RecordId::new("branch").ok()
        } else {
            None
        },
        department_id: None,
        assignment_id: AssignmentId::new("assignment").unwrap(),
        permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        modules: vec!["pos".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn command(operation: PosOperation, value: serde_json::Value) -> PosCommand {
    PosCommand::parse(operation, CommandKey::new(KEY).unwrap(), &value).unwrap()
}

async fn run(
    actor: &PosActor,
    repo: &mut FakeRepo,
    finance: &mut FakeFinance,
    command: &PosCommand,
) -> Result<erpx_pos_server::public::commands::PosResult, BusinessError> {
    execute_pos_command(
        actor,
        command,
        repo,
        None,
        None,
        finance,
        &mut FakeInventory,
        &mut FakeHospitality,
        &mut FakeOrganization,
        NOW,
    )
    .await
}

fn map_command() -> PosCommand {
    command(
        PosOperation::SettlementMapExternal,
        serde_json::json!({
            "id": "settlement-1",
            "expectedVersion": 3,
            "journalId": "journal-1",
            "reason": "verified with Finance"
        }),
    )
}

fn match_command() -> PosCommand {
    command(
        PosOperation::SettlementMatch,
        serde_json::json!({
            "id": "settlement-1",
            "expectedVersion": 3,
            "bankTransactionId": "bank-1",
            "bankVersion": 2,
            "reason": "verified with Finance"
        }),
    )
}

fn map_repo(kind: &str, details_json: &str) -> FakeRepo {
    FakeRepo {
        unmapped: Some(settlement_facts(kind, details_json)),
        settings_row: Some(scenario_settings()),
        ..Default::default()
    }
}

fn paid_repo() -> FakeRepo {
    let mut facts = settlement_facts("payout", r#"{"net":-10000}"#);
    facts.journal_id = Some("journal-1".into());
    FakeRepo {
        paid: Some(facts),
        ..Default::default()
    }
}

#[test]
fn domain_parses_settlement_map_and_match_and_rejects_bad_shapes() {
    assert_eq!(
        PosOperation::parse("settlement.map_external"),
        Some(PosOperation::SettlementMapExternal)
    );
    assert_eq!(
        PosOperation::SettlementMapExternal.as_str(),
        "settlement.map_external"
    );
    assert_eq!(
        PosOperation::parse("settlement.match"),
        Some(PosOperation::SettlementMatch)
    );
    assert_eq!(PosOperation::SettlementMatch.as_str(), "settlement.match");
    let zero_version = PosCommand::parse(
        PosOperation::SettlementMatch,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "settlement-1", "expectedVersion": 3,
            "bankTransactionId": "bank-1", "bankVersion": 0,
            "reason": "verified with Finance"
        }),
    )
    .unwrap_err();
    assert_eq!(zero_version.code, "POS_VERSION_CONFLICT");
    let short_reason = PosCommand::parse(
        PosOperation::SettlementMapExternal,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "settlement-1", "expectedVersion": 3,
            "journalId": "journal-1", "reason": "no"
        }),
    )
    .unwrap_err();
    assert_eq!(short_reason.code, "POS_COMMAND_INVALID");
    let extra_field = PosCommand::parse(
        PosOperation::SettlementMatch,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "settlement-1", "expectedVersion": 3,
            "bankTransactionId": "bank-1", "bankVersion": 2,
            "reason": "verified with Finance", "journalId": "journal-1"
        }),
    )
    .unwrap_err();
    assert_eq!(extra_field.code, "POS_COMMAND_INVALID");
}

#[tokio::test]
async fn map_external_marks_balance_settlement_mapped() {
    let actor = actor(false, &["pos.sell", "finance.approve"]);
    let mut repo = map_repo("balance", r#"{"net":9500}"#);
    let mut finance = FakeFinance {
        journal_net: Some(9500),
        ..Default::default()
    };
    let result = run(&actor, &mut repo, &mut finance, &map_command())
        .await
        .unwrap();
    assert_eq!(result.id, "settlement-1");
    assert_eq!(result.version, None);
    assert_eq!(
        finance.journal_net_calls,
        [(
            "journal-1".to_owned(),
            "THB".to_owned(),
            "stripe-clearing".to_owned()
        )]
    );
    assert_eq!(
        repo.marked,
        [(
            "mapped".to_owned(),
            "journal-1".to_owned(),
            "settlement-1".to_owned()
        )]
    );
}

#[tokio::test]
async fn map_external_manual_payout_marks_paid_only_on_exact_bank_net() {
    let actor = actor(false, &["pos.sell", "finance.approve"]);
    let mut repo = map_repo(
        "payout",
        r#"{"net":-10000,"manualPayout":true,"status":"paid"}"#,
    );
    let mut finance = FakeFinance {
        journal_net: Some(-10_000),
        ..Default::default()
    };
    finance
        .line_nets
        .insert("journal-1|bank-account".into(), 10_000);
    let result = run(&actor, &mut repo, &mut finance, &map_command())
        .await
        .unwrap();
    assert_eq!(result.id, "settlement-1");
    assert_eq!(
        repo.marked,
        [(
            "paid".to_owned(),
            "journal-1".to_owned(),
            "settlement-1".to_owned()
        )]
    );

    // Bank line net differs from the payout amount: no write (TS :1492-1494).
    let mut repo = map_repo(
        "payout",
        r#"{"net":-10000,"manualPayout":true,"status":"paid"}"#,
    );
    let mut finance = FakeFinance {
        journal_net: Some(-10_000),
        ..Default::default()
    };
    finance
        .line_nets
        .insert("journal-1|bank-account".into(), 9_000);
    let error = run(&actor, &mut repo, &mut finance, &map_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_EXTERNAL_JOURNAL_MISMATCH");
    assert!(repo.marked.is_empty());
}

#[tokio::test]
async fn map_external_failures_write_nothing() {
    let company = actor(false, &["pos.sell", "finance.approve"]);
    // Missing unmapped row (TS :1480-1481).
    let mut repo = FakeRepo {
        settings_row: Some(scenario_settings()),
        ..Default::default()
    };
    let mut finance = FakeFinance::default();
    let error = run(&company, &mut repo, &mut finance, &map_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_NOT_FOUND");
    assert!(repo.marked.is_empty());

    // Stale version (TS version(item, p)).
    let mut facts = settlement_facts("balance", r#"{"net":9500}"#);
    facts.version = 1;
    let mut repo = FakeRepo {
        unmapped: Some(facts),
        settings_row: Some(scenario_settings()),
        ..Default::default()
    };
    let error = run(&company, &mut repo, &mut finance, &map_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_VERSION_CONFLICT");
    assert!(repo.marked.is_empty() && finance.journal_net_calls.is_empty());

    // Journal net mismatch (TS :1488).
    let mut repo = map_repo("balance", r#"{"net":9500}"#);
    let mut finance = FakeFinance {
        journal_net: Some(9_000),
        ..Default::default()
    };
    let error = run(&company, &mut repo, &mut finance, &map_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_EXTERNAL_JOURNAL_MISMATCH");
    assert!(repo.marked.is_empty());

    // Journal already claimed by another settlement (TS :1488).
    let mut repo = map_repo("balance", r#"{"net":9500}"#);
    repo.by_journal = Some("settlement-2".into());
    let mut finance = FakeFinance {
        journal_net: Some(9500),
        ..Default::default()
    };
    let error = run(&company, &mut repo, &mut finance, &map_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_EXTERNAL_JOURNAL_MISMATCH");
    assert!(repo.marked.is_empty());

    // Branch scope: company area only (TS :1475-1476).
    let branch_actor = actor(true, &["pos.sell", "finance.approve"]);
    let mut repo = map_repo("balance", r#"{"net":9500}"#);
    let error = run(&branch_actor, &mut repo, &mut finance, &map_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_COMPANY_SETTINGS");
    assert!(repo.marked.is_empty());
}

#[tokio::test]
async fn match_confirms_bank_evidence_and_links_settlement() {
    let actor = actor(false, &["pos.sell", "finance.approve"]);
    let mut repo = paid_repo();
    let mut finance = FakeFinance {
        bank: Some(bank_transaction()),
        ..Default::default()
    };
    finance
        .line_nets
        .insert("journal-1|bank-account".into(), 10_000);
    let result = run(&actor, &mut repo, &mut finance, &match_command())
        .await
        .unwrap();
    assert_eq!(result.id, "settlement-1");
    assert_eq!(result.version, None);
    assert_eq!(
        finance.matched_payouts,
        [("bank-1".to_owned(), "settlement-1".to_owned())]
    );
    assert_eq!(
        repo.linked,
        [("bank-1".to_owned(), "settlement-1".to_owned())]
    );
}

#[tokio::test]
async fn match_failures_write_nothing() {
    let company = actor(false, &["pos.sell", "finance.approve"]);
    // Already linked payout (TS :1505-1506).
    let mut facts = settlement_facts("payout", r#"{"net":-10000}"#);
    facts.journal_id = Some("journal-1".into());
    facts.bank_transaction_id = Some("bank-9".into());
    let mut repo = FakeRepo {
        paid: Some(facts),
        ..Default::default()
    };
    let mut finance = FakeFinance {
        bank: Some(bank_transaction()),
        ..Default::default()
    };
    let error = run(&company, &mut repo, &mut finance, &match_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_PAYOUT_MATCHED");
    assert!(finance.matched_payouts.is_empty() && repo.linked.is_empty());

    // Cash journal already matched in Finance (TS :1507-1508).
    let mut repo = paid_repo();
    let mut finance = FakeFinance {
        bank: Some(bank_transaction()),
        target_exists: true,
        ..Default::default()
    };
    let error = run(&company, &mut repo, &mut finance, &match_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_CASH_JOURNAL_ALREADY_MATCHED");
    assert!(finance.matched_payouts.is_empty() && repo.linked.is_empty());

    // Bank version moved (TS :1510-1511).
    let mut repo = paid_repo();
    let mut moved = bank_transaction();
    moved.version = 5;
    let mut finance = FakeFinance {
        bank: Some(moved),
        ..Default::default()
    };
    let error = run(&company, &mut repo, &mut finance, &match_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_BANK_MISMATCH");
    assert!(finance.matched_payouts.is_empty() && repo.linked.is_empty());

    // Bank account net differs (TS :1512-1513).
    let mut repo = paid_repo();
    let mut finance = FakeFinance {
        bank: Some(bank_transaction()),
        ..Default::default()
    };
    finance
        .line_nets
        .insert("journal-1|bank-account".into(), 9_000);
    let error = run(&company, &mut repo, &mut finance, &match_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_BANK_ACCOUNT");
    assert!(finance.matched_payouts.is_empty() && repo.linked.is_empty());

    // Branch scope: company area only (TS :1498-1499).
    let branch_actor = actor(true, &["pos.sell", "finance.approve"]);
    let mut repo = paid_repo();
    let error = run(&branch_actor, &mut repo, &mut finance, &match_command())
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_COMPANY_SETTINGS");
    assert!(repo.linked.is_empty());
}

#[tokio::test]
async fn settlement_map_and_match_require_finance_approve() {
    let actor = actor(false, &["pos.sell", "pos.approve"]);
    let mut repo = map_repo("balance", r#"{"net":9500}"#);
    let mut finance = FakeFinance::default();
    for command in [map_command(), match_command()] {
        let error = run(&actor, &mut repo, &mut finance, &command)
            .await
            .unwrap_err();
        assert_eq!(error.code, "POS_PERMISSION_REQUIRED");
    }
    assert!(repo.marked.is_empty() && repo.linked.is_empty());
    assert!(finance.journal_net_calls.is_empty());
}
