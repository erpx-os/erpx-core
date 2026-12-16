//! Native `exception.attach_provider` / `exception.retry` command pin tests.
//! They mirror the retained TS semantics in `application/pos-core.ts`
//! (:1518-1577) against the native owner handlers: provider binding, the
//! refund instruction email correction gates, payload requeue rules for
//! legacy and native job kinds, and fail-closed domain parsing. The Pg
//! adapter SQL is pinned separately to the owner-write registry kinds
//! (core_readposjobs2lock_555, core_readposrefundpayments2_460,
//! core_readpospayments14_464, core_writeposjobs3_468,
//! core_writeposjobs4_483, core_writeposrefunds1_476,
//! core_readposrefundpayments4_479, core_readposrefundpayments3lock_556).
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
    PosJournalRequest, PosLine, PosLineDetail, PosLineDiscountRow, PosLineInsert,
    PosLineSplitRow, PosOperation, PosOrganizationPort, PosPayment, PosPaymentInsert,
    PosPaymentRefundRow, PosReceipt, PosReceiptRequest, PosRefund, PosRefundDetail,
    PosRefundLineRow, PosRefundPaymentFacts, PosRefundPaymentRequest, PosRegister, PosReturnPart,
    PosSale, PosSaleMoneyRequest, PosSettings, PosSettledPayment, PosShift, RefundRequestInput,
    SaleCreateInput, execute_pos_command,
};
use std::collections::HashMap;

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const KEY: &str = "exception-command-0001";

fn unused<T>() -> Result<T, BusinessError> {
    Err(BusinessError::new(
        FailureKind::Unavailable,
        "TEST_UNUSED",
        "Stub method has no scenario.",
    ))
}

#[derive(Default)]
struct FakeRepo {
    job: Option<PosExceptionJob>,
    bind_refund_result: bool,
    bind_payment_result: bool,
    facts: Option<PosRefundPaymentFacts>,
    retry_failed_result: bool,
    touched: Vec<String>,
    resets: Vec<(String, String, bool)>,
    enqueued_checks: Vec<(String, String, String)>,
    binds: Vec<String>,
    receipts: HashMap<String, PosReceipt>,
}

impl FakeRepo {
    fn legacy_job(kind: &str, record_id: &str, payload_json: &str) -> PosExceptionJob {
        PosExceptionJob {
            id: "job-1".into(),
            kind: kind.into(),
            record_id: record_id.into(),
            state: "exception".into(),
            last_error: Some("POS_PROVIDER_LOOKUP_REQUIRED".into()),
            payload_json: payload_json.into(),
        }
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
        Box::pin(async move { Ok("0f8fad5b-d9cb-469f-a165-70867728950e".into()) })
    }
    fn exception_job<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosExceptionJob>> {
        let job = self.job.clone();
        Box::pin(async move { Ok(job) })
    }
    fn bind_refund_payment_provider<'a>(
        &'a mut self,
        record_id: &'a str,
        provider_id: &'a str,
    ) -> PosFuture<'a, bool> {
        self.binds
            .push(format!("refund:{record_id}:{provider_id}"));
        let result = self.bind_refund_result;
        Box::pin(async move { Ok(result) })
    }
    fn bind_payment_provider<'a>(
        &'a mut self,
        record_id: &'a str,
        provider_id: &'a str,
    ) -> PosFuture<'a, bool> {
        self.binds.push(format!("payment:{record_id}:{provider_id}"));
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
        let result = self.retry_failed_result;
        Box::pin(async move { Ok(result) })
    }
    fn reset_exception_job<'a>(
        &'a mut self,
        job_id: &'a str,
        payload_json: &'a str,
        clear_last_error: bool,
    ) -> PosFuture<'a, ()> {
        self.resets.push((
            job_id.to_owned(),
            payload_json.to_owned(),
            clear_last_error,
        ));
        Box::pin(async move { Ok(()) })
    }
        fn business_date<'a>( &'a mut self, company: &'a CompanyId, now: TimestampMillis, ) -> PosFuture<'a, String, Self::Error> { Box::pin(async move { unused() }) }
    fn same_person<'a>( &'a mut self, company: &'a CompanyId, left: &'a str, right: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn settings<'a>( &'a mut self, company: &'a CompanyId, ) -> PosFuture<'a, Option<PosSettings>, Self::Error> { Box::pin(async move { unused() }) }
    fn save_operational_settings<'a>( &'a mut self, company: &'a CompanyId, expected_version: i64, enabled: bool, cashier_discount_bps: i64, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn approve_accounting<'a>( &'a mut self, company: &'a CompanyId, approved_by: &'a str, expected_version: i64, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn table_name_exists<'a>( &'a mut self, register_id: &'a str, name: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn insert_table<'a>( &'a mut self, id: &'a str, register_id: &'a str, name: &'a str, seats: i64, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn approve_discount<'a>( &'a mut self, sale_id: &'a str, expected_version: i64, approved_by: &'a str, reason: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn register<'a>( &'a mut self, company: &'a CompanyId, register_id: &'a str, ) -> PosFuture<'a, Option<PosRegister>, Self::Error> { Box::pin(async move { unused() }) }
    fn shift<'a>( &'a mut self, company: &'a CompanyId, shift_id: &'a str, ) -> PosFuture<'a, Option<PosShift>, Self::Error> { Box::pin(async move { unused() }) }
    fn shift_open_exists<'a>( &'a mut self, register_id: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn day_writable<'a>( &'a mut self, company: &'a CompanyId, branch_id: &'a str, business_date: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn insert_shift<'a>( &'a mut self, id: &'a str, register: &'a PosRegister, actor: &'a PosActor, opening_minor: i64, business_date: &'a str, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn open_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn unapproved_cash<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn cash_sales<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> { Box::pin(async move { unused() }) }
    fn cash_refunds<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> { Box::pin(async move { unused() }) }
    fn approved_movements<'a>(&'a mut self, shift_id: &'a str) -> PosFuture<'a, i64, Self::Error> { Box::pin(async move { unused() }) }
    fn close_shift<'a>( &'a mut self, shift_id: &'a str, expected_version: i64, counted_minor: i64, expected_minor: i64, variance_minor: i64, denominations: Option<&'a str>, actor: &'a PosActor, now: TimestampMillis, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn cash_movement<'a>( &'a mut self, shift_id: &'a str, movement_id: &'a str, ) -> PosFuture<'a, Option<PosCashMovement>, Self::Error> { Box::pin(async move { unused() }) }
    fn approve_cash<'a>( &'a mut self, movement_id: &'a str, expected_version: i64, actor: &'a PosActor, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn bump_shift<'a>( &'a mut self, shift_id: &'a str, expected_version: i64, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn review_shift<'a>( &'a mut self, shift_id: &'a str, expected_version: i64, actor: &'a PosActor, reason: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn insert_posting<'a>( &'a mut self, source_key: &'a str, company: &'a CompanyId, journal_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn sale<'a>( &'a mut self, company: &'a CompanyId, sale_id: &'a str, ) -> PosFuture<'a, Option<PosSale>, Self::Error> { Box::pin(async move { unused() }) }
    fn sale_lines<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, Vec<PosLine>, Self::Error> { Box::pin(async move { unused() }) }
    fn payment_started<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn set_sale_state<'a>( &'a mut self, sale_id: &'a str, expected_version: i64, state: &'a str, now: TimestampMillis, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn sale_fulfillments<'a>( &'a mut self, sale_id: &'a str, ) -> PosFuture<'a, Vec<PosFulfillment>, Self::Error> { Box::pin(async move { unused() }) }
    fn fulfillment_shared<'a>( &'a mut self, fulfillment_id: &'a str, sale_id: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn cancel_fulfillment<'a>( &'a mut self, fulfillment_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn cancel_sale<'a>( &'a mut self, sale_id: &'a str, expected_version: i64, now: TimestampMillis, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn table_exists<'a>( &'a mut self, register_id: &'a str, table_id: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn insert_sale<'a>( &'a mut self, id: &'a str, shift: &'a PosShift, register: &'a PosRegister, settings: &'a PosSettings, input: &'a SaleCreateInput, number: &'a str, issuer_json: &'a str, actor: &'a PosActor, business_date: &'a str, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn insert_fulfillment<'a>( &'a mut self, fulfillment: &'a PosFulfillmentInsert, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn insert_line<'a>(&'a mut self, line: &'a PosLineInsert) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn refresh_sale<'a>( &'a mut self, sale_id: &'a str, now: TimestampMillis, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn sale_line<'a>( &'a mut self, sale_id: &'a str, line_id: &'a str, ) -> PosFuture<'a, Option<PosLineDetail>, Self::Error> { Box::pin(async move { unused() }) }
    fn update_fulfillment<'a>( &'a mut self, fulfillment_id: &'a str, quantity_milli: i64, note: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn update_line<'a>( &'a mut self, line_id: &'a str, quantity_milli: i64, discount_minor: i64, subtotal_minor: i64, tax_minor: i64, note: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn set_sale_party<'a>( &'a mut self, sale_id: &'a str, party_id: Option<&'a str>, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn set_sale_table<'a>( &'a mut self, sale_id: &'a str, table_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn delete_reservations<'a>( &'a mut self, fulfillment_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn delete_line<'a>(&'a mut self, line_id: &'a str) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn sale_lines_discount<'a>( &'a mut self, sale_id: &'a str, ) -> PosFuture<'a, Vec<PosLineDiscountRow>, Self::Error> { Box::pin(async move { unused() }) }
    fn update_line_discount<'a>( &'a mut self, line_id: &'a str, discount_minor: i64, bill_discount_minor: i64, subtotal_minor: i64, tax_minor: i64, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn move_lines<'a>( &'a mut self, target_id: &'a str, source_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn mark_merged<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn sale_line_split<'a>( &'a mut self, sale_id: &'a str, line_id: &'a str, ) -> PosFuture<'a, Option<PosLineSplitRow>, Self::Error> { Box::pin(async move { unused() }) }
    fn fulfillment_split<'a>( &'a mut self, fulfillment_id: &'a str, ) -> PosFuture<'a, Option<PosFulfillmentSplitFacts>, Self::Error> { Box::pin(async move { unused() }) }
    fn create_split_sale<'a>( &'a mut self, target_id: &'a str, source_id: &'a str, number: &'a str, user: &'a str, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn move_line_to_sale<'a>( &'a mut self, target_id: &'a str, line_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn create_split_fulfillment<'a>( &'a mut self, new_id: &'a str, source_id: &'a str, quantity_milli: i64, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn reduce_fulfillment<'a>( &'a mut self, source_id: &'a str, quantity_milli: i64, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn create_split_line<'a>( &'a mut self, new_line_id: &'a str, target_id: &'a str, new_fulfillment_id: &'a str, source_line_id: &'a str, quantity_milli: i64, discount_minor: i64, bill_discount_minor: i64, subtotal_minor: i64, tax_minor: i64, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn reduce_line<'a>( &'a mut self, line_id: &'a str, quantity_milli: i64, subtotal_minor: i64, tax_minor: i64, discount_minor: i64, bill_discount_minor: i64, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn payment_reserved<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error> { Box::pin(async move { unused() }) }
    fn sale_gross<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error> { Box::pin(async move { unused() }) }
    fn sale_fulfillment_stock<'a>( &'a mut self, sale_id: &'a str, ) -> PosFuture<'a, Vec<PosFulfillmentStock>, Self::Error> { Box::pin(async move { unused() }) }
    fn insert_payment<'a>( &'a mut self, payment: &'a PosPaymentInsert, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn settle_payment<'a>( &'a mut self, payment_id: &'a str, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn attach_finance_payment<'a>( &'a mut self, payment_id: &'a str, finance_payment_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn reserve_stock<'a>( &'a mut self, fulfillment_id: &'a str, warehouse_id: &'a str, product_id: &'a str, quantity_milli: i64, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn mark_fulfillment_reserved<'a>( &'a mut self, fulfillment_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn bump_payment_pending<'a>( &'a mut self, sale_id: &'a str, now: TimestampMillis, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn sale_paid_total<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, i64, Self::Error> { Box::pin(async move { unused() }) }
    fn sale_pending_payments<'a>( &'a mut self, sale_id: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn delete_reservation<'a>( &'a mut self, fulfillment_id: &'a str, product_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn insert_stock_move<'a>( &'a mut self, id: &'a str, company_id: &'a str, fulfillment_id: &'a str, warehouse_id: &'a str, product_id: &'a str, quantity_milli: i64, value_minor: i64, movement_date: &'a str, source_number: &'a str, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn mark_fulfillment_delivered<'a>( &'a mut self, fulfillment_id: &'a str, cost_minor: i64, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn complete_sale<'a>( &'a mut self, sale_id: &'a str, now: TimestampMillis, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn attach_invoice<'a>( &'a mut self, sale_id: &'a str, invoice_id: &'a str, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn payment<'a>( &'a mut self, company: &'a CompanyId, payment_id: &'a str, ) -> PosFuture<'a, Option<PosPayment>, Self::Error> { Box::pin(async move { unused() }) }
    fn cancel_payment<'a>( &'a mut self, payment_id: &'a str, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn reopen_sale<'a>( &'a mut self, sale_id: &'a str, state: &'a str, now: TimestampMillis, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn refund_detail<'a>( &'a mut self, company: &'a CompanyId, refund_id: &'a str, ) -> PosFuture<'a, Option<PosRefundDetail>, Self::Error> { Box::pin(async move { unused() }) }
    fn sale_succeeded_payments<'a>( &'a mut self, sale_id: &'a str, ) -> PosFuture<'a, Vec<PosPaymentRefundRow>, Self::Error> { Box::pin(async move { unused() }) }
    fn sale_settled_payments<'a>( &'a mut self, sale_id: &'a str, ) -> PosFuture<'a, Vec<PosSettledPayment>, Self::Error> { Box::pin(async move { unused() }) }
    fn refund_line<'a>( &'a mut self, sale_id: &'a str, line_id: &'a str, ) -> PosFuture<'a, Option<PosRefundLineRow>, Self::Error> { Box::pin(async move { unused() }) }
    fn fulfillment_return_facts<'a>( &'a mut self, fulfillment_id: &'a str, ) -> PosFuture<'a, Option<PosFulfillmentReturnFacts>, Self::Error> { Box::pin(async move { unused() }) }
    fn update_line_return<'a>( &'a mut self, line_id: &'a str, quantity_milli: i64, value_minor: i64, tax_minor: i64, cost_minor: i64, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn insert_stock_return<'a>( &'a mut self, id: &'a str, company_id: &'a str, fulfillment_id: &'a str, warehouse_id: &'a str, product_id: &'a str, quantity_milli: i64, value_minor: i64, movement_date: &'a str, source_id: &'a str, source_number: &'a str, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn insert_refund_payment<'a>( &'a mut self, id: &'a str, refund_id: &'a str, payment_id: &'a str, amount_minor: i64, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn bump_payment_refunded<'a>( &'a mut self, payment_id: &'a str, amount_minor: i64, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn complete_refund<'a>( &'a mut self, refund_id: &'a str, actor_id: &'a str, now: TimestampMillis, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn company_hotel_registers<'a>( &'a mut self, company: &'a CompanyId, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn prepared_day_close<'a>( &'a mut self, company: &'a CompanyId, branch_id: &'a str, business_date: &'a str, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
    fn insert_refund<'a>( &'a mut self, id: &'a str, sale: &'a PosSale, input: &'a RefundRequestInput, kind: &'a str, lines_json: &'a str, amount_minor: i64, tax_minor: i64, accounting_date: &'a str, actor: &'a PosActor, now: TimestampMillis, ) -> PosFuture<'a, (), Self::Error> { Box::pin(async move { unused() }) }
    fn refund<'a>( &'a mut self, company: &'a CompanyId, refund_id: &'a str, ) -> PosFuture<'a, Option<PosRefund>, Self::Error> { Box::pin(async move { unused() }) }
    fn reject_refund<'a>( &'a mut self, refund_id: &'a str, expected_version: i64, actor: &'a PosActor, ) -> PosFuture<'a, bool, Self::Error> { Box::pin(async move { unused() }) }
}

#[derive(Default)]
struct FakeFinance {
    opened_periods: Vec<String>,
}

impl PosFinancePort for FakeFinance {
    fn open_period<'a>(&'a mut self, _: &'a CompanyId, date: &'a str) -> PosFuture<'a, ()> {
        self.opened_periods.push(date.to_owned());
        Box::pin(async move { Ok(()) })
    }
        fn post_journal<'a>( &'a mut self, request: &'a PosJournalRequest, ) -> PosFuture<'a, Option<String>> { Box::pin(async move { unused() }) }
    fn party_exists<'a>( &'a mut self, company: &'a CompanyId, party_id: &'a str, ) -> PosFuture<'a, bool> { Box::pin(async move { unused() }) }
    fn record_receipt<'a>(&'a mut self, request: &'a PosReceiptRequest) -> PosFuture<'a, ()> { Box::pin(async move { unused() }) }
    fn record_invoice<'a>(&'a mut self, request: &'a PosInvoiceRequest) -> PosFuture<'a, ()> { Box::pin(async move { unused() }) }
    fn bank_transaction<'a>( &'a mut self, company: &'a CompanyId, id: &'a str, ) -> PosFuture<'a, Option<PosBankTransaction>> { Box::pin(async move { unused() }) }
    fn attach_bank_payment<'a>( &'a mut self, bank_transaction_id: &'a str, finance_payment_id: &'a str, ) -> PosFuture<'a, ()> { Box::pin(async move { unused() }) }
    fn record_refund_payment<'a>( &'a mut self, request: &'a PosRefundPaymentRequest, ) -> PosFuture<'a, ()> { Box::pin(async move { unused() }) }
    fn capture_sale_money<'a>(&'a mut self, request: &'a PosSaleMoneyRequest) -> PosFuture<'a, ()> { Box::pin(async move { unused() }) }
    fn allocate_invoice<'a>( &'a mut self, request: &'a PosInvoiceAllocationRequest, ) -> PosFuture<'a, ()> { Box::pin(async move { unused() }) }
}

struct FakeInventory;
impl PosInventoryPort for FakeInventory {
    fn queue_consumption<'a>(&'a mut self, parts: &'a [PosConsumptionPart]) -> PosFuture<'a, i64> { Box::pin(async move { unused() }) }
    fn queue_return<'a>(&'a mut self, parts: &'a [PosReturnPart]) -> PosFuture<'a, ()> { Box::pin(async move { unused() }) }
}
struct FakeHospitality;
impl PosHospitalityPort for FakeHospitality {
    fn hotel_day_open<'a>( &'a mut self, company: &'a CompanyId, property_id: &'a str, branch_id: &'a str, date: &'a str, ) -> PosFuture<'a, bool> { Box::pin(async move { unused() }) }
    fn room_charge_exists<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool> { Box::pin(async move { unused() }) }
}
struct FakeOrganization;
impl PosOrganizationPort for FakeOrganization {
    fn issuer_name<'a>(&'a mut self, company: &'a CompanyId) -> PosFuture<'a, String> { Box::pin(async move { unused() }) }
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

fn attach_command(provider_id: &str) -> PosCommand {
    command(
        PosOperation::ExceptionAttachProvider,
        serde_json::json!({
            "id": "job-1",
            "providerId": provider_id,
            "accountingDate": "2026-12-11",
            "reason": "verified with the provider"
        }),
    )
}

fn retry_command(extra: serde_json::Value) -> PosCommand {
    let mut value = serde_json::json!({
        "id": "job-1",
        "accountingDate": "2026-12-11",
        "reason": "provider exception reviewed"
    });
    value
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    command(PosOperation::ExceptionRetry, value)
}

fn refund_facts() -> PosRefundPaymentFacts {
    PosRefundPaymentFacts {
        refund_id: "refund-1".into(),
        refund_version: 3,
        refund_state: "processing".into(),
        payout_state: "requested".into(),
        provider_id: None,
        method: "stripe_promptpay".into(),
        payer_email: Some("old@example.test".into()),
    }
}

#[test]
fn domain_parses_exception_operations_and_rejects_bad_shapes() {
    assert_eq!(
        PosOperation::parse("exception.attach_provider"),
        Some(PosOperation::ExceptionAttachProvider)
    );
    assert_eq!(
        PosOperation::parse("exception.retry"),
        Some(PosOperation::ExceptionRetry)
    );
    let bad_provider = PosCommand::parse(
        PosOperation::ExceptionAttachProvider,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "job-1", "providerId": "pi_123",
            "accountingDate": "2026-12-11", "reason": "verified with the provider"
        }),
    )
    .unwrap_err();
    assert_eq!(bad_provider.code, "POS_COMMAND_INVALID");
    let bad_date = PosCommand::parse(
        PosOperation::ExceptionAttachProvider,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "job-1", "providerId": "cs_123",
            "accountingDate": "2026-02-30", "reason": "verified with the provider"
        }),
    )
    .unwrap_err();
    assert_eq!(bad_date.code, "POS_COMMAND_INVALID");
    let bad_email = PosCommand::parse(
        PosOperation::ExceptionRetry,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "job-1", "accountingDate": "2026-12-11",
            "reason": "provider exception reviewed",
            "refundInstructionsEmail": "not-an-email"
        }),
    )
    .unwrap_err();
    assert_eq!(bad_email.code, "POS_COMMAND_INVALID");
    let zero_version = PosCommand::parse(
        PosOperation::ExceptionRetry,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "job-1", "accountingDate": "2026-12-11",
            "reason": "provider exception reviewed",
            "expectedRefundVersion": 0
        }),
    )
    .unwrap_err();
    assert_eq!(zero_version.code, "POS_VERSION_CONFLICT");
}

#[tokio::test]
async fn attach_refund_binds_and_requeues_legacy_payload() {
    let actor = actor(false, &["pos.sell", "finance.approve"]);
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job(
            "refund",
            "rp-1",
            r#"{"paymentId":"pay-1","note":"keep-me"}"#,
        )),
        bind_refund_result: true,
        ..Default::default()
    };
    let mut finance = FakeFinance::default();
    let result = run(&actor, &mut repo, &mut finance, &attach_command("re_123"))
        .await
        .unwrap();
    assert_eq!(result.id, "job-1");
    assert_eq!(repo.binds, ["refund:rp-1:re_123"]);
    assert_eq!(finance.opened_periods, ["2026-12-11"]);
    assert_eq!(repo.resets.len(), 1);
    let (job_id, payload, clear_last_error) = &repo.resets[0];
    assert_eq!(job_id, "job-1");
    assert!(!clear_last_error);
    let payload: serde_json::Value = serde_json::from_str(payload).unwrap();
    assert_eq!(payload["note"], "keep-me");
    assert_eq!(payload["accountingDate"], "2026-12-11");
    assert_eq!(payload["resolutionReason"], "verified with the provider");
    assert_eq!(payload["resolvedBy"], "manager");
}

#[tokio::test]
async fn attach_checkout_binds_and_enqueues_native_check() {
    let actor = actor(false, &["pos.sell", "finance.approve"]);
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job("checkout", "pay-1", "{}")),
        bind_payment_result: true,
        ..Default::default()
    };
    let mut finance = FakeFinance::default();
    let result = run(&actor, &mut repo, &mut finance, &attach_command("cs_456"))
        .await
        .unwrap();
    assert_eq!(result.id, "job-1");
    assert_eq!(repo.binds, ["payment:pay-1:cs_456"]);
    assert_eq!(repo.enqueued_checks, [("job-1".into(), "pay-1".into(), "cs_456".into())]);
    assert_eq!(repo.resets.len(), 1);
}

#[tokio::test]
async fn attach_already_bound_and_type_mismatch_fail_without_reset() {
    let actor = actor(false, &["pos.sell", "finance.approve"]);
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job("refund", "rp-1", "{}")),
        bind_refund_result: false,
        ..Default::default()
    };
    let mut finance = FakeFinance::default();
    let error = run(&actor, &mut repo, &mut finance, &attach_command("pyr_789"))
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_PROVIDER_ALREADY_BOUND");
    assert!(repo.resets.is_empty());

    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job("refund", "rp-1", "{}")),
        ..Default::default()
    };
    let error = run(&actor, &mut repo, &mut finance, &attach_command("cs_123"))
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_PROVIDER_TYPE");
    assert!(repo.binds.is_empty());
    assert!(repo.resets.is_empty());
}

#[tokio::test]
async fn attach_missing_job_branch_scope_and_native_payload_rules() {
    let company_actor = actor(false, &["pos.sell", "finance.approve"]);
    let mut repo = FakeRepo::default();
    let mut finance = FakeFinance::default();
    let error = run(&company_actor, &mut repo, &mut finance, &attach_command("cs_123"))
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_NOT_FOUND");
    assert!(finance.opened_periods.is_empty());

    let branch_actor = actor(true, &["pos.sell", "finance.approve"]);
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job("checkout", "pay-1", "{}")),
        ..Default::default()
    };
    let error = run(&branch_actor, &mut repo, &mut finance, &attach_command("cs_123"))
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_COMPANY_SETTINGS");
    assert!(repo.binds.is_empty());

    // Native checkout jobs requeue byte-identical: merged TS keys would
    // break the strict worker payload contract.
    let native_payload = r#"{"version":1,"actor":{},"work":{"kind":"checkout"}}"#;
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job(
            "stripe_native_checkout",
            "pay-9",
            native_payload,
        )),
        bind_payment_result: true,
        ..Default::default()
    };
    let result = run(&company_actor, &mut repo, &mut finance, &attach_command("cs_999"))
        .await
        .unwrap();
    assert_eq!(result.id, "job-1");
    assert_eq!(repo.resets[0].1, native_payload);
    assert!(!repo.resets[0].2);

    // Native check-payment action records stay fail-closed for attach.
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job(
            "stripe_native_check_payment",
            "pay-9:action:2",
            native_payload,
        )),
        bind_payment_result: true,
        ..Default::default()
    };
    let error = run(&company_actor, &mut repo, &mut finance, &attach_command("cs_999"))
        .await
        .unwrap_err();
    assert_eq!(error.code, "POS_PROVIDER_TYPE");
}

#[tokio::test]
async fn retry_plain_legacy_merges_payload_and_clears_error() {
    let actor = actor(false, &["pos.sell", "finance.approve"]);
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job(
            "checkout",
            "pay-1",
            r#"{"accountingDate":"2026-12-01","providerAttemptStartedAt":42}"#,
        )),
        ..Default::default()
    };
    let mut finance = FakeFinance::default();
    let result = run(
        &actor,
        &mut repo,
        &mut finance,
        &retry_command(serde_json::json!({})),
    )
    .await
    .unwrap();
    assert_eq!(result.id, "job-1");
    assert_eq!(repo.resets.len(), 1);
    assert!(repo.resets[0].2);
    let payload: serde_json::Value = serde_json::from_str(&repo.resets[0].1).unwrap();
    assert_eq!(payload["accountingDate"], "2026-12-11");
    assert_eq!(payload["resolutionReason"], "provider exception reviewed");
    assert_eq!(payload["resolvedBy"], "manager");
    assert_eq!(payload["providerAttemptStartedAt"], 42);
}

#[tokio::test]
async fn retry_refund_email_correction_appends_attempt_and_touches_refund() {
    let actor = actor(false, &["pos.sell", "pos.approve", "finance.approve"]);
    let mut job = FakeRepo::legacy_job(
        "refund",
        "rp-1",
        r#"{"refundInstructionsAttempts":[{"email":"first@example.test"}]}"#,
    );
    job.last_error = Some("POS_PROVIDER_REFUND_EMAIL_RESTRICTED".into());
    let mut repo = FakeRepo {
        job: Some(job),
        facts: Some(refund_facts()),
        retry_failed_result: true,
        ..Default::default()
    };
    let mut finance = FakeFinance::default();
    let result = run(
        &actor,
        &mut repo,
        &mut finance,
        &retry_command(serde_json::json!({
            "refundInstructionsEmail": "second@example.test",
            "expectedRefundVersion": 3
        })),
    )
    .await
    .unwrap();
    assert_eq!(result.id, "job-1");
    assert_eq!(repo.touched, ["refund-1"]);
    let payload: serde_json::Value = serde_json::from_str(&repo.resets[0].1).unwrap();
    assert_eq!(
        payload["refundInstructionsAttempts"],
        serde_json::json!([
            {"email": "first@example.test"},
            {"email": "second@example.test"}
        ])
    );
    assert_eq!(
        payload["providerAttemptStartedAt"],
        serde_json::json!(NOW.get())
    );
}

#[tokio::test]
async fn retry_refund_email_gates_fail_closed_without_writes() {
    let actor = actor(false, &["pos.sell", "pos.approve", "finance.approve"]);
    let email_extra = |version: i64, email: &str| {
        serde_json::json!({
            "refundInstructionsEmail": email,
            "expectedRefundVersion": version
        })
    };
    let restricted_job = |payload_json: &str| {
        let mut job = FakeRepo::legacy_job("refund", "rp-1", payload_json);
        job.last_error = Some("POS_PROVIDER_REFUND_EMAIL_RESTRICTED".into());
        job
    };

    // Locked facts: payout no longer in the requested state.
    let mut facts = refund_facts();
    facts.payout_state = "processing".into();
    let mut repo = FakeRepo {
        job: Some(restricted_job("{}")),
        facts: Some(facts),
        ..Default::default()
    };
    let mut finance = FakeFinance::default();
    let error = run(
        &actor,
        &mut repo,
        &mut finance,
        &retry_command(email_extra(3, "second@example.test")),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_REFUND_EMAIL_LOCKED");
    assert!(repo.touched.is_empty() && repo.resets.is_empty());

    // Stale refund revision.
    let mut repo = FakeRepo {
        job: Some(restricted_job("{}")),
        facts: Some(refund_facts()),
        ..Default::default()
    };
    let error = run(
        &actor,
        &mut repo,
        &mut finance,
        &retry_command(email_extra(2, "second@example.test")),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_VERSION_CONFLICT");

    // Ten recorded attempts already: provider lookup required.
    let ten = (0..10)
        .map(|i| serde_json::json!({ "email": format!("try{i}@example.test") }))
        .collect::<Vec<_>>();
    let payload = serde_json::json!({ "refundInstructionsAttempts": ten }).to_string();
    let mut repo = FakeRepo {
        job: Some(restricted_job(&payload)),
        facts: Some(refund_facts()),
        ..Default::default()
    };
    let error = run(
        &actor,
        &mut repo,
        &mut finance,
        &retry_command(email_extra(3, "second@example.test")),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_PROVIDER_LOOKUP_REQUIRED");

    // Unchanged email correction.
    let mut repo = FakeRepo {
        job: Some(restricted_job("{}")),
        facts: Some(refund_facts()),
        ..Default::default()
    };
    let error = run(
        &actor,
        &mut repo,
        &mut finance,
        &retry_command(email_extra(3, "old@example.test")),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_REFUND_EMAIL_UNCHANGED");
    assert!(repo.touched.is_empty() && repo.resets.is_empty());
}

#[tokio::test]
async fn retry_permissions_follow_job_kind_and_native_rules_hold() {
    // Refund jobs need pos.approve even with finance.approve present.
    let approve_less = actor(false, &["pos.sell", "finance.approve"]);
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job("refund", "rp-1", "{}")),
        ..Default::default()
    };
    let mut finance = FakeFinance::default();
    let error = run(
        &approve_less,
        &mut repo,
        &mut finance,
        &retry_command(serde_json::json!({})),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_PERMISSION_REQUIRED");
    assert!(finance.opened_periods.is_empty());

    // Non-refund jobs need finance.approve.
    let finance_less = actor(false, &["pos.sell", "pos.approve"]);
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job("checkout", "pay-1", "{}")),
        ..Default::default()
    };
    let error = run(
        &finance_less,
        &mut repo,
        &mut finance,
        &retry_command(serde_json::json!({})),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_PERMISSION_REQUIRED");

    // Native plain retry preserves the strict payload byte-identical.
    let actor = actor(false, &["pos.sell", "pos.approve", "finance.approve"]);
    let native_payload = r#"{"version":1,"actor":{},"work":{"kind":"check_refund"}}"#;
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job(
            "stripe_native_check_refund",
            "rp-9",
            native_payload,
        )),
        ..Default::default()
    };
    let result = run(
        &actor,
        &mut repo,
        &mut finance,
        &retry_command(serde_json::json!({})),
    )
    .await
    .unwrap();
    assert_eq!(result.id, "job-1");
    assert_eq!(repo.resets[0].1, native_payload);
    assert!(repo.resets[0].2);

    // Native email correction fails closed: no attempts field exists in
    // the strict native payload contract.
    let mut repo = FakeRepo {
        job: Some(FakeRepo::legacy_job(
            "stripe_native_check_refund",
            "rp-9",
            native_payload,
        )),
        facts: Some(refund_facts()),
        ..Default::default()
    };
    let error = run(
        &actor,
        &mut repo,
        &mut finance,
        &retry_command(serde_json::json!({
            "refundInstructionsEmail": "second@example.test",
            "expectedRefundVersion": 3
        })),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_PROVIDER_LOOKUP_REQUIRED");
    assert!(repo.touched.is_empty() && repo.resets.is_empty());
}
