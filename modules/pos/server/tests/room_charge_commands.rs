//! Native room-charge cluster pins: `room_charge_reversal.request` and the
//! four review stages, `sale.charge_to_room`, and the direct
//! `sale.reverse_room_charge` workflow gate. They mirror TS
//! `application/pos-core.ts:1168-1218,1328-1431` against the native command
//! ports; PMS guest-account facts and Finance money evidence stay
//! composition-supplied port reads/writes.
#![allow(unused_variables)]
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, FailureKind, HoldingId, RecordId,
    TimestampMillis, UserId,
};
use erpx_pos_server::public::commands::{
    PosActor, PosCashMovement, PosCommand, PosCommandInput, PosCommandRepository,
    PosConsumptionPart, PosFulfillment, PosFulfillmentInsert, PosFulfillmentReturnFacts,
    PosFulfillmentSplitFacts, PosFulfillmentStock, PosFuture, PosHospitalityPort, PosInventoryPort,
    PosInvoiceAllocationRequest, PosInvoiceRequest, PosJournalRequest, PosLine, PosLineDetail,
    PosLineDiscountRow, PosLineInsert, PosLineSplitRow, PosOperation, PosOrganizationPort,
    PosPayment, PosPaymentInsert, PosPaymentRefundRow, PosPmsPropertyFacts, PosPmsSourceFacts,
    PosReceipt, PosRefund, PosRefundDetail, PosRefundLineRow, PosRefundPaymentRequest, PosRegister,
    PosReturnPart, PosRoomChargeApplyRequest, PosRoomChargeApplyResult, PosRoomChargeLineFacts,
    PosRoomChargeReversalRequestFacts, PosRoomChargeReverseRequest, PosRoomChargeReverseResult,
    PosSale, PosSaleMoneyRequest, PosSettings, PosSettledPayment, PosShift, PosStockRow,
    RefundRequestInput, SaleCreateInput, execute_pos_command,
};
use std::collections::HashMap;

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const KEY: &str = "room-charge-commands-01";
const ACCOUNTS: &str = r#"{"chartId":"chart","cash":"cash","bank":"bank","edc":"edc","stripe":"stripe-clearing","receivable":"receivable","advance":"advance","revenue":"revenue","outputTax":"output-tax","refund":"refund","inventory":"inventory","cogs":"cogs","waste":"waste"}"#;

fn unused<T>() -> Result<T, BusinessError> {
    Err(BusinessError::new(
        FailureKind::Unavailable,
        "TEST_UNUSED",
        "Stub method has no scenario.",
    ))
}

#[derive(Default)]
struct FakeRepo {
    sale_row: Option<PosSale>,
    settings_row: Option<PosSettings>,
    register_row: Option<PosRegister>,
    shift_row: Option<PosShift>,
    business_date_row: String,
    day_closed_flag: bool,
    prepared_close: bool,
    pending: bool,
    reversed_sale: bool,
    any_payment: bool,
    request_row: Option<PosRoomChargeReversalRequestFacts>,
    charge_actor: Option<String>,
    lines_facts: Vec<PosRoomChargeLineFacts>,
    returned_before: i64,
    inserted_requests: Vec<PosRoomChargeReversalRequestFacts>,
    reviews: Vec<(String, String, String)>,
    inserted_reversals: Vec<(String, String, String, String, i64, i64)>,
    completed_charge: Vec<String>,
    touched: Vec<String>,
    sale_lines_short: Vec<PosLine>,
    gross: i64,
    fulfillments_stock: Vec<PosFulfillmentStock>,
    stock_moves: Vec<(String, String, i64, i64)>,
    delivered_marks: Vec<(String, i64)>,
    deleted_reservations: Vec<(String, String)>,
    receipts: HashMap<String, PosReceipt>,
    next_id: u64,
}

fn sale_row(state: &str) -> PosSale {
    PosSale {
        id: "sale-1".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        register_id: "register-1".into(),
        shift_id: "shift-1".into(),
        number: "BILL-1".into(),
        party_id: None,
        issuer_json: "{}".into(),
        currency: "THB".into(),
        business_date: "2026-12-14".into(),
        service_mode: "dine_in".into(),
        state: state.into(),
        subtotal_minor: 10_000,
        tax_minor: 700,
        discount_minor: 0,
        total_minor: 10_700,
        created_by: "cashier".into(),
        version: 2,
        accounts_json: ACCOUNTS.into(),
        discount_approved_by: None,
        discount_requested_by: None,
        invoice_id: None,
    }
}

fn scenario_settings() -> PosSettings {
    PosSettings {
        enabled: true,
        currency: "THB".into(),
        cashier_discount_bps: 0,
        accounts_json: ACCOUNTS.into(),
        accounting_approved_by: Some("finance".into()),
        accounting_prepared_by: Some("accountant".into()),
        catalogue_schedules_json: "{}".into(),
        version: 1,
    }
}

fn register_row(property_id: Option<&str>) -> PosRegister {
    PosRegister {
        id: "register-1".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        warehouse_id: "wh-1".into(),
        name: "Main restaurant".into(),
        mode: "restaurant".into(),
        active: true,
        property_id: property_id.map(str::to_owned),
    }
}

fn request_facts(state: &str, version: i64) -> PosRoomChargeReversalRequestFacts {
    PosRoomChargeReversalRequestFacts {
        id: "req-1".into(),
        sale_id: "sale-1".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        property_id: "property-1".into(),
        sale_version: 2,
        property_version: 5,
        amount_minor: 10_700,
        reason: "guest disputed the charge".into(),
        restock_line_ids_json: "[\"line-1\"]".into(),
        state: state.into(),
        requested_by: "requester".into(),
        pos_approved_by: if state == "pos_approved" {
            Some("pos-manager".into())
        } else {
            None
        },
        version,
    }
}

fn property_facts() -> PosPmsPropertyFacts {
    PosPmsPropertyFacts {
        branch_id: "branch".into(),
        business_date: "2026-12-14".into(),
        version: 5,
        state: "open".into(),
    }
}

fn line_facts() -> Vec<PosRoomChargeLineFacts> {
    vec![
        PosRoomChargeLineFacts {
            id: "line-1".into(),
            fulfillment_id: "ff-1".into(),
            quantity_milli: 2_000,
            kind: "stock".into(),
            fulfillment_state: "delivered".into(),
            fulfillment_cost: 400,
            fulfillment_quantity: 2_000,
            warehouse_id: "wh-1".into(),
            product_id: "prod-1".into(),
        },
        PosRoomChargeLineFacts {
            id: "line-2".into(),
            fulfillment_id: "ff-2".into(),
            quantity_milli: 1_000,
            kind: "stock".into(),
            fulfillment_state: "delivered".into(),
            fulfillment_cost: 300,
            fulfillment_quantity: 1_000,
            warehouse_id: "wh-1".into(),
            product_id: "prod-2".into(),
        },
    ]
}

fn base_repo() -> FakeRepo {
    FakeRepo {
        business_date_row: "2026-12-14".into(),
        ..Default::default()
    }
}

fn shift_row() -> PosShift {
    PosShift {
        id: "shift-1".into(),
        register_id: "register-1".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        business_date: "2026-12-14".into(),
        opened_by: "cashier".into(),
        opening_minor: 0,
        state: "open".into(),
        counted_minor: None,
        expected_minor: None,
        variance_minor: None,
        closed_by: None,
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
        self.next_id += 1;
        let id = format!("00000000-0000-4000-8000-{:012}", self.next_id);
        Box::pin(async move { Ok(id) })
    }
    fn business_date<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: TimestampMillis,
    ) -> PosFuture<'a, String> {
        let date = self.business_date_row.clone();
        Box::pin(async move { Ok(date) })
    }
    fn same_person<'a>(
        &'a mut self,
        _: &'a CompanyId,
        left: &'a str,
        right: &'a str,
    ) -> PosFuture<'a, bool> {
        let same = left == right;
        Box::pin(async move { Ok(same) })
    }
    fn settings<'a>(&'a mut self, _: &'a CompanyId) -> PosFuture<'a, Option<PosSettings>> {
        let row = self.settings_row.clone();
        Box::pin(async move { Ok(row) })
    }
    fn register<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosRegister>> {
        let row = self.register_row.clone();
        Box::pin(async move { Ok(row) })
    }
    fn shift<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, Option<PosShift>> {
        let row = self.shift_row.clone();
        Box::pin(async move { Ok(row) })
    }
    fn day_writable<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        let writable = !self.day_closed_flag;
        Box::pin(async move { Ok(writable) })
    }
    fn prepared_day_close<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        let prepared = self.prepared_close;
        Box::pin(async move { Ok(prepared) })
    }
    fn sale<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, Option<PosSale>> {
        let row = self.sale_row.clone();
        Box::pin(async move { Ok(row) })
    }
    fn sale_lines<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, Vec<PosLine>> {
        let rows = self.sale_lines_short.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn sale_gross<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, i64> {
        let gross = self.gross;
        Box::pin(async move { Ok(gross) })
    }
    fn sale_fulfillment_stock<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Vec<PosFulfillmentStock>> {
        let rows = self.fulfillments_stock.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn delete_reservation<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        product_id: &'a str,
    ) -> PosFuture<'a, ()> {
        self.deleted_reservations
            .push((fulfillment_id.to_owned(), product_id.to_owned()));
        Box::pin(async move { Ok(()) })
    }
    fn insert_stock_move<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        fulfillment_id: &'a str,
        _: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
        value_minor: i64,
        _: &'a str,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.stock_moves.push((
            fulfillment_id.to_owned(),
            product_id.to_owned(),
            quantity_milli,
            value_minor,
        ));
        Box::pin(async move { Ok(()) })
    }
    fn mark_fulfillment_delivered<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
        cost_minor: i64,
    ) -> PosFuture<'a, ()> {
        self.delivered_marks
            .push((fulfillment_id.to_owned(), cost_minor));
        Box::pin(async move { Ok(()) })
    }
    fn pending_reversal_request<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        let pending = self.pending;
        Box::pin(async move { Ok(pending) })
    }
    fn room_charge_reversal_by_sale<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        let reversed = self.reversed_sale;
        Box::pin(async move { Ok(reversed) })
    }
    fn sale_has_any_payment<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        let any = self.any_payment;
        Box::pin(async move { Ok(any) })
    }
    fn insert_reversal_request<'a>(
        &'a mut self,
        request: &'a PosRoomChargeReversalRequestFacts,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.inserted_requests.push(request.clone());
        Box::pin(async move { Ok(()) })
    }
    fn reversal_request_locked<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosRoomChargeReversalRequestFacts>> {
        let row = self.request_row.clone();
        Box::pin(async move { Ok(row) })
    }
    fn review_reversal_request<'a>(
        &'a mut self,
        id: &'a str,
        state: &'a str,
        actor_id: &'a str,
        reason: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.reviews
            .push((id.to_owned(), state.to_owned(), actor_id.to_owned()));
        let _ = reason;
        Box::pin(async move { Ok(()) })
    }
    fn sale_charge_actor<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, Option<String>> {
        let actor = self.charge_actor.clone();
        Box::pin(async move { Ok(actor) })
    }
    fn room_charge_lines<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Vec<PosRoomChargeLineFacts>> {
        let rows = self.lines_facts.clone();
        Box::pin(async move { Ok(rows) })
    }
    fn line_returned_before<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, i64> {
        let prior = self.returned_before;
        Box::pin(async move { Ok(prior) })
    }
    #[allow(clippy::too_many_arguments)]
    fn insert_room_charge_reversal<'a>(
        &'a mut self,
        sale_id: &'a str,
        _: &'a CompanyId,
        property_id: &'a str,
        original_entry_id: &'a str,
        reversal_entry_id: &'a str,
        reason: &'a str,
        _: &'a str,
        restored: i64,
        wasted: i64,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.inserted_reversals.push((
            sale_id.to_owned(),
            property_id.to_owned(),
            original_entry_id.to_owned(),
            reversal_entry_id.to_owned(),
            restored,
            wasted,
        ));
        let _ = reason;
        Box::pin(async move { Ok(()) })
    }
    fn complete_room_charge_sale<'a>(
        &'a mut self,
        sale_id: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        self.completed_charge.push(sale_id.to_owned());
        Box::pin(async move { Ok(true) })
    }
    fn touch_sale_after_reversal<'a>(
        &'a mut self,
        sale_id: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        self.touched.push(sale_id.to_owned());
        Box::pin(async move { Ok(true) })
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
    fn shift_open_exists<'a>(
        &'a mut self,
        register_id: &'a str,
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
    fn fulfillment_reservations<'a>(
        &'a mut self,
        fulfillment_id: &'a str,
    ) -> PosFuture<'a, Vec<erpx_pos_server::public::commands::PosFulfillmentReservation>, Self::Error>
    {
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
        self.stock_moves.push((
            fulfillment_id.to_owned(),
            product_id.to_owned(),
            quantity_milli,
            value_minor,
        ));
        let _ = (
            id,
            company_id,
            warehouse_id,
            movement_date,
            source_id,
            source_number,
            now,
        );
        Box::pin(async move { Ok(()) })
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
    journals: Vec<PosJournalRequest>,
    captured: Vec<PosSaleMoneyRequest>,
    reversals_captured: Vec<(PosSaleMoneyRequest, String, String, String)>,
}

impl erpx_pos_server::public::commands::PosFinancePort for FakeFinance {
    fn open_period<'a>(&'a mut self, _: &'a CompanyId, date: &'a str) -> PosFuture<'a, ()> {
        self.opened_periods.push(date.to_owned());
        Box::pin(async move { Ok(()) })
    }
    fn post_journal<'a>(
        &'a mut self,
        request: &'a PosJournalRequest,
    ) -> PosFuture<'a, Option<String>> {
        self.journals.push(request.clone());
        Box::pin(async move { Ok(Some("journal-1".into())) })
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
    fn record_invoice<'a>(&'a mut self, _: &'a PosInvoiceRequest) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
    fn bank_transaction<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<erpx_pos_server::public::commands::PosBankTransaction>> {
        Box::pin(async move { unused() })
    }
    fn attach_bank_payment<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
    fn record_refund_payment<'a>(
        &'a mut self,
        _: &'a PosRefundPaymentRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
    fn capture_sale_money<'a>(&'a mut self, request: &'a PosSaleMoneyRequest) -> PosFuture<'a, ()> {
        self.captured.push(request.clone());
        Box::pin(async move { Ok(()) })
    }
    fn capture_reversal_money<'a>(
        &'a mut self,
        request: &'a PosSaleMoneyRequest,
        original_source_type: &'a str,
        original_source_id: &'a str,
        original_amount_kind: &'a str,
    ) -> PosFuture<'a, ()> {
        self.reversals_captured.push((
            request.clone(),
            original_source_type.to_owned(),
            original_source_id.to_owned(),
            original_amount_kind.to_owned(),
        ));
        Box::pin(async move { Ok(()) })
    }
    fn allocate_invoice<'a>(&'a mut self, _: &'a PosInvoiceAllocationRequest) -> PosFuture<'a, ()> {
        Box::pin(async move { unused() })
    }
}

#[derive(Default)]
struct FakeInventory {
    consumed: Vec<PosConsumptionPart>,
    returned: Vec<PosReturnPart>,
}

impl PosInventoryPort for FakeInventory {
    fn require_consumption_date<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a [PosConsumptionPart],
        _: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
    fn queue_consumption<'a>(&'a mut self, parts: &'a [PosConsumptionPart]) -> PosFuture<'a, i64> {
        self.consumed.extend(parts.iter().cloned());
        let total: i64 = parts.iter().map(|part| part.expected_value_minor).sum();
        Box::pin(async move { Ok(total) })
    }
    fn queue_return<'a>(&'a mut self, parts: &'a [PosReturnPart]) -> PosFuture<'a, ()> {
        self.returned.extend(parts.iter().cloned());
        Box::pin(async move { Ok(()) })
    }
}

#[derive(Default)]
struct FakeHospitality {
    hotel_open: bool,
    property: Option<PosPmsPropertyFacts>,
    source: Option<PosPmsSourceFacts>,
    applied: Vec<PosRoomChargeApplyRequest>,
    apply_entry: String,
    reversed: Vec<PosRoomChargeReverseRequest>,
    reverse_result: Option<PosRoomChargeReverseResult>,
}

impl PosHospitalityPort for FakeHospitality {
    fn hotel_day_open<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        let open = self.hotel_open;
        Box::pin(async move { Ok(open) })
    }
    fn room_charge_exists<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move { unused() })
    }
    fn pms_property<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosPmsPropertyFacts>> {
        let row = self.property.clone();
        Box::pin(async move { Ok(row) })
    }
    fn pms_source_property<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosPmsSourceFacts>> {
        let row = self.source.clone();
        Box::pin(async move { Ok(row) })
    }
    fn apply_room_charge<'a>(
        &'a mut self,
        _: &'a PosActor,
        request: &'a PosRoomChargeApplyRequest,
    ) -> PosFuture<'a, PosRoomChargeApplyResult> {
        self.applied.push(request.clone());
        let entry_id = self.apply_entry.clone();
        Box::pin(async move {
            Ok(PosRoomChargeApplyResult {
                entry_id,
                property_version: 6,
            })
        })
    }
    fn reverse_room_charge<'a>(
        &'a mut self,
        _: &'a PosActor,
        request: &'a PosRoomChargeReverseRequest,
    ) -> PosFuture<'a, PosRoomChargeReverseResult> {
        self.reversed.push(request.clone());
        let result = self.reverse_result.clone();
        Box::pin(async move {
            result.ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "TEST_UNUSED",
                    "No reverse scenario.",
                )
            })
        })
    }
}

struct FakeOrganization;
impl PosOrganizationPort for FakeOrganization {
    fn issuer_name<'a>(&'a mut self, _: &'a CompanyId) -> PosFuture<'a, String> {
        Box::pin(async move { unused() })
    }
}

fn actor(user: &str, permissions: &[&str]) -> PosActor {
    PosActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h004").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: RecordId::new("branch").ok(),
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
    inventory: &mut FakeInventory,
    hospitality: &mut FakeHospitality,
    stock: Option<&[PosStockRow]>,
    command: &PosCommand,
) -> Result<erpx_pos_server::public::commands::PosResult, BusinessError> {
    execute_pos_command(
        actor,
        command,
        repo,
        None,
        stock,
        finance,
        inventory,
        hospitality,
        &mut FakeOrganization,
        NOW,
    )
    .await
}

fn request_command(restock: serde_json::Value) -> PosCommand {
    command(
        PosOperation::RoomChargeReversalRequest,
        serde_json::json!({
            "id": "sale-1", "expectedVersion": 2, "propertyId": "property-1",
            "expectedPropertyVersion": 5, "reason": "guest disputed the charge",
            "restockLineIds": restock
        }),
    )
}

fn review_command(operation: PosOperation, expected_version: i64) -> PosCommand {
    command(
        operation,
        serde_json::json!({
            "id": "req-1", "expectedVersion": expected_version,
            "reason": "checked the bill and stay"
        }),
    )
}

fn charge_command() -> PosCommand {
    command(
        PosOperation::SaleChargeToRoom,
        serde_json::json!({
            "id": "sale-1", "expectedVersion": 2, "propertyId": "property-1",
            "stayId": "stay-1", "expectedPropertyVersion": 5
        }),
    )
}

fn hospitality_ready() -> FakeHospitality {
    FakeHospitality {
        hotel_open: true,
        property: Some(property_facts()),
        source: Some(PosPmsSourceFacts {
            property_id: "property-1".into(),
        }),
        apply_entry: "guest-entry-1".into(),
        reverse_result: Some(PosRoomChargeReverseResult {
            entry_id: "guest-entry-1".into(),
            reversal_entry_id: "guest-entry-2".into(),
            business_date: "2026-12-14".into(),
        }),
        ..Default::default()
    }
}

fn charge_repo(state: &str) -> FakeRepo {
    FakeRepo {
        sale_row: Some(sale_row(state)),
        settings_row: Some(scenario_settings()),
        register_row: Some(register_row(Some("property-1"))),
        shift_row: Some(shift_row()),
        sale_lines_short: vec![PosLine {
            id: "line-1".into(),
            sale_id: "sale-1".into(),
            quantity_milli: 2_000,
            subtotal_minor: 10_000,
            tax_minor: 700,
            returned_milli: 0,
            price_minor: 5_000,
        }],
        gross: 10_700,
        ..base_repo()
    }
}

#[test]
fn domain_parses_room_charge_ops_and_rejects_bad_shapes() {
    for (raw, operation) in [
        (
            "room_charge_reversal.request",
            PosOperation::RoomChargeReversalRequest,
        ),
        (
            "room_charge_reversal.approve_pos",
            PosOperation::RoomChargeReversalApprovePos,
        ),
        (
            "room_charge_reversal.reject_pos",
            PosOperation::RoomChargeReversalRejectPos,
        ),
        (
            "room_charge_reversal.approve_pms",
            PosOperation::RoomChargeReversalApprovePms,
        ),
        (
            "room_charge_reversal.reject_pms",
            PosOperation::RoomChargeReversalRejectPms,
        ),
        ("sale.charge_to_room", PosOperation::SaleChargeToRoom),
        (
            "sale.reverse_room_charge",
            PosOperation::SaleReverseRoomCharge,
        ),
    ] {
        assert_eq!(PosOperation::parse(raw), Some(operation));
        assert_eq!(operation.as_str(), raw);
    }
    let defaulted = PosCommand::parse(
        PosOperation::RoomChargeReversalRequest,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "sale-1", "expectedVersion": 2, "propertyId": "property-1",
            "expectedPropertyVersion": 5, "reason": "guest disputed the charge"
        }),
    )
    .unwrap();
    match defaulted.input {
        PosCommandInput::RoomChargeReversalRequest(input) => {
            assert!(input.restock_line_ids.is_empty());
        }
        _ => panic!("expected reversal request input"),
    }
    let zero_property_version = PosCommand::parse(
        PosOperation::SaleChargeToRoom,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "sale-1", "expectedVersion": 2, "propertyId": "property-1",
            "stayId": "stay-1", "expectedPropertyVersion": 0
        }),
    )
    .unwrap_err();
    assert_eq!(zero_property_version.code, "POS_VERSION_CONFLICT");
    let extra_field = PosCommand::parse(
        PosOperation::RoomChargeReversalApprovePos,
        CommandKey::new(KEY).unwrap(),
        &serde_json::json!({
            "id": "req-1", "expectedVersion": 1,
            "reason": "checked the bill and stay", "propertyId": "property-1"
        }),
    )
    .unwrap_err();
    assert_eq!(extra_field.code, "POS_COMMAND_INVALID");
}

#[tokio::test]
async fn request_inserts_reversal_request_and_acknowledges() {
    let actor = actor("cashier", &["pos.sell"]);
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        lines_facts: line_facts(),
        ..base_repo()
    };
    let mut finance = FakeFinance::default();
    let mut inventory = FakeInventory::default();
    let mut hospitality = hospitality_ready();
    let cmd = request_command(serde_json::json!(["line-1"]));
    let result = run(
        &actor,
        &mut repo,
        &mut finance,
        &mut inventory,
        &mut hospitality,
        None,
        &cmd,
    )
    .await
    .unwrap();
    assert_eq!(result.id, "00000000-0000-4000-8000-000000000001");
    assert_eq!(result.version, Some(1));
    let wire = result.to_wire();
    assert_eq!(wire["saleId"], "sale-1");
    assert_eq!(wire["state"], "requested");
    assert_eq!(repo.inserted_requests.len(), 1);
    let inserted = &repo.inserted_requests[0];
    assert_eq!(inserted.sale_id, "sale-1");
    assert_eq!(inserted.amount_minor, 10_700);
    assert_eq!(inserted.state, "requested");
    assert_eq!(inserted.restock_line_ids_json, "[\"line-1\"]");
    // Idempotent replay returns the stored result without a second insert.
    let replay = run(
        &actor,
        &mut repo,
        &mut finance,
        &mut inventory,
        &mut hospitality,
        None,
        &cmd,
    )
    .await
    .unwrap();
    assert_eq!(replay.id, result.id);
    assert_eq!(repo.inserted_requests.len(), 1);
}

#[tokio::test]
async fn request_rejects_stale_property_pending_and_bad_restock() {
    let actor = actor("cashier", &["pos.sell"]);
    // Stale hotel property version.
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        lines_facts: line_facts(),
        ..base_repo()
    };
    let mut hospitality = hospitality_ready();
    hospitality.property = Some(PosPmsPropertyFacts {
        version: 4,
        ..property_facts()
    });
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality,
        None,
        &request_command(serde_json::json!([])),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "PMS_VERSION_CONFLICT");
    assert!(repo.inserted_requests.is_empty());
    // A request is already pending.
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        lines_facts: line_facts(),
        pending: true,
        ..base_repo()
    };
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality_ready(),
        None,
        &request_command(serde_json::json!([])),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_REVERSAL_PENDING");
    assert!(repo.inserted_requests.is_empty());
    // Restock names a line that is not a delivered stock line.
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        lines_facts: line_facts(),
        ..base_repo()
    };
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality_ready(),
        None,
        &request_command(serde_json::json!(["line-9"])),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_RETURN_NOT_STOCK");
    assert!(repo.inserted_requests.is_empty());
}

#[tokio::test]
async fn approve_pos_advances_stage_and_requester_cannot_review() {
    let manager = actor("manager", &["pos.approve"]);
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        settings_row: Some(scenario_settings()),
        register_row: Some(register_row(Some("property-1"))),
        request_row: Some(request_facts("requested", 1)),
        ..base_repo()
    };
    let result = run(
        &manager,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality_ready(),
        None,
        &review_command(PosOperation::RoomChargeReversalApprovePos, 1),
    )
    .await
    .unwrap();
    assert_eq!(result.version, Some(2));
    assert_eq!(result.to_wire()["state"], "pos_approved");
    assert_eq!(
        repo.reviews,
        vec![("req-1".into(), "pos_approved".into(), "manager".into())]
    );
    // The requester cannot also be the POS reviewer.
    let requester = actor("requester", &["pos.approve"]);
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        request_row: Some(request_facts("requested", 1)),
        ..base_repo()
    };
    let error = run(
        &requester,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality_ready(),
        None,
        &review_command(PosOperation::RoomChargeReversalApprovePos, 1),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_INDEPENDENT_REVIEW");
    assert!(repo.reviews.is_empty());
}

#[tokio::test]
async fn reject_pms_before_pos_stage_fails_stage_gate() {
    let actor = actor("manager", &["pms.approve"]);
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        request_row: Some(request_facts("requested", 1)),
        ..base_repo()
    };
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality_ready(),
        None,
        &review_command(PosOperation::RoomChargeReversalRejectPms, 1),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_REVERSAL_STAGE");
    assert!(repo.reviews.is_empty());
}

#[tokio::test]
async fn approve_pms_reverses_charge_restocks_and_posts() {
    let actor = actor("pms-manager", &["pms.approve"]);
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        settings_row: Some(scenario_settings()),
        register_row: Some(register_row(Some("property-1"))),
        request_row: Some(request_facts("pos_approved", 2)),
        lines_facts: line_facts(),
        ..base_repo()
    };
    let mut finance = FakeFinance::default();
    let mut inventory = FakeInventory::default();
    let mut hospitality = hospitality_ready();
    let result = run(
        &actor,
        &mut repo,
        &mut finance,
        &mut inventory,
        &mut hospitality,
        None,
        &review_command(PosOperation::RoomChargeReversalApprovePms, 2),
    )
    .await
    .unwrap();
    assert_eq!(result.id, "req-1");
    assert_eq!(result.version, None);
    let wire = result.to_wire();
    assert_eq!(wire["state"], "room_charge_reversed");
    assert_eq!(wire["saleId"], "sale-1");
    assert_eq!(wire["reversalEntryId"], "guest-entry-2");
    assert_eq!(wire["restoredCostMinor"], 400);
    assert_eq!(wire["wastedCostMinor"], 300);
    assert_eq!(hospitality.reversed.len(), 1);
    assert_eq!(hospitality.reversed[0].reason, "guest disputed the charge");
    assert_eq!(hospitality.reversed[0].total, 10_700);
    assert_eq!(inventory.returned.len(), 1);
    assert_eq!(inventory.returned[0].expected_value_minor, 400);
    assert_eq!(finance.journals.len(), 1);
    assert_eq!(finance.journals[0].source_key, "room-reversal:sale-1");
    let debits: Vec<i64> = finance.journals[0]
        .lines
        .iter()
        .map(|line| line.debit)
        .collect();
    assert_eq!(debits, vec![400, 0, 300, 0]);
    assert_eq!(
        repo.inserted_reversals,
        vec![(
            "sale-1".into(),
            "property-1".into(),
            "guest-entry-1".into(),
            "guest-entry-2".into(),
            400,
            300
        )]
    );
    assert_eq!(finance.reversals_captured.len(), 1);
    assert_eq!(finance.reversals_captured[0].1, "pos_sale");
    assert_eq!(repo.touched, vec!["sale-1".to_string()]);
    assert_eq!(
        repo.reviews,
        vec![("req-1".into(), "approved".into(), "pms-manager".into())]
    );
}

#[tokio::test]
async fn approve_pms_rejects_stale_sale_without_writes() {
    let actor = actor("pms-manager", &["pms.approve"]);
    let mut sale = sale_row("completed");
    sale.version = 3;
    let mut repo = FakeRepo {
        sale_row: Some(sale),
        settings_row: Some(scenario_settings()),
        register_row: Some(register_row(Some("property-1"))),
        request_row: Some(request_facts("pos_approved", 2)),
        lines_facts: line_facts(),
        ..base_repo()
    };
    let mut hospitality = hospitality_ready();
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality,
        None,
        &review_command(PosOperation::RoomChargeReversalApprovePms, 2),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_REVERSAL_STALE");
    assert!(hospitality.reversed.is_empty());
    assert!(repo.reviews.is_empty());
    assert!(repo.inserted_reversals.is_empty());
}

#[tokio::test]
async fn charge_to_room_applies_guest_charge_and_completes_sale() {
    let actor = actor("cashier", &["pos.sell"]);
    let mut repo = charge_repo("open");
    repo.fulfillments_stock = vec![PosFulfillmentStock {
        id: "ff-1".into(),
        warehouse_id: "wh-1".into(),
        product_id: "prod-1".into(),
        quantity_milli: 2_000,
        kind: "stock".into(),
        recipe_json: "[]".into(),
        state: "delivered".into(),
        reserved: false,
    }];
    let mut finance = FakeFinance::default();
    let mut hospitality = hospitality_ready();
    let result = run(
        &actor,
        &mut repo,
        &mut finance,
        &mut FakeInventory::default(),
        &mut hospitality,
        None,
        &charge_command(),
    )
    .await
    .unwrap();
    assert_eq!(result.id, "sale-1");
    assert_eq!(result.version, None);
    let wire = result.to_wire();
    assert_eq!(wire["tender"], "room_charge");
    assert_eq!(wire["guestAccountEntryId"], "guest-entry-1");
    assert_eq!(wire["stayId"], "stay-1");
    assert_eq!(hospitality.applied.len(), 1);
    assert_eq!(hospitality.applied[0].description, "Restaurant bill BILL-1");
    assert_eq!(hospitality.applied[0].net, 10_000);
    assert_eq!(hospitality.applied[0].total, 10_700);
    assert_eq!(repo.completed_charge, vec!["sale-1".to_string()]);
    assert_eq!(finance.captured.len(), 1);
    assert_eq!(finance.captured[0].amount_units, 10_700);
}

#[tokio::test]
async fn charge_to_room_rejects_register_mismatch_payment_and_recipe() {
    let actor = actor("cashier", &["pos.sell"]);
    // Register is not linked to the requested hotel property.
    let mut repo = charge_repo("open");
    repo.register_row = Some(register_row(None));
    let mut hospitality = hospitality_ready();
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality,
        None,
        &charge_command(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_ROOM_CHARGE_REGISTER");
    assert!(hospitality.applied.is_empty());
    // The bill already carries a payment row.
    let mut repo = charge_repo("open");
    repo.any_payment = true;
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality_ready(),
        None,
        &charge_command(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_PAYMENT_STARTED");
    // A kitchen item still has to be delivered first.
    let mut repo = charge_repo("open");
    repo.fulfillments_stock = vec![PosFulfillmentStock {
        id: "ff-1".into(),
        warehouse_id: "wh-1".into(),
        product_id: "prod-1".into(),
        quantity_milli: 1_000,
        kind: "recipe".into(),
        recipe_json: "[]".into(),
        state: "ready".into(),
        reserved: false,
    }];
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality_ready(),
        None,
        &charge_command(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_SEND_KITCHEN");
    // Hotel and restaurant business dates differ.
    let mut repo = charge_repo("open");
    let mut hospitality = hospitality_ready();
    hospitality.property = Some(PosPmsPropertyFacts {
        business_date: "2026-12-13".into(),
        ..property_facts()
    });
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality,
        None,
        &charge_command(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_BUSINESS_DATE");
}

#[tokio::test]
async fn charge_to_room_consumes_undelivered_stock_before_applying() {
    let actor = actor("cashier", &["pos.sell"]);
    let mut repo = charge_repo("open");
    repo.fulfillments_stock = vec![PosFulfillmentStock {
        id: "ff-1".into(),
        warehouse_id: "wh-1".into(),
        product_id: "prod-1".into(),
        quantity_milli: 1_000,
        kind: "stock".into(),
        recipe_json: r#"[{"productId":"prod-1","quantityMilli":2000}]"#.into(),
        state: "draft".into(),
        reserved: false,
    }];
    let stock = vec![PosStockRow {
        warehouse_id: "wh-1".into(),
        product_id: "prod-1".into(),
        quantity_milli: 5_000,
        reserved_milli: 0,
        value_minor: 1_000,
    }];
    let mut finance = FakeFinance::default();
    let mut inventory = FakeInventory::default();
    let mut hospitality = hospitality_ready();
    run(
        &actor,
        &mut repo,
        &mut finance,
        &mut inventory,
        &mut hospitality,
        Some(&stock),
        &charge_command(),
    )
    .await
    .unwrap();
    assert_eq!(inventory.consumed.len(), 1);
    assert_eq!(inventory.consumed[0].quantity_milli, 2_000);
    assert_eq!(inventory.consumed[0].expected_value_minor, 400);
    assert_eq!(repo.delivered_marks, vec![("ff-1".to_string(), 400)]);
    assert_eq!(finance.journals.len(), 1);
    assert_eq!(finance.journals[0].source_key, "consume:ff-1");
    assert_eq!(hospitality.applied.len(), 1);
}

#[tokio::test]
async fn direct_reverse_room_charge_requires_reviewed_workflow() {
    let actor = actor("manager", &["finance.approve"]);
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        ..base_repo()
    };
    let mut hospitality = hospitality_ready();
    let cmd = command(
        PosOperation::SaleReverseRoomCharge,
        serde_json::json!({
            "id": "sale-1", "expectedVersion": 2, "propertyId": "property-1",
            "expectedPropertyVersion": 5, "reason": "guest disputed the charge",
            "restockLineIds": []
        }),
    );
    let error = run(
        &actor,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality,
        None,
        &cmd,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_REVERSAL_WORKFLOW_REQUIRED");
    assert!(hospitality.reversed.is_empty());
}

#[tokio::test]
async fn room_charge_permission_gates() {
    // Request needs pos.sell (pos.approve alone is not enough).
    let approver = actor("manager", &["pos.approve"]);
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        ..base_repo()
    };
    let error = run(
        &approver,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality_ready(),
        None,
        &request_command(serde_json::json!([])),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_PERMISSION_REQUIRED");
    // PMS review needs pms.approve.
    let mut repo = FakeRepo {
        sale_row: Some(sale_row("completed")),
        request_row: Some(request_facts("pos_approved", 2)),
        ..base_repo()
    };
    let error = run(
        &approver,
        &mut repo,
        &mut FakeFinance::default(),
        &mut FakeInventory::default(),
        &mut hospitality_ready(),
        None,
        &review_command(PosOperation::RoomChargeReversalApprovePms, 2),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_PERMISSION_REQUIRED");
    assert!(repo.reviews.is_empty());
}
