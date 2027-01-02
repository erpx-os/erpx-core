//! Native POS register-session, bill, void and refund command ordering.
#![allow(clippy::field_reassign_with_default)]
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, FailureKind, HoldingId, RecordId,
    TimestampMillis, UserId,
};
use erpx_pos_server::public::commands::{
    CashApproveInput, PosActor, PosBankTransaction, PosCashMovement, PosCommand,
    PosCommandRepository, PosConsumptionPart, PosFinancePort, PosFulfillment, PosFulfillmentInsert,
    PosFulfillmentReservation, PosFulfillmentReturnFacts, PosFulfillmentSplitFacts,
    PosFulfillmentStock, PosFuture, PosHospitalityPort, PosInventoryPort,
    PosInvoiceAllocationRequest, PosInvoiceRequest, PosJournalRequest, PosKitchenFulfillment,
    PosLine, PosLineDetail, PosLineDiscountRow, PosLineInsert, PosLineSplitRow, PosOperation,
    PosOrganizationPort, PosPayment, PosPaymentInsert, PosPaymentRefundRow, PosReceipt,
    PosReceiptRequest, PosRefund, PosRefundDetail, PosRefundLineRow, PosRefundPaymentRequest,
    PosRegister, PosResult, PosReturnPart, PosSale, PosSaleMoneyRequest, PosSettings,
    PosSettledPayment, PosShift, PosStockRow, execute_pos_command,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

fn actor() -> PosActor {
    PosActor {
        user_id: UserId::new("manager").unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: RecordId::new("branch").ok(),
        department_id: None,
        assignment_id: AssignmentId::new("assignment").unwrap(),
        permissions: vec![
            "pos.sell".into(),
            "pos.approve".into(),
            "finance.approve".into(),
        ],
        modules: vec!["pos".into()],
        expires_at: NOW.get() + 60_000,
    }
}
fn settings() -> PosSettings {
    PosSettings {
        catalogue_schedules_json:"{}".into(),
        enabled: true,
        currency: "THB".into(),
        cashier_discount_bps: 0,
        accounts_json:
            r#"{"chartId":"chart","cash":"cash","cashTransfer":"transfer","cashDifference":"difference","edc":"edc","receivable":"receivable","advance":"advance","revenue":"revenue","outputTax":"outputTax","cogs":"cogs","inventory":"inventory"}"#
                .into(),
        accounting_approved_by: Some("finance".into()),
        accounting_prepared_by: Some("accountant".into()),
        version: 1,
    }
}
fn register() -> PosRegister {
    PosRegister {
        id: "register".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        warehouse_id: "warehouse".into(),
        name: "Register".into(),
        mode: "retail".into(),
        active: true,
        property_id: None,
    }
}
fn shift(state: &str, version: i64) -> PosShift {
    PosShift {
        id: "shift".into(),
        register_id: "register".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        business_date: "2026-11-06".into(),
        opened_by: "cashier".into(),
        opening_minor: 100_000,
        state: state.into(),
        counted_minor: None,
        expected_minor: None,
        variance_minor: None,
        closed_by: None,
        version,
    }
}
fn sale(state: &str, version: i64) -> PosSale {
    PosSale {
        id: "sale".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        register_id: "register".into(),
        shift_id: "shift".into(),
        number: "POS-1".into(),
        party_id: None,
        issuer_json: "{}".into(),
        currency: "THB".into(),
        business_date: "2026-11-06".into(),
        service_mode: "retail".into(),
        state: state.into(),
        subtotal_minor: 10_000,
        tax_minor: 700,
        discount_minor: 0,
        total_minor: 10_700,
        created_by: "cashier".into(),
        version,
        accounts_json: settings().accounts_json,
        discount_approved_by: None,
        discount_requested_by: None,
        invoice_id: None,
    }
}
fn line(id: &str, quantity: i64, subtotal: i64, tax: i64) -> PosLine {
    PosLine {
        id: id.into(),
        sale_id: "sale".into(),
        quantity_milli: quantity,
        subtotal_minor: subtotal,
        tax_minor: tax,
        returned_milli: 0,
        price_minor: 10_000,
    }
}

struct Probe {
    kitchen: Option<PosKitchenFulfillment>,
    reservations: Vec<PosFulfillmentReservation>,
    kitchen_moves: Vec<PosConsumptionPart>,
    kitchen_cas: bool,
    calls: Vec<&'static str>,
    hash: String,
    receipt: Option<PosReceipt>,
    sale_documents: Vec<erpx_pos_server::public::commands::PosSaleDocumentRequest>,
    settings: Option<PosSettings>,
    register: Option<PosRegister>,
    shift: Option<PosShift>,
    open_exists: bool,
    day: bool,
    open_sales: bool,
    unapproved: bool,
    cash_sales: i64,
    cash_refunds: i64,
    approved: i64,
    close: bool,
    movement: Option<PosCashMovement>,
    approve: bool,
    bump: bool,
    review: bool,
    sale: Option<PosSale>,
    lines: Vec<PosLine>,
    paid_total: i64,
    stock_fulfillments: Vec<PosFulfillmentStock>,
    stock_move_dates: Vec<String>,
    payment_started: bool,
    set_state: bool,
    fulfillments: Vec<PosFulfillment>,
    shared: bool,
    cancel_sale: bool,
    table: bool,
    prepared: bool,
    refund: Option<PosRefund>,
    reject: bool,
    receipt_insert: bool,
    postings: Vec<String>,
    audits: usize,
    aliases: Vec<(String, String)>,
    save_settings: bool,
    approve_accounting: bool,
    table_name: bool,
    insert_table: bool,
    approve_discount: bool,
}
impl Default for Probe {
    fn default() -> Self {
        Self {
            kitchen: None,
            reservations: Vec::new(),
            kitchen_moves: Vec::new(),
            kitchen_cas: true,
            hash: "a".repeat(64),
            settings: Some(settings()),
            register: Some(register()),
            shift: Some(shift("open", 1)),
            day: true,
            close: true,
            approve: true,
            bump: true,
            review: true,
            sale: Some(sale("open", 1)),
            lines: vec![line("line", 2_000, 10_000, 700)],
            paid_total: 0,
            stock_fulfillments: Vec::new(),
            stock_move_dates: Vec::new(),
            set_state: true,
            cancel_sale: true,
            table: true,
            receipt_insert: true,
            calls: Vec::new(),
            receipt: None,
            sale_documents: Vec::new(),
            open_exists: false,
            open_sales: false,
            unapproved: false,
            cash_sales: 0,
            cash_refunds: 0,
            approved: 0,
            movement: None,
            payment_started: false,
            fulfillments: Vec::new(),
            shared: false,
            prepared: false,
            refund: None,
            reject: true,
            postings: Vec::new(),
            audits: 0,
            aliases: Vec::new(),
            save_settings: true,
            approve_accounting: true,
            table_name: false,
            insert_table: true,
            approve_discount: true,
        }
    }
}
impl PosCommandRepository for Probe {
    type Error = BusinessError;
    fn kitchen_fulfillment<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosKitchenFulfillment>> {
        self.calls.push("kitchen-read");
        Box::pin(async move { Ok(self.kitchen.clone()) })
    }
    fn fulfillment_reservations<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Vec<PosFulfillmentReservation>> {
        Box::pin(async move { Ok(self.reservations.clone()) })
    }
    fn transition_kitchen<'a>(
        &'a mut self,
        _: &'a PosKitchenFulfillment,
        state: &'a str,
        cost: i64,
        reserved: bool,
    ) -> PosFuture<'a, bool> {
        self.calls.push("kitchen-cas");
        Box::pin(async move {
            if self.kitchen_cas {
                let f = self.kitchen.as_mut().unwrap();
                f.state = state.into();
                f.cost_minor = cost;
                f.reserved = reserved;
                f.version += 1;
            }
            Ok(self.kitchen_cas)
        })
    }
    fn insert_kitchen_stock_move<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a PosKitchenFulfillment,
        part: &'a PosConsumptionPart,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.kitchen_moves.push(part.clone());
        Box::pin(async { Ok(()) })
    }
    fn digest<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, String> {
        self.calls.push("digest");
        Box::pin(async move { Ok(self.hash.clone()) })
    }
    fn receipt<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, Option<PosReceipt>> {
        self.calls.push("receipt");
        Box::pin(async move { Ok(self.receipt.clone()) })
    }
    fn insert_receipt<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        self.calls.push("receipt-insert");
        Box::pin(async move { Ok(self.receipt_insert) })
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
        self.calls.push("audit");
        self.audits += 1;
        Box::pin(async { Ok(()) })
    }
    fn new_id(&mut self) -> PosFuture<'_, String> {
        self.calls.push("new-id");
        Box::pin(async { Ok(ID.into()) })
    }
    fn business_date<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: TimestampMillis,
    ) -> PosFuture<'a, String> {
        self.calls.push("business-date");
        Box::pin(async { Ok("2026-11-06".into()) })
    }
    fn same_person<'a>(
        &'a mut self,
        _: &'a CompanyId,
        left: &'a str,
        right: &'a str,
    ) -> PosFuture<'a, bool> {
        self.calls.push("same-person");
        let same = left == right
            || self
                .aliases
                .iter()
                .any(|(a, b)| (a == left && b == right) || (a == right && b == left));
        Box::pin(async move { Ok(same) })
    }
    fn queue_sale_document<'a>(
        &'a mut self,
        request: &'a erpx_pos_server::public::commands::PosSaleDocumentRequest,
    ) -> PosFuture<'a, ()> {
        self.sale_documents.push(request.clone());
        Box::pin(async { Ok(()) })
    }
    fn settings<'a>(&'a mut self, _: &'a CompanyId) -> PosFuture<'a, Option<PosSettings>> {
        self.calls.push("settings");
        Box::pin(async move { Ok(self.settings.clone()) })
    }
    fn save_operational_settings<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: i64,
        _: bool,
        _: i64,
    ) -> PosFuture<'a, bool> {
        self.calls.push("save-settings");
        Box::pin(async move { Ok(self.save_settings) })
    }
    fn approve_accounting<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: i64,
    ) -> PosFuture<'a, bool> {
        self.calls.push("approve-accounting");
        Box::pin(async move { Ok(self.approve_accounting) })
    }
    fn table_name_exists<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, bool> {
        self.calls.push("table-name");
        Box::pin(async move { Ok(self.table_name) })
    }
    fn insert_table<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: i64,
    ) -> PosFuture<'a, ()> {
        self.calls.push("insert-table");
        let ok = self.insert_table;
        Box::pin(async move {
            if ok {
                Ok(())
            } else {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "POS_SOURCE_INVALID",
                    "table",
                ))
            }
        })
    }
    fn approve_discount<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        self.calls.push("approve-discount");
        Box::pin(async move { Ok(self.approve_discount) })
    }
    fn register<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosRegister>> {
        self.calls.push("register");
        Box::pin(async move { Ok(self.register.clone()) })
    }
    fn shift<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, Option<PosShift>> {
        self.calls.push("shift");
        Box::pin(async move { Ok(self.shift.clone()) })
    }
    fn shift_open_exists<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        self.calls.push("shift-open");
        Box::pin(async move { Ok(self.open_exists) })
    }
    fn day_writable<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        self.calls.push("day");
        Box::pin(async move { Ok(self.day) })
    }
    fn insert_shift<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a PosRegister,
        _: &'a PosActor,
        _: i64,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.calls.push("insert-shift");
        Box::pin(async { Ok(()) })
    }
    fn open_sales<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        self.calls.push("open-sales");
        Box::pin(async move { Ok(self.open_sales) })
    }
    fn unapproved_cash<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        self.calls.push("unapproved");
        Box::pin(async move { Ok(self.unapproved) })
    }
    fn cash_sales<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, i64> {
        self.calls.push("cash-sales");
        Box::pin(async move { Ok(self.cash_sales) })
    }
    fn cash_refunds<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, i64> {
        self.calls.push("cash-refunds");
        Box::pin(async move { Ok(self.cash_refunds) })
    }
    fn approved_movements<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, i64> {
        self.calls.push("approved-movements");
        Box::pin(async move { Ok(self.approved) })
    }
    fn close_shift<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
        _: Option<&'a str>,
        _: &'a PosActor,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        self.calls.push("close-shift");
        Box::pin(async move { Ok(self.close) })
    }
    fn cash_movement<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosCashMovement>> {
        self.calls.push("movement");
        Box::pin(async move { Ok(self.movement.clone()) })
    }
    fn approve_cash<'a>(&'a mut self, _: &'a str, _: i64, _: &'a PosActor) -> PosFuture<'a, bool> {
        self.calls.push("approve-cash");
        Box::pin(async move { Ok(self.approve) })
    }
    fn bump_shift<'a>(&'a mut self, _: &'a str, _: i64) -> PosFuture<'a, bool> {
        self.calls.push("bump-shift");
        Box::pin(async move { Ok(self.bump) })
    }
    fn review_shift<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: &'a PosActor,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        self.calls.push("review-shift");
        Box::pin(async move { Ok(self.review) })
    }
    fn insert_posting<'a>(
        &'a mut self,
        key: &'a str,
        _: &'a CompanyId,
        journal: &'a str,
    ) -> PosFuture<'a, ()> {
        self.calls.push("posting");
        self.postings.push(format!("{key}:{journal}"));
        Box::pin(async { Ok(()) })
    }
    fn sale<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, Option<PosSale>> {
        self.calls.push("sale");
        Box::pin(async move { Ok(self.sale.clone()) })
    }
    fn sale_lines<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, Vec<PosLine>> {
        self.calls.push("lines");
        Box::pin(async move { Ok(self.lines.clone()) })
    }
    fn payment_started<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        self.calls.push("payment-started");
        Box::pin(async move { Ok(self.payment_started) })
    }
    fn set_sale_state<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        self.calls.push("set-state");
        Box::pin(async move { Ok(self.set_state) })
    }
    fn sale_fulfillments<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, Vec<PosFulfillment>> {
        self.calls.push("fulfillments");
        Box::pin(async move { Ok(self.fulfillments.clone()) })
    }
    fn fulfillment_shared<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, bool> {
        self.calls.push("shared");
        Box::pin(async move { Ok(self.shared) })
    }
    fn cancel_fulfillment<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, ()> {
        self.calls.push("cancel-fulfillment");
        Box::pin(async { Ok(()) })
    }
    fn cancel_sale<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        self.calls.push("cancel-sale");
        Box::pin(async move { Ok(self.cancel_sale) })
    }
    fn table_exists<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, bool> {
        self.calls.push("table");
        Box::pin(async move { Ok(self.table) })
    }
    fn insert_sale<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a PosShift,
        _: &'a PosRegister,
        _: &'a PosSettings,
        _: &'a erpx_pos_server::public::commands::SaleCreateInput,
        _: &'a str,
        _: &'a str,
        _: &'a PosActor,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.calls.push("insert-sale");
        Box::pin(async { Ok(()) })
    }
    fn prepared_day_close<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        self.calls.push("prepared-day");
        Box::pin(async move { Ok(self.prepared) })
    }
    fn insert_refund<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a PosSale,
        _: &'a erpx_pos_server::public::commands::RefundRequestInput,
        _: &'a str,
        _: &'a str,
        _: i64,
        _: i64,
        _: &'a str,
        _: &'a PosActor,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.calls.push("insert-refund");
        Box::pin(async { Ok(()) })
    }
    fn refund<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, Option<PosRefund>> {
        self.calls.push("refund");
        Box::pin(async move { Ok(self.refund.clone()) })
    }
    fn reject_refund<'a>(&'a mut self, _: &'a str, _: i64, _: &'a PosActor) -> PosFuture<'a, bool> {
        self.calls.push("reject-refund");
        Box::pin(async move { Ok(self.reject) })
    }
    fn sale_open_refunds<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Vec<PosRefundDetail>> {
        self.calls.push("open-refunds");
        Box::pin(async { Ok(Vec::new()) })
    }

    fn refund_detail<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosRefundDetail>> {
        Box::pin(async { Ok(None) })
    }
    fn sale_succeeded_payments<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Vec<PosPaymentRefundRow>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn sale_settled_payments<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Vec<PosSettledPayment>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn refund_line<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosRefundLineRow>> {
        Box::pin(async { Ok(None) })
    }
    fn fulfillment_return_facts<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosFulfillmentReturnFacts>> {
        Box::pin(async { Ok(None) })
    }
    fn update_line_return<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    #[allow(clippy::too_many_arguments)]
    fn insert_stock_return<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: i64,
        _: i64,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn insert_refund_payment<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: i64,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn bump_payment_refunded<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn complete_refund<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(true) })
    }
    fn company_hotel_registers<'a>(&'a mut self, _: &'a CompanyId) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }
    fn payment<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosPayment>> {
        Box::pin(async { Ok(None) })
    }
    fn cancel_payment<'a>(&'a mut self, _: &'a str, _: TimestampMillis) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn reopen_sale<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(true) })
    }
    fn sale_paid_total<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, i64> {
        Box::pin(async move { Ok(self.paid_total) })
    }
    fn sale_pending_payments<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }
    fn delete_reservation<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    #[allow(clippy::too_many_arguments)]
    fn insert_stock_move<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: i64,
        _: i64,
        movement_date: &'a str,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        self.stock_move_dates.push(movement_date.to_owned());
        Box::pin(async { Ok(()) })
    }
    fn mark_fulfillment_delivered<'a>(&'a mut self, _: &'a str, _: i64) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn complete_sale<'a>(&'a mut self, _: &'a str, _: TimestampMillis) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(true) })
    }
    fn attach_invoice<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn payment_reserved<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, i64> {
        Box::pin(async { Ok(0) })
    }
    fn sale_gross<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, i64> {
        Box::pin(async { Ok(0) })
    }
    fn sale_fulfillment_stock<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Vec<PosFulfillmentStock>> {
        Box::pin(async move { Ok(self.stock_fulfillments.clone()) })
    }
    fn insert_payment<'a>(&'a mut self, _: &'a PosPaymentInsert) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn settle_payment<'a>(&'a mut self, _: &'a str, _: TimestampMillis) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn attach_finance_payment<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn reserve_stock<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: i64,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn mark_fulfillment_reserved<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn bump_payment_pending<'a>(
        &'a mut self,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(true) })
    }
    fn sale_line_split<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosLineSplitRow>> {
        Box::pin(async { Ok(None) })
    }
    fn fulfillment_split<'a>(
        &'a mut self,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosFulfillmentSplitFacts>> {
        Box::pin(async { Ok(None) })
    }
    fn create_split_sale<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn move_line_to_sale<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn create_split_fulfillment<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: i64,
        _: TimestampMillis,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn reduce_fulfillment<'a>(&'a mut self, _: &'a str, _: i64) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn create_split_line<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn reduce_line<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn move_lines<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn mark_merged<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn sale_lines_discount<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, Vec<PosLineDiscountRow>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn update_line_discount<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn set_sale_party<'a>(&'a mut self, _: &'a str, _: Option<&'a str>) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn set_sale_table<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn delete_reservations<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn delete_line<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn insert_fulfillment<'a>(&'a mut self, _: &'a PosFulfillmentInsert) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn insert_line<'a>(&'a mut self, _: &'a PosLineInsert) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn refresh_sale<'a>(&'a mut self, _: &'a str, _: TimestampMillis) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(true) })
    }
    fn sale_line<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, Option<PosLineDetail>> {
        Box::pin(async { Ok(None) })
    }
    fn update_fulfillment<'a>(&'a mut self, _: &'a str, _: i64, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn update_line<'a>(
        &'a mut self,
        _: &'a str,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
        _: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Default)]
struct Finance {
    journal: Option<String>,
    requests: Vec<PosJournalRequest>,
    invoice_dates: Vec<String>,
    sale_money_dates: Vec<String>,
    branches: Vec<Option<String>>,
    party: bool,
    calls: Vec<String>,
}
impl PosFinancePort for Finance {
    fn open_period<'a>(&'a mut self, _: &'a CompanyId, date: &'a str) -> PosFuture<'a, ()> {
        self.calls.push(format!("period:{date}"));
        Box::pin(async { Ok(()) })
    }
    fn post_journal<'a>(
        &'a mut self,
        request: &'a PosJournalRequest,
    ) -> PosFuture<'a, Option<String>> {
        self.requests.push(request.clone());
        self.branches
            .push(request.branch_id.as_ref().map(|b| b.as_str().to_owned()));
        self.calls.push(format!(
            "journal:{}:{}:{}",
            request.source_key, request.lines[0].debit, request.lines[1].credit
        ));
        Box::pin(async move { Ok(self.journal.clone()) })
    }
    fn party_exists<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, bool> {
        self.calls.push("party".into());
        Box::pin(async move { Ok(self.party) })
    }
    fn record_receipt<'a>(&'a mut self, request: &'a PosReceiptRequest) -> PosFuture<'a, ()> {
        self.calls.push(format!("receipt:{}", request.amount_minor));
        Box::pin(async { Ok(()) })
    }
    fn record_invoice<'a>(&'a mut self, request: &'a PosInvoiceRequest) -> PosFuture<'a, ()> {
        self.invoice_dates.push(request.invoice_date.clone());
        self.calls.push(format!("invoice:{}", request.total_minor));
        Box::pin(async { Ok(()) })
    }
    fn bank_transaction<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosBankTransaction>> {
        Box::pin(async { Ok(None) })
    }
    fn attach_bank_payment<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn record_refund_payment<'a>(
        &'a mut self,
        request: &'a PosRefundPaymentRequest,
    ) -> PosFuture<'a, ()> {
        self.calls
            .push(format!("refund-payment:{}", request.amount_minor));
        Box::pin(async { Ok(()) })
    }
    fn capture_sale_money<'a>(&'a mut self, request: &'a PosSaleMoneyRequest) -> PosFuture<'a, ()> {
        self.sale_money_dates.push(request.transaction_date.clone());
        self.calls.push(format!(
            "sale-money:{}:{}",
            request.source_id, request.amount_units
        ));
        Box::pin(async { Ok(()) })
    }
    fn allocate_invoice<'a>(
        &'a mut self,
        request: &'a PosInvoiceAllocationRequest,
    ) -> PosFuture<'a, ()> {
        self.calls.push(format!(
            "allocate:{}:{}",
            request.invoice_id,
            request.allocations.len()
        ));
        Box::pin(async { Ok(()) })
    }
}
#[derive(Default)]
struct Inventory {
    calls: Vec<String>,
}
impl PosInventoryPort for Inventory {
    fn require_consumption_date<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a [PosConsumptionPart],
        date: &'a str,
    ) -> PosFuture<'a, ()> {
        self.calls.push(format!("date:{date}"));
        Box::pin(async { Ok(()) })
    }
    fn queue_consumption<'a>(&'a mut self, parts: &'a [PosConsumptionPart]) -> PosFuture<'a, i64> {
        self.calls.push(format!("consume:{}", parts.len()));
        Box::pin(async move { Ok(parts.iter().map(|part| part.expected_value_minor).sum()) })
    }
    fn queue_return<'a>(&'a mut self, parts: &'a [PosReturnPart]) -> PosFuture<'a, ()> {
        self.calls.push(format!("return:{}", parts.len()));
        Box::pin(async { Ok(()) })
    }
}
#[derive(Default)]
struct Hospitality {
    hotel: bool,
    room: bool,
}
impl PosHospitalityPort for Hospitality {
    fn hotel_day_open<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async move { Ok(self.hotel) })
    }
    fn room_charge_exists<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move { Ok(self.room) })
    }
}
struct Organization;
impl PosOrganizationPort for Organization {
    fn issuer_name<'a>(&'a mut self, _: &'a CompanyId) -> PosFuture<'a, String> {
        Box::pin(async { Ok("Company".into()) })
    }
}

fn command(operation: PosOperation, value: serde_json::Value) -> PosCommand {
    PosCommand::parse(
        operation,
        CommandKey::new("pos-command-0001").unwrap(),
        &value,
    )
    .unwrap()
}
fn run(
    probe: &mut Probe,
    finance: &mut Finance,
    hospitality: &mut Hospitality,
    command: &PosCommand,
) -> Result<PosResult, BusinessError> {
    sqlx::test_block_on(execute_pos_command(
        &actor(),
        command,
        probe,
        None,
        None,
        finance,
        &mut Inventory::default(),
        hospitality,
        &mut Organization,
        NOW,
    ))
}
fn company_actor() -> PosActor {
    let mut actor = actor();
    actor.branch_id = None;
    actor.permissions = vec![
        "pos.sell".into(),
        "pos.approve".into(),
        "pos.configure".into(),
        "pos.accounting.approve".into(),
    ];
    actor
}
fn configure_actor() -> PosActor {
    let mut actor = actor();
    actor.permissions = vec!["pos.sell".into(), "pos.configure".into()];
    actor
}
fn run_as(
    actor: &PosActor,
    probe: &mut Probe,
    command: &PosCommand,
) -> Result<PosResult, BusinessError> {
    sqlx::test_block_on(execute_pos_command(
        actor,
        command,
        probe,
        None,
        None,
        &mut Finance::default(),
        &mut Inventory::default(),
        &mut Hospitality::default(),
        &mut Organization,
        NOW,
    ))
}

#[test]
fn permission_module_expiry_and_department_precede_every_read() {
    for mutate in [
        |actor: &mut PosActor| actor.permissions.clear(),
        |actor: &mut PosActor| actor.modules.clear(),
        |actor: &mut PosActor| actor.expires_at = NOW.get(),
        |actor: &mut PosActor| actor.department_id = RecordId::new("department").ok(),
    ] {
        let mut actor = actor();
        mutate(&mut actor);
        let mut probe = Probe::default();
        let error = sqlx::test_block_on(execute_pos_command(
            &actor,
            &command(
                PosOperation::ShiftOpen,
                serde_json::json!({"registerId":"register","openingMinor":1000}),
            ),
            &mut probe,
            None,
            None,
            &mut Finance::default(),
            &mut Inventory::default(),
            &mut Hospitality::default(),
            &mut Organization,
            NOW,
        ))
        .unwrap_err();
        assert!(matches!(
            error.kind,
            FailureKind::Forbidden | FailureKind::Conflict
        ));
        assert!(probe.calls.is_empty());
    }
}

#[test]
fn shift_open_checks_setup_day_finance_period_and_register_scope() {
    let mut probe = Probe::default();
    let mut finance = Finance::default();
    let result = run(
        &mut probe,
        &mut finance,
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftOpen,
            serde_json::json!({"registerId":"register","openingMinor":1000}),
        ),
    )
    .unwrap();
    assert_eq!(result.id, ID);
    assert_eq!(finance.calls, vec!["period:2026-11-06"]);
    assert!(probe.calls.contains(&"insert-shift"));
    assert_eq!(probe.audits, 1);

    let mut no_setup = Probe::default();
    no_setup.settings = None;
    let error = run(
        &mut no_setup,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftOpen,
            serde_json::json!({"registerId":"register","openingMinor":1000}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_SETUP_REQUIRED");
    assert!(!no_setup.calls.contains(&"insert-shift"));

    let mut closed = Probe::default();
    closed.day = false;
    let error = run(
        &mut closed,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftOpen,
            serde_json::json!({"registerId":"register","openingMinor":1000}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_DAY_CLOSED");
    assert!(!closed.calls.contains(&"insert-shift"));

    let mut existing = Probe::default();
    existing.open_exists = true;
    let error = run(
        &mut existing,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftOpen,
            serde_json::json!({"registerId":"register","openingMinor":1000}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_REGISTER_OPEN");
    assert!(!existing.calls.contains(&"insert-shift"));
}

#[test]
fn shift_close_uses_opening_sales_refunds_and_approved_movements_and_cas() {
    let mut probe = Probe::default();
    probe.cash_sales = 40_000;
    probe.cash_refunds = 5_000;
    probe.approved = 1_000;
    let result = run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftClose,
            serde_json::json!({"id":"shift","expectedVersion":1,"countedMinor":136500}),
        ),
    )
    .unwrap();
    assert_eq!(result.version, Some(2));
    assert_eq!(
        probe.calls,
        vec![
            "digest",
            "receipt",
            "shift",
            "open-sales",
            "unapproved",
            "cash-sales",
            "cash-refunds",
            "approved-movements",
            "close-shift",
            "receipt-insert",
            "audit"
        ]
    );

    for (field, code) in [
        ("open-sales", "POS_OPEN_SALES"),
        ("unapproved", "POS_CASH_REVIEW_PENDING"),
    ] {
        let mut probe = Probe::default();
        if field == "open-sales" {
            probe.open_sales = true;
        } else {
            probe.unapproved = true;
        }
        let error = run(
            &mut probe,
            &mut Finance::default(),
            &mut Hospitality::default(),
            &command(
                PosOperation::ShiftClose,
                serde_json::json!({"id":"shift","expectedVersion":1,"countedMinor":136500}),
            ),
        )
        .unwrap_err();
        assert_eq!(error.code, code);
        assert!(!probe.calls.contains(&"close-shift"));
    }

    let mut probe = Probe::default();
    probe.close = false;
    let error = run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftClose,
            serde_json::json!({"id":"shift","expectedVersion":1,"countedMinor":136500}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_VERSION_CONFLICT");
}

#[test]
fn shift_review_requires_an_independent_reviewer_and_posts_only_the_variance() {
    let mut probe = Probe::default();
    probe.shift = Some(PosShift {
        state: "closed".into(),
        counted_minor: Some(101_000),
        expected_minor: Some(100_000),
        variance_minor: Some(1_000),
        closed_by: Some("cashier".into()),
        version: 2,
        ..shift("closed", 2)
    });
    let mut finance = Finance::default();
    finance.journal = Some("journal-shift".into());
    let result = run(
        &mut probe,
        &mut finance,
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftReview,
            serde_json::json!({"id":"shift","expectedVersion":2,"reason":"Count reviewed","attachmentSetIds":[]}),
        ),
    )
    .unwrap();
    assert_eq!(result.id, "shift");
    assert_eq!(finance.calls, vec!["journal:shift:shift:1000:1000"]);
    assert_eq!(probe.postings, vec!["shift:shift:journal-shift"]);

    let mut same = Probe::default();
    same.shift = Some(PosShift {
        state: "closed".into(),
        variance_minor: Some(0),
        closed_by: Some("manager".into()),
        version: 2,
        ..shift("closed", 2)
    });
    let error = run(
        &mut same,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftReview,
            serde_json::json!({"id":"shift","expectedVersion":2,"reason":"Count reviewed"}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_INDEPENDENT_REVIEW");
    assert!(!same.calls.contains(&"review-shift"));

    let mut zero = Probe::default();
    zero.shift = Some(PosShift {
        state: "closed".into(),
        variance_minor: Some(0),
        closed_by: Some("cashier".into()),
        version: 2,
        ..shift("closed", 2)
    });
    let mut finance = Finance::default();
    run(
        &mut zero,
        &mut finance,
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftReview,
            serde_json::json!({"id":"shift","expectedVersion":2,"reason":"Count reviewed"}),
        ),
    )
    .unwrap();
    assert!(finance.calls.is_empty());
    assert!(zero.postings.is_empty());
}

#[test]
fn cash_approval_requires_an_independent_actor_posts_the_pair_and_bumps_the_shift() {
    let mut probe = Probe::default();
    probe.movement = Some(PosCashMovement {
        id: "movement".into(),
        shift_id: "shift".into(),
        amount_minor: -5_000,
        created_by: "cashier".into(),
        approved_by: None,
    });
    let mut finance = Finance::default();
    finance.journal = Some("journal-cash".into());
    run(
        &mut probe,
        &mut finance,
        &mut Hospitality::default(),
        &command(
            PosOperation::CashApprove,
            serde_json::json!({"id":"shift","expectedVersion":1,"movementId":"movement"}),
        ),
    )
    .unwrap();
    assert_eq!(finance.calls, vec!["journal:cash:movement:5000:5000"]);
    assert_eq!(probe.postings, vec!["cash:movement:journal-cash"]);
    assert!(probe.calls.contains(&"approve-cash"));
    assert!(probe.calls.contains(&"bump-shift"));

    let mut same = Probe::default();
    same.movement = Some(PosCashMovement {
        id: "movement".into(),
        shift_id: "shift".into(),
        amount_minor: 5_000,
        created_by: "manager".into(),
        approved_by: None,
    });
    let error = run(
        &mut same,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::CashApprove,
            serde_json::json!({"id":"shift","expectedVersion":1,"movementId":"movement"}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_INDEPENDENT_REVIEW");
    assert!(!same.calls.contains(&"approve-cash"));
}

#[test]
fn sale_create_checks_settings_shift_date_register_mode_table_and_customer() {
    let mut probe = Probe::default();
    let mut finance = Finance::default();
    finance.party = true;
    let result = run(
        &mut probe,
        &mut finance,
        &mut Hospitality::default(),
        &command(
            PosOperation::SaleCreate,
            serde_json::json!({"shiftId":"shift","tableId":"table","guests":2,"partyId":"customer","serviceMode":"retail","currency":"THB"}),
        ),
    )
    .unwrap();
    assert_eq!(result.id, ID);
    assert!(probe.calls.contains(&"insert-sale"));
    assert_eq!(finance.calls, vec!["party"]);

    let mut foreign_party = Probe::default();
    let error = run(
        &mut foreign_party,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::SaleCreate,
            serde_json::json!({"shiftId":"shift","tableId":null,"guests":1,"partyId":"customer","serviceMode":"retail"}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_CUSTOMER_INVALID");
    assert!(!foreign_party.calls.contains(&"insert-sale"));

    let mut mode = Probe::default();
    mode.register = Some(PosRegister {
        mode: "restaurant".into(),
        ..register()
    });
    let error = run(
        &mut mode,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::SaleCreate,
            serde_json::json!({"shiftId":"shift","tableId":null,"guests":1,"partyId":null,"serviceMode":"retail"}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_MODE_INVALID");
}

#[test]
fn unpaid_void_releases_only_draft_kitchen_work_and_checks_payments_and_sharing() {
    let mut probe = Probe::default();
    probe.fulfillments = vec![
        PosFulfillment {
            id: "draft".into(),
            state: "draft".into(),
            kind: "stock".into(),
        },
        PosFulfillment {
            id: "queued".into(),
            state: "queued".into(),
            kind: "recipe".into(),
        },
    ];
    let result = run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::SaleCancel,
            serde_json::json!({"id":"sale","expectedVersion":1,"attachmentSetIds":[]}),
        ),
    )
    .unwrap();
    assert_eq!(result.version, Some(2));
    assert_eq!(
        probe
            .calls
            .iter()
            .filter(|call| **call == "cancel-fulfillment")
            .count(),
        2
    );

    let mut paid = Probe::default();
    paid.payment_started = true;
    let error = run(
        &mut paid,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::SaleCancel,
            serde_json::json!({"id":"sale","expectedVersion":1}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_PAYMENT_STARTED");

    let mut started = Probe::default();
    started.fulfillments = vec![PosFulfillment {
        id: "prep".into(),
        state: "preparing".into(),
        kind: "recipe".into(),
    }];
    let error = run(
        &mut started,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::SaleCancel,
            serde_json::json!({"id":"sale","expectedVersion":1}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_KITCHEN_ACTIVE");

    let mut shared = Probe::default();
    shared.fulfillments = vec![PosFulfillment {
        id: "draft".into(),
        state: "draft".into(),
        kind: "stock".into(),
    }];
    shared.shared = true;
    let error = run(
        &mut shared,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::SaleCancel,
            serde_json::json!({"id":"sale","expectedVersion":1}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_SHARED_KITCHEN");
}

#[test]
fn refund_request_rejects_duplicates_and_over_quantities_and_computes_tax() {
    let mut probe = Probe::default();
    probe.sale = Some(sale("completed", 2));
    probe.lines = vec![line("line", 2_000, 10_000, 700)];
    let result = run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::RefundRequest,
            serde_json::json!({"id":"sale","expectedVersion":2,"reason":"Return one unit","lines":[{"lineId":"line","quantityMilli":1000,"restock":true}],"amountMinor":null,"payoutShiftId":null}),
        ),
    )
    .unwrap();
    assert_eq!(result.id, ID);
    assert!(probe.calls.contains(&"insert-refund"));

    for (value, code) in [
        (
            serde_json::json!({"id":"sale","expectedVersion":2,"reason":"Return one unit","lines":[{"lineId":"line","quantityMilli":1000,"restock":true},{"lineId":"line","quantityMilli":1000,"restock":true}],"amountMinor":null,"payoutShiftId":null}),
            "POS_DUPLICATE_LINE",
        ),
        (
            serde_json::json!({"id":"sale","expectedVersion":2,"reason":"Return one unit","lines":[{"lineId":"line","quantityMilli":3000,"restock":true}],"amountMinor":null,"payoutShiftId":null}),
            "POS_REFUND_QUANTITY",
        ),
        (
            serde_json::json!({"id":"sale","expectedVersion":2,"reason":"Return one unit","lines":[],"amountMinor":null,"payoutShiftId":null}),
            "POS_REFUND_EMPTY",
        ),
    ] {
        let mut probe = Probe::default();
        probe.sale = Some(sale("completed", 2));
        probe.lines = vec![line("line", 2_000, 10_000, 700)];
        let error = run(
            &mut probe,
            &mut Finance::default(),
            &mut Hospitality::default(),
            &command(PosOperation::RefundRequest, value),
        )
        .unwrap_err();
        assert_eq!(error.code, code);
        assert!(!probe.calls.contains(&"insert-refund"));
    }

    let mut room = Probe::default();
    room.sale = Some(sale("completed", 2));
    let error = run(
        &mut room,
        &mut Finance::default(),
        &mut Hospitality { hotel: false, room: true },
        &command(
            PosOperation::RefundRequest,
            serde_json::json!({"id":"sale","expectedVersion":2,"reason":"Return one unit","lines":[{"lineId":"line","quantityMilli":1000,"restock":true}],"amountMinor":null,"payoutShiftId":null}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_ROOM_CHARGE_REVERSAL");
    assert!(!room.calls.contains(&"insert-refund"));
}

#[test]
fn merged_alias_blocks_self_review_through_the_identity_port() {
    let mut probe = Probe::default();
    probe.aliases = vec![("manager".into(), "cashier".into())];
    probe.shift = Some(PosShift {
        state: "closed".into(),
        variance_minor: Some(0),
        closed_by: Some("cashier".into()),
        version: 2,
        ..shift("closed", 2)
    });
    let error = run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftReview,
            serde_json::json!({"id":"shift","expectedVersion":2,"reason":"Count reviewed"}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_INDEPENDENT_REVIEW");
    assert!(probe.calls.contains(&"same-person"));
    assert!(!probe.calls.contains(&"review-shift"));
}

#[test]
fn refund_reject_requires_an_independent_reviewer() {
    let mut probe = Probe::default();
    probe.refund = Some(PosRefund {
        id: "refund".into(),
        sale_id: "sale".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        state: "requested".into(),
        requested_by: "cashier".into(),
        version: 1,
    });
    run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::RefundReject,
            serde_json::json!({"id":"refund","expectedVersion":1,"reason":"Evidence insufficient","attachmentSetIds":[]}),
        ),
    )
    .unwrap();
    assert!(probe.calls.contains(&"reject-refund"));

    let mut same = Probe::default();
    same.refund = Some(PosRefund {
        id: "refund".into(),
        sale_id: "sale".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        state: "requested".into(),
        requested_by: "manager".into(),
        version: 1,
    });
    let error = run(
        &mut same,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::RefundReject,
            serde_json::json!({"id":"refund","expectedVersion":1,"reason":"Evidence insufficient"}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_INDEPENDENT_REVIEW");
    assert!(!same.calls.contains(&"reject-refund"));
}

#[test]
fn replay_returns_the_same_receipt_and_payload_mismatch_is_an_idempotency_conflict() {
    let mut probe = Probe::default();
    probe.receipt = Some(PosReceipt {
        request_hash: "a".repeat(64),
        result_json: format!(r#"{{"id":"{ID}"}}"#),
    });
    let result = run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftOpen,
            serde_json::json!({"registerId":"register","openingMinor":1000}),
        ),
    )
    .unwrap();
    assert_eq!(result.id, ID);
    assert_eq!(probe.calls, vec!["digest", "receipt"]);

    let mut conflict = Probe::default();
    conflict.receipt = Some(PosReceipt {
        request_hash: "b".repeat(64),
        result_json: format!(r#"{{"id":"{ID}"}}"#),
    });
    let error = run(
        &mut conflict,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::ShiftOpen,
            serde_json::json!({"registerId":"register","openingMinor":1000}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
}

#[test]
fn cash_approval_input_is_exact_and_denominations_must_match_the_count() {
    assert!(PosCommand::parse(
        PosOperation::CashApprove,
        CommandKey::new("pos-command-0001").unwrap(),
        &serde_json::json!({"id":"shift","expectedVersion":1,"movementId":"movement","extra":1}),
    )
    .is_err());
    assert!(PosCommand::parse(
        PosOperation::ShiftClose,
        CommandKey::new("pos-command-0001").unwrap(),
        &serde_json::json!({"id":"shift","expectedVersion":1,"countedMinor":1000,"denominations":{"1000":1}}),
    )
    .is_ok());
    assert!(PosCommand::parse(
        PosOperation::ShiftClose,
        CommandKey::new("pos-command-0001").unwrap(),
        &serde_json::json!({"id":"shift","expectedVersion":1,"countedMinor":1000,"denominations":{"500":1}}),
    )
    .is_err());
    let _ = CashApproveInput {
        id: "shift".into(),
        expected_version: 1,
        movement_id: "movement".into(),
    };
}

#[test]
fn refund_approve_requires_the_approver_permission_before_any_read() {
    let mut cashier = actor();
    cashier.permissions = vec!["pos.sell".into()];
    let mut probe = Probe::default();
    let error = sqlx::test_block_on(execute_pos_command(
        &cashier,
        &command(
            PosOperation::RefundApprove,
            serde_json::json!({"id":"refund","expectedVersion":1,"reason":"Return accepted"}),
        ),
        &mut probe,
        None,
        None,
        &mut Finance::default(),
        &mut Inventory::default(),
        &mut Hospitality::default(),
        &mut Organization,
        NOW,
    ))
    .unwrap_err();
    assert!(matches!(
        error.kind,
        FailureKind::Forbidden | FailureKind::Conflict
    ));
    assert!(probe.calls.is_empty());
}

#[test]
fn settings_operations_updates_the_exact_read_version() {
    let mut probe = Probe::default();
    let result = run_as(
        &company_actor(),
        &mut probe,
        &command(
            PosOperation::SettingsOperations,
            serde_json::json!({"expectedVersion":1,"enabled":false,"cashierDiscountBps":500}),
        ),
    )
    .unwrap();
    assert_eq!(result.id, "company");
    assert_eq!(result.version, Some(2));
    assert!(probe.calls.contains(&"save-settings"));
    assert_eq!(probe.audits, 1);

    let mut probe = Probe::default();
    let error = run_as(
        &company_actor(),
        &mut probe,
        &command(
            PosOperation::SettingsOperations,
            serde_json::json!({"expectedVersion":2,"enabled":true,"cashierDiscountBps":0}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_VERSION_CONFLICT");

    let mut branch = company_actor();
    branch.branch_id = RecordId::new("branch").ok();
    let mut probe = Probe::default();
    let error = run_as(
        &branch,
        &mut probe,
        &command(
            PosOperation::SettingsOperations,
            serde_json::json!({"expectedVersion":1,"enabled":true,"cashierDiscountBps":0}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_COMPANY_SETTINGS");
}

#[test]
fn accounting_approval_requires_a_different_preparer() {
    let mut probe = Probe::default();
    probe.settings.as_mut().unwrap().accounting_prepared_by = Some("accountant".into());
    let result = run_as(
        &company_actor(),
        &mut probe,
        &command(
            PosOperation::AccountingApprove,
            serde_json::json!({"expectedVersion":1}),
        ),
    )
    .unwrap();
    assert_eq!(result.version, Some(2));

    let mut probe = Probe::default();
    probe.settings.as_mut().unwrap().accounting_prepared_by = Some("accountant".into());
    probe.aliases.push(("accountant".into(), "manager".into()));
    let error = run_as(
        &company_actor(),
        &mut probe,
        &command(
            PosOperation::AccountingApprove,
            serde_json::json!({"expectedVersion":1}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_INDEPENDENT_REVIEW");

    let mut probe = Probe::default();
    probe.settings.as_mut().unwrap().accounting_prepared_by = None;
    let error = run_as(
        &company_actor(),
        &mut probe,
        &command(
            PosOperation::AccountingApprove,
            serde_json::json!({"expectedVersion":1}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_ACCOUNTING_REVIEW_REQUIRED");
}

#[test]
fn table_create_is_scoped_and_rejects_a_duplicate_name() {
    let mut probe = Probe::default();
    let result = run_as(
        &configure_actor(),
        &mut probe,
        &command(
            PosOperation::TableCreate,
            serde_json::json!({"registerId":"register","name":"Table 1","seats":4}),
        ),
    )
    .unwrap();
    assert_eq!(result.id, ID);
    assert!(probe.calls.contains(&"insert-table"));

    let mut probe = Probe::default();
    probe.table_name = true;
    let error = run_as(
        &configure_actor(),
        &mut probe,
        &command(
            PosOperation::TableCreate,
            serde_json::json!({"registerId":"register","name":"Table 1","seats":4}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_TABLE_NAME_EXISTS");

    let mut probe = Probe::default();
    probe.register.as_mut().unwrap().branch_id = "other-branch".into();
    let error = run_as(
        &configure_actor(),
        &mut probe,
        &command(
            PosOperation::TableCreate,
            serde_json::json!({"registerId":"register","name":"Table 2","seats":2}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_NOT_FOUND");
}

#[test]
fn sale_discount_approval_requires_a_different_requester() {
    let mut probe = Probe::default();
    probe.sale.as_mut().unwrap().discount_requested_by = Some("cashier".into());
    let result = run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::SaleApproveDiscount,
            serde_json::json!({"id":"sale","expectedVersion":1,"reason":"Manager approved"}),
        ),
    )
    .unwrap();
    assert_eq!(result.id, "sale");
    assert!(probe.calls.contains(&"approve-discount"));

    let mut probe = Probe::default();
    probe.sale.as_mut().unwrap().discount_requested_by = Some("cashier".into());
    probe.aliases.push(("cashier".into(), "manager".into()));
    let error = run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &command(
            PosOperation::SaleApproveDiscount,
            serde_json::json!({"id":"sale","expectedVersion":1,"reason":"Manager approved"}),
        ),
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_INDEPENDENT_REVIEW");
}

use erpx_pos_server::public::day_close::{
    DayReportFacts, PreparedDayClose, validate_confirm, validate_prepare,
};

fn day_close_actor() -> PosActor {
    PosActor {
        user_id: UserId::new("reviewer").unwrap(),
        holding_id: HoldingId::new("holding").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: RecordId::new("branch").ok(),
        department_id: None,
        assignment_id: AssignmentId::new("assignment").unwrap(),
        permissions: vec![
            "pos.approve".into(),
            "pos.reports".into(),
            "finance.approve".into(),
        ],
        modules: vec!["pos".into()],
        expires_at: NOW.get() + 1000,
    }
}
fn day_close_report() -> DayReportFacts {
    DayReportFacts {
        company_id: "company".into(),
        branch_id: "branch".into(),
        business_date: "2026-11-15".into(),
        digest: "digest".into(),
        blockers: vec![],
        shift_count: 1,
    }
}
fn day_close_record() -> PreparedDayClose {
    PreparedDayClose {
        company_id: "company".into(),
        branch_id: "branch".into(),
        business_date: "2026-11-15".into(),
        state: "prepared".into(),
        version: 1,
        source_digest: "digest".into(),
        prepared_by: "preparer".into(),
    }
}
#[test]
fn preparation_requires_scoped_unblocked_existing_shifts_and_non_future_day() {
    assert_eq!(
        validate_prepare(
            &day_close_actor(),
            NOW,
            "branch",
            "2026-02-29",
            "2026-11-15",
            false,
            &day_close_report()
        )
        .unwrap_err()
        .code,
        "POS_REQUEST_INVALID"
    );
    assert!(
        validate_prepare(
            &day_close_actor(),
            NOW,
            "branch",
            "2026-11-15",
            "2026-11-15",
            false,
            &day_close_report()
        )
        .is_ok()
    );
    assert_eq!(
        validate_prepare(
            &day_close_actor(),
            NOW,
            "branch",
            "2026-11-15",
            "2026-11-14",
            false,
            &day_close_report()
        )
        .unwrap_err()
        .code,
        "POS_FUTURE_DATE"
    );
    assert_eq!(
        validate_prepare(
            &day_close_actor(),
            NOW,
            "branch",
            "2026-11-15",
            "2026-11-15",
            true,
            &day_close_report()
        )
        .unwrap_err()
        .code,
        "POS_DAY_CLOSED"
    );
    let mut r = day_close_report();
    r.shift_count = 0;
    assert_eq!(
        validate_prepare(
            &day_close_actor(),
            NOW,
            "branch",
            "2026-11-15",
            "2026-11-15",
            false,
            &r
        )
        .unwrap_err()
        .code,
        "POS_DAY_EMPTY"
    );
    r.blockers.push("open sale".into());
    assert_eq!(
        validate_prepare(
            &day_close_actor(),
            NOW,
            "branch",
            "2026-11-15",
            "2026-11-15",
            false,
            &r
        )
        .unwrap_err()
        .code,
        "POS_DAY_BLOCKED"
    );
    r = day_close_report();
    r.company_id = "other".into();
    assert_eq!(
        validate_prepare(
            &day_close_actor(),
            NOW,
            "branch",
            "2026-11-15",
            "2026-11-15",
            false,
            &r
        )
        .unwrap_err()
        .code,
        "POS_NOT_FOUND"
    );
}
#[test]
fn confirmation_requires_independent_person_and_unchanged_sources() {
    let mut same_user = day_close_record();
    same_user.prepared_by = "reviewer".into();
    assert_eq!(
        validate_confirm(
            &day_close_actor(),
            NOW,
            &same_user,
            1,
            false,
            &day_close_report()
        )
        .unwrap_err()
        .code,
        "POS_INDEPENDENT_REVIEW"
    );
    assert!(
        validate_confirm(
            &day_close_actor(),
            NOW,
            &day_close_record(),
            1,
            false,
            &day_close_report()
        )
        .is_ok()
    );
    assert_eq!(
        validate_confirm(
            &day_close_actor(),
            NOW,
            &day_close_record(),
            2,
            false,
            &day_close_report()
        )
        .unwrap_err()
        .code,
        "POS_VERSION_CONFLICT"
    );
    assert_eq!(
        validate_confirm(
            &day_close_actor(),
            NOW,
            &day_close_record(),
            1,
            true,
            &day_close_report()
        )
        .unwrap_err()
        .code,
        "POS_INDEPENDENT_REVIEW"
    );
    let mut r = day_close_report();
    r.digest = "changed".into();
    assert_eq!(
        validate_confirm(&day_close_actor(), NOW, &day_close_record(), 1, false, &r)
            .unwrap_err()
            .code,
        "POS_DAY_CHANGED"
    );
    r = day_close_report();
    r.blockers.push("pending payment".into());
    assert_eq!(
        validate_confirm(&day_close_actor(), NOW, &day_close_record(), 1, false, &r)
            .unwrap_err()
            .code,
        "POS_DAY_CHANGED"
    );
    r = day_close_report();
    r.branch_id = "other".into();
    assert_eq!(
        validate_confirm(&day_close_actor(), NOW, &day_close_record(), 1, false, &r)
            .unwrap_err()
            .code,
        "POS_SOURCE_INVALID"
    );
    let mut a = day_close_actor();
    a.permissions.retain(|p| p != "finance.approve");
    assert_eq!(
        validate_confirm(&a, NOW, &day_close_record(), 1, false, &day_close_report())
            .unwrap_err()
            .code,
        "POS_PERMISSION_REQUIRED"
    );
}

#[test]
fn day_report_preserves_full_totals_blockers_and_legacy_digest_order() {
    use erpx_pos_server::public::day_report::{DayReportInput, calculate_day_report};
    let sources = r#"{"sales":[{"id":"s1","number":"1","state":"completed","subtotal_minor":900,"discount_minor":100,"tax_minor":70,"total_minor":970,"invoice_id":"i1"},{"id":"s2","number":"2","state":"open"}],"shifts":[{"id":"shift","state":"reviewed","variance_minor":5}],"payments":[{"id":"p1","method":"cash","state":"succeeded","finance_payment_id":"fp","amount_minor":970}],"refunds":[{"id":"r1","state":"completed","kind":"sale","amount_minor":100,"tax_minor":7}],"refundPayments":[{"id":"rp","method":"cash","state":"succeeded","amount_minor":100}],"stockMoves":[],"journals":[],"kitchen":[],"pendingCash":[]}"#;
    let result = calculate_day_report(
        DayReportInput {
            company_id: "company".into(),
            branch_id: "branch".into(),
            business_date: "2026-11-15".into(),
            currency: "THB".into(),
            sources_json: sources.into(),
            cost_minor: 400,
            waste_minor: 10,
            pending_payouts: serde_json::json!([]),
            stripe_clearing_minor: 23,
        },
        |_| "sha256-test".into(),
    )
    .unwrap();
    assert_eq!(result.value["totals"]["grossMinor"], 1000);
    assert_eq!(result.value["totals"]["refundTaxMinor"], 7);
    assert_eq!(result.value["totals"]["netTaxMinor"], 63);
    assert_eq!(result.value["totals"]["netMinor"], 870);
    assert_eq!(result.value["totals"]["received"]["cash"], 970);
    assert_eq!(result.value["blockers"][0]["code"], "OPEN_SALE");
    assert_eq!(result.value["pendingPayouts"], serde_json::json!([]));
    let totals = r#"{"bills":1,"grossMinor":1000,"discountMinor":100,"salesMinor":900,"taxMinor":70,"refundMinor":100,"netMinor":870,"costMinor":400,"wasteMinor":10,"cashVarianceMinor":5,"roomChargeMinor":0,"received":{"cash":970},"returned":{"cash":100}}"#;
    assert_eq!(
        result.digest_input,
        format!("{{\"sources\":{sources},\"totals\":{totals}}}")
    );
}

#[test]
fn day_report_matches_typescript_golden_with_unicode_and_row_key_order() {
    use erpx_pos_server::public::day_report::{DayReportInput, calculate_day_report};
    // Golden generated by createPosDay().posDayReport in the retained TS source.
    let sources = r###"{"sales":[{"id":"s1","number":"บิล №1","state":"completed","subtotal_minor":900,"discount_minor":100,"tax_minor":70,"total_minor":970,"invoice_id":"i1"},{"id":"s2","number":"สอง","state":"open"}],"shifts":[{"id":"shift","state":"reviewed","variance_minor":5}],"payments":[{"id":"p1","method":"cash","state":"succeeded","finance_payment_id":"fp","amount_minor":970}],"refunds":[{"id":"r1","state":"completed","kind":"sale","amount_minor":100,"tax_minor":7}],"refundPayments":[{"id":"rp","method":"cash","state":"succeeded","amount_minor":100}],"stockMoves":[],"journals":[],"kitchen":[],"pendingCash":[]}"###;
    let expected_input = r###"{"sources":{"sales":[{"id":"s1","number":"บิล №1","state":"completed","subtotal_minor":900,"discount_minor":100,"tax_minor":70,"total_minor":970,"invoice_id":"i1"},{"id":"s2","number":"สอง","state":"open"}],"shifts":[{"id":"shift","state":"reviewed","variance_minor":5}],"payments":[{"id":"p1","method":"cash","state":"succeeded","finance_payment_id":"fp","amount_minor":970}],"refunds":[{"id":"r1","state":"completed","kind":"sale","amount_minor":100,"tax_minor":7}],"refundPayments":[{"id":"rp","method":"cash","state":"succeeded","amount_minor":100}],"stockMoves":[],"journals":[],"kitchen":[],"pendingCash":[]},"totals":{"bills":1,"grossMinor":1000,"discountMinor":100,"salesMinor":900,"taxMinor":70,"refundMinor":100,"netMinor":870,"costMinor":400,"wasteMinor":10,"cashVarianceMinor":5,"roomChargeMinor":0,"received":{"cash":970},"returned":{"cash":100}}}"###;
    let expected: serde_json::Value = serde_json::from_str(r###"{"companyId":"company","branchId":"branch","businessDate":"2026-11-15","currency":"THB","totals":{"bills":1,"grossMinor":1000,"discountMinor":100,"salesMinor":900,"taxMinor":70,"refundMinor":100,"refundTaxMinor":7,"netTaxMinor":63,"netMinor":870,"costMinor":400,"wasteMinor":10,"cashVarianceMinor":5,"roomChargeMinor":0,"received":{"cash":970},"returned":{"cash":100}},"blockers":[{"code":"OPEN_SALE","id":"s2","message":"จัดการบิล สอง ให้เสร็จ"}],"sources":{"sales":[{"id":"s1","number":"บิล №1","state":"completed","subtotal_minor":900,"discount_minor":100,"tax_minor":70,"total_minor":970,"invoice_id":"i1"},{"id":"s2","number":"สอง","state":"open"}],"shifts":[{"id":"shift","state":"reviewed","variance_minor":5}],"payments":[{"id":"p1","method":"cash","state":"succeeded","finance_payment_id":"fp","amount_minor":970}],"refunds":[{"id":"r1","state":"completed","kind":"sale","amount_minor":100,"tax_minor":7}],"refundPayments":[{"id":"rp","method":"cash","state":"succeeded","amount_minor":100}],"stockMoves":[],"journals":[],"kitchen":[],"pendingCash":[]},"pendingPayouts":[],"stripeClearingMinor":23,"digest":"53021fe9cfa679a6b0294d789c74f4f2c18ba2dac4676974472dd53b862a73e9"}"###).unwrap();
    let result = calculate_day_report(
        DayReportInput {
            company_id: "company".into(),
            branch_id: "branch".into(),
            business_date: "2026-11-15".into(),
            currency: "THB".into(),
            sources_json: sources.into(),
            cost_minor: 400,
            waste_minor: 10,
            pending_payouts: serde_json::json!([]),
            stripe_clearing_minor: 23,
        },
        |input| {
            assert_eq!(input, expected_input);
            "53021fe9cfa679a6b0294d789c74f4f2c18ba2dac4676974472dd53b862a73e9".into()
        },
    )
    .unwrap();
    assert_eq!(result.value, expected);
}

#[test]
fn assembled_day_report_matches_legacy_owner_snapshot_and_rejects_missing_witnesses() {
    use erpx_pos_server::public::day_report::{
        PosDayForeignFacts, PosDayOwnedSources, PosDayPmsSaleFact, PosDaySaleSource,
        assemble_day_report,
    };
    // Expected output and digest input obtained from retained createPosDay().posDayReport.
    let owned = || {
        PosDayOwnedSources { sales:vec![PosDaySaleSource{row_json:r###"{"id":"s1","company_id":"company","branch_id":"branch","business_date":"2026-11-15","number":"บิล №1","state":"completed","subtotal_minor":900,"discount_minor":100,"tax_minor":70,"total_minor":970,"invoice_id":"i1"}"###.into(),reversal_entry_id:None},PosDaySaleSource{row_json:r###"{"id":"s2","company_id":"company","branch_id":"branch","business_date":"2026-11-15","number":"สอง","state":"open"}"###.into(),reversal_entry_id:None}],shifts:vec![r###"{"id":"shift","state":"reviewed","variance_minor":5}"###.into()],payments:vec![r###"{"id":"p1","method":"cash","state":"succeeded","finance_payment_id":"fp","amount_minor":970}"###.into()],refunds:vec![r###"{"id":"r1","state":"completed","kind":"sale","amount_minor":100,"tax_minor":7}"###.into()],refund_payments:vec![r###"{"id":"rp","method":"cash","state":"succeeded","amount_minor":100}"###.into()],stock_move_candidates:vec![],kitchen:vec![],pending_cash:vec![],pending_payouts:vec![],currency:Some("THB".into())}
    };
    let foreign = || PosDayForeignFacts {
        company_id: "company".into(),
        branch_id: "branch".into(),
        business_date: "2026-11-15".into(),
        branch_exists: true,
        pms_sales: vec![
            PosDayPmsSaleFact {
                sale_id: "s1".into(),
                room_charge_ids: vec![],
            },
            PosDayPmsSaleFact {
                sale_id: "s2".into(),
                room_charge_ids: vec![],
            },
        ],
        commerce_warehouse_ids: vec![],
        finance_journals: vec![],
        cost_minor: 400,
        waste_minor: 10,
        stripe_clearing_minor: 23,
    };
    let expected_input = r###"{"sources":{"sales":[{"id":"s1","company_id":"company","branch_id":"branch","business_date":"2026-11-15","number":"บิล №1","state":"completed","subtotal_minor":900,"discount_minor":100,"tax_minor":70,"total_minor":970,"invoice_id":"i1","room_charge_id":null,"reversal_entry_id":null},{"id":"s2","company_id":"company","branch_id":"branch","business_date":"2026-11-15","number":"สอง","state":"open","room_charge_id":null,"reversal_entry_id":null}],"shifts":[{"id":"shift","state":"reviewed","variance_minor":5}],"payments":[{"id":"p1","method":"cash","state":"succeeded","finance_payment_id":"fp","amount_minor":970}],"refunds":[{"id":"r1","state":"completed","kind":"sale","amount_minor":100,"tax_minor":7}],"refundPayments":[{"id":"rp","method":"cash","state":"succeeded","amount_minor":100}],"stockMoves":[],"journals":[],"kitchen":[],"pendingCash":[]},"totals":{"bills":1,"grossMinor":1000,"discountMinor":100,"salesMinor":900,"taxMinor":70,"refundMinor":100,"netMinor":870,"costMinor":400,"wasteMinor":10,"cashVarianceMinor":5,"roomChargeMinor":0,"received":{"cash":970},"returned":{"cash":100}}}"###;
    let expected:serde_json::Value = serde_json::from_str(r###"{"companyId":"company","branchId":"branch","businessDate":"2026-11-15","currency":"THB","totals":{"bills":1,"grossMinor":1000,"discountMinor":100,"salesMinor":900,"taxMinor":70,"refundMinor":100,"refundTaxMinor":7,"netTaxMinor":63,"netMinor":870,"costMinor":400,"wasteMinor":10,"cashVarianceMinor":5,"roomChargeMinor":0,"received":{"cash":970},"returned":{"cash":100}},"blockers":[{"code":"OPEN_SALE","id":"s2","message":"จัดการบิล สอง ให้เสร็จ"}],"sources":{"sales":[{"id":"s1","company_id":"company","branch_id":"branch","business_date":"2026-11-15","number":"บิล №1","state":"completed","subtotal_minor":900,"discount_minor":100,"tax_minor":70,"total_minor":970,"invoice_id":"i1","room_charge_id":null,"reversal_entry_id":null},{"id":"s2","company_id":"company","branch_id":"branch","business_date":"2026-11-15","number":"สอง","state":"open","room_charge_id":null,"reversal_entry_id":null}],"shifts":[{"id":"shift","state":"reviewed","variance_minor":5}],"payments":[{"id":"p1","method":"cash","state":"succeeded","finance_payment_id":"fp","amount_minor":970}],"refunds":[{"id":"r1","state":"completed","kind":"sale","amount_minor":100,"tax_minor":7}],"refundPayments":[{"id":"rp","method":"cash","state":"succeeded","amount_minor":100}],"stockMoves":[],"journals":[],"kitchen":[],"pendingCash":[]},"pendingPayouts":[],"stripeClearingMinor":23,"digest":"1055cef28d9879cf5a515eb2c9fca45ccad7b6b426cef75e80efba850e5334e4"}"###).unwrap();
    let report = assemble_day_report(
        "company",
        "branch",
        "2026-11-15",
        owned(),
        foreign(),
        |input| {
            assert_eq!(input, expected_input);
            "1055cef28d9879cf5a515eb2c9fca45ccad7b6b426cef75e80efba850e5334e4".into()
        },
    )
    .unwrap();
    assert_eq!(report.value, expected);
    let mut missing = foreign();
    missing.pms_sales.pop();
    assert_eq!(
        assemble_day_report("company", "branch", "2026-11-15", owned(), missing, |_| {
            "hash".into()
        })
        .err()
        .unwrap()
        .code,
        "POS_SOURCE_INVALID"
    );
    let mut ambiguous = foreign();
    ambiguous.pms_sales[0].room_charge_ids = vec!["room-1".into(), "room-2".into()];
    assert_eq!(
        assemble_day_report(
            "company",
            "branch",
            "2026-11-15",
            owned(),
            ambiguous,
            |_| "hash".into()
        )
        .err()
        .unwrap()
        .code,
        "POS_DAY_SOURCE_AMBIGUOUS"
    );
    let mut branch = foreign();
    branch.branch_exists = false;
    assert_eq!(
        assemble_day_report("company", "branch", "2026-11-15", owned(), branch, |_| {
            "hash".into()
        })
        .err()
        .unwrap()
        .code,
        "POS_NOT_FOUND"
    );
}

#[test]
fn day_receipt_identity_preserves_raw_order_and_legacy_guest_account_replay() {
    use erpx_pos_server::public::day_receipt::PosDayReceiptIdentity;
    // Golden captured from the retained JS canonicalGuestAccount and JSON.stringify.
    let raw = r###"{"2":"สอง","extra":{"folioId":"f","1":1e21,"z":-0},"branchId":"branch","businessDate":"2026-11-15","x":1.0}"###;
    let canonical = r###"{"user":"reviewer","assignment":"assignment","company":"company","branch":"branch","operation":"day.prepare","input":{"2":"สอง","extra":{"1":1e+21,"guestAccountId":"f","z":0},"branchId":"branch","businessDate":"2026-11-15","x":1}}"###;
    let legacy = r###"{"user":"reviewer","assignment":"assignment","company":"company","branch":"branch","operation":"day.prepare","input":{"2":"สอง","extra":{"1":1e+21,"folioId":"f","z":0},"branchId":"branch","businessDate":"2026-11-15","x":1}}"###;
    let hash = |v: &str| {
        if v == canonical {
            "fd1644a821d899d9f9073c2ee136755d840e067bf9ab7b4a997ee273302d4d2a".to_owned()
        } else if v == legacy {
            "de64346a9b5f349ae8433002ff54dded07cfa6f93f4ef17d7d1f8b5be03fefd2".to_owned()
        } else {
            "mismatch".to_owned()
        }
    };
    let command =
        PosDayReceiptIdentity::parse(&day_close_actor(), "day.prepare", "command-key-01", raw)
            .unwrap();
    assert_eq!(command.canonical_identity, canonical);
    assert_eq!(command.legacy_identity().unwrap(), legacy);
    let stored =
        r###"{"id":"close","state":"prepared","folioId":"legacy-id","extra":{"2":2,"1":1}}"###;
    assert_eq!(
        command
            .replay(
                "de64346a9b5f349ae8433002ff54dded07cfa6f93f4ef17d7d1f8b5be03fefd2",
                stored,
                hash
            )
            .unwrap()
            .as_str(),
        r###"{"id":"close","state":"prepared","guestAccountId":"legacy-id","extra":{"1":1,"2":2}}"###
    );
    assert_eq!(
        command
            .replay("different", stored, hash)
            .err()
            .unwrap()
            .code,
        "IDEMPOTENCY_CONFLICT"
    );
    let altered=PosDayReceiptIdentity::parse(&day_close_actor(),"day.prepare","command-key-01",r###"{"branchId":"branch","businessDate":"2026-11-15","2":"สอง","extra":{"folioId":"f","1":1e21,"z":-0},"x":1.0}"###).unwrap();
    assert_ne!(altered.canonical_identity, canonical);
    assert_eq!(
        altered
            .replay(
                "fd1644a821d899d9f9073c2ee136755d840e067bf9ab7b4a997ee273302d4d2a",
                stored,
                hash
            )
            .err()
            .unwrap()
            .code,
        "IDEMPOTENCY_CONFLICT"
    );
    assert!(PosDayReceiptIdentity::parse(&day_close_actor(), "day.prepare", "bad", raw).is_err());
}

#[test]
fn settings_save_requires_accounting_preparation_and_bounded_input() {
    let mut accounts = serde_json::Map::new();
    accounts.insert("chartId".into(), serde_json::json!("chart"));
    for name in [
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
    ] {
        accounts.insert(name.into(), serde_json::json!("account"));
    }
    let input = serde_json::json!({"enabled":true,"currency":"USD","timezone":"America/Los_Angeles","cashierDiscountBps":0,"accounts":accounts,"expectedVersion":0});
    let operation = PosOperation::parse("settings.save").unwrap();
    let request = command(operation, input.clone());
    let mut probe = Probe::default();
    let error = run(
        &mut probe,
        &mut Finance::default(),
        &mut Hospitality::default(),
        &request,
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_PERMISSION_REQUIRED");
    assert!(probe.calls.is_empty());
    for (field, invalid) in [
        ("currency", serde_json::json!("usd")),
        ("timezone", serde_json::json!("x".repeat(101))),
        ("expectedVersion", serde_json::json!(-1)),
        ("expectedVersion", serde_json::json!(i64::MAX)),
        ("cashierDiscountBps", serde_json::json!(10001)),
        ("accounts", serde_json::json!({"chartId":"chart"})),
    ] {
        let mut invalid_input = input.clone();
        invalid_input[field] = invalid;
        assert!(
            PosCommand::parse(
                operation,
                CommandKey::new("settings-save-invalid").unwrap(),
                &invalid_input
            )
            .is_err(),
            "{field}"
        );
    }
}

#[test]
fn register_save_requires_configuration_and_valid_native_setup_fields() {
    let operation = PosOperation::parse("register.save").unwrap();
    let input = serde_json::json!({"warehouseId":"warehouse","name":"Ezze","mode":"restaurant"});
    let request = command(operation, input.clone());
    let mut probe = Probe::default();
    assert_eq!(
        run(
            &mut probe,
            &mut Finance::default(),
            &mut Hospitality::default(),
            &request
        )
        .unwrap_err()
        .code,
        "POS_PERMISSION_REQUIRED"
    );
    assert!(probe.calls.is_empty());
    for (field, invalid) in [
        ("mode", serde_json::json!("other")),
        ("name", serde_json::json!(" ")),
        ("expectedVersion", serde_json::json!(-1)),
        ("expectedVersion", serde_json::json!(i64::MAX)),
        ("propertyId", serde_json::json!("hotel")),
    ] {
        let mut value = input.clone();
        value[field] = invalid;
        assert!(
            PosCommand::parse(
                operation,
                CommandKey::new("register-save-invalid").unwrap(),
                &value
            )
            .is_err(),
            "{field}"
        );
    }
}

#[test]
fn catalogue_setup_validates_options_and_keeps_master_menu_at_company_scope() {
    let operation = PosOperation::parse("catalog.save").unwrap();
    let input = serde_json::json!({"productId":"menu","kind":"service","station":"Counter","recipe":[],"modifiers":[],"taxInclusive":false,"expectedVersion":0});
    let request = command(operation, input.clone());
    let mut branch = actor();
    branch.permissions.push("pos.configure".into());
    let mut probe = Probe::default();
    assert_eq!(
        run_as(&branch, &mut probe, &request).unwrap_err().code,
        "POS_COMPANY_SETTINGS"
    );
    assert_eq!(probe.calls, vec!["digest", "receipt"]);
    assert_eq!(probe.audits, 0);
    let choice = serde_json::json!({"id":"one","name":"One","priceMinor":200,"ingredients":[]});
    let mut duplicate = input.clone();
    duplicate["modifiers"] = serde_json::json!([choice.clone(), choice.clone()]);
    let error = PosCommand::parse(
        operation,
        CommandKey::new("catalog-duplicate").unwrap(),
        &duplicate,
    )
    .unwrap_err();
    assert_eq!(error.code, "POS_MODIFIER_DUPLICATE");
    let mut grouped = input.clone();
    grouped["modifiers"] = serde_json::json!({"version":2,"groups":[{"id":"group","name":"Group","minSelections":1,"maxSelections":2,"choices":[choice]}]});
    assert!(
        PosCommand::parse(
            operation,
            CommandKey::new("catalog-grouped").unwrap(),
            &grouped
        )
        .is_ok()
    );
    grouped["modifiers"]["groups"][0]["minSelections"] = serde_json::json!(2);
    assert!(
        PosCommand::parse(
            operation,
            CommandKey::new("catalog-impossible").unwrap(),
            &grouped
        )
        .is_err()
    );
    let mut oversized = input.clone();
    oversized["kind"] = serde_json::json!("recipe");
    oversized["recipe"] = serde_json::json!([{"productId":"ingredient","quantityMilli":1000}]);
    oversized["modifiers"] = serde_json::json!([{"id":"extra","name":"Extra","priceMinor":0,"ingredients":vec![serde_json::json!({"productId":"ingredient","quantityMilli":1});31]}]);
    assert_eq!(
        PosCommand::parse(
            operation,
            CommandKey::new("catalog-ingredient-limit").unwrap(),
            &oversized
        )
        .unwrap_err()
        .code,
        "POS_MODIFIER_INVALID"
    );
    let mut image = input.clone();
    image["imageId"] = serde_json::json!("unverified-image");
    assert_eq!(
        PosCommand::parse(operation, CommandKey::new("catalog-image").unwrap(), &image)
            .unwrap_err()
            .code,
        "POS_IMAGE_SETUP_UNAVAILABLE"
    );
    let mut recipe = input.clone();
    recipe["kind"] = serde_json::json!("recipe");
    assert_eq!(
        PosCommand::parse(
            operation,
            CommandKey::new("catalog-recipe").unwrap(),
            &recipe
        )
        .unwrap_err()
        .code,
        "POS_RECIPE_REQUIRED"
    );
}

#[test]
fn counted_option_groups_validate_quantities_prices_and_ingredient_snapshots() {
    use erpx_pos_server::public::commands::{
        modifier_recipe_parts, parse_modifier_selections, select_modifiers,
    };
    let catalog=serde_json::json!({"version":2,"groups":[
        {"id":"base","name":"Base","minSelections":1,"maxSelections":1,"choices":[{"id":"rice","name":"Rice","priceMinor":0}]},
        {"id":"extras","name":"Extras","minSelections":0,"maxSelections":2,"choices":[{"id":"fish","name":"Fish","priceMinor":350,"maximumQuantity":2,"ingredients":[{"productId":"salmon","quantityMilli":200}]}]}
    ]}).to_string();
    let input = serde_json::json!([{"groupId":"base","choiceId":"rice","quantity":1},{"groupId":"extras","choiceId":"fish","quantity":2}]);
    let selected = parse_modifier_selections(Some(&input)).unwrap().unwrap();
    let snapshot = select_modifiers(&catalog, &[], Some(&selected)).unwrap();
    assert_eq!(snapshot.iter().map(|m| m.price_minor).sum::<i64>(), 700);
    assert_eq!(snapshot[1].value["priceMinor"], 350);
    assert_eq!(snapshot[1].value["quantity"], 2);
    assert_eq!(snapshot[1].value["groupName"], "Extras");
    let ingredients = modifier_recipe_parts(&snapshot).unwrap();
    assert_eq!(ingredients[0]["quantityMilli"], 400);
    for input in [
        serde_json::json!([]),
        serde_json::json!([{"choiceId":"unknown","quantity":1}]),
        serde_json::json!([{"groupId":"other","choiceId":"rice","quantity":1}]),
        serde_json::json!([{"choiceId":"rice","quantity":2}]),
    ] {
        let choices = parse_modifier_selections(Some(&input)).unwrap().unwrap();
        assert_eq!(
            select_modifiers(&catalog, &[], Some(&choices))
                .unwrap_err()
                .code,
            "POS_MODIFIER_INVALID"
        );
    }
    for input in [
        serde_json::json!([{"choiceId":"rice","quantity":0}]),
        serde_json::json!([{"choiceId":"rice","quantity":100}]),
        serde_json::json!([{"choiceId":"rice","quantity":1},{"choiceId":"rice","quantity":1}]),
    ] {
        assert_eq!(
            parse_modifier_selections(Some(&input)).unwrap_err().code,
            "POS_MODIFIER_INVALID"
        );
    }
    let legacy = select_modifiers(
        r#"[{"id":"extra","name":"Extra","priceMinor":100}]"#,
        &["extra".into()],
        None,
    )
    .unwrap();
    assert_eq!(legacy[0].price_minor, 100);
    assert_eq!(legacy[0].value["quantity"], 1);
}

#[test]
fn counted_line_edits_require_catalogue_guards_but_legacy_edits_preserve_their_shape() {
    let legacy = serde_json::json!({"id":"sale","expectedVersion":1,"lineId":"line","quantityMilli":1000,"discountMinor":0,"note":"No wasabi"});
    let parsed = PosCommand::parse(
        PosOperation::SaleUpdateLine,
        CommandKey::new("legacy-option-edit").unwrap(),
        &legacy,
    )
    .unwrap();
    let erpx_pos_server::public::commands::PosCommandInput::SaleUpdateLine(input) = parsed.input
    else {
        panic!("line input")
    };
    assert!(input.modifier_ids.is_none());
    assert!(input.modifier_selections.is_none());
    let mut edit = legacy;
    edit["modifierSelections"] = serde_json::json!([]);
    assert_eq!(
        PosCommand::parse(
            PosOperation::SaleUpdateLine,
            CommandKey::new("counted-option-edit").unwrap(),
            &edit
        )
        .unwrap_err()
        .code,
        "POS_CATALOG_CHANGED"
    );
    edit["expectedPriceMinor"] = serde_json::json!(1000);
    edit["expectedCatalogVersion"] = serde_json::json!(2);
    let parsed = PosCommand::parse(
        PosOperation::SaleUpdateLine,
        CommandKey::new("counted-option-edit").unwrap(),
        &edit,
    )
    .unwrap();
    let erpx_pos_server::public::commands::PosCommandInput::SaleUpdateLine(input) = parsed.input
    else {
        panic!("line input")
    };
    assert_eq!(input.expected_price_minor, Some(1000));
    assert_eq!(input.modifier_selections, Some(vec![]));
}

#[test]
fn captured_command_acknowledgements_roundtrip_strictly_and_do_not_cross_operations() {
    use erpx_pos_server::public::commands::{PosAcknowledgement as Ack, parse_receipt_result};
    for ack in [
        Ack::Prepared,
        Ack::AccountingApproved,
        Ack::PaymentCreated {
            sale_id: "sale".into(),
        },
        Ack::TransferVerified {
            sale_id: "sale".into(),
            bank_transaction_id: "bank".into(),
        },
        Ack::TransferCancelled {
            sale_id: "sale".into(),
        },
        Ack::SaleCompleted {
            invoice_id: Some("actual-invoice".into()),
        },
        Ack::SaleCompleted { invoice_id: None },
    ] {
        let result = PosResult::new("result".into(), Some(2)).acknowledged(ack);
        assert_eq!(
            parse_receipt_result(&result.to_wire().to_string()).unwrap(),
            result
        );
    }
    for raw in [
        r#"{"id":"sale","version":2,"state":"completed"}"#,
        r#"{"id":"sale","version":2,"invoiceId":"invoice"}"#,
        r#"{"id":"sale","version":2,"state":"completed","invoiceId":null,"saleId":"sale"}"#,
        r#"{"id":"sale","version":2,"state":"succeeded","saleId":"sale"}"#,
        r#"{"id":"sale","state":"prepared"}"#,
        r#"{"id":"sale","version":2,"state":"approved","unexpected":true}"#,
        r#"{"id":"sale","version":2,"saleId":""}"#,
    ] {
        assert_eq!(
            parse_receipt_result(raw).unwrap_err().code,
            "POS_SOURCE_INVALID"
        );
    }
    let request = command(
        PosOperation::PaymentCreate,
        serde_json::json!({"id":"sale","expectedVersion":1,"method":"cash","amountMinor":100,"tenderedMinor":100}),
    );
    assert!(!PosResult::new("payment".into(), Some(2)).acknowledges(&request));
    assert!(
        !PosResult::new("payment".into(), Some(2))
            .acknowledged(Ack::PaymentCreated {
                sale_id: "other".into()
            })
            .acknowledges(&request)
    );
    assert!(
        !PosResult::new("payment".into(), Some(2))
            .acknowledged(Ack::SaleCompleted { invoice_id: None })
            .acknowledges(&request)
    );
}

#[test]
fn accounting_prepare_keeps_its_original_operation_and_receipt_identity() {
    let mut accounts = serde_json::Map::new();
    accounts.insert("chartId".into(), serde_json::json!("chart"));
    for key in [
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
    ] {
        accounts.insert(key.into(), serde_json::json!("account"));
    }
    let value = serde_json::json!({"enabled":true,"currency":"USD","timezone":"America/Los_Angeles","cashierDiscountBps":0,"accounts":accounts,"expectedVersion":0});
    let prepare = command(
        PosOperation::parse("accounting.prepare").unwrap(),
        value.clone(),
    );
    let save = command(PosOperation::SettingsSave, value);
    assert_eq!(prepare.operation(), "accounting.prepare");
    assert_ne!(
        prepare.receipt_identity(&actor()),
        save.receipt_identity(&actor())
    );
    let mut seller = actor();
    seller.permissions = vec!["pos.approve".into(), "pos.sell".into()];
    assert_eq!(
        seller.require_accounting_approve(NOW).unwrap_err().code,
        "POS_PERMISSION_REQUIRED"
    );
    assert_eq!(
        seller.require_finance_approve(NOW).unwrap_err().code,
        "POS_PERMISSION_REQUIRED"
    );
    seller.permissions = vec!["pos.accounting.approve".into()];
    assert!(seller.require_accounting_approve(NOW).is_ok());
    assert!(seller.require_approve(NOW).is_err());
}

#[test]
fn menu_hours_use_inclusive_start_exclusive_end_and_previous_service_day_overnight() {
    use erpx_pos_server::public::commands::{
        PosMenuLocalTime as Local, PosMenuSchedule as Rule, PosMenuWeekday as Day,
        parse_menu_schedule_profiles,
    };
    let profiles=parse_menu_schedule_profiles(r#"{"happy-hour":{"availableFromLocal":"15:00","availableUntilLocal":"18:00","daysOfWeek":["mon","fri"],"demoDefault":true,"provenance":"Demo hours pending restaurant confirmation"}}"#).unwrap();
    let rule = Rule::parse(r#"{"profileId":"happy-hour"}"#).unwrap();
    for (day, minute, available) in [
        (Day::Fri, 899, false),
        (Day::Fri, 900, true),
        (Day::Fri, 1079, true),
        (Day::Fri, 1080, false),
        (Day::Sat, 960, false),
    ] {
        let status = rule
            .availability(
                &profiles,
                Some(Local {
                    weekday: day,
                    minute,
                }),
            )
            .unwrap();
        assert_eq!(status.available, available);
        assert!(status.demo_default);
        assert_eq!(status.provenance.len(), 1);
    }
    let overnight = Rule::parse(
        r#"{"availableFromLocal":"22:00","availableUntilLocal":"02:00","daysOfWeek":["fri"]}"#,
    )
    .unwrap();
    let empty = Default::default();
    for (day, minute, available) in [
        (Day::Fri, 1320, true),
        (Day::Sat, 119, true),
        (Day::Sat, 120, false),
        (Day::Sat, 1320, false),
        (Day::Fri, 60, false),
    ] {
        assert_eq!(
            overnight
                .availability(
                    &empty,
                    Some(Local {
                        weekday: day,
                        minute
                    })
                )
                .unwrap()
                .available,
            available
        );
    }
    assert!(!rule.availability(&empty, None).unwrap().available);
    assert!(
        Rule::parse("{}")
            .unwrap()
            .availability(&empty, None)
            .unwrap()
            .available
    );
    assert!(
        Rule::parse(r#"{"demoDefault":true,"provenance":"Demo price, pending confirmation"}"#)
            .unwrap()
            .availability(&empty, None)
            .unwrap()
            .demo_default
    );
}

#[test]
fn menu_schedule_parsers_reject_unknown_invalid_or_recursive_profile_configuration() {
    use erpx_pos_server::public::commands::{PosMenuSchedule, parse_menu_schedule_profiles};
    for raw in [
        "[]",
        r#"{"timezone":"UTC"}"#,
        r#"{"availableFromLocal":"24:00"}"#,
        r#"{"availableFromLocal":"15:00","availableUntilLocal":"15:00"}"#,
        r#"{"daysOfWeek":[]}"#,
        r#"{"daysOfWeek":["mon","mon"]}"#,
        r#"{"daysOfWeek":["monday"]}"#,
        r#"{"demoDefault":true}"#,
        r#"{"disabled":"true"}"#,
        r#"{"profileId":"../foreign"}"#,
    ] {
        assert_eq!(
            PosMenuSchedule::parse(raw).unwrap_err().code,
            "POS_SCHEDULE_INVALID",
            "{raw}"
        );
    }
    assert!(parse_menu_schedule_profiles(r#"{"a":{"profileId":"b"},"b":{}}"#).is_err());
    assert!(parse_menu_schedule_profiles(r#"{"unknown":null}"#).is_err());
}

#[test]
fn company_reviewer_journal_keeps_the_actual_shift_branch() {
    let mut probe = Probe::default();
    probe.shift = Some(PosShift {
        state: "closed".into(),
        counted_minor: Some(101000),
        expected_minor: Some(100000),
        variance_minor: Some(1000),
        closed_by: Some("cashier".into()),
        version: 2,
        ..shift("closed", 2)
    });
    let mut finance = Finance::default();
    let actor = company_actor();
    assert!(actor.branch_id.is_none());
    sqlx::test_block_on(execute_pos_command(
        &actor,
        &command(
            PosOperation::ShiftReview,
            serde_json::json!({"id":"shift","expectedVersion":2,"reason":"Company reviewer"}),
        ),
        &mut probe,
        None,
        None,
        &mut finance,
        &mut Inventory::default(),
        &mut Hospitality::default(),
        &mut Organization,
        NOW,
    ))
    .unwrap();
    assert_eq!(finance.branches, vec![Some("branch".into())]);
}

#[test]
fn stripe_completion_date_is_private_validated_and_bound_to_replay_identity() {
    use serde_json::json;

    let key = CommandKey::new("stripe-date-identity").unwrap();
    let actor = PosActor::system(HoldingId::new("h001").unwrap(), CompanyId::new("company").unwrap());
    let plain = PosCommand::parse(
        PosOperation::SaleComplete,
        key.clone(),
        &json!({"id":"sale","expectedVersion":1}),
    )
    .unwrap();
    let undated = PosCommand::for_stripe_sale_completion(key.clone(), "sale", 1, None).unwrap();
    assert_eq!(plain.receipt_identity(&actor), undated.receipt_identity(&actor));

    let dated = PosCommand::for_stripe_sale_completion(key.clone(), "sale", 1, Some("2028-02-29"))
        .unwrap();
    let changed = PosCommand::for_stripe_sale_completion(key.clone(), "sale", 1, Some("2028-03-01"))
        .unwrap();
    assert_ne!(dated.receipt_identity(&actor), undated.receipt_identity(&actor));
    assert_ne!(dated.receipt_identity(&actor), changed.receipt_identity(&actor));
    assert!(PosCommand::parse(
        PosOperation::SaleComplete,
        key.clone(),
        &json!({"id":"sale","expectedVersion":1,"accountingDate":"2028-02-29"}),
    )
    .is_err());
    for invalid in ["2027-02-29", "2028-04-31", "2028-01-00", "0000-01-01", "2028-1-01"] {
        assert_eq!(
            PosCommand::for_stripe_sale_completion(key.clone(), "sale", 1, Some(invalid))
                .unwrap_err()
                .code,
            "POS_STRIPE_ACCOUNTING_DATE_INVALID"
        );
    }
}

#[test]
fn stripe_completion_posts_on_accounting_date_and_preserves_sale_date_as_evidence() {
    let date = "2026-11-07";
    let command = PosCommand::for_stripe_sale_completion(
        CommandKey::new("stripe-completion-posting-date").unwrap(),
        "sale",
        1,
        Some(date),
    )
    .unwrap();
    let stock = [PosStockRow {
        warehouse_id: "warehouse".into(),
        product_id: "product".into(),
        quantity_milli: 1000,
        reserved_milli: 0,
        value_minor: 20,
    }];
    let mut probe = Probe {
        sale: Some(sale("payment_pending", 1)),
        paid_total: 10_700,
        stock_fulfillments: vec![PosFulfillmentStock {
            id: "fulfillment".into(),
            warehouse_id: "warehouse".into(),
            product_id: "product".into(),
            quantity_milli: 1000,
            kind: "stock".into(),
            recipe_json: r#"[{"productId":"product","quantityMilli":1000}]"#.into(),
            state: "draft".into(),
            reserved: false,
        }],
        ..Probe::default()
    };
    let mut finance = Finance::default();
    let mut inventory = Inventory::default();
    let user = actor();
    let denied = sqlx::test_block_on(execute_pos_command(
        &user,
        &command,
        &mut probe,
        None,
        Some(&stock),
        &mut finance,
        &mut inventory,
        &mut Hospitality::default(),
        &mut Organization,
        NOW,
    ))
    .unwrap_err();
    assert_eq!(denied.code, "POS_STRIPE_WORKER_REQUIRED");
    assert!(probe.calls.is_empty());

    let system = PosActor::system(user.holding_id, user.company_id);
    sqlx::test_block_on(execute_pos_command(
        &system,
        &command,
        &mut probe,
        None,
        Some(&stock),
        &mut finance,
        &mut inventory,
        &mut Hospitality::default(),
        &mut Organization,
        NOW,
    ))
    .unwrap();
    assert_eq!(inventory.calls, ["date:2026-11-07", "consume:1"]);
    assert_eq!(probe.stock_move_dates, [date]);
    assert_eq!(finance.calls[0], "period:2026-11-07");
    assert_eq!(finance.requests.len(), 3);
    assert!(finance.requests.iter().all(|journal| journal.business_date == date));
    assert_eq!(finance.invoice_dates, [date]);
    assert_eq!(finance.sale_money_dates, ["2026-11-06"]);
    assert_eq!(probe.sale_documents[0].business_date, "2026-11-06");
    assert_eq!(probe.sale_documents[0].invoice_date, date);
}

fn receipt_facts() -> (
    erpx_pos_server::public::commands::PosSaleDocumentRequest,
    serde_json::Value,
    Vec<serde_json::Value>,
    Vec<serde_json::Value>,
) {
    use serde_json::json;
    let request = erpx_pos_server::public::commands::PosSaleDocumentRequest {
        company_id: CompanyId::new("company").unwrap(),
        branch_id: RecordId::new("branch").unwrap(),
        sale_id: "sale".into(),
        invoice_id: "invoice".into(),
        party_id: None,
        currency: "USD".into(),
        business_date: "2027-01-15".into(),
        invoice_date: "2027-01-16".into(),
        subtotal_minor: 10400,
        discount_minor: 0,
        tax_minor: 728,
        total_minor: 11128,
        now: NOW,
    };
    let sale = json!({"id":"sale","company_id":"company","branch_id":"branch","party_id":null,"invoice_id":"invoice","state":"completed","number":"POS-1","currency":"USD","business_date":"2027-01-15","issuer_json":"{\"companyName\":\"Ezze\",\"registerName\":\"Main\"}","subtotal_minor":10400,"discount_minor":0,"tax_minor":728,"total_minor":11128});
    let lines = vec![
        json!({"id":"line","sale_id":"sale","name":"Sushi","quantity_milli":1000,"price_minor":10400,"subtotal_minor":10400,"tax_minor":728,"modifiers_json":"[{\"id\":\"extra\",\"name\":\"Salmon\",\"quantity\":2,\"priceMinor\":200,\"groupId\":\"roll\",\"groupName\":\"Roll choice\",\"ingredients\":[{\"productId\":\"private-fish\",\"quantityMilli\":100}]}]","recipe_json":"private"}),
    ];
    let payments = vec![
        json!({"id":"payment","sale_id":"sale","state":"succeeded","method":"cash","amount_minor":11128,"refunded_minor":0,"tendered_minor":12000,"provider_id":"private","finance_payment_id":"private"}),
    ];
    (request, sale, lines, payments)
}
#[test]
fn immutable_sale_document_preserves_counted_options_money_and_public_fields_only() {
    use erpx_pos_server::public::commands::build_pos_sale_document;
    let (request, sale, lines, payments) = receipt_facts();
    let snapshot = build_pos_sale_document(&request, sale, lines, payments, None).unwrap();
    assert_eq!(snapshot["schema"], 1);
    assert_eq!(snapshot["currency"], "USD");
    assert_eq!(snapshot["businessDate"], "2027-01-15");
    assert_eq!(snapshot["totalMinor"], 11128);
    assert_eq!(snapshot["issuer"]["companyName"], "Ezze");
    let choices: serde_json::Value =
        serde_json::from_str(snapshot["lines"][0]["modifiers_json"].as_str().unwrap()).unwrap();
    assert_eq!(choices[0]["quantity"], 2);
    assert_eq!(choices[0]["groupName"], "Roll choice");
    let raw = snapshot.to_string();
    for private in [
        "ingredients",
        "recipe_json",
        "provider_id",
        "finance_payment_id",
        "private-fish",
    ] {
        assert!(!raw.contains(private), "Receipt leaked {private}");
    }
}
#[test]
fn immutable_sale_document_rejects_foreign_customer_unpaid_or_mismatched_owner_rows() {
    use erpx_pos_server::public::commands::build_pos_sale_document;
    let (mut request, sale, lines, payments) = receipt_facts();
    request.party_id = Some("customer".into());
    assert!(
        build_pos_sale_document(
            &request,
            sale.clone(),
            lines.clone(),
            payments.clone(),
            None
        )
        .is_err()
    );
    let mut assigned = sale.clone();
    assigned["party_id"] = serde_json::json!("customer");
    let customer = serde_json::json!({"id":"customer","company_id":"foreign","name":"Private"});
    assert!(
        build_pos_sale_document(
            &request,
            assigned.clone(),
            lines.clone(),
            payments.clone(),
            Some(customer)
        )
        .is_err()
    );
    let customer = serde_json::json!({"id":"customer","company_id":"company","name":"Guest"});
    assert!(
        build_pos_sale_document(
            &request,
            assigned.clone(),
            lines.clone(),
            payments.clone(),
            Some(customer.clone())
        )
        .is_ok()
    );
    let mut unpaid = payments;
    unpaid[0]["amount_minor"] = serde_json::json!(11127);
    assert!(
        build_pos_sale_document(
            &request,
            assigned.clone(),
            lines.clone(),
            unpaid,
            Some(customer.clone())
        )
        .is_err()
    );
    let mut wrong_lines = lines;
    wrong_lines[0]["tax_minor"] = serde_json::json!(727);
    assert!(
        build_pos_sale_document(&request, assigned, wrong_lines, vec![], Some(customer)).is_err()
    );
}

fn reviewed_service_policy() -> erpx_pos_server::public::commands::PosServicePolicy {
    use erpx_pos_server::public::commands::PosServicePolicy;
    PosServicePolicy {
        enabled: true,
        revenue_account_id: Some("service-charge-revenue".into()),
        ..PosServicePolicy::default()
    }
}
#[test]
fn mandatory_gratuity_uses_guest_threshold_net_items_and_per_bill_rounding() {
    use erpx_pos_server::public::commands::{
        PosChargeBase, PosChargeRounding, service_charge_amounts,
    };
    let mut policy = reviewed_service_policy();
    assert_eq!(
        service_charge_amounts(&policy, 10000, 875, 5, "dine_in")
            .unwrap()
            .total_minor,
        0
    );
    let charge = service_charge_amounts(&policy, 10000, 875, 6, "dine_in").unwrap();
    assert_eq!(
        (
            charge.base_minor,
            charge.subtotal_minor,
            charge.tax_minor,
            charge.total_minor
        ),
        (10000, 1800, 0, 1800)
    );
    assert_eq!(
        service_charge_amounts(&policy, 10000, 875, 6, "takeaway")
            .unwrap()
            .total_minor,
        0
    );
    assert_eq!(
        service_charge_amounts(&policy, 103, 0, 6, "dine_in")
            .unwrap()
            .total_minor,
        19
    );
    policy.rounding = PosChargeRounding::Down;
    assert_eq!(
        service_charge_amounts(&policy, 103, 0, 6, "dine_in")
            .unwrap()
            .total_minor,
        18
    );
    policy.rounding = PosChargeRounding::HalfUp;
    policy.base = PosChargeBase::NetItemsIncludingTax;
    assert_eq!(
        service_charge_amounts(&policy, 10000, 875, 6, "dine_in")
            .unwrap()
            .total_minor,
        1958
    );
}
#[test]
fn service_charge_tax_is_explicit_and_never_changes_the_charge_base() {
    use erpx_pos_server::public::commands::service_charge_amounts;
    let mut policy = reviewed_service_policy();
    policy.tax_bps = 875;
    let exclusive = service_charge_amounts(&policy, 10000, 875, 6, "dine_in").unwrap();
    assert_eq!(
        (
            exclusive.subtotal_minor,
            exclusive.tax_minor,
            exclusive.total_minor
        ),
        (1800, 158, 1958)
    );
    policy.tax_inclusive = true;
    let inclusive = service_charge_amounts(&policy, 10000, 875, 6, "dine_in").unwrap();
    assert_eq!(
        (
            inclusive.subtotal_minor,
            inclusive.tax_minor,
            inclusive.total_minor
        ),
        (1655, 145, 1800)
    );
    assert_eq!(inclusive.base_minor, 10000);
}
#[test]
fn pricing_policy_rejects_unreviewable_accounts_unknown_fields_and_unsafe_money() {
    use erpx_pos_server::public::commands::{PosServicePolicy, service_charge_amounts};
    let mut policy = reviewed_service_policy();
    policy.revenue_account_id = None;
    assert!(policy.validate().is_err());
    policy = reviewed_service_policy();
    assert!(service_charge_amounts(&policy, 9_007_199_254_740_991, 0, 6, "dine_in").is_err());
    assert!(service_charge_amounts(&policy, 100, 0, 101, "dine_in").is_err());
    assert!(service_charge_amounts(&policy, 100, 0, 6, "unknown").is_err());
    let mut json = serde_json::to_value(&policy).unwrap();
    json["callerFeeMinor"] = serde_json::json!(0);
    assert!(PosServicePolicy::parse(&json.to_string()).is_err());
    let disabled = PosServicePolicy::default();
    assert_eq!(disabled.substitution_fee(), None);
}
fn service_refund_basis(
    subtotal: i64,
    tax: i64,
    original: i64,
) -> erpx_pos_server::public::commands::PosRefundChargeBasis {
    use erpx_pos_server::public::commands::{
        PosRefundChargeBasis, PosSaleCharge, PosServiceChargeAmounts,
    };
    PosRefundChargeBasis {
        charge: PosSaleCharge {
            sale_id: "sale".into(),
            policy: reviewed_service_policy(),
            guest_count: 6,
            label: "Mandatory gratuity (18%)".into(),
            amounts: PosServiceChargeAmounts {
                base_minor: original,
                subtotal_minor: subtotal,
                tax_minor: tax,
                total_minor: subtotal + tax,
            },
        },
        original_menu_minor: original,
        reserved_menu_minor: 0,
        reserved_charge_subtotal_minor: 0,
        reserved_charge_tax_minor: 0,
    }
}
#[test]
fn service_charge_refunds_keep_the_last_cent_after_an_earlier_request_is_rejected() {
    use erpx_pos_server::public::commands::refund_service_charge;
    let mut basis = service_refund_basis(18, 1, 100);
    // A surviving later request reserved a cent while an earlier request was
    // still present. Its cent remains real after that earlier request rejects.
    basis.reserved_menu_minor = 2;
    basis.reserved_charge_subtotal_minor = 1;
    let remaining = refund_service_charge(&basis, 98).unwrap();
    assert_eq!(
        (
            remaining.subtotal_minor,
            remaining.tax_minor,
            remaining.total_minor
        ),
        (17, 1, 18)
    );
    assert!(refund_service_charge(&basis, 99).is_err());
}
#[test]
fn complete_partial_returns_allocate_every_posted_charge_cent_exactly_once() {
    use erpx_pos_server::public::commands::refund_service_charge;
    for amount in 0..=100 {
        let mut basis = service_refund_basis(amount, 7, 100);
        for quantity in [1, 32, 33, 34] {
            let refund = refund_service_charge(&basis, quantity).unwrap();
            basis.reserved_menu_minor += quantity;
            basis.reserved_charge_subtotal_minor += refund.subtotal_minor;
            basis.reserved_charge_tax_minor += refund.tax_minor;
        }
        assert_eq!(basis.reserved_charge_subtotal_minor, amount);
        assert_eq!(basis.reserved_charge_tax_minor, 7);
    }
}

#[test]
fn substitution_fee_replaces_real_ingredients_and_keeps_ordinary_choices_free() {
    use erpx_pos_server::public::commands::{
        PosModifierSelection, apply_modifiers_to_recipe, select_modifiers_with_policy,
    };
    let raw=serde_json::json!({"version":2,"substitutionsAllowed":true,"groups":[{"id":"protein","name":"Protein","minSelections":1,"maxSelections":1,"choices":[{"id":"normal","name":"Standard fish","priceMinor":0,"maximumQuantity":1,"ingredients":[]},{"id":"replace","name":"Vegetable replacement","priceMinor":999,"maximumQuantity":1,"substitution":true,"replacesProductIds":["fish"],"ingredients":[{"productId":"vegetables","quantityMilli":150}]}]}]}).to_string();
    let choice = |id: &str| {
        vec![PosModifierSelection {
            group_id: Some("protein".into()),
            choice_id: id.into(),
            quantity: 1,
        }]
    };
    let base = vec![
        serde_json::json!({"productId":"fish","quantityMilli":100}),
        serde_json::json!({"productId":"rice","quantityMilli":200}),
    ];
    let normal =
        select_modifiers_with_policy(&raw, &[], Some(&choice("normal")), Some(200)).unwrap();
    assert_eq!(normal[0].price_minor, 0);
    assert_eq!(
        apply_modifiers_to_recipe(base.clone(), &normal).unwrap(),
        base
    );
    let replacement =
        select_modifiers_with_policy(&raw, &[], Some(&choice("replace")), Some(200)).unwrap();
    assert_eq!(replacement[0].price_minor, 200);
    assert_eq!(replacement[0].value["priceMinor"], 200);
    assert_eq!(
        apply_modifiers_to_recipe(base, &replacement).unwrap(),
        vec![
            serde_json::json!({"productId":"rice","quantityMilli":200}),
            serde_json::json!({"productId":"vegetables","quantityMilli":150})
        ]
    );
    assert!(select_modifiers_with_policy(&raw, &[], Some(&choice("replace")), None).is_err());
    let mut disabled: serde_json::Value = serde_json::from_str(&raw).unwrap();
    disabled["substitutionsAllowed"] = serde_json::Value::Bool(false);
    assert!(
        select_modifiers_with_policy(
            &disabled.to_string(),
            &[],
            Some(&choice("replace")),
            Some(200)
        )
        .is_err()
    );
}
#[test]
fn substitution_cannot_remove_missing_or_twice_replaced_ingredients() {
    use erpx_pos_server::public::commands::{SelectedPosModifier, apply_modifiers_to_recipe};
    let choice = SelectedPosModifier {
        value: serde_json::json!({"substitution":true,"replacesProductIds":["fish"],"ingredients":[{"productId":"vegetables","quantityMilli":150}]}),
        price_minor: 200,
        quantity: 1,
    };
    assert!(
        apply_modifiers_to_recipe(
            vec![serde_json::json!({"productId":"rice","quantityMilli":100})],
            &[choice.clone()]
        )
        .is_err()
    );
    assert!(
        apply_modifiers_to_recipe(
            vec![serde_json::json!({"productId":"fish","quantityMilli":100})],
            &[choice.clone(), choice]
        )
        .is_err()
    );
}

#[test]
fn configured_substitutions_can_be_paused_without_losing_the_replacement_recipe() {
    let input = serde_json::json!({"productId":"menu","kind":"recipe","station":"Kitchen","recipe":[{"productId":"fish","quantityMilli":100}],"modifiers":{"version":2,"substitutionsAllowed":false,"groups":[{"id":"protein","name":"Protein","minSelections":0,"maxSelections":1,"choices":[{"id":"vegetable","name":"Vegetable replacement","priceMinor":0,"maximumQuantity":1,"substitution":true,"replacesProductIds":["fish"],"ingredients":[{"productId":"vegetables","quantityMilli":150}]}]}]},"taxInclusive":false,"expectedVersion":1});
    assert!(
        PosCommand::parse(
            PosOperation::CatalogSave,
            CommandKey::new("pause-substitution-menu").unwrap(),
            &input
        )
        .is_ok()
    );
    let mut bad = input.clone();
    bad["modifiers"]["groups"][0]["choices"][0]["replacesProductIds"] =
        serde_json::json!(["missing-base"]);
    assert!(
        PosCommand::parse(
            PosOperation::CatalogSave,
            CommandKey::new("bad-paused-substitution-menu").unwrap(),
            &bad
        )
        .is_err()
    );
    use erpx_pos_server::public::commands::{PosModifierSelection, select_modifiers_with_policy};
    let selected = [PosModifierSelection {
        group_id: Some("protein".into()),
        choice_id: "vegetable".into(),
        quantity: 1,
    }];
    assert!(
        select_modifiers_with_policy(
            &input["modifiers"].to_string(),
            &[],
            Some(&selected),
            Some(200)
        )
        .is_err()
    );
}

fn food(state: &str) -> PosKitchenFulfillment {
    PosKitchenFulfillment{id:"food".into(),company_id:"company".into(),branch_id:"branch".into(),warehouse_id:"warehouse".into(),quantity_milli:2000,kind:"recipe".into(),state:state.into(),recipe_json:r#"[{"productId":"rice","quantityMilli":250},{"productId":"rice","quantityMilli":250}]"#.into(),accounts_json:r#"{"chartId":"frozen-chart","wip":"frozen-wip","inventory":"frozen-inventory","cogs":"frozen-cogs","waste":"frozen-waste"}"#.into(),currency:"USD".into(),business_date:"2026-11-06".into(),cost_minor:0,reserved:state=="queued",version:1,property_ids:vec![],creator_ids:vec!["cashier".into()],starter_id:Some("cook".into()),paid_unreturned:false}
}
fn kitchen_run(
    p: &mut Probe,
    f: &mut Finance,
    operation: PosOperation,
    stock: &[PosStockRow],
) -> Result<PosResult, BusinessError> {
    let mut a = actor();
    a.permissions.push("pos.kitchen".into());
    let cmd = command(
        operation,
        serde_json::json!({"id":"food","expectedVersion":1,"reason":"Customer cancellation"}),
    );
    sqlx::test_block_on(execute_pos_command(
        &a,
        &cmd,
        p,
        None,
        Some(stock),
        f,
        &mut Inventory::default(),
        &mut Hospitality::default(),
        &mut Organization,
        NOW,
    ))
}
#[test]
fn kitchen_start_uses_its_last_reserved_stock_and_combines_duplicate_recipe_parts() {
    let mut p = Probe::default();
    p.kitchen = Some(food("queued"));
    p.reservations = vec![PosFulfillmentReservation {
        warehouse_id: "warehouse".into(),
        product_id: "rice".into(),
        quantity_milli: 1000,
    }];
    let mut f = Finance::default();
    let result = kitchen_run(
        &mut p,
        &mut f,
        PosOperation::KitchenStart,
        &[PosStockRow {
            warehouse_id: "warehouse".into(),
            product_id: "rice".into(),
            quantity_milli: 1000,
            reserved_milli: 1000,
            value_minor: 333,
        }],
    )
    .unwrap();
    assert_eq!(
        result.to_wire(),
        serde_json::json!({"id":"food","version":2,"state":"preparing"})
    );
    assert_eq!(p.kitchen_moves.len(), 1);
    assert_eq!(p.kitchen_moves[0].quantity_milli, 1000);
    assert_eq!(p.kitchen_moves[0].expected_value_minor, 333);
    let journal = &f.requests[0];
    assert_eq!(journal.business_date, "2026-11-06");
    assert_eq!(journal.currency, "USD");
    assert_eq!(journal.chart_id, "frozen-chart");
    assert_eq!(journal.lines[0].account_id, "frozen-wip");
    assert_eq!(journal.lines[1].account_id, "frozen-inventory");
    assert_eq!(journal.lines[0].debit, 333);
    assert_eq!(journal.lines[1].credit, 333);
    assert!(!p.kitchen.as_ref().unwrap().reserved);
}
#[test]
fn kitchen_start_rejects_missing_mismatched_and_other_reserved_stock() {
    for (own, reserved) in [(0, 1000), (999, 1000), (1000, 1001)] {
        let mut p = Probe::default();
        p.kitchen = Some(food("queued"));
        if own > 0 {
            p.reservations.push(PosFulfillmentReservation {
                warehouse_id: "warehouse".into(),
                product_id: "rice".into(),
                quantity_milli: own,
            });
        }
        let mut f = Finance::default();
        assert!(
            kitchen_run(
                &mut p,
                &mut f,
                PosOperation::KitchenStart,
                &[PosStockRow {
                    warehouse_id: "warehouse".into(),
                    product_id: "rice".into(),
                    quantity_milli: 1000,
                    reserved_milli: reserved,
                    value_minor: 333
                }]
            )
            .is_err()
        );
        assert!(p.kitchen_moves.is_empty());
        assert!(f.requests.is_empty());
        assert_eq!(p.kitchen.unwrap().state, "queued");
    }
}
#[test]
fn kitchen_waste_requires_unpaid_or_fully_refunded_food_and_independent_person() {
    for (paid, creator, starter) in [
        (true, "cashier", "cook"),
        (false, "manager", "cook"),
        (false, "cashier", "manager"),
    ] {
        let mut p = Probe::default();
        let mut food = food("ready");
        food.cost_minor = 333;
        food.paid_unreturned = paid;
        food.creator_ids = vec![creator.into()];
        food.starter_id = Some(starter.into());
        p.kitchen = Some(food);
        let mut f = Finance::default();
        let error = kitchen_run(&mut p, &mut f, PosOperation::KitchenCancel, &[]).unwrap_err();
        assert_eq!(
            error.code,
            if paid {
                "POS_REFUND_REQUIRED"
            } else {
                "POS_INDEPENDENT_REVIEW"
            }
        );
        assert!(f.requests.is_empty());
    }
    for (state, credit) in [("ready", "frozen-wip"), ("delivered", "frozen-cogs")] {
        let mut p = Probe::default();
        let mut food = food(state);
        food.cost_minor = 333;
        p.kitchen = Some(food);
        let mut f = Finance::default();
        kitchen_run(&mut p, &mut f, PosOperation::KitchenCancel, &[]).unwrap();
        assert_eq!(f.requests[0].lines[0].account_id, "frozen-waste");
        assert_eq!(f.requests[0].lines[1].account_id, credit);
        assert_eq!(p.kitchen.unwrap().state, "cancelled");
    }
}
#[test]
fn kitchen_receipts_require_original_state_id_and_next_version() {
    use erpx_pos_server::public::commands::parse_receipt_result;
    let cmd = command(
        PosOperation::KitchenStart,
        serde_json::json!({"id":"food","expectedVersion":3}),
    );
    for (wire, valid) in [
        (r#"{"id":"food","version":4,"state":"preparing"}"#, true),
        (r#"{"id":"food","version":4}"#, false),
        (r#"{"id":"other","version":4,"state":"preparing"}"#, false),
        (r#"{"id":"food","version":5,"state":"preparing"}"#, false),
        (r#"{"id":"food","version":4,"state":"ready"}"#, false),
    ] {
        assert_eq!(
            parse_receipt_result(wire)
                .map(|r| r.acknowledges(&cmd))
                .unwrap_or(false),
            valid
        );
    }
}
#[test]
fn kitchen_cancel_rejects_reasonless_unknown_fields_and_invalid_versions() {
    for value in [
        serde_json::json!({"id":"food","expectedVersion":1}),
        serde_json::json!({"id":"food","expectedVersion":1,"reason":"ok","guests":6}),
        serde_json::json!({"id":"food","expectedVersion":9007199254740991_i64,"reason":"Cancel"}),
    ] {
        assert!(
            PosCommand::parse(
                PosOperation::KitchenCancel,
                CommandKey::new("kitchen-invalid").unwrap(),
                &value
            )
            .is_err()
        );
    }
}
