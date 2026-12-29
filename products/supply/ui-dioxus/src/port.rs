use std::collections::HashSet;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{
    data_envelope, error_code, error_message, escape, json_value, public_headers, text_of,
    valid_command_key,
};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rfq {
    pub id: String,
    pub title: String,
    pub status: String,
    pub currency: String,
    pub needed_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bill {
    pub id: String,
    pub reference: String,
    pub supplier: String,
    pub order_number: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillAccount {
    pub id: String,
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillDetail {
    pub bill: Bill,
    pub order_id: String,
    pub version: i64,
    pub can_review: bool,
    pub can_prepare: bool,
    pub quantity_matches: bool,
    pub price_variance: bool,
    pub fulfillment_id: String,
    pub fulfillment_version: i64,
    pub invoice_date: String,
    pub due_date: String,
    pub invoice_id: Option<String>,
    pub receipt_count: i64,
    pub variance_account_id: Option<String>,
    pub accounts: Vec<BillAccount>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillDecisionInput {
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub variance_account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillDecisionReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillInvoiceReceipt {
    pub id: String,
    pub invoice_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureReceiptRef {
    pub fulfillment_id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillCaptureLine {
    pub fulfillment_line_id: String,
    pub quantity: String,
    pub price: String,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillCaptureInput {
    pub receipts: Vec<CaptureReceiptRef>,
    pub reference: String,
    pub invoice_date: String,
    pub due_date: String,
    pub evidence: String,
    pub lines: Vec<BillCaptureLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillCaptureReceipt {
    pub id: String,
    pub version: i64,
    pub receipt_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyEvent {
    pub id: String,
    pub company_id: String,
    pub version: i64,
    pub previous_mode: String,
    pub matching_mode: String,
    pub actor_id: String,
    pub reason: String,
    pub created_at: i64,
    pub actor_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyView {
    pub matching_mode: String,
    pub version: i64,
    pub updated_by_name: Option<String>,
    pub updated_at: Option<i64>,
    pub can_manage: bool,
    pub events: Vec<BillPolicyEvent>,
    pub company_id: String,
    pub purchase: Option<BillPolicyPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyInput {
    pub matching_mode: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyReceipt {
    pub id: String,
    pub version: i64,
    pub matching_mode: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReqProgressState {
    Complete,
    Current,
    Waiting,
    Blocked,
}

impl ReqProgressState {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReqProgressState::Complete => "complete",
            ReqProgressState::Current => "current",
            ReqProgressState::Waiting => "waiting",
            ReqProgressState::Blocked => "blocked",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReqProgressStep {
    pub id: String,
    pub label: String,
    pub state: ReqProgressState,
    pub detail: String,
    pub href: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionProgress {
    pub steps: Vec<ReqProgressStep>,
    pub completed: i64,
    pub total: i64,
    pub can_purchase: bool,
    pub can_finance: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqPage {
    pub items: Vec<Rfq>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPage {
    pub items: Vec<Bill>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Availability {
    pub warehouse_id: String,
    pub product_id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub warehouse_name: String,
    pub quantity_milli: i64,
    pub reserved_milli: i64,
    pub quarantined_milli: i64,
    pub in_transit_milli: i64,
    pub value_minor: i64,
    pub version: i64,
    pub available_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailabilityPage {
    pub items: Vec<Availability>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockRegisterLot {
    pub id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub sku: String,
    pub tracking_mode: String,
    pub warehouse_name: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: Option<String>,
    pub expiry_date: Option<String>,
    pub status: String,
    pub quantity_milli: i64,
    pub value_minor: i64,
    pub version: i64,
    pub quality_hold_milli: i64,
    pub quality_status: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockRegisterCount {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub count_date: String,
    pub reason: String,
    pub warehouse_id: String,
    pub warehouse_name: String,
    pub net_value_minor: i64,
    pub posted_at: Option<i64>,
    pub journal_id: Option<String>,
    pub initial_physical_source: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockRegisterTotals {
    pub tracked_quantity_milli: i64,
    pub tracked_value_minor: i64,
    pub lot_quantity_milli: i64,
    pub lot_value_minor: i64,
    pub consistent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockRegister {
    pub stock: Vec<Availability>,
    pub lots: Vec<StockRegisterLot>,
    pub counts: Vec<StockRegisterCount>,
    pub totals: StockRegisterTotals,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Movement {
    pub id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub sku: String,
    pub warehouse_name: String,
    pub quantity_milli: i64,
    pub value_minor: i64,
    pub movement_date: String,
    pub source_type: String,
    pub source_id: String,
    pub order_number: String,
    pub fulfillment_date: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovementPage {
    pub items: Vec<Movement>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCreateLine {
    pub product_id: String,
    pub quantity: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCreateInput {
    pub title: String,
    pub warehouse_id: String,
    pub needed_date: String,
    pub demand_evidence: String,
    pub lines: Vec<RfqCreateLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqDetailLine {
    pub id: String,
    pub product_id: String,
    pub description: String,
    pub unit: String,
    pub quantity_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCurrentOffer {
    pub id: String,
    pub supplier_name: String,
    pub reference: String,
    pub valid_until: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqDetail {
    pub rfq: Rfq,
    pub version: i64,
    pub selected_offer_id: Option<String>,
    pub source_blocked: bool,
    pub can_prepare: bool,
    pub can_approve: bool,
    pub can_cancel: Option<bool>,
    pub lines: Vec<RfqDetailLine>,
    pub current: Vec<RfqCurrentOffer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqSupplierOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqSupplierOptions {
    pub items: Vec<RfqSupplierOption>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqOfferLineInput {
    pub line_id: String,
    pub price: String,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqOfferInput {
    pub expected_version: i64,
    pub supplier_id: String,
    pub reference: String,
    pub evidence: String,
    pub arrival_date: String,
    pub valid_until: String,
    pub lines: Vec<RfqOfferLineInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqTransitionInput {
    pub action: String,
    pub expected_version: i64,
    pub offer_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RfqActInput {
    Offer(RfqOfferInput),
    Transition(RfqTransitionInput),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqActReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCount {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub warehouse_name: String,
    pub count_date: String,
    pub reason: String,
    pub net_value_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountLine {
    pub product_id: String,
    pub description: String,
    pub unit: String,
    pub snapshot_quantity_milli: i64,
    pub counted_quantity_milli: i64,
    pub snapshot_value_minor: i64,
    pub counted_value_minor: i64,
    pub snapshot_version: i64,
    pub current_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountLotLine {
    pub id: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub source_lot_id: Option<String>,
    pub snapshot_quantity_milli: i64,
    pub counted_quantity_milli: i64,
    pub snapshot_value_minor: i64,
    pub counted_value_minor: i64,
    pub snapshot_version: i64,
    pub current_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountDecision {
    pub id: String,
    pub action: String,
    pub actor_name: String,
    pub reason: String,
    pub reviewed_version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountHistoryEntry {
    pub id: String,
    pub action: String,
    pub actor_name: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountDetail {
    pub count: StockCount,
    pub currency: String,
    pub quality_hold_id: Option<String>,
    pub lines: Vec<StockCountLine>,
    pub lot_lines: Vec<StockCountLotLine>,
    pub decisions: Vec<StockCountDecision>,
    pub history: Vec<StockCountHistoryEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountPage {
    pub items: Vec<StockCount>,
    pub next_cursor: Option<String>,
    pub previous_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StockCountPageQuery {
    pub q: String,
    pub status: String,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountTransitionInput {
    pub action: String,
    pub expected_version: i64,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountTransitionReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountWarehouseOption {
    pub id: String,
    pub name: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountProductOption {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountStockOption {
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub value_minor: i64,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountOptions {
    pub warehouses: Vec<CountWarehouseOption>,
    pub products: Vec<CountProductOption>,
    pub stock: Vec<CountStockOption>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountSaveAllocation {
    pub lot_id: Option<String>,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: Option<String>,
    pub expiry_date: Option<String>,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountSaveLine {
    pub product_id: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
    pub allocations: Vec<StockCountSaveAllocation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountSaveInput {
    pub warehouse_id: String,
    pub count_date: String,
    pub reason: String,
    pub expected_version: Option<i64>,
    pub lines: Vec<StockCountSaveLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountSaveReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountSaveSeedLot {
    pub lot_id: Option<String>,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: Option<String>,
    pub expiry_date: Option<String>,
    pub counted_quantity_milli: i64,
    pub unit_cost_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountSaveSeedLine {
    pub product_id: String,
    pub counted_quantity_milli: i64,
    pub unit_cost_minor: Option<i64>,
    pub lots: Vec<StockCountSaveSeedLot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountSaveSeed {
    pub warehouse_id: String,
    pub lines: Vec<StockCountSaveSeedLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseOrder {
    pub id: String,
    pub number: String,
    pub supplier_name: String,
    pub state: String,
    pub currency: String,
    pub due_date: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseLine {
    pub id: String,
    pub product_id: String,
    pub description: String,
    pub sku: String,
    pub quantity_milli: i64,
    pub fulfilled_milli: i64,
    pub outstanding_milli: i64,
    pub unconfirmed_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseDetail {
    pub order: PromiseOrder,
    pub lines: Vec<PromiseLine>,
    pub can_record: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseHistoryEntry {
    pub id: String,
    pub order_id: String,
    pub order_version: i64,
    pub kind: String,
    pub confirmation_date: String,
    pub supplier_reference: String,
    pub evidence: String,
    pub recorded_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseScheduleLine {
    pub id: String,
    pub promise_id: String,
    pub order_line_id: String,
    pub ordinal: i64,
    pub quantity_milli: i64,
    pub fulfilled_snapshot_milli: i64,
    pub promised_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseOpenLine {
    pub id: String,
    pub promise_id: String,
    pub order_line_id: String,
    pub ordinal: i64,
    pub quantity_milli: i64,
    pub fulfilled_snapshot_milli: i64,
    pub promised_date: String,
    pub description: String,
    pub remaining_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseHistory {
    pub order_id: String,
    pub history: Vec<PromiseHistoryEntry>,
    pub schedule: Vec<PromiseScheduleLine>,
    pub open: Vec<PromiseOpenLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseRecordLine {
    pub order_line_id: String,
    pub quantity: String,
    pub promised_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseRecordInput {
    pub expected_version: i64,
    pub kind: String,
    pub confirmation_date: String,
    pub supplier_reference: String,
    pub evidence: String,
    pub lines: Vec<PromiseRecordLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub transfer_date: String,
    pub reason: String,
    pub total_value_minor: i64,
    pub currency: String,
    pub source_warehouse_id: String,
    pub source_warehouse_name: String,
    pub target_warehouse_id: String,
    pub target_warehouse_name: String,
    pub delivery_mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferPage {
    pub items: Vec<Transfer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferTransitionInput {
    pub action: String,
    pub expected_version: i64,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferTransitionReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferSaveAllocation {
    pub lot_id: String,
    pub quantity: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferSaveLine {
    pub product_id: String,
    pub quantity: String,
    pub allocations: Vec<TransferSaveAllocation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferSaveInput {
    pub source_warehouse_id: String,
    pub target_warehouse_id: String,
    pub transfer_date: String,
    pub delivery_mode: String,
    pub arrival_due_date: Option<String>,
    pub reason: String,
    pub lines: Vec<TransferSaveLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferSaveReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferStockOption {
    pub warehouse_id: String,
    pub product_id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub quantity_milli: i64,
    pub available_milli: i64,
    pub value_minor: i64,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferLotOption {
    pub id: String,
    pub product_id: String,
    pub warehouse_id: String,
    pub tracking_mode: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub expiry_date: Option<String>,
    pub quantity_milli: i64,
    pub value_minor: i64,
    pub quality_held: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferOptions {
    pub warehouses: Vec<CountWarehouseOption>,
    pub sources: Vec<CountWarehouseOption>,
    pub stock: Vec<TransferStockOption>,
    pub lots: Vec<TransferLotOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transit {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub transfer_id: String,
    pub source_name: String,
    pub target_name: String,
    pub due_date: String,
    pub currency: String,
    pub dispatch_date: Option<String>,
    pub tracking_reference: Option<String>,
    pub pending_losses: i64,
    pub receivable_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitPage {
    pub items: Vec<Transit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitLine {
    pub id: String,
    pub product_id: String,
    pub sku: String,
    pub name: String,
    pub tracking_mode: String,
    pub quantity_milli: i64,
    pub received_milli: i64,
    pub lost_milli: i64,
    pub pending_loss_milli: i64,
    pub value_minor: i64,
    pub settled_value_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitLot {
    pub id: String,
    pub transit_line_id: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub expiry_date: Option<String>,
    pub quantity_milli: i64,
    pub received_milli: i64,
    pub lost_milli: i64,
    pub pending_loss_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitEvent {
    pub id: String,
    pub kind: String,
    pub line_id: Option<String>,
    pub quantity_milli: i64,
    pub movement_date: String,
    pub evidence: String,
    pub actor_id: String,
    pub proposal_id: Option<String>,
    pub resolution: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitDetail {
    pub transit: Transit,
    pub lines: Vec<TransitLine>,
    pub lots: Vec<TransitLot>,
    pub events: Vec<TransitEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitDispatchInput {
    pub expected_version: i64,
    pub date: String,
    pub tracking_reference: String,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitLotAllocationInput {
    pub transit_lot_id: String,
    pub quantity: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitReceiveLineInput {
    pub line_id: String,
    pub quantity: String,
    pub allocations: Vec<TransitLotAllocationInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitReceiveInput {
    pub expected_version: i64,
    pub date: String,
    pub evidence: String,
    pub lines: Vec<TransitReceiveLineInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitLossInput {
    pub expected_version: i64,
    pub date: String,
    pub line_id: String,
    pub quantity: String,
    pub allocations: Vec<TransitLotAllocationInput>,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitLossDecisionInput {
    pub expected_version: i64,
    pub date: String,
    pub proposal_id: String,
    pub decision: String,
    pub expense_account_id: Option<String>,
    pub period_id: Option<String>,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitCancelInput {
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransitActInput {
    Dispatch(TransitDispatchInput),
    Receive(TransitReceiveInput),
    Loss(TransitLossInput),
    DecideLoss(TransitLossDecisionInput),
    Cancel(TransitCancelInput),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitActReceipt {
    pub id: String,
    pub version: i64,
    pub status: Option<String>,
    pub proposal_id: Option<String>,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedCost {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub fulfillment_id: String,
    pub fulfillment_number: String,
    pub order_id: String,
    pub order_number: String,
    pub cost_date: String,
    pub description: String,
    pub allocation_method: String,
    pub amount_minor: i64,
    pub currency: String,
    pub credit_account_id: String,
    pub warehouse_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedCostLine {
    pub id: String,
    pub product_id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub quantity_milli: i64,
    pub receipt_value_minor: i64,
    pub allocated_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedCostLot {
    pub id: String,
    pub lot_id: String,
    pub lot_code: String,
    pub serial_number: String,
    pub quantity_milli: i64,
    pub receipt_value_minor: i64,
    pub allocated_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedCostEvent {
    pub id: String,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedCostDetail {
    pub cost: LandedCost,
    pub lines: Vec<LandedCostLine>,
    pub lots: Vec<LandedCostLot>,
    pub events: Vec<LandedCostEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedFulfillment {
    pub id: String,
    pub number: String,
    pub fulfillment_date: String,
    pub order_number: String,
    pub warehouse_id: String,
    pub currency: String,
    pub chart_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedAccount {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedOptions {
    pub fulfillment: LandedFulfillment,
    pub accounts: Vec<LandedAccount>,
    pub blocker: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedCreateInput {
    pub fulfillment_id: String,
    pub cost_date: String,
    pub description: String,
    pub allocation_method: String,
    pub amount: String,
    pub credit_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedTransitionInput {
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LandedReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrder {
    pub id: String,
    pub number: String,
    pub state: String,
    pub version: i64,
    pub party_name: String,
    pub warehouse_id: String,
    pub currency: String,
    pub order_date: String,
    pub due_date: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderPage {
    pub items: Vec<PurchaseOrder>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderDetailLine {
    pub id: String,
    pub product_id: String,
    pub description: String,
    pub sku: String,
    pub unit: String,
    pub tracking_mode: String,
    pub item_type: String,
    pub quantity_milli: i64,
    pub fulfilled_milli: i64,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub ordinal: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderDetail {
    pub id: String,
    pub number: String,
    pub state: String,
    pub version: i64,
    pub party_id: String,
    pub party_name: String,
    pub warehouse_id: Option<String>,
    pub currency: String,
    pub order_date: String,
    pub due_date: String,
    pub note: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub discount_approval_required: bool,
    pub lines: Vec<PurchaseOrderDetailLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderTransitionInput {
    pub action: String,
    pub expected_version: i64,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderTransitionReceipt {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderSaveLine {
    pub product_id: String,
    pub quantity: String,
    pub price: String,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderSaveInput {
    pub party_id: String,
    pub warehouse_id: Option<String>,
    pub order_date: String,
    pub due_date: String,
    pub note: String,
    pub lines: Vec<PurchaseOrderSaveLine>,
    pub expected_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderSaveReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptSourceOrder {
    pub id: String,
    pub number: String,
    pub kind: String,
    pub state: String,
    pub version: i64,
    pub warehouse_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub order_date: String,
    pub currency: String,
    pub party_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptSourceStock {
    pub quantity_milli: i64,
    pub value_minor: i64,
    pub version: i64,
    pub reserved_milli: i64,
    pub quarantined_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptSourceLot {
    pub id: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub status: String,
    pub quantity_milli: i64,
    pub value_minor: i64,
    pub version: i64,
    pub quality_hold_milli: i64,
    pub quality_status: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptSourceLine {
    pub id: String,
    pub product_id: String,
    pub sku: String,
    pub description: String,
    pub unit: String,
    pub tracking_mode: String,
    pub quantity_milli: i64,
    pub fulfilled_milli: i64,
    pub remaining_milli: i64,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub ordinal: i64,
    pub stock: Option<ReceiptSourceStock>,
    pub lots: Vec<ReceiptSourceLot>,
    pub lots_truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptSource {
    pub order: ReceiptSourceOrder,
    pub lines: Vec<ReceiptSourceLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptAllocationInput {
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub quantity: String,
    pub disposition: String,
    pub quarantine_reason: Option<String>,
    pub quarantine_due_date: Option<String>,
    pub manufactured_date: Option<String>,
    pub expiry_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptLineInput {
    pub line_id: String,
    pub quantity: String,
    pub allocations: Vec<ReceiptAllocationInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptInput {
    pub expected_version: i64,
    pub date: String,
    pub lines: Vec<ReceiptLineInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptLineReceipt {
    pub line_id: String,
    pub quantity_milli: i64,
    pub value_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptReceipt {
    pub order_id: String,
    pub fulfillment_id: String,
    pub state: String,
    pub version: i64,
    pub total_value_minor: i64,
    pub lines: Vec<ReceiptLineReceipt>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Supplier {
    pub id: String,
    pub code: String,
    pub name: String,
    pub currency: String,
    pub status: String,
    pub version: i64,
    pub payment_terms_days: i64,
    pub credit_limit_minor: i64,
    pub notification_email: String,
    pub notification_consent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupplierPage {
    pub items: Vec<Supplier>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupplierSaveInput {
    pub code: String,
    pub name: String,
    pub payment_terms_days: i64,
    pub credit_limit: String,
    pub status: String,
    pub notification_email: String,
    pub notification_consent: String,
    pub expected_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupplierSaveReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub item_type: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductPage {
    pub items: Vec<Product>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductSaveInput {
    pub item_type: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub price: String,
    pub tax_bps: i64,
    pub status: String,
    pub expected_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductSaveReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warehouse {
    pub id: String,
    pub branch_id: String,
    pub code: String,
    pub name: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarehousePage {
    pub items: Vec<Warehouse>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarehouseSaveInput {
    pub code: String,
    pub name: String,
    pub branch_id: String,
    pub status: String,
    pub expected_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarehouseSaveReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromiseReceipt {
    pub id: String,
    pub promise_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityDecision {
    pub can_inspect: bool,
    pub can_release: bool,
    pub can_cancel: bool,
    pub can_review_cancellation: bool,
    pub can_disposition: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityHoldRow {
    pub id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub product_name: String,
    pub product_unit: String,
    pub tracking_mode: String,
    pub warehouse_name: String,
    pub lot_id: Option<String>,
    pub lot_code: String,
    pub serial_number: String,
    pub expiry_date: String,
    pub reason: String,
    pub due_date: String,
    pub status: String,
    pub version: i64,
    pub last_result: Option<String>,
    pub held_quantity_milli: Option<i64>,
    pub quantity_scope: String,
    pub spec_id: Option<String>,
    pub eligible_count: i64,
    pub decision: QualityDecision,
    pub next_action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityStockOption {
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub version: i64,
    pub product_name: String,
    pub tracking_mode: String,
    pub warehouse_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityLotOption {
    pub id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub balance_version: i64,
    pub product_name: String,
    pub warehouse_name: String,
    pub tracking_mode: String,
    pub lot_code: String,
    pub serial_number: String,
    pub expiry_date: String,
    pub quality_held: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityProductOption {
    pub id: String,
    pub sku: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualitySpec {
    pub id: String,
    pub product_id: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub sku: String,
    pub product_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityMetric {
    pub id: String,
    pub spec_id: String,
    pub code: String,
    pub label: String,
    pub unit: String,
    pub minimum: Option<String>,
    pub maximum: Option<String>,
    pub ordinal: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityWorkspace {
    pub holds: Vec<QualityHoldRow>,
    pub stock: Vec<QualityStockOption>,
    pub lots: Vec<QualityLotOption>,
    pub products: Vec<QualityProductOption>,
    pub specifications: Vec<QualitySpec>,
    pub spec_metrics: Vec<QualityMetric>,
    pub can_hold: bool,
    pub can_manage_specs: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityInspection {
    pub id: String,
    pub result: String,
    pub evidence: String,
    pub inspected_by: String,
    pub spec_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityDetail {
    pub hold: QualityHoldRow,
    pub inspections: Vec<QualityInspection>,
    pub spec_metrics: Vec<QualityMetric>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityHoldCreateInput {
    pub warehouse_id: String,
    pub product_id: String,
    pub lot_id: Option<String>,
    pub expected_stock_version: i64,
    pub expected_lot_version: Option<i64>,
    pub due_date: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityMeasurementInput {
    pub metric_id: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityInspectInput {
    pub expected_version: i64,
    pub result: Option<String>,
    pub evidence: String,
    pub measurements: Vec<QualityMeasurementInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityReleaseInput {
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityCancelInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityDispositionInput {
    pub expected_version: i64,
    pub disposition_date: String,
    pub quantity: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityDispositionReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub count_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: Option<String>,
    pub hold_id: Option<String>,
    pub cancellation_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityAlertRow {
    pub id: String,
    pub hold_id: String,
    pub phase: String,
    pub source_version: i64,
    pub hold_version: i64,
    pub due_date: String,
    pub detected_at: i64,
    pub version: i64,
    pub acknowledged_by: Option<String>,
    pub acknowledged_at: Option<i64>,
    pub reason: Option<String>,
    pub company_id: String,
    pub branch_id: String,
    pub status: String,
    pub product_name: String,
    pub warehouse_name: String,
    pub can_ack: bool,
    pub recipients: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityAlertPage {
    pub items: Vec<QualityAlertRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityAlertAckInput {
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityAlertAckReceipt {
    pub id: String,
    pub version: i64,
    pub acknowledged_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualitySpecMetricInput {
    pub code: String,
    pub label: String,
    pub unit: String,
    pub minimum: Option<String>,
    pub maximum: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualitySpecSaveInput {
    pub product_id: String,
    pub name: String,
    pub expected_version: Option<i64>,
    pub metrics: Vec<QualitySpecMetricInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualitySpecActionInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualitySpecReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityCancellationRow {
    pub id: String,
    pub hold_id: String,
    pub version: i64,
    pub action: String,
    pub reason: String,
    pub actor_id: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityCancellationPage {
    pub items: Vec<QualityCancellationRow>,
    pub next_before: Option<i64>,
    pub head_version: i64,
    pub history_revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualityCancellationCursor {
    pub before: i64,
    pub head: i64,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingConfiguration {
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub payable_account_id: String,
    pub revenue_account_id: String,
    pub inventory_account_id: String,
    pub clearing_account_id: String,
    pub cogs_account_id: String,
    pub input_tax_account_id: String,
    pub output_tax_account_id: String,
    pub cash_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingSetupView {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub version: Option<i64>,
    pub can_configure: bool,
    pub context_key: Option<String>,
    pub configuration: Option<PostingConfiguration>,
    pub charts: Vec<PostingChart>,
    pub accounts: Vec<PostingAccount>,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingSetupInput {
    pub context_key: String,
    pub chart_id: String,
    pub currency: String,
    pub reason: String,
    pub receivable_account_id: String,
    pub payable_account_id: String,
    pub revenue_account_id: String,
    pub inventory_account_id: String,
    pub clearing_account_id: String,
    pub cogs_account_id: String,
    pub input_tax_account_id: String,
    pub output_tax_account_id: String,
    pub cash_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorderPolicy {
    pub id: String,
    pub warehouse_id: String,
    pub warehouse_name: String,
    pub branch_id: String,
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit: String,
    pub current_reorder_point_milli: Option<i64>,
    pub proposed_reorder_point_milli: Option<i64>,
    pub requested_by: String,
    pub approved_by: Option<String>,
    pub retired_at: Option<i64>,
    pub version: i64,
    pub last_decision: Option<String>,
    pub last_review_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorderPage {
    pub items: Vec<ReorderPolicy>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorderSaveInput {
    pub warehouse_id: String,
    pub product_id: String,
    pub reorder_point: String,
    pub reason: String,
    pub expected_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorderActionInput {
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReorderReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountContinueRequest {
    pub next: Option<String>,
    pub company_id: Option<String>,
    pub resume: bool,
    pub account: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountResumed {
    pub ok: bool,
    pub user_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContinueOutcome {
    Navigate(String),
    Resumed { ok: bool, user_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupplyError {
    Unauthorized,
    Forbidden,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict {
        code: Option<String>,
        message: String,
    },
}

impl fmt::Display for SupplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SupplyError::Unauthorized => write!(f, "unauthorized"),
            SupplyError::Forbidden => write!(f, "forbidden"),
            SupplyError::NotFound => write!(f, "not found"),
            SupplyError::Unavailable(message) => write!(f, "unavailable: {message}"),
            SupplyError::Invalid(message) => write!(f, "invalid request: {message}"),
            SupplyError::Conflict { message, .. } => write!(f, "conflict: {message}"),
        }
    }
}

impl std::error::Error for SupplyError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, SupplyError>> + Send + 'a>>;

pub trait SupplyPort: Send + Sync {
    fn account_continue<'a>(
        &'a self,
        _req: &'a AccountContinueRequest,
    ) -> Fut<'a, ContinueOutcome> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "account continuation is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage>;
    fn get_rfq<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Rfq>>;
    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage>;
    fn get_bill<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Bill>>;
    fn list_availability<'a>(&'a self) -> Fut<'a, AvailabilityPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock availability is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_stock_register<'a>(&'a self) -> Fut<'a, StockRegister> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock register is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_stock_lot<'a>(&'a self, id: &'a str) -> Fut<'a, Option<StockRegisterLot>> {
        let id = id.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Use a current stock lot.".to_owned(),
                ));
            }
            let register = self.list_stock_register().await?;
            let mut hits = register.lots.iter().filter(|lot| lot.id == id);
            match hits.next() {
                None => Ok(None),
                Some(lot) if hits.next().is_none() => Ok(Some(lot.clone())),
                Some(_) => Err(SupplyError::Unavailable("ambiguous stock lot".into())),
            }
        })
    }
    fn list_movements<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, MovementPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock movements are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_availability_detail<'a>(
        &'a self,
        _warehouse_id: &'a str,
        _product_id: &'a str,
    ) -> Fut<'a, Option<Availability>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock position details are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_movement<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Movement>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock movement details are not supported by this port".to_owned(),
            ))
        })
    }
    fn create_rfq<'a>(&'a self, _input: &'a RfqCreateInput, _key: &'a str) -> Fut<'a, RfqReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "creating quotation requests is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_rfq_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<RfqDetail>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "quotation request details are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_rfq_suppliers<'a>(&'a self) -> Fut<'a, RfqSupplierOptions> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "quotation suppliers are not supported by this port".to_owned(),
            ))
        })
    }
    fn act_rfq<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a RfqActInput,
        _key: &'a str,
    ) -> Fut<'a, RfqActReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "acting on quotation requests is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_bill_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<BillDetail>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "supplier bill details are not supported by this port".to_owned(),
            ))
        })
    }
    fn decide_bill<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a BillDecisionInput,
        _key: &'a str,
    ) -> Fut<'a, BillDecisionReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "deciding supplier bills is not supported by this port".to_owned(),
            ))
        })
    }
    fn capture_bill<'a>(
        &'a self,
        _input: &'a BillCaptureInput,
        _key: &'a str,
    ) -> Fut<'a, BillCaptureReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "capturing supplier bills is not supported by this port".to_owned(),
            ))
        })
    }
    fn bill_invoice_href(&self, _detail: &BillDetail) -> Option<String> {
        None
    }

    fn invoice_bill<'a>(
        &'a self,
        _detail: &'a BillDetail,
        _key: &'a str,
    ) -> Fut<'a, BillInvoiceReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "preparing supplier bill invoices is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_bill_policy<'a>(&'a self) -> Fut<'a, BillPolicyView> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "supplier invoice matching policy is not supported by this port".to_owned(),
            ))
        })
    }
    fn save_bill_policy<'a>(
        &'a self,
        _input: &'a BillPolicyInput,
        _key: &'a str,
    ) -> Fut<'a, BillPolicyReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "changing the supplier invoice matching policy is not supported by this port"
                    .to_owned(),
            ))
        })
    }
    fn get_requisition_progress<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<RequisitionProgress>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "requisition progress is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_stock_counts<'a>(
        &'a self,
        _query: &'a StockCountPageQuery,
    ) -> Fut<'a, StockCountPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock counts are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_stock_count_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<StockCountDetail>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock count details are not supported by this port".to_owned(),
            ))
        })
    }
    fn transition_stock_count<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a StockCountTransitionInput,
        _key: &'a str,
    ) -> Fut<'a, StockCountTransitionReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "transitioning stock counts is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_stock_count_options<'a>(&'a self) -> Fut<'a, StockCountOptions> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock count options are not supported by this port".to_owned(),
            ))
        })
    }
    fn save_stock_count<'a>(
        &'a self,
        _id: Option<&'a str>,
        _input: &'a StockCountSaveInput,
        _key: &'a str,
    ) -> Fut<'a, StockCountSaveReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "saving stock counts is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_stock_count_save_seed<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<StockCountSaveSeed>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock count save seed is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_promise_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<PromiseDetail>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "supplier promises are not supported by this port".to_owned(),
            ))
        })
    }
    fn record_promise<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a PromiseRecordInput,
        _key: &'a str,
    ) -> Fut<'a, PromiseReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "recording supplier promises is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_promise_history<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<PromiseHistory>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "supplier promise history is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_transfers<'a>(&'a self) -> Fut<'a, TransferPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "warehouse transfers are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_transfer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Transfer>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "warehouse transfer details are not supported by this port".to_owned(),
            ))
        })
    }
    fn transition_transfer<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a TransferTransitionInput,
        _key: &'a str,
    ) -> Fut<'a, TransferTransitionReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "acting on warehouse transfers is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_transfer_options<'a>(&'a self) -> Fut<'a, TransferOptions> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "warehouse transfer options are not supported by this port".to_owned(),
            ))
        })
    }
    fn create_transfer<'a>(
        &'a self,
        _input: &'a TransferSaveInput,
        _key: &'a str,
    ) -> Fut<'a, TransferSaveReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "preparing warehouse transfers is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_transits<'a>(&'a self) -> Fut<'a, TransitPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock in transit is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_transit_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TransitDetail>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock in transit details are not supported by this port".to_owned(),
            ))
        })
    }
    fn act_transit<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a TransitActInput,
        _key: &'a str,
    ) -> Fut<'a, TransitActReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "acting on stock in transit is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_landed_cost_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<LandedCostDetail>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "landed cost details are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_landed_options<'a>(&'a self, _id: &'a str) -> Fut<'a, LandedOptions> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "landed cost options are not supported by this port".to_owned(),
            ))
        })
    }
    fn list_landed_for_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Vec<LandedCost>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "landed costs for an order are not supported by this port".to_owned(),
            ))
        })
    }
    fn create_landed_cost<'a>(
        &'a self,
        _input: &'a LandedCreateInput,
        _key: &'a str,
    ) -> Fut<'a, LandedReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "creating landed costs is not supported by this port".to_owned(),
            ))
        })
    }
    fn transition_landed_cost<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a LandedTransitionInput,
        _key: &'a str,
    ) -> Fut<'a, LandedReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "reviewing landed costs is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_purchase_orders<'a>(&'a self) -> Fut<'a, PurchaseOrderPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "purchase orders are not supported by this port".to_owned(),
            ))
        })
    }
    fn get_purchase_order_detail<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<PurchaseOrderDetail>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "purchase order details are not supported by this port".to_owned(),
            ))
        })
    }
    fn transition_purchase_order<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a PurchaseOrderTransitionInput,
        _key: &'a str,
    ) -> Fut<'a, PurchaseOrderTransitionReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "transitioning purchase orders is not supported by this port".to_owned(),
            ))
        })
    }
    fn save_purchase_order<'a>(
        &'a self,
        _id: Option<&'a str>,
        _input: &'a PurchaseOrderSaveInput,
        _key: &'a str,
    ) -> Fut<'a, PurchaseOrderSaveReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "saving purchase orders is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_receipt_source<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<ReceiptSource>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "goods receipt sources are not supported by this port".to_owned(),
            ))
        })
    }
    fn receive_purchase_order<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a ReceiptInput,
        _key: &'a str,
    ) -> Fut<'a, ReceiptReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "receiving purchase orders is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_suppliers<'a>(&'a self) -> Fut<'a, SupplierPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "suppliers are not supported by this port".to_owned(),
            ))
        })
    }
    fn save_supplier<'a>(
        &'a self,
        _id: Option<&'a str>,
        _input: &'a SupplierSaveInput,
        _key: &'a str,
    ) -> Fut<'a, SupplierSaveReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "saving suppliers is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_products<'a>(&'a self) -> Fut<'a, ProductPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "products are not supported by this port".to_owned(),
            ))
        })
    }
    fn save_product<'a>(
        &'a self,
        _id: Option<&'a str>,
        _input: &'a ProductSaveInput,
        _key: &'a str,
    ) -> Fut<'a, ProductSaveReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "saving products is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_warehouses<'a>(&'a self) -> Fut<'a, WarehousePage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "warehouses are not supported by this port".to_owned(),
            ))
        })
    }
    fn save_warehouse<'a>(
        &'a self,
        _id: Option<&'a str>,
        _input: &'a WarehouseSaveInput,
        _key: &'a str,
    ) -> Fut<'a, WarehouseSaveReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "saving warehouses is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_quality_workspace<'a>(&'a self) -> Fut<'a, QualityWorkspace> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "quality workspace is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_quality_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<QualityDetail>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "quality hold details are not supported by this port".to_owned(),
            ))
        })
    }
    fn create_quality_hold<'a>(
        &'a self,
        _input: &'a QualityHoldCreateInput,
        _key: &'a str,
    ) -> Fut<'a, QualityReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "creating quality holds is not supported by this port".to_owned(),
            ))
        })
    }
    fn inspect_quality_hold<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a QualityInspectInput,
        _key: &'a str,
    ) -> Fut<'a, QualityReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "inspecting quality holds is not supported by this port".to_owned(),
            ))
        })
    }
    fn release_quality_hold<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a QualityReleaseInput,
        _key: &'a str,
    ) -> Fut<'a, QualityReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "releasing quality holds is not supported by this port".to_owned(),
            ))
        })
    }
    fn cancel_quality_hold<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a QualityCancelInput,
        _key: &'a str,
    ) -> Fut<'a, QualityReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "cancelling quality holds is not supported by this port".to_owned(),
            ))
        })
    }
    fn dispose_quality_hold<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a QualityDispositionInput,
        _key: &'a str,
    ) -> Fut<'a, QualityDispositionReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "requesting quality disposition is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_quality_alerts<'a>(&'a self) -> Fut<'a, QualityAlertPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "quality alerts are not supported by this port".to_owned(),
            ))
        })
    }
    fn acknowledge_quality_alert<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a QualityAlertAckInput,
        _key: &'a str,
    ) -> Fut<'a, QualityAlertAckReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "acknowledging quality alerts is not supported by this port".to_owned(),
            ))
        })
    }
    fn save_quality_spec<'a>(
        &'a self,
        _id: Option<&'a str>,
        _input: &'a QualitySpecSaveInput,
        _key: &'a str,
    ) -> Fut<'a, QualitySpecReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "saving quality specifications is not supported by this port".to_owned(),
            ))
        })
    }
    fn transition_quality_spec<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a QualitySpecActionInput,
        _key: &'a str,
    ) -> Fut<'a, QualitySpecReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "deciding quality specifications is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_quality_cancellations<'a>(
        &'a self,
        _id: &'a str,
        _cursor: Option<&'a QualityCancellationCursor>,
    ) -> Fut<'a, Option<QualityCancellationPage>> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "quality cancellation history is not supported by this port".to_owned(),
            ))
        })
    }
    fn get_posting_setup<'a>(&'a self) -> Fut<'a, PostingSetupView> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "posting setup is not supported by this port".to_owned(),
            ))
        })
    }
    fn initialize_posting_setup<'a>(
        &'a self,
        _input: &'a PostingSetupInput,
        _key: &'a str,
    ) -> Fut<'a, PostingReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "initializing posting setup is not supported by this port".to_owned(),
            ))
        })
    }
    fn list_reorder_policies<'a>(&'a self) -> Fut<'a, ReorderPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "reorder policies are not supported by this port".to_owned(),
            ))
        })
    }
    fn save_reorder_policy<'a>(
        &'a self,
        _input: &'a ReorderSaveInput,
        _key: &'a str,
    ) -> Fut<'a, ReorderReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "proposing reorder points is not supported by this port".to_owned(),
            ))
        })
    }
    fn transition_reorder_policy<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a ReorderActionInput,
        _key: &'a str,
    ) -> Fut<'a, ReorderReceipt> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "reviewing reorder policies is not supported by this port".to_owned(),
            ))
        })
    }
}

const CTX_HEADERS: [&str; 20] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-user",
    "x-erpx-context-permissions",
    "x-erpx-context-modules",
    "x-erpx-context-expires-at",
    "x-erpx-context-branch-id",
    "x-erpx-context-department-id",
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
];

pub struct HttpSupplyPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpSupplyPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = public_headers(&self.headers, &CTX_HEADERS);
        if let Some(context) = &self.context {
            out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
            out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
            out.push((CTX_HEADERS[2].to_owned(), context.revision().to_string()));
            out.push((
                CTX_HEADERS[3].to_owned(),
                context.assignment_version().to_string(),
            ));
            if let Some(branch) = context.branch() {
                out.push((CTX_HEADERS[4].to_owned(), branch.to_owned()));
            }
            if let Some(department) = context.department() {
                out.push((CTX_HEADERS[5].to_owned(), department.to_owned()));
            }
            if let Some(module) = context.module() {
                out.push((CTX_HEADERS[6].to_owned(), module.to_owned()));
            }
            if let Some(destination) = context.destination() {
                out.push((CTX_HEADERS[7].to_owned(), destination.to_owned()));
            }
            if let Some(proof) = context.proof() {
                out.push((CTX_HEADERS[8].to_owned(), proof.to_owned()));
            }
        }
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, SupplyError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, SupplyError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn check_id(&self, id: &str, missing: &str) -> Result<(), SupplyError> {
        if id.is_empty() {
            return Err(SupplyError::Invalid(missing.into()));
        }
        Ok(())
    }

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, SupplyError> {
        if self.slug.is_empty() {
            return Err(SupplyError::Invalid("holding slug is required".into()));
        }
        if !valid_command_key(key) {
            return Err(SupplyError::Invalid(
                "Idempotency key is required.".into(),
            ));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(|message| FetchError::Transport(message).into_error())?;
        if !(200..300).contains(&reply.status) {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        data_of(&reply.body)?;
        Ok(reply)
    }

    fn send_post_read(&self, suffix: &str, body: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn post_read(&self, suffix: &str, body: &str) -> Result<TransportResponse, SupplyError> {
        self.send_post_read(suffix, body).map_err(FetchError::into_error)
    }

    fn post_read_opt(
        &self,
        suffix: &str,
        body: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, SupplyError> {
        match self.send_post_read(suffix, body) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }
}

enum FetchError {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl FetchError {
    fn into_error(self) -> SupplyError {
        match self {
            FetchError::Transport(message) => SupplyError::Unavailable(message),
            FetchError::Invalid(message) => SupplyError::Invalid(message),
            FetchError::Http {
                status,
                code,
                message,
            } => match status {
                401 => SupplyError::Unauthorized,
                403 => SupplyError::Forbidden,
                404 => SupplyError::NotFound,
                409 => SupplyError::Conflict { code, message },
                400 | 422 => SupplyError::Invalid(message),
                _ => SupplyError::Unavailable(message),
            },
        }
    }
}

fn req_text(row: &Value, key: &str) -> Option<String> {
    text_of(row, key).map(str::to_owned)
}

fn req_minor(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn rfq_of(row: &Value) -> Option<Rfq> {
    let id = req_text(row, "id")?;
    let title = req_text(row, "title")?;
    if id.is_empty() || title.is_empty() {
        return None;
    }
    Some(Rfq {
        id,
        title,
        status: req_text(row, "status")?,
        currency: req_text(row, "currency")?,
        needed_date: req_text(row, "needed_date")?,
    })
}

const REQ_STEPS: [(&str, &str); 6] = [
    ("approval", "Request approval"),
    ("sourcing", "Supplier quotations"),
    ("order", "Purchase order"),
    ("receiving", "Goods receipt"),
    ("invoice", "Supplier invoice and posting"),
    ("payment", "Supplier payment"),
];

fn req_href_ok(href: &str) -> bool {
    !href.is_empty()
        && href.len() <= 256
        && href.starts_with('/')
        && !href.starts_with("//")
        && !href.contains("://")
        && !href.bytes().any(|byte| byte <= b' ' || byte == b'\\')
}

fn req_progress_of(root: &Value) -> Result<RequisitionProgress, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed requisition progress".into());
    let data = root.get("data").filter(|value| value.is_object()).ok_or_else(bad)?;
    let context = root
        .get("context")
        .filter(|value| value.is_object())
        .ok_or_else(bad)?;
    req_text(context, "userId")
        .filter(|value| !value.is_empty() && value.len() <= 128)
        .ok_or_else(bad)?;
    let can_purchase = match context.get("canPurchase") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(bad()),
    };
    let can_finance = match context.get("canFinance") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(bad()),
    };
    let rows = data
        .get("steps")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() == REQ_STEPS.len())
        .ok_or_else(bad)?;
    let mut steps = Vec::new();
    for (index, ((want_id, want_label), row)) in REQ_STEPS.iter().zip(rows.iter()).enumerate() {
        if req_text(row, "id").as_deref() != Some(*want_id)
            || req_text(row, "label").as_deref() != Some(*want_label)
        {
            return Err(bad());
        }
        let state = match req_text(row, "state").as_deref() {
            Some("complete") => ReqProgressState::Complete,
            Some("current") => ReqProgressState::Current,
            Some("waiting") => ReqProgressState::Waiting,
            Some("blocked") => ReqProgressState::Blocked,
            _ => return Err(bad()),
        };
        let detail = req_text(row, "detail")
            .filter(|value| !value.trim().is_empty() && value.len() <= 512)
            .ok_or_else(bad)?;
        let href = match row.get("href") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if req_href_ok(value) => Some(value.clone()),
            _ => return Err(bad()),
        };
        let granted = match index {
            1..=3 => can_purchase,
            4..=5 => can_finance,
            _ => false,
        };
        if href.is_some() && !granted {
            return Err(bad());
        }
        steps.push(ReqProgressStep {
            id: want_id.to_string(),
            label: want_label.to_string(),
            state,
            detail,
            href,
        });
    }
    let total = req_minor(data, "total").filter(|value| *value == 6).ok_or_else(bad)?;
    let completed = req_minor(data, "completed")
        .filter(|value| (0..=6).contains(value))
        .ok_or_else(bad)?;
    let counted = steps
        .iter()
        .filter(|step| step.state == ReqProgressState::Complete)
        .count() as i64;
    if completed != counted {
        return Err(bad());
    }
    Ok(RequisitionProgress {
        steps,
        completed,
        total,
        can_purchase,
        can_finance,
    })
}

fn bill_proof(raw: &Value, data: &Value) -> (bool, bool) {
    let server = matches!(raw.get("quantity_matches"), Some(Value::Bool(true)));
    let Some(lines) = data.get("lines").and_then(Value::as_array) else {
        return (false, true);
    };
    if lines.is_empty() {
        return (false, true);
    }
    let mut quantity_ok = true;
    let mut variance = false;
    for line in lines {
        let expected_qty = req_minor(line, "expected_quantity_milli");
        let quantity = req_minor(line, "quantity_milli");
        let expected_subtotal = req_minor(line, "expected_subtotal_minor");
        let subtotal = req_minor(line, "subtotal_minor");
        let valid = expected_qty.is_some_and(|value| (1..=MAX_SAFE).contains(&value))
            && quantity.is_some_and(|value| (1..=MAX_SAFE).contains(&value))
            && expected_subtotal.is_some_and(bounded_at_least_zero)
            && subtotal.is_some_and(bounded_at_least_zero);
        if !valid {
            return (false, true);
        }
        if quantity != expected_qty {
            quantity_ok = false;
        }
        if subtotal != expected_subtotal {
            variance = true;
        }
    }
    (server && quantity_ok, variance)
}

fn bill_of(row: &Value) -> Option<Bill> {
    let id = req_text(row, "id")?;
    let reference = req_text(row, "reference")?;
    if id.is_empty() || reference.is_empty() {
        return None;
    }
    Some(Bill {
        id,
        reference,
        supplier: req_text(row, "supplier_name")?,
        order_number: req_text(row, "order_number")?,
        total_minor: req_minor(row, "subtotal_minor")?.checked_add(req_minor(row, "tax_minor")?)?,
        currency: req_text(row, "currency")?,
        state: req_text(row, "status")?,
    })
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn bounded_at_least_zero(value: i64) -> bool {
    (0..=MAX_SAFE).contains(&value)
}

fn bounded_signed(value: i64) -> bool {
    (-MAX_SAFE..=MAX_SAFE).contains(&value)
}

fn avail_of(row: &Value) -> Option<Availability> {
    let warehouse_id = req_text(row, "warehouseId")?;
    let product_id = req_text(row, "productId")?;
    if warehouse_id.is_empty() || product_id.is_empty() {
        return None;
    }
    let item = Availability {
        warehouse_id,
        product_id,
        sku: req_text(row, "sku")?,
        name: req_text(row, "name")?,
        unit: req_text(row, "unit")?,
        tracking_mode: req_text(row, "trackingMode")?,
        warehouse_name: req_text(row, "warehouseName")?,
        quantity_milli: req_minor(row, "quantityMilli")?,
        reserved_milli: req_minor(row, "reservedMilli")?,
        quarantined_milli: req_minor(row, "quarantinedMilli")?,
        in_transit_milli: req_minor(row, "inTransitMilli")?,
        value_minor: req_minor(row, "valueMinor")?,
        version: req_minor(row, "version")?,
        available_milli: req_minor(row, "availableMilli")?,
    };
    let available = item
        .quantity_milli
        .saturating_sub(item.reserved_milli.max(item.quarantined_milli))
        .max(0);
    if !bounded_at_least_zero(item.quantity_milli)
        || !bounded_at_least_zero(item.reserved_milli)
        || !bounded_at_least_zero(item.quarantined_milli)
        || !bounded_at_least_zero(item.in_transit_milli)
        || !bounded_at_least_zero(item.value_minor)
        || !bounded_at_least_zero(item.available_milli)
        || item.available_milli != available
        || !(1..=MAX_SAFE).contains(&item.version)
    {
        return None;
    }
    Some(item)
}

fn opt_required_text(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) => {
            if !value.is_empty() && value.chars().count() <= max {
                Some(Some(value.clone()))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn register_stock_of(row: &Value) -> Option<Availability> {
    let item = avail_of(row)?;
    if item.sku.is_empty()
        || item.name.is_empty()
        || !matches!(item.tracking_mode.as_str(), "none" | "lot" | "serial")
    {
        return None;
    }
    let available = item
        .quantity_milli
        .saturating_sub(item.reserved_milli.max(item.quarantined_milli))
        .max(0);
    if item.available_milli != available {
        return None;
    }
    Some(item)
}

fn register_lot_of(row: &Value) -> Option<StockRegisterLot> {
    let id = req_text(row, "id")?;
    let warehouse_id = req_text(row, "warehouseId")?;
    let product_id = req_text(row, "productId")?;
    let sku = req_text(row, "sku")?;
    if id.is_empty() || warehouse_id.is_empty() || product_id.is_empty() || sku.is_empty() {
        return None;
    }
    let lot = StockRegisterLot {
        id,
        warehouse_id,
        product_id,
        sku,
        tracking_mode: req_text(row, "trackingMode")?,
        warehouse_name: req_text(row, "warehouseName")?,
        lot_code: opt_required_text(row, "lotCode", 200)?,
        serial_number: opt_required_text(row, "serialNumber", 200)?,
        manufactured_date: opt_required_text(row, "manufacturedDate", 40)?,
        expiry_date: opt_required_text(row, "expiryDate", 40)?,
        status: req_text(row, "status")?,
        quantity_milli: req_minor(row, "quantityMilli")?,
        value_minor: req_minor(row, "valueMinor")?,
        version: req_minor(row, "version")?,
        quality_hold_milli: req_minor(row, "qualityHoldMilli")?,
        quality_status: opt_required_text(row, "qualityStatus", 40)?,
    };
    let identity_ok = match lot.tracking_mode.as_str() {
        "lot" => lot.serial_number.is_none(),
        "serial" => lot.lot_code.is_none(),
        _ => false,
    };
    if !identity_ok
        || !matches!(lot.status.as_str(), "active" | "depleted" | "scrapped" | "returned")
        || !bounded_at_least_zero(lot.quantity_milli)
        || !bounded_at_least_zero(lot.value_minor)
        || !(1..=MAX_SAFE).contains(&lot.version)
        || !bounded_at_least_zero(lot.quality_hold_milli)
        || lot.quality_hold_milli > lot.quantity_milli
    {
        return None;
    }
    Some(lot)
}

fn register_count_of(row: &Value) -> Option<StockRegisterCount> {
    let id = req_text(row, "id")?;
    let number = req_text(row, "number")?;
    let count_date = req_text(row, "countDate")?;
    let reason = req_text(row, "reason")?;
    let warehouse_id = req_text(row, "warehouseId")?;
    let warehouse_name = req_text(row, "warehouseName")?;
    if id.is_empty()
        || number.is_empty()
        || count_date.is_empty()
        || reason.is_empty()
        || warehouse_id.is_empty()
        || warehouse_name.is_empty()
    {
        return None;
    }
    let posted_at = match row.get("postedAt") {
        Some(Value::Null) => None,
        Some(value) => Some(value.as_i64()?),
        None => return None,
    };
    let count = StockRegisterCount {
        id,
        number,
        status: req_text(row, "status")?,
        version: req_minor(row, "version")?,
        count_date,
        reason,
        warehouse_id,
        warehouse_name,
        net_value_minor: req_minor(row, "netValueMinor")?,
        posted_at,
        journal_id: opt_required_text(row, "journalId", 200)?,
        initial_physical_source: row.get("initialPhysicalSource").and_then(Value::as_bool)?,
        created_at: req_minor(row, "createdAt")?,
        updated_at: req_minor(row, "updatedAt")?,
    };
    if !matches!(
        count.status.as_str(),
        "draft" | "submitted" | "approved" | "rejected" | "posted" | "cancelled"
    ) || !(1..=MAX_SAFE).contains(&count.version)
        || !bounded_signed(count.net_value_minor)
        || count.posted_at.is_some_and(|value| !bounded_at_least_zero(value))
        || !bounded_at_least_zero(count.created_at)
        || !bounded_at_least_zero(count.updated_at)
    {
        return None;
    }
    Some(count)
}

fn register_of(data: &Value) -> Result<StockRegister, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed stock register".into());
    let currency = req_text(data, "currency").ok_or_else(bad)?;
    if currency.chars().count() != 3 || !currency.bytes().all(|value| value.is_ascii_uppercase()) {
        return Err(bad());
    }
    let stock_rows = data
        .get("stock")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    let lot_rows = data.get("lots").and_then(Value::as_array).ok_or_else(bad)?;
    let count_rows = data
        .get("counts")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if stock_rows.len() > 1000 || lot_rows.len() > 2000 || count_rows.len() > 200 {
        return Err(bad());
    }
    let mut stock = Vec::new();
    for row in stock_rows {
        let item = register_stock_of(row).ok_or_else(bad)?;
        if stock
            .iter()
            .any(|seen: &Availability| seen.warehouse_id == item.warehouse_id && seen.product_id == item.product_id)
        {
            return Err(bad());
        }
        stock.push(item);
    }
    let mut lots = Vec::new();
    for row in lot_rows {
        let lot = register_lot_of(row).ok_or_else(bad)?;
        if lots
            .iter()
            .any(|seen: &StockRegisterLot| seen.id == lot.id && seen.warehouse_id == lot.warehouse_id)
        {
            return Err(bad());
        }
        lots.push(lot);
    }
    let mut counts = Vec::new();
    for row in count_rows {
        let count = register_count_of(row).ok_or_else(bad)?;
        if counts.iter().any(|seen: &StockRegisterCount| seen.id == count.id) {
            return Err(bad());
        }
        counts.push(count);
    }
    let totals_row = data.get("totals").ok_or_else(bad)?;
    let totals = StockRegisterTotals {
        tracked_quantity_milli: req_minor(totals_row, "trackedQuantityMilli").ok_or_else(bad)?,
        tracked_value_minor: req_minor(totals_row, "trackedValueMinor").ok_or_else(bad)?,
        lot_quantity_milli: req_minor(totals_row, "lotQuantityMilli").ok_or_else(bad)?,
        lot_value_minor: req_minor(totals_row, "lotValueMinor").ok_or_else(bad)?,
        consistent: totals_row
            .get("consistent")
            .and_then(Value::as_bool)
            .ok_or_else(bad)?,
    };
    if !bounded_at_least_zero(totals.tracked_quantity_milli)
        || !bounded_at_least_zero(totals.tracked_value_minor)
        || !bounded_at_least_zero(totals.lot_quantity_milli)
        || !bounded_at_least_zero(totals.lot_value_minor)
    {
        return Err(bad());
    }
    let mut tracked_quantity = 0_i64;
    let mut tracked_value = 0_i64;
    for item in &stock {
        if item.tracking_mode != "none" {
            tracked_quantity = tracked_quantity.saturating_add(item.quantity_milli);
            tracked_value = tracked_value.saturating_add(item.value_minor);
        }
    }
    let mut lot_quantity = 0_i64;
    let mut lot_value = 0_i64;
    for lot in &lots {
        lot_quantity = lot_quantity.saturating_add(lot.quantity_milli);
        lot_value = lot_value.saturating_add(lot.value_minor);
    }
    if totals.tracked_quantity_milli != tracked_quantity
        || totals.tracked_value_minor != tracked_value
        || totals.lot_quantity_milli != lot_quantity
        || totals.lot_value_minor != lot_value
    {
        return Err(bad());
    }
    let consistent = tracked_quantity == lot_quantity && tracked_value == lot_value;
    if totals.consistent != consistent {
        return Err(bad());
    }
    Ok(StockRegister {
        stock,
        lots,
        counts,
        totals,
        currency,
    })
}

fn movement_of(row: &Value) -> Option<Movement> {
    let id = req_text(row, "id")?;
    let warehouse_id = req_text(row, "warehouseId")?;
    let product_id = req_text(row, "productId")?;
    let source_type = req_text(row, "sourceType")?;
    if id.is_empty() || warehouse_id.is_empty() || product_id.is_empty() || source_type.is_empty() {
        return None;
    }
    let item = Movement {
        id,
        warehouse_id,
        product_id,
        sku: req_text(row, "sku")?,
        warehouse_name: req_text(row, "warehouseName")?,
        quantity_milli: req_minor(row, "quantityMilli")?,
        value_minor: req_minor(row, "valueMinor")?,
        movement_date: req_text(row, "movementDate")?,
        source_type,
        source_id: req_text(row, "sourceId")?,
        order_number: req_text(row, "orderNumber")?,
        fulfillment_date: req_text(row, "fulfillmentDate")?,
        created_at: req_minor(row, "createdAt")?,
    };
    if !bounded_signed(item.quantity_milli)
        || !bounded_signed(item.value_minor)
        || !bounded_at_least_zero(item.created_at)
    {
        return None;
    }
    Some(item)
}

fn text_ok(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if (3..=2000).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let year = u32::from(bytes[0] - b'0') * 1000
        + u32::from(bytes[1] - b'0') * 100
        + u32::from(bytes[2] - b'0') * 10
        + u32::from(bytes[3] - b'0');
    let month = (bytes[5] - b'0') * 10 + (bytes[6] - b'0');
    let day = (bytes[8] - b'0') * 10 + (bytes[9] - b'0');
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn valid_quantity_shape(value: &str) -> bool {
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    !head.is_empty()
        && head.len() <= 12
        && head.bytes().all(|byte| byte.is_ascii_digit())
        && tail.is_none_or(|fraction| {
            !fraction.is_empty()
                && fraction.len() <= 3
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn create_body(input: &RfqCreateInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    let title =
        text_ok(&input.title).ok_or_else(|| invalid("Title needs at least 3 characters."))?;
    let demand_evidence = text_ok(&input.demand_evidence)
        .ok_or_else(|| invalid("Demand evidence needs at least 3 characters."))?;
    if input.warehouse_id.is_empty() || input.warehouse_id.len() > 200 {
        return Err(invalid("Choose a warehouse."));
    }
    if !valid_date(&input.needed_date) {
        return Err(invalid("Choose a valid needed date."));
    }
    if !(1..=20).contains(&input.lines.len()) {
        return Err(invalid("Add between 1 and 20 product lines."));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if line.product_id.is_empty() || line.product_id.len() > 200 {
            return Err(invalid("Each line needs a product."));
        }
        if seen.contains(&line.product_id.as_str()) {
            return Err(invalid("Add each product once."));
        }
        seen.push(line.product_id.as_str());
        if !valid_quantity_shape(&line.quantity)
            || !line
                .quantity
                .bytes()
                .any(|byte| (b'1'..=b'9').contains(&byte))
        {
            return Err(invalid(
                "Quantity must be a positive number with up to 3 decimal places.",
            ));
        }
        lines.push(serde_json::json!({
            "productId": line.product_id,
            "quantity": line.quantity,
        }));
    }
    Ok(serde_json::json!({
        "title": title,
        "warehouseId": input.warehouse_id,
        "neededDate": input.needed_date,
        "demandEvidence": demand_evidence,
        "lines": lines,
    })
    .to_string())
}

fn receipt_of(data: &Value, key: &str) -> Result<RfqReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quotation request receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if !valid_stock_id(&rid) || rid != format!("rfq-{key}") || version != 1 {
        return Err(bad());
    }
    Ok(RfqReceipt { id: rid, version })
}

fn rfq_line_of(row: &Value) -> Option<RfqDetailLine> {
    let id = req_text(row, "id")?;
    if id.is_empty() || id.len() > 200 {
        return None;
    }
    let quantity_milli = req_minor(row, "quantity_milli")?;
    if !(1..=MAX_SAFE).contains(&quantity_milli) {
        return None;
    }
    Some(RfqDetailLine {
        id,
        product_id: req_text(row, "product_id")?,
        description: req_text(row, "description")?,
        unit: req_text(row, "unit")?,
        quantity_milli,
    })
}

fn rfq_current_of(row: &Value) -> Option<RfqCurrentOffer> {
    let id = req_text(row, "id")?;
    if id.is_empty() || id.len() > 200 {
        return None;
    }
    let valid_until = req_text(row, "valid_until")?;
    if !valid_date(&valid_until) {
        return None;
    }
    Some(RfqCurrentOffer {
        id,
        supplier_name: req_text(row, "supplier_name")?,
        reference: req_text(row, "reference")?,
        valid_until,
    })
}

fn rfq_supplier_of(row: &Value) -> Option<RfqSupplierOption> {
    let id = req_text(row, "id")?;
    if id.is_empty() || id.len() > 200 {
        return None;
    }
    Some(RfqSupplierOption {
        id,
        name: req_text(row, "name")?,
    })
}

fn act_expected_version(input: &RfqActInput) -> i64 {
    match input {
        RfqActInput::Offer(offer) => offer.expected_version,
        RfqActInput::Transition(transition) => transition.expected_version,
    }
}

fn act_want_status(input: &RfqActInput) -> &'static str {
    match input {
        RfqActInput::Offer(_) => "collecting",
        RfqActInput::Transition(transition) => match transition.action.as_str() {
            "submit" => "review",
            "approve" => "approved",
            "cancel" => "cancelled",
            _ => "collecting",
        },
    }
}

fn offer_body(input: &RfqOfferInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the request before recording an offer."));
    }
    if input.supplier_id.is_empty() || input.supplier_id.len() > 200 {
        return Err(invalid("Choose a supplier."));
    }
    let reference =
        text_ok(&input.reference).ok_or_else(|| invalid("Reference needs at least 3 characters."))?;
    let evidence =
        text_ok(&input.evidence).ok_or_else(|| invalid("Evidence needs at least 3 characters."))?;
    if !valid_date(&input.arrival_date) {
        return Err(invalid("Choose a valid arrival date."));
    }
    if !valid_date(&input.valid_until) {
        return Err(invalid("Choose a valid quote expiry date."));
    }
    if !(1..=20).contains(&input.lines.len()) {
        return Err(invalid("Quote between 1 and 20 offer lines."));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if line.line_id.is_empty() || line.line_id.len() > 200 {
            return Err(invalid("Each offer line needs a demand line."));
        }
        if seen.contains(&line.line_id.as_str()) {
            return Err(invalid("Quote each demand line once."));
        }
        seen.push(line.line_id.as_str());
        if !valid_money_shape(&line.price) {
            return Err(invalid("Offer price must be an amount with up to 2 decimal places."));
        }
        if !(0..=10_000).contains(&line.tax_bps) {
            return Err(invalid("Offer tax must be between 0 and 100 percent."));
        }
        lines.push(serde_json::json!({
            "lineId": line.line_id,
            "price": line.price,
            "taxBps": line.tax_bps,
        }));
    }
    Ok(serde_json::json!({
        "action": "offer",
        "expectedVersion": input.expected_version,
        "supplierId": input.supplier_id,
        "reference": reference,
        "evidence": evidence,
        "arrivalDate": input.arrival_date,
        "validUntil": input.valid_until,
        "attachmentSetIds": [],
        "lines": lines,
    })
    .to_string())
}

fn rfq_transition_body(input: &RfqTransitionInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !matches!(input.action.as_str(), "submit" | "approve" | "return" | "cancel") {
        return Err(invalid("Choose an available action."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the request before deciding."));
    }
    let reason =
        text_ok(&input.reason).ok_or_else(|| invalid("Reason needs at least 3 characters."))?;
    let mut body = serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    });
    if let Some(offer_id) = &input.offer_id {
        if offer_id.is_empty() || offer_id.len() > 200 {
            return Err(invalid("Choose a valid supplier offer."));
        }
        body["offerId"] = Value::String(offer_id.clone());
    }
    Ok(body.to_string())
}

fn act_body(input: &RfqActInput, key: &str) -> Result<String, SupplyError> {
    match input {
        RfqActInput::Offer(offer) => offer_body(offer, key),
        RfqActInput::Transition(transition) => rfq_transition_body(transition, key),
    }
}

fn act_receipt_of(data: &Value, id: &str, input: &RfqActInput) -> Result<RfqActReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quotation request receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let want_version = act_expected_version(input).checked_add(1).ok_or_else(bad)?;
    if rid != id || version != want_version || status != act_want_status(input) {
        return Err(bad());
    }
    Ok(RfqActReceipt {
        id: rid,
        version,
        status,
    })
}

fn account_of(row: &Value) -> Option<BillAccount> {
    let id = req_text(row, "id")?;
    if id.is_empty() || id.len() > 200 {
        return None;
    }
    Some(BillAccount {
        id,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
    })
}

fn valid_match_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_key(value: &str) -> bool {
    valid_command_key(value)
}

fn decide_body(input: &BillDecisionInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if input.action != "approve" && input.action != "return" {
        return Err(invalid("Choose approve or return."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the bill before deciding."));
    }
    let reason =
        text_ok(&input.reason).ok_or_else(|| invalid("Reason needs at least 3 characters."))?;
    let mut body = serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    });
    if let Some(account) = &input.variance_account_id {
        if account.is_empty() || account.len() > 200 {
            return Err(invalid("Choose a valid variance account."));
        }
        body["varianceAccountId"] = Value::String(account.clone());
    }
    Ok(body.to_string())
}

fn bill_receipt_shape_ok(data: &Value, voided_ok: bool) -> bool {
    let Some(object) = data.as_object() else {
        return false;
    };
    object.keys().all(|key| {
        matches!(
            key.as_str(),
            "id" | "version" | "receiptCount" | "status" | "matchingMode"
        ) || (voided_ok && key == "voidedInvoiceId")
    })
}

fn absent_or_null(data: &Value, key: &str) -> bool {
    matches!(data.get(key), None | Some(Value::Null))
}

fn decide_receipt_of(
    data: &Value,
    id: &str,
    input: &BillDecisionInput,
) -> Result<BillDecisionReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier bill decision receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let want_status = if input.action == "approve" {
        "approved"
    } else {
        "returned"
    };
    let want_version = input.expected_version.checked_add(1).ok_or_else(bad)?;
    let voided_ok = input.action == "return"
        && match data.get("voidedInvoiceId") {
            None => true,
            Some(Value::String(value)) => {
                !value.is_empty() && value.len() <= 200 && !value.chars().any(char::is_control)
            }
            Some(_) => false,
        };
    if rid != id
        || version != want_version
        || status != want_status
        || !bill_receipt_shape_ok(data, voided_ok)
        || !absent_or_null(data, "receiptCount")
        || !absent_or_null(data, "matchingMode")
    {
        return Err(bad());
    }
    Ok(BillDecisionReceipt {
        id: rid,
        version,
        status,
    })
}

fn valid_price_shape(value: &str) -> bool {
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    !head.is_empty()
        && head.len() <= 12
        && head.bytes().all(|byte| byte.is_ascii_digit())
        && tail.is_none_or(|fraction| {
            !fraction.is_empty()
                && fraction.len() <= 2
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn capture_body(input: &BillCaptureInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=50).contains(&input.receipts.len()) {
        return Err(invalid("Add between 1 and 50 goods receipts."));
    }
    let mut seen_receipts: Vec<&str> = Vec::with_capacity(input.receipts.len());
    let mut receipts = Vec::with_capacity(input.receipts.len());
    for receipt in &input.receipts {
        if !valid_match_id(&receipt.fulfillment_id) {
            return Err(invalid("Each goods receipt needs an id."));
        }
        if !(1..=MAX_SAFE).contains(&receipt.expected_version) {
            return Err(invalid(
                "Refresh each goods receipt before capturing the bill.",
            ));
        }
        if seen_receipts.contains(&receipt.fulfillment_id.as_str()) {
            return Err(invalid("Select each goods receipt once."));
        }
        seen_receipts.push(receipt.fulfillment_id.as_str());
        receipts.push(serde_json::json!({
            "fulfillmentId": receipt.fulfillment_id,
            "expectedVersion": receipt.expected_version,
        }));
    }
    let reference = input.reference.trim();
    if !(2..=160).contains(&reference.chars().count()) {
        return Err(invalid(
            "Invoice reference needs between 2 and 160 characters.",
        ));
    }
    if !valid_date(&input.invoice_date) || !valid_date(&input.due_date) {
        return Err(invalid("Choose valid invoice and due dates."));
    }
    let evidence =
        text_ok(&input.evidence).ok_or_else(|| invalid("Evidence needs at least 3 characters."))?;
    if !(1..=200).contains(&input.lines.len()) {
        return Err(invalid("Add between 1 and 200 bill lines."));
    }
    let mut seen_lines: Vec<&str> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if !valid_match_id(&line.fulfillment_line_id) {
            return Err(invalid("Each line needs a receipt line."));
        }
        if seen_lines.contains(&line.fulfillment_line_id.as_str()) {
            return Err(invalid("Match each receipt line once."));
        }
        seen_lines.push(line.fulfillment_line_id.as_str());
        if !valid_quantity_shape(&line.quantity)
            || !line
                .quantity
                .bytes()
                .any(|byte| (b'1'..=b'9').contains(&byte))
        {
            return Err(invalid(
                "Quantity must be a positive number with up to 3 decimal places.",
            ));
        }
        if !valid_price_shape(&line.price) {
            return Err(invalid(
                "Price must be a number with up to 2 decimal places.",
            ));
        }
        if !(0..=10_000).contains(&line.tax_bps) {
            return Err(invalid(
                "Tax rate must be between 0 and 10,000 basis points.",
            ));
        }
        lines.push(serde_json::json!({
            "fulfillmentLineId": line.fulfillment_line_id,
            "quantity": line.quantity,
            "price": line.price,
            "taxBps": line.tax_bps,
        }));
    }
    Ok(serde_json::json!({
        "receipts": receipts,
        "reference": reference,
        "invoiceDate": input.invoice_date,
        "dueDate": input.due_date,
        "evidence": evidence,
        "lines": lines,
    })
    .to_string())
}

fn capture_receipt_of(
    data: &Value,
    key: &str,
    input: &BillCaptureInput,
) -> Result<BillCaptureReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier bill capture receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let receipt_count = req_minor(data, "receiptCount").ok_or_else(bad)?;
    if rid != format!("bill-match-{key}")
        || version != 1
        || receipt_count != input.receipts.len() as i64
        || !bill_receipt_shape_ok(data, false)
        || !absent_or_null(data, "status")
        || !absent_or_null(data, "matchingMode")
    {
        return Err(bad());
    }
    Ok(BillCaptureReceipt {
        id: rid,
        version,
        receipt_count,
    })
}

fn bill_invoice_body(detail: &BillDetail, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if detail.bill.state != "approved" {
        return Err(invalid(
            "Only an approved bill can be prepared as an AP invoice.",
        ));
    }
    if !detail.can_prepare {
        return Err(invalid(
            "AP preparation is assigned to the purchase-order invoicing owner.",
        ));
    }
    if !detail.quantity_matches {
        return Err(invalid(
            "Quantities must match the goods receipts before AP preparation.",
        ));
    }
    if detail.price_variance
        && detail
            .variance_account_id
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        return Err(invalid(
            "Choose the Company-approved expense account for purchase price variance.",
        ));
    }
    if detail.invoice_id.is_some() || detail.receipt_count < 1 {
        return Err(invalid("Refresh the bill before preparing its AP invoice."));
    }
    if !valid_match_id(&detail.bill.id)
        || !valid_match_id(&detail.order_id)
        || !valid_match_id(&detail.fulfillment_id)
    {
        return Err(invalid("Refresh the bill before preparing its AP invoice."));
    }
    if !(1..=MAX_SAFE).contains(&detail.version)
        || !(1..=MAX_SAFE).contains(&detail.fulfillment_version)
    {
        return Err(invalid("Refresh the bill before preparing its AP invoice."));
    }
    if !valid_date(&detail.invoice_date)
        || !valid_date(&detail.due_date)
        || detail.due_date < detail.invoice_date
    {
        return Err(invalid("The approved bill dates are invalid. Refresh the bill."));
    }
    Ok(serde_json::json!({
        "expectedVersion": detail.fulfillment_version,
        "date": detail.invoice_date,
        "dueDate": detail.due_date,
        "matchId": detail.bill.id,
        "matchVersion": detail.version,
    })
    .to_string())
}

fn bill_invoice_receipt_of(data: &Value, key: &str, order_id: &str) -> Result<BillInvoiceReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier bill invoice receipt".into());
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() != 2 {
        return Err(bad());
    }
    let rid = req_text(data, "id").ok_or_else(bad)?;
    if rid != order_id || !valid_match_id(&rid) {
        return Err(bad());
    }
    let invoice_id = req_text(data, "invoiceId").ok_or_else(bad)?;
    if invoice_id != format!("invoice-{key}") {
        return Err(SupplyError::Unavailable(
            "supplier bill invoice receipt id mismatch".into(),
        ));
    }
    Ok(BillInvoiceReceipt {
        id: rid,
        invoice_id,
    })
}

fn bill_handoff_of(
    raw: &Value,
) -> Option<(String, i64, String, String, Option<String>, i64, Option<String>)> {
    let fulfillment_id = req_text(raw, "fulfillment_id")?;
    let fulfillment_version = req_minor(raw, "fulfillment_version")?;
    let invoice_date = req_text(raw, "invoice_date")?;
    let due_date = req_text(raw, "due_date")?;
    let receipt_count = req_minor(raw, "receipt_count")?;
    if !valid_match_id(&fulfillment_id)
        || !(1..=MAX_SAFE).contains(&fulfillment_version)
        || !valid_date(&invoice_date)
        || !valid_date(&due_date)
        || due_date < invoice_date
        || !(0..=MAX_SAFE).contains(&receipt_count)
    {
        return None;
    }
    let invoice_id = match raw.get("invoice_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() && value.len() <= 200 => {
            Some(value.clone())
        }
        _ => return None,
    };
    let variance_account_id = match raw.get("variance_account_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if value.is_empty() => None,
        Some(Value::String(value)) if value.len() <= 200 => Some(value.clone()),
        _ => return None,
    };
    Some((
        fulfillment_id,
        fulfillment_version,
        invoice_date,
        due_date,
        invoice_id,
        receipt_count,
        variance_account_id,
    ))
}

fn promise_id_ok(value: &str) -> bool {
    (1..=200).contains(&value.encode_utf16().count()) && !value.chars().any(char::is_control)
}

fn promise_order_of(row: &Value, want: &str) -> Option<PromiseOrder> {
    let id = req_text(row, "id")?;
    if id != want || !promise_id_ok(&id) {
        return None;
    }
    let number = req_text(row, "number")?;
    let supplier_name = req_text(row, "supplier_name")?;
    let state = req_text(row, "state")?;
    let currency = req_text(row, "currency")?;
    let due_date = req_text(row, "due_date")?;
    let version = req_minor(row, "version")?;
    if number.is_empty()
        || number.len() > 200
        || supplier_name.is_empty()
        || supplier_name.len() > 200
        || state.is_empty()
        || state.len() > 200
        || currency.len() != 3
        || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || !valid_date(&due_date)
        || !(1..=MAX_SAFE).contains(&version)
    {
        return None;
    }
    Some(PromiseOrder {
        id,
        number,
        supplier_name,
        state,
        currency,
        due_date,
        version,
    })
}

fn promise_line_of(row: &Value, order_id: &str) -> Option<PromiseLine> {
    let id = req_text(row, "id")?;
    let product_id = req_text(row, "product_id")?;
    if !promise_id_ok(&id) || !promise_id_ok(&product_id) {
        return None;
    }
    if req_text(row, "order_id").as_deref() != Some(order_id) {
        return None;
    }
    let sku = req_text(row, "sku")?;
    if sku.is_empty() || sku.len() > 200 {
        return None;
    }
    let item = PromiseLine {
        id,
        product_id,
        description: req_text(row, "description")?,
        sku,
        quantity_milli: req_minor(row, "quantity_milli")?,
        fulfilled_milli: req_minor(row, "fulfilled_milli")?,
        outstanding_milli: req_minor(row, "outstanding_milli")?,
        unconfirmed_milli: req_minor(row, "unconfirmed_milli")?,
    };
    if !(1..=MAX_SAFE).contains(&item.quantity_milli)
        || !bounded_at_least_zero(item.fulfilled_milli)
        || item.fulfilled_milli > item.quantity_milli
        || item.outstanding_milli != item.quantity_milli - item.fulfilled_milli
        || item.unconfirmed_milli < 0
        || item.unconfirmed_milli > item.outstanding_milli
    {
        return None;
    }
    Some(item)
}

fn promise_history_entry_of(row: &Value, want: &str) -> Option<PromiseHistoryEntry> {
    let id = req_text(row, "id")?;
    let supplier_id = req_text(row, "supplier_id")?;
    let recorded_by = req_text(row, "recorded_by")?;
    let currency = req_text(row, "currency")?;
    let required_date = req_text(row, "required_date")?;
    let kind = req_text(row, "kind")?;
    let confirmation_date = req_text(row, "confirmation_date")?;
    let supplier_reference = req_text(row, "supplier_reference")?;
    let evidence = req_text(row, "evidence")?;
    let entry = PromiseHistoryEntry {
        id,
        order_id: req_text(row, "order_id")?,
        order_version: req_minor(row, "order_version")?,
        kind,
        confirmation_date,
        supplier_reference,
        evidence,
        recorded_by,
    };
    if entry.order_id != want
        || !promise_id_ok(&entry.id)
        || !promise_id_ok(&supplier_id)
        || !promise_id_ok(&entry.recorded_by)
        || !(1..=MAX_SAFE).contains(&entry.order_version)
        || !bounded_at_least_zero(req_minor(row, "created_at")?)
        || currency.len() != 3
        || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || !valid_date(&required_date)
        || !matches!(entry.kind.as_str(), "confirmed" | "withdrawn")
        || !valid_date(&entry.confirmation_date)
        || !(3..=160).contains(&entry.supplier_reference.chars().count())
        || entry.supplier_reference.trim() != entry.supplier_reference
        || !(5..=2000).contains(&entry.evidence.chars().count())
        || entry.evidence.trim() != entry.evidence
    {
        return None;
    }
    Some(entry)
}

fn promise_schedule_line_of(row: &Value) -> Option<PromiseScheduleLine> {
    let line = PromiseScheduleLine {
        id: req_text(row, "id")?,
        promise_id: req_text(row, "promise_id")?,
        order_line_id: req_text(row, "order_line_id")?,
        ordinal: req_minor(row, "ordinal")?,
        quantity_milli: req_minor(row, "quantity_milli")?,
        fulfilled_snapshot_milli: req_minor(row, "fulfilled_snapshot_milli")?,
        promised_date: req_text(row, "promised_date")?,
    };
    if !promise_id_ok(&line.id)
        || !promise_id_ok(&line.order_line_id)
        || !(0..=1_000_000).contains(&line.ordinal)
        || !(1..=MAX_SAFE).contains(&line.quantity_milli)
        || !bounded_at_least_zero(line.fulfilled_snapshot_milli)
        || !valid_date(&line.promised_date)
    {
        return None;
    }
    Some(line)
}

fn promise_open_line_of(row: &Value, want: &str) -> Option<PromiseOpenLine> {
    let id = req_text(row, "id")?;
    let promise_id = req_text(row, "promise_id")?;
    let order_line_id = req_text(row, "order_line_id")?;
    let branch_id = req_text(row, "branch_id")?;
    let department_id = match row.get("department_id") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if promise_id_ok(value) => Some(value.clone()),
        _ => return None,
    };
    let order_number = req_text(row, "order_number")?;
    let order_state = req_text(row, "order_state")?;
    let product_id = req_text(row, "product_id")?;
    let description = req_text(row, "description")?;
    let line = PromiseOpenLine {
        id,
        promise_id,
        order_line_id,
        ordinal: req_minor(row, "ordinal")?,
        quantity_milli: req_minor(row, "quantity_milli")?,
        fulfilled_snapshot_milli: req_minor(row, "fulfilled_snapshot_milli")?,
        promised_date: req_text(row, "promised_date")?,
        description,
        remaining_milli: req_minor(row, "remaining_milli")?,
    };
    if req_text(row, "order_id").as_deref() != Some(want)
        || !promise_id_ok(&branch_id)
        || department_id.is_some_and(|value| !promise_id_ok(&value))
        || order_number.is_empty()
        || order_number.chars().count() > 200
        || !matches!(
            order_state.as_str(),
            "draft" | "submitted" | "confirmed" | "partially_fulfilled" | "fulfilled"
                | "converted" | "cancelled"
        )
        || !promise_id_ok(&product_id)
        || line.description.is_empty()
        || line.description.chars().count() > 2000
        || !(0..=1_000_000).contains(&line.ordinal)
        || !(1..=MAX_SAFE).contains(&line.quantity_milli)
        || !bounded_at_least_zero(line.fulfilled_snapshot_milli)
        || !valid_date(&line.promised_date)
        || !bounded_at_least_zero(req_minor(row, "fulfilled_milli")?)
        || !bounded_at_least_zero(req_minor(row, "prior_quantity")?)
        || !bounded_at_least_zero(line.remaining_milli)
        || line.remaining_milli > line.quantity_milli
    {
        return None;
    }
    Some(line)
}

fn promise_history_of(data: &Value, want: &str) -> Result<PromiseHistory, SupplyError> {
    let malformed = || SupplyError::Unavailable("malformed supplier promise history".into());
    let mut history = Vec::new();
    for row in data
        .get("history")
        .and_then(Value::as_array)
        .ok_or_else(|| SupplyError::Unavailable("missing history".into()))?
    {
        let entry = promise_history_entry_of(row, want).ok_or_else(malformed)?;
        if history.iter().any(|seen: &PromiseHistoryEntry| seen.id == entry.id) {
            return Err(malformed());
        }
        history.push(entry);
    }
    if history.len() > 1000 {
        return Err(malformed());
    }
    let mut schedule = Vec::new();
    for row in data
        .get("schedule")
        .and_then(Value::as_array)
        .ok_or_else(|| SupplyError::Unavailable("missing schedule".into()))?
    {
        let line = promise_schedule_line_of(row).ok_or_else(malformed)?;
        let header = history
            .iter()
            .find(|entry| entry.id == line.promise_id)
            .ok_or_else(malformed)?;
        if header.kind != "confirmed" || line.promised_date < header.confirmation_date {
            return Err(malformed());
        }
        if schedule
            .iter()
            .any(|seen: &PromiseScheduleLine| seen.id == line.id)
        {
            return Err(malformed());
        }
        schedule.push(line);
    }
    if schedule.len() > 10_000 {
        return Err(malformed());
    }
    let mut open = Vec::new();
    for row in data
        .get("open")
        .and_then(Value::as_array)
        .ok_or_else(|| SupplyError::Unavailable("missing open".into()))?
    {
        let line = promise_open_line_of(row, want).ok_or_else(malformed)?;
        let header = history
            .iter()
            .find(|entry| entry.id == line.promise_id)
            .ok_or_else(malformed)?;
        let scheduled = schedule
            .iter()
            .find(|seen| seen.id == line.id)
            .ok_or_else(malformed)?;
        if header.kind != "confirmed"
            || scheduled.promise_id != line.promise_id
            || scheduled.order_line_id != line.order_line_id
            || scheduled.ordinal != line.ordinal
            || scheduled.quantity_milli != line.quantity_milli
            || scheduled.fulfilled_snapshot_milli != line.fulfilled_snapshot_milli
            || scheduled.promised_date != line.promised_date
        {
            return Err(malformed());
        }
        if open
            .iter()
            .any(|seen: &PromiseOpenLine| seen.id == line.id)
        {
            return Err(malformed());
        }
        open.push(line);
    }
    if open.len() > 10_000 {
        return Err(malformed());
    }
    Ok(PromiseHistory {
        order_id: want.to_owned(),
        history,
        schedule,
        open,
    })
}

fn promise_quantity_ok(value: &str) -> bool {
    valid_quantity_shape(value) && value.bytes().any(|byte| (b'1'..=b'9').contains(&byte))
}

fn promise_body(input: &PromiseRecordInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid(
            "Refresh the purchase order before recording a promise.",
        ));
    }
    if input.kind != "confirmed" && input.kind != "withdrawn" {
        return Err(invalid("Choose a supplier confirmation or withdrawal."));
    }
    if !valid_date(&input.confirmation_date) {
        return Err(invalid("Choose a valid supplier confirmation date."));
    }
    let reference = input.supplier_reference.trim();
    if !(3..=160).contains(&reference.chars().count()) {
        return Err(invalid(
            "Enter a supplier reference between 3 and 160 characters.",
        ));
    }
    let evidence = input.evidence.trim();
    if !(5..=2000).contains(&evidence.chars().count()) {
        return Err(invalid(
            "Enter supplier evidence between 5 and 2000 characters.",
        ));
    }
    if input.kind == "withdrawn" && !input.lines.is_empty() {
        return Err(invalid(
            "A supplier withdrawal must not carry promised quantities.",
        ));
    }
    if input.kind == "confirmed" && !(1..=100).contains(&input.lines.len()) {
        return Err(invalid("Record at least one promised quantity."));
    }
    let mut seen: Vec<(&str, &str)> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if !promise_id_ok(&line.order_line_id) {
            return Err(invalid("Use current purchase order lines."));
        }
        if !promise_quantity_ok(&line.quantity) {
            return Err(invalid(
                "Use a positive promised quantity with at most three decimal places.",
            ));
        }
        if !valid_date(&line.promised_date)
            || line.promised_date.as_str() < input.confirmation_date.as_str()
        {
            return Err(invalid(
                "Use promised dates on or after the supplier confirmation date.",
            ));
        }
        let pair = (line.order_line_id.as_str(), line.promised_date.as_str());
        if seen.contains(&pair) {
            return Err(invalid(
                "Use a unique purchase line and promised date for each supplier quantity.",
            ));
        }
        seen.push(pair);
        lines.push(serde_json::json!({
            "orderLineId": line.order_line_id,
            "quantity": line.quantity,
            "promisedDate": line.promised_date,
        }));
    }
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "kind": input.kind,
        "confirmationDate": input.confirmation_date,
        "supplierReference": reference,
        "evidence": evidence,
        "lines": lines,
    })
    .to_string())
}

fn promise_receipt_of(
    data: &Value,
    id: &str,
    input: &PromiseRecordInput,
    key: &str,
) -> Result<PromiseReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier promise receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let promise_id = req_text(data, "promiseId").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let want_promise = format!("supplier-promise-{key}");
    let want_version = input.expected_version.checked_add(1).ok_or_else(bad)?;
    if rid != id || promise_id != want_promise || version != want_version {
        return Err(bad());
    }
    Ok(PromiseReceipt {
        id: rid,
        promise_id,
        version,
    })
}

fn valid_stock_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn continue_percent_decode_strict(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let high = (*bytes.get(index + 1)? as char).to_digit(16)?;
                let low = (*bytes.get(index + 2)? as char).to_digit(16)?;
                decoded.push((high * 16 + low) as u8);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

fn continue_percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                match (
                    (bytes[index + 1] as char).to_digit(16),
                    (bytes[index + 2] as char).to_digit(16),
                ) {
                    (Some(high), Some(low)) => {
                        decoded.push((high * 16 + low) as u8);
                        index += 3;
                    }
                    _ => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

pub fn safe_account_return_path(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "/".into();
    };
    if value.is_empty()
        || value.chars().count() > 4096
        || !value.starts_with('/')
        || value.starts_with("//")
        || value
            .chars()
            .any(|ch| ch == '\\' || ch.is_whitespace() || (ch as u32) <= 0x1f || ch as u32 == 0x7f)
    {
        return "/".into();
    }
    let Some(decoded) = continue_percent_decode_strict(value) else {
        return "/".into();
    };
    if decoded.starts_with("//")
        || decoded
            .chars()
            .any(|ch| ch == '\\' || (ch as u32) <= 0x1f || ch as u32 == 0x7f)
    {
        return "/".into();
    }
    let without_fragment = value.split('#').next().unwrap_or_default();
    let (raw_pathname, raw_search) = match without_fragment.split_once('?') {
        Some((pathname, search)) => (pathname, search),
        None => (without_fragment, ""),
    };
    let decoded_pathname = continue_percent_decode_strict(raw_pathname).unwrap_or_default();
    for blocked in ["sso", "api/auth", "login", "product-entry"] {
        let prefix = format!("/{blocked}");
        if decoded_pathname == prefix || decoded_pathname.starts_with(&format!("{prefix}/")) {
            return "/".into();
        }
    }
    let kept: Vec<String> = raw_search
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or_default();
            !matches!(
                continue_percent_decode_lossy(name).as_str(),
                "code" | "state" | "token" | "session_token" | "_rsc"
            )
        })
        .map(str::to_owned)
        .collect();
    if kept.is_empty() {
        raw_pathname.to_owned()
    } else {
        format!("{raw_pathname}?{}", kept.join("&"))
    }
}

pub fn account_continue_href(req: &AccountContinueRequest) -> Result<String, SupplyError> {
    if let Some(company_id) = &req.company_id
        && !valid_stock_id(company_id)
    {
        return Err(SupplyError::Invalid(
            "Choose the company for this Supply continuation.".into(),
        ));
    }
    if req.resume {
        match &req.account {
            Some(account) if valid_stock_id(account) => {}
            _ => {
                return Err(SupplyError::Invalid(
                    "Name the original account for this Supply continuation.".into(),
                ));
            }
        }
    } else if req.account.is_some() {
        return Err(SupplyError::Invalid(
            "Name the original account only when resuming it.".into(),
        ));
    }
    let next = safe_account_return_path(req.next.as_deref());
    let mut params = vec![format!("next={}", escape(&next))];
    if let Some(company_id) = &req.company_id {
        params.push(format!("companyId={}", escape(company_id)));
    }
    if req.resume {
        params.push("resume=1".to_owned());
        params.push(format!(
            "account={}",
            escape(req.account.as_deref().unwrap_or_default())
        ));
    }
    Ok(format!("/account/continue?{}", params.join("&")))
}

pub fn account_resumed_of(body: &str) -> Option<AccountResumed> {
    if body.len() > 65_536 {
        return None;
    }
    let marker = "parent.postMessage(";
    let start = body.find(marker)? + marker.len();
    let json_start = body[start..].find('{').map(|index| start + index)?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut end = None;
    for (index, byte) in body.bytes().enumerate().skip(json_start) {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
        } else if byte == b'"' {
            in_string = true;
        } else if byte == b'{' {
            depth += 1;
        } else if byte == b'}' {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                end = Some(index + 1);
                break;
            }
        }
    }
    let value: Value = serde_json::from_str(&body[json_start..end?]).ok()?;
    let object = value.as_object()?;
    if object.len() != 3 {
        return None;
    }
    if object.get("type").and_then(Value::as_str) != Some("erpx:account-resumed") {
        return None;
    }
    let ok = object.get("ok").and_then(Value::as_bool)?;
    let user_id = object.get("userId").and_then(Value::as_str)?;
    if !valid_stock_id(user_id) {
        return None;
    }
    Some(AccountResumed {
        ok,
        user_id: user_id.to_owned(),
    })
}

pub fn account_resume_ok(outcome: &AccountResumed, expected_user_id: &str) -> bool {
    outcome.ok && valid_stock_id(expected_user_id) && outcome.user_id == expected_user_id
}

fn count_of(row: &Value) -> Option<StockCount> {
    let id = req_text(row, "id")?;
    if !valid_stock_id(&id) {
        return None;
    }
    let number = req_text(row, "number")?;
    let status = req_text(row, "status")?;
    if number.is_empty()
        || !matches!(
            status.as_str(),
            "draft" | "submitted" | "approved" | "rejected" | "cancelled" | "posted"
        )
    {
        return None;
    }
    let version = req_minor(row, "version")?;
    let count_date = req_text(row, "count_date")?;
    let net_value_minor = req_minor(row, "net_value_minor")?;
    if !(1..=MAX_SAFE).contains(&version)
        || !valid_date(&count_date)
        || !bounded_signed(net_value_minor)
    {
        return None;
    }
    Some(StockCount {
        id,
        number,
        status,
        version,
        warehouse_name: req_text(row, "warehouse_name")?,
        count_date,
        reason: req_text(row, "reason")?,
        net_value_minor,
    })
}

fn count_query_suffix(query: &StockCountPageQuery) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if query.q.chars().count() > 1000 || query.q.chars().any(char::is_control) {
        return Err(invalid("Use a shorter stock count search."));
    }
    if query.status.chars().count() > 100 || query.status.chars().any(char::is_control) {
        return Err(invalid("Use a current stock count status."));
    }
    if let Some(cursor) = query.cursor.as_deref() {
        if cursor.is_empty()
            || cursor.chars().count() > 4096
            || cursor.chars().any(char::is_control)
        {
            return Err(invalid("Use the cursor from the current stock count page."));
        }
    }
    let mut params: Vec<String> = Vec::new();
    if !query.q.is_empty() {
        params.push(format!("q={}", escape(&query.q)));
    }
    if !query.status.is_empty() {
        params.push(format!("status={}", escape(&query.status)));
    }
    if let Some(cursor) = query.cursor.as_deref() {
        params.push(format!("cursor={}", escape(cursor)));
    }
    if params.is_empty() {
        Ok("/stock-counts/page".to_owned())
    } else {
        Ok(format!("/stock-counts/page?{}", params.join("&")))
    }
}

fn count_cursor_of(data: &Value, key: &str) -> Result<Option<String>, SupplyError> {
    let bad = || SupplyError::Unavailable("missing stock count page cursor".to_owned());
    match data.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(value))
            if !value.is_empty()
                && value.chars().count() <= 4096
                && !value.chars().any(char::is_control) =>
        {
            Ok(Some(value.clone()))
        }
        _ => Err(bad()),
    }
}

fn count_page_of(data: &Value) -> Result<StockCountPage, SupplyError> {
    let bad = |message: &str| SupplyError::Unavailable(message.to_owned());
    let next_cursor = count_cursor_of(data, "nextCursor")?;
    let previous_cursor = count_cursor_of(data, "previousCursor")?;
    let has_more = match data.get("hasMore") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(bad("missing stock count page hasMore")),
    };
    if has_more != next_cursor.is_some() {
        return Err(bad("inconsistent stock count page hasMore"));
    }
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing items in Supply response"))?;
    if rows.len() > 30 {
        return Err(bad("too many stock counts in Supply response"));
    }
    let mut items = Vec::new();
    for row in rows {
        let item = count_of(row).ok_or_else(|| bad("malformed stock count row"))?;
        if items.iter().any(|seen: &StockCount| seen.id == item.id) {
            return Err(bad("duplicate stock count"));
        }
        items.push(item);
    }
    Ok(StockCountPage {
        items,
        next_cursor,
        previous_cursor,
        has_more,
    })
}

fn count_line_of(row: &Value) -> Option<StockCountLine> {
    let product_id = req_text(row, "product_id")?;
    if !valid_stock_id(&product_id) {
        return None;
    }
    let description = req_text(row, "description")
        .filter(|value| !value.is_empty())
        .or_else(|| req_text(row, "sku").filter(|value| !value.is_empty()))
        .unwrap_or_else(|| product_id.clone());
    let item = StockCountLine {
        product_id,
        description,
        unit: req_text(row, "unit")?,
        snapshot_quantity_milli: req_minor(row, "snapshot_quantity_milli")?,
        counted_quantity_milli: req_minor(row, "counted_quantity_milli")?,
        snapshot_value_minor: req_minor(row, "snapshot_value_minor")?,
        counted_value_minor: req_minor(row, "counted_value_minor")?,
        snapshot_version: req_minor(row, "snapshot_version")?,
        current_version: req_minor(row, "current_version")?,
    };
    if !bounded_at_least_zero(item.snapshot_quantity_milli)
        || !bounded_at_least_zero(item.counted_quantity_milli)
        || !bounded_at_least_zero(item.snapshot_value_minor)
        || !bounded_at_least_zero(item.counted_value_minor)
        || !bounded_at_least_zero(item.snapshot_version)
        || !bounded_at_least_zero(item.current_version)
    {
        return None;
    }
    Some(item)
}

fn count_lot_line_of(row: &Value) -> Option<StockCountLotLine> {
    let id = req_text(row, "id")?;
    if !valid_stock_id(&id) {
        return None;
    }
    let tracking_mode = req_text(row, "tracking_mode")?;
    let lot_code = opt_required_text(row, "lot_code", 200)?;
    let serial_number = opt_required_text(row, "serial_number", 200)?;
    let identity_ok = match tracking_mode.as_str() {
        "lot" => lot_code.is_some(),
        "serial" => serial_number.is_some(),
        _ => false,
    };
    if !identity_ok {
        return None;
    }
    let source_lot_id = match row.get("source_lot_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if valid_stock_id(value) => Some(value.clone()),
        _ => return None,
    };
    let item = StockCountLotLine {
        id,
        lot_code,
        serial_number,
        source_lot_id,
        snapshot_quantity_milli: req_minor(row, "snapshot_quantity_milli")?,
        counted_quantity_milli: req_minor(row, "counted_quantity_milli")?,
        snapshot_value_minor: req_minor(row, "snapshot_value_minor")?,
        counted_value_minor: req_minor(row, "counted_value_minor")?,
        snapshot_version: req_minor(row, "snapshot_version")?,
        current_version: req_minor(row, "current_version")?,
    };
    if !bounded_at_least_zero(item.snapshot_quantity_milli)
        || !bounded_at_least_zero(item.counted_quantity_milli)
        || !bounded_at_least_zero(item.snapshot_value_minor)
        || !bounded_at_least_zero(item.counted_value_minor)
        || !bounded_at_least_zero(item.snapshot_version)
        || !bounded_at_least_zero(item.current_version)
    {
        return None;
    }
    Some(item)
}

fn count_decision_of(row: &Value) -> Option<StockCountDecision> {
    let id = req_text(row, "id")?;
    let action = req_text(row, "action")?;
    let actor_name = req_text(row, "actor_name")?;
    if !valid_stock_id(&id)
        || !matches!(action.as_str(), "approve" | "post" | "reject" | "cancel")
        || actor_name.is_empty()
    {
        return None;
    }
    let item = StockCountDecision {
        id,
        action,
        actor_name,
        reason: req_text(row, "reason")?,
        reviewed_version: req_minor(row, "reviewed_version")?,
        created_at: req_minor(row, "created_at")?,
    };
    if !transit_version_ok(item.reviewed_version) || !bounded_at_least_zero(item.created_at) {
        return None;
    }
    Some(item)
}

fn count_history_entry_of(row: &Value) -> Option<StockCountHistoryEntry> {
    let id = req_text(row, "id")?;
    let action = req_text(row, "action")?;
    let actor_name = req_text(row, "actor_name")?;
    if !valid_stock_id(&id) || action.is_empty() || actor_name.is_empty() {
        return None;
    }
    let item = StockCountHistoryEntry {
        id,
        action,
        actor_name,
        created_at: req_minor(row, "created_at")?,
    };
    if !bounded_at_least_zero(item.created_at) {
        return None;
    }
    Some(item)
}

fn count_quality_hold(row: &Value) -> Result<Option<String>, SupplyError> {
    match row.get("quality_hold_id") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() && value.len() <= 200 => {
            Ok(Some(value.clone()))
        }
        _ => Err(SupplyError::Unavailable(
            "malformed stock count quality hold".into(),
        )),
    }
}

fn transition_body(input: &StockCountTransitionInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !matches!(
        input.action.as_str(),
        "submit" | "approve" | "post" | "reject" | "cancel"
    ) {
        return Err(invalid("Choose a valid count action."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the stock count before continuing."));
    }
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if input.action != "submit" && reason.is_none() {
        return Err(invalid("Reason needs between 3 and 2000 characters."));
    }
    if let Some(value) = reason {
        if !(3..=2000).contains(&value.chars().count()) {
            return Err(invalid("Reason needs between 3 and 2000 characters."));
        }
    }
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
    });
    if let Some(value) = reason {
        body["reason"] = Value::String(value.to_owned());
    }
    Ok(body.to_string())
}

fn next_count_status(action: &str) -> Option<&'static str> {
    match action {
        "submit" => Some("submitted"),
        "approve" => Some("approved"),
        "post" => Some("posted"),
        "reject" => Some("rejected"),
        "cancel" => Some("cancelled"),
        _ => None,
    }
}

fn count_receipt_of(
    data: &Value,
    id: &str,
    input: &StockCountTransitionInput,
) -> Result<StockCountTransitionReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed stock count transition receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let want_status = next_count_status(&input.action).ok_or_else(bad)?;
    let want_version = input.expected_version.checked_add(1).ok_or_else(bad)?;
    let journal_ok = match data.get("journalId") {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => !value.is_empty() && value.len() <= 200,
        Some(_) => false,
    };
    if rid != id || version != want_version || status != want_status || !journal_ok {
        return Err(bad());
    }
    Ok(StockCountTransitionReceipt {
        id: rid,
        status,
        version,
    })
}

fn transfer_company_ok(row: &Value, company: Option<&str>) -> bool {
    company.is_none() || req_text(row, "company_id").as_deref() == company
}

fn transfer_of(row: &Value) -> Option<Transfer> {
    let id = req_text(row, "id")?;
    if !valid_stock_id(&id) {
        return None;
    }
    let number = req_text(row, "number")?;
    let status = req_text(row, "status")?;
    if number.is_empty()
        || number.chars().count() > 200
        || !matches!(
            status.as_str(),
            "draft" | "submitted" | "rejected" | "posted" | "cancelled"
        )
    {
        return None;
    }
    let version = req_minor(row, "version")?;
    let transfer_date = req_text(row, "transfer_date")?;
    let total_value_minor = req_minor(row, "total_value_minor")?;
    let currency = req_text(row, "currency")?;
    let source_warehouse_id = req_text(row, "source_warehouse_id")?;
    let target_warehouse_id = req_text(row, "target_warehouse_id")?;
    let delivery_mode = req_text(row, "delivery_mode")?;
    if !(1..=MAX_SAFE).contains(&version)
        || !valid_date(&transfer_date)
        || !bounded_at_least_zero(total_value_minor)
        || currency.is_empty()
        || currency.chars().count() > 32
        || !valid_stock_id(&source_warehouse_id)
        || !valid_stock_id(&target_warehouse_id)
        || source_warehouse_id == target_warehouse_id
        || !matches!(delivery_mode.as_str(), "direct" | "transit")
    {
        return None;
    }
    let reason = req_text(row, "reason")?;
    if reason.chars().count() > 2000 {
        return None;
    }
    Some(Transfer {
        id,
        number,
        status,
        version,
        transfer_date,
        reason,
        total_value_minor,
        currency,
        source_warehouse_id,
        source_warehouse_name: req_text(row, "source_warehouse_name")?,
        target_warehouse_id,
        target_warehouse_name: req_text(row, "target_warehouse_name")?,
        delivery_mode,
    })
}

fn next_transfer_status(action: &str) -> Option<&'static str> {
    match action {
        "submit" => Some("submitted"),
        "post" => Some("posted"),
        "reject" => Some("rejected"),
        "cancel" => Some("cancelled"),
        _ => None,
    }
}

fn transfer_transition_body(
    input: &TransferTransitionInput,
    key: &str,
) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if next_transfer_status(&input.action).is_none() {
        return Err(invalid("Choose a valid transfer action."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the warehouse transfer before continuing."));
    }
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if input.action != "submit" && reason.is_none() {
        return Err(invalid("Reason needs between 3 and 2000 characters."));
    }
    if let Some(value) = reason {
        if !(3..=2000).contains(&value.chars().count()) {
            return Err(invalid("Reason needs between 3 and 2000 characters."));
        }
    }
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
    });
    if let Some(value) = reason {
        body["reason"] = Value::String(value.to_owned());
    }
    Ok(body.to_string())
}

fn transfer_receipt_of(
    data: &Value,
    id: &str,
    input: &TransferTransitionInput,
) -> Result<TransferTransitionReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed warehouse transfer receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let want_status = next_transfer_status(&input.action).ok_or_else(bad)?;
    let want_version = input.expected_version.checked_add(1).ok_or_else(bad)?;
    if rid != id || version != want_version || status != want_status {
        return Err(bad());
    }
    Ok(TransferTransitionReceipt {
        id: rid,
        status,
        version,
    })
}

fn transfer_stock_of(row: &Value) -> Option<TransferStockOption> {
    let item = TransferStockOption {
        warehouse_id: req_text(row, "warehouse_id")?,
        product_id: req_text(row, "product_id")?,
        sku: req_text(row, "sku")?,
        name: req_text(row, "name")?,
        unit: req_text(row, "unit")?,
        tracking_mode: req_text(row, "tracking_mode")?,
        quantity_milli: req_minor(row, "quantity_milli")?,
        available_milli: req_minor(row, "available_milli")?,
        value_minor: req_minor(row, "value_minor")?,
        version: req_minor(row, "version")?,
    };
    if !valid_stock_id(&item.warehouse_id)
        || !valid_stock_id(&item.product_id)
        || item.sku.len() > 200
        || item.name.trim().is_empty()
        || item.name.len() > 1000
        || item.unit.len() > 100
        || !matches!(item.tracking_mode.as_str(), "none" | "lot" | "serial")
        || !bounded_at_least_zero(item.quantity_milli)
        || !bounded_at_least_zero(item.available_milli)
        || item.available_milli > item.quantity_milli
        || !bounded_at_least_zero(item.value_minor)
        || !bounded_at_least_zero(item.version)
    {
        return None;
    }
    Some(item)
}

fn transfer_lot_of(row: &Value) -> Option<TransferLotOption> {
    let quality_held = match row.get("quality_held") {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) if value.as_i64() == Some(0) => false,
        Some(Value::Number(value)) if value.as_i64() == Some(1) => true,
        _ => return None,
    };
    let item = TransferLotOption {
        id: req_text(row, "id")?,
        product_id: req_text(row, "product_id")?,
        warehouse_id: req_text(row, "warehouse_id")?,
        tracking_mode: req_text(row, "tracking_mode")?,
        lot_code: opt_text(row, "lot_code")?,
        serial_number: opt_text(row, "serial_number")?,
        expiry_date: opt_text(row, "expiry_date")?,
        quantity_milli: req_minor(row, "quantity_milli")?,
        value_minor: req_minor(row, "value_minor")?,
        quality_held,
    };
    if !valid_stock_id(&item.id)
        || !valid_stock_id(&item.product_id)
        || !valid_stock_id(&item.warehouse_id)
        || !matches!(item.tracking_mode.as_str(), "lot" | "serial")
        || item
            .lot_code
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.len() > 200)
        || item
            .serial_number
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.len() > 200)
        || item
            .expiry_date
            .as_ref()
            .is_some_and(|value| !valid_date(value))
        || !bounded_at_least_zero(item.quantity_milli)
        || !bounded_at_least_zero(item.value_minor)
    {
        return None;
    }
    Some(item)
}

fn transfer_options_of(data: &Value) -> Result<TransferOptions, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed warehouse transfer options".into());
    for key in ["warehouses", "sources", "stock", "lots"] {
        array_of(data, key, key)?;
    }
    let pick = |key: &str| {
        data.get(key)
            .and_then(Value::as_array)
            .ok_or_else(bad)
            .map(|rows| rows.to_vec())
    };
    let mut warehouses = Vec::new();
    for row in pick("warehouses")?.iter() {
        let item = warehouse_option_of(row).ok_or_else(bad)?;
        if warehouses.iter().any(|seen: &CountWarehouseOption| seen.id == item.id) {
            return Err(bad());
        }
        warehouses.push(item);
    }
    let mut sources = Vec::new();
    for row in pick("sources")?.iter() {
        let item = warehouse_option_of(row).ok_or_else(bad)?;
        if sources.iter().any(|seen: &CountWarehouseOption| seen.id == item.id) {
            return Err(bad());
        }
        sources.push(item);
    }
    let mut stock = Vec::new();
    for row in pick("stock")?.iter() {
        let item = transfer_stock_of(row).ok_or_else(bad)?;
        if stock.iter().any(|seen: &TransferStockOption| {
            seen.warehouse_id == item.warehouse_id && seen.product_id == item.product_id
        }) {
            return Err(bad());
        }
        stock.push(item);
    }
    let mut lots = Vec::new();
    for row in pick("lots")?.iter() {
        let item = transfer_lot_of(row).ok_or_else(bad)?;
        if lots.iter().any(|seen: &TransferLotOption| seen.id == item.id) {
            return Err(bad());
        }
        lots.push(item);
    }
    Ok(TransferOptions {
        warehouses,
        sources,
        stock,
        lots,
    })
}

fn positive_quantity_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if valid_quantity_shape(trimmed)
        && trimmed.bytes().any(|byte| (b'1'..=b'9').contains(&byte))
    {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn transfer_save_body(input: &TransferSaveInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !valid_stock_id(&input.source_warehouse_id) {
        return Err(invalid("Choose a source warehouse."));
    }
    if !valid_stock_id(&input.target_warehouse_id) {
        return Err(invalid("Choose a receiving warehouse."));
    }
    if input.source_warehouse_id == input.target_warehouse_id {
        return Err(invalid(
            "Choose different source and receiving warehouses.",
        ));
    }
    if !valid_date(&input.transfer_date) {
        return Err(invalid("Choose a valid transfer date."));
    }
    let mode = input.delivery_mode.trim();
    if !matches!(mode, "direct" | "transit") {
        return Err(invalid("Choose a delivery mode."));
    }
    let due = input
        .arrival_due_date
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if due.is_some_and(|value| !valid_date(value)) {
        return Err(invalid("Choose a valid arrival date."));
    }
    if mode == "transit" {
        let value = due.ok_or_else(|| {
            invalid("Choose an arrival date on or after the transfer date.")
        })?;
        if value < input.transfer_date.as_str() {
            return Err(invalid(
                "Choose an arrival date on or after the transfer date.",
            ));
        }
    }
    let reason = input.reason.trim();
    if !(5..=2000).contains(&reason.chars().count()) {
        return Err(invalid("Reason needs between 5 and 2000 characters."));
    }
    if !(1..=20).contains(&input.lines.len()) {
        return Err(invalid("Transfer between one and twenty product lines."));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if !valid_stock_id(&line.product_id) {
            return Err(invalid("Each line needs a product."));
        }
        if seen.contains(&line.product_id.as_str()) {
            return Err(invalid("Use one line per product."));
        }
        seen.push(line.product_id.as_str());
        let quantity = positive_quantity_text(&line.quantity).ok_or_else(|| {
            invalid("Quantity must be a positive number with up to 3 decimal places.")
        })?;
        if line.allocations.len() > 200 {
            return Err(invalid("Use at most 200 lot allocations per product."));
        }
        let mut lot_seen: Vec<&str> = Vec::with_capacity(line.allocations.len());
        let mut allocations = Vec::with_capacity(line.allocations.len());
        for allocation in &line.allocations {
            if !valid_stock_id(&allocation.lot_id) {
                return Err(invalid("Choose a lot or serial for each allocation."));
            }
            if lot_seen.contains(&allocation.lot_id.as_str()) {
                return Err(invalid("Use each lot or serial once per transfer line."));
            }
            lot_seen.push(allocation.lot_id.as_str());
            let allocated = positive_quantity_text(&allocation.quantity).ok_or_else(|| {
                invalid("Allocation quantity must be positive with up to 3 decimal places.")
            })?;
            allocations.push(serde_json::json!({
                "lotId": allocation.lot_id,
                "quantity": allocated,
            }));
        }
        lines.push(serde_json::json!({
            "productId": line.product_id,
            "quantity": quantity,
            "allocations": allocations,
        }));
    }
    let mut body = serde_json::json!({
        "sourceWarehouseId": input.source_warehouse_id,
        "targetWarehouseId": input.target_warehouse_id,
        "transferDate": input.transfer_date,
        "deliveryMode": mode,
        "reason": reason,
        "lines": lines,
    });
    if let Some(value) = due {
        body["arrivalDueDate"] = Value::String(value.to_owned());
    }
    Ok(body.to_string())
}

fn transfer_create_receipt_of(
    data: &Value,
    key: &str,
) -> Result<TransferSaveReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed warehouse transfer receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    if rid != format!("transfer-{key}") || version != 1 || status != "draft" {
        return Err(bad());
    }
    Ok(TransferSaveReceipt {
        id: rid,
        status,
        version,
    })
}

fn transit_of(row: &Value) -> Option<Transit> {
    let id = req_text(row, "id")?;
    let number = req_text(row, "number")?;
    let status = req_text(row, "status")?;
    if !valid_stock_id(&id)
        || number.is_empty()
        || number.chars().count() > 200
        || !matches!(
            status.as_str(),
            "awaiting_dispatch" | "in_transit" | "completed" | "cancelled"
        )
    {
        return None;
    }
    let version = req_minor(row, "version")?;
    let due_date = req_text(row, "due_date")?;
    let currency = req_text(row, "currency")?;
    let transfer_id = req_text(row, "transfer_id")?;
    let pending_losses = req_minor(row, "pending_losses")?;
    let receivable_count = req_minor(row, "receivable_count")?;
    let dispatch_date = opt_text(row, "dispatch_date")?;
    let tracking_reference = opt_text(row, "tracking_reference")?;
    if !(1..=MAX_SAFE).contains(&version)
        || !valid_date(&due_date)
        || currency.is_empty()
        || currency.chars().count() > 32
        || !valid_stock_id(&transfer_id)
        || !bounded_at_least_zero(pending_losses)
        || !bounded_at_least_zero(receivable_count)
        || dispatch_date.as_ref().is_some_and(|value| !valid_date(value))
        || tracking_reference
            .as_ref()
            .is_some_and(|value| value.is_empty() || value.chars().count() > 160)
    {
        return None;
    }
    Some(Transit {
        id,
        number,
        status,
        version,
        transfer_id,
        source_name: req_text(row, "source_name")?,
        target_name: req_text(row, "target_name")?,
        due_date,
        currency,
        dispatch_date,
        tracking_reference,
        pending_losses,
        receivable_count,
    })
}

fn transit_line_of(row: &Value) -> Option<TransitLine> {
    let item = TransitLine {
        id: req_text(row, "id")?,
        product_id: req_text(row, "product_id")?,
        sku: req_text(row, "sku")?,
        name: req_text(row, "name")?,
        tracking_mode: req_text(row, "tracking_mode")?,
        quantity_milli: req_minor(row, "quantity_milli")?,
        received_milli: req_minor(row, "received_milli")?,
        lost_milli: req_minor(row, "lost_milli")?,
        pending_loss_milli: req_minor(row, "pending_loss_milli")?,
        value_minor: req_minor(row, "value_minor")?,
        settled_value_minor: req_minor(row, "settled_value_minor")?,
    };
    if !valid_stock_id(&item.id)
        || !valid_stock_id(&item.product_id)
        || item.sku.len() > 200
        || item.name.trim().is_empty()
        || item.name.len() > 1000
        || !matches!(item.tracking_mode.as_str(), "none" | "lot" | "serial")
        || !(1..=MAX_SAFE).contains(&item.quantity_milli)
        || !bounded_at_least_zero(item.received_milli)
        || !bounded_at_least_zero(item.lost_milli)
        || !bounded_at_least_zero(item.pending_loss_milli)
        || item.received_milli > item.quantity_milli
        || item.lost_milli > item.quantity_milli
        || item.pending_loss_milli > item.quantity_milli
        || item
            .received_milli
            .checked_add(item.lost_milli)
            .and_then(|total| total.checked_add(item.pending_loss_milli))
            .is_none_or(|total| total > item.quantity_milli)
        || !bounded_at_least_zero(item.value_minor)
        || !bounded_at_least_zero(item.settled_value_minor)
        || item.settled_value_minor > item.value_minor
    {
        return None;
    }
    Some(item)
}

fn transit_lot_of(row: &Value) -> Option<TransitLot> {
    let item = TransitLot {
        id: req_text(row, "id")?,
        transit_line_id: req_text(row, "transit_line_id")?,
        lot_code: opt_text(row, "lot_code")?,
        serial_number: opt_text(row, "serial_number")?,
        expiry_date: opt_text(row, "expiry_date")?,
        quantity_milli: req_minor(row, "quantity_milli")?,
        received_milli: req_minor(row, "received_milli")?,
        lost_milli: req_minor(row, "lost_milli")?,
        pending_loss_milli: req_minor(row, "pending_loss_milli")?,
    };
    if !valid_stock_id(&item.id)
        || !valid_stock_id(&item.transit_line_id)
        || item
            .lot_code
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.len() > 200)
        || item
            .serial_number
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.len() > 200)
        || item
            .expiry_date
            .as_ref()
            .is_some_and(|value| !valid_date(value))
        || !(1..=MAX_SAFE).contains(&item.quantity_milli)
        || !bounded_at_least_zero(item.received_milli)
        || !bounded_at_least_zero(item.lost_milli)
        || !bounded_at_least_zero(item.pending_loss_milli)
        || item
            .received_milli
            .checked_add(item.lost_milli)
            .and_then(|total| total.checked_add(item.pending_loss_milli))
            .is_none_or(|total| total > item.quantity_milli)
    {
        return None;
    }
    Some(item)
}

fn transit_event_of(row: &Value) -> Option<TransitEvent> {
    let item = TransitEvent {
        id: req_text(row, "id")?,
        kind: req_text(row, "kind")?,
        line_id: opt_text(row, "line_id")?,
        quantity_milli: req_minor(row, "quantity_milli")?,
        movement_date: req_text(row, "movement_date")?,
        evidence: req_text(row, "evidence")?,
        actor_id: req_text(row, "actor_id")?,
        proposal_id: opt_text(row, "proposal_id")?,
        resolution: opt_text(row, "resolution")?,
    };
    if !valid_stock_id(&item.id)
        || !matches!(
            item.kind.as_str(),
            "dispatch" | "receipt" | "loss_requested" | "loss_approved" | "loss_rejected" | "cancel"
        )
        || item
            .line_id
            .as_ref()
            .is_some_and(|value| !valid_stock_id(value))
        || !bounded_at_least_zero(item.quantity_milli)
        || !valid_date(&item.movement_date)
        || item.evidence.chars().count() > 2000
        || !valid_stock_id(&item.actor_id)
        || item
            .proposal_id
            .as_ref()
            .is_some_and(|value| !valid_stock_id(value))
        || item
            .resolution
            .as_ref()
            .is_some_and(|value| !matches!(value.as_str(), "loss_approved" | "loss_rejected"))
    {
        return None;
    }
    Some(item)
}

fn transit_bounded_text(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    if (min..=max).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn transit_version_ok(version: i64) -> bool {
    (1..=MAX_SAFE).contains(&version)
}

fn transit_allocations_body(
    allocations: &[TransitLotAllocationInput],
) -> Result<Vec<Value>, SupplyError> {
    if allocations.len() > 500 {
        return Err(SupplyError::Invalid(
            "Use at most 500 lot allocations.".to_owned(),
        ));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(allocations.len());
    let mut out = Vec::with_capacity(allocations.len());
    for allocation in allocations {
        if !valid_stock_id(&allocation.transit_lot_id) {
            return Err(SupplyError::Invalid(
                "Choose a lot or serial for each allocation.".to_owned(),
            ));
        }
        if seen.contains(&allocation.transit_lot_id.as_str()) {
            return Err(SupplyError::Invalid(
                "Use each lot or serial once.".to_owned(),
            ));
        }
        seen.push(allocation.transit_lot_id.as_str());
        let quantity = positive_quantity_text(&allocation.quantity).ok_or_else(|| {
            SupplyError::Invalid(
                "Allocation quantity must be positive with up to 3 decimal places.".to_owned(),
            )
        })?;
        out.push(serde_json::json!({
            "transitLotId": allocation.transit_lot_id,
            "quantity": quantity,
        }));
    }
    Ok(out)
}

fn transit_act_body(input: &TransitActInput, key: &str) -> Result<(String, String), SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    match input {
        TransitActInput::Dispatch(value) => {
            if !transit_version_ok(value.expected_version) {
                return Err(invalid("Refresh the transport record before continuing."));
            }
            if !valid_date(&value.date) {
                return Err(invalid("Choose a valid dispatch date."));
            }
            let tracking = transit_bounded_text(&value.tracking_reference, 3, 160)
                .ok_or_else(|| invalid("Tracking reference needs between 3 and 160 characters."))?;
            let evidence = transit_bounded_text(&value.evidence, 5, 2000)
                .ok_or_else(|| invalid("Evidence needs between 5 and 2000 characters."))?;
            let body = serde_json::json!({
                "expectedVersion": value.expected_version,
                "attachmentSetIds": [],
                "date": value.date,
                "trackingReference": tracking,
                "evidence": evidence,
            });
            Ok(("dispatch".to_owned(), body.to_string()))
        }
        TransitActInput::Receive(value) => {
            if !transit_version_ok(value.expected_version) {
                return Err(invalid("Refresh the transport record before continuing."));
            }
            if !valid_date(&value.date) {
                return Err(invalid("Choose a valid receiving date."));
            }
            let evidence = transit_bounded_text(&value.evidence, 5, 2000)
                .ok_or_else(|| invalid("Evidence needs between 5 and 2000 characters."))?;
            if !(1..=20).contains(&value.lines.len()) {
                return Err(invalid("Receive between one and twenty transport lines."));
            }
            let mut seen: Vec<&str> = Vec::with_capacity(value.lines.len());
            let mut lines = Vec::with_capacity(value.lines.len());
            for line in &value.lines {
                if !valid_stock_id(&line.line_id) {
                    return Err(invalid("Choose a transport line to receive."));
                }
                if seen.contains(&line.line_id.as_str()) {
                    return Err(invalid("Receive each transport line once."));
                }
                seen.push(line.line_id.as_str());
                let quantity = positive_quantity_text(&line.quantity).ok_or_else(|| {
                    invalid("Quantity must be positive with up to 3 decimal places.")
                })?;
                lines.push(serde_json::json!({
                    "lineId": line.line_id,
                    "quantity": quantity,
                    "allocations": transit_allocations_body(&line.allocations)?,
                }));
            }
            let body = serde_json::json!({
                "expectedVersion": value.expected_version,
                "attachmentSetIds": [],
                "date": value.date,
                "evidence": evidence,
                "lines": lines,
            });
            Ok(("receive".to_owned(), body.to_string()))
        }
        TransitActInput::Loss(value) => {
            if !transit_version_ok(value.expected_version) {
                return Err(invalid("Refresh the transport record before continuing."));
            }
            if !valid_date(&value.date) {
                return Err(invalid("Choose a valid discrepancy date."));
            }
            let evidence = transit_bounded_text(&value.evidence, 5, 2000)
                .ok_or_else(|| invalid("Evidence needs between 5 and 2000 characters."))?;
            if !valid_stock_id(&value.line_id) {
                return Err(invalid("Choose a transport line."));
            }
            let quantity = positive_quantity_text(&value.quantity)
                .ok_or_else(|| invalid("Quantity must be positive with up to 3 decimal places."))?;
            let body = serde_json::json!({
                "expectedVersion": value.expected_version,
                "attachmentSetIds": [],
                "date": value.date,
                "lineId": value.line_id,
                "quantity": quantity,
                "allocations": transit_allocations_body(&value.allocations)?,
                "evidence": evidence,
            });
            Ok(("loss".to_owned(), body.to_string()))
        }
        TransitActInput::DecideLoss(value) => {
            if !transit_version_ok(value.expected_version) {
                return Err(invalid("Refresh the transport record before continuing."));
            }
            if !valid_date(&value.date) {
                return Err(invalid("Choose a valid decision date."));
            }
            if !valid_stock_id(&value.proposal_id) {
                return Err(invalid("Refresh the pending discrepancy before continuing."));
            }
            if !matches!(value.decision.as_str(), "approve" | "reject") {
                return Err(invalid("Choose approve or reject."));
            }
            let evidence = transit_bounded_text(&value.evidence, 5, 2000)
                .ok_or_else(|| invalid("Evidence needs between 5 and 2000 characters."))?;
            let mut body = serde_json::json!({
                "expectedVersion": value.expected_version,
                "date": value.date,
                "proposalId": value.proposal_id,
                "decision": value.decision,
                "evidence": evidence,
            });
            if value.decision == "approve" {
                let period = value
                    .period_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|period| valid_stock_id(period))
                    .ok_or_else(|| invalid("Select the open period and loss expense account."))?;
                let account = value
                    .expense_account_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|account| valid_stock_id(account))
                    .ok_or_else(|| invalid("Select the open period and loss expense account."))?;
                body["periodId"] = Value::String(period.to_owned());
                body["expenseAccountId"] = Value::String(account.to_owned());
            }
            Ok(("decide-loss".to_owned(), body.to_string()))
        }
        TransitActInput::Cancel(value) => {
            if !transit_version_ok(value.expected_version) {
                return Err(invalid("Refresh the transport record before continuing."));
            }
            let reason = transit_bounded_text(&value.reason, 5, 2000)
                .ok_or_else(|| invalid("Cancellation reason needs between 5 and 2000 characters."))?;
            let body = serde_json::json!({
                "expectedVersion": value.expected_version,
                "reason": reason,
            });
            Ok(("cancel".to_owned(), body.to_string()))
        }
    }
}

fn transit_expected_version(input: &TransitActInput) -> i64 {
    match input {
        TransitActInput::Dispatch(value) => value.expected_version,
        TransitActInput::Receive(value) => value.expected_version,
        TransitActInput::Loss(value) => value.expected_version,
        TransitActInput::DecideLoss(value) => value.expected_version,
        TransitActInput::Cancel(value) => value.expected_version,
    }
}

fn transit_receipt_of(
    data: &Value,
    id: &str,
    input: &TransitActInput,
) -> Result<TransitActReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed stock in transit receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let want_version = transit_expected_version(input)
        .checked_add(1)
        .ok_or_else(bad)?;
    if rid != id || version != want_version {
        return Err(bad());
    }
    let mut receipt = TransitActReceipt {
        id: rid,
        version,
        status: None,
        proposal_id: None,
        journal_id: None,
    };
    match input {
        TransitActInput::Dispatch(_) => {
            let status = req_text(data, "status").ok_or_else(bad)?;
            if status != "in_transit" {
                return Err(bad());
            }
            receipt.status = Some(status);
        }
        TransitActInput::Cancel(_) => {
            let status = req_text(data, "status").ok_or_else(bad)?;
            if status != "cancelled" {
                return Err(bad());
            }
            receipt.status = Some(status);
        }
        TransitActInput::Receive(_) => {}
        TransitActInput::Loss(_) => {
            let proposal = req_text(data, "proposalId").ok_or_else(bad)?;
            if !valid_stock_id(&proposal) {
                return Err(bad());
            }
            receipt.proposal_id = Some(proposal);
        }
        TransitActInput::DecideLoss(value) => {
            let journal = match data.get("journalId") {
                None | Some(Value::Null) => None,
                Some(Value::String(text)) if valid_stock_id(text) => Some(text.clone()),
                _ => return Err(bad()),
            };
            let bound = match value.decision.as_str() {
                "approve" => journal.is_some(),
                "reject" => journal.is_none(),
                _ => false,
            };
            if !bound {
                return Err(bad());
            }
            receipt.journal_id = journal;
        }
    }
    Ok(receipt)
}

fn opt_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) => Some(Some(value.clone())),
        Some(_) => None,
    }
}

fn opt_minor(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => value.as_i64().map(Some),
    }
}

fn warehouse_option_of(row: &Value) -> Option<CountWarehouseOption> {
    let id = req_text(row, "id")?;
    let name = req_text(row, "name")?;
    if !valid_stock_id(&id) || name.trim().is_empty() || name.len() > 1000 {
        return None;
    }
    let branch_id = opt_text(row, "branch_id")?;
    if branch_id
        .as_ref()
        .is_some_and(|value| value.is_empty() || value.len() > 200)
    {
        return None;
    }
    Some(CountWarehouseOption {
        id,
        name,
        branch_id,
    })
}

fn product_option_of(row: &Value) -> Option<CountProductOption> {
    let id = req_text(row, "id")?;
    let name = req_text(row, "name")?;
    let tracking_mode = req_text(row, "tracking_mode")?;
    if !valid_stock_id(&id)
        || name.trim().is_empty()
        || name.len() > 1000
        || !matches!(tracking_mode.as_str(), "none" | "lot" | "serial")
    {
        return None;
    }
    let sku = req_text(row, "sku")?;
    let unit = req_text(row, "unit")?;
    if sku.len() > 200 || unit.len() > 100 {
        return None;
    }
    Some(CountProductOption {
        id,
        sku,
        name,
        unit,
        tracking_mode,
    })
}

fn stock_option_of(row: &Value) -> Option<CountStockOption> {
    let warehouse_id = req_text(row, "warehouse_id")?;
    let product_id = req_text(row, "product_id")?;
    if !valid_stock_id(&warehouse_id) || !valid_stock_id(&product_id) {
        return None;
    }
    let item = CountStockOption {
        warehouse_id,
        product_id,
        quantity_milli: req_minor(row, "quantity_milli")?,
        value_minor: req_minor(row, "value_minor")?,
        version: req_minor(row, "version")?,
    };
    if !bounded_at_least_zero(item.quantity_milli)
        || !bounded_at_least_zero(item.value_minor)
        || !bounded_at_least_zero(item.version)
    {
        return None;
    }
    Some(item)
}

fn options_of(data: &Value) -> Result<StockCountOptions, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed stock count options".into());
    let raw = data
        .get("options")
        .filter(|value| value.is_object())
        .ok_or_else(bad)?;
    for key in ["warehouses", "products", "stock", "lots"] {
        array_of(raw, key, key)?;
    }
    let currency = req_text(raw, "currency")
        .filter(|value| value.len() <= 32)
        .ok_or_else(bad)?;
    let pick = |key: &str| {
        raw.get(key)
            .and_then(Value::as_array)
            .ok_or_else(bad)
            .map(|rows| rows.to_vec())
    };
    let warehouses = pick("warehouses")?
        .iter()
        .map(|row| warehouse_option_of(row).ok_or_else(bad))
        .collect::<Result<Vec<CountWarehouseOption>, SupplyError>>()?;
    let products = pick("products")?
        .iter()
        .map(|row| product_option_of(row).ok_or_else(bad))
        .collect::<Result<Vec<CountProductOption>, SupplyError>>()?;
    let stock = pick("stock")?
        .iter()
        .map(|row| stock_option_of(row).ok_or_else(bad))
        .collect::<Result<Vec<CountStockOption>, SupplyError>>()?;
    Ok(StockCountOptions {
        warehouses,
        products,
        stock,
        currency,
    })
}

fn valid_money_shape(value: &str) -> bool {
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    !head.is_empty()
        && head.len() <= 12
        && head.bytes().all(|byte| byte.is_ascii_digit())
        && tail.is_none_or(|fraction| {
            !fraction.is_empty()
                && fraction.len() <= 2
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn save_quantity(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if valid_quantity_shape(trimmed) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn save_money(value: &Option<String>) -> Option<Option<String>> {
    match value {
        None => Some(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if valid_money_shape(trimmed) {
                Some(Some(trimmed.to_owned()))
            } else {
                None
            }
        }
    }
}

fn save_short_text(value: &Option<String>) -> Option<Option<String>> {
    match value {
        None => Some(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && trimmed.len() <= 200 {
                Some(Some(trimmed.to_owned()))
            } else {
                None
            }
        }
    }
}

fn save_date_text(value: &Option<String>) -> Option<Option<String>> {
    match value {
        None => Some(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Some(None)
            } else if valid_date(trimmed) {
                Some(Some(trimmed.to_owned()))
            } else {
                None
            }
        }
    }
}

fn save_body(
    input: &StockCountSaveInput,
    key: &str,
    revision: bool,
) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !valid_stock_id(&input.warehouse_id) {
        return Err(invalid("Choose a warehouse."));
    }
    if !valid_date(&input.count_date) {
        return Err(invalid("Choose a valid count date."));
    }
    let reason = input.reason.trim();
    if !(5..=2000).contains(&reason.chars().count()) {
        return Err(invalid("Reason needs between 5 and 2000 characters."));
    }
    match (revision, input.expected_version) {
        (true, Some(version)) if (1..=MAX_SAFE).contains(&version) => {}
        (true, _) => return Err(invalid("Refresh the stock count before continuing.")),
        (false, None) => {}
        (false, Some(_)) => return Err(invalid("Refresh the stock count before continuing.")),
    }
    if input.lines.is_empty() || input.lines.len() > 50 {
        return Err(invalid("Count between one and fifty products."));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if !valid_stock_id(&line.product_id) {
            return Err(invalid("Each line needs a product."));
        }
        if seen.contains(&line.product_id.as_str()) {
            return Err(invalid("Count each product once."));
        }
        seen.push(line.product_id.as_str());
        let counted = save_quantity(&line.counted_quantity).ok_or_else(|| {
            invalid("Counted quantity must be a number with up to 3 decimal places.")
        })?;
        let unit_cost = save_money(&line.unit_cost)
            .ok_or_else(|| invalid("Unit cost must be a number with up to 2 decimal places."))?;
        if line.allocations.len() > 500 {
            return Err(invalid("Use at most 500 lot allocations per product."));
        }
        let bad_alloc = || invalid("Each lot or serial allocation needs a counted quantity.");
        let mut allocations = Vec::with_capacity(line.allocations.len());
        for allocation in &line.allocations {
            let lot_id = match &allocation.lot_id {
                None => None,
                Some(value) if valid_stock_id(value) => Some(value.clone()),
                Some(_) => return Err(bad_alloc()),
            };
            let lot_code = save_short_text(&allocation.lot_code).ok_or_else(bad_alloc)?;
            let serial_number = save_short_text(&allocation.serial_number).ok_or_else(bad_alloc)?;
            let manufactured_date =
                save_date_text(&allocation.manufactured_date).ok_or_else(bad_alloc)?;
            let expiry_date = save_date_text(&allocation.expiry_date).ok_or_else(bad_alloc)?;
            let alloc_counted =
                save_quantity(&allocation.counted_quantity).ok_or_else(bad_alloc)?;
            let alloc_cost = save_money(&allocation.unit_cost).ok_or_else(bad_alloc)?;
            let mut row = serde_json::json!({ "countedQuantity": alloc_counted });
            if let Some(value) = lot_id {
                row["lotId"] = Value::String(value);
            }
            if let Some(value) = lot_code {
                row["lotCode"] = Value::String(value);
            }
            if let Some(value) = serial_number {
                row["serialNumber"] = Value::String(value);
            }
            if let Some(value) = manufactured_date {
                row["manufacturedDate"] = Value::String(value);
            }
            if let Some(value) = expiry_date {
                row["expiryDate"] = Value::String(value);
            }
            if let Some(value) = alloc_cost {
                row["unitCost"] = Value::String(value);
            }
            allocations.push(row);
        }
        let mut row = serde_json::json!({
            "productId": line.product_id,
            "countedQuantity": counted,
        });
        if let Some(value) = unit_cost {
            row["unitCost"] = Value::String(value);
        }
        if !allocations.is_empty() {
            row["allocations"] = Value::Array(allocations);
        }
        lines.push(row);
    }
    let mut body = serde_json::json!({
        "warehouseId": input.warehouse_id,
        "countDate": input.count_date,
        "reason": reason,
        "lines": lines,
    });
    if let Some(version) = input.expected_version {
        body["expectedVersion"] = Value::from(version);
    }
    Ok(body.to_string())
}

fn save_receipt_of(
    data: &Value,
    want_id: &str,
    want_version: i64,
) -> Result<StockCountSaveReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed stock count save receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    if rid != want_id || version != want_version || status != "draft" {
        return Err(bad());
    }
    Ok(StockCountSaveReceipt {
        id: rid,
        status,
        version,
    })
}

fn seed_line_id(row: &Value) -> Option<String> {
    let id = req_text(row, "id")?;
    if valid_stock_id(&id) { Some(id) } else { None }
}

fn seed_product_id(row: &Value) -> Option<String> {
    let product_id = req_text(row, "product_id")?;
    if valid_stock_id(&product_id) {
        Some(product_id)
    } else {
        None
    }
}

fn seed_lot_of(row: &Value) -> Option<StockCountSaveSeedLot> {
    let tracking_mode = req_text(row, "tracking_mode")?;
    if !matches!(tracking_mode.as_str(), "lot" | "serial") {
        return None;
    }
    let lot_id = opt_text(row, "source_lot_id")?;
    if lot_id.as_ref().is_some_and(|value| !valid_stock_id(value)) {
        return None;
    }
    let lot_code = opt_text(row, "lot_code")?;
    if lot_code
        .as_ref()
        .is_some_and(|value| value.trim().is_empty() || value.len() > 200)
    {
        return None;
    }
    let serial_number = opt_text(row, "serial_number")?;
    if serial_number
        .as_ref()
        .is_some_and(|value| value.trim().is_empty() || value.len() > 200)
    {
        return None;
    }
    let manufactured_date = opt_text(row, "manufactured_date")?;
    if manufactured_date
        .as_ref()
        .is_some_and(|value| !valid_date(value))
    {
        return None;
    }
    let expiry_date = opt_text(row, "expiry_date")?;
    if expiry_date.as_ref().is_some_and(|value| !valid_date(value)) {
        return None;
    }
    let counted_quantity_milli = req_minor(row, "counted_quantity_milli")?;
    let unit_cost_minor = opt_minor(row, "unit_cost_minor")?;
    if !bounded_at_least_zero(counted_quantity_milli)
        || unit_cost_minor.is_some_and(|value| !bounded_at_least_zero(value))
    {
        return None;
    }
    Some(StockCountSaveSeedLot {
        lot_id,
        lot_code,
        serial_number,
        manufactured_date,
        expiry_date,
        counted_quantity_milli,
        unit_cost_minor,
    })
}

fn save_seed_of(data: &Value, id: &str) -> Result<StockCountSaveSeed, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed stock count save seed".into());
    let raw = data
        .get("count")
        .filter(|value| value.is_object())
        .ok_or_else(bad)?;
    let count = count_of(raw).ok_or_else(bad)?;
    if count.id != id {
        return Err(bad());
    }
    let warehouse_id = req_text(raw, "warehouse_id")
        .filter(|value| valid_stock_id(value))
        .ok_or_else(bad)?;
    for key in ["lines", "lotLines"] {
        array_of(data, key, key)?;
    }
    let line_rows = data
        .get("lines")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    let lot_rows = data
        .get("lotLines")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    let mut lots: Vec<(String, StockCountSaveSeedLot)> = Vec::new();
    for row in lot_rows {
        let line_id = req_text(row, "count_line_id")
            .filter(|value| valid_stock_id(value))
            .ok_or_else(bad)?;
        let lot = seed_lot_of(row).ok_or_else(bad)?;
        lots.push((line_id, lot));
    }
    let mut lines = Vec::with_capacity(line_rows.len());
    let mut line_ids: Vec<String> = Vec::with_capacity(line_rows.len());
    for row in line_rows {
        let line_id = seed_line_id(row).ok_or_else(bad)?;
        line_ids.push(line_id.clone());
        let product_id = seed_product_id(row).ok_or_else(bad)?;
        let counted_quantity_milli = req_minor(row, "counted_quantity_milli")
            .filter(|value| bounded_at_least_zero(*value))
            .ok_or_else(bad)?;
        let unit_cost_minor = opt_minor(row, "unit_cost_minor")
            .filter(|value| value.is_none_or(|minor| bounded_at_least_zero(minor)))
            .ok_or_else(bad)?;
        let own: Vec<StockCountSaveSeedLot> = lots
            .iter()
            .filter(|(owner, _)| *owner == line_id)
            .map(|(_, lot)| lot.clone())
            .collect();
        lines.push(StockCountSaveSeedLine {
            product_id,
            counted_quantity_milli,
            unit_cost_minor,
            lots: own,
        });
    }
    if lots.iter().any(|(owner, _)| !line_ids.contains(owner)) {
        return Err(bad());
    }
    Ok(StockCountSaveSeed {
        warehouse_id,
        lines,
    })
}

fn array_of<'a>(data: &'a Value, key: &str, label: &str) -> Result<(), SupplyError> {
    match data.get(key) {
        Some(Value::Array(_)) => Ok(()),
        _ => Err(SupplyError::Unavailable(format!("missing {label}"))),
    }
}

fn opt_num_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::Null) | None => None,
        Some(Value::String(text)) if !text.is_empty() && text.len() <= 200 => Some(text.clone()),
        _ => None,
    }
}

fn landed_of(row: &Value) -> Option<LandedCost> {
    let id = req_text(row, "id")?;
    let status = req_text(row, "status")?;
    if !valid_stock_id(&id)
        || !matches!(status.as_str(), "submitted" | "approved" | "rejected" | "posted" | "cancelled")
    {
        return None;
    }
    let item = LandedCost {
        id,
        number: req_text(row, "number")?,
        status,
        version: req_minor(row, "version")?,
        fulfillment_id: req_text(row, "fulfillment_id")?,
        fulfillment_number: opt_num_text(row, "fulfillment_number").unwrap_or_default(),
        order_id: opt_num_text(row, "order_id").unwrap_or_default(),
        order_number: opt_num_text(row, "order_number").unwrap_or_default(),
        cost_date: req_text(row, "cost_date")?,
        description: req_text(row, "description")?,
        allocation_method: req_text(row, "allocation_method")?,
        amount_minor: req_minor(row, "amount_minor")?,
        currency: req_text(row, "currency")?,
        credit_account_id: req_text(row, "credit_account_id")?,
        warehouse_name: opt_num_text(row, "warehouse_name").unwrap_or_default(),
    };
    if item.number.is_empty()
        || item.fulfillment_id.is_empty()
        || !valid_date(&item.cost_date)
        || !matches!(item.allocation_method.as_str(), "quantity" | "receipt_value")
        || !(1..=MAX_SAFE).contains(&item.version)
        || !(1..=MAX_SAFE).contains(&item.amount_minor)
    {
        return None;
    }
    Some(item)
}

fn landed_line_of(row: &Value) -> Option<LandedCostLine> {
    let item = LandedCostLine {
        id: req_text(row, "id")?,
        product_id: req_text(row, "product_id")?,
        sku: opt_num_text(row, "sku").unwrap_or_default(),
        name: opt_num_text(row, "name").unwrap_or_default(),
        unit: opt_num_text(row, "unit").unwrap_or_default(),
        tracking_mode: opt_num_text(row, "tracking_mode").unwrap_or_default(),
        quantity_milli: req_minor(row, "quantity_milli")?,
        receipt_value_minor: req_minor(row, "receipt_value_minor")?,
        allocated_minor: req_minor(row, "allocated_minor")?,
    };
    if !valid_stock_id(&item.id)
        || !valid_stock_id(&item.product_id)
        || !(1..=MAX_SAFE).contains(&item.quantity_milli)
        || !bounded_at_least_zero(item.receipt_value_minor)
        || !bounded_at_least_zero(item.allocated_minor)
    {
        return None;
    }
    Some(item)
}

fn landed_lot_of(row: &Value) -> Option<LandedCostLot> {
    let item = LandedCostLot {
        id: req_text(row, "id")?,
        lot_id: req_text(row, "lot_id")?,
        lot_code: opt_num_text(row, "lot_code").unwrap_or_default(),
        serial_number: opt_num_text(row, "serial_number").unwrap_or_default(),
        quantity_milli: req_minor(row, "quantity_milli")?,
        receipt_value_minor: req_minor(row, "receipt_value_minor")?,
        allocated_minor: req_minor(row, "allocated_minor")?,
    };
    if !valid_stock_id(&item.id)
        || !valid_stock_id(&item.lot_id)
        || !(1..=MAX_SAFE).contains(&item.quantity_milli)
        || !bounded_at_least_zero(item.receipt_value_minor)
        || !bounded_at_least_zero(item.allocated_minor)
    {
        return None;
    }
    Some(item)
}

fn landed_event_of(row: &Value) -> Option<LandedCostEvent> {
    let item = LandedCostEvent {
        id: req_text(row, "id")?,
        action: req_text(row, "action")?,
        actor_id: opt_num_text(row, "actor_id").unwrap_or_default(),
        reason: opt_num_text(row, "reason").unwrap_or_default(),
        created_at: req_minor(row, "created_at")?,
    };
    if !valid_stock_id(&item.id)
        || item.action.is_empty()
        || item.action.len() > 40
        || !bounded_at_least_zero(item.created_at)
    {
        return None;
    }
    Some(item)
}

fn landed_next_status(action: &str) -> Option<&'static str> {
    match action {
        "approve" => Some("approved"),
        "reject" => Some("rejected"),
        "cancel" => Some("cancelled"),
        "post" => Some("posted"),
        _ => None,
    }
}

fn landed_receipt_of(
    data: &Value,
    id: Option<&str>,
    input: Option<&LandedTransitionInput>,
) -> Result<LandedReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed landed cost receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if !valid_stock_id(&rid)
        || !matches!(status.as_str(), "submitted" | "approved" | "rejected" | "posted" | "cancelled")
        || !(1..=MAX_SAFE).contains(&version)
    {
        return Err(bad());
    }
    if let Some(want) = id {
        if rid != want {
            return Err(bad());
        }
    }
    if let Some(input) = input {
        if landed_next_status(&input.action) != Some(status.as_str())
            || input.expected_version.checked_add(1) != Some(version)
        {
            return Err(bad());
        }
    }
    let journal_id = match data.get("journalId") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() && text.len() <= 200 => Some(text.clone()),
        _ => return Err(bad()),
    };
    if input.is_none() && (status != "submitted" || version != 1 || journal_id.is_some()) {
        return Err(bad());
    }
    Ok(LandedReceipt { id: rid, status, version, journal_id })
}

fn landed_create_body(input: &LandedCreateInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !valid_stock_id(&input.fulfillment_id) {
        return Err(invalid("Choose a posted purchase receipt."));
    }
    if !valid_date(&input.cost_date) {
        return Err(invalid("Choose a valid landed cost date."));
    }
    let description = input.description.trim();
    if !(5..=500).contains(&description.chars().count()) {
        return Err(invalid("Describe the landed cost between five and five hundred characters."));
    }
    if !matches!(input.allocation_method.as_str(), "quantity" | "receipt_value") {
        return Err(invalid("Choose the quantity or receipt-value allocation basis."));
    }
    let amount = input.amount.trim();
    let amount_ok = valid_quantity_shape(amount)
        && amount.split_once('.').is_none_or(|(_, tail)| tail.len() <= 2)
        && amount.bytes().any(|b| (b'1'..=b'9').contains(&b));
    if !amount_ok {
        return Err(invalid("Enter a positive landed cost amount with at most two decimal places."));
    }
    if !valid_stock_id(&input.credit_account_id) {
        return Err(invalid("Choose a credit account."));
    }
    Ok(serde_json::json!({
        "fulfillmentId": input.fulfillment_id,
        "costDate": input.cost_date,
        "description": description,
        "allocationMethod": input.allocation_method,
        "amount": input.amount.trim(),
        "creditAccountId": input.credit_account_id,
    })
    .to_string())
}

fn landed_transition_body(input: &LandedTransitionInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if landed_next_status(&input.action).is_none() {
        return Err(invalid("Choose a landed cost action."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the landed cost before reviewing."));
    }
    let reason = input.reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) {
        return Err(invalid("Record a review reason between three and one thousand characters."));
    }
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "reason": reason,
    })
    .to_string())
}

fn landed_options_of(data: &Value) -> Result<LandedOptions, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed landed cost options".into());
    let raw = data.get("fulfillment").filter(|value| value.is_object()).ok_or_else(bad)?;
    let fulfillment = LandedFulfillment {
        id: req_text(raw, "id").ok_or_else(bad)?,
        number: req_text(raw, "number").ok_or_else(bad)?,
        fulfillment_date: req_text(raw, "fulfillment_date").ok_or_else(bad)?,
        order_number: req_text(raw, "order_number").ok_or_else(bad)?,
        warehouse_id: req_text(raw, "warehouse_id").ok_or_else(bad)?,
        currency: req_text(raw, "currency").ok_or_else(bad)?,
        chart_id: req_text(raw, "chart_id").ok_or_else(bad)?,
    };
    if !valid_stock_id(&fulfillment.id)
        || fulfillment.number.is_empty()
        || !valid_date(&fulfillment.fulfillment_date)
        || !valid_stock_id(&fulfillment.warehouse_id)
        || fulfillment.chart_id.is_empty()
    {
        return Err(bad());
    }
    let rows = data.get("accounts").and_then(Value::as_array).ok_or_else(bad)?;
    let mut accounts = Vec::new();
    for row in rows {
        let item = LandedAccount {
            id: req_text(row, "id").ok_or_else(bad)?,
            code: req_text(row, "code").ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            category: req_text(row, "category").ok_or_else(bad)?,
        };
        if !valid_stock_id(&item.id) || !matches!(item.category.as_str(), "expense" | "liability") {
            return Err(bad());
        }
        accounts.push(item);
    }
    let blocker = match data.get("blocker") {
        Some(Value::Null) | None => None,
        Some(Value::String(text)) if !text.is_empty() && text.chars().count() <= 500 => {
            Some(text.clone())
        }
        _ => return Err(bad()),
    };
    Ok(LandedOptions { fulfillment, accounts, blocker })
}

fn opt_milli_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) => {
            let value: i64 = text.trim().parse().ok()?;
            if (1..=MAX_SAFE).contains(&value) {
                Some(Some(value))
            } else {
                None
            }
        }
        Some(Value::Number(number)) => {
            let value = number.as_i64()?;
            if (1..=MAX_SAFE).contains(&value) {
                Some(Some(value))
            } else {
                None
            }
        }
        Some(_) => None,
    }
}

fn reorder_of(row: &Value) -> Option<ReorderPolicy> {
    let id = req_text(row, "id")?;
    let warehouse_id = req_text(row, "warehouse_id")?;
    let product_id = req_text(row, "product_id")?;
    let branch_id = req_text(row, "branch_id")?;
    let requested_by = req_text(row, "requested_by")?;
    if !valid_stock_id(&id)
        || !valid_stock_id(&warehouse_id)
        || !valid_stock_id(&product_id)
        || !valid_stock_id(&branch_id)
        || requested_by.is_empty()
        || requested_by.len() > 200
    {
        return None;
    }
    let retired_at = match row.get("retired_at") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_i64()?),
        Some(Value::String(text)) => Some(text.trim().parse().ok()?),
        Some(_) => return None,
    };
    let item = ReorderPolicy {
        id,
        warehouse_id,
        warehouse_name: opt_num_text(row, "warehouse_name").unwrap_or_default(),
        branch_id,
        product_id,
        sku: opt_num_text(row, "sku").unwrap_or_default(),
        product_name: opt_num_text(row, "product_name").unwrap_or_default(),
        unit: opt_num_text(row, "unit").unwrap_or_default(),
        current_reorder_point_milli: opt_milli_of(row, "current_reorder_point_milli")?,
        proposed_reorder_point_milli: opt_milli_of(row, "proposed_reorder_point_milli")?,
        requested_by,
        approved_by: opt_num_text(row, "approved_by"),
        retired_at,
        version: req_minor(row, "version")?,
        last_decision: opt_num_text(row, "last_decision"),
        last_review_reason: opt_num_text(row, "last_review_reason"),
    };
    if !(1..=MAX_SAFE).contains(&item.version) {
        return None;
    }
    if let Some(decision) = &item.last_decision {
        if !matches!(decision.as_str(), "approved" | "rejected" | "retired") {
            return None;
        }
    }
    Some(item)
}

fn reorder_action_ok(action: &str) -> bool {
    matches!(action, "approve" | "reject" | "withdraw" | "retire")
}

fn reorder_save_receipt_of(
    data: &Value,
    input: &ReorderSaveInput,
) -> Result<ReorderReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed reorder policy receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let want_version = match input.expected_version {
        Some(expected) => expected.checked_add(1),
        None => Some(1),
    };
    if !valid_stock_id(&rid) || status != "pending" || Some(version) != want_version {
        return Err(bad());
    }
    Ok(ReorderReceipt {
        id: rid,
        status,
        version,
    })
}

fn reorder_action_receipt_of(
    data: &Value,
    id: &str,
    input: &ReorderActionInput,
) -> Result<ReorderReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed reorder policy receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status_ok = match input.action.as_str() {
        "approve" => status == "approved",
        "retire" => status == "retired",
        "reject" | "withdraw" => matches!(status.as_str(), "approved" | "unconfigured"),
        _ => false,
    };
    if rid != id
        || !valid_stock_id(&rid)
        || !status_ok
        || input.expected_version.checked_add(1) != Some(version)
    {
        return Err(bad());
    }
    Ok(ReorderReceipt {
        id: rid,
        status,
        version,
    })
}

fn reorder_save_body(input: &ReorderSaveInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !valid_stock_id(&input.warehouse_id) {
        return Err(invalid("Choose a warehouse."));
    }
    if !valid_stock_id(&input.product_id) {
        return Err(invalid("Choose a product."));
    }
    let point = input.reorder_point.trim();
    let point_ok = valid_quantity_shape(point)
        && point.bytes().any(|byte| (b'1'..=b'9').contains(&byte));
    if !point_ok {
        return Err(invalid(
            "Enter a positive reorder point with up to three decimal places.",
        ));
    }
    let reason = input.reason.trim();
    if !(5..=2000).contains(&reason.chars().count()) {
        return Err(invalid(
            "Record a reorder reason between five and two thousand characters.",
        ));
    }
    if let Some(expected) = input.expected_version {
        if !(1..=MAX_SAFE).contains(&expected) {
            return Err(invalid("Refresh the reorder policies before proposing."));
        }
    }
    let mut body = serde_json::json!({
        "warehouseId": input.warehouse_id,
        "productId": input.product_id,
        "reorderPoint": point,
        "reason": reason,
    });
    if let Some(expected) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(expected);
    }
    Ok(body.to_string())
}

fn reorder_action_body(input: &ReorderActionInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !reorder_action_ok(&input.action) {
        return Err(invalid("Choose a reorder action."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the reorder policy before continuing."));
    }
    let reason = input.reason.trim();
    if !(5..=2000).contains(&reason.chars().count()) {
        return Err(invalid(
            "Record a review reason between five and two thousand characters.",
        ));
    }
    Ok(serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    })
    .to_string())
}

fn purchase_order_of(row: &Value) -> Option<PurchaseOrder> {
    let id = req_text(row, "id")?;
    if !valid_stock_id(&id) || req_text(row, "kind")? != "purchase" {
        return None;
    }
    let item = PurchaseOrder {
        id,
        number: req_text(row, "number")?,
        state: req_text(row, "state")?,
        version: req_minor(row, "version")?,
        party_name: opt_num_text(row, "party_name").unwrap_or_default(),
        warehouse_id: req_text(row, "warehouse_id")?,
        currency: req_text(row, "currency")?,
        order_date: req_text(row, "order_date")?,
        due_date: req_text(row, "due_date")?,
        subtotal_minor: req_minor(row, "subtotal_minor")?,
        tax_minor: req_minor(row, "tax_minor")?,
    };
    if item.number.is_empty()
        || item.state.is_empty()
        || !valid_date(&item.order_date)
        || !valid_date(&item.due_date)
        || !(1..=MAX_SAFE).contains(&item.version)
        || !bounded_at_least_zero(item.subtotal_minor)
        || !bounded_at_least_zero(item.tax_minor)
    {
        return None;
    }
    Some(item)
}

fn po_next_status(action: &str) -> Option<&'static str> {
    match action {
        "submit" => Some("submitted"),
        "approve" => Some("confirmed"),
        "return" => Some("draft"),
        "cancel" => Some("cancelled"),
        _ => None,
    }
}

fn po_transition_body(input: &PurchaseOrderTransitionInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if po_next_status(&input.action).is_none() {
        return Err(invalid("Choose a purchase order action."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the purchase order before continuing."));
    }
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(value) = reason {
        if value
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        {
            return Err(invalid("Reason must not contain control characters."));
        }
        if value.chars().count() > 1000 {
            return Err(invalid("Reason needs at most 1000 characters."));
        }
    }
    let mut body = serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
    });
    if let Some(value) = reason {
        body["reason"] = Value::String(value.to_owned());
    }
    Ok(body.to_string())
}

fn po_transition_receipt_of(
    data: &Value,
    id: &str,
    input: &PurchaseOrderTransitionInput,
) -> Result<PurchaseOrderTransitionReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed purchase order transition receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let state = req_text(data, "state").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let sales_ok = matches!(data.get("salesId"), None | Some(Value::Null));
    if rid != id
        || po_next_status(&input.action) != Some(state.as_str())
        || input.expected_version.checked_add(1) != Some(version)
        || !sales_ok
    {
        return Err(bad());
    }
    Ok(PurchaseOrderTransitionReceipt { id: rid, state, version })
}

fn po_price_minor(value: &str) -> Option<i64> {
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    if head.is_empty()
        || head.len() > 15
        || !head.bytes().all(|byte| byte.is_ascii_digit())
        || tail.is_some_and(|fraction| {
            fraction.is_empty()
                || fraction.len() > 2
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    let whole: i64 = head.parse().ok()?;
    let fraction = tail.unwrap_or("");
    let scaled: i64 = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i64>().ok()? * 10_i64.pow((2 - fraction.len()) as u32)
    };
    let minor = whole.checked_mul(100)?.checked_add(scaled)?;
    (0..=MAX_SAFE).contains(&minor).then_some(minor)
}

fn po_save_body(input: &PurchaseOrderSaveInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    let party_id = input.party_id.trim();
    if !valid_stock_id(party_id) {
        return Err(invalid("Choose a supplier."));
    }
    let warehouse_id = match &input.warehouse_id {
        Some(value) => {
            let trimmed = value.trim();
            if !valid_stock_id(trimmed) {
                return Err(invalid("Choose a warehouse for stock items."));
            }
            Some(trimmed.to_owned())
        }
        None => None,
    };
    let order_date = input.order_date.trim();
    if !valid_date(order_date) {
        return Err(invalid("Order date needs to be YYYY-MM-DD."));
    }
    let due_date = input.due_date.trim();
    if !valid_date(due_date) {
        return Err(invalid("Due date needs to be YYYY-MM-DD."));
    }
    if due_date < order_date {
        return Err(invalid("Due date must be on or after order date."));
    }
    let note = input.note.trim();
    if note.chars().count() > 2000
        || note
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return Err(invalid("Note needs at most 2000 characters."));
    }
    if input.lines.is_empty() || input.lines.len() > 20 {
        return Err(invalid("A purchase order needs between 1 and 20 lines."));
    }
    if let Some(expected) = input.expected_version {
        if !(1..=MAX_SAFE).contains(&expected) {
            return Err(invalid("Refresh the purchase order before saving."));
        }
    }
    let mut seen: Vec<&str> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let product_id = line.product_id.trim();
        if !valid_stock_id(product_id) {
            return Err(invalid("Choose a product for every line."));
        }
        if seen.contains(&product_id) {
            return Err(invalid("Use one line per product."));
        }
        seen.push(product_id);
        let quantity = line.quantity.trim();
        if receipt_milli(quantity).is_none() {
            return Err(invalid(
                "Quantity must be positive with up to three decimal places.",
            ));
        }
        let price = line.price.trim();
        if po_price_minor(price).is_none() {
            return Err(invalid("Price needs up to two decimal places."));
        }
        if !(0..=10000).contains(&line.tax_bps) {
            return Err(invalid(
                "Tax rate must be between 0 and 10000 basis points.",
            ));
        }
        lines.push(serde_json::json!({
            "productId": product_id,
            "quantity": quantity,
            "price": price,
            "taxBps": line.tax_bps,
        }));
    }
    let mut body = serde_json::json!({
        "kind": "purchase",
        "partyId": party_id,
        "orderDate": order_date,
        "dueDate": due_date,
        "note": note,
        "lines": lines,
    });
    if let Some(value) = warehouse_id {
        body["warehouseId"] = Value::String(value);
    }
    if let Some(expected) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(expected);
    }
    Ok(body.to_string())
}

fn po_save_receipt_of(
    data: &Value,
    want_id: &str,
    want_version: i64,
) -> Result<PurchaseOrderSaveReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed purchase order receipt".into());
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() != 2 {
        return Err(bad());
    }
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if rid != want_id
        || !valid_stock_id(&rid)
        || version != want_version
        || !(1..=MAX_SAFE).contains(&version)
    {
        return Err(bad());
    }
    Ok(PurchaseOrderSaveReceipt { id: rid, version })
}

fn po_line_of(row: &Value, order_id: &str) -> Option<PurchaseOrderDetailLine> {
    let item = PurchaseOrderDetailLine {
        id: req_text(row, "id")?,
        product_id: req_text(row, "product_id")?,
        description: req_text(row, "description").unwrap_or_default(),
        sku: req_text(row, "sku").unwrap_or_default(),
        unit: req_text(row, "unit").unwrap_or_default(),
        tracking_mode: req_text(row, "tracking_mode")?,
        item_type: req_text(row, "item_type")?,
        quantity_milli: req_minor(row, "quantity_milli")?,
        fulfilled_milli: req_minor(row, "fulfilled_milli")?,
        price_minor: req_minor(row, "price_minor")?,
        tax_bps: req_minor(row, "tax_bps")?,
        subtotal_minor: req_minor(row, "subtotal_minor")?,
        tax_minor: req_minor(row, "tax_minor")?,
        ordinal: req_minor(row, "ordinal")?,
    };
    if !valid_stock_id(&item.id)
        || req_text(row, "order_id").as_deref() != Some(order_id)
        || !valid_stock_id(&item.product_id)
        || item.description.chars().count() > 2000
        || item.sku.chars().count() > 64
        || item.unit.chars().count() > 30
        || !matches!(item.tracking_mode.as_str(), "none" | "lot" | "serial")
        || !matches!(item.item_type.as_str(), "stock" | "service")
        || (item.item_type == "service" && item.tracking_mode != "none")
        || !(1..=MAX_SAFE).contains(&item.quantity_milli)
        || !(0..=MAX_SAFE).contains(&item.fulfilled_milli)
        || item.fulfilled_milli > item.quantity_milli
        || !bounded_at_least_zero(item.price_minor)
        || !(0..=10_000).contains(&item.tax_bps)
        || !bounded_at_least_zero(item.subtotal_minor)
        || !bounded_at_least_zero(item.tax_minor)
        || !(0..=MAX_SAFE).contains(&item.ordinal)
    {
        return None;
    }
    Some(item)
}

fn purchase_order_detail_of(data: &Value, want: &str) -> Result<PurchaseOrderDetail, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed purchase order detail".into());
    let order = data.get("order").filter(|value| value.is_object()).ok_or_else(bad)?;
    let id = req_text(order, "id").ok_or_else(bad)?;
    let state = req_text(order, "state").ok_or_else(bad)?;
    if id != want
        || !valid_stock_id(&id)
        || req_text(order, "kind").as_deref() != Some("purchase")
        || !matches!(
            state.as_str(),
            "draft" | "submitted" | "confirmed" | "partially_fulfilled" | "fulfilled" | "converted" | "cancelled"
        )
    {
        return Err(bad());
    }
    let warehouse_id = match order.get("warehouse_id") {
        Some(Value::Null) | None => None,
        Some(Value::String(value)) if valid_stock_id(value) => Some(value.clone()),
        _ => return Err(bad()),
    };
    let discount = req_minor(order, "discount_approval_required").ok_or_else(bad)?;
    let detail = PurchaseOrderDetail {
        id: id.clone(),
        number: req_text(order, "number").ok_or_else(bad)?,
        state,
        version: req_minor(order, "version").ok_or_else(bad)?,
        party_id: req_text(order, "party_id").ok_or_else(bad)?,
        party_name: req_text(order, "party_name").unwrap_or_default(),
        warehouse_id,
        currency: req_text(order, "currency").ok_or_else(bad)?,
        order_date: req_text(order, "order_date").ok_or_else(bad)?,
        due_date: req_text(order, "due_date").ok_or_else(bad)?,
        note: req_text(order, "note").unwrap_or_default(),
        subtotal_minor: req_minor(order, "subtotal_minor").ok_or_else(bad)?,
        tax_minor: req_minor(order, "tax_minor").ok_or_else(bad)?,
        discount_approval_required: discount == 1,
        lines: Vec::new(),
    };
    if detail.number.is_empty()
        || detail.number.chars().count() > 64
        || !valid_stock_id(&detail.party_id)
        || detail.party_name.trim().is_empty()
        || detail.party_name.chars().count() > 2000
        || detail.currency.is_empty()
        || detail.currency.chars().count() > 32
        || !valid_date(&detail.order_date)
        || !valid_date(&detail.due_date)
        || detail.due_date < detail.order_date
        || detail.note.chars().count() > 2000
        || !(1..=MAX_SAFE).contains(&detail.version)
        || !bounded_at_least_zero(detail.subtotal_minor)
        || !bounded_at_least_zero(detail.tax_minor)
        || !matches!(discount, 0 | 1)
    {
        return Err(bad());
    }
    let rows = data.get("lines").and_then(Value::as_array).ok_or_else(bad)?;
    if rows.is_empty() || rows.len() > 200 {
        return Err(bad());
    }
    let mut lines = Vec::new();
    let mut subtotal: i64 = 0;
    let mut tax: i64 = 0;
    let mut previous: Option<i64> = None;
    for row in rows {
        let line = po_line_of(row, &detail.id).ok_or_else(bad)?;
        if lines.iter().any(|seen: &PurchaseOrderDetailLine| seen.id == line.id || seen.product_id == line.product_id) {
            return Err(bad());
        }
        if previous.is_some_and(|value| line.ordinal <= value) {
            return Err(bad());
        }
        previous = Some(line.ordinal);
        subtotal = subtotal.checked_add(line.subtotal_minor).ok_or_else(bad)?;
        tax = tax.checked_add(line.tax_minor).ok_or_else(bad)?;
        lines.push(line);
    }
    if subtotal != detail.subtotal_minor
        || tax != detail.tax_minor
        || (lines.iter().any(|line| line.item_type == "stock") && detail.warehouse_id.is_none())
    {
        return Err(bad());
    }
    Ok(PurchaseOrderDetail { lines, ..detail })
}

fn receipt_source_stock_of(row: &Value) -> Option<Option<ReceiptSourceStock>> {
    match row {
        Value::Null => Some(None),
        Value::Object(_) => {
            let quantity_milli = req_minor(row, "quantityMilli")?;
            let value_minor = req_minor(row, "valueMinor")?;
            let version = req_minor(row, "version")?;
            let reserved_milli = req_minor(row, "reservedMilli")?;
            let quarantined_milli = req_minor(row, "quarantinedMilli")?;
            if !bounded_at_least_zero(quantity_milli)
                || !bounded_at_least_zero(value_minor)
                || !(1..=MAX_SAFE).contains(&version)
                || !bounded_at_least_zero(reserved_milli)
                || !bounded_at_least_zero(quarantined_milli)
            {
                return None;
            }
            Some(Some(ReceiptSourceStock {
                quantity_milli,
                value_minor,
                version,
                reserved_milli,
                quarantined_milli,
            }))
        }
        _ => None,
    }
}

fn receipt_source_lot_of(row: &Value) -> Option<ReceiptSourceLot> {
    let id = req_text(row, "id")?;
    if !valid_stock_id(&id) {
        return None;
    }
    let lot = ReceiptSourceLot {
        id,
        lot_code: opt_required_text(row, "lotCode", 100)?,
        serial_number: opt_required_text(row, "serialNumber", 160)?,
        status: req_text(row, "status")?,
        quantity_milli: req_minor(row, "quantityMilli")?,
        value_minor: req_minor(row, "valueMinor")?,
        version: req_minor(row, "version")?,
        quality_hold_milli: req_minor(row, "qualityHoldMilli")?,
        quality_status: opt_required_text(row, "qualityStatus", 40)?,
    };
    if lot.status.is_empty()
        || lot.status.chars().count() > 40
        || !bounded_at_least_zero(lot.quantity_milli)
        || !bounded_at_least_zero(lot.value_minor)
        || !(1..=MAX_SAFE).contains(&lot.version)
        || !bounded_at_least_zero(lot.quality_hold_milli)
        || lot.quality_hold_milli > lot.quantity_milli
    {
        return None;
    }
    Some(lot)
}

fn receipt_source_line_of(row: &Value) -> Option<ReceiptSourceLine> {
    let item = ReceiptSourceLine {
        id: req_text(row, "id")?,
        product_id: req_text(row, "productId")?,
        sku: req_text(row, "sku").unwrap_or_default(),
        description: req_text(row, "description").unwrap_or_default(),
        unit: req_text(row, "unit").unwrap_or_default(),
        tracking_mode: req_text(row, "trackingMode")?,
        quantity_milli: req_minor(row, "quantityMilli")?,
        fulfilled_milli: req_minor(row, "fulfilledMilli")?,
        remaining_milli: req_minor(row, "remainingMilli")?,
        price_minor: req_minor(row, "priceMinor")?,
        tax_bps: req_minor(row, "taxBps")?,
        ordinal: req_minor(row, "ordinal")?,
        stock: receipt_source_stock_of(row.get("stock")?)?,
        lots: Vec::new(),
        lots_truncated: row.get("lotsTruncated")?.as_bool()?,
    };
    if !valid_stock_id(&item.id)
        || !valid_stock_id(&item.product_id)
        || item.sku.chars().count() > 64
        || item.description.chars().count() > 2000
        || item.unit.chars().count() > 30
        || !matches!(item.tracking_mode.as_str(), "none" | "lot" | "serial")
        || !(1..=MAX_SAFE).contains(&item.quantity_milli)
        || !(0..=MAX_SAFE).contains(&item.fulfilled_milli)
        || item.fulfilled_milli > item.quantity_milli
        || item.remaining_milli != item.quantity_milli - item.fulfilled_milli
        || !bounded_at_least_zero(item.price_minor)
        || !(0..=10_000).contains(&item.tax_bps)
        || !(0..=MAX_SAFE).contains(&item.ordinal)
    {
        return None;
    }
    let lot_rows = row.get("lots")?.as_array()?;
    if lot_rows.len() > 200 || (item.lots_truncated && lot_rows.len() != 200) {
        return None;
    }
    let mut lots = Vec::new();
    for lot_row in lot_rows {
        let lot = receipt_source_lot_of(lot_row)?;
        if lots.iter().any(|seen: &ReceiptSourceLot| seen.id == lot.id) {
            return None;
        }
        lots.push(lot);
    }
    Some(ReceiptSourceLine { lots, ..item })
}

fn receipt_source_of(data: &Value, want: &str) -> Result<ReceiptSource, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed goods receipt source".into());
    let order = data.get("order").filter(|value| value.is_object()).ok_or_else(bad)?;
    let id = req_text(order, "id").ok_or_else(bad)?;
    let state = req_text(order, "state").ok_or_else(bad)?;
    if id != want
        || !valid_stock_id(&id)
        || req_text(order, "kind").as_deref() != Some("purchase")
        || !matches!(
            state.as_str(),
            "draft" | "submitted" | "confirmed" | "partially_fulfilled" | "fulfilled" | "converted" | "cancelled"
        )
    {
        return Err(bad());
    }
    let warehouse_id = req_text(order, "warehouseId").ok_or_else(bad)?;
    let branch_id = req_text(order, "branchId").ok_or_else(bad)?;
    let department_id = match order.get("departmentId") {
        Some(Value::Null) | None => None,
        Some(Value::String(value)) if valid_stock_id(value) => Some(value.clone()),
        _ => return Err(bad()),
    };
    let source = ReceiptSourceOrder {
        id: id.clone(),
        number: req_text(order, "number").ok_or_else(bad)?,
        kind: "purchase".to_owned(),
        state,
        version: req_minor(order, "version").ok_or_else(bad)?,
        warehouse_id,
        branch_id,
        department_id,
        order_date: req_text(order, "orderDate").ok_or_else(bad)?,
        currency: req_text(order, "currency").ok_or_else(bad)?,
        party_name: req_text(order, "partyName").unwrap_or_default(),
    };
    if source.number.is_empty()
        || source.number.chars().count() > 64
        || !valid_stock_id(&source.warehouse_id)
        || source.branch_id.is_empty()
        || source.branch_id.chars().count() > 200
        || !valid_date(&source.order_date)
        || source.currency.chars().count() != 3
        || !source.currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || source.party_name.chars().count() > 2000
        || !(1..=MAX_SAFE).contains(&source.version)
    {
        return Err(bad());
    }
    let rows = data.get("lines").and_then(Value::as_array).ok_or_else(bad)?;
    if rows.len() > 200 {
        return Err(bad());
    }
    let mut lines = Vec::new();
    let mut previous: Option<i64> = None;
    for row in rows {
        let line = receipt_source_line_of(row).ok_or_else(bad)?;
        if lines.iter().any(|seen: &ReceiptSourceLine| seen.id == line.id) {
            return Err(bad());
        }
        if previous.is_some_and(|value| line.ordinal <= value) {
            return Err(bad());
        }
        previous = Some(line.ordinal);
        lines.push(line);
    }
    Ok(ReceiptSource { order: source, lines })
}

fn receipt_milli(value: &str) -> Option<i64> {
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    if head.is_empty()
        || head.len() > 15
        || !head.bytes().all(|byte| byte.is_ascii_digit())
        || tail.is_some_and(|fraction| {
            fraction.is_empty()
                || fraction.len() > 3
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    let whole: i64 = head.parse().ok()?;
    let fraction = tail.unwrap_or("");
    let scaled: i64 = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i64>().ok()? * 10_i64.pow((3 - fraction.len()) as u32)
    };
    let milli = whole.checked_mul(1000)?.checked_add(scaled)?;
    (1..=MAX_SAFE).contains(&milli).then_some(milli)
}

impl ReceiptReceipt {
    pub(crate) fn binds_posting(&self, input: &ReceiptInput, key: &str) -> bool {
        valid_key(key)
            && self.fulfillment_id == format!("delivery-{key}")
            && input.expected_version.checked_add(1) == Some(self.version)
            && matches!(self.state.as_str(), "partially_fulfilled" | "fulfilled")
            && (1..=20).contains(&self.lines.len())
            && self.lines.len() == input.lines.len()
            && bounded_at_least_zero(self.total_value_minor)
            && self.lines.iter().try_fold(0_i64, |total, line| total.checked_add(line.value_minor))
                == Some(self.total_value_minor)
            && self.lines.iter().zip(&input.lines).enumerate().all(|(index, (row, draft))| {
                !row.line_id.is_empty()
                    && row.line_id == draft.line_id.trim()
                    && self.lines[..index].iter().all(|prior| prior.line_id != row.line_id)
                    && receipt_milli(draft.quantity.trim()) == Some(row.quantity_milli)
                    && bounded_at_least_zero(row.value_minor)
            })
    }
}

fn receipt_optional_text(
    value: &Option<String>,
    max: usize,
) -> Option<Option<String>> {
    match value {
        None => Some(None),
        Some(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(None)
            } else if trimmed.chars().count() <= max {
                Some(Some(trimmed.to_owned()))
            } else {
                None
            }
        }
    }
}

fn receipt_optional_date(value: &Option<String>) -> Option<Option<String>> {
    match value {
        None => Some(None),
        Some(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(None)
            } else if valid_date(trimmed) {
                Some(Some(trimmed.to_owned()))
            } else {
                None
            }
        }
    }
}

fn receipt_body(input: &ReceiptInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the purchase order before receiving goods."));
    }
    if !valid_date(&input.date) {
        return Err(invalid("Choose a valid receipt date."));
    }
    if input.lines.is_empty() || input.lines.len() > 20 {
        return Err(invalid("Receive between one and twenty purchase order lines."));
    }
    let mut seen_lines: Vec<&str> = Vec::new();
    let mut line_values = Vec::new();
    for line in &input.lines {
        let line_id = line.line_id.trim();
        if line_id.is_empty()
            || line_id.chars().count() > 200
            || seen_lines.iter().any(|seen| *seen == line_id)
        {
            return Err(invalid("Receive each purchase order line once."));
        }
        seen_lines.push(line_id);
        if receipt_milli(line.quantity.trim()).is_none() {
            return Err(invalid(
                "Received quantity must be positive with up to 3 decimal places.",
            ));
        }
        let mut seen_identities: Vec<String> = Vec::new();
        let mut allocations = Vec::new();
        for allocation in &line.allocations {
            let lot_code = receipt_optional_text(&allocation.lot_code, 100)
                .ok_or_else(|| invalid("Lot code needs at most 100 characters."))?;
            let serial_number = receipt_optional_text(&allocation.serial_number, 160)
                .ok_or_else(|| invalid("Serial number needs at most 160 characters."))?;
            let identity = match (&lot_code, &serial_number) {
                (Some(text), None) => text.clone(),
                (None, Some(text)) => text.clone(),
                _ => {
                    return Err(invalid(
                        "Enter exactly one lot code or serial number per allocation.",
                    ));
                }
            };
            if seen_identities.iter().any(|seen| seen == &identity) {
                return Err(invalid("Use each lot or serial once per received line."));
            }
            seen_identities.push(identity);
            let quantity_milli = receipt_milli(allocation.quantity.trim()).ok_or_else(|| {
                invalid("Allocation quantity must be positive with up to 3 decimal places.")
            })?;
            if serial_number.is_some() && quantity_milli != 1000 {
                return Err(invalid("Each serial allocation must be exactly one unit."));
            }
            if !matches!(allocation.disposition.as_str(), "available" | "quarantine") {
                return Err(invalid("Choose a receipt disposition."));
            }
            let manufactured = receipt_optional_date(&allocation.manufactured_date)
                .ok_or_else(|| invalid("Use a valid manufactured date."))?;
            let expiry = receipt_optional_date(&allocation.expiry_date)
                .ok_or_else(|| invalid("Use a valid expiry date."))?;
            let mut row = serde_json::json!({
                "quantity": allocation.quantity.trim(),
                "disposition": allocation.disposition,
            });
            if let Some(text) = &lot_code {
                row["lotCode"] = Value::String(text.clone());
            }
            if let Some(text) = &serial_number {
                row["serialNumber"] = Value::String(text.clone());
            }
            if let Some(text) = manufactured {
                row["manufacturedDate"] = Value::String(text);
            }
            if let Some(text) = expiry {
                row["expiryDate"] = Value::String(text);
            }
            if allocation.disposition == "quarantine" {
                let reason = receipt_optional_text(&allocation.quarantine_reason, 2000)
                    .ok_or_else(|| invalid("Quarantine reason needs at most 2000 characters."))?
                    .filter(|text| !text.is_empty())
                    .ok_or_else(|| {
                        invalid("Quarantined goods need a reason and a review due date.")
                    })?;
                let due = receipt_optional_date(&allocation.quarantine_due_date)
                    .ok_or_else(|| invalid("Use a valid quarantine review due date."))?
                    .ok_or_else(|| {
                        invalid("Quarantined goods need a reason and a review due date.")
                    })?;
                row["quarantineReason"] = Value::String(reason);
                row["quarantineDueDate"] = Value::String(due);
            }
            allocations.push(row);
        }
        line_values.push(serde_json::json!({
            "lineId": line_id,
            "quantity": line.quantity.trim(),
            "allocations": allocations,
        }));
    }
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "date": input.date,
        "lines": line_values,
    })
    .to_string())
}

fn receipt_receipt_of(
    data: &Value,
    id: &str,
    input: &ReceiptInput,
) -> Result<ReceiptReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed goods receipt".into());
    let order_id = req_text(data, "orderId").ok_or_else(bad)?;
    let fulfillment_id = req_text(data, "fulfillmentId").ok_or_else(bad)?;
    let state = req_text(data, "state").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let total_value_minor = req_minor(data, "totalValueMinor").ok_or_else(bad)?;
    if order_id != id
        || fulfillment_id.trim().is_empty()
        || fulfillment_id.chars().count() > 200
        || !matches!(state.as_str(), "partially_fulfilled" | "fulfilled")
        || input.expected_version.checked_add(1) != Some(version)
        || !bounded_at_least_zero(total_value_minor)
    {
        return Err(bad());
    }
    let rows = data.get("lines").and_then(Value::as_array).ok_or_else(bad)?;
    if rows.is_empty() || rows.len() != input.lines.len() {
        return Err(bad());
    }
    let mut lines = Vec::new();
    let mut total: i64 = 0;
    for row in rows {
        let line_id = req_text(row, "lineId").ok_or_else(bad)?;
        let quantity_milli = req_minor(row, "quantityMilli").ok_or_else(bad)?;
        let value_minor = req_minor(row, "valueMinor").ok_or_else(bad)?;
        let want = input
            .lines
            .iter()
            .find(|line| line.line_id.trim() == line_id)
            .ok_or_else(bad)?;
        if lines.iter().any(|seen: &ReceiptLineReceipt| seen.line_id == line_id)
            || receipt_milli(want.quantity.trim()) != Some(quantity_milli)
            || !bounded_at_least_zero(value_minor)
        {
            return Err(bad());
        }
        total = total.checked_add(value_minor).ok_or_else(bad)?;
        lines.push(ReceiptLineReceipt { line_id, quantity_milli, value_minor });
    }
    if total != total_value_minor {
        return Err(bad());
    }
    Ok(ReceiptReceipt {
        order_id,
        fulfillment_id,
        state,
        version,
        total_value_minor,
        lines,
    })
}

fn supplier_payment_terms(row: &Value) -> Option<i64> {
    match row.get("payment_terms_days") {
        None | Some(Value::Null) => Some(30),
        Some(value) => value
            .as_i64()
            .filter(|days| (0..=365).contains(days)),
    }
}

fn supplier_credit_limit(row: &Value) -> Option<i64> {
    match row.get("credit_limit_minor") {
        None | Some(Value::Null) => Some(0),
        Some(value) => value.as_i64().filter(|minor| bounded_at_least_zero(*minor)),
    }
}

fn supplier_email(row: &Value) -> Option<String> {
    match row.get("notification_email") {
        None | Some(Value::Null) => Some(String::new()),
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.chars().count() <= 320 && !trimmed.chars().any(char::is_control) {
                Some(trimmed.to_owned())
            } else {
                None
            }
        }
        Some(_) => None,
    }
}

fn supplier_consent(row: &Value) -> Option<String> {
    match row.get("notification_consent") {
        None | Some(Value::Null) => Some("unknown".to_owned()),
        Some(Value::String(value)) if matches!(value.as_str(), "unknown" | "granted" | "revoked") => {
            Some(value.clone())
        }
        Some(_) => None,
    }
}

fn supplier_of(row: &Value) -> Option<Supplier> {
    let id = req_text(row, "id")?;
    if !valid_stock_id(&id) || req_text(row, "kind")? != "supplier" {
        return None;
    }
    let item = Supplier {
        id,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        currency: req_text(row, "currency")?,
        status: req_text(row, "status")?,
        version: req_minor(row, "version")?,
        payment_terms_days: supplier_payment_terms(row)?,
        credit_limit_minor: supplier_credit_limit(row)?,
        notification_email: supplier_email(row)?,
        notification_consent: supplier_consent(row)?,
    };
    if !product_text_ok(&item.code, 2, 40)
        || !product_text_ok(&item.name, 2, 160)
        || !product_text_ok(&item.currency, 3, 3)
        || item.currency.to_uppercase() != item.currency
        || !(1..=MAX_SAFE).contains(&item.version)
        || !matches!(item.status.as_str(), "active" | "blocked")
        || !supplier_email_ok(&item.notification_email)
    {
        return None;
    }
    Some(item)
}

fn product_text_ok(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

fn product_of(row: &Value) -> Option<Product> {
    let id = req_text(row, "id")?;
    if !valid_stock_id(&id) {
        return None;
    }
    let item = Product {
        id,
        sku: req_text(row, "sku")?,
        name: req_text(row, "name")?,
        unit: req_text(row, "unit")?,
        tracking_mode: req_text(row, "tracking_mode")?,
        item_type: req_text(row, "item_type")?,
        price_minor: req_minor(row, "price_minor")?,
        tax_bps: req_minor(row, "tax_bps")?,
        status: req_text(row, "status")?,
        version: req_minor(row, "version")?,
    };
    if !product_text_ok(&item.sku, 2, 40)
        || !product_text_ok(&item.name, 2, 160)
        || !product_text_ok(&item.unit, 1, 30)
        || !matches!(item.tracking_mode.as_str(), "none" | "lot" | "serial")
        || !matches!(item.item_type.as_str(), "stock" | "service")
        || (item.item_type == "service" && item.tracking_mode != "none")
        || !bounded_at_least_zero(item.price_minor)
        || !(0..=10000).contains(&item.tax_bps)
        || !matches!(item.status.as_str(), "active" | "archived")
        || !(1..=MAX_SAFE).contains(&item.version)
    {
        return None;
    }
    Some(item)
}

fn product_save_body(input: &ProductSaveInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !matches!(input.item_type.as_str(), "stock" | "service") {
        return Err(invalid("Choose a product type."));
    }
    let sku = input.sku.trim();
    if !product_text_ok(sku, 2, 40) {
        return Err(invalid("SKU needs between 2 and 40 characters."));
    }
    let name = input.name.trim();
    if !product_text_ok(name, 2, 160) {
        return Err(invalid("Name needs between 2 and 160 characters."));
    }
    let unit = input.unit.trim();
    if !product_text_ok(unit, 1, 30) {
        return Err(invalid("Unit needs between 1 and 30 characters."));
    }
    if !matches!(input.tracking_mode.as_str(), "none" | "lot" | "serial") {
        return Err(invalid("Choose a tracking mode."));
    }
    if input.item_type == "service" && input.tracking_mode != "none" {
        return Err(invalid("Services cannot use lot or serial tracking."));
    }
    let price = input.price.trim();
    if !valid_price_shape(price) {
        return Err(invalid("Enter a price with up to two decimal places."));
    }
    if !(0..=10000).contains(&input.tax_bps) {
        return Err(invalid(
            "Tax rate must be between 0 and 10000 basis points.",
        ));
    }
    if !matches!(input.status.as_str(), "active" | "archived") {
        return Err(invalid("Choose a product status."));
    }
    if let Some(expected) = input.expected_version {
        if !(1..=MAX_SAFE).contains(&expected) {
            return Err(invalid("Refresh the product before saving."));
        }
    }
    let mut body = serde_json::json!({
        "itemType": input.item_type,
        "sku": sku,
        "name": name,
        "unit": unit,
        "trackingMode": input.tracking_mode,
        "price": price,
        "taxBps": input.tax_bps,
        "status": input.status,
    });
    if let Some(expected) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(expected);
    }
    Ok(body.to_string())
}

fn product_save_receipt_of(
    data: &Value,
    want_id: &str,
    want_version: i64,
) -> Result<ProductSaveReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed product receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if rid != want_id
        || !valid_stock_id(&rid)
        || version != want_version
        || !(1..=MAX_SAFE).contains(&version)
    {
        return Err(bad());
    }
    Ok(ProductSaveReceipt {
        id: rid,
        version,
    })
}

fn supplier_email_ok(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    if value.chars().count() > 320
        || value.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    let mut parts = value.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    parts.next().is_none()
        && !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

fn supplier_save_body(input: &SupplierSaveInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    let code = input.code.trim();
    if !product_text_ok(code, 2, 40) {
        return Err(invalid("Code needs between 2 and 40 characters."));
    }
    let name = input.name.trim();
    if !product_text_ok(name, 2, 160) {
        return Err(invalid("Name needs between 2 and 160 characters."));
    }
    if !(0..=365).contains(&input.payment_terms_days) {
        return Err(invalid("Payment terms must be between 0 and 365 days."));
    }
    let credit = input.credit_limit.trim();
    if !valid_price_shape(credit) {
        return Err(invalid("Enter a credit limit with up to two decimal places."));
    }
    if !matches!(input.status.as_str(), "active" | "blocked") {
        return Err(invalid("Choose a supplier status."));
    }
    let email = input.notification_email.trim();
    if !supplier_email_ok(email) {
        return Err(invalid("Use a valid notification email address."));
    }
    if !matches!(
        input.notification_consent.as_str(),
        "unknown" | "granted" | "revoked"
    ) {
        return Err(invalid("Choose a notification consent state."));
    }
    if let Some(expected) = input.expected_version {
        if !(1..=MAX_SAFE).contains(&expected) {
            return Err(invalid("Refresh the supplier before saving."));
        }
    }
    let mut body = serde_json::json!({
        "kind": "supplier",
        "code": code,
        "name": name,
        "paymentTermsDays": input.payment_terms_days,
        "creditLimit": credit,
        "status": input.status,
        "notificationEmail": email,
        "notificationConsent": input.notification_consent,
    });
    if let Some(expected) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(expected);
    }
    Ok(body.to_string())
}

fn supplier_save_receipt_of(
    data: &Value,
    want_id: &str,
    want_version: i64,
) -> Result<SupplierSaveReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if rid != want_id
        || !valid_stock_id(&rid)
        || version != want_version
        || !(1..=MAX_SAFE).contains(&version)
    {
        return Err(bad());
    }
    Ok(SupplierSaveReceipt {
        id: rid,
        version,
    })
}

fn warehouse_branch_ok(value: &str) -> bool {
    !value.is_empty() && !value.chars().any(char::is_control)
}

fn warehouse_of(row: &Value) -> Option<Warehouse> {
    let id = req_text(row, "id")?;
    if !valid_stock_id(&id) {
        return None;
    }
    let item = Warehouse {
        id,
        branch_id: req_text(row, "branch_id")?,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        status: req_text(row, "status")?,
        version: req_minor(row, "version")?,
    };
    if !warehouse_branch_ok(&item.branch_id)
        || !product_text_ok(&item.code, 2, 40)
        || !product_text_ok(&item.name, 2, 160)
        || !matches!(item.status.as_str(), "active" | "archived")
        || !(1..=MAX_SAFE).contains(&item.version)
    {
        return None;
    }
    Some(item)
}

fn warehouse_save_body(input: &WarehouseSaveInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    let code = input.code.trim();
    if !product_text_ok(code, 2, 40) {
        return Err(invalid("Code needs between 2 and 40 characters."));
    }
    let name = input.name.trim();
    if !product_text_ok(name, 2, 160) {
        return Err(invalid("Name needs between 2 and 160 characters."));
    }
    if !warehouse_branch_ok(&input.branch_id) {
        return Err(invalid("Choose a branch."));
    }
    if !matches!(input.status.as_str(), "active" | "archived") {
        return Err(invalid("Choose a warehouse status."));
    }
    if let Some(expected) = input.expected_version {
        if !(1..=MAX_SAFE).contains(&expected) {
            return Err(invalid("Refresh the warehouse before saving."));
        }
    }
    let mut body = serde_json::json!({
        "code": code,
        "name": name,
        "branchId": input.branch_id,
        "status": input.status,
    });
    if let Some(expected) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(expected);
    }
    Ok(body.to_string())
}

fn warehouse_save_receipt_of(
    data: &Value,
    want_id: &str,
    want_version: i64,
) -> Result<WarehouseSaveReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed warehouse receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if rid != want_id
        || !valid_stock_id(&rid)
        || version != want_version
        || !(1..=MAX_SAFE).contains(&version)
    {
        return Err(bad());
    }
    Ok(WarehouseSaveReceipt {
        id: rid,
        version,
    })
}

fn commerce_overview(
    data: &Value,
) -> Result<(Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>, String), SupplyError> {
    let bad = || SupplyError::Unavailable("malformed commerce overview".into());
    let currency = req_text(data, "currency").ok_or_else(bad)?;
    let orders = data.get("orders").and_then(Value::as_array).cloned().ok_or_else(bad)?;
    let parties = data.get("parties").and_then(Value::as_array).cloned().ok_or_else(bad)?;
    let products = data.get("products").and_then(Value::as_array).cloned().ok_or_else(bad)?;
    let warehouses = data
        .get("warehouses")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(bad)?;
    Ok((orders, parties, products, warehouses, currency))
}

fn quality_decision_of(row: &Value) -> Option<QualityDecision> {
    let raw = row.get("decision")?.as_object()?;
    let flag = |key: &str| match raw.get(key) {
        Some(Value::Bool(value)) => Some(*value),
        _ => None,
    };
    Some(QualityDecision {
        can_inspect: flag("canInspect")?,
        can_release: flag("canRelease")?,
        can_cancel: flag("canCancel")?,
        can_review_cancellation: flag("canReviewCancellation")?,
        can_disposition: flag("canDisposition")?,
    })
}

fn quality_hold_of(row: &Value) -> Option<QualityHoldRow> {
    let id = req_text(row, "id")?;
    let status = req_text(row, "status")?;
    if !valid_stock_id(&id)
        || !matches!(
            status.as_str(),
            "held" | "awaiting_release" | "released" | "cancel_pending" | "cancelled"
                | "disposition_pending" | "disposed"
        )
    {
        return None;
    }
    let item = QualityHoldRow {
        id,
        warehouse_id: req_text(row, "warehouseId")?,
        product_id: req_text(row, "productId")?,
        product_name: opt_num_text(row, "productName").unwrap_or_default(),
        product_unit: opt_num_text(row, "productUnit").unwrap_or_default(),
        tracking_mode: opt_num_text(row, "trackingMode").unwrap_or_default(),
        warehouse_name: opt_num_text(row, "warehouseName").unwrap_or_default(),
        lot_id: opt_num_text(row, "lotId"),
        lot_code: opt_num_text(row, "lotCode").unwrap_or_default(),
        serial_number: opt_num_text(row, "serialNumber").unwrap_or_default(),
        expiry_date: opt_num_text(row, "expiryDate").unwrap_or_default(),
        reason: req_text(row, "reason")?,
        due_date: req_text(row, "dueDate")?,
        status,
        version: req_minor(row, "version")?,
        last_result: match row.get("lastResult") {
            Some(Value::Null) | None => None,
            Some(Value::String(text)) if matches!(text.as_str(), "pass" | "fail") => {
                Some(text.clone())
            }
            _ => return None,
        },
        held_quantity_milli: match row.get("heldQuantityMilli") {
            Some(Value::Null) | None => None,
            Some(Value::Number(value)) => Some(value.as_i64()?),
            _ => return None,
        },
        quantity_scope: opt_num_text(row, "quantityScope").unwrap_or_default(),
        spec_id: opt_num_text(row, "specId"),
        eligible_count: req_minor(row, "eligibleCount").unwrap_or(0),
        decision: quality_decision_of(row)?,
        next_action: opt_num_text(row, "nextAction").unwrap_or_default(),
    };
    if !valid_stock_id(&item.warehouse_id)
        || !valid_stock_id(&item.product_id)
        || !valid_date(&item.due_date)
        || !(1..=MAX_SAFE).contains(&item.version)
        || !bounded_at_least_zero(item.eligible_count)
    {
        return None;
    }
    Some(item)
}

fn quality_stock_of(row: &Value) -> Option<QualityStockOption> {
    let item = QualityStockOption {
        warehouse_id: req_text(row, "warehouseId")?,
        product_id: req_text(row, "productId")?,
        quantity_milli: req_minor(row, "quantityMilli")?,
        version: req_minor(row, "version")?,
        product_name: opt_num_text(row, "productName").unwrap_or_default(),
        tracking_mode: opt_num_text(row, "trackingMode").unwrap_or_default(),
        warehouse_name: opt_num_text(row, "warehouseName").unwrap_or_default(),
    };
    if !valid_stock_id(&item.warehouse_id)
        || !valid_stock_id(&item.product_id)
        || !bounded_at_least_zero(item.quantity_milli)
        || !(1..=MAX_SAFE).contains(&item.version)
    {
        return None;
    }
    Some(item)
}

fn quality_lot_of(row: &Value) -> Option<QualityLotOption> {
    let item = QualityLotOption {
        id: req_text(row, "id")?,
        warehouse_id: req_text(row, "warehouseId")?,
        product_id: req_text(row, "productId")?,
        quantity_milli: req_minor(row, "quantityMilli")?,
        balance_version: req_minor(row, "balanceVersion")?,
        product_name: opt_num_text(row, "productName").unwrap_or_default(),
        warehouse_name: opt_num_text(row, "warehouseName").unwrap_or_default(),
        tracking_mode: opt_num_text(row, "trackingMode").unwrap_or_default(),
        lot_code: opt_num_text(row, "lotCode").unwrap_or_default(),
        serial_number: opt_num_text(row, "serialNumber").unwrap_or_default(),
        expiry_date: opt_num_text(row, "expiryDate").unwrap_or_default(),
        quality_held: matches!(row.get("qualityHeld"), Some(Value::Bool(true))),
    };
    if !valid_stock_id(&item.id)
        || !valid_stock_id(&item.warehouse_id)
        || !valid_stock_id(&item.product_id)
        || !bounded_at_least_zero(item.quantity_milli)
        || !(1..=MAX_SAFE).contains(&item.balance_version)
    {
        return None;
    }
    Some(item)
}

fn quality_product_of(row: &Value) -> Option<QualityProductOption> {
    let item = QualityProductOption {
        id: req_text(row, "id")?,
        sku: req_text(row, "sku")?,
        name: req_text(row, "name")?,
    };
    if !valid_stock_id(&item.id) {
        return None;
    }
    Some(item)
}

fn quality_spec_of(row: &Value) -> Option<QualitySpec> {
    let item = QualitySpec {
        id: req_text(row, "id")?,
        product_id: req_text(row, "productId")?,
        name: req_text(row, "name")?,
        status: req_text(row, "status")?,
        version: req_minor(row, "version")?,
        sku: opt_num_text(row, "sku").unwrap_or_default(),
        product_name: opt_num_text(row, "productName").unwrap_or_default(),
    };
    if !valid_stock_id(&item.id)
        || !valid_stock_id(&item.product_id)
        || !matches!(item.status.as_str(), "draft" | "active" | "superseded" | "cancelled")
        || !(1..=MAX_SAFE).contains(&item.version)
    {
        return None;
    }
    Some(item)
}

fn quality_metric_of(row: &Value) -> Option<QualityMetric> {
    let item = QualityMetric {
        id: req_text(row, "id")?,
        spec_id: opt_num_text(row, "specId").unwrap_or_default(),
        code: req_text(row, "code")?,
        label: req_text(row, "label")?,
        unit: req_text(row, "unit")?,
        minimum: opt_num_text(row, "minimum"),
        maximum: opt_num_text(row, "maximum"),
        ordinal: req_minor(row, "ordinal")?,
    };
    if !valid_stock_id(&item.id) || item.code.is_empty() || item.label.is_empty() {
        return None;
    }
    Some(item)
}

fn quality_workspace_of(data: &Value) -> Result<QualityWorkspace, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quality workspace".into());
    let rows = |key: &str| data.get(key).and_then(Value::as_array).ok_or_else(bad).map(Vec::clone);
    let can_hold = match data.get("canHold") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(bad()),
    };
    let can_manage_specs = match data.get("canManageSpecs") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(bad()),
    };
    let mut holds = Vec::new();
    for row in rows("holds")? {
        holds.push(quality_hold_of(&row).ok_or_else(bad)?);
    }
    let mut stock = Vec::new();
    for row in rows("stock")? {
        stock.push(quality_stock_of(&row).ok_or_else(bad)?);
    }
    let mut lots = Vec::new();
    for row in rows("lots")? {
        lots.push(quality_lot_of(&row).ok_or_else(bad)?);
    }
    let mut products = Vec::new();
    for row in rows("products")? {
        products.push(quality_product_of(&row).ok_or_else(bad)?);
    }
    let mut specifications = Vec::new();
    for row in rows("specifications")? {
        specifications.push(quality_spec_of(&row).ok_or_else(bad)?);
    }
    let mut spec_metrics = Vec::new();
    for row in rows("specMetrics")? {
        spec_metrics.push(quality_metric_of(&row).ok_or_else(bad)?);
    }
    Ok(QualityWorkspace {
        holds,
        stock,
        lots,
        products,
        specifications,
        spec_metrics,
        can_hold,
        can_manage_specs,
    })
}

fn quality_inspection_of(row: &Value) -> Option<QualityInspection> {
    let item = QualityInspection {
        id: req_text(row, "id")?,
        result: req_text(row, "result")?,
        evidence: opt_num_text(row, "evidence").unwrap_or_default(),
        inspected_by: opt_num_text(row, "inspectedBy").unwrap_or_default(),
        spec_id: opt_num_text(row, "specId"),
    };
    if !valid_stock_id(&item.id) || !matches!(item.result.as_str(), "pass" | "fail") {
        return None;
    }
    Some(item)
}

fn quality_detail_of(data: &Value) -> Result<QualityDetail, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quality hold detail".into());
    let raw = data.get("hold").filter(|value| value.is_object()).ok_or_else(bad)?;
    let hold = quality_hold_of(raw).ok_or_else(bad)?;
    let mut inspections = Vec::new();
    for row in data.get("inspections").and_then(Value::as_array).ok_or_else(bad)? {
        if req_text(row, "holdId").as_deref() != Some(hold.id.as_str()) {
            return Err(bad());
        }
        inspections.push(quality_inspection_of(row).ok_or_else(bad)?);
    }
    let mut spec_metrics = Vec::new();
    for row in data.get("specMetrics").and_then(Value::as_array).ok_or_else(bad)? {
        spec_metrics.push(quality_metric_of(row).ok_or_else(bad)?);
    }
    let spec_ok = match hold.spec_id.as_deref() {
        Some(spec_id) => spec_metrics.iter().all(|metric| metric.spec_id == spec_id),
        None => spec_metrics.is_empty(),
    };
    if !spec_ok {
        return Err(bad());
    }
    Ok(QualityDetail { hold, inspections, spec_metrics })
}

fn quality_reason(value: &str, min: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=2000)
        .contains(&trimmed.chars().count())
        .then(|| trimmed.to_owned())
}

fn quality_hold_body(input: &QualityHoldCreateInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !valid_stock_id(&input.warehouse_id) || !valid_stock_id(&input.product_id) {
        return Err(invalid("Choose stock to hold."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_stock_version) {
        return Err(invalid("Refresh the stock balance before placing the hold."));
    }
    if let Some(lot) = &input.lot_id {
        if !valid_stock_id(lot) {
            return Err(invalid("Choose a lot or serial."));
        }
        if !input.expected_lot_version.is_some_and(|v| (1..=MAX_SAFE).contains(&v)) {
            return Err(invalid("Refresh the lot or serial balance before placing the hold."));
        }
    } else if input.expected_lot_version.is_some() {
        return Err(invalid("Choose a lot or serial for the expected lot version."));
    }
    if !valid_date(&input.due_date) {
        return Err(invalid("Choose a valid quality review due date."));
    }
    let reason = quality_reason(&input.reason, 3)
        .ok_or_else(|| invalid("Enter a hold reason between 3 and 2000 characters."))?;
    Ok(serde_json::json!({
        "warehouseId": input.warehouse_id,
        "productId": input.product_id,
        "lotId": input.lot_id,
        "expectedStockVersion": input.expected_stock_version,
        "expectedLotVersion": input.expected_lot_version,
        "dueDate": input.due_date,
        "reason": reason,
    })
    .to_string())
}

fn measured_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut at = usize::from(bytes.first() == Some(&b'-'));
    let start = at;
    while at < bytes.len() && bytes[at].is_ascii_digit() {
        at += 1;
    }
    if !(1..=12).contains(&(at - start)) {
        return false;
    }
    if at == bytes.len() {
        return true;
    }
    if bytes[at] != b'.' {
        return false;
    }
    at += 1;
    let frac = at;
    while at < bytes.len() && bytes[at].is_ascii_digit() {
        at += 1;
    }
    at == bytes.len() && (1..=6).contains(&(at - frac))
}

fn quality_inspect_body(input: &QualityInspectInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the quality hold before inspecting."));
    }
    let evidence = quality_reason(&input.evidence, 3)
        .ok_or_else(|| invalid("Describe the inspection evidence between 3 and 2000 characters."))?;
    if let Some(result) = &input.result {
        if !matches!(result.as_str(), "pass" | "fail") {
            return Err(invalid("Choose pass or fail."));
        }
    }
    if input.measurements.len() > 100 {
        return Err(invalid("Record at most one hundred measurements."));
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut measurements = Vec::new();
    for item in &input.measurements {
        if !valid_stock_id(&item.metric_id) || seen.contains(&item.metric_id.as_str()) {
            return Err(invalid("Record one value for every measurement."));
        }
        let value = item.value.trim();
        if !measured_ok(value) {
            return Err(invalid("Record one valid value for every measurement."));
        }
        seen.push(&item.metric_id);
        measurements.push(serde_json::json!({ "metricId": item.metric_id, "value": value }));
    }
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "evidence": evidence,
        "measurements": measurements,
        "attachmentIds": [],
        "attachmentSetIds": [],
    });
    if let Some(result) = &input.result {
        body["result"] = Value::String(result.clone());
    }
    Ok(body.to_string())
}

fn quality_release_body(input: &QualityReleaseInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the quality hold before releasing."));
    }
    let reason = quality_reason(&input.reason, 3)
        .ok_or_else(|| invalid("Enter a release reason between 3 and 2000 characters."))?;
    Ok(serde_json::json!({ "expectedVersion": input.expected_version, "reason": reason }).to_string())
}

fn quality_cancel_body(input: &QualityCancelInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the quality hold before continuing."));
    }
    if !matches!(input.action.as_str(), "request" | "approve" | "reject") {
        return Err(invalid("Choose a cancellation action."));
    }
    let reason = quality_reason(&input.reason, 3)
        .ok_or_else(|| invalid("Enter a cancellation reason between 3 and 2000 characters."))?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "action": input.action,
        "reason": reason,
    })
    .to_string())
}

fn quality_disposition_body(
    input: &QualityDispositionInput,
    key: &str,
) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid(
            "Refresh the quality hold before requesting disposal.",
        ));
    }
    let disposition_date = input.disposition_date.trim();
    if !valid_date(disposition_date) {
        return Err(invalid("Choose a valid disposition date."));
    }
    let quantity = input.quantity.trim();
    if !valid_quantity_shape(quantity) || receipt_milli(quantity).is_none() {
        return Err(invalid("Enter a positive quantity to scrap."));
    }
    let reason = quality_reason(&input.reason, 5)
        .ok_or_else(|| invalid("Enter a scrap reason between 5 and 2000 characters."))?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "attachmentSetIds": Vec::<String>::new(),
        "dispositionDate": disposition_date,
        "quantity": quantity,
        "reason": reason,
    })
    .to_string())
}

enum QualityOp<'a> {
    Create(&'a str),
    Inspect(Option<&'a str>),
    Release,
    Cancel(&'a str),
}

fn quality_disposition_receipt_of(
    data: &Value,
    hold_id: &str,
    expected_version: i64,
    key: &str,
) -> Result<QualityDispositionReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quality disposition receipt".into());
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() != 4 {
        return Err(bad());
    }
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let count_id = req_text(data, "countId").ok_or_else(bad)?;
    if !valid_stock_id(&rid)
        || rid != hold_id
        || status != "disposition_pending"
        || expected_version.checked_add(1) != Some(version)
        || !(1..=MAX_SAFE).contains(&version)
        || count_id != format!("quality-scrap-{key}")
    {
        return Err(bad());
    }
    Ok(QualityDispositionReceipt {
        id: rid,
        status,
        version,
        count_id,
    })
}

fn quality_receipt_of(
    data: &Value,
    hold_id: Option<&str>,
    expected: Option<i64>,
    op: QualityOp<'_>,
) -> Result<QualityReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quality receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if rid.is_empty()
        || rid.len() > 200
        || status.is_empty()
        || status.len() > 40
        || !(1..=MAX_SAFE).contains(&version)
    {
        return Err(bad());
    }
    let text = |key: &str| match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() && value.len() <= 200 => Ok(Some(value.clone())),
        _ => Err(bad()),
    };
    let receipt = QualityReceipt {
        id: rid,
        status,
        version,
        result: text("result")?,
        hold_id: text("holdId")?,
        cancellation_id: text("cancellationId")?,
    };
    if let Some(want) = hold_id {
        let owned = receipt.hold_id.as_deref().unwrap_or(&receipt.id);
        if owned != want {
            return Err(bad());
        }
    }
    let next = expected.and_then(|value| value.checked_add(1));
    match op {
        QualityOp::Create(want_id) => {
            if receipt.id != want_id || receipt.status != "held" || receipt.version != 1 {
                return Err(bad());
            }
        }
        QualityOp::Inspect(want_result) => {
            let want_status = match receipt.result.as_deref() {
                Some("pass") => "awaiting_release",
                Some("fail") => "held",
                _ => return Err(bad()),
            };
            if receipt.status != want_status
                || next != Some(receipt.version)
                || want_result.is_some_and(|want| receipt.result.as_deref() != Some(want))
            {
                return Err(bad());
            }
        }
        QualityOp::Release => {
            if receipt.status != "released" || next != Some(receipt.version) {
                return Err(bad());
            }
        }
        QualityOp::Cancel(action) => {
            let want_status = match action {
                "request" => "cancel_pending",
                "approve" => "cancelled",
                "reject" => "held",
                _ => return Err(bad()),
            };
            if receipt.status != want_status || next != Some(receipt.version) {
                return Err(bad());
            }
        }
    }
    Ok(receipt)
}

fn quality_alert_of(row: &Value) -> Option<QualityAlertRow> {
    let id = req_text(row, "id")?;
    let hold_id = req_text(row, "hold_id")?;
    let phase = req_text(row, "phase")?;
    let status = req_text(row, "status")?;
    if !valid_stock_id(&id)
        || !valid_stock_id(&hold_id)
        || !matches!(phase.as_str(), "due_soon" | "overdue")
        || !matches!(
            status.as_str(),
            "held" | "awaiting_release" | "released" | "cancel_pending" | "cancelled"
                | "disposition_pending" | "disposed"
        )
    {
        return None;
    }
    let acknowledged_by = opt_text(row, "acknowledged_by")?;
    if acknowledged_by
        .as_ref()
        .is_some_and(|value| value.is_empty() || value.len() > 200)
    {
        return None;
    }
    let reason = opt_text(row, "reason")?;
    if reason.as_ref().is_some_and(|value| value.len() > 2000) {
        return None;
    }
    let can_ack = match row.get("can_ack") {
        Some(Value::Number(value)) => match value.as_i64()? {
            0 => false,
            1 => true,
            _ => return None,
        },
        _ => return None,
    };
    let item = QualityAlertRow {
        id,
        hold_id,
        phase,
        source_version: req_minor(row, "source_version")?,
        hold_version: req_minor(row, "hold_version")?,
        due_date: req_text(row, "due_date")?,
        detected_at: req_minor(row, "detected_at")?,
        version: req_minor(row, "version")?,
        acknowledged_by,
        acknowledged_at: opt_minor(row, "acknowledged_at")?,
        reason,
        company_id: req_text(row, "company_id")?,
        branch_id: req_text(row, "branch_id")?,
        status,
        product_name: opt_num_text(row, "product_name").unwrap_or_default(),
        warehouse_name: opt_num_text(row, "warehouse_name").unwrap_or_default(),
        can_ack,
        recipients: req_minor(row, "recipients")?,
    };
    if !(1..=MAX_SAFE).contains(&item.source_version)
        || !(1..=MAX_SAFE).contains(&item.hold_version)
        || !valid_date(&item.due_date)
        || !(0..=MAX_SAFE).contains(&item.detected_at)
        || !(1..=MAX_SAFE).contains(&item.version)
        || item
            .acknowledged_at
            .is_some_and(|value| !(0..=MAX_SAFE).contains(&value))
        || !valid_stock_id(&item.company_id)
        || !valid_stock_id(&item.branch_id)
        || item.recipients < 0
        || item.recipients > MAX_SAFE
    {
        return None;
    }
    Some(item)
}

fn quality_alerts_of(data: &Value) -> Result<QualityAlertPage, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quality alerts".into());
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > 1000 {
        return Err(bad());
    }
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(quality_alert_of(row).ok_or_else(bad)?);
    }
    let rank = |phase: &str| if phase == "overdue" { 0 } else { 1 };
    if items.windows(2).any(|pair| {
        (pair[0].due_date.as_str(), rank(&pair[0].phase), pair[0].id.as_str())
            > (pair[1].due_date.as_str(), rank(&pair[1].phase), pair[1].id.as_str())
    }) {
        return Err(SupplyError::Conflict {
            code: None,
            message: "quality alert queue changed".to_owned(),
        });
    }
    Ok(QualityAlertPage { items })
}

fn quality_alert_ack_body(input: &QualityAlertAckInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid(
            "Refresh the quality escalation before acknowledging.",
        ));
    }
    let reason = quality_reason(&input.reason, 3)
        .ok_or_else(|| invalid("Enter an acknowledgement reason between 3 and 2000 characters."))?;
    Ok(serde_json::json!({ "expectedVersion": input.expected_version, "reason": reason }).to_string())
}

fn quality_alert_ack_receipt_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<QualityAlertAckReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quality alert receipt".into());
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() != 3 {
        return Err(bad());
    }
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let acknowledged_by = req_text(data, "acknowledgedBy").ok_or_else(bad)?;
    if !valid_stock_id(&rid)
        || rid != id
        || version != expected_version.saturating_add(1)
        || acknowledged_by.is_empty()
        || acknowledged_by.len() > 200
    {
        return Err(bad());
    }
    Ok(QualityAlertAckReceipt {
        id: rid,
        version,
        acknowledged_by,
    })
}

fn quality_text_in(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&trimmed.chars().count())
        .then(|| trimmed.to_owned())
}

fn quality_spec_metric_json(
    input: &QualitySpecMetricInput,
) -> Result<Value, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    let code = quality_text_in(&input.code, 1, 40)
        .filter(|value| {
            value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
        .ok_or_else(|| {
            invalid("Use a measurement code between 1 and 40 characters with letters, digits, underscore or hyphen.")
        })?;
    let label = quality_text_in(&input.label, 2, 120)
        .ok_or_else(|| invalid("Use a measurement label between 2 and 120 characters."))?;
    let unit = quality_text_in(&input.unit, 1, 40)
        .ok_or_else(|| invalid("Use a measurement unit between 1 and 40 characters."))?;
    let bound = |value: &Option<String>| -> Result<Option<String>, SupplyError> {
        match value.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some(text) if measured_ok(text) => Ok(Some(text.to_owned())),
            Some(_) => Err(invalid(
                "Use a plain decimal inspection limit with at most six decimal places.",
            )),
        }
    };
    let minimum = bound(&input.minimum)?;
    let maximum = bound(&input.maximum)?;
    if minimum.is_none() && maximum.is_none() {
        return Err(invalid("Every measurement needs a minimum or maximum."));
    }
    if let (Some(low), Some(high)) = (&minimum, &maximum) {
        let ordered = match (low.parse::<f64>(), high.parse::<f64>()) {
            (Ok(low), Ok(high)) => low.is_finite() && high.is_finite() && low <= high,
            _ => false,
        };
        if !ordered {
            return Err(invalid("A measurement minimum cannot exceed its maximum."));
        }
    }
    Ok(serde_json::json!({
        "code": code,
        "label": label,
        "unit": unit,
        "minimum": minimum.unwrap_or_default(),
        "maximum": maximum.unwrap_or_default(),
    }))
}

fn quality_spec_save_body(input: &QualitySpecSaveInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !valid_stock_id(&input.product_id) {
        return Err(invalid("Choose a product for the specification."));
    }
    let name = quality_text_in(&input.name, 3, 160)
        .ok_or_else(|| invalid("Enter a specification name between 3 and 160 characters."))?;
    if let Some(version) = input.expected_version {
        if !(1..=MAX_SAFE).contains(&version) {
            return Err(invalid("Refresh the draft specification before editing."));
        }
    }
    if input.metrics.is_empty() || input.metrics.len() > 50 {
        return Err(invalid("Add between one and fifty measurements."));
    }
    let mut seen: Vec<String> = Vec::new();
    let mut metrics = Vec::with_capacity(input.metrics.len());
    for metric in &input.metrics {
        let row = quality_spec_metric_json(metric)?;
        let code = row["code"].as_str().unwrap_or_default().to_ascii_lowercase();
        if seen.contains(&code) {
            return Err(invalid("Each measurement code must be unique."));
        }
        seen.push(code);
        metrics.push(row);
    }
    let mut body = serde_json::json!({
        "productId": input.product_id,
        "name": name,
        "metrics": metrics,
    });
    if let Some(version) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(version);
    }
    Ok(body.to_string())
}

fn quality_spec_action_body(
    input: &QualitySpecActionInput,
    key: &str,
) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the draft specification before editing."));
    }
    if !matches!(input.action.as_str(), "activate" | "cancel") {
        return Err(invalid(
            "Choose whether to activate or cancel the draft specification.",
        ));
    }
    let reason = quality_reason(&input.reason, 5)
        .ok_or_else(|| invalid("Enter a specification decision reason between 5 and 2000 characters."))?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "action": input.action,
        "reason": reason,
    })
    .to_string())
}

fn quality_spec_receipt_of(
    data: &Value,
    want_id: &str,
    want_status: &str,
    want_version: i64,
) -> Result<QualitySpecReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quality specification receipt".into());
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() != 3 {
        return Err(bad());
    }
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if !valid_stock_id(&rid)
        || rid != want_id
        || status != want_status
        || version != want_version
        || !(1..=MAX_SAFE).contains(&version)
    {
        return Err(bad());
    }
    Ok(QualitySpecReceipt {
        id: rid,
        status,
        version,
    })
}

fn quality_history_revision_ok(value: &str) -> bool {
    value.len() == 69
        && value.starts_with("qch1:")
        && value[5..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn quality_cancellation_cursor_ok(cursor: &QualityCancellationCursor) -> bool {
    (1..=MAX_SAFE).contains(&cursor.before)
        && (1..=MAX_SAFE).contains(&cursor.head)
        && quality_history_revision_ok(&cursor.revision)
}

fn quality_cancellation_of(row: &Value, hold_id: &str) -> Option<QualityCancellationRow> {
    let id = req_text(row, "id")?;
    let row_hold = req_text(row, "holdId")?;
    let action = req_text(row, "action")?;
    let reason = req_text(row, "reason")?;
    let actor_id = req_text(row, "actorId")?;
    let item = QualityCancellationRow {
        id,
        hold_id: row_hold,
        version: req_minor(row, "version")?,
        action,
        reason,
        actor_id,
        created_at: req_minor(row, "createdAt")?,
    };
    if !valid_stock_id(&item.id)
        || item.hold_id != hold_id
        || !(1..=MAX_SAFE).contains(&item.version)
        || !matches!(item.action.as_str(), "request" | "approve" | "reject")
        || item.reason.is_empty()
        || item.reason.chars().count() > 2000
        || item.actor_id.is_empty()
        || item.actor_id.len() > 200
        || !bounded_signed(item.created_at)
    {
        return None;
    }
    Some(item)
}

fn quality_cancellations_of(
    data: &Value,
    hold_id: &str,
    cursor: Option<&QualityCancellationCursor>,
) -> Result<QualityCancellationPage, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quality cancellation history".into());
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() != 4 {
        return Err(bad());
    }
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > 200 {
        return Err(bad());
    }
    let head_version = req_minor(data, "headVersion").ok_or_else(bad)?;
    let history_revision = req_text(data, "historyRevision").ok_or_else(bad)?;
    let next_before = match data.get("nextBefore") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64().ok_or_else(bad)?),
        Some(_) => return Err(bad()),
    };
    if !(1..=MAX_SAFE).contains(&head_version)
        || !quality_history_revision_ok(&history_revision)
        || next_before.is_some_and(|value| !(1..=MAX_SAFE).contains(&value))
    {
        return Err(bad());
    }
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(quality_cancellation_of(row, hold_id).ok_or_else(bad)?);
    }
    let mut ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.len() != items.len()
        || items.windows(2).any(|pair| pair[0].version <= pair[1].version)
    {
        return Err(bad());
    }
    match next_before {
        None => {}
        Some(before) if !items.is_empty() && items.last().is_some_and(|item| item.version == before) => {}
        Some(_) => return Err(bad()),
    }
    if let Some(want) = cursor {
        if items.is_empty()
            || head_version != want.head
            || history_revision != want.revision
            || items.iter().any(|item| item.version >= want.before)
        {
            return Err(bad());
        }
    }
    Ok(QualityCancellationPage {
        items,
        next_before,
        head_version,
        history_revision,
    })
}

fn posting_configuration_of(row: &Value) -> Option<PostingConfiguration> {
    if !matches!(row.as_object(), Some(object) if object.len() == 11) {
        return None;
    }
    let item = PostingConfiguration {
        chart_id: req_text(row, "chartId")?,
        currency: req_text(row, "currency")?,
        receivable_account_id: req_text(row, "receivableAccountId")?,
        payable_account_id: req_text(row, "payableAccountId")?,
        revenue_account_id: req_text(row, "revenueAccountId")?,
        inventory_account_id: req_text(row, "inventoryAccountId")?,
        clearing_account_id: req_text(row, "clearingAccountId")?,
        cogs_account_id: req_text(row, "cogsAccountId")?,
        input_tax_account_id: req_text(row, "inputTaxAccountId")?,
        output_tax_account_id: req_text(row, "outputTaxAccountId")?,
        cash_account_id: req_text(row, "cashAccountId")?,
    };
    let accounts = [
        &item.receivable_account_id,
        &item.payable_account_id,
        &item.revenue_account_id,
        &item.inventory_account_id,
        &item.clearing_account_id,
        &item.cogs_account_id,
        &item.input_tax_account_id,
        &item.output_tax_account_id,
        &item.cash_account_id,
    ];
    if !valid_stock_id(&item.chart_id)
        || item.currency.len() != 3
        || !item.currency.bytes().all(|b| b.is_ascii_uppercase())
        || accounts.iter().any(|account| !valid_stock_id(account))
    {
        return None;
    }
    Some(item)
}

fn posting_view_of(data: &Value) -> Result<PostingSetupView, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed posting setup".into());
    let flag = |key: &str| match data.get(key) {
        Some(Value::Bool(value)) => Ok(*value),
        _ => Err(bad()),
    };
    let opt_flag = |key: &str| match data.get(key) {
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(Value::Null) | None => Ok(None),
        _ => Err(bad()),
    };
    let version = match data.get("version") {
        Some(Value::Null) | None => None,
        Some(Value::Number(value)) => match value.as_i64() {
            Some(number) if matches!(number, 0 | 1) => Some(number),
            _ => return Err(bad()),
        },
        _ => return Err(bad()),
    };
    let configuration = match data.get("configuration") {
        Some(Value::Null) | None => None,
        Some(raw) => Some(posting_configuration_of(raw).ok_or_else(bad)?),
    };
    let chart_rows = data.get("charts").and_then(Value::as_array).ok_or_else(bad)?;
    if chart_rows.len() > 1000 {
        return Err(bad());
    }
    let mut charts = Vec::new();
    let mut chart_ids = HashSet::new();
    for row in chart_rows {
        let item = PostingChart {
            id: req_text(row, "id").ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            base_currency: req_text(row, "baseCurrency").ok_or_else(bad)?,
        };
        if !valid_stock_id(&item.id)
            || item.base_currency.len() != 3
            || !item.base_currency.bytes().all(|b| b.is_ascii_uppercase())
            || !matches!(row.as_object(), Some(object) if object.len() == 3)
            || !chart_ids.insert(item.id.clone())
        {
            return Err(bad());
        }
        charts.push(item);
    }
    let account_rows = data.get("accounts").and_then(Value::as_array).ok_or_else(bad)?;
    if account_rows.len() > 10_000 {
        return Err(bad());
    }
    let mut accounts = Vec::new();
    let mut account_ids = HashSet::new();
    for row in account_rows {
        let item = PostingAccount {
            id: req_text(row, "id").ok_or_else(bad)?,
            chart_id: req_text(row, "chartId").ok_or_else(bad)?,
            code: req_text(row, "code").ok_or_else(bad)?,
            name: req_text(row, "name").ok_or_else(bad)?,
            category: req_text(row, "category").ok_or_else(bad)?,
            currency: req_text(row, "currency").ok_or_else(bad)?,
            control_kind: req_text(row, "controlKind").ok_or_else(bad)?,
        };
        if !valid_stock_id(&item.id)
            || !valid_stock_id(&item.chart_id)
            || !matches!(row.as_object(), Some(object) if object.len() == 7)
            || !account_ids.insert(item.id.clone())
        {
            return Err(bad());
        }
        if item.currency.len() != 3
            || !item.currency.bytes().all(|b| b.is_ascii_uppercase())
            || !chart_ids.contains(&item.chart_id)
        {
            continue;
        }
        accounts.push(item);
    }
    let company_id = req_text(data, "companyId").ok_or_else(bad)?;
    if !valid_stock_id(&company_id) {
        return Err(bad());
    }
    let view = PostingSetupView {
        company_id,
        available: flag("available")?,
        configured: opt_flag("configured")?,
        version,
        can_configure: flag("canConfigure")?,
        context_key: match data.get("contextKey") {
            Some(Value::Null) | None => None,
            Some(Value::String(text))
                if text.len() == 64
                    && text
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) =>
            {
                Some(text.clone())
            }
            _ => return Err(bad()),
        },
        configuration,
        charts,
        accounts,
        unavailable_reason: match data.get("unavailableReason") {
            Some(Value::Null) | None => None,
            Some(Value::String(text))
                if matches!(text.as_str(), "authority-required" | "purchase-required") =>
            {
                Some(text.clone())
            }
            _ => return Err(bad()),
        },
    };
    let shape_ok = if view.available {
        view.unavailable_reason.is_none()
            && view.context_key.is_some()
            && view.configured.is_some()
            && view.version.is_some()
            && view.configuration.is_some() == (view.configured == Some(true))
            && view.version == view.configured.map(i64::from)
            && (!view.can_configure || view.configured == Some(false))
    } else {
        view.configured.is_none()
            && view.version.is_none()
            && !view.can_configure
            && view.context_key.is_none()
            && view.configuration.is_none()
            && view.charts.is_empty()
            && view.accounts.is_empty()
            && view.unavailable_reason.is_some()
    };
    if !shape_ok {
        return Err(bad());
    }
    Ok(view)
}

fn posting_body(input: &PostingSetupInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if input.context_key.len() != 64
        || !input.context_key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(invalid("Refresh posting setup before configuring."));
    }
    if !valid_stock_id(&input.chart_id) {
        return Err(invalid("Choose a chart."));
    }
    if input.currency.len() != 3 || !input.currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(invalid("Choose the chart currency."));
    }
    let reason = input.reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) {
        return Err(invalid("Enter a setup reason between 3 and 1000 characters."));
    }
    let fields = [
        &input.receivable_account_id,
        &input.payable_account_id,
        &input.revenue_account_id,
        &input.inventory_account_id,
        &input.clearing_account_id,
        &input.cogs_account_id,
        &input.input_tax_account_id,
        &input.output_tax_account_id,
        &input.cash_account_id,
    ];
    if fields.iter().any(|field| !valid_stock_id(field)) {
        return Err(invalid("Choose every posting account."));
    }
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": input.context_key,
        "chartId": input.chart_id,
        "currency": input.currency,
        "reason": reason,
        "receivableAccountId": input.receivable_account_id,
        "payableAccountId": input.payable_account_id,
        "revenueAccountId": input.revenue_account_id,
        "inventoryAccountId": input.inventory_account_id,
        "clearingAccountId": input.clearing_account_id,
        "cogsAccountId": input.cogs_account_id,
        "inputTaxAccountId": input.input_tax_account_id,
        "outputTaxAccountId": input.output_tax_account_id,
        "cashAccountId": input.cash_account_id,
    })
    .to_string())
}

fn posting_company_of(
    view: &PostingSetupView,
    input: &PostingSetupInput,
    context_company: Option<&str>,
) -> Result<String, SupplyError> {
    if view.context_key.as_deref() != Some(input.context_key.as_str()) {
        return Err(SupplyError::Invalid(
            "Refresh posting setup before configuring.".into(),
        ));
    }
    if context_company.is_some_and(|company| company != view.company_id) {
        return Err(SupplyError::Unavailable("malformed posting setup".into()));
    }
    let fresh = view.available
        && view.can_configure
        && view.configured == Some(false)
        && view.version == Some(0)
        && view.configuration.is_none();
    let replay = view.available
        && !view.can_configure
        && view.configured == Some(true)
        && view.version == Some(1)
        && view.configuration.as_ref().is_some_and(|configuration| {
            configuration.chart_id == input.chart_id
                && configuration.currency == input.currency
                && configuration.receivable_account_id == input.receivable_account_id
                && configuration.payable_account_id == input.payable_account_id
                && configuration.revenue_account_id == input.revenue_account_id
                && configuration.inventory_account_id == input.inventory_account_id
                && configuration.clearing_account_id == input.clearing_account_id
                && configuration.cogs_account_id == input.cogs_account_id
                && configuration.input_tax_account_id == input.input_tax_account_id
                && configuration.output_tax_account_id == input.output_tax_account_id
                && configuration.cash_account_id == input.cash_account_id
        });
    if !fresh && !replay {
        return Err(SupplyError::Invalid(
            "Refresh posting setup before configuring.".into(),
        ));
    }
    Ok(view.company_id.clone())
}

fn posting_receipt_of(data: &Value, want_company: &str) -> Result<PostingReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed posting setup receipt".into());
    let item = PostingReceipt {
        id: req_text(data, "id").ok_or_else(bad)?,
        status: req_text(data, "status").ok_or_else(bad)?,
        version: req_minor(data, "version").ok_or_else(bad)?,
    };
    if !valid_stock_id(&item.id)
        || item.id != want_company
        || item.status != "configured"
        || item.version != 1
    {
        return Err(bad());
    }
    Ok(item)
}

fn bill_policy_mode(value: &str) -> bool {
    value == "optional" || value == "required"
}

fn bill_policy_event_of(row: &Value, company_id: &str) -> Option<BillPolicyEvent> {
    let actor_name = match row.get("actor_name") {
        Some(Value::Null) | None => None,
        Some(Value::String(text)) if text.chars().count() <= 400 => Some(text.clone()),
        _ => return None,
    };
    let item = BillPolicyEvent {
        id: req_text(row, "id")?,
        company_id: req_text(row, "company_id")?,
        version: req_minor(row, "version")?,
        previous_mode: req_text(row, "previous_mode")?,
        matching_mode: req_text(row, "matching_mode")?,
        actor_id: req_text(row, "actor_id")?,
        reason: req_text(row, "reason")?,
        created_at: req_minor(row, "created_at")?,
        actor_name,
    };
    if !valid_stock_id(&item.id)
        || item.company_id != company_id
        || !(1..=MAX_SAFE).contains(&item.version)
        || !bill_policy_mode(&item.previous_mode)
        || !bill_policy_mode(&item.matching_mode)
        || !valid_stock_id(&item.actor_id)
        || item.reason.chars().count() > 2000
        || !(-MAX_SAFE..=MAX_SAFE).contains(&item.created_at)
    {
        return None;
    }
    Some(item)
}

fn bill_policy_purchase_of(row: &Value) -> Option<BillPolicyPurchase> {
    let flag = |key: &str| match row.get(key) {
        Some(Value::Bool(value)) => Some(*value),
        _ => None,
    };
    Some(BillPolicyPurchase {
        new_work: flag("newWork")?,
        settle_existing: flag("settleExisting")?,
        history: flag("history")?,
        revision: req_text(row, "revision")?,
    })
}

fn bill_policy_view_of(data: &Value) -> Result<BillPolicyView, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier invoice matching policy".into());
    let can_manage = match data.get("canManage") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(bad()),
    };
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if !bounded_at_least_zero(version) {
        return Err(bad());
    }
    let company_id = req_text(data, "companyId").ok_or_else(bad)?;
    if !valid_stock_id(&company_id) {
        return Err(bad());
    }
    let matching_mode = req_text(data, "matchingMode").ok_or_else(bad)?;
    if !bill_policy_mode(&matching_mode) {
        return Err(bad());
    }
    let updated_by_name = match data.get("updatedByName") {
        Some(Value::Null) | None => None,
        Some(Value::String(text)) if text.chars().count() <= 400 => Some(text.clone()),
        _ => return Err(bad()),
    };
    let updated_at = match data.get("updatedAt") {
        Some(Value::Null) | None => None,
        Some(Value::Number(value)) => match value.as_i64() {
            Some(number) if (-MAX_SAFE..=MAX_SAFE).contains(&number) => Some(number),
            _ => return Err(bad()),
        },
        _ => return Err(bad()),
    };
    let rows = data
        .get("events")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > 500 || (!can_manage && !rows.is_empty()) {
        return Err(bad());
    }
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        events.push(bill_policy_event_of(row, &company_id).ok_or_else(bad)?);
    }
    let purchase = match data.get("purchase") {
        Some(Value::Null) | None => None,
        Some(raw) => Some(bill_policy_purchase_of(raw).ok_or_else(bad)?),
    };
    Ok(BillPolicyView {
        matching_mode,
        version,
        updated_by_name,
        updated_at,
        can_manage,
        events,
        company_id,
        purchase,
    })
}

fn bill_policy_body(input: &BillPolicyInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !bill_policy_mode(&input.matching_mode) {
        return Err(invalid("Choose whether matching is required."));
    }
    if !bounded_at_least_zero(input.expected_version) {
        return Err(invalid("Refresh the policy before changing it."));
    }
    let reason =
        text_ok(&input.reason).ok_or_else(|| invalid("Reason needs at least 3 characters."))?;
    Ok(serde_json::json!({
        "matchingMode": input.matching_mode,
        "expectedVersion": input.expected_version,
        "reason": reason,
    })
    .to_string())
}

fn bill_policy_receipt_of(
    data: &Value,
    input: &BillPolicyInput,
) -> Result<BillPolicyReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier invoice matching policy receipt".into());
    let item = BillPolicyReceipt {
        id: req_text(data, "id").ok_or_else(bad)?,
        version: req_minor(data, "version").ok_or_else(bad)?,
        matching_mode: req_text(data, "matchingMode").ok_or_else(bad)?,
    };
    let want_version = input.expected_version.checked_add(1).ok_or_else(bad)?;
    if !valid_stock_id(&item.id)
        || item.version != want_version
        || item.matching_mode != input.matching_mode
    {
        return Err(bad());
    }
    Ok(item)
}

fn data_of(body: &str) -> Result<Value, SupplyError> {
    data_envelope(body).map_err(SupplyError::Unavailable)
}

impl<T: Transport + Send + Sync> SupplyPort for HttpSupplyPort<T> {
    fn account_continue<'a>(
        &'a self,
        req: &'a AccountContinueRequest,
    ) -> Fut<'a, ContinueOutcome> {
        Box::pin(async move {
            let href = account_continue_href(req)?;
            if !req.resume {
                return Ok(ContinueOutcome::Navigate(href));
            }
            let account = req.account.as_deref().unwrap_or_default().to_owned();
            let url = format!("{}{href}", self.base);
            let reply = self
                .transport
                .get(&url, &self.send_headers())
                .map_err(|message| FetchError::Transport(message).into_error())?;
            if !(200..300).contains(&reply.status) {
                return Err(FetchError::Http {
                    status: reply.status,
                    code: error_code(&reply.body),
                    message: error_message(&reply.body)
                        .unwrap_or_else(|| format!("http {}", reply.status)),
                }
                .into_error());
            }
            let resumed = account_resumed_of(&reply.body).ok_or_else(|| {
                SupplyError::Unavailable(
                    "malformed account continuation in Supply response".to_owned(),
                )
            })?;
            Ok(ContinueOutcome::Resumed {
                ok: account_resume_ok(&resumed, &account),
                user_id: resumed.user_id,
            })
        })
    }

    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
        Box::pin(async move {
            let reply = self.get("/procurement-rfqs")?;
            let data = data_of(&reply.body)?;
            let rows = data.get("rfqs").and_then(Value::as_array).ok_or_else(|| {
                SupplyError::Unavailable("missing rfqs in Supply response".into())
            })?;
            if rows.len() > 100 {
                return Err(SupplyError::Unavailable(
                    "too many rfqs in Supply response".into(),
                ));
            }
            let mut items = Vec::new();
            for row in rows {
                let item = rfq_of(row)
                    .ok_or_else(|| SupplyError::Unavailable("malformed rfq row".into()))?;
                if items.iter().any(|seen: &Rfq| seen.id == item.id) {
                    return Err(SupplyError::Unavailable("duplicate rfq".into()));
                }
                items.push(item);
            }
            Ok(RfqPage { items })
        })
    }

    fn get_rfq<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Rfq>> {
        Box::pin(async move {
            self.check_id(id, "rfq id is required")?;
            let suffix = format!("/procurement-rfqs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["RFQ_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("rfq")
                .filter(|value| value.is_object())
                .ok_or_else(|| SupplyError::Unavailable("missing rfq".into()))?;
            for key in ["lines", "offers", "offerLines", "events", "current"] {
                array_of(&data, key, key)?;
            }
            if !matches!(data.get("sourceBlocked"), Some(Value::Bool(_))) {
                return Err(SupplyError::Unavailable("missing sourceBlocked".into()));
            }
            let rfq =
                rfq_of(raw).ok_or_else(|| SupplyError::Unavailable("malformed rfq row".into()))?;
            if rfq.id != id {
                return Err(SupplyError::Unavailable("rfq id mismatch".into()));
            }
            Ok(Some(rfq))
        })
    }

    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
        Box::pin(async move {
            let reply = self.get("/supplier-bills")?;
            let data = data_of(&reply.body)?;
            let rows = data.as_array().ok_or_else(|| {
                SupplyError::Unavailable("missing bills in Supply response".into())
            })?;
            let mut items = Vec::new();
            for row in rows {
                let item = bill_of(row)
                    .ok_or_else(|| SupplyError::Unavailable("malformed bill row".into()))?;
                if items.iter().any(|seen: &Bill| seen.id == item.id) {
                    return Err(SupplyError::Unavailable("duplicate supplier bill".into()));
                }
                items.push(item);
            }
            Ok(BillPage { items })
        })
    }

    fn get_bill<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Bill>> {
        Box::pin(async move {
            self.check_id(id, "bill id is required")?;
            let suffix = format!("/supplier-bills/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPLIER_BILL_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("bill")
                .filter(|value| value.is_object())
                .ok_or_else(|| SupplyError::Unavailable("missing bill".into()))?;
            for key in ["lines", "receipts", "events", "accounts"] {
                array_of(&data, key, key)?;
            }
            for key in ["canReview", "canPrepare"] {
                if !matches!(data.get(key), Some(Value::Bool(_))) {
                    return Err(SupplyError::Unavailable(format!("missing {key}")));
                }
            }
            let bill = bill_of(raw)
                .ok_or_else(|| SupplyError::Unavailable("malformed bill row".into()))?;
            if bill.id != id {
                return Err(SupplyError::Unavailable("bill id mismatch".into()));
            }
            Ok(Some(bill))
        })
    }

    fn get_bill_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillDetail>> {
        Box::pin(async move {
            self.check_id(id, "bill id is required")?;
            let suffix = format!("/supplier-bills/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPLIER_BILL_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("bill")
                .filter(|value| value.is_object())
                .ok_or_else(|| SupplyError::Unavailable("missing bill".into()))?;
            for key in ["lines", "receipts", "events", "accounts"] {
                array_of(&data, key, key)?;
            }
            let can_review = match data.get("canReview") {
                Some(Value::Bool(value)) => *value,
                _ => {
                    return Err(SupplyError::Unavailable("missing canReview".into()));
                }
            };
            let can_prepare = match data.get("canPrepare") {
                Some(Value::Bool(value)) => *value,
                _ => {
                    return Err(SupplyError::Unavailable("missing canPrepare".into()));
                }
            };
            let bill = bill_of(raw)
                .ok_or_else(|| SupplyError::Unavailable("malformed bill row".into()))?;
            if bill.id != id {
                return Err(SupplyError::Unavailable("bill id mismatch".into()));
            }
            let version = req_minor(raw, "version")
                .filter(|value| (1..=MAX_SAFE).contains(value))
                .ok_or_else(|| SupplyError::Unavailable("missing bill version".into()))?;
            let rows = data
                .get("accounts")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing accounts".into()))?;
            let accounts = rows
                .iter()
                .map(|row| {
                    account_of(row)
                        .ok_or_else(|| SupplyError::Unavailable("malformed account row".into()))
                })
                .collect::<Result<Vec<BillAccount>, SupplyError>>()?;
            let (quantity_matches, price_variance) = bill_proof(raw, &data);
            let (
                fulfillment_id,
                fulfillment_version,
                invoice_date,
                due_date,
                invoice_id,
                receipt_count,
                variance_account_id,
            ) = bill_handoff_of(raw).ok_or_else(|| {
                SupplyError::Unavailable("malformed supplier bill handoff fields".into())
            })?;
            let order_id = req_text(raw, "order_id")
                .filter(|id| valid_match_id(id))
                .ok_or_else(|| SupplyError::Unavailable("Missing supplier bill order.".into()))?;
            Ok(Some(BillDetail {
                bill,
                order_id,
                version,
                can_review,
                can_prepare,
                quantity_matches,
                price_variance,
                fulfillment_id,
                fulfillment_version,
                invoice_date,
                due_date,
                invoice_id,
                receipt_count,
                variance_account_id,
                accounts,
            }))
        })
    }

    fn decide_bill<'a>(
        &'a self,
        id: &'a str,
        input: &'a BillDecisionInput,
        key: &'a str,
    ) -> Fut<'a, BillDecisionReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_match_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the bill before deciding.".to_owned(),
                ));
            }
            let body = decide_body(&input, &key)?;
            let suffix = format!("/supplier-bills/{}", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            decide_receipt_of(&data, &id, &input)
        })
    }

    fn capture_bill<'a>(
        &'a self,
        input: &'a BillCaptureInput,
        key: &'a str,
    ) -> Fut<'a, BillCaptureReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = capture_body(&input, &key)?;
            let reply = self.post("/supplier-bills/capture", &body, &key)?;
            let data = data_of(&reply.body)?;
            capture_receipt_of(&data, &key, &input)
        })
    }

    fn bill_invoice_href(&self, detail: &BillDetail) -> Option<String> {
        let context = self.context.as_ref()?;
        let id = detail.invoice_id.as_deref()?;
        if context.branch().is_some()
            || context.department().is_some()
            || detail.bill.state != "invoiced"
            || !valid_match_id(&self.slug)
            || !valid_match_id(id)
            || !id.starts_with("invoice-")
            || !valid_key(id.strip_prefix("invoice-")?)
        {
            return None;
        }
        Some(format!("/holdings/{}/finance/documents/invoices/{id}/overview", self.slug))
    }

    fn invoice_bill<'a>(
        &'a self,
        detail: &'a BillDetail,
        key: &'a str,
    ) -> Fut<'a, BillInvoiceReceipt> {
        let detail = detail.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = bill_invoice_body(&detail, &key)?;
            let suffix = format!(
                "/commerce/fulfillments/{}/invoice",
                escape(&detail.fulfillment_id)
            );
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            bill_invoice_receipt_of(&data, &key, &detail.order_id)
        })
    }

    fn list_availability<'a>(&'a self) -> Fut<'a, AvailabilityPage> {
        Box::pin(async move {
            let reply = self.get("/inventory/availability")?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SupplyError::Unavailable(error.to_string()))?;
            let currency = root
                .get("currency")
                .and_then(Value::as_str)
                .ok_or_else(|| SupplyError::Unavailable("missing currency".into()))?
                .to_owned();
            if currency.chars().count() != 3 {
                return Err(SupplyError::Unavailable("invalid currency".into()));
            }
            let rows = data_of(&reply.body)?.as_array().cloned().ok_or_else(|| {
                SupplyError::Unavailable("missing availability in Supply response".into())
            })?;
            if rows.len() > 1000 {
                return Err(SupplyError::Unavailable(
                    "missing availability in Supply response".into(),
                ));
            }
            let mut items = Vec::new();
            for row in &rows {
                let item = avail_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed availability row".into())
                })?;
                if items.iter().any(|seen: &Availability| {
                    seen.warehouse_id == item.warehouse_id && seen.product_id == item.product_id
                }) {
                    return Err(SupplyError::Unavailable("duplicate availability".into()));
                }
                items.push(item);
            }
            Ok(AvailabilityPage { items, currency })
        })
    }

    fn list_stock_register<'a>(&'a self) -> Fut<'a, StockRegister> {
        Box::pin(async move {
            let reply = self.get("/inventory/stock-register")?;
            let data = data_of(&reply.body)?;
            register_of(&data)
        })
    }

    fn list_movements<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, MovementPage> {
        let cursor = cursor.map(str::to_owned);
        Box::pin(async move {
            if let Some(value) = cursor.as_deref() {
                if value.is_empty() || value.len() > 400 || value.chars().any(char::is_control) {
                    return Err(SupplyError::Invalid(
                        "Use the cursor from the current movement page.".to_owned(),
                    ));
                }
            }
            let suffix = match cursor.as_deref() {
                Some(value) => format!("/inventory/movements?cursor={}", escape(value)),
                None => "/inventory/movements".to_owned(),
            };
            let reply = self.get(&suffix)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SupplyError::Unavailable(error.to_string()))?;
            let next_cursor = match root.get("nextCursor") {
                Some(Value::Null) => None,
                Some(Value::String(value)) => Some(value.clone()),
                _ => {
                    return Err(SupplyError::Unavailable("missing nextCursor".into()));
                }
            };
            let rows = data_of(&reply.body)?.as_array().cloned().ok_or_else(|| {
                SupplyError::Unavailable("missing movements in Supply response".into())
            })?;
            let items = rows
                .iter()
                .map(|row| {
                    movement_of(row)
                        .ok_or_else(|| SupplyError::Unavailable("malformed movement row".into()))
                })
                .collect::<Result<Vec<Movement>, SupplyError>>()?;
            Ok(MovementPage { items, next_cursor })
        })
    }

    fn get_availability_detail<'a>(
        &'a self,
        warehouse_id: &'a str,
        product_id: &'a str,
    ) -> Fut<'a, Option<Availability>> {
        let warehouse_id = warehouse_id.to_owned();
        let product_id = product_id.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&warehouse_id) || !valid_stock_id(&product_id) {
                return Err(SupplyError::Invalid(
                    "Use a current stock position.".to_owned(),
                ));
            }
            let suffix = format!(
                "/inventory/availability/{}/{}",
                escape(&warehouse_id),
                escape(&product_id)
            );
            let Some(reply) =
                self.get_opt(&suffix, &["INVENTORY_AVAILABILITY_NOT_FOUND"])?
            else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let item = avail_of(&data)
                .ok_or_else(|| SupplyError::Unavailable("malformed availability row".into()))?;
            if item.warehouse_id != warehouse_id || item.product_id != product_id {
                return Err(SupplyError::Unavailable("availability id mismatch".into()));
            }
            Ok(Some(item))
        })
    }

    fn get_movement<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Movement>> {
        let id = id.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Use a current stock movement.".to_owned(),
                ));
            }
            let suffix = format!("/inventory/movements/{}", escape(&id));
            let Some(reply) = self.get_opt(&suffix, &["INVENTORY_MOVEMENT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let item = movement_of(&data)
                .ok_or_else(|| SupplyError::Unavailable("malformed movement row".into()))?;
            if item.id != id {
                return Err(SupplyError::Unavailable("movement id mismatch".into()));
            }
            Ok(Some(item))
        })
    }

    fn create_rfq<'a>(&'a self, input: &'a RfqCreateInput, key: &'a str) -> Fut<'a, RfqReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = create_body(&input, &key)?;
            let reply = self.post("/procurement-rfqs", &body, &key)?;
            let data = data_of(&reply.body)?;
            let receipt = receipt_of(&data, &key)?;
            match self.get_rfq_detail(&receipt.id).await {
                Ok(Some(detail))
                    if detail.rfq.id == receipt.id && detail.version == receipt.version =>
                {
                    Ok(receipt)
                }
                _ => Err(SupplyError::Unavailable(
                    "Saved, but the quotation request could not be re-read. Refresh requests before continuing."
                        .into(),
                )),
            }
        })
    }

    fn get_rfq_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RfqDetail>> {
        Box::pin(async move {
            self.check_id(id, "rfq id is required")?;
            let suffix = format!("/procurement-rfqs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["RFQ_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("rfq")
                .filter(|value| value.is_object())
                .ok_or_else(|| SupplyError::Unavailable("missing rfq".into()))?;
            for key in ["lines", "offers", "offerLines", "events", "current"] {
                array_of(&data, key, key)?;
            }
            let source_blocked = match data.get("sourceBlocked") {
                Some(Value::Bool(value)) => *value,
                _ => return Err(SupplyError::Unavailable("missing sourceBlocked".into())),
            };
            let can_prepare = match data.get("canPrepare") {
                Some(Value::Bool(value)) => *value,
                _ => return Err(SupplyError::Unavailable("missing canPrepare".into())),
            };
            let can_approve = match data.get("canApprove") {
                Some(Value::Bool(value)) => *value,
                _ => return Err(SupplyError::Unavailable("missing canApprove".into())),
            };
            let can_cancel = match data.get("canCancel") {
                None => None,
                Some(Value::Bool(value)) => Some(*value),
                Some(_) => {
                    return Err(SupplyError::Unavailable("malformed canCancel".into()));
                }
            };
            let rfq =
                rfq_of(raw).ok_or_else(|| SupplyError::Unavailable("malformed rfq row".into()))?;
            if rfq.id != id {
                return Err(SupplyError::Unavailable("rfq id mismatch".into()));
            }
            let version = req_minor(raw, "version")
                .filter(|value| (1..=MAX_SAFE).contains(value))
                .ok_or_else(|| SupplyError::Unavailable("missing rfq version".into()))?;
            let selected_offer_id = match raw.get("selected_offer_id") {
                None | Some(Value::Null) => None,
                Some(Value::String(text)) if !text.is_empty() && text.len() <= 200 => {
                    Some(text.clone())
                }
                _ => {
                    return Err(SupplyError::Unavailable(
                        "malformed selected offer".into(),
                    ));
                }
            };
            let lines = data
                .get("lines")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing lines".into()))?
                .iter()
                .map(|row| {
                    if req_text(row, "rfq_id").as_deref() != Some(id) {
                        return Err(SupplyError::Unavailable("rfq line rfq mismatch".into()));
                    }
                    rfq_line_of(row)
                        .ok_or_else(|| SupplyError::Unavailable("malformed rfq line row".into()))
                })
                .collect::<Result<Vec<RfqDetailLine>, SupplyError>>()?;
            let current = data
                .get("current")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing current".into()))?
                .iter()
                .map(|row| {
                    if req_text(row, "rfq_id").as_deref() != Some(id) {
                        return Err(SupplyError::Unavailable(
                            "current offer rfq mismatch".into(),
                        ));
                    }
                    rfq_current_of(row).ok_or_else(|| {
                        SupplyError::Unavailable("malformed current offer row".into())
                    })
                })
                .collect::<Result<Vec<RfqCurrentOffer>, SupplyError>>()?;
            Ok(Some(RfqDetail {
                rfq,
                version,
                selected_offer_id,
                source_blocked,
                can_prepare,
                can_approve,
                can_cancel,
                lines,
                current,
            }))
        })
    }

    fn get_requisition_progress<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<RequisitionProgress>> {
        Box::pin(async move {
            self.check_id(id, "requisition id is required")?;
            let suffix = format!("/procurement/requisitions/{}/progress", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["PURCHASE_REQUEST_NOT_FOUND"])? else {
                return Ok(None);
            };
            let root = json_value(&reply.body).map_err(SupplyError::Unavailable)?;
            Ok(Some(req_progress_of(&root)?))
        })
    }

    fn list_rfq_suppliers<'a>(&'a self) -> Fut<'a, RfqSupplierOptions> {
        Box::pin(async move {
            let reply = self.get("/procurement-rfqs")?;
            let data = data_of(&reply.body)?;
            let currency = req_text(&data, "currency")
                .ok_or_else(|| SupplyError::Unavailable("missing currency".into()))?;
            let rows = data
                .get("suppliers")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing suppliers".into()))?;
            let items = rows
                .iter()
                .map(|row| {
                    rfq_supplier_of(row).ok_or_else(|| {
                        SupplyError::Unavailable("malformed supplier row".into())
                    })
                })
                .collect::<Result<Vec<RfqSupplierOption>, SupplyError>>()?;
            Ok(RfqSupplierOptions { items, currency })
        })
    }

    fn act_rfq<'a>(
        &'a self,
        id: &'a str,
        input: &'a RfqActInput,
        key: &'a str,
    ) -> Fut<'a, RfqActReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            self.check_id(&id, "rfq id is required")?;
            let body = act_body(&input, &key)?;
            let suffix = format!("/procurement-rfqs/{}", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            act_receipt_of(&data, &id, &input)
        })
    }

    fn list_stock_counts<'a>(
        &'a self,
        query: &'a StockCountPageQuery,
    ) -> Fut<'a, StockCountPage> {
        let query = query.clone();
        Box::pin(async move {
            let suffix = count_query_suffix(&query)?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            count_page_of(&data)
        })
    }

    fn get_stock_count_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<StockCountDetail>> {
        Box::pin(async move {
            if !valid_stock_id(id) {
                return Err(SupplyError::Invalid(
                    "Use a current stock count.".to_owned(),
                ));
            }
            let suffix = format!("/stock-counts/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["COUNT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("count")
                .filter(|value| value.is_object())
                .ok_or_else(|| SupplyError::Unavailable("missing count".into()))?;
            for key in ["lines", "lotLines", "history", "decisions"] {
                array_of(&data, key, key)?;
            }
            let count = count_of(raw)
                .ok_or_else(|| SupplyError::Unavailable("malformed stock count row".into()))?;
            if count.id != id {
                return Err(SupplyError::Unavailable("stock count id mismatch".into()));
            }
            let currency = req_text(raw, "currency")
                .ok_or_else(|| SupplyError::Unavailable("missing currency".into()))?;
            let quality_hold_id = count_quality_hold(raw)?;
            let rows = data
                .get("lines")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing lines".into()))?;
            let lines = rows
                .iter()
                .map(|row| {
                    count_line_of(row).ok_or_else(|| {
                        SupplyError::Unavailable("malformed stock count line row".into())
                    })
                })
                .collect::<Result<Vec<StockCountLine>, SupplyError>>()?;
            let lot_rows = data
                .get("lotLines")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing lotLines".into()))?;
            let lot_lines = lot_rows
                .iter()
                .map(|row| {
                    count_lot_line_of(row).ok_or_else(|| {
                        SupplyError::Unavailable("malformed stock count lot line row".into())
                    })
                })
                .collect::<Result<Vec<StockCountLotLine>, SupplyError>>()?;
            let decision_rows = data
                .get("decisions")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing decisions".into()))?;
            let decisions = decision_rows
                .iter()
                .map(|row| {
                    count_decision_of(row).ok_or_else(|| {
                        SupplyError::Unavailable("malformed stock count decision row".into())
                    })
                })
                .collect::<Result<Vec<StockCountDecision>, SupplyError>>()?;
            let history_rows = data
                .get("history")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing history".into()))?;
            let history = history_rows
                .iter()
                .map(|row| {
                    count_history_entry_of(row).ok_or_else(|| {
                        SupplyError::Unavailable("malformed stock count history row".into())
                    })
                })
                .collect::<Result<Vec<StockCountHistoryEntry>, SupplyError>>()?;
            Ok(Some(StockCountDetail {
                count,
                currency,
                quality_hold_id,
                lines,
                lot_lines,
                decisions,
                history,
            }))
        })
    }

    fn transition_stock_count<'a>(
        &'a self,
        id: &'a str,
        input: &'a StockCountTransitionInput,
        key: &'a str,
    ) -> Fut<'a, StockCountTransitionReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the stock count before continuing.".to_owned(),
                ));
            }
            let body = transition_body(&input, &key)?;
            let suffix = format!("/stock-counts/{}/{}", escape(&id), input.action);
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            count_receipt_of(&data, &id, &input)
        })
    }

    fn list_stock_count_options<'a>(&'a self) -> Fut<'a, StockCountOptions> {
        Box::pin(async move {
            let reply = self.get("/stock-counts")?;
            let data = data_of(&reply.body)?;
            if !matches!(data.get("counts"), Some(Value::Array(_))) {
                return Err(SupplyError::Unavailable(
                    "missing counts in Supply response".into(),
                ));
            }
            options_of(&data)
        })
    }

    fn save_stock_count<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a StockCountSaveInput,
        key: &'a str,
    ) -> Fut<'a, StockCountSaveReceipt> {
        let id = id.map(str::to_owned);
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let revision = id.is_some();
            if let Some(value) = &id {
                if !valid_stock_id(value) {
                    return Err(SupplyError::Invalid(
                        "Refresh the stock count before continuing.".to_owned(),
                    ));
                }
            }
            let body = save_body(&input, &key, revision)?;
            let want_version = match input.expected_version {
                Some(version) => version.checked_add(1).ok_or_else(|| {
                    SupplyError::Invalid("Refresh the stock count before continuing.".to_owned())
                })?,
                None => 1,
            };
            let want_id = match &id {
                Some(value) => value.clone(),
                None => format!("count-{key}"),
            };
            let suffix = match &id {
                Some(value) => format!("/stock-counts/{}", escape(value)),
                None => "/stock-counts".to_owned(),
            };
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            save_receipt_of(&data, &want_id, want_version)
        })
    }

    fn get_stock_count_save_seed<'a>(&'a self, id: &'a str) -> Fut<'a, Option<StockCountSaveSeed>> {
        Box::pin(async move {
            if !valid_stock_id(id) {
                return Err(SupplyError::Invalid(
                    "Use a current stock count.".to_owned(),
                ));
            }
            let suffix = format!("/stock-counts/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["COUNT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(save_seed_of(&data, id)?))
        })
    }

    fn get_promise_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PromiseDetail>> {
        Box::pin(async move {
            if !promise_id_ok(id) {
                return Err(SupplyError::Invalid(
                    "Use a current purchase order.".to_owned(),
                ));
            }
            let suffix = format!("/supplier-promises/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["PURCHASE_ORDER_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("order")
                .filter(|value| value.is_object())
                .ok_or_else(|| SupplyError::Unavailable("missing order".into()))?;
            for key in ["history", "schedule", "open"] {
                array_of(&data, key, key)?;
            }
            let order = promise_order_of(raw, id)
                .ok_or_else(|| SupplyError::Unavailable("malformed purchase order row".into()))?;
            let can_record = match data.get("canRecord") {
                Some(Value::Bool(value)) => *value,
                _ => {
                    return Err(SupplyError::Unavailable("missing canRecord".into()));
                }
            };
            let rows = data
                .get("lines")
                .and_then(Value::as_array)
                .ok_or_else(|| SupplyError::Unavailable("missing lines".into()))?;
            let mut lines = Vec::with_capacity(rows.len());
            for row in rows {
                let line = promise_line_of(row, id).ok_or_else(|| {
                    SupplyError::Unavailable("malformed purchase order line row".into())
                })?;
                if lines.iter().any(|seen: &PromiseLine| seen.id == line.id) {
                    return Err(SupplyError::Unavailable(
                        "duplicate purchase order line row".into(),
                    ));
                }
                lines.push(line);
            }
            Ok(Some(PromiseDetail {
                order,
                lines,
                can_record,
            }))
        })
    }

    fn get_promise_history<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PromiseHistory>> {
        Box::pin(async move {
            if !promise_id_ok(id) {
                return Err(SupplyError::Invalid(
                    "Use a current purchase order.".to_owned(),
                ));
            }
            let suffix = format!(
                "/procurement/purchase-orders/{}/supplier-promises",
                escape(id)
            );
            let Some(reply) = self.get_opt(&suffix, &["PURCHASE_ORDER_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(promise_history_of(&data, id)?))
        })
    }

    fn record_promise<'a>(
        &'a self,
        id: &'a str,
        input: &'a PromiseRecordInput,
        key: &'a str,
    ) -> Fut<'a, PromiseReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !promise_id_ok(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the purchase order before recording a promise.".to_owned(),
                ));
            }
            let body = promise_body(&input, &key)?;
            let suffix = format!("/supplier-promises/{}", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            promise_receipt_of(&data, &id, &input, &key)
        })
    }

    fn list_transfers<'a>(&'a self) -> Fut<'a, TransferPage> {
        Box::pin(async move {
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let reply = self.post_read("/inventory/native-transfer-list/read", "{}")?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SupplyError::Unavailable(error.to_string()))?;
            let rows = root
                .get("rows")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    SupplyError::Unavailable("missing transfers in Supply response".into())
                })?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                if !transfer_company_ok(row, company.as_deref()) {
                    return Err(SupplyError::Unavailable(
                        "malformed warehouse transfer row".into(),
                    ));
                }
                let item = transfer_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed warehouse transfer row".into())
                })?;
                if items.iter().any(|seen: &Transfer| seen.id == item.id) {
                    return Err(SupplyError::Unavailable(
                        "duplicate warehouse transfer row".into(),
                    ));
                }
                items.push(item);
            }
            Ok(TransferPage { items })
        })
    }

    fn get_transfer<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Transfer>> {
        let id = id.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Use a current warehouse transfer.".to_owned(),
                ));
            }
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let body = serde_json::json!({ "id": id }).to_string();
            let Some(reply) =
                self.post_read_opt("/inventory/native-transfer-detail/read", &body, &["TRANSFER_NOT_FOUND"])?
            else {
                return Ok(None);
            };
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SupplyError::Unavailable(error.to_string()))?;
            if !root.is_object() || !transfer_company_ok(&root, company.as_deref()) {
                return Err(SupplyError::Unavailable(
                    "malformed warehouse transfer row".into(),
                ));
            }
            let item = transfer_of(&root).ok_or_else(|| {
                SupplyError::Unavailable("malformed warehouse transfer row".into())
            })?;
            if item.id != id {
                return Err(SupplyError::Unavailable(
                    "warehouse transfer id mismatch".into(),
                ));
            }
            Ok(Some(item))
        })
    }

    fn transition_transfer<'a>(
        &'a self,
        id: &'a str,
        input: &'a TransferTransitionInput,
        key: &'a str,
    ) -> Fut<'a, TransferTransitionReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the warehouse transfer before continuing.".to_owned(),
                ));
            }
            let body = transfer_transition_body(&input, &key)?;
            let suffix = format!("/stock-transfers/{}/{}", escape(&id), input.action);
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            transfer_receipt_of(&data, &id, &input)
        })
    }

    fn list_transfer_options<'a>(&'a self) -> Fut<'a, TransferOptions> {
        Box::pin(async move {
            let reply = self.get("/stock-transfers/options")?;
            let data = data_of(&reply.body)?;
            transfer_options_of(&data)
        })
    }

    fn create_transfer<'a>(
        &'a self,
        input: &'a TransferSaveInput,
        key: &'a str,
    ) -> Fut<'a, TransferSaveReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = transfer_save_body(&input, &key)?;
            let reply = self.post("/stock-transfers", &body, &key)?;
            let data = data_of(&reply.body)?;
            transfer_create_receipt_of(&data, &key)
        })
    }

    fn list_transits<'a>(&'a self) -> Fut<'a, TransitPage> {
        Box::pin(async move {
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let reply = self.get("/stock-transit")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| SupplyError::Unavailable("missing stock in transit".into()))?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                if company
                    .as_deref()
                    .is_some_and(|want| req_text(row, "company_id").as_deref() != Some(want))
                {
                    return Err(SupplyError::Unavailable(
                        "malformed stock in transit row".into(),
                    ));
                }
                let item = transit_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed stock in transit row".into())
                })?;
                if items.iter().any(|seen: &Transit| seen.id == item.id) {
                    return Err(SupplyError::Unavailable(
                        "duplicate stock in transit row".into(),
                    ));
                }
                items.push(item);
            }
            Ok(TransitPage { items })
        })
    }

    fn get_transit_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TransitDetail>> {
        let id = id.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Use a current transport record.".to_owned(),
                ));
            }
            let suffix = format!("/stock-transit/{}", escape(&id));
            let Some(reply) = self.get_opt(&suffix, &["TRANSIT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("transit")
                .filter(|value| value.is_object())
                .ok_or_else(|| SupplyError::Unavailable("missing transit".into()))?;
            for key in ["lines", "lots", "events"] {
                array_of(&data, key, key)?;
            }
            let transit = transit_of(raw)
                .ok_or_else(|| SupplyError::Unavailable("malformed stock in transit row".into()))?;
            if transit.id != id {
                return Err(SupplyError::Unavailable("stock in transit id mismatch".into()));
            }
            let pick = |key: &str| {
                data.get(key)
                    .and_then(Value::as_array)
                    .ok_or_else(|| SupplyError::Unavailable("missing transit lines".into()))
                    .map(|rows| rows.to_vec())
            };
            let mut lines = Vec::new();
            for row in pick("lines")?.iter() {
                if req_text(row, "transit_id").as_deref() != Some(id.as_str()) {
                    return Err(SupplyError::Unavailable(
                        "malformed stock in transit line row".into(),
                    ));
                }
                let line = transit_line_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed stock in transit line row".into())
                })?;
                if lines.iter().any(|seen: &TransitLine| seen.id == line.id) {
                    return Err(SupplyError::Unavailable(
                        "duplicate stock in transit line row".into(),
                    ));
                }
                lines.push(line);
            }
            let mut lots = Vec::new();
            for row in pick("lots")?.iter() {
                let lot = transit_lot_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed stock in transit lot row".into())
                })?;
                if lots.iter().any(|seen: &TransitLot| seen.id == lot.id) {
                    return Err(SupplyError::Unavailable(
                        "duplicate stock in transit lot row".into(),
                    ));
                }
                if !lines.iter().any(|seen: &TransitLine| seen.id == lot.transit_line_id) {
                    return Err(SupplyError::Unavailable(
                        "malformed stock in transit lot row".into(),
                    ));
                }
                lots.push(lot);
            }
            let mut events = Vec::new();
            for row in pick("events")?.iter() {
                if req_text(row, "transit_id").as_deref() != Some(id.as_str()) {
                    return Err(SupplyError::Unavailable(
                        "malformed stock in transit event row".into(),
                    ));
                }
                let event = transit_event_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed stock in transit event row".into())
                })?;
                if events.iter().any(|seen: &TransitEvent| seen.id == event.id) {
                    return Err(SupplyError::Unavailable(
                        "duplicate stock in transit event row".into(),
                    ));
                }
                if event
                    .line_id
                    .as_ref()
                    .is_some_and(|value| !lines.iter().any(|seen: &TransitLine| seen.id == *value))
                {
                    return Err(SupplyError::Unavailable(
                        "malformed stock in transit event row".into(),
                    ));
                }
                events.push(event);
            }
            Ok(Some(TransitDetail {
                transit,
                lines,
                lots,
                events,
            }))
        })
    }

    fn act_transit<'a>(
        &'a self,
        id: &'a str,
        input: &'a TransitActInput,
        key: &'a str,
    ) -> Fut<'a, TransitActReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the transport record before continuing.".to_owned(),
                ));
            }
            let (action, body) = transit_act_body(&input, &key)?;
            let suffix = format!("/stock-transit/{}/{}", escape(&id), action);
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            transit_receipt_of(&data, &id, &input)
        })
    }
    fn get_landed_cost_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LandedCostDetail>> {
        Box::pin(async move {
            if !valid_stock_id(id) {
                return Err(SupplyError::Invalid("Use a current landed cost.".to_owned()));
            }
            let suffix = format!("/landed-costs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["LANDED_COST_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data.get("cost").filter(|value| value.is_object()).ok_or_else(|| {
                SupplyError::Unavailable("malformed landed cost detail".into())
            })?;
            let cost = landed_of(raw).ok_or_else(|| {
                SupplyError::Unavailable("malformed landed cost detail".into())
            })?;
            if cost.id != id {
                return Err(SupplyError::Unavailable("landed cost id mismatch".into()));
            }
            let mut lines = Vec::new();
            for row in data.get("lines").and_then(Value::as_array).ok_or_else(|| {
                SupplyError::Unavailable("malformed landed cost detail".into())
            })? {
                if req_text(row, "landed_cost_id").as_deref() != Some(cost.id.as_str()) {
                    return Err(SupplyError::Unavailable("malformed landed cost line".into()));
                }
                lines.push(landed_line_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed landed cost line".into())
                })?);
            }
            let mut lots = Vec::new();
            for row in data.get("lots").and_then(Value::as_array).ok_or_else(|| {
                SupplyError::Unavailable("malformed landed cost detail".into())
            })? {
                let line_id = req_text(row, "landed_cost_line_id");
                if line_id.is_none()
                    || !lines.iter().any(|seen: &LandedCostLine| Some(seen.id.as_str()) == line_id.as_deref())
                {
                    return Err(SupplyError::Unavailable("malformed landed cost lot".into()));
                }
                lots.push(landed_lot_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed landed cost lot".into())
                })?);
            }
            let mut events = Vec::new();
            for row in data.get("events").and_then(Value::as_array).ok_or_else(|| {
                SupplyError::Unavailable("malformed landed cost detail".into())
            })? {
                if req_text(row, "landed_cost_id").as_deref() != Some(cost.id.as_str()) {
                    return Err(SupplyError::Unavailable("malformed landed cost event".into()));
                }
                events.push(landed_event_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed landed cost event".into())
                })?);
            }
            Ok(Some(LandedCostDetail { cost, lines, lots, events }))
        })
    }
    fn list_landed_options<'a>(&'a self, id: &'a str) -> Fut<'a, LandedOptions> {
        Box::pin(async move {
            if !valid_stock_id(id) {
                return Err(SupplyError::Invalid(
                    "Choose a posted purchase receipt.".to_owned(),
                ));
            }
            let suffix = format!("/landed-costs/options/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let options = landed_options_of(&data)?;
            if options.fulfillment.id != id {
                return Err(SupplyError::Unavailable("fulfillment id mismatch".into()));
            }
            Ok(options)
        })
    }
    fn list_landed_for_order<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<LandedCost>> {
        Box::pin(async move {
            if !valid_stock_id(id) {
                return Err(SupplyError::Invalid("Choose a purchase order.".to_owned()));
            }
            let suffix = format!("/landed-costs/for-order/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data.as_array().ok_or_else(|| {
                SupplyError::Unavailable("malformed landed costs for order".into())
            })?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let mut items = Vec::new();
            for row in rows {
                if company.as_deref().is_some_and(|want| {
                    req_text(row, "company_id").as_deref() != Some(want)
                }) {
                    return Err(SupplyError::Unavailable("malformed landed cost row".into()));
                }
                let item = landed_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed landed cost row".into())
                })?;
                if !item.order_id.is_empty() && item.order_id != id {
                    return Err(SupplyError::Unavailable("malformed landed cost row".into()));
                }
                if items.iter().any(|seen: &LandedCost| seen.id == item.id) {
                    return Err(SupplyError::Unavailable("duplicate landed cost row".into()));
                }
                items.push(item);
            }
            Ok(items)
        })
    }
    fn create_landed_cost<'a>(
        &'a self,
        input: &'a LandedCreateInput,
        key: &'a str,
    ) -> Fut<'a, LandedReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = landed_create_body(&input, &key)?;
            let reply = self.post("/landed-costs", &body, &key)?;
            let data = data_of(&reply.body)?;
            let want_id = format!("landed-{key}");
            landed_receipt_of(&data, Some(&want_id), None)
        })
    }
    fn transition_landed_cost<'a>(
        &'a self,
        id: &'a str,
        input: &'a LandedTransitionInput,
        key: &'a str,
    ) -> Fut<'a, LandedReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the landed cost before reviewing.".to_owned(),
                ));
            }
            let body = landed_transition_body(&input, &key)?;
            let suffix = format!("/landed-costs/{}/{}", escape(&id), input.action);
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            landed_receipt_of(&data, Some(&id), Some(&input))
        })
    }
    fn list_reorder_policies<'a>(&'a self) -> Fut<'a, ReorderPage> {
        Box::pin(async move {
            let reply = self.get("/commerce/reorder-policies")?;
            let data = data_of(&reply.body)?;
            let rows = data.as_array().ok_or_else(|| {
                SupplyError::Unavailable("malformed reorder policies".into())
            })?;
            let mut items = Vec::new();
            for row in rows {
                let item = reorder_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed reorder policy row".into())
                })?;
                if items.iter().any(|seen: &ReorderPolicy| seen.id == item.id) {
                    return Err(SupplyError::Unavailable("duplicate reorder policy row".into()));
                }
                items.push(item);
            }
            Ok(ReorderPage { items })
        })
    }
    fn save_reorder_policy<'a>(
        &'a self,
        input: &'a ReorderSaveInput,
        key: &'a str,
    ) -> Fut<'a, ReorderReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = reorder_save_body(&input, &key)?;
            let reply = self.post("/commerce/reorder-policies", &body, &key)?;
            let data = data_of(&reply.body)?;
            reorder_save_receipt_of(&data, &input)
        })
    }
    fn transition_reorder_policy<'a>(
        &'a self,
        id: &'a str,
        input: &'a ReorderActionInput,
        key: &'a str,
    ) -> Fut<'a, ReorderReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the reorder policy before continuing.".to_owned(),
                ));
            }
            let body = reorder_action_body(&input, &key)?;
            let suffix = format!(
                "/commerce/reorder-policies/{}/{}",
                escape(&id),
                input.action
            );
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            reorder_action_receipt_of(&data, &id, &input)
        })
    }
    fn list_purchase_orders<'a>(&'a self) -> Fut<'a, PurchaseOrderPage> {
        Box::pin(async move {
            let reply = self.get("/commerce")?;
            let data = data_of(&reply.body)?;
            let (orders, _, _, _, currency) = commerce_overview(&data)?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let mut items = Vec::new();
            for row in &orders {
                if row.get("kind").and_then(Value::as_str) != Some("purchase") {
                    continue;
                }
                if company.as_deref().is_some_and(|want| {
                    req_text(row, "company_id").as_deref() != Some(want)
                }) {
                    return Err(SupplyError::Unavailable("malformed purchase order row".into()));
                }
                let item = purchase_order_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed purchase order row".into())
                })?;
                if items.iter().any(|seen: &PurchaseOrder| seen.id == item.id) {
                    return Err(SupplyError::Unavailable("duplicate purchase order".into()));
                }
                items.push(item);
            }
            Ok(PurchaseOrderPage { items, currency })
        })
    }
    fn get_purchase_order_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<PurchaseOrderDetail>> {
        Box::pin(async move {
            if !valid_stock_id(id) {
                return Err(SupplyError::Invalid("Use a current purchase order.".to_owned()));
            }
            let suffix = format!("/commerce/orders/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["ORDER_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(purchase_order_detail_of(&data, id)?))
        })
    }
    fn transition_purchase_order<'a>(
        &'a self,
        id: &'a str,
        input: &'a PurchaseOrderTransitionInput,
        key: &'a str,
    ) -> Fut<'a, PurchaseOrderTransitionReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the purchase order before continuing.".to_owned(),
                ));
            }
            let body = po_transition_body(&input, &key)?;
            let suffix = format!("/commerce/orders/{}/transition", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            po_transition_receipt_of(&data, &id, &input)
        })
    }
    fn save_purchase_order<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a PurchaseOrderSaveInput,
        key: &'a str,
    ) -> Fut<'a, PurchaseOrderSaveReceipt> {
        let id = id.map(str::to_owned);
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if let Some(value) = &id {
                if !valid_stock_id(value) || input.expected_version.is_none() {
                    return Err(SupplyError::Invalid(
                        "Refresh the purchase order before saving.".to_owned(),
                    ));
                }
            } else if input.expected_version.is_some() {
                return Err(SupplyError::Invalid(
                    "Refresh the purchase order before saving.".to_owned(),
                ));
            }
            let body = po_save_body(&input, &key)?;
            let want_version = match input.expected_version {
                Some(version) => version.checked_add(1).ok_or_else(|| {
                    SupplyError::Invalid(
                        "Refresh the purchase order before saving.".to_owned(),
                    )
                })?,
                None => 1,
            };
            let want_id = match &id {
                Some(value) => value.clone(),
                None => format!("order-{key}"),
            };
            let suffix = match &id {
                Some(value) => format!("/commerce/orders/{}", escape(value)),
                None => "/commerce/orders".to_owned(),
            };
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            po_save_receipt_of(&data, &want_id, want_version)
        })
    }
    fn get_receipt_source<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ReceiptSource>> {
        Box::pin(async move {
            if !valid_stock_id(id) {
                return Err(SupplyError::Invalid("Use a current purchase order.".to_owned()));
            }
            let suffix = format!("/inventory/receipts/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["ORDER_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(receipt_source_of(&data, id)?))
        })
    }
    fn receive_purchase_order<'a>(
        &'a self,
        id: &'a str,
        input: &'a ReceiptInput,
        key: &'a str,
    ) -> Fut<'a, ReceiptReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the purchase order before receiving goods.".to_owned(),
                ));
            }
            let body = receipt_body(&input, &key)?;
            let suffix = format!("/commerce/purchase-orders/{}/goods-receipts", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            receipt_receipt_of(&data, &id, &input)
        })
    }
    fn list_suppliers<'a>(&'a self) -> Fut<'a, SupplierPage> {
        Box::pin(async move {
            let reply = self.get("/commerce")?;
            let data = data_of(&reply.body)?;
            let (_, parties, _, _, _) = commerce_overview(&data)?;
            let mut items = Vec::new();
            for row in &parties {
                if row.get("kind").and_then(Value::as_str) != Some("supplier") {
                    continue;
                }
                let item = supplier_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed supplier row".into())
                })?;
                if items.iter().any(|seen: &Supplier| seen.id == item.id) {
                    return Err(SupplyError::Unavailable("duplicate supplier".into()));
                }
                items.push(item);
            }
            Ok(SupplierPage { items })
        })
    }
    fn save_supplier<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a SupplierSaveInput,
        key: &'a str,
    ) -> Fut<'a, SupplierSaveReceipt> {
        let id = id.map(str::to_owned);
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if let Some(value) = &id {
                if !valid_stock_id(value) || input.expected_version.is_none() {
                    return Err(SupplyError::Invalid(
                        "Refresh the supplier before saving.".to_owned(),
                    ));
                }
            } else if input.expected_version.is_some() {
                return Err(SupplyError::Invalid(
                    "Refresh the supplier before saving.".to_owned(),
                ));
            }
            let body = supplier_save_body(&input, &key)?;
            let want_version = match input.expected_version {
                Some(version) => version.checked_add(1).ok_or_else(|| {
                    SupplyError::Invalid("Refresh the supplier before saving.".to_owned())
                })?,
                None => 1,
            };
            let want_id = match &id {
                Some(value) => value.clone(),
                None => format!("parties-{key}"),
            };
            let suffix = match &id {
                Some(value) => format!("/commerce/parties/{}", escape(value)),
                None => "/commerce/parties".to_owned(),
            };
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            supplier_save_receipt_of(&data, &want_id, want_version)
        })
    }
    fn list_products<'a>(&'a self) -> Fut<'a, ProductPage> {
        Box::pin(async move {
            let reply = self.get("/commerce")?;
            let data = data_of(&reply.body)?;
            let (_, _, products, _, currency) = commerce_overview(&data)?;
            let mut items = Vec::new();
            for row in &products {
                let item = product_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed product row".into())
                })?;
                if items.iter().any(|seen: &Product| seen.id == item.id) {
                    return Err(SupplyError::Unavailable("duplicate product".into()));
                }
                items.push(item);
            }
            Ok(ProductPage { items, currency })
        })
    }
    fn save_product<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a ProductSaveInput,
        key: &'a str,
    ) -> Fut<'a, ProductSaveReceipt> {
        let id = id.map(str::to_owned);
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if let Some(value) = &id {
                if !valid_stock_id(value) || input.expected_version.is_none() {
                    return Err(SupplyError::Invalid(
                        "Refresh the product before saving.".to_owned(),
                    ));
                }
            } else if input.expected_version.is_some() {
                return Err(SupplyError::Invalid(
                    "Refresh the product before saving.".to_owned(),
                ));
            }
            let body = product_save_body(&input, &key)?;
            let want_version = match input.expected_version {
                Some(version) => version.checked_add(1).ok_or_else(|| {
                    SupplyError::Invalid("Refresh the product before saving.".to_owned())
                })?,
                None => 1,
            };
            let want_id = match &id {
                Some(value) => value.clone(),
                None => format!("products-{key}"),
            };
            let suffix = match &id {
                Some(value) => format!("/commerce/products/{}", escape(value)),
                None => "/commerce/products".to_owned(),
            };
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            product_save_receipt_of(&data, &want_id, want_version)
        })
    }
    fn list_warehouses<'a>(&'a self) -> Fut<'a, WarehousePage> {
        Box::pin(async move {
            let reply = self.get("/commerce")?;
            let data = data_of(&reply.body)?;
            let (_, _, _, warehouses, _) = commerce_overview(&data)?;
            let mut items = Vec::new();
            for row in &warehouses {
                let item = warehouse_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed warehouse row".into())
                })?;
                if items.iter().any(|seen: &Warehouse| seen.id == item.id) {
                    return Err(SupplyError::Unavailable("duplicate warehouse".into()));
                }
                items.push(item);
            }
            Ok(WarehousePage { items })
        })
    }
    fn save_warehouse<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a WarehouseSaveInput,
        key: &'a str,
    ) -> Fut<'a, WarehouseSaveReceipt> {
        let id = id.map(str::to_owned);
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if let Some(value) = &id {
                if !valid_stock_id(value) || input.expected_version.is_none() {
                    return Err(SupplyError::Invalid(
                        "Refresh the warehouse before saving.".to_owned(),
                    ));
                }
            } else if input.expected_version.is_some() {
                return Err(SupplyError::Invalid(
                    "Refresh the warehouse before saving.".to_owned(),
                ));
            }
            let body = warehouse_save_body(&input, &key)?;
            let want_version = match input.expected_version {
                Some(version) => version.checked_add(1).ok_or_else(|| {
                    SupplyError::Invalid("Refresh the warehouse before saving.".to_owned())
                })?,
                None => 1,
            };
            let want_id = match &id {
                Some(value) => value.clone(),
                None => format!("warehouses-{key}"),
            };
            let suffix = match &id {
                Some(value) => format!("/commerce/warehouses/{}", escape(value)),
                None => "/commerce/warehouses".to_owned(),
            };
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            warehouse_save_receipt_of(&data, &want_id, want_version)
        })
    }
    fn get_quality_workspace<'a>(&'a self) -> Fut<'a, QualityWorkspace> {
        Box::pin(async move {
            let reply = self.get("/quality")?;
            let data = data_of(&reply.body)?;
            quality_workspace_of(&data)
        })
    }
    fn get_quality_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<QualityDetail>> {
        Box::pin(async move {
            if !valid_stock_id(id) {
                return Err(SupplyError::Invalid("Use a current quality hold.".to_owned()));
            }
            let suffix = format!("/quality/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["QUALITY_HOLD_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let detail = quality_detail_of(&data)?;
            if detail.hold.id != id {
                return Err(SupplyError::Unavailable("quality hold id mismatch".into()));
            }
            Ok(Some(detail))
        })
    }
    fn create_quality_hold<'a>(
        &'a self,
        input: &'a QualityHoldCreateInput,
        key: &'a str,
    ) -> Fut<'a, QualityReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = quality_hold_body(&input, &key)?;
            let reply = self.post("/quality", &body, &key)?;
            let data = data_of(&reply.body)?;
            let want_id = format!("quality-{key}");
            quality_receipt_of(&data, None, None, QualityOp::Create(&want_id))
        })
    }
    fn inspect_quality_hold<'a>(
        &'a self,
        id: &'a str,
        input: &'a QualityInspectInput,
        key: &'a str,
    ) -> Fut<'a, QualityReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the quality hold before inspecting.".to_owned(),
                ));
            }
            let body = quality_inspect_body(&input, &key)?;
            let suffix = format!("/quality/{}/inspect", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            quality_receipt_of(
                &data,
                Some(&id),
                Some(input.expected_version),
                QualityOp::Inspect(input.result.as_deref()),
            )
        })
    }
    fn release_quality_hold<'a>(
        &'a self,
        id: &'a str,
        input: &'a QualityReleaseInput,
        key: &'a str,
    ) -> Fut<'a, QualityReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the quality hold before releasing.".to_owned(),
                ));
            }
            let body = quality_release_body(&input, &key)?;
            let suffix = format!("/quality/{}/release", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            quality_receipt_of(
                &data,
                Some(&id),
                Some(input.expected_version),
                QualityOp::Release,
            )
        })
    }
    fn cancel_quality_hold<'a>(
        &'a self,
        id: &'a str,
        input: &'a QualityCancelInput,
        key: &'a str,
    ) -> Fut<'a, QualityReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the quality hold before continuing.".to_owned(),
                ));
            }
            let body = quality_cancel_body(&input, &key)?;
            let suffix = format!("/quality/{}/cancel", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            quality_receipt_of(
                &data,
                Some(&id),
                Some(input.expected_version),
                QualityOp::Cancel(input.action.as_str()),
            )
        })
    }
    fn dispose_quality_hold<'a>(
        &'a self,
        id: &'a str,
        input: &'a QualityDispositionInput,
        key: &'a str,
    ) -> Fut<'a, QualityDispositionReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the quality hold before requesting disposal.".to_owned(),
                ));
            }
            let body = quality_disposition_body(&input, &key)?;
            let suffix = format!("/quality/{}/disposition", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            quality_disposition_receipt_of(&data, &id, input.expected_version, &key)
        })
    }
    fn list_quality_alerts<'a>(&'a self) -> Fut<'a, QualityAlertPage> {
        Box::pin(async move {
            let reply = self.get("/quality/alerts")?;
            let data = data_of(&reply.body)?;
            quality_alerts_of(&data)
        })
    }
    fn acknowledge_quality_alert<'a>(
        &'a self,
        id: &'a str,
        input: &'a QualityAlertAckInput,
        key: &'a str,
    ) -> Fut<'a, QualityAlertAckReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the quality escalation before acknowledging.".to_owned(),
                ));
            }
            let body = quality_alert_ack_body(&input, &key)?;
            let suffix = format!("/quality/{}/acknowledge", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            quality_alert_ack_receipt_of(&data, &id, input.expected_version)
        })
    }
    fn save_quality_spec<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a QualitySpecSaveInput,
        key: &'a str,
    ) -> Fut<'a, QualitySpecReceipt> {
        let id = id.map(str::to_owned);
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = quality_spec_save_body(&input, &key)?;
            let (suffix, want_id, want_version) = match &id {
                Some(spec_id) => {
                    if !valid_stock_id(spec_id) {
                        return Err(SupplyError::Invalid(
                            "Refresh the draft specification before editing.".to_owned(),
                        ));
                    }
                    let Some(expected) = input.expected_version else {
                        return Err(SupplyError::Invalid(
                            "Refresh the draft specification before editing.".to_owned(),
                        ));
                    };
                    let Some(next) = expected.checked_add(1) else {
                        return Err(SupplyError::Invalid(
                            "Refresh the draft specification before editing.".to_owned(),
                        ));
                    };
                    (
                        format!("/quality/specifications/{}", escape(spec_id)),
                        spec_id.clone(),
                        next,
                    )
                }
                None => (
                    "/quality/specifications".to_owned(),
                    format!("quality-spec-{key}"),
                    1,
                ),
            };
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            quality_spec_receipt_of(&data, &want_id, "draft", want_version)
        })
    }
    fn transition_quality_spec<'a>(
        &'a self,
        id: &'a str,
        input: &'a QualitySpecActionInput,
        key: &'a str,
    ) -> Fut<'a, QualitySpecReceipt> {
        let id = id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Refresh the draft specification before editing.".to_owned(),
                ));
            }
            let body = quality_spec_action_body(&input, &key)?;
            let suffix = format!("/quality/specifications/{}", escape(&id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            let want_status = if input.action == "activate" {
                "active"
            } else {
                "cancelled"
            };
            let want_version = input.expected_version.saturating_add(1);
            quality_spec_receipt_of(&data, &id, want_status, want_version)
        })
    }
    fn list_quality_cancellations<'a>(
        &'a self,
        id: &'a str,
        cursor: Option<&'a QualityCancellationCursor>,
    ) -> Fut<'a, Option<QualityCancellationPage>> {
        let id = id.to_owned();
        let cursor = cursor.cloned();
        Box::pin(async move {
            if !valid_stock_id(&id) {
                return Err(SupplyError::Invalid(
                    "Use a current quality hold.".to_owned(),
                ));
            }
            if let Some(want) = &cursor {
                if !quality_cancellation_cursor_ok(want) {
                    return Err(SupplyError::Invalid(
                        "Reload the cancellation history before continuing.".to_owned(),
                    ));
                }
            }
            let suffix = match &cursor {
                Some(want) => format!(
                    "/quality/{}/cancellations?before={}&head={}&revision={}",
                    escape(&id),
                    want.before,
                    want.head,
                    escape(&want.revision)
                ),
                None => format!("/quality/{}/cancellations", escape(&id)),
            };
            let Some(reply) = self.get_opt(&suffix, &["QUALITY_HOLD_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let page = quality_cancellations_of(&data, &id, cursor.as_ref())?;
            Ok(Some(page))
        })
    }
    fn get_posting_setup<'a>(&'a self) -> Fut<'a, PostingSetupView> {
        Box::pin(async move {
            let reply = self.get("/commerce/posting-setup")?;
            let data = data_of(&reply.body)?;
            let view = posting_view_of(&data)?;
            if self
                .context
                .as_ref()
                .is_some_and(|context| context.company() != view.company_id)
            {
                return Err(SupplyError::Unavailable("malformed posting setup".into()));
            }
            Ok(view)
        })
    }
    fn initialize_posting_setup<'a>(
        &'a self,
        input: &'a PostingSetupInput,
        key: &'a str,
    ) -> Fut<'a, PostingReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = posting_body(&input, &key)?;
            let reply = self.get("/commerce/posting-setup")?;
            let data = data_of(&reply.body)?;
            let live = posting_view_of(&data)?;
            let want_company = posting_company_of(
                &live,
                &input,
                self.context.as_ref().map(|context| context.company()),
            )?;
            let reply = self.post("/commerce/posting-setup", &body, &key)?;
            let data = data_of(&reply.body)?;
            posting_receipt_of(&data, &want_company)
        })
    }
    fn get_bill_policy<'a>(&'a self) -> Fut<'a, BillPolicyView> {
        Box::pin(async move {
            let reply = self.get("/supplier-bills/policy")?;
            let data = data_of(&reply.body)?;
            bill_policy_view_of(&data)
        })
    }
    fn save_bill_policy<'a>(
        &'a self,
        input: &'a BillPolicyInput,
        key: &'a str,
    ) -> Fut<'a, BillPolicyReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = bill_policy_body(&input, &key)?;
            let reply = self.post("/supplier-bills/policy", &body, &key)?;
            let data = data_of(&reply.body)?;
            bill_policy_receipt_of(&data, &input)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loss_input(decision: &str) -> TransitActInput {
        TransitActInput::DecideLoss(TransitLossDecisionInput {
            expected_version: 3,
            date: "2026-12-18".to_owned(),
            proposal_id: "proposal-1".to_owned(),
            decision: decision.to_owned(),
            expense_account_id: None,
            period_id: None,
            evidence: "Carrier confirmed the shortage.".to_owned(),
        })
    }

    #[test]
    fn http_409_maps_to_conflict_preserving_code() {
        let error = FetchError::Http {
            status: 409,
            code: Some("RFQ_LOCKED".to_owned()),
            message: "Return the award to collection first.".to_owned(),
        }
        .into_error();
        assert_eq!(
            error,
            SupplyError::Conflict {
                code: Some("RFQ_LOCKED".to_owned()),
                message: "Return the award to collection first.".to_owned(),
            }
        );
        assert!(!crate::screens::retryable(&error));
    }

    #[test]
    fn http_409_without_code_maps_to_conflict() {
        let error = FetchError::Http {
            status: 409,
            code: None,
            message: "http 409".to_owned(),
        }
        .into_error();
        assert_eq!(
            error,
            SupplyError::Conflict {
                code: None,
                message: "http 409".to_owned(),
            }
        );
    }

    #[test]
    fn http_400_and_422_stay_invalid() {
        for status in [400, 422] {
            let error = FetchError::Http {
                status,
                code: Some("BAD".to_owned()),
                message: "bad request".to_owned(),
            }
            .into_error();
            assert_eq!(error, SupplyError::Invalid("bad request".to_owned()));
        }
    }

    #[test]
    fn loss_approve_requires_journal() {
        let input = loss_input("approve");
        let with_journal =
            serde_json::json!({ "id": "transit-1", "version": 4, "journalId": "journal-1" });
        let receipt =
            transit_receipt_of(&with_journal, "transit-1", &input).expect("approve with journal");
        assert_eq!(receipt.journal_id.as_deref(), Some("journal-1"));
        let null = serde_json::json!({ "id": "transit-1", "version": 4, "journalId": null });
        assert!(transit_receipt_of(&null, "transit-1", &input).is_err());
        let absent = serde_json::json!({ "id": "transit-1", "version": 4 });
        assert!(transit_receipt_of(&absent, "transit-1", &input).is_err());
        let empty = serde_json::json!({ "id": "transit-1", "version": 4, "journalId": "" });
        assert!(transit_receipt_of(&empty, "transit-1", &input).is_err());
    }

    #[test]
    fn loss_reject_requires_absent_or_null_journal() {
        let input = loss_input("reject");
        let null = serde_json::json!({ "id": "transit-1", "version": 4, "journalId": null });
        let receipt = transit_receipt_of(&null, "transit-1", &input)
            .expect("reject with null journal");
        assert_eq!(receipt.journal_id, None);
        let absent = serde_json::json!({ "id": "transit-1", "version": 4 });
        let receipt = transit_receipt_of(&absent, "transit-1", &input)
            .expect("reject with absent journal");
        assert_eq!(receipt.journal_id, None);
        let with_journal =
            serde_json::json!({ "id": "transit-1", "version": 4, "journalId": "journal-1" });
        assert!(transit_receipt_of(&with_journal, "transit-1", &input).is_err());
    }

    #[test]
    fn transit_bodies_send_empty_attachment_sets() {
        let key = "supply-transit-test-1";
        let dispatch = TransitActInput::Dispatch(TransitDispatchInput {
            expected_version: 2,
            date: "2026-12-18".to_owned(),
            tracking_reference: "TRK-1".to_owned(),
            evidence: "Carrier seal verified.".to_owned(),
        });
        let (action, body) = transit_act_body(&dispatch, key).expect("dispatch body");
        assert_eq!(action, "dispatch");
        let sent: Value = serde_json::from_str(&body).expect("dispatch json");
        assert_eq!(sent["attachmentSetIds"], serde_json::json!([]));
        let receive = TransitActInput::Receive(TransitReceiveInput {
            expected_version: 2,
            date: "2026-12-18".to_owned(),
            evidence: "Counted at receiving bay.".to_owned(),
            lines: vec![TransitReceiveLineInput {
                line_id: "line-1".to_owned(),
                quantity: "1".to_owned(),
                allocations: vec![],
            }],
        });
        let (action, body) = transit_act_body(&receive, key).expect("receive body");
        assert_eq!(action, "receive");
        let sent: Value = serde_json::from_str(&body).expect("receive json");
        assert_eq!(sent["attachmentSetIds"], serde_json::json!([]));
        let loss = TransitActInput::Loss(TransitLossInput {
            expected_version: 2,
            date: "2026-12-18".to_owned(),
            line_id: "line-1".to_owned(),
            quantity: "1".to_owned(),
            allocations: vec![],
            evidence: "One unit missing on arrival.".to_owned(),
        });
        let (action, body) = transit_act_body(&loss, key).expect("loss body");
        assert_eq!(action, "loss");
        let sent: Value = serde_json::from_str(&body).expect("loss json");
        assert_eq!(sent["attachmentSetIds"], serde_json::json!([]));
        assert!(matches!(
            transit_act_body(&loss_input("approve"), key),
            Err(SupplyError::Invalid(_))
        ));
    }

    fn landed_create(amount: &str) -> LandedCreateInput {
        LandedCreateInput {
            fulfillment_id: "receipt-1".to_owned(),
            cost_date: "2026-12-20".to_owned(),
            description: "Freight for receipt".to_owned(),
            allocation_method: "quantity".to_owned(),
            amount: amount.to_owned(),
            credit_account_id: "acct-1".to_owned(),
        }
    }

    #[test]
    fn landed_create_body_amount_bounds() {
        let key = "supply-landed-0123456789abcdef0123456789abcdef-1";
        let ok = landed_create_body(&landed_create("12.50"), key).expect("valid amount");
        let value: Value = serde_json::from_str(&ok).expect("body json");
        assert_eq!(value["amount"], "12.50");
        assert_eq!(value["fulfillmentId"], "receipt-1");
        for amount in ["0", "0.00", "1.234", "1,000", ".5", ""] {
            assert!(landed_create_body(&landed_create(amount), key).is_err(), "{amount}");
        }
        let mut short = landed_create("10");
        short.description = "ab".to_owned();
        assert!(landed_create_body(&short, key).is_err());
        let mut method = landed_create("10");
        method.allocation_method = "weight".to_owned();
        assert!(landed_create_body(&method, key).is_err());
    }

    #[test]
    fn landed_transition_body_and_receipt_match() {
        let key = "supply-landed-0123456789abcdef0123456789abcdef-1";
        let input = LandedTransitionInput {
            action: "post".to_owned(),
            expected_version: 2,
            reason: "Reviewed freight".to_owned(),
        };
        let body = landed_transition_body(&input, key).expect("valid transition");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["expectedVersion"], 2);
        let good = serde_json::json!({ "id": "cost-1", "status": "posted", "version": 3, "journalId": "journal-1" });
        let receipt = landed_receipt_of(&good, Some("cost-1"), Some(&input)).expect("posted receipt");
        assert_eq!(receipt.journal_id.as_deref(), Some("journal-1"));
        let wrong_status = serde_json::json!({ "id": "cost-1", "status": "approved", "version": 3, "journalId": null });
        assert!(landed_receipt_of(&wrong_status, Some("cost-1"), Some(&input)).is_err());
        let approve = LandedTransitionInput {
            action: "approve".to_owned(),
            expected_version: 1,
            reason: "Checked allocation".to_owned(),
        };
        let approved = serde_json::json!({ "id": "cost-1", "status": "approved", "version": 2, "journalId": null });
        assert!(landed_receipt_of(&approved, Some("cost-1"), Some(&approve)).is_ok());
        let mut bad_reason = approve.clone();
        bad_reason.reason = "no".to_owned();
        assert!(landed_transition_body(&bad_reason, key).is_err());
    }

    #[test]
    fn landed_create_receipt_bound_to_key() {
        let key = "supply-landed-0123456789abcdef0123456789abcdef-1";
        let want_id = format!("landed-{key}");
        let good = serde_json::json!({ "id": want_id, "status": "submitted", "version": 1 });
        let receipt = landed_receipt_of(&good, Some(&want_id), None).expect("create receipt");
        assert_eq!(receipt.status, "submitted");
        assert_eq!(receipt.version, 1);
        assert_eq!(receipt.journal_id, None);
        let wrong_id = serde_json::json!({ "id": "cost-1", "status": "submitted", "version": 1 });
        assert!(landed_receipt_of(&wrong_id, Some(&want_id), None).is_err());
        let wrong_status =
            serde_json::json!({ "id": want_id, "status": "approved", "version": 1 });
        assert!(landed_receipt_of(&wrong_status, Some(&want_id), None).is_err());
        let wrong_version =
            serde_json::json!({ "id": want_id, "status": "submitted", "version": 2 });
        assert!(landed_receipt_of(&wrong_version, Some(&want_id), None).is_err());
        let with_journal = serde_json::json!({
            "id": want_id, "status": "submitted", "version": 1, "journalId": "journal-1"
        });
        assert!(landed_receipt_of(&with_journal, Some(&want_id), None).is_err());
    }

    #[test]
    fn rfq_create_receipt_bound_to_key() {
        let key = "supply-rfq-0123456789abcdef0123456789abcdef-1";
        let good = serde_json::json!({ "id": format!("rfq-{key}"), "version": 1 });
        let receipt = receipt_of(&good, key).expect("create receipt");
        assert_eq!(receipt.id, format!("rfq-{key}"));
        assert_eq!(receipt.version, 1);
        let wrong_id = serde_json::json!({ "id": "rfq-new-1", "version": 1 });
        assert!(matches!(
            receipt_of(&wrong_id, key),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong_version = serde_json::json!({ "id": format!("rfq-{key}"), "version": 2 });
        assert!(receipt_of(&wrong_version, key).is_err());
        let missing_id = serde_json::json!({ "version": 1 });
        assert!(receipt_of(&missing_id, key).is_err());
        let missing_version = serde_json::json!({ "id": format!("rfq-{key}") });
        assert!(receipt_of(&missing_version, key).is_err());
    }

    #[test]
    fn rfq_create_rejects_non_command_keys_before_transport() {
        let input = RfqCreateInput {
            title: "Restock widgets".to_owned(),
            warehouse_id: "warehouse-1".to_owned(),
            needed_date: "2026-12-31".to_owned(),
            demand_evidence: "Demand evidence".to_owned(),
            lines: vec![RfqCreateLine {
                product_id: "product-1".to_owned(),
                quantity: "2".to_owned(),
            }],
        };
        for key in [
            "".to_owned(),
            "short12".to_owned(),
            "a".repeat(181),
            "has space key".to_owned(),
            "slash/key-123".to_owned(),
            "plus+key123".to_owned(),
        ] {
            assert!(
                matches!(create_body(&input, &key), Err(SupplyError::Invalid(_))),
                "{key:?}"
            );
            let rec = PostRec::new(200, "{\"data\":{}}");
            let port = post_http(rec.clone());
            assert!(
                matches!(
                    run(port.create_rfq(&input, &key)),
                    Err(SupplyError::Invalid(_))
                ),
                "{key:?}"
            );
            assert!(rec.calls().is_empty(), "{key:?}");
        }
        for key in ["abcd1234", "ab:cd_ef.12-3"] {
            assert!(create_body(&input, key).is_ok(), "{key:?}");
        }
        assert!(create_body(&input, &"a".repeat(180)).is_ok());
    }

    fn reorder_save(expected_version: Option<i64>) -> ReorderSaveInput {
        ReorderSaveInput {
            warehouse_id: "wh-1".to_owned(),
            product_id: "prod-1".to_owned(),
            reorder_point: "25.5".to_owned(),
            reason: "Weekly demand review".to_owned(),
            expected_version,
        }
    }

    #[test]
    fn reorder_save_body_and_receipt_match() {
        let key = "supply-reorder-0123456789abcdef0123456789abcdef-1";
        let fresh = reorder_save(None);
        let body = reorder_save_body(&fresh, key).expect("valid save");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["warehouseId"], "wh-1");
        assert_eq!(value["productId"], "prod-1");
        assert_eq!(value["reorderPoint"], "25.5");
        assert!(value.get("expectedVersion").is_none());
        let receipt = serde_json::json!({ "id": "reorder-1", "status": "pending", "version": 1 });
        assert!(reorder_save_receipt_of(&receipt, &fresh).is_ok());
        let wrong_version =
            serde_json::json!({ "id": "reorder-1", "status": "pending", "version": 2 });
        assert!(reorder_save_receipt_of(&wrong_version, &fresh).is_err());
        let revise = reorder_save(Some(3));
        let body = reorder_save_body(&revise, key).expect("valid revise");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["expectedVersion"], 3);
        let receipt = serde_json::json!({ "id": "reorder-1", "status": "pending", "version": 4 });
        assert!(reorder_save_receipt_of(&receipt, &revise).is_ok());
        for point in ["0", "0.000", "1.2345", "1,000", ".5", ""] {
            let mut bad = reorder_save(None);
            bad.reorder_point = point.to_owned();
            assert!(reorder_save_body(&bad, key).is_err(), "{point}");
        }
        let mut short_reason = reorder_save(None);
        short_reason.reason = "low".to_owned();
        assert!(reorder_save_body(&short_reason, key).is_err());
        let mut zero_expected = reorder_save(Some(0));
        zero_expected.expected_version = Some(0);
        assert!(reorder_save_body(&zero_expected, key).is_err());
    }

    #[test]
    fn reorder_action_body_and_receipt_match() {
        let key = "supply-reorder-0123456789abcdef0123456789abcdef-1";
        let approve = ReorderActionInput {
            action: "approve".to_owned(),
            expected_version: 2,
            reason: "Demand confirmed".to_owned(),
        };
        let body = reorder_action_body(&approve, key).expect("valid action");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["action"], "approve");
        assert_eq!(value["expectedVersion"], 2);
        let approved = serde_json::json!({ "id": "reorder-1", "status": "approved", "version": 3 });
        assert!(reorder_action_receipt_of(&approved, "reorder-1", &approve).is_ok());
        let pending = serde_json::json!({ "id": "reorder-1", "status": "pending", "version": 3 });
        assert!(reorder_action_receipt_of(&pending, "reorder-1", &approve).is_err());
        let reject = ReorderActionInput {
            action: "reject".to_owned(),
            ..approve.clone()
        };
        for status in ["approved", "unconfigured"] {
            let data = serde_json::json!({ "id": "reorder-1", "status": status, "version": 3 });
            assert!(reorder_action_receipt_of(&data, "reorder-1", &reject).is_ok(), "{status}");
        }
        let retire = ReorderActionInput {
            action: "retire".to_owned(),
            ..approve.clone()
        };
        let retired = serde_json::json!({ "id": "reorder-1", "status": "retired", "version": 3 });
        assert!(reorder_action_receipt_of(&retired, "reorder-1", &retire).is_ok());
        let other = serde_json::json!({ "id": "reorder-2", "status": "approved", "version": 3 });
        assert!(reorder_action_receipt_of(&other, "reorder-1", &approve).is_err());
        let mut bad_reason = approve.clone();
        bad_reason.reason = "no".to_owned();
        assert!(reorder_action_body(&bad_reason, key).is_err());
        let mut bad_action = approve.clone();
        bad_action.action = "post".to_owned();
        assert!(reorder_action_body(&bad_action, key).is_err());
    }

    #[test]
    fn reorder_row_parse_text_milli_and_fail_closed() {
        let row = serde_json::json!({
            "id": "reorder-1",
            "company_id": "co-1",
            "warehouse_id": "wh-1",
            "product_id": "prod-1",
            "current_reorder_point_milli": "10000",
            "proposed_reorder_point_milli": null,
            "requested_by": "user-1",
            "approved_by": "user-2",
            "approved_at": 1768003200,
            "retired_at": null,
            "last_decision": "approved",
            "last_reviewed_by": "user-2",
            "last_review_reason": "Demand confirmed",
            "last_reviewed_at": 1768003200,
            "version": 3,
            "created_at": 1768003200,
            "updated_at": 1768089600,
            "warehouse_name": "Main",
            "branch_id": "branch-1",
            "sku": "SKU-1",
            "product_name": "Chairs",
            "unit": "pcs"
        });
        let policy = reorder_of(&row).expect("server row");
        assert_eq!(policy.current_reorder_point_milli, Some(10_000));
        assert_eq!(policy.proposed_reorder_point_milli, None);
        assert_eq!(policy.warehouse_name, "Main");
        assert_eq!(policy.sku, "SKU-1");
        assert_eq!(policy.last_decision.as_deref(), Some("approved"));
        let mut bad = row.clone();
        bad["current_reorder_point_milli"] = serde_json::json!("ten");
        assert!(reorder_of(&bad).is_none());
        let mut zero = row.clone();
        zero["proposed_reorder_point_milli"] = serde_json::json!("0");
        assert!(reorder_of(&zero).is_none());
        let mut bad_decision = row.clone();
        bad_decision["last_decision"] = serde_json::json!("posted");
        assert!(reorder_of(&bad_decision).is_none());
        let mut bad_version = row;
        bad_version["version"] = serde_json::json!(0);
        assert!(reorder_of(&bad_version).is_none());
    }

    #[test]
    fn overview_rows_filter_by_kind() {
        let order = serde_json::json!({
            "id": "order-1", "kind": "purchase", "number": "PO-1", "state": "confirmed",
            "version": 2, "party_name": "Acme", "warehouse_id": "wh-1",
            "currency": "THB", "order_date": "2026-12-01", "due_date": "2026-12-10",
            "subtotal_minor": 1000, "tax_minor": 70
        });
        assert_eq!(purchase_order_of(&order).expect("purchase row").number, "PO-1");
        let sales = serde_json::json!({
            "id": "order-2", "kind": "sales", "number": "SO-1", "state": "confirmed",
            "version": 1, "party_name": "Buyer", "warehouse_id": "wh-1",
            "currency": "THB", "order_date": "2026-12-01", "due_date": "2026-12-10",
            "subtotal_minor": 1000, "tax_minor": 70
        });
        assert!(purchase_order_of(&sales).is_none());
        let supplier = serde_json::json!({
            "id": "party-1", "kind": "supplier", "code": "SUP-1", "name": "Acme",
            "currency": "THB", "status": "active", "version": 1
        });
        assert_eq!(supplier_of(&supplier).expect("supplier row").code, "SUP-1");
        let customer = serde_json::json!({
            "id": "party-2", "kind": "customer", "code": "CUS-1", "name": "Buyer",
            "currency": "THB", "status": "active", "version": 1
        });
        assert!(supplier_of(&customer).is_none());
    }

    #[test]
    fn quality_bodies_enforce_versions_and_measurements() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        let hold = QualityHoldCreateInput {
            warehouse_id: "wh-1".to_owned(),
            product_id: "prod-1".to_owned(),
            lot_id: Some("lot-1".to_owned()),
            expected_stock_version: 2,
            expected_lot_version: None,
            due_date: "2026-12-25".to_owned(),
            reason: "Damaged packaging".to_owned(),
        };
        assert!(quality_hold_body(&hold, key).is_err());
        let mut whole = hold.clone();
        whole.lot_id = None;
        whole.expected_lot_version = Some(1);
        assert!(quality_hold_body(&whole, key).is_err());
        let inspect = QualityInspectInput {
            expected_version: 1,
            result: None,
            evidence: "Measured crate seal".to_owned(),
            measurements: vec![
                QualityMeasurementInput { metric_id: "metric-1".to_owned(), value: "2.5".to_owned() },
                QualityMeasurementInput { metric_id: "metric-1".to_owned(), value: "3".to_owned() },
            ],
        };
        assert!(quality_inspect_body(&inspect, key).is_err());
        let mut unique = inspect.clone();
        unique.measurements[1].metric_id = "metric-2".to_owned();
        unique.measurements[1].value = "abc".to_owned();
        assert!(quality_inspect_body(&unique, key).is_err());
        unique.measurements[1].value = "-1.25".to_owned();
        assert!(quality_inspect_body(&unique, key).is_ok());
        let receipt = serde_json::json!({ "id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 2 });
        let parsed = quality_receipt_of(&receipt, Some("hold-1"), Some(1), QualityOp::Inspect(None))
            .expect("inspect receipt");
        assert_eq!(parsed.result.as_deref(), Some("pass"));
        assert!(quality_receipt_of(&receipt, Some("hold-2"), Some(1), QualityOp::Inspect(None)).is_err());
        assert!(quality_receipt_of(&receipt, Some("hold-1"), Some(1), QualityOp::Inspect(Some("fail"))).is_err());
        assert!(quality_receipt_of(&receipt, Some("hold-1"), Some(2), QualityOp::Inspect(None)).is_err());
        let failed = serde_json::json!({ "id": "hold-1", "status": "held", "result": "fail", "version": 2 });
        assert!(quality_receipt_of(&failed, Some("hold-1"), Some(1), QualityOp::Inspect(Some("fail"))).is_ok());
        let no_result = serde_json::json!({ "id": "hold-1", "status": "awaiting_release", "version": 2 });
        assert!(quality_receipt_of(&no_result, Some("hold-1"), Some(1), QualityOp::Inspect(None)).is_err());
        let released = serde_json::json!({ "id": "hold-1", "status": "released", "version": 2 });
        assert!(quality_receipt_of(&released, Some("hold-1"), Some(1), QualityOp::Release).is_ok());
        assert!(quality_receipt_of(&receipt, Some("hold-1"), Some(1), QualityOp::Release).is_err());
        let cancel = serde_json::json!({
            "id": "hold-1", "holdId": "hold-1", "cancellationId": "quality-cancel-1",
            "status": "cancel_pending", "version": 2
        });
        assert!(quality_receipt_of(&cancel, Some("hold-1"), Some(1), QualityOp::Cancel("request")).is_ok());
        let other_cancel = serde_json::json!({
            "id": "hold-9", "holdId": "hold-9", "cancellationId": "quality-cancel-1",
            "status": "cancel_pending", "version": 2
        });
        assert!(quality_receipt_of(&other_cancel, Some("hold-1"), Some(1), QualityOp::Cancel("request")).is_err());
        assert!(quality_receipt_of(&cancel, Some("hold-1"), Some(1), QualityOp::Cancel("approve")).is_err());
        let created_id = format!("quality-{key}");
        let created = serde_json::json!({ "id": created_id, "status": "held", "version": 1 });
        assert!(quality_receipt_of(&created, None, None, QualityOp::Create(&created_id)).is_ok());
        let wrong_create = serde_json::json!({ "id": "hold-9", "status": "held", "version": 1 });
        assert!(quality_receipt_of(&wrong_create, None, None, QualityOp::Create(&created_id)).is_err());
    }

    #[test]
    fn posting_body_and_view_contracts() {
        let key = "supply-posting-0123456789abcdef0123456789abcdef-1";
        let mut input = PostingSetupInput {
            context_key: "a".repeat(64),
            chart_id: "chart-1".to_owned(),
            currency: "THB".to_owned(),
            reason: "Initial company setup".to_owned(),
            receivable_account_id: "a1".to_owned(),
            payable_account_id: "a2".to_owned(),
            revenue_account_id: "a3".to_owned(),
            inventory_account_id: "a4".to_owned(),
            clearing_account_id: "a5".to_owned(),
            cogs_account_id: "a6".to_owned(),
            input_tax_account_id: "a7".to_owned(),
            output_tax_account_id: "a8".to_owned(),
            cash_account_id: "a9".to_owned(),
        };
        let body = posting_body(&input, key).expect("valid posting body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["expectedVersion"], 0);
        assert_eq!(value["currency"], "THB");
        input.currency = "thb".to_owned();
        assert!(posting_body(&input, key).is_err());
        input.currency = "THB".to_owned();
        input.context_key = "A".repeat(64);
        assert!(posting_body(&input, key).is_err());
        let view = serde_json::json!({
            "companyId": "company-1", "available": false, "configured": null,
            "version": null, "canConfigure": false, "contextKey": null,
            "configuration": null, "charts": [], "accounts": [],
            "unavailableReason": "purchase-required"
        });
        let parsed = posting_view_of(&view).expect("unavailable view");
        assert!(!parsed.available);
        assert_eq!(parsed.unavailable_reason.as_deref(), Some("purchase-required"));
        let receipt = serde_json::json!({ "id": "company-1", "status": "configured", "version": 1 });
        assert!(posting_receipt_of(&receipt, "company-1").is_ok());
        let wrong = serde_json::json!({ "id": "company-1", "status": "pending", "version": 1 });
        assert!(posting_receipt_of(&wrong, "company-1").is_err());
        let other_company =
            serde_json::json!({ "id": "company-2", "status": "configured", "version": 1 });
        assert!(posting_receipt_of(&other_company, "company-1").is_err());
        let mut bad_company = view.clone();
        bad_company["companyId"] = Value::String(String::new());
        assert!(posting_view_of(&bad_company).is_err());
        bad_company["companyId"] = Value::String("company 1".to_owned());
        assert!(posting_view_of(&bad_company).is_err());
        let mut bad_key_view = view.clone();
        bad_key_view["contextKey"] = Value::String("A".repeat(64));
        assert!(posting_view_of(&bad_key_view).is_err());
        bad_key_view["contextKey"] = Value::String("g".repeat(64));
        assert!(posting_view_of(&bad_key_view).is_err());
        let available_view = serde_json::json!({
            "companyId": "company-1", "available": true, "configured": false,
            "version": 0, "canConfigure": true, "contextKey": "a".repeat(64),
            "configuration": null, "charts": [], "accounts": [],
            "unavailableReason": null
        });
        assert!(posting_view_of(&available_view).is_ok());
        let mut bad_version = available_view.clone();
        bad_version["version"] = serde_json::json!(2);
        assert!(posting_view_of(&bad_version).is_err());
        let mut bad_reason = available_view.clone();
        bad_reason["unavailableReason"] = serde_json::json!("bogus");
        assert!(posting_view_of(&bad_reason).is_err());
        let mut mixed = available_view.clone();
        mixed["configured"] = serde_json::json!(true);
        assert!(posting_view_of(&mixed).is_err());
        let mut lower_chart = available_view.clone();
        lower_chart["charts"] = serde_json::json!([{
            "id": "chart-1", "name": "Main", "baseCurrency": "thb"
        }]);
        assert!(posting_view_of(&lower_chart).is_err());
        let mut bad_unavailable = view.clone();
        bad_unavailable["charts"] = serde_json::json!([{
            "id": "chart-1", "name": "Main", "baseCurrency": "THB"
        }]);
        assert!(posting_view_of(&bad_unavailable).is_err());
        let mut wrong_reason = view.clone();
        wrong_reason["unavailableReason"] =
            serde_json::json!("sales-posting-required");
        assert!(posting_view_of(&wrong_reason).is_err());
        let mut configured_view = available_view.clone();
        configured_view["configured"] = serde_json::json!(true);
        configured_view["version"] = serde_json::json!(1);
        configured_view["canConfigure"] = serde_json::json!(false);
        configured_view["configuration"] = serde_json::json!({
            "chartId": "chart-1", "currency": "THB",
            "receivableAccountId": "a1", "payableAccountId": "a2",
            "revenueAccountId": "a3", "inventoryAccountId": "a4",
            "clearingAccountId": "a5", "cogsAccountId": "a6",
            "inputTaxAccountId": "a7", "outputTaxAccountId": "a8",
            "cashAccountId": "a9"
        });
        assert!(posting_view_of(&configured_view).is_ok());
        let mut can_configure_configured = configured_view.clone();
        can_configure_configured["canConfigure"] = serde_json::json!(true);
        assert!(posting_view_of(&can_configure_configured).is_err());
        let mut bad_config_currency = configured_view.clone();
        bad_config_currency["configuration"]["currency"] = serde_json::json!("thb");
        assert!(posting_view_of(&bad_config_currency).is_err());
        let mut bad_config_account = configured_view.clone();
        bad_config_account["configuration"]["cashAccountId"] =
            Value::String(String::new());
        assert!(posting_view_of(&bad_config_account).is_err());
        let mut extra_chart_key = available_view.clone();
        extra_chart_key["charts"] = serde_json::json!([{
            "id": "chart-1", "name": "Main", "baseCurrency": "THB", "surprise": true
        }]);
        assert!(posting_view_of(&extra_chart_key).is_err());
        let mut duplicate_chart = available_view.clone();
        duplicate_chart["charts"] = serde_json::json!([
            { "id": "chart-1", "name": "Main", "baseCurrency": "THB" },
            { "id": "chart-1", "name": "Other", "baseCurrency": "THB" }
        ]);
        assert!(posting_view_of(&duplicate_chart).is_err());
        let account_row = serde_json::json!({
            "id": "a1", "chartId": "chart-1", "code": "1001", "name": "Cash THB",
            "category": "asset", "currency": "THB", "controlKind": "bank"
        });
        let mut with_account = available_view.clone();
        with_account["accounts"] = serde_json::json!([account_row.clone()]);
        assert!(posting_view_of(&with_account).is_ok());
        let mut extra_account_key = with_account.clone();
        extra_account_key["accounts"][0]["surprise"] = serde_json::json!(true);
        assert!(posting_view_of(&extra_account_key).is_err());
        let mut duplicate_account = with_account.clone();
        duplicate_account["accounts"] =
            serde_json::json!([account_row.clone(), account_row.clone()]);
        assert!(posting_view_of(&duplicate_account).is_err());
        let mut lower_account_currency = with_account.clone();
        lower_account_currency["accounts"][0]["currency"] = serde_json::json!("thb");
        let parsed = posting_view_of(&lower_account_currency).expect("bad currency skipped");
        assert!(parsed.accounts.is_empty());
        let mut empty_account_currency = with_account.clone();
        empty_account_currency["accounts"][0]["currency"] = serde_json::json!("");
        let parsed = posting_view_of(&empty_account_currency).expect("empty currency skipped");
        assert!(parsed.accounts.is_empty());
        let mut orphan_account = with_account.clone();
        orphan_account["accounts"][0]["chartId"] = serde_json::json!("chart-9");
        let parsed = posting_view_of(&orphan_account).expect("orphan chart skipped");
        assert!(parsed.accounts.is_empty());
        let mut mixed_accounts = with_account.clone();
        mixed_accounts["charts"] = serde_json::json!([{
            "id": "chart-1", "name": "Main", "baseCurrency": "THB"
        }]);
        let mut bad_row = account_row.clone();
        bad_row["id"] = serde_json::json!("a2");
        bad_row["currency"] = serde_json::json!("");
        mixed_accounts["accounts"] = serde_json::json!([account_row.clone(), bad_row]);
        let parsed = posting_view_of(&mixed_accounts).expect("valid account kept");
        assert_eq!(parsed.accounts.len(), 1);
        assert_eq!(parsed.accounts[0].id, "a1");
        let mut many_charts = available_view.clone();
        many_charts["charts"] = Value::Array(
            (0..1001)
                .map(|index| {
                    serde_json::json!({
                        "id": format!("chart-{index}"), "name": "Main", "baseCurrency": "THB"
                    })
                })
                .collect(),
        );
        assert!(posting_view_of(&many_charts).is_err());
        let mut many_accounts = mixed_accounts.clone();
        many_accounts["accounts"] = Value::Array(
            (0..10_001)
                .map(|index| {
                    let mut row = account_row.clone();
                    row["id"] = serde_json::json!(format!("a{index}"));
                    row
                })
                .collect(),
        );
        assert!(posting_view_of(&many_accounts).is_err());
        let mut extra_config_key = configured_view.clone();
        extra_config_key["configuration"]["surprise"] = serde_json::json!(true);
        assert!(posting_view_of(&extra_config_key).is_err());
        input.context_key = "a".repeat(64);
        let live_view = PostingSetupView {
            company_id: "company-1".to_owned(),
            available: true,
            configured: Some(false),
            version: Some(0),
            can_configure: true,
            context_key: Some("a".repeat(64)),
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            unavailable_reason: None,
        };
        assert_eq!(
            posting_company_of(&live_view, &input, Some("company-1")).expect("bound company"),
            "company-1"
        );
        assert_eq!(
            posting_company_of(&live_view, &input, None).expect("bound company without context"),
            "company-1"
        );
        assert!(posting_company_of(&live_view, &input, Some("company-2")).is_err());
        let stale = PostingSetupView {
            context_key: Some("b".repeat(64)),
            ..live_view.clone()
        };
        assert!(matches!(
            posting_company_of(&stale, &input, Some("company-1")),
            Err(SupplyError::Invalid(_))
        ));
        let configured_live = PostingSetupView {
            configured: Some(true),
            version: Some(1),
            can_configure: false,
            configuration: Some(PostingConfiguration {
                chart_id: "chart-1".to_owned(),
                currency: "THB".to_owned(),
                receivable_account_id: "a1".to_owned(),
                payable_account_id: "a2".to_owned(),
                revenue_account_id: "a3".to_owned(),
                inventory_account_id: "a4".to_owned(),
                clearing_account_id: "a5".to_owned(),
                cogs_account_id: "a6".to_owned(),
                input_tax_account_id: "a7".to_owned(),
                output_tax_account_id: "a8".to_owned(),
                cash_account_id: "a9".to_owned(),
            }),
            ..live_view.clone()
        };
        assert_eq!(
            posting_company_of(&configured_live, &input, Some("company-1"))
                .expect("matching configured replay"),
            "company-1"
        );
        let mut mismatched_live = configured_live.clone();
        if let Some(configuration) = &mut mismatched_live.configuration {
            configuration.cash_account_id = "other".to_owned();
        }
        assert!(matches!(
            posting_company_of(&mismatched_live, &input, Some("company-1")),
            Err(SupplyError::Invalid(_))
        ));
        let blocked_live = PostingSetupView {
            can_configure: false,
            ..live_view.clone()
        };
        assert!(posting_company_of(&blocked_live, &input, Some("company-1")).is_err());
        let unavailable_live = PostingSetupView {
            available: false,
            ..live_view.clone()
        };
        assert!(posting_company_of(&unavailable_live, &input, Some("company-1")).is_err());
        let unavailable = PostingSetupView {
            context_key: None,
            ..live_view
        };
        assert!(posting_company_of(&unavailable, &input, None).is_err());
    }

    fn po_detail_json() -> Value {
        serde_json::json!({
            "order": {
                "id": "order-1", "kind": "purchase", "number": "PO-1", "state": "submitted",
                "version": 2, "party_id": "party-1", "party_name": "Acme Supply",
                "warehouse_id": "wh-1", "currency": "THB", "order_date": "2026-12-01",
                "due_date": "2026-12-10", "note": "Restock crates",
                "subtotal_minor": 1000, "tax_minor": 70, "discount_approval_required": 1
            },
            "lines": [{
                "id": "line-1", "order_id": "order-1", "product_id": "prod-1",
                "description": "Crates", "sku": "CRT-1", "unit": "each",
                "tracking_mode": "lot", "item_type": "stock", "quantity_milli": 10000,
                "fulfilled_milli": 0, "price_minor": 100, "tax_bps": 700,
                "subtotal_minor": 1000, "tax_minor": 70, "ordinal": 0
            }]
        })
    }

    #[test]
    fn purchase_order_detail_parse_matches_server_document() {
        let detail = purchase_order_detail_of(&po_detail_json(), "order-1").expect("purchase detail");
        assert_eq!(detail.number, "PO-1");
        assert_eq!(detail.state, "submitted");
        assert!(detail.discount_approval_required);
        assert_eq!(detail.warehouse_id.as_deref(), Some("wh-1"));
        assert_eq!(detail.lines.len(), 1);
        assert_eq!(detail.lines[0].quantity_milli, 10_000);
        assert!(purchase_order_detail_of(&po_detail_json(), "order-2").is_err());
        let mut sales = po_detail_json();
        sales["order"]["kind"] = Value::String("sales".to_owned());
        assert!(purchase_order_detail_of(&sales, "order-1").is_err());
        let mut totals = po_detail_json();
        totals["order"]["tax_minor"] = serde_json::json!(71);
        assert!(purchase_order_detail_of(&totals, "order-1").is_err());
        let mut over = po_detail_json();
        over["lines"][0]["fulfilled_milli"] = serde_json::json!(10001);
        assert!(purchase_order_detail_of(&over, "order-1").is_err());
        let mut no_warehouse = po_detail_json();
        no_warehouse["order"]["warehouse_id"] = Value::Null;
        assert!(purchase_order_detail_of(&no_warehouse, "order-1").is_err());
    }

    #[test]
    fn purchase_order_transition_body_and_receipt_match() {
        let key = "supply-po-0123456789abcdef0123456789abcdef-1";
        let approve = PurchaseOrderTransitionInput {
            action: "approve".to_owned(),
            expected_version: 2,
            reason: Some("Discount reviewed".to_owned()),
        };
        let body = po_transition_body(&approve, key).expect("approve body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["action"], "approve");
        assert_eq!(value["expectedVersion"], 2);
        assert_eq!(value["reason"], "Discount reviewed");
        assert_eq!(value.as_object().map(|object| object.len()), Some(3));
        let bare = PurchaseOrderTransitionInput {
            action: "submit".to_owned(),
            expected_version: 1,
            reason: None,
        };
        let body = po_transition_body(&bare, key).expect("submit body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert!(value.get("reason").is_none());
        let mut convert = bare.clone();
        convert.action = "convert".to_owned();
        assert!(po_transition_body(&convert, key).is_err());
        let mut long = bare.clone();
        long.reason = Some("x".repeat(1001));
        assert!(po_transition_body(&long, key).is_err());
        let mut ctrl = bare.clone();
        ctrl.reason = Some("Bad\u{7}reason".to_owned());
        assert!(matches!(
            po_transition_body(&ctrl, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut lines_ok = bare.clone();
        lines_ok.reason = Some("Line one\nLine two".to_owned());
        assert!(po_transition_body(&lines_ok, key).is_ok());
        let good = serde_json::json!({ "id": "order-1", "state": "confirmed", "version": 3, "salesId": null });
        let receipt = po_transition_receipt_of(&good, "order-1", &approve).expect("approve receipt");
        assert_eq!(receipt.state, "confirmed");
        let with_sales = serde_json::json!({ "id": "order-1", "state": "confirmed", "version": 3, "salesId": "order-x" });
        assert!(po_transition_receipt_of(&with_sales, "order-1", &approve).is_err());
        let stale = serde_json::json!({ "id": "order-1", "state": "confirmed", "version": 2, "salesId": null });
        assert!(po_transition_receipt_of(&stale, "order-1", &approve).is_err());
    }

    fn po_save_input() -> PurchaseOrderSaveInput {
        PurchaseOrderSaveInput {
            party_id: "party-1".to_owned(),
            warehouse_id: Some("warehouse-1".to_owned()),
            order_date: "2026-12-20".to_owned(),
            due_date: "2026-12-27".to_owned(),
            note: "Weekly restock".to_owned(),
            lines: vec![
                PurchaseOrderSaveLine {
                    product_id: "product-1".to_owned(),
                    quantity: "2.5".to_owned(),
                    price: "12.50".to_owned(),
                    tax_bps: 700,
                },
                PurchaseOrderSaveLine {
                    product_id: "product-2".to_owned(),
                    quantity: "1".to_owned(),
                    price: "0".to_owned(),
                    tax_bps: 0,
                },
            ],
            expected_version: None,
        }
    }

    #[test]
    fn po_save_body_and_receipt_match() {
        let key = "supply-po-0123456789abcdef0123456789abcdef-1";
        let body = po_save_body(&po_save_input(), key).expect("create body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["kind"], "purchase");
        assert_eq!(value["partyId"], "party-1");
        assert_eq!(value["warehouseId"], "warehouse-1");
        assert_eq!(value["orderDate"], "2026-12-20");
        assert_eq!(value["dueDate"], "2026-12-27");
        assert_eq!(value["note"], "Weekly restock");
        assert!(value.get("expectedVersion").is_none());
        assert!(value.get("priceListId").is_none());
        assert!(value.get("discountReason").is_none());
        assert!(value.get("requestId").is_none());
        assert!(value.get("rfqId").is_none());
        let lines = value["lines"].as_array().expect("lines");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["productId"], "product-1");
        assert_eq!(lines[0]["quantity"], "2.5");
        assert_eq!(lines[0]["price"], "12.50");
        assert_eq!(lines[0]["taxBps"], 700);
        assert_eq!(lines[0].as_object().map(|object| object.len()), Some(4));
        let mut revise = po_save_input();
        revise.warehouse_id = None;
        revise.expected_version = Some(2);
        let body = po_save_body(&revise, key).expect("revise body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["expectedVersion"], 2);
        assert!(value.get("warehouseId").is_none());
        let created = serde_json::json!({ "id": format!("order-{key}"), "version": 1 });
        let receipt = po_save_receipt_of(&created, &format!("order-{key}"), 1).expect("create receipt");
        assert_eq!(receipt.version, 1);
        let updated = serde_json::json!({ "id": "order-1", "version": 3 });
        let receipt = po_save_receipt_of(&updated, "order-1", 3).expect("revise receipt");
        assert_eq!(receipt.id, "order-1");
        let extra = serde_json::json!({ "id": "order-1", "version": 3, "state": "draft" });
        assert!(matches!(
            po_save_receipt_of(&extra, "order-1", 3),
            Err(SupplyError::Unavailable(_))
        ));
        let stale = serde_json::json!({ "id": "order-1", "version": 2 });
        assert!(po_save_receipt_of(&stale, "order-1", 3).is_err());
        let wrong = serde_json::json!({ "id": "order-9", "version": 3 });
        assert!(po_save_receipt_of(&wrong, "order-1", 3).is_err());
    }

    #[test]
    fn po_save_body_rejects_invalid_shapes_locally() {
        let key = "supply-po-0123456789abcdef0123456789abcdef-1";
        assert!(matches!(
            po_save_body(&po_save_input(), "short"),
            Err(SupplyError::Invalid(_))
        ));
        let mut dup = po_save_input();
        dup.lines[1].product_id = "product-1".to_owned();
        assert!(matches!(
            po_save_body(&dup, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut zero_qty = po_save_input();
        zero_qty.lines[0].quantity = "0".to_owned();
        assert!(matches!(
            po_save_body(&zero_qty, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut long_qty = po_save_input();
        long_qty.lines[0].quantity = "1.2345".to_owned();
        assert!(matches!(
            po_save_body(&long_qty, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad_price = po_save_input();
        bad_price.lines[0].price = "12.345".to_owned();
        assert!(matches!(
            po_save_body(&bad_price, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad_tax = po_save_input();
        bad_tax.lines[0].tax_bps = 10001;
        assert!(matches!(
            po_save_body(&bad_tax, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut early_due = po_save_input();
        early_due.due_date = "2026-12-19".to_owned();
        assert!(matches!(
            po_save_body(&early_due, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut empty_warehouse = po_save_input();
        empty_warehouse.warehouse_id = Some(String::new());
        assert!(matches!(
            po_save_body(&empty_warehouse, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut empty_party = po_save_input();
        empty_party.party_id = String::new();
        assert!(matches!(
            po_save_body(&empty_party, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut no_lines = po_save_input();
        no_lines.lines = Vec::new();
        assert!(matches!(
            po_save_body(&no_lines, key),
            Err(SupplyError::Invalid(_))
        ));
    }

    #[test]
    fn http_save_purchase_order_create_update_and_errors() {
        let key = "supply-po-0123456789abcdef0123456789abcdef-1";
        let create_body = format!("{{\"data\":{{\"id\":\"order-{key}\",\"version\":1}}}}");
        let rec = PostRec::new(200, &create_body);
        let port = post_http(rec.clone());
        let receipt = run(port.save_purchase_order(None, &po_save_input(), key)).expect("create order");
        assert_eq!(receipt.id, format!("order-{key}"));
        assert_eq!(receipt.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/commerce/orders"), "{}", calls[0].1);
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == key));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["kind"], "purchase");
        assert_eq!(sent["partyId"], "party-1");
        assert!(sent.get("expectedVersion").is_none());
        let mut revise = po_save_input();
        revise.expected_version = Some(2);
        revise.note = "Revised restock".to_owned();
        let rec = PostRec::new(200, "{\"data\":{\"id\":\"order-1\",\"version\":3}}");
        let port = post_http(rec.clone());
        let receipt = run(port.save_purchase_order(Some("order-1"), &revise, key)).expect("revise order");
        assert_eq!(receipt.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/commerce/orders/order-1"), "{}", calls[0].1);
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["note"], "Revised restock");
        let idle = PostRec::new(200, "{}");
        let port = post_http(idle.clone());
        let mut versioned_create = po_save_input();
        versioned_create.expected_version = Some(1);
        assert!(matches!(
            run(port.save_purchase_order(None, &versioned_create, key)),
            Err(SupplyError::Invalid(_))
        ));
        assert!(matches!(
            run(port.save_purchase_order(Some("order-1"), &po_save_input(), key)),
            Err(SupplyError::Invalid(_))
        ));
        let mut dup = po_save_input();
        dup.lines[1].product_id = "product-1".to_owned();
        assert!(matches!(
            run(port.save_purchase_order(None, &dup, key)),
            Err(SupplyError::Invalid(_))
        ));
        assert!(idle.calls().is_empty());
        let denied = PostRec::new(
            403,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}",
        );
        assert_eq!(
            run(post_http(denied).save_purchase_order(None, &po_save_input(), key)),
            Err(SupplyError::Forbidden)
        );
        let conflict = PostRec::new(
            409,
            "{\"error\":{\"code\":\"ORDER_AMOUNT_INVALID\",\"message\":\"Order total must be positive.\"}}",
        );
        assert!(matches!(
            run(post_http(conflict).save_purchase_order(None, &po_save_input(), key)),
            Err(SupplyError::Conflict { code: Some(code), .. }) if code == "ORDER_AMOUNT_INVALID"
        ));
        let down = PostRec::down("connection refused");
        assert!(matches!(
            run(post_http(down).save_purchase_order(None, &po_save_input(), key)),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong_receipt = PostRec::new(
            200,
            "{\"data\":{\"id\":\"order-9\",\"version\":1}}",
        );
        assert!(matches!(
            run(post_http(wrong_receipt).save_purchase_order(None, &po_save_input(), key)),
            Err(SupplyError::Unavailable(_))
        ));
    }

    fn quality_disposition_input() -> QualityDispositionInput {
        QualityDispositionInput {
            expected_version: 2,
            disposition_date: "2026-12-20".to_owned(),
            quantity: "2.5".to_owned(),
            reason: "Scrap damaged stock".to_owned(),
        }
    }

    #[test]
    fn quality_disposition_body_and_receipt_match() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        let body = quality_disposition_body(&quality_disposition_input(), key)
            .expect("disposition body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value.as_object().map(|object| object.len()), Some(5));
        assert_eq!(value["expectedVersion"], 2);
        assert_eq!(
            value["attachmentSetIds"],
            serde_json::json!(Vec::<String>::new())
        );
        assert_eq!(value["dispositionDate"], "2026-12-20");
        assert_eq!(value["quantity"], "2.5");
        assert_eq!(value["reason"], "Scrap damaged stock");
        let receipt = serde_json::json!({
            "id": "hold-1",
            "status": "disposition_pending",
            "version": 3,
            "countId": format!("quality-scrap-{key}"),
        });
        let parsed = quality_disposition_receipt_of(&receipt, "hold-1", 2, key).expect("receipt");
        assert_eq!(parsed.id, "hold-1");
        assert_eq!(parsed.status, "disposition_pending");
        assert_eq!(parsed.version, 3);
        assert_eq!(parsed.count_id, format!("quality-scrap-{key}"));
        let mut extra = receipt.clone();
        extra["extra"] = serde_json::json!(1);
        assert!(matches!(
            quality_disposition_receipt_of(&extra, "hold-1", 2, key),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong = serde_json::json!({
            "id": "hold-9",
            "status": "disposition_pending",
            "version": 3,
            "countId": format!("quality-scrap-{key}"),
        });
        assert!(matches!(
            quality_disposition_receipt_of(&wrong, "hold-1", 2, key),
            Err(SupplyError::Unavailable(_))
        ));
        let no_count = serde_json::json!({
            "id": "hold-1",
            "status": "disposition_pending",
            "version": 3,
            "countId": "",
        });
        assert!(matches!(
            quality_disposition_receipt_of(&no_count, "hold-1", 2, key),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong_status = serde_json::json!({
            "id": "hold-1",
            "status": "held",
            "version": 3,
            "countId": format!("quality-scrap-{key}"),
        });
        assert!(matches!(
            quality_disposition_receipt_of(&wrong_status, "hold-1", 2, key),
            Err(SupplyError::Unavailable(_))
        ));
        let mut wrong_count = receipt.clone();
        wrong_count["countId"] = serde_json::json!("count-1");
        assert!(matches!(
            quality_disposition_receipt_of(&wrong_count, "hold-1", 2, key),
            Err(SupplyError::Unavailable(_))
        ));
        assert!(matches!(
            quality_disposition_receipt_of(&receipt, "hold-1", 3, key),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn quality_disposition_body_rejects_invalid_shapes_locally() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        assert!(matches!(
            quality_disposition_body(&quality_disposition_input(), "short"),
            Err(SupplyError::Invalid(_))
        ));
        let mut stale = quality_disposition_input();
        stale.expected_version = 0;
        assert!(matches!(
            quality_disposition_body(&stale, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad_date = quality_disposition_input();
        bad_date.disposition_date = "2026-02-30".to_owned();
        assert!(matches!(
            quality_disposition_body(&bad_date, key),
            Err(SupplyError::Invalid(_))
        ));
        for quantity in ["0", "0.000", "1.2345", "1234567890123", "-1", "1,5", ""] {
            let mut bad = quality_disposition_input();
            bad.quantity = quantity.to_owned();
            assert!(matches!(
                quality_disposition_body(&bad, key),
                Err(SupplyError::Invalid(_))
            ));
        }
        let mut short_reason = quality_disposition_input();
        short_reason.reason = "Nope".to_owned();
        assert!(matches!(
            quality_disposition_body(&short_reason, key),
            Err(SupplyError::Invalid(_))
        ));
    }

    #[test]
    fn http_dispose_quality_hold_shape_receipt_and_errors() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        let body = "{\"data\":{\"id\":\"hold-1\",\"status\":\"disposition_pending\",\"version\":3,\"countId\":\"quality-scrap-supply-quality-0123456789abcdef0123456789abcdef-1\"}}";
        let rec = PostRec::new(200, body);
        let port = post_http(rec.clone());
        let receipt = run(
            port.dispose_quality_hold("hold-1", &quality_disposition_input(), key),
        )
        .expect("disposition");
        assert_eq!(receipt.id, "hold-1");
        assert_eq!(receipt.status, "disposition_pending");
        assert_eq!(receipt.version, 3);
        assert_eq!(receipt.count_id, "quality-scrap-supply-quality-0123456789abcdef0123456789abcdef-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0].1.ends_with("/quality/hold-1/disposition"),
            "{}",
            calls[0].1
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == key));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["quantity"], "2.5");
        assert_eq!(sent["dispositionDate"], "2026-12-20");
        let idle = PostRec::new(200, "{}");
        let port = post_http(idle.clone());
        assert!(matches!(
            run(port.dispose_quality_hold("bad id", &quality_disposition_input(), key)),
            Err(SupplyError::Invalid(_))
        ));
        let mut zero_qty = quality_disposition_input();
        zero_qty.quantity = "0".to_owned();
        assert!(matches!(
            run(port.dispose_quality_hold("hold-1", &zero_qty, key)),
            Err(SupplyError::Invalid(_))
        ));
        assert!(idle.calls().is_empty());
        let denied = PostRec::new(
            403,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}",
        );
        assert_eq!(
            run(post_http(denied).dispose_quality_hold(
                "hold-1",
                &quality_disposition_input(),
                key
            )),
            Err(SupplyError::Forbidden)
        );
        let conflict = PostRec::new(
            409,
            "{\"error\":{\"code\":\"QUALITY_DISPOSITION_REQUIRED\",\"message\":\"Review the hold.\"}}",
        );
        assert!(matches!(
            run(post_http(conflict).dispose_quality_hold(
                "hold-1",
                &quality_disposition_input(),
                key
            )),
            Err(SupplyError::Conflict { code: Some(code), .. }) if code == "QUALITY_DISPOSITION_REQUIRED"
        ));
        let down = PostRec::down("connection refused");
        assert!(matches!(
            run(post_http(down).dispose_quality_hold(
                "hold-1",
                &quality_disposition_input(),
                key
            )),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong_receipt = PostRec::new(
            200,
            "{\"data\":{\"id\":\"hold-9\",\"status\":\"disposition_pending\",\"version\":3,\"countId\":\"quality-scrap-supply-quality-0123456789abcdef0123456789abcdef-1\"}}",
        );
        assert!(matches!(
            run(post_http(wrong_receipt).dispose_quality_hold(
                "hold-1",
                &quality_disposition_input(),
                key
            )),
            Err(SupplyError::Unavailable(_))
        ));
    }

    fn quality_alert_ack_input() -> QualityAlertAckInput {
        QualityAlertAckInput {
            expected_version: 2,
            reason: "Taking responsibility".to_owned(),
        }
    }

    fn quality_alert_row_json(id: &str, due_date: &str, phase: &str) -> Value {
        serde_json::json!({
            "id": id,
            "hold_id": "hold-1",
            "phase": phase,
            "source_version": 2,
            "hold_version": 4,
            "due_date": due_date,
            "detected_at": 1766000000000_i64,
            "version": 2,
            "acknowledged_by": Value::Null,
            "acknowledged_at": Value::Null,
            "reason": Value::Null,
            "company_id": "co-1",
            "branch_id": "bkk",
            "status": "held",
            "product_name": "Widget",
            "warehouse_name": "Main",
            "can_ack": 1,
            "recipients": 2
        })
    }

    #[test]
    fn quality_alert_ack_body_and_receipt_match() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        let body = quality_alert_ack_body(&quality_alert_ack_input(), key)
            .expect("acknowledge body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value.as_object().map(|object| object.len()), Some(2));
        assert_eq!(value["expectedVersion"], 2);
        assert_eq!(value["reason"], "Taking responsibility");
        let receipt = serde_json::json!({
            "id": "alert-1",
            "version": 3,
            "acknowledgedBy": "user-1"
        });
        let parsed =
            quality_alert_ack_receipt_of(&receipt, "alert-1", 2).expect("ack receipt");
        assert_eq!(parsed.id, "alert-1");
        assert_eq!(parsed.version, 3);
        assert_eq!(parsed.acknowledged_by, "user-1");
        let mut extra = receipt.clone();
        extra["extra"] = serde_json::json!(1);
        assert!(matches!(
            quality_alert_ack_receipt_of(&extra, "alert-1", 2),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong_id = serde_json::json!({
            "id": "alert-9",
            "version": 3,
            "acknowledgedBy": "user-1"
        });
        assert!(matches!(
            quality_alert_ack_receipt_of(&wrong_id, "alert-1", 2),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong_version = serde_json::json!({
            "id": "alert-1",
            "version": 2,
            "acknowledgedBy": "user-1"
        });
        assert!(matches!(
            quality_alert_ack_receipt_of(&wrong_version, "alert-1", 2),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn quality_alert_ack_body_rejects_invalid_shapes_locally() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        assert!(matches!(
            quality_alert_ack_body(&quality_alert_ack_input(), "short"),
            Err(SupplyError::Invalid(_))
        ));
        let mut stale = quality_alert_ack_input();
        stale.expected_version = 0;
        assert!(matches!(
            quality_alert_ack_body(&stale, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut short_reason = quality_alert_ack_input();
        short_reason.reason = "No".to_owned();
        assert!(matches!(
            quality_alert_ack_body(&short_reason, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut long_reason = quality_alert_ack_input();
        long_reason.reason = "x".repeat(2001);
        assert!(matches!(
            quality_alert_ack_body(&long_reason, key),
            Err(SupplyError::Invalid(_))
        ));
    }

    #[test]
    fn http_list_quality_alerts_parse_url_and_errors() {
        let first = quality_alert_row_json("alert-1", "2026-12-18", "overdue");
        let second = quality_alert_row_json("alert-2", "2026-12-19", "due_soon");
        let body = serde_json::json!({ "data": { "items": [first.clone(), second.clone()] } })
            .to_string();
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let page = run(port.list_quality_alerts()).expect("alerts");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "alert-1");
        assert_eq!(page.items[0].phase, "overdue");
        assert_eq!(page.items[0].due_date, "2026-12-18");
        assert_eq!(page.items[0].version, 2);
        assert!(page.items[0].can_ack);
        assert_eq!(page.items[0].acknowledged_by, None);
        assert_eq!(page.items[1].id, "alert-2");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/quality/alerts"), "{}", calls[0].1);
        let denied = Rec::new(
            403,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}",
        );
        assert_eq!(
            run(http(denied).list_quality_alerts()),
            Err(SupplyError::Forbidden)
        );
        let mut bad = first.clone();
        bad["can_ack"] = serde_json::json!(2);
        let malformed = Rec::new(
            200,
            &serde_json::json!({ "data": { "items": [bad] } }).to_string(),
        );
        assert!(matches!(
            run(http(malformed).list_quality_alerts()),
            Err(SupplyError::Unavailable(_))
        ));
        let changed = Rec::new(
            200,
            &serde_json::json!({ "data": { "items": [second, first] } }).to_string(),
        );
        assert!(matches!(
            run(http(changed).list_quality_alerts()),
            Err(SupplyError::Conflict { .. })
        ));
    }

    #[test]
    fn http_acknowledge_quality_alert_shape_receipt_and_errors() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        let body =
            "{\"data\":{\"id\":\"alert-1\",\"version\":3,\"acknowledgedBy\":\"user-1\"}}";
        let rec = PostRec::new(200, body);
        let port = post_http(rec.clone());
        let receipt = run(
            port.acknowledge_quality_alert("alert-1", &quality_alert_ack_input(), key),
        )
        .expect("acknowledge");
        assert_eq!(receipt.id, "alert-1");
        assert_eq!(receipt.version, 3);
        assert_eq!(receipt.acknowledged_by, "user-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0].1.ends_with("/quality/alert-1/acknowledge"),
            "{}",
            calls[0].1
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == key));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["reason"], "Taking responsibility");
        let idle = PostRec::new(200, "{}");
        let port = post_http(idle.clone());
        assert!(matches!(
            run(port.acknowledge_quality_alert("bad id", &quality_alert_ack_input(), key)),
            Err(SupplyError::Invalid(_))
        ));
        let mut short_reason = quality_alert_ack_input();
        short_reason.reason = "No".to_owned();
        assert!(matches!(
            run(port.acknowledge_quality_alert("alert-1", &short_reason, key)),
            Err(SupplyError::Invalid(_))
        ));
        assert!(idle.calls().is_empty());
        let denied = PostRec::new(
            403,
            "{\"error\":{\"code\":\"QUALITY_ALERT_PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}",
        );
        assert_eq!(
            run(post_http(denied).acknowledge_quality_alert(
                "alert-1",
                &quality_alert_ack_input(),
                key
            )),
            Err(SupplyError::Forbidden)
        );
        let wrong_receipt = PostRec::new(
            200,
            "{\"data\":{\"id\":\"alert-1\",\"version\":2,\"acknowledgedBy\":\"user-1\"}}",
        );
        assert!(matches!(
            run(post_http(wrong_receipt).acknowledge_quality_alert(
                "alert-1",
                &quality_alert_ack_input(),
                key
            )),
            Err(SupplyError::Unavailable(_))
        ));
    }

    fn quality_spec_save_input() -> QualitySpecSaveInput {
        QualitySpecSaveInput {
            product_id: "prod-1".to_owned(),
            name: "Storage limits".to_owned(),
            expected_version: None,
            metrics: vec![
                QualitySpecMetricInput {
                    code: "temp".to_owned(),
                    label: "Temperature".to_owned(),
                    unit: "C".to_owned(),
                    minimum: Some("2".to_owned()),
                    maximum: Some("8".to_owned()),
                },
                QualitySpecMetricInput {
                    code: "weight".to_owned(),
                    label: "Net weight".to_owned(),
                    unit: "kg".to_owned(),
                    minimum: Some("9.9".to_owned()),
                    maximum: None,
                },
            ],
        }
    }

    fn quality_spec_action_input() -> QualitySpecActionInput {
        QualitySpecActionInput {
            expected_version: 2,
            action: "activate".to_owned(),
            reason: "Limits reviewed against the control plan".to_owned(),
        }
    }

    #[test]
    fn quality_spec_save_body_and_receipt_match() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        let body = quality_spec_save_body(&quality_spec_save_input(), key)
            .expect("spec save body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value.as_object().map(|object| object.len()), Some(3));
        assert_eq!(value["productId"], "prod-1");
        assert_eq!(value["name"], "Storage limits");
        assert_eq!(value["metrics"].as_array().map(Vec::len), Some(2));
        assert_eq!(value["metrics"][0]["code"], "temp");
        assert_eq!(value["metrics"][0]["minimum"], "2");
        assert_eq!(value["metrics"][0]["maximum"], "8");
        assert_eq!(value["metrics"][1]["minimum"], "9.9");
        assert_eq!(value["metrics"][1]["maximum"], "");
        let want_id = format!("quality-spec-{key}");
        let receipt = serde_json::json!({
            "id": want_id,
            "status": "draft",
            "version": 1
        });
        let parsed = quality_spec_receipt_of(&receipt, &want_id, "draft", 1)
            .expect("spec receipt");
        assert_eq!(parsed.id, want_id);
        assert_eq!(parsed.status, "draft");
        assert_eq!(parsed.version, 1);
        let mut extra = receipt.clone();
        extra["extra"] = serde_json::json!(1);
        assert!(matches!(
            quality_spec_receipt_of(&extra, &want_id, "draft", 1),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong = serde_json::json!({
            "id": want_id,
            "status": "active",
            "version": 1
        });
        assert!(matches!(
            quality_spec_receipt_of(&wrong, &want_id, "draft", 1),
            Err(SupplyError::Unavailable(_))
        ));
        let mut revise = quality_spec_save_input();
        revise.expected_version = Some(3);
        let body = quality_spec_save_body(&revise, key).expect("revise body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["expectedVersion"], 3);
        let action_body = quality_spec_action_body(&quality_spec_action_input(), key)
            .expect("spec action body");
        let value: Value = serde_json::from_str(&action_body).expect("body json");
        assert_eq!(value.as_object().map(|object| object.len()), Some(3));
        assert_eq!(value["expectedVersion"], 2);
        assert_eq!(value["action"], "activate");
        let receipt = serde_json::json!({
            "id": "spec-1",
            "status": "active",
            "version": 3
        });
        let parsed = quality_spec_receipt_of(&receipt, "spec-1", "active", 3)
            .expect("action receipt");
        assert_eq!(parsed.status, "active");
        assert_eq!(parsed.version, 3);
    }

    #[test]
    fn quality_spec_bodies_reject_invalid_locally() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        let good = quality_spec_save_input();
        assert!(matches!(
            quality_spec_save_body(&good, "short"),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.product_id = "bad id".to_owned();
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.name = "No".to_owned();
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.metrics.clear();
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.metrics[1].code = "TEMP".to_owned();
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.metrics[0].code = "bad code!".to_owned();
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.metrics[0].minimum = Some("9".to_owned());
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.metrics[0].minimum = None;
        bad.metrics[0].maximum = None;
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.metrics[0].minimum = Some("hot".to_owned());
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.metrics[0].label = "T".to_owned();
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = good.clone();
        bad.expected_version = Some(0);
        assert!(matches!(
            quality_spec_save_body(&bad, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad_action = quality_spec_action_input();
        bad_action.action = "publish".to_owned();
        assert!(matches!(
            quality_spec_action_body(&bad_action, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad_action = quality_spec_action_input();
        bad_action.reason = "No".to_owned();
        assert!(matches!(
            quality_spec_action_body(&bad_action, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad_action = quality_spec_action_input();
        bad_action.expected_version = 0;
        assert!(matches!(
            quality_spec_action_body(&bad_action, key),
            Err(SupplyError::Invalid(_))
        ));
    }

    #[test]
    fn http_save_quality_spec_shape_receipt_and_errors() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        let want_id = format!("quality-spec-{key}");
        let body = format!(
            "{{\"data\":{{\"id\":\"{want_id}\",\"status\":\"draft\",\"version\":1}}}}"
        );
        let rec = PostRec::new(200, &body);
        let port = post_http(rec.clone());
        let receipt = run(port.save_quality_spec(None, &quality_spec_save_input(), key))
            .expect("save spec");
        assert_eq!(receipt.id, want_id);
        assert_eq!(receipt.status, "draft");
        assert_eq!(receipt.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/quality/specifications"), "{}", calls[0].1);
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == key));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["productId"], "prod-1");
        assert_eq!(sent["metrics"][1]["maximum"], "");
        let idle = PostRec::new(200, "{}");
        let port = post_http(idle.clone());
        let mut no_version = quality_spec_save_input();
        assert!(matches!(
            run(port.save_quality_spec(Some("spec-1"), &no_version, key)),
            Err(SupplyError::Invalid(_))
        ));
        no_version.expected_version = Some(0);
        assert!(matches!(
            run(port.save_quality_spec(Some("spec-1"), &no_version, key)),
            Err(SupplyError::Invalid(_))
        ));
        assert!(matches!(
            run(port.save_quality_spec(Some("bad id"), &quality_spec_save_input(), key)),
            Err(SupplyError::Invalid(_))
        ));
        no_version.expected_version = Some(2);
        no_version.metrics[0].code = "bad code!".to_owned();
        assert!(matches!(
            run(port.save_quality_spec(Some("spec-1"), &no_version, key)),
            Err(SupplyError::Invalid(_))
        ));
        assert!(idle.calls().is_empty());
        let denied = PostRec::new(
            403,
            "{\"error\":{\"code\":\"QUALITY_SPEC_PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}",
        );
        assert_eq!(
            run(post_http(denied).save_quality_spec(None, &quality_spec_save_input(), key)),
            Err(SupplyError::Forbidden)
        );
        let conflict = PostRec::new(
            409,
            "{\"error\":{\"code\":\"QUALITY_SPEC_CHANGED\",\"message\":\"Changed.\"}}",
        );
        let mut revise = quality_spec_save_input();
        revise.expected_version = Some(2);
        assert!(matches!(
            run(post_http(conflict).save_quality_spec(Some("spec-1"), &revise, key)),
            Err(SupplyError::Conflict { code: Some(code), .. }) if code == "QUALITY_SPEC_CHANGED"
        ));
        let wrong_receipt = PostRec::new(
            200,
            "{\"data\":{\"id\":\"spec-1\",\"status\":\"draft\",\"version\":2}}",
        );
        let mut revise = quality_spec_save_input();
        revise.expected_version = Some(2);
        assert!(matches!(
            run(post_http(wrong_receipt).save_quality_spec(Some("spec-1"), &revise, key)),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn http_transition_quality_spec_shape_receipt_and_errors() {
        let key = "supply-quality-0123456789abcdef0123456789abcdef-1";
        let body = "{\"data\":{\"id\":\"spec-1\",\"status\":\"active\",\"version\":3}}";
        let rec = PostRec::new(200, body);
        let port = post_http(rec.clone());
        let receipt = run(
            port.transition_quality_spec("spec-1", &quality_spec_action_input(), key),
        )
        .expect("transition spec");
        assert_eq!(receipt.id, "spec-1");
        assert_eq!(receipt.status, "active");
        assert_eq!(receipt.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/quality/specifications/spec-1"), "{}", calls[0].1);
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == key));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "activate");
        assert_eq!(sent["expectedVersion"], 2);
        let idle = PostRec::new(200, "{}");
        let port = post_http(idle.clone());
        assert!(matches!(
            run(port.transition_quality_spec("bad id", &quality_spec_action_input(), key)),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad = quality_spec_action_input();
        bad.reason = "No".to_owned();
        assert!(matches!(
            run(port.transition_quality_spec("spec-1", &bad, key)),
            Err(SupplyError::Invalid(_))
        ));
        assert!(idle.calls().is_empty());
        let denied = PostRec::new(
            403,
            "{\"error\":{\"code\":\"INDEPENDENT_SPEC_APPROVAL_REQUIRED\",\"message\":\"Another manager must activate.\"}}",
        );
        assert_eq!(
            run(post_http(denied).transition_quality_spec(
                "spec-1",
                &quality_spec_action_input(),
                key
            )),
            Err(SupplyError::Forbidden)
        );
        let locked = PostRec::new(
            409,
            "{\"error\":{\"code\":\"QUALITY_SPEC_LOCKED\",\"message\":\"Locked.\"}}",
        );
        assert!(matches!(
            run(post_http(locked).transition_quality_spec(
                "spec-1",
                &quality_spec_action_input(),
                key
            )),
            Err(SupplyError::Conflict { code: Some(code), .. }) if code == "QUALITY_SPEC_LOCKED"
        ));
        let wrong_receipt = PostRec::new(
            200,
            "{\"data\":{\"id\":\"spec-1\",\"status\":\"cancelled\",\"version\":3}}",
        );
        assert!(matches!(
            run(post_http(wrong_receipt).transition_quality_spec(
                "spec-1",
                &quality_spec_action_input(),
                key
            )),
            Err(SupplyError::Unavailable(_))
        ));
    }

    fn quality_cancellation_row_json(id: &str, version: i64, action: &str) -> Value {
        serde_json::json!({
            "id": id,
            "holdId": "hold-1",
            "version": version,
            "action": action,
            "reason": "Duplicate hold placed in error",
            "actorId": "user-1",
            "createdAt": 1766000000000_i64
        })
    }

    fn quality_cancellation_page_json(
        items: Vec<Value>,
        next_before: Value,
        head_version: i64,
        revision: &str,
    ) -> String {
        serde_json::json!({
            "data": {
                "items": items,
                "nextBefore": next_before,
                "headVersion": head_version,
                "historyRevision": revision
            }
        })
        .to_string()
    }

    #[test]
    fn http_list_quality_cancellations_parse_cursor_and_errors() {
        let revision = format!("qch1:{}", "a".repeat(64));
        let first = quality_cancellation_row_json("cancel-3", 3, "approve");
        let second = quality_cancellation_row_json("cancel-2", 2, "request");
        let body = quality_cancellation_page_json(
            vec![first.clone(), second.clone()],
            serde_json::json!(2),
            5,
            &revision,
        );
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let page = run(port.list_quality_cancellations("hold-1", None))
            .expect("history page")
            .expect("found page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "cancel-3");
        assert_eq!(page.items[0].action, "approve");
        assert_eq!(page.items[1].version, 2);
        assert_eq!(page.next_before, Some(2));
        assert_eq!(page.head_version, 5);
        assert_eq!(page.history_revision, revision);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0]
            .1
            .ends_with("/quality/hold-1/cancellations"), "{}", calls[0].1);
        let cursor = QualityCancellationCursor {
            before: 2,
            head: 5,
            revision: revision.clone(),
        };
        let third = quality_cancellation_row_json("cancel-1", 1, "reject");
        let body = quality_cancellation_page_json(
            vec![third],
            Value::Null,
            5,
            &revision,
        );
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let page = run(port.list_quality_cancellations("hold-1", Some(&cursor)))
            .expect("continuation page")
            .expect("found page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "cancel-1");
        assert_eq!(page.next_before, None);
        let calls = rec.calls();
        assert!(calls[0].1.contains(&format!(
            "/quality/hold-1/cancellations?before=2&head=5&revision=qch1%3A{}",
            "a".repeat(64)
        )), "{}", calls[0].1);
        let not_found = Rec::new(
            404,
            "{\"error\":{\"code\":\"QUALITY_HOLD_NOT_FOUND\",\"message\":\"Missing.\"}}",
        );
        assert_eq!(
            run(http(not_found).list_quality_cancellations("hold-1", None)),
            Ok(None)
        );
        let generic = Rec::new(
            404,
            "{\"error\":{\"code\":\"SOMEWHERE_ELSE\",\"message\":\"Missing.\"}}",
        );
        assert_eq!(
            run(http(generic).list_quality_cancellations("hold-1", None)),
            Err(SupplyError::NotFound)
        );
        let denied = Rec::new(
            403,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}",
        );
        assert_eq!(
            run(http(denied).list_quality_cancellations("hold-1", None)),
            Err(SupplyError::Forbidden)
        );
        let changed = Rec::new(
            409,
            "{\"error\":{\"code\":\"QUALITY_HISTORY_CHANGED\",\"message\":\"Changed.\"}}",
        );
        assert!(matches!(
            run(http(changed).list_quality_cancellations("hold-1", Some(&cursor))),
            Err(SupplyError::Conflict { code: Some(code), .. }) if code == "QUALITY_HISTORY_CHANGED"
        ));
        let idle = Rec::new(200, "{}");
        assert!(matches!(
            run(http(idle.clone()).list_quality_cancellations("bad id", None)),
            Err(SupplyError::Invalid(_))
        ));
        let bad_cursor = QualityCancellationCursor {
            before: 2,
            head: 5,
            revision: "qch1:not-hex".to_owned(),
        };
        assert!(matches!(
            run(http(idle.clone()).list_quality_cancellations("hold-1", Some(&bad_cursor))),
            Err(SupplyError::Invalid(_))
        ));
        assert!(idle.calls().is_empty());
        let ascending = quality_cancellation_page_json(
            vec![second, first],
            Value::Null,
            5,
            &revision,
        );
        assert!(matches!(
            run(http(Rec::new(200, &ascending)).list_quality_cancellations("hold-1", None)),
            Err(SupplyError::Unavailable(_))
        ));
        let bad_revision = quality_cancellation_page_json(
            vec![quality_cancellation_row_json("cancel-1", 1, "request")],
            Value::Null,
            5,
            "qch1:XYZ",
        );
        assert!(matches!(
            run(http(Rec::new(200, &bad_revision)).list_quality_cancellations("hold-1", None)),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong_next = quality_cancellation_page_json(
            vec![quality_cancellation_row_json("cancel-2", 2, "request")],
            serde_json::json!(9),
            5,
            &revision,
        );
        assert!(matches!(
            run(http(Rec::new(200, &wrong_next)).list_quality_cancellations("hold-1", None)),
            Err(SupplyError::Unavailable(_))
        ));
        let empty_continuation =
            quality_cancellation_page_json(vec![], Value::Null, 5, &revision);
        assert!(matches!(
            run(http(Rec::new(200, &empty_continuation))
                .list_quality_cancellations("hold-1", Some(&cursor))),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong_head = quality_cancellation_page_json(
            vec![quality_cancellation_row_json("cancel-1", 1, "request")],
            Value::Null,
            6,
            &revision,
        );
        assert!(matches!(
            run(http(Rec::new(200, &wrong_head))
                .list_quality_cancellations("hold-1", Some(&cursor))),
            Err(SupplyError::Unavailable(_))
        ));
        let duplicate = quality_cancellation_page_json(
            vec![
                quality_cancellation_row_json("cancel-2", 3, "approve"),
                quality_cancellation_row_json("cancel-2", 2, "request"),
            ],
            Value::Null,
            5,
            &revision,
        );
        assert!(matches!(
            run(http(Rec::new(200, &duplicate)).list_quality_cancellations("hold-1", None)),
            Err(SupplyError::Unavailable(_))
        ));
        let mut many: Vec<Value> = (1..=201_i64)
            .rev()
            .map(|version| quality_cancellation_row_json(&format!("cancel-{version}"), version, "request"))
            .collect();
        many.truncate(201);
        let oversized = quality_cancellation_page_json(many, Value::Null, 5, &revision);
        assert!(matches!(
            run(http(Rec::new(200, &oversized)).list_quality_cancellations("hold-1", None)),
            Err(SupplyError::Unavailable(_))
        ));
    }

    fn product_save_input() -> ProductSaveInput {
        ProductSaveInput {
            item_type: "stock".to_owned(),
            sku: "AB-1".to_owned(),
            name: "Widget".to_owned(),
            unit: "each".to_owned(),
            tracking_mode: "lot".to_owned(),
            price: "9.90".to_owned(),
            tax_bps: 700,
            status: "active".to_owned(),
            expected_version: None,
        }
    }

    #[test]
    fn product_of_parses_strict_rows_only() {
        let good = serde_json::json!({
            "id": "prod-1", "sku": "AB-1", "name": "Widget", "unit": "each",
            "tracking_mode": "lot", "item_type": "stock", "price_minor": 990,
            "tax_bps": 700, "status": "active", "version": 2
        });
        let item = product_of(&good).expect("good product row");
        assert_eq!(item.sku, "AB-1");
        assert_eq!(item.price_minor, 990);
        assert_eq!(item.version, 2);
        let service_lot = serde_json::json!({
            "id": "prod-2", "sku": "SV-1", "name": "Service", "unit": "each",
            "tracking_mode": "lot", "item_type": "service", "price_minor": 100,
            "tax_bps": 0, "status": "active", "version": 1
        });
        assert!(product_of(&service_lot).is_none());
        let mut over_tax = good.clone();
        over_tax["tax_bps"] = serde_json::json!(10001);
        assert!(product_of(&over_tax).is_none());
        let mut negative = good.clone();
        negative["price_minor"] = serde_json::json!(-1);
        assert!(product_of(&negative).is_none());
        let mut stale = good.clone();
        stale["version"] = serde_json::json!(0);
        assert!(product_of(&stale).is_none());
        let mut blocked = good.clone();
        blocked["status"] = serde_json::json!("blocked");
        assert!(product_of(&blocked).is_none());
        let mut short_sku = good.clone();
        short_sku["sku"] = serde_json::json!("A");
        assert!(product_of(&short_sku).is_none());
    }

    #[test]
    fn product_save_body_and_receipt_match() {
        let key = "supply-product-0123456789abcdef0123456789abcdef-1";
        let input = product_save_input();
        let body = product_save_body(&input, key).expect("create body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["itemType"], "stock");
        assert_eq!(value["sku"], "AB-1");
        assert_eq!(value["trackingMode"], "lot");
        assert_eq!(value["price"], "9.90");
        assert_eq!(value["taxBps"], 700);
        assert!(value.get("expectedVersion").is_none());
        assert_eq!(value.as_object().map(|object| object.len()), Some(8));
        let mut revise = input.clone();
        revise.expected_version = Some(2);
        let body = product_save_body(&revise, key).expect("revise body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["expectedVersion"], 2);
        assert_eq!(value.as_object().map(|object| object.len()), Some(9));
        let good =
            serde_json::json!({ "id": format!("products-{key}"), "version": 1 });
        let receipt =
            product_save_receipt_of(&good, &format!("products-{key}"), 1).expect("receipt");
        assert_eq!(receipt.version, 1);
        let wrong_id = serde_json::json!({ "id": "prod-9", "version": 1 });
        assert!(product_save_receipt_of(&wrong_id, &format!("products-{key}"), 1).is_err());
        let mut stale = revise.clone();
        stale.expected_version = Some(0);
        assert!(product_save_body(&stale, key).is_err());
        let mut short_sku = input.clone();
        short_sku.sku = "A".to_owned();
        assert!(matches!(
            product_save_body(&short_sku, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad_price = input.clone();
        bad_price.price = "1.005".to_owned();
        assert!(product_save_body(&bad_price, key).is_err());
        let mut dotted = input.clone();
        dotted.price = "12.".to_owned();
        assert!(product_save_body(&dotted, key).is_err());
        let mut over_tax = input.clone();
        over_tax.tax_bps = 10001;
        assert!(product_save_body(&over_tax, key).is_err());
        let mut service_lot = input.clone();
        service_lot.item_type = "service".to_owned();
        assert!(product_save_body(&service_lot, key).is_err());
        let mut blocked = input.clone();
        blocked.status = "blocked".to_owned();
        assert!(product_save_body(&blocked, key).is_err());
        assert!(product_save_body(&input, "x").is_err());
    }

    fn supplier_save_input() -> SupplierSaveInput {
        SupplierSaveInput {
            code: "SUP-1".to_owned(),
            name: "Acme Supplies".to_owned(),
            payment_terms_days: 30,
            credit_limit: "0".to_owned(),
            status: "active".to_owned(),
            notification_email: String::new(),
            notification_consent: "unknown".to_owned(),
            expected_version: None,
        }
    }

    #[test]
    fn supplier_of_parses_rows_and_server_defaults() {
        let full = serde_json::json!({
            "id": "party-1", "kind": "supplier", "code": "SUP-1", "name": "Acme",
            "currency": "THB", "status": "blocked", "version": 3,
            "payment_terms_days": 45, "credit_limit_minor": 1250,
            "notification_email": "ap@acme.co", "notification_consent": "granted"
        });
        let item = supplier_of(&full).expect("full supplier row");
        assert_eq!(item.payment_terms_days, 45);
        assert_eq!(item.credit_limit_minor, 1250);
        assert_eq!(item.notification_email, "ap@acme.co");
        assert_eq!(item.notification_consent, "granted");
        let legacy = serde_json::json!({
            "id": "party-2", "kind": "supplier", "code": "SUP-2", "name": "Beta",
            "currency": "THB", "status": "active", "version": 1,
            "notification_email": null
        });
        let item = supplier_of(&legacy).expect("legacy supplier row");
        assert_eq!(item.payment_terms_days, 30);
        assert_eq!(item.credit_limit_minor, 0);
        assert_eq!(item.notification_email, "");
        assert_eq!(item.notification_consent, "unknown");
        let mut bad_terms = full.clone();
        bad_terms["payment_terms_days"] = serde_json::json!(366);
        assert!(supplier_of(&bad_terms).is_none());
        let mut bad_credit = full.clone();
        bad_credit["credit_limit_minor"] = serde_json::json!(-1);
        assert!(supplier_of(&bad_credit).is_none());
        let mut bad_consent = full.clone();
        bad_consent["notification_consent"] = serde_json::json!("maybe");
        assert!(supplier_of(&bad_consent).is_none());
        let mut customer = full.clone();
        customer["kind"] = serde_json::json!("customer");
        assert!(supplier_of(&customer).is_none());
        let mut bad_status = full.clone();
        bad_status["status"] = serde_json::json!("archived");
        assert!(supplier_of(&bad_status).is_none());
        let mut bad_code = full.clone();
        bad_code["code"] = serde_json::json!("S");
        assert!(supplier_of(&bad_code).is_none());
        let mut bad_name = full.clone();
        bad_name["name"] = serde_json::json!("A");
        assert!(supplier_of(&bad_name).is_none());
        let mut bad_currency = full.clone();
        bad_currency["currency"] = serde_json::json!("thb");
        assert!(supplier_of(&bad_currency).is_none());
        let mut bad_email = full.clone();
        bad_email["notification_email"] = serde_json::json!("a b@acme.co");
        assert!(supplier_of(&bad_email).is_none());
    }

    #[test]
    fn supplier_save_body_and_receipt_match() {
        let key = "supply-supplier-0123456789abcdef0123456789abcdef-1";
        let input = supplier_save_input();
        let body = supplier_save_body(&input, key).expect("create body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["kind"], "supplier");
        assert_eq!(value["code"], "SUP-1");
        assert_eq!(value["paymentTermsDays"], 30);
        assert_eq!(value["creditLimit"], "0");
        assert_eq!(value["status"], "active");
        assert_eq!(value["notificationEmail"], "");
        assert_eq!(value["notificationConsent"], "unknown");
        assert!(value.get("expectedVersion").is_none());
        assert_eq!(value.as_object().map(|object| object.len()), Some(8));
        let mut revise = input.clone();
        revise.expected_version = Some(2);
        revise.payment_terms_days = 45;
        let body = supplier_save_body(&revise, key).expect("revise body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["expectedVersion"], 2);
        assert_eq!(value["paymentTermsDays"], 45);
        assert_eq!(value.as_object().map(|object| object.len()), Some(9));
        let good = serde_json::json!({ "id": format!("parties-{key}"), "version": 1 });
        let receipt =
            supplier_save_receipt_of(&good, &format!("parties-{key}"), 1).expect("receipt");
        assert_eq!(receipt.version, 1);
        let wrong_id = serde_json::json!({ "id": "party-9", "version": 1 });
        assert!(supplier_save_receipt_of(&wrong_id, &format!("parties-{key}"), 1).is_err());
        let mut stale = revise.clone();
        stale.expected_version = Some(0);
        assert!(supplier_save_body(&stale, key).is_err());
        let mut short_code = input.clone();
        short_code.code = "S".to_owned();
        assert!(matches!(
            supplier_save_body(&short_code, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut bad_terms = input.clone();
        bad_terms.payment_terms_days = 366;
        assert!(supplier_save_body(&bad_terms, key).is_err());
        let mut bad_credit = input.clone();
        bad_credit.credit_limit = "1.005".to_owned();
        assert!(supplier_save_body(&bad_credit, key).is_err());
        let mut dotted = input.clone();
        dotted.credit_limit = "12.".to_owned();
        assert!(supplier_save_body(&dotted, key).is_err());
        let mut bad_status = input.clone();
        bad_status.status = "archived".to_owned();
        assert!(supplier_save_body(&bad_status, key).is_err());
        let mut bad_email = input.clone();
        bad_email.notification_email = "nope".to_owned();
        assert!(supplier_save_body(&bad_email, key).is_err());
        let mut bad_consent = input.clone();
        bad_consent.notification_consent = "maybe".to_owned();
        assert!(supplier_save_body(&bad_consent, key).is_err());
        assert!(supplier_save_body(&input, "x").is_err());
        assert!(supplier_email_ok(""));
        assert!(supplier_email_ok("ap@acme.co"));
        assert!(!supplier_email_ok("nope"));
        assert!(!supplier_email_ok("a@b"));
        assert!(!supplier_email_ok("a b@c.co"));
        assert!(!supplier_email_ok("a@@c.co"));
    }

    #[derive(Clone)]
    struct Rec {
        log: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
        reply: std::sync::Arc<Result<(u16, String), String>>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                reply: std::sync::Arc::new(Ok((status, body.to_owned()))),
            }
        }

        fn calls(&self) -> Vec<(String, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log
                .lock()
                .expect("log lock")
                .push(("GET".to_owned(), url.to_owned()));
            match self.reply.as_ref() {
                Ok((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected post".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected patch".to_owned())
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn http(transport: Rec) -> HttpSupplyPort<Rec> {
        HttpSupplyPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            transport,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn availability_body() -> String {
        "{\"data\":{\"warehouseId\":\"warehouse-1\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"name\":\"Widget\",\"unit\":\"pcs\",\"trackingMode\":\"lot\",\"warehouseName\":\"Main\",\"quantityMilli\":12000,\"reservedMilli\":2000,\"quarantinedMilli\":0,\"inTransitMilli\":3000,\"valueMinor\":9900,\"version\":4,\"availableMilli\":10000}}".to_owned()
    }

    fn register_body() -> String {
        "{\"data\":{\"stock\":[{\"warehouseId\":\"warehouse-1\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"name\":\"Widget\",\"unit\":\"pcs\",\"trackingMode\":\"lot\",\"warehouseName\":\"Main\",\"quantityMilli\":12000,\"reservedMilli\":2000,\"quarantinedMilli\":0,\"inTransitMilli\":3000,\"valueMinor\":9900,\"version\":4,\"availableMilli\":10000}],\"lots\":[{\"id\":\"lot-1\",\"warehouseId\":\"warehouse-1\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"trackingMode\":\"lot\",\"warehouseName\":\"Main\",\"lotCode\":\"L1\",\"serialNumber\":null,\"manufacturedDate\":\"2026-01-01\",\"expiryDate\":\"2027-01-01\",\"status\":\"active\",\"quantityMilli\":12000,\"valueMinor\":9900,\"version\":2,\"qualityHoldMilli\":1000,\"qualityStatus\":null}],\"counts\":[{\"id\":\"count-1\",\"number\":\"CNT-1\",\"status\":\"posted\",\"version\":3,\"countDate\":\"2026-12-01\",\"reason\":\"Physical count\",\"warehouseId\":\"warehouse-1\",\"warehouseName\":\"Main\",\"netValueMinor\":-500,\"postedAt\":1734300000,\"journalId\":\"journal-1\",\"initialPhysicalSource\":false,\"createdAt\":1734200000,\"updatedAt\":1734300000}],\"totals\":{\"trackedQuantityMilli\":12000,\"trackedValueMinor\":9900,\"lotQuantityMilli\":12000,\"lotValueMinor\":9900,\"consistent\":true},\"currency\":\"THB\"},\"context\":{}}".to_owned()
    }

    #[test]
    fn http_home_reads_reject_duplicate_rows_and_map_auth_errors() {
        let rfq_row = "{\"id\":\"rfq-1\",\"title\":\"Restock widgets\",\"status\":\"open\",\"currency\":\"THB\",\"needed_date\":\"2026-12-31\"}";
        let bill_row = "{\"id\":\"bill-1\",\"reference\":\"INV-1\",\"supplier_name\":\"Acme\",\"order_number\":\"PO-1\",\"subtotal_minor\":1000,\"tax_minor\":70,\"currency\":\"THB\",\"status\":\"review\"}";
        let rec = Rec::new(200, &format!("{{\"data\":{{\"rfqs\":[{rfq_row}]}}}}"));
        let page = run(http(rec.clone()).list_rfqs()).expect("rfqs");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "rfq-1");
        assert!(rec.calls()[0]
            .1
            .ends_with("/api/v1/holdings/acme/procurement-rfqs"));
        let dup_rfqs = format!("{{\"data\":{{\"rfqs\":[{rfq_row},{rfq_row}]}}}}");
        assert!(matches!(
            run(http(Rec::new(200, &dup_rfqs)).list_rfqs()),
            Err(SupplyError::Unavailable(_))
        ));
        let rec = Rec::new(200, &format!("{{\"data\":[{bill_row}]}}"));
        let page = run(http(rec.clone()).list_bills()).expect("bills");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "bill-1");
        assert_eq!(page.items[0].total_minor, 1070);
        assert!(rec.calls()[0]
            .1
            .ends_with("/api/v1/holdings/acme/supplier-bills"));
        let dup_bills = format!("{{\"data\":[{bill_row},{bill_row}]}}");
        assert!(matches!(
            run(http(Rec::new(200, &dup_bills)).list_bills()),
            Err(SupplyError::Unavailable(_))
        ));
        let unauthenticated = "{\"error\":{\"code\":\"UNAUTHENTICATED\",\"message\":\"Sign in.\"}}";
        assert_eq!(
            run(http(Rec::new(401, unauthenticated)).list_rfqs()),
            Err(SupplyError::Unauthorized)
        );
        assert_eq!(
            run(http(Rec::new(401, unauthenticated)).list_bills()),
            Err(SupplyError::Unauthorized)
        );
        let denied = "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}";
        assert_eq!(
            run(http(Rec::new(403, denied)).list_rfqs()),
            Err(SupplyError::Forbidden)
        );
        assert_eq!(
            run(http(Rec::new(403, denied)).list_bills()),
            Err(SupplyError::Forbidden)
        );
    }

    #[test]
    fn http_list_rfqs_over_limit_is_unavailable() {
        let row = "{\"id\":\"rfq-1\",\"title\":\"Restock widgets\",\"status\":\"open\",\"currency\":\"THB\",\"needed_date\":\"2026-12-31\"}";
        let rows = vec![row; 101].join(",");
        let body = format!("{{\"data\":{{\"rfqs\":[{rows}]}}}}");
        assert!(matches!(
            run(http(Rec::new(200, &body)).list_rfqs()),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn http_get_rfq_detail_child_rows_must_match_rfq() {
        let body = "{\"data\":{\"rfq\":{\"id\":\"rfq1\",\"title\":\"Office chairs\",\"status\":\"collecting\",\"currency\":\"THB\",\"needed_date\":\"2027-02-01\",\"version\":3,\"selected_offer_id\":null},\"lines\":[{\"id\":\"line1\",\"rfq_id\":\"rfq1\",\"product_id\":\"prod1\",\"description\":\"Office chair\",\"unit\":\"pcs\",\"quantity_milli\":12500}],\"offers\":[],\"offerLines\":[],\"events\":[],\"current\":[{\"id\":\"offer1\",\"rfq_id\":\"rfq1\",\"supplier_id\":\"sup1\",\"supplier_name\":\"Acme Supply\",\"reference\":\"Q-100\",\"valid_until\":\"2027-03-01\",\"rfq_version\":2}],\"sourceBlocked\":false,\"canPrepare\":true,\"canApprove\":false,\"canCancel\":true}}";
        let detail = run(http(Rec::new(200, body)).get_rfq_detail("rfq1"))
            .expect("rfq detail")
            .expect("some detail");
        assert_eq!(detail.lines.len(), 1);
        assert_eq!(detail.lines[0].id, "line1");
        assert_eq!(detail.current.len(), 1);
        assert_eq!(detail.current[0].id, "offer1");
        let foreign_line = body.replace("\"rfq_id\":\"rfq1\",\"product_id\"", "\"rfq_id\":\"rfqX\",\"product_id\"");
        assert_eq!(
            run(http(Rec::new(200, &foreign_line)).get_rfq_detail("rfq1")),
            Err(SupplyError::Unavailable("rfq line rfq mismatch".to_owned()))
        );
        let missing_line = body.replace("\"rfq_id\":\"rfq1\",\"product_id\"", "\"product_id\"");
        assert_eq!(
            run(http(Rec::new(200, &missing_line)).get_rfq_detail("rfq1")),
            Err(SupplyError::Unavailable("rfq line rfq mismatch".to_owned()))
        );
        let foreign_current = body.replace("\"rfq_id\":\"rfq1\",\"supplier_id\"", "\"rfq_id\":\"rfqX\",\"supplier_id\"");
        assert_eq!(
            run(http(Rec::new(200, &foreign_current)).get_rfq_detail("rfq1")),
            Err(SupplyError::Unavailable("current offer rfq mismatch".to_owned()))
        );
    }

    #[test]
    fn http_list_stock_register_parse_and_url() {
        let rec = Rec::new(200, &register_body());
        let port = http(rec.clone());
        let register = run(port.list_stock_register()).expect("register");
        assert_eq!(register.currency, "THB");
        assert_eq!(register.stock.len(), 1);
        assert_eq!(register.stock[0].available_milli, 10000);
        assert_eq!(register.lots.len(), 1);
        assert_eq!(register.lots[0].lot_code.as_deref(), Some("L1"));
        assert_eq!(register.lots[0].quality_hold_milli, 1000);
        assert_eq!(register.counts.len(), 1);
        assert_eq!(register.counts[0].net_value_minor, -500);
        assert_eq!(register.counts[0].posted_at, Some(1734300000));
        assert!(register.totals.consistent);
        assert_eq!(register.totals.tracked_quantity_milli, 12000);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/inventory/stock-register"), "{}", calls[0].1);
    }

    #[test]
    fn http_list_stock_counts_page_parse_url_and_fail_closed() {
        let query = StockCountPageQuery::default();
        let row1 = "{\"id\":\"count-1\",\"number\":\"CNT-1\",\"status\":\"draft\",\"version\":2,\"count_date\":\"2026-12-01\",\"reason\":\"Cycle count\",\"warehouse_name\":\"Main\",\"net_value_minor\":-500,\"currency\":\"THB\",\"page_key\":\"2026-12-02 03:04:05+00\"}";
        let row2 = "{\"id\":\"count-2\",\"number\":\"CNT-2\",\"status\":\"posted\",\"version\":4,\"count_date\":\"2026-12-03\",\"reason\":\"Recount\",\"warehouse_name\":\"Main\",\"net_value_minor\":750,\"currency\":\"THB\",\"page_key\":\"2026-12-04 03:04:05+00\"}";
        let body = format!(
            "{{\"data\":{{\"items\":[{row1},{row2}],\"nextCursor\":\"cursor-1\",\"previousCursor\":\"cursor-0\",\"hasMore\":true}}}}"
        );
        let rec = Rec::new(200, &body);
        let page = run(http(rec.clone()).list_stock_counts(&query)).expect("count page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "count-1");
        assert_eq!(page.items[0].status, "draft");
        assert_eq!(page.items[0].version, 2);
        assert_eq!(page.items[0].net_value_minor, -500);
        assert_eq!(page.items[1].id, "count-2");
        assert_eq!(page.items[1].status, "posted");
        assert_eq!(page.next_cursor.as_deref(), Some("cursor-1"));
        assert_eq!(page.previous_cursor.as_deref(), Some("cursor-0"));
        assert!(page.has_more);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/stock-counts/page"),
            "{}",
            calls[0].1
        );
        let asked = StockCountPageQuery {
            q: "Main".to_owned(),
            status: "draft".to_owned(),
            cursor: Some("cursor-1".to_owned()),
        };
        let rec = Rec::new(200, &body);
        let page = run(http(rec.clone()).list_stock_counts(&asked)).expect("count page query");
        assert!(page.has_more);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].1.ends_with(
                "/api/v1/holdings/acme/stock-counts/page?q=Main&status=draft&cursor=cursor-1"
            ),
            "{}",
            calls[0].1
        );
        let empty_cursor = StockCountPageQuery {
            cursor: Some(String::new()),
            ..StockCountPageQuery::default()
        };
        assert!(matches!(
            run(http(Rec::new(200, &body)).list_stock_counts(&empty_cursor)),
            Err(SupplyError::Invalid(_))
        ));
        let dup = format!(
            "{{\"data\":{{\"items\":[{row1},{row1}],\"nextCursor\":null,\"previousCursor\":null,\"hasMore\":false}}}}"
        );
        assert!(matches!(
            run(http(Rec::new(200, &dup)).list_stock_counts(&query)),
            Err(SupplyError::Unavailable(_))
        ));
        let bad_has_more = format!(
            "{{\"data\":{{\"items\":[{row1}],\"nextCursor\":null,\"previousCursor\":null,\"hasMore\":\"yes\"}}}}"
        );
        assert!(matches!(
            run(http(Rec::new(200, &bad_has_more)).list_stock_counts(&query)),
            Err(SupplyError::Unavailable(_))
        ));
        let bad_cursor = format!(
            "{{\"data\":{{\"items\":[{row1}],\"nextCursor\":7,\"previousCursor\":null,\"hasMore\":false}}}}"
        );
        assert!(matches!(
            run(http(Rec::new(200, &bad_cursor)).list_stock_counts(&query)),
            Err(SupplyError::Unavailable(_))
        ));
        let empty_next = format!(
            "{{\"data\":{{\"items\":[{row1}],\"nextCursor\":\"\",\"previousCursor\":null,\"hasMore\":true}}}}"
        );
        assert!(matches!(
            run(http(Rec::new(200, &empty_next)).list_stock_counts(&query)),
            Err(SupplyError::Unavailable(_))
        ));
        let more_without_cursor = format!(
            "{{\"data\":{{\"items\":[{row1}],\"nextCursor\":null,\"previousCursor\":null,\"hasMore\":true}}}}"
        );
        assert!(matches!(
            run(http(Rec::new(200, &more_without_cursor)).list_stock_counts(&query)),
            Err(SupplyError::Unavailable(_))
        ));
        let cursor_without_more = format!(
            "{{\"data\":{{\"items\":[{row1}],\"nextCursor\":\"cursor-1\",\"previousCursor\":null,\"hasMore\":false}}}}"
        );
        assert!(matches!(
            run(http(Rec::new(200, &cursor_without_more)).list_stock_counts(&query)),
            Err(SupplyError::Unavailable(_))
        ));
        let rows = vec![row1; 31].join(",");
        let over_cap = format!(
            "{{\"data\":{{\"items\":[{rows}],\"nextCursor\":null,\"previousCursor\":null,\"hasMore\":false}}}}"
        );
        assert!(matches!(
            run(http(Rec::new(200, &over_cap)).list_stock_counts(&query)),
            Err(SupplyError::Unavailable(_))
        ));
        let collection = format!(
            "{{\"data\":{{\"counts\":[{row1}],\"options\":{{}}}}}}"
        );
        assert!(matches!(
            run(http(Rec::new(200, &collection)).list_stock_counts(&query)),
            Err(SupplyError::Unavailable(_))
        ));
        assert_eq!(
            run(http(Rec::new(404, "Not Found")).list_stock_counts(&query)),
            Err(SupplyError::NotFound)
        );
    }

    fn promise_history_body() -> String {
        "{\"data\":{\"history\":[{\"id\":\"prom1\",\"order_id\":\"ord1\",\"company_id\":\"co1\",\"order_version\":4,\"supplier_id\":\"sup1\",\"currency\":\"THB\",\"required_date\":\"2027-03-01\",\"kind\":\"confirmed\",\"confirmation_date\":\"2027-02-01\",\"supplier_reference\":\"SUP-REF-1\",\"evidence\":\"Supplier confirmed by email\",\"recorded_by\":\"user1\",\"created_at\":1734300000},{\"id\":\"prom2\",\"order_id\":\"ord1\",\"company_id\":\"co1\",\"order_version\":5,\"supplier_id\":\"sup1\",\"currency\":\"THB\",\"required_date\":\"2027-03-01\",\"kind\":\"withdrawn\",\"confirmation_date\":\"2027-02-10\",\"supplier_reference\":\"SUP-WD-1\",\"evidence\":\"Supplier withdrew commitment\",\"recorded_by\":\"user1\",\"created_at\":1734400000}],\"schedule\":[{\"id\":\"sched1\",\"promise_id\":\"prom1\",\"order_line_id\":\"line1\",\"ordinal\":0,\"quantity_milli\":10000,\"fulfilled_snapshot_milli\":4000,\"promised_date\":\"2027-02-15\"}],\"open\":[{\"id\":\"sched1\",\"promise_id\":\"prom1\",\"order_id\":\"ord1\",\"company_id\":\"co1\",\"branch_id\":\"br1\",\"department_id\":null,\"order_number\":\"PO-1\",\"order_state\":\"confirmed\",\"order_line_id\":\"line1\",\"ordinal\":0,\"quantity_milli\":10000,\"fulfilled_snapshot_milli\":4000,\"promised_date\":\"2027-02-15\",\"product_id\":\"prod1\",\"description\":\"Chairs\",\"fulfilled_milli\":4000,\"prior_quantity\":6000,\"remaining_milli\":6000}],\"canRecord\":true,\"purchase\":{\"newWork\":true,\"settleExisting\":true,\"history\":true,\"revision\":\"rev-3\"}},\"context\":{}}".to_owned()
    }

    #[test]
    fn http_get_promise_history_parse_and_url() {
        let rec = Rec::new(200, &promise_history_body());
        let port = http(rec.clone());
        let got = run(port.get_promise_history("ord1")).expect("history");
        let history = got.expect("some history");
        assert_eq!(history.order_id, "ord1");
        assert_eq!(history.history.len(), 2);
        assert_eq!(history.history[0].kind, "confirmed");
        assert_eq!(history.history[0].supplier_reference, "SUP-REF-1");
        assert_eq!(history.history[1].kind, "withdrawn");
        assert_eq!(history.schedule.len(), 1);
        assert_eq!(history.schedule[0].id, "sched1");
        assert_eq!(history.open.len(), 1);
        assert_eq!(history.open[0].remaining_milli, 6000);
        assert_eq!(history.open[0].description, "Chairs");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/procurement/purchase-orders/ord1/supplier-promises"),
            "{}",
            calls[0].1
        );
    }

    #[test]
    fn http_promise_history_not_found_denied_and_transport_stay_distinct() {
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"PURCHASE_ORDER_NOT_FOUND","message":"gone"}}"#,
        ));
        assert_eq!(run(port.get_promise_history("ord9")).expect("read"), None);
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ));
        assert!(matches!(
            run(port.get_promise_history("ord9")),
            Err(SupplyError::NotFound)
        ));
        let port = http(Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        ));
        assert!(matches!(
            run(port.get_promise_history("ord1")),
            Err(SupplyError::Forbidden)
        ));
        let rec = Rec::new(200, &promise_history_body());
        let port = http(rec.clone());
        let down = run(port.get_promise_history(""));
        assert!(matches!(down, Err(SupplyError::Invalid(_))));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_promise_history_malformed_variants_fail_closed() {
        let variants = [
            promise_history_body().replace("\"kind\":\"confirmed\"", "\"kind\":\"pending\""),
            promise_history_body().replace("\"promise_id\":\"prom1\"", "\"promise_id\":\"prom2\""),
            promise_history_body().replace("\"remaining_milli\":6000", "\"remaining_milli\":11000"),
            promise_history_body().replace("\"id\":\"prom2\"", "\"id\":\"prom1\""),
            promise_history_body().replace(
                "\"promised_date\":\"2027-02-15\"",
                "\"promised_date\":\"2027-01-01\"",
            ),
            promise_history_body().replace("\"currency\":\"THB\"", "\"currency\":\"thb\""),
            promise_history_body().replace("\"supplier_reference\":\"SUP-REF-1\"", "\"supplier_reference\":\"AB\""),
            promise_history_body().replace("\"order_id\":\"ord1\",\"company_id\":\"co1\",\"order_version\":5", "\"order_id\":\"ordX\",\"company_id\":\"co1\",\"order_version\":5"),
        ];
        for body in variants {
            let port = http(Rec::new(200, &body));
            assert!(
                matches!(
                    run(port.get_promise_history("ord1")),
                    Err(SupplyError::Unavailable(_))
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn http_stock_register_malformed_variants_fail_closed() {
        let variants = [
            register_body().replace("\"availableMilli\":10000", "\"availableMilli\":9000"),
            register_body().replace("\"lotQuantityMilli\":12000", "\"lotQuantityMilli\":11000"),
            register_body().replace("\"consistent\":true", "\"consistent\":false"),
            register_body().replace("\"currency\":\"THB\"", "\"currency\":\"thb\""),
            register_body().replace("\"serialNumber\":null", "\"serialNumber\":\"S1\""),
            register_body().replace("\"qualityHoldMilli\":1000", "\"qualityHoldMilli\":13000"),
            register_body().replace("\"status\":\"posted\"", "\"status\":\"unknown\""),
            register_body().replace("\"status\":\"active\"", "\"status\":\"unknown\""),
            register_body().replace("\"trackingMode\":\"lot\",\"warehouseName\":\"Main\",\"quantityMilli\":12000", "\"trackingMode\":\"batch\",\"warehouseName\":\"Main\",\"quantityMilli\":12000"),
        ];
        for body in variants {
            let port = http(Rec::new(200, &body));
            assert!(
                matches!(run(port.list_stock_register()), Err(SupplyError::Unavailable(_))),
                "{body}"
            );
        }
        let dup = register_body().replace(
            "\"lots\":[{\"id\":\"lot-1\"",
            "\"lots\":[{\"id\":\"lot-1\",\"warehouseId\":\"warehouse-1\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"trackingMode\":\"lot\",\"warehouseName\":\"Main\",\"lotCode\":\"L2\",\"serialNumber\":null,\"manufacturedDate\":null,\"expiryDate\":null,\"status\":\"active\",\"quantityMilli\":0,\"valueMinor\":0,\"version\":1,\"qualityHoldMilli\":0,\"qualityStatus\":null},{\"id\":\"lot-1\"",
        );
        let port = http(Rec::new(200, &dup));
        assert!(matches!(run(port.list_stock_register()), Err(SupplyError::Unavailable(_))));
    }

    #[test]
    fn http_stock_register_accepts_same_lot_in_two_warehouses() {
        let body = register_body()
            .replace(
                "\"version\":4,\"availableMilli\":10000}],\"lots\":[",
                "\"version\":4,\"availableMilli\":10000},{\"warehouseId\":\"warehouse-2\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"name\":\"Widget\",\"unit\":\"pcs\",\"trackingMode\":\"lot\",\"warehouseName\":\"Depot\",\"quantityMilli\":3000,\"reservedMilli\":0,\"quarantinedMilli\":0,\"inTransitMilli\":0,\"valueMinor\":2500,\"version\":1,\"availableMilli\":3000}],\"lots\":[",
            )
            .replace(
                "\"qualityHoldMilli\":1000,\"qualityStatus\":null}]",
                "\"qualityHoldMilli\":1000,\"qualityStatus\":null},{\"id\":\"lot-1\",\"warehouseId\":\"warehouse-2\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"trackingMode\":\"lot\",\"warehouseName\":\"Depot\",\"lotCode\":\"L1\",\"serialNumber\":null,\"manufacturedDate\":\"2026-01-01\",\"expiryDate\":\"2027-01-01\",\"status\":\"active\",\"quantityMilli\":3000,\"valueMinor\":2500,\"version\":2,\"qualityHoldMilli\":0,\"qualityStatus\":null}]",
            )
            .replace("\"trackedQuantityMilli\":12000", "\"trackedQuantityMilli\":15000")
            .replace("\"trackedValueMinor\":9900", "\"trackedValueMinor\":12400")
            .replace("\"lotQuantityMilli\":12000", "\"lotQuantityMilli\":15000")
            .replace("\"lotValueMinor\":9900", "\"lotValueMinor\":12400");
        let register = run(http(Rec::new(200, &body)).list_stock_register()).expect("register");
        assert_eq!(register.lots.len(), 2);
        assert_eq!(register.lots[0].id, "lot-1");
        assert_eq!(register.lots[1].id, "lot-1");
        assert_eq!(register.lots[0].warehouse_id, "warehouse-1");
        assert_eq!(register.lots[1].warehouse_id, "warehouse-2");
        assert_eq!(register.totals.tracked_quantity_milli, 15000);
        assert_eq!(register.totals.lot_quantity_milli, 15000);
        assert_eq!(register.totals.lot_value_minor, 12400);
        assert!(register.totals.consistent);
    }

    #[test]
    fn http_stock_register_denied_and_transport_stay_errors() {
        let denied = Rec::new(403, "{\"error\":{\"code\":\"INVENTORY_SCOPE_REQUIRED\",\"message\":\"Use inventory.read.\"}}");
        let port = http(denied);
        assert_eq!(run(port.list_stock_register()), Err(SupplyError::Forbidden));
        let unauth = Rec::new(401, "{\"error\":{\"code\":\"UNAUTHORIZED\",\"message\":\"Sign in.\"}}");
        let port = http(unauth);
        assert_eq!(run(port.list_stock_register()), Err(SupplyError::Unauthorized));
        let generic = Rec::new(404, "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}");
        let port = http(generic);
        assert_eq!(run(port.list_stock_register()), Err(SupplyError::NotFound));
    }

    #[test]
    fn http_get_stock_lot_by_exact_id() {
        let port = http(Rec::new(200, &register_body()));
        let lot = run(port.get_stock_lot("lot-1")).expect("lot").expect("some lot");
        assert_eq!(lot.id, "lot-1");
        assert_eq!(lot.warehouse_id, "warehouse-1");
        assert_eq!(lot.lot_code.as_deref(), Some("L1"));
        assert_eq!(run(port.get_stock_lot("lot-9")), Ok(None));
        assert!(matches!(
            run(port.get_stock_lot("a/b")),
            Err(SupplyError::Invalid(_))
        ));
        let denied = Rec::new(
            403,
            "{\"error\":{\"code\":\"INVENTORY_SCOPE_REQUIRED\",\"message\":\"Use inventory.read.\"}}",
        );
        assert_eq!(
            run(http(denied).get_stock_lot("lot-1")),
            Err(SupplyError::Forbidden)
        );
    }

    #[test]
    fn http_get_stock_lot_ambiguous_id_is_unavailable() {
        let body = register_body()
            .replace(
                "\"version\":4,\"availableMilli\":10000}],\"lots\":[",
                "\"version\":4,\"availableMilli\":10000},{\"warehouseId\":\"warehouse-2\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"name\":\"Widget\",\"unit\":\"pcs\",\"trackingMode\":\"lot\",\"warehouseName\":\"Depot\",\"quantityMilli\":3000,\"reservedMilli\":0,\"quarantinedMilli\":0,\"inTransitMilli\":0,\"valueMinor\":2500,\"version\":1,\"availableMilli\":3000}],\"lots\":[",
            )
            .replace(
                "\"qualityHoldMilli\":1000,\"qualityStatus\":null}]",
                "\"qualityHoldMilli\":1000,\"qualityStatus\":null},{\"id\":\"lot-1\",\"warehouseId\":\"warehouse-2\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"trackingMode\":\"lot\",\"warehouseName\":\"Depot\",\"lotCode\":\"L1\",\"serialNumber\":null,\"manufacturedDate\":\"2026-01-01\",\"expiryDate\":\"2027-01-01\",\"status\":\"active\",\"quantityMilli\":3000,\"valueMinor\":2500,\"version\":2,\"qualityHoldMilli\":0,\"qualityStatus\":null}]",
            )
            .replace("\"trackedQuantityMilli\":12000", "\"trackedQuantityMilli\":15000")
            .replace("\"trackedValueMinor\":9900", "\"trackedValueMinor\":12400")
            .replace("\"lotQuantityMilli\":12000", "\"lotQuantityMilli\":15000")
            .replace("\"lotValueMinor\":9900", "\"lotValueMinor\":12400");
        assert_eq!(
            run(http(Rec::new(200, &body)).get_stock_lot("lot-1")),
            Err(SupplyError::Unavailable("ambiguous stock lot".to_owned()))
        );
    }

    fn movement_body() -> String {
        "{\"data\":{\"id\":\"movement-1\",\"warehouseId\":\"warehouse-1\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"warehouseName\":\"Main\",\"quantityMilli\":-500,\"valueMinor\":-990,\"movementDate\":\"2026-12-18\",\"sourceType\":\"purchase_receipt\",\"sourceId\":\"receipt-1\",\"orderNumber\":\"PO-1\",\"fulfillmentDate\":\"2026-12-17\",\"createdAt\":1734300000}}".to_owned()
    }

    #[test]
    fn http_get_availability_detail_success_shape_receipt_and_parse() {
        let rec = Rec::new(200, &availability_body());
        let port = http(rec.clone());
        let item = run(port.get_availability_detail("warehouse-1", "product-1"))
            .expect("detail")
            .expect("present");
        assert_eq!(item.warehouse_id, "warehouse-1");
        assert_eq!(item.product_id, "product-1");
        assert_eq!(item.sku, "AB-1");
        assert_eq!(item.available_milli, 10000);
        assert_eq!(item.version, 4);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/inventory/availability/warehouse-1/product-1"), "{}", calls[0].1);
    }

    #[test]
    fn http_list_availability_rejects_inconsistent_rows() {
        let row = "{\"warehouseId\":\"warehouse-1\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"name\":\"Widget\",\"unit\":\"pcs\",\"trackingMode\":\"lot\",\"warehouseName\":\"Main\",\"quantityMilli\":12000,\"reservedMilli\":2000,\"quarantinedMilli\":5000,\"inTransitMilli\":3000,\"valueMinor\":9900,\"version\":4,\"availableMilli\":7000}";
        let wrap = |rows: &str, currency: &str| format!("{{\"data\":[{rows}],\"currency\":\"{currency}\",\"context\":{{}}}}");
        let bad_available = wrap(
            &row.replace("\"availableMilli\":7000", "\"availableMilli\":10000"),
            "THB",
        );
        assert!(matches!(
            run(http(Rec::new(200, &bad_available)).list_availability()),
            Err(SupplyError::Unavailable(_))
        ));
        assert!(matches!(
            run(http(Rec::new(200, &wrap(row, "TH"))).list_availability()),
            Err(SupplyError::Unavailable(_))
        ));
        assert!(matches!(
            run(http(Rec::new(200, &wrap(&format!("{row},{row}"), "THB"))).list_availability()),
            Err(SupplyError::Unavailable(_))
        ));
        let over_cap = wrap(&vec![row; 1001].join(","), "THB");
        assert!(matches!(
            run(http(Rec::new(200, &over_cap)).list_availability()),
            Err(SupplyError::Unavailable(_))
        ));
        let bad_detail = availability_body().replace("\"availableMilli\":10000", "\"availableMilli\":9000");
        assert!(matches!(
            run(http(Rec::new(200, &bad_detail)).get_availability_detail("warehouse-1", "product-1")),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn http_get_movement_success_shape_and_parse() {
        let rec = Rec::new(200, &movement_body());
        let port = http(rec.clone());
        let item = run(port.get_movement("movement-1"))
            .expect("detail")
            .expect("present");
        assert_eq!(item.id, "movement-1");
        assert_eq!(item.quantity_milli, -500);
        assert_eq!(item.source_type, "purchase_receipt");
        assert_eq!(item.order_number, "PO-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/inventory/movements/movement-1"), "{}", calls[0].1);
    }

    #[test]
    fn http_list_movements_success_shape_cursor_and_parse() {
        let row = "{\"id\":\"movement-1\",\"warehouseId\":\"warehouse-1\",\"productId\":\"product-1\",\"sku\":\"AB-1\",\"warehouseName\":\"Main\",\"quantityMilli\":-500,\"valueMinor\":-990,\"movementDate\":\"2026-12-18\",\"sourceType\":\"purchase_receipt\",\"sourceId\":\"receipt-1\",\"orderNumber\":\"PO-1\",\"fulfillmentDate\":\"2026-12-17\",\"createdAt\":1734300000}";
        let body = format!("{{\"data\":[{row}],\"nextCursor\":\"cursor-2\"}}");
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let page = run(port.list_movements(None)).expect("list");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "movement-1");
        assert_eq!(page.items[0].quantity_milli, -500);
        assert_eq!(page.next_cursor.as_deref(), Some("cursor-2"));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/inventory/movements"), "{}", calls[0].1);
        let rec = Rec::new(200, "{\"data\":[],\"nextCursor\":null}");
        let port = http(rec.clone());
        let page = run(port.list_movements(Some("cursor-2"))).expect("next page");
        assert!(page.items.is_empty());
        assert_eq!(page.next_cursor, None);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/inventory/movements?cursor=cursor-2"), "{}", calls[0].1);
    }

    #[test]
    fn http_list_movements_denied_stays_typed_error() {
        let denied = Rec::new(403, "{\"error\":{\"code\":\"INVENTORY_SCOPE_REQUIRED\",\"message\":\"Use a branch or holding inventory or finance assignment.\"}}");
        let port = http(denied);
        assert_eq!(run(port.list_movements(None)), Err(SupplyError::Forbidden));
        let unauth = Rec::new(401, "{\"error\":{\"code\":\"UNAUTHORIZED\",\"message\":\"Sign in.\"}}");
        let port = http(unauth);
        assert_eq!(run(port.list_movements(None)), Err(SupplyError::Unauthorized));
    }

    #[test]
    fn http_detail_kind_not_found_is_none_and_generic_404_stays_error() {
        let kind = Rec::new(404, "{\"error\":{\"code\":\"INVENTORY_AVAILABILITY_NOT_FOUND\",\"message\":\"Stock position not found in this workspace.\"}}");
        let port = http(kind);
        assert_eq!(run(port.get_availability_detail("warehouse-1", "product-1")).expect("none"), None);
        let kind = Rec::new(404, "{\"error\":{\"code\":\"INVENTORY_MOVEMENT_NOT_FOUND\",\"message\":\"Inventory movement not found in this workspace.\"}}");
        let port = http(kind);
        assert_eq!(run(port.get_movement("movement-1")).expect("none"), None);
        let generic = Rec::new(404, "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}");
        let port = http(generic);
        assert_eq!(run(port.get_availability_detail("warehouse-1", "product-1")), Err(SupplyError::NotFound));
        let generic = Rec::new(404, "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}");
        let port = http(generic);
        assert_eq!(run(port.get_movement("movement-1")), Err(SupplyError::NotFound));
    }

    #[test]
    fn http_detail_denied_and_malformed_stay_errors() {
        let denied = Rec::new(403, "{\"error\":{\"code\":\"INVENTORY_SCOPE_REQUIRED\",\"message\":\"Use a branch or holding inventory or finance assignment.\"}}");
        let port = http(denied);
        assert_eq!(run(port.get_availability_detail("warehouse-1", "product-1")), Err(SupplyError::Forbidden));
        let denied = Rec::new(403, "{\"error\":{\"code\":\"INVENTORY_SCOPE_REQUIRED\",\"message\":\"Use a branch or holding inventory or finance assignment.\"}}");
        let port = http(denied);
        assert_eq!(run(port.get_movement("movement-1")), Err(SupplyError::Forbidden));
        let malformed = Rec::new(200, "{\"data\":{\"warehouseId\":\"warehouse-1\"}}");
        let port = http(malformed);
        assert!(matches!(run(port.get_availability_detail("warehouse-1", "product-1")), Err(SupplyError::Unavailable(_))));
        let mismatch = Rec::new(200, &movement_body().replace("movement-1", "movement-2"));
        let port = http(mismatch);
        assert!(matches!(run(port.get_movement("movement-1")), Err(SupplyError::Unavailable(_))));
    }

    fn transit_detail_body() -> String {
        serde_json::json!({
            "data": {
                "transit": {
                    "id": "transit-1", "number": "TR-1", "status": "in_transit",
                    "version": 2, "transfer_id": "transfer-1",
                    "source_name": "Main warehouse", "target_name": "Spare warehouse",
                    "due_date": "2026-12-20", "currency": "THB",
                    "dispatch_date": "2026-12-18", "tracking_reference": "TRK-1",
                    "pending_losses": 0, "receivable_count": 0
                },
                "lines": [{
                    "id": "line-1", "transit_id": "transit-1",
                    "product_id": "product-1", "sku": "SKU-1",
                    "name": "Widget", "tracking_mode": "none",
                    "quantity_milli": 1000, "received_milli": 0, "lost_milli": 0,
                    "pending_loss_milli": 0, "value_minor": 100, "settled_value_minor": 0
                }],
                "lots": [{
                    "id": "lot-1", "transit_line_id": "line-1",
                    "lot_code": null, "serial_number": null, "expiry_date": null,
                    "quantity_milli": 1000, "received_milli": 0, "lost_milli": 0,
                    "pending_loss_milli": 0
                }],
                "events": [{
                    "id": "event-1", "transit_id": "transit-1", "kind": "dispatch", "line_id": null,
                    "quantity_milli": 0, "movement_date": "2026-12-18",
                    "evidence": "Dispatched from Main warehouse",
                    "actor_id": "user-1", "proposal_id": null, "resolution": null
                }]
            }
        })
        .to_string()
    }

    #[test]
    fn http_transit_detail_children_stay_scoped_to_lines() {
        let good = http(Rec::new(200, &transit_detail_body()));
        let detail = run(good.get_transit_detail("transit-1"))
            .expect("detail")
            .expect("some");
        assert_eq!(detail.lots.len(), 1);
        assert_eq!(detail.events.len(), 1);
        let orphan_lot = http(Rec::new(
            200,
            &transit_detail_body().replace(
                "\"transit_line_id\":\"line-1\"",
                "\"transit_line_id\":\"line-9\"",
            ),
        ));
        assert!(matches!(
            run(orphan_lot.get_transit_detail("transit-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let orphan_event = http(Rec::new(
            200,
            &transit_detail_body().replace("\"line_id\":null", "\"line_id\":\"line-9\""),
        ));
        assert!(matches!(
            run(orphan_event.get_transit_detail("transit-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut foreign_line: Value =
            serde_json::from_str(&transit_detail_body()).expect("body");
        foreign_line["data"]["lines"][0]["transit_id"] = serde_json::json!("transit-9");
        let foreign_line = http(Rec::new(200, &foreign_line.to_string()));
        assert!(matches!(
            run(foreign_line.get_transit_detail("transit-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut foreign_event: Value =
            serde_json::from_str(&transit_detail_body()).expect("body");
        foreign_event["data"]["events"][0]["transit_id"] = serde_json::json!("transit-9");
        let foreign_event = http(Rec::new(200, &foreign_event.to_string()));
        assert!(matches!(
            run(foreign_event.get_transit_detail("transit-1")),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn http_list_transits_rows_stay_in_context_company() {
        let row = |company: Option<&str>| {
            let mut row = serde_json::json!({
                "id": "transit-1", "number": "TR-1", "status": "in_transit",
                "version": 2, "transfer_id": "transfer-1",
                "source_name": "Main warehouse", "target_name": "Spare warehouse",
                "due_date": "2026-12-20", "currency": "THB",
                "dispatch_date": "2026-12-18", "tracking_reference": "TRK-1",
                "pending_losses": 0, "receivable_count": 0
            });
            if let Some(company) = company {
                row["company_id"] = serde_json::json!(company);
            }
            serde_json::json!({ "data": [row] }).to_string()
        };
        let good = http(Rec::new(200, &row(Some("co1"))));
        let page = run(good.list_transits()).expect("transit page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "transit-1");
        let alien = http(Rec::new(200, &row(Some("co2"))));
        assert!(matches!(
            run(alien.list_transits()),
            Err(SupplyError::Unavailable(_))
        ));
        let unstamped = http(Rec::new(200, &row(None)));
        assert!(matches!(
            run(unstamped.list_transits()),
            Err(SupplyError::Unavailable(_))
        ));
    }

    fn landed_detail_body() -> String {
        serde_json::json!({
            "data": {
                "cost": {
                    "id": "landed-1", "number": "LC-1", "status": "submitted",
                    "version": 1, "fulfillment_id": "fulfillment-1",
                    "fulfillment_number": "FR-1", "order_id": "order-1",
                    "order_number": "PO-1", "cost_date": "2026-12-01",
                    "description": "Freight charges", "allocation_method": "quantity",
                    "amount_minor": 5000, "currency": "THB",
                    "credit_account_id": "account-1", "warehouse_name": "Main warehouse"
                },
                "lines": [{
                    "id": "lline-1", "landed_cost_id": "landed-1",
                    "product_id": "product-1", "sku": "SKU-1", "name": "Widget",
                    "unit": "pcs", "tracking_mode": "none",
                    "quantity_milli": 1000, "receipt_value_minor": 4000,
                    "allocated_minor": 500
                }],
                "lots": [{
                    "id": "llot-1", "landed_cost_line_id": "lline-1",
                    "lot_id": "lot-1", "lot_code": "LOT-1", "serial_number": null,
                    "quantity_milli": 1000, "receipt_value_minor": 4000,
                    "allocated_minor": 500
                }],
                "events": [{
                    "id": "levent-1", "landed_cost_id": "landed-1",
                    "action": "created", "actor_id": "user-1",
                    "reason": "Created", "created_at": 1700000000000_i64
                }]
            }
        })
        .to_string()
    }

    #[test]
    fn http_landed_detail_children_stay_scoped_to_cost() {
        let good = http(Rec::new(200, &landed_detail_body()));
        let detail = run(good.get_landed_cost_detail("landed-1"))
            .expect("detail")
            .expect("some");
        assert_eq!(detail.lines.len(), 1);
        assert_eq!(detail.lots.len(), 1);
        assert_eq!(detail.events.len(), 1);
        assert_eq!(detail.lots[0].receipt_value_minor, 4000);
        assert_eq!(detail.events[0].created_at, 1700000000000);
        let mut other_line: Value =
            serde_json::from_str(&landed_detail_body()).expect("body");
        other_line["data"]["lines"][0]["landed_cost_id"] = serde_json::json!("landed-9");
        let port = http(Rec::new(200, &other_line.to_string()));
        assert!(matches!(
            run(port.get_landed_cost_detail("landed-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut other_lot: Value =
            serde_json::from_str(&landed_detail_body()).expect("body");
        other_lot["data"]["lots"][0]["landed_cost_line_id"] = serde_json::json!("lline-9");
        let port = http(Rec::new(200, &other_lot.to_string()));
        assert!(matches!(
            run(port.get_landed_cost_detail("landed-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut other_event: Value =
            serde_json::from_str(&landed_detail_body()).expect("body");
        other_event["data"]["events"][0]["landed_cost_id"] = serde_json::json!("landed-9");
        let port = http(Rec::new(200, &other_event.to_string()));
        assert!(matches!(
            run(port.get_landed_cost_detail("landed-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut no_receipt: Value =
            serde_json::from_str(&landed_detail_body()).expect("body");
        no_receipt["data"]["lots"][0]
            .as_object_mut()
            .expect("object")
            .remove("receipt_value_minor");
        let port = http(Rec::new(200, &no_receipt.to_string()));
        assert!(matches!(
            run(port.get_landed_cost_detail("landed-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut neg_receipt: Value =
            serde_json::from_str(&landed_detail_body()).expect("body");
        neg_receipt["data"]["lots"][0]["receipt_value_minor"] = serde_json::json!(-1);
        let port = http(Rec::new(200, &neg_receipt.to_string()));
        assert!(matches!(
            run(port.get_landed_cost_detail("landed-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut no_created: Value =
            serde_json::from_str(&landed_detail_body()).expect("body");
        no_created["data"]["events"][0]
            .as_object_mut()
            .expect("object")
            .remove("created_at");
        let port = http(Rec::new(200, &no_created.to_string()));
        assert!(matches!(
            run(port.get_landed_cost_detail("landed-1")),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn quality_detail_metrics_stay_scoped_to_hold_spec() {
        let metric = serde_json::json!({
            "id": "metric-1", "specId": "spec-1", "code": "DROP",
            "label": "Drop test", "unit": "m", "minimum": null,
            "maximum": null, "ordinal": 1
        });
        let hold = serde_json::json!({
            "id": "hold-1", "status": "held", "warehouseId": "warehouse-1",
            "productId": "product-1", "reason": "Damaged packaging",
            "dueDate": "2027-01-01", "version": 1, "specId": "spec-1",
            "decision": {
                "canInspect": true, "canRelease": false, "canCancel": true,
                "canReviewCancellation": false, "canDisposition": false
            }
        });
        let good = serde_json::json!({
            "hold": hold.clone(), "inspections": [], "specMetrics": [metric.clone()]
        });
        assert_eq!(quality_detail_of(&good).expect("detail").spec_metrics.len(), 1);
        let mut other = metric.clone();
        other["specId"] = serde_json::json!("spec-2");
        let bad = serde_json::json!({
            "hold": hold.clone(), "inspections": [], "specMetrics": [other]
        });
        assert!(matches!(
            quality_detail_of(&bad),
            Err(SupplyError::Unavailable(_))
        ));
        let mut no_spec = hold.clone();
        no_spec
            .as_object_mut()
            .expect("hold object")
            .remove("specId");
        let orphan = serde_json::json!({
            "hold": no_spec, "inspections": [], "specMetrics": [metric]
        });
        assert!(matches!(
            quality_detail_of(&orphan),
            Err(SupplyError::Unavailable(_))
        ));
        let bare = serde_json::json!({
            "hold": hold, "inspections": [], "specMetrics": []
        });
        assert!(quality_detail_of(&bare).is_ok());
    }

    #[test]
    fn quality_detail_inspections_stay_scoped_to_hold() {
        let hold = serde_json::json!({
            "id": "hold-1", "status": "held", "warehouseId": "warehouse-1",
            "productId": "product-1", "reason": "Damaged packaging",
            "dueDate": "2027-01-01", "version": 1,
            "decision": {
                "canInspect": true, "canRelease": false, "canCancel": true,
                "canReviewCancellation": false, "canDisposition": false
            }
        });
        let inspection = |hold_id: Option<&str>| {
            let mut row = serde_json::json!({
                "id": "inspection-1", "result": "pass", "evidence": "Checked seals",
                "inspectedBy": "user-1"
            });
            if let Some(value) = hold_id {
                row["holdId"] = serde_json::json!(value);
            }
            row
        };
        let own = serde_json::json!({
            "hold": hold.clone(), "inspections": [inspection(Some("hold-1"))],
            "specMetrics": []
        });
        assert_eq!(quality_detail_of(&own).expect("detail").inspections.len(), 1);
        let alien = serde_json::json!({
            "hold": hold.clone(), "inspections": [inspection(Some("hold-9"))],
            "specMetrics": []
        });
        assert!(matches!(
            quality_detail_of(&alien),
            Err(SupplyError::Unavailable(_))
        ));
        let unstamped = serde_json::json!({
            "hold": hold, "inspections": [inspection(None)], "specMetrics": []
        });
        assert!(matches!(
            quality_detail_of(&unstamped),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn http_scoped_lists_reject_duplicate_rows() {
        let landed_row = serde_json::json!({
            "id": "landed-1", "company_id": "co1", "number": "LC-1", "status": "submitted",
            "version": 1, "fulfillment_id": "fulfillment-1",
            "cost_date": "2026-12-01", "description": "Freight charges",
            "allocation_method": "quantity", "amount_minor": 5000,
            "currency": "THB", "credit_account_id": "account-1"
        });
        let dup = serde_json::json!({"data": [landed_row.clone(), landed_row.clone()]})
            .to_string();
        let port = http(Rec::new(200, &dup));
        assert!(matches!(
            run(port.list_landed_for_order("order-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let single = serde_json::json!({"data": [landed_row]}).to_string();
        let port = http(Rec::new(200, &single));
        assert_eq!(
            run(port.list_landed_for_order("order-1")).expect("list").len(),
            1
        );
        let reorder_row = serde_json::json!({
            "id": "reorder-1", "warehouse_id": "warehouse-1",
            "product_id": "product-1", "branch_id": "branch-1",
            "requested_by": "user-1", "version": 1,
            "current_reorder_point_milli": null,
            "proposed_reorder_point_milli": "5000", "retired_at": null
        });
        let dup = serde_json::json!({"data": [reorder_row.clone(), reorder_row.clone()]})
            .to_string();
        let port = http(Rec::new(200, &dup));
        assert!(matches!(
            run(port.list_reorder_policies()),
            Err(SupplyError::Unavailable(_))
        ));
        let single = serde_json::json!({"data": [reorder_row]}).to_string();
        let port = http(Rec::new(200, &single));
        assert_eq!(
            run(port.list_reorder_policies()).expect("list").items.len(),
            1
        );
    }

    #[test]
    fn http_landed_for_order_rejects_other_order_row() {
        let base = serde_json::json!({
            "id": "landed-1", "company_id": "co1", "number": "LC-1", "status": "submitted",
            "version": 1, "fulfillment_id": "fulfillment-1",
            "cost_date": "2026-12-01", "description": "Freight charges",
            "allocation_method": "quantity", "amount_minor": 5000,
            "currency": "THB", "credit_account_id": "account-1"
        });
        let mut other = base.clone();
        other["order_id"] = serde_json::json!("order-9");
        let body = serde_json::json!({"data": [other]}).to_string();
        let port = http(Rec::new(200, &body));
        assert!(matches!(
            run(port.list_landed_for_order("order-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut own = base.clone();
        own["order_id"] = serde_json::json!("order-1");
        let body = serde_json::json!({"data": [own]}).to_string();
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.list_landed_for_order("order-1")).expect("list").len(),
            1
        );
        let body = serde_json::json!({"data": [base.clone()]}).to_string();
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.list_landed_for_order("order-1")).expect("list").len(),
            1
        );
        let mut alien = base;
        alien["company_id"] = serde_json::json!("co2");
        let body = serde_json::json!({"data": [alien]}).to_string();
        let port = http(Rec::new(200, &body));
        assert!(matches!(
            run(port.list_landed_for_order("order-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut unstamped = own.clone();
        unstamped
            .as_object_mut()
            .expect("row")
            .remove("company_id");
        let body = serde_json::json!({"data": [unstamped]}).to_string();
        let port = http(Rec::new(200, &body));
        assert!(matches!(
            run(port.list_landed_for_order("order-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut null_company = own.clone();
        null_company["company_id"] = serde_json::Value::Null;
        let body = serde_json::json!({"data": [null_company]}).to_string();
        let port = http(Rec::new(200, &body));
        assert!(matches!(
            run(port.list_landed_for_order("order-1")),
            Err(SupplyError::Unavailable(_))
        ));
        let mut numeric_company = own;
        numeric_company["company_id"] = serde_json::json!(1);
        let body = serde_json::json!({"data": [numeric_company]}).to_string();
        let port = http(Rec::new(200, &body));
        assert!(matches!(
            run(port.list_landed_for_order("order-1")),
            Err(SupplyError::Unavailable(_))
        ));
    }

    fn warehouse_save_input() -> WarehouseSaveInput {
        WarehouseSaveInput {
            code: "WH1".to_owned(),
            name: "Main warehouse".to_owned(),
            branch_id: "branch-1".to_owned(),
            status: "active".to_owned(),
            expected_version: None,
        }
    }

    #[test]
    fn warehouse_of_parses_strict_rows_only() {
        let good = serde_json::json!({
            "id": "warehouse-1", "company_id": "co-1", "branch_id": "branch-1",
            "code": "WH1", "name": "Main warehouse", "status": "active", "version": 2
        });
        let item = warehouse_of(&good).expect("good warehouse row");
        assert_eq!(item.code, "WH1");
        assert_eq!(item.branch_id, "branch-1");
        assert_eq!(item.version, 2);
        let archived = serde_json::json!({
            "id": "warehouse-2", "branch_id": " b ", "code": "WH2",
            "name": "Spare warehouse", "status": "archived", "version": 1
        });
        assert_eq!(warehouse_of(&archived).expect("archived row").branch_id, " b ");
        let mut short_code = good.clone();
        short_code["code"] = serde_json::json!("W");
        assert!(warehouse_of(&short_code).is_none());
        let mut short_name = good.clone();
        short_name["name"] = serde_json::json!("M");
        assert!(warehouse_of(&short_name).is_none());
        let mut empty_branch = good.clone();
        empty_branch["branch_id"] = serde_json::json!("");
        assert!(warehouse_of(&empty_branch).is_none());
        let mut control_branch = good.clone();
        control_branch["branch_id"] = serde_json::json!("bra\nnch");
        assert!(warehouse_of(&control_branch).is_none());
        let mut blocked = good.clone();
        blocked["status"] = serde_json::json!("blocked");
        assert!(warehouse_of(&blocked).is_none());
        let mut stale = good.clone();
        stale["version"] = serde_json::json!(0);
        assert!(warehouse_of(&stale).is_none());
        let mut bad_id = good;
        bad_id["id"] = serde_json::json!("bad id");
        assert!(warehouse_of(&bad_id).is_none());
    }

    #[test]
    fn warehouse_save_body_and_receipt_match() {
        let key = "supply-warehouse-0123456789abcdef0123456789abcdef-1";
        let input = warehouse_save_input();
        let body = warehouse_save_body(&input, key).expect("create body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["code"], "WH1");
        assert_eq!(value["name"], "Main warehouse");
        assert_eq!(value["branchId"], "branch-1");
        assert_eq!(value["status"], "active");
        assert!(value.get("expectedVersion").is_none());
        assert_eq!(value.as_object().map(|object| object.len()), Some(4));
        let mut revise = input.clone();
        revise.expected_version = Some(2);
        revise.branch_id = " b ".to_owned();
        let body = warehouse_save_body(&revise, key).expect("revise body");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["expectedVersion"], 2);
        assert_eq!(value["branchId"], " b ");
        assert_eq!(value.as_object().map(|object| object.len()), Some(5));
        let good = serde_json::json!({ "id": format!("warehouses-{key}"), "version": 1 });
        let receipt =
            warehouse_save_receipt_of(&good, &format!("warehouses-{key}"), 1).expect("receipt");
        assert_eq!(receipt.version, 1);
        let wrong_id = serde_json::json!({ "id": "warehouse-9", "version": 1 });
        assert!(warehouse_save_receipt_of(&wrong_id, &format!("warehouses-{key}"), 1).is_err());
        let wrong_version = serde_json::json!({ "id": "warehouse-1", "version": 2 });
        assert!(warehouse_save_receipt_of(&wrong_version, "warehouse-1", 3).is_err());
        let mut stale = revise.clone();
        stale.expected_version = Some(0);
        assert!(warehouse_save_body(&stale, key).is_err());
        let mut short_code = input.clone();
        short_code.code = "W".to_owned();
        assert!(matches!(
            warehouse_save_body(&short_code, key),
            Err(SupplyError::Invalid(_))
        ));
        let mut empty_branch = input.clone();
        empty_branch.branch_id = String::new();
        assert!(warehouse_save_body(&empty_branch, key).is_err());
        let mut bad_status = input.clone();
        bad_status.status = "blocked".to_owned();
        assert!(warehouse_save_body(&bad_status, key).is_err());
        assert!(warehouse_save_body(&input, "x").is_err());
    }

    #[test]
    fn http_detail_invalid_ids_stay_local_without_transport() {
        let rec = Rec::new(200, &availability_body());
        let port = http(rec.clone());
        assert!(matches!(run(port.get_availability_detail("bad id", "product-1")), Err(SupplyError::Invalid(_))));
        assert!(matches!(run(port.get_availability_detail("warehouse-1", "")), Err(SupplyError::Invalid(_))));
        assert!(matches!(run(port.get_movement("a/b")), Err(SupplyError::Invalid(_))));
        assert!(rec.calls().is_empty());
    }

    #[derive(Clone)]
    struct PostRec {
        log: std::sync::Arc<
            std::sync::Mutex<Vec<(String, String, Vec<(String, String)>, String)>>,
        >,
        reply: std::sync::Arc<Result<(u16, String), String>>,
    }

    impl PostRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                reply: std::sync::Arc::new(Ok((status, body.to_owned()))),
            }
        }

        fn down(message: &str) -> Self {
            Self {
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                reply: std::sync::Arc::new(Err(message.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }

        fn reply(&self) -> Result<TransportResponse, String> {
            match self.reply.as_ref() {
                Ok((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }
    }

    impl Transport for PostRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            self.reply()
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.reply()
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected patch".to_owned())
        }
    }

    #[derive(Clone)]
    struct SeqRec {
        log: std::sync::Arc<
            std::sync::Mutex<Vec<(String, String, Vec<(String, String)>, String)>>,
        >,
        queue: std::sync::Arc<
            std::sync::Mutex<std::collections::VecDeque<Result<(u16, String), String>>>,
        >,
    }

    impl SeqRec {
        fn new(replies: Vec<Result<(u16, &str), &str>>) -> Self {
            Self {
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                queue: std::sync::Arc::new(std::sync::Mutex::new(
                    replies
                        .into_iter()
                        .map(|reply| {
                            reply
                                .map(|(status, body)| (status, body.to_owned()))
                                .map_err(|message| message.to_owned())
                        })
                        .collect(),
                )),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for SeqRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            let next = self
                .queue
                .lock()
                .expect("queue lock")
                .pop_front()
                .unwrap_or_else(|| Err("no reply queued".to_owned()));
            next.map(|(status, body)| TransportResponse { status, body })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            let next = self
                .queue
                .lock()
                .expect("queue lock")
                .pop_front()
                .unwrap_or_else(|| Err("no reply queued".to_owned()));
            next.map(|(status, body)| TransportResponse { status, body })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected patch".to_owned())
        }
    }

    fn seq_http(transport: SeqRec) -> HttpSupplyPort<SeqRec> {
        HttpSupplyPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            transport,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn rfq_detail_body(id: &str, version: i64) -> String {
        format!(
            "{{\"data\":{{\"rfq\":{{\"id\":\"{id}\",\"title\":\"Restock widgets\",\"status\":\"collecting\",\"currency\":\"THB\",\"needed_date\":\"2026-12-31\",\"version\":{version},\"selected_offer_id\":null}},\"lines\":[],\"offers\":[],\"offerLines\":[],\"events\":[],\"current\":[],\"sourceBlocked\":false,\"canPrepare\":true,\"canApprove\":false,\"canCancel\":true}}}}"
        )
    }

    #[test]
    fn http_create_rfq_readback_failure_stays_unknown_outcome() {
        let key = "supply-rfq-0123456789abcdef0123456789abcdef-1";
        let id = format!("rfq-{key}");
        let input = RfqCreateInput {
            title: "Restock widgets".to_owned(),
            warehouse_id: "warehouse-1".to_owned(),
            needed_date: "2026-12-31".to_owned(),
            demand_evidence: "Demand evidence".to_owned(),
            lines: vec![RfqCreateLine {
                product_id: "product-1".to_owned(),
                quantity: "2".to_owned(),
            }],
        };
        let ack = format!("{{\"data\":{{\"id\":\"{id}\",\"version\":1}}}}");
        let saved = "Saved, but the quotation request could not be re-read. Refresh requests before continuing.";

        let ok_rec = SeqRec::new(vec![
            Ok((200, ack.as_str())),
            Ok((200, rfq_detail_body(&id, 1).as_str())),
        ]);
        let port = seq_http(ok_rec.clone());
        let receipt = run(port.create_rfq(&input, key)).expect("rfq receipt");
        assert_eq!(receipt.id, id);
        assert_eq!(receipt.version, 1);
        let calls = ok_rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1].1.ends_with(&format!("/procurement-rfqs/{id}")));
        assert!(calls[1]
            .2
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "co1"));

        let mismatch_rec = SeqRec::new(vec![
            Ok((200, ack.as_str())),
            Ok((200, rfq_detail_body(&id, 2).as_str())),
        ]);
        assert_eq!(
            run(seq_http(mismatch_rec).create_rfq(&input, key)),
            Err(SupplyError::Unavailable(saved.to_owned()))
        );

        let missing_rec = SeqRec::new(vec![
            Ok((200, ack.as_str())),
            Ok((
                404,
                "{\"error\":{\"code\":\"RFQ_NOT_FOUND\",\"message\":\"missing\"}}",
            )),
        ]);
        assert_eq!(
            run(seq_http(missing_rec).create_rfq(&input, key)),
            Err(SupplyError::Unavailable(saved.to_owned()))
        );

        let down_rec = SeqRec::new(vec![
            Ok((200, ack.as_str())),
            Err("socket reset"),
        ]);
        assert_eq!(
            run(seq_http(down_rec).create_rfq(&input, key)),
            Err(SupplyError::Unavailable(saved.to_owned()))
        );

        let wrong_ack = "{\"data\":{\"id\":\"rfq-other\",\"version\":1}}";
        let wrong_rec = SeqRec::new(vec![Ok((200, wrong_ack))]);
        assert!(matches!(
            run(seq_http(wrong_rec.clone()).create_rfq(&input, key)),
            Err(SupplyError::Unavailable(_))
        ));
        assert_eq!(wrong_rec.calls().len(), 1);

        let post_down = SeqRec::new(vec![Err("socket reset")]);
        assert_eq!(
            run(seq_http(post_down.clone()).create_rfq(&input, key)),
            Err(SupplyError::Unavailable("socket reset".to_owned()))
        );
        assert_eq!(post_down.calls().len(), 1);
    }

    fn post_http(transport: PostRec) -> HttpSupplyPort<PostRec> {
        HttpSupplyPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            transport,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn warehouses_overview_body() -> String {
        "{\"data\":{\"orders\":[],\"parties\":[],\"products\":[],\"warehouses\":[{\"id\":\"warehouse-1\",\"company_id\":\"co1\",\"branch_id\":\"branch-1\",\"code\":\"WH1\",\"name\":\"Main warehouse\",\"status\":\"active\",\"version\":2},{\"id\":\"warehouse-2\",\"company_id\":\"co1\",\"branch_id\":\"branch-1\",\"code\":\"WH2\",\"name\":\"Spare warehouse\",\"status\":\"archived\",\"version\":1}],\"currency\":\"THB\"}}".to_owned()
    }

    #[test]
    fn http_list_warehouses_parse_shape_and_errors() {
        let rec = PostRec::new(200, &warehouses_overview_body());
        let port = post_http(rec.clone());
        let page = run(port.list_warehouses()).expect("warehouses");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].code, "WH1");
        assert_eq!(page.items[0].branch_id, "branch-1");
        assert_eq!(page.items[1].status, "archived");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/commerce"), "{}", calls[0].1);
        let denied = PostRec::new(
            403,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}",
        );
        assert_eq!(
            run(post_http(denied).list_warehouses()),
            Err(SupplyError::Forbidden)
        );
        let missing = PostRec::new(
            200,
            "{\"data\":{\"orders\":[],\"parties\":[],\"products\":[],\"currency\":\"THB\"}}",
        );
        assert!(matches!(
            run(post_http(missing).list_warehouses()),
            Err(SupplyError::Unavailable(_))
        ));
        let duplicate = warehouses_overview_body().replace(
            "\"id\":\"warehouse-2\"",
            "\"id\":\"warehouse-1\"",
        );
        assert!(matches!(
            run(post_http(PostRec::new(200, &duplicate)).list_warehouses()),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn http_send_strips_stale_authority_headers_and_preserves_allowed() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let rec = PostRec::new(200, &warehouses_overview_body());
        let port = HttpSupplyPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("Authorization".to_owned(), "Bearer token".to_owned()),
                ("x-custom".to_owned(), "keep".to_owned()),
                ("X-ERPX-CONTEXT-COMPANY".to_owned(), "stale-co".to_owned()),
                ("x-erpx-workspace-branch".to_owned(), "stale-branch".to_owned()),
                (
                    "x-erpx-workspace-department".to_owned(),
                    "stale-dept".to_owned(),
                ),
                ("x-erpx-context-role".to_owned(), "owner".to_owned()),
                ("x-erpx-context-roles".to_owned(), "owner".to_owned()),
                (
                    "x-erpx-requested-company".to_owned(),
                    "stale-co".to_owned(),
                ),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        );
        run(port.list_warehouses()).expect("warehouses");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let sent = &calls[0].2;
        assert_eq!(values(sent, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(sent, "x-erpx-workspace-branch"), vec!["bkk"]);
        assert_eq!(values(sent, "x-erpx-workspace-department"), Vec::<&str>::new());
        assert_eq!(values(sent, "x-erpx-context-role"), Vec::<&str>::new());
        assert_eq!(values(sent, "x-erpx-context-roles"), Vec::<&str>::new());
        assert_eq!(values(sent, "x-erpx-requested-company"), Vec::<&str>::new());
        assert_eq!(values(sent, "x-erpx-context-user"), Vec::<&str>::new());
        assert_eq!(values(sent, "authorization"), vec!["Bearer token"]);
        assert_eq!(values(sent, "x-custom"), vec!["keep"]);
        assert_eq!(values(sent, "accept"), vec!["application/json"]);
    }

    #[test]
    fn http_get_post_strip_stale_context_record() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        fn stale_port<T: Transport>(rec: T) -> HttpSupplyPort<T> {
            HttpSupplyPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![
                    ("Authorization".to_owned(), "Bearer token".to_owned()),
                    ("x-custom".to_owned(), "keep".to_owned()),
                    ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-1".to_owned()),
                    ("x-erpx-context-record".to_owned(), "stale-2".to_owned()),
                    ("X-ErPx-CoNtExT-ReCoRd".to_owned(), "stale-3".to_owned()),
                    ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                ],
                rec,
            )
            .with_context(
                Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
        }
        fn check(sent: &[(String, String)]) {
            assert_eq!(values(sent, "x-erpx-context-record"), Vec::<&str>::new());
            assert_eq!(values(sent, "x-erpx-context-company"), vec!["co1"]);
            assert_eq!(values(sent, "authorization"), vec!["Bearer token"]);
            assert_eq!(values(sent, "x-custom"), vec!["keep"]);
        }

        let get_rec = PostRec::new(200, &warehouses_overview_body());
        let port = stale_port(get_rec.clone());
        run(port.list_warehouses()).expect("warehouses");
        let get_calls = get_rec.calls();
        assert_eq!(get_calls.len(), 1);
        assert_eq!(get_calls[0].0, "GET");
        check(&get_calls[0].2);

        let key = "supply-rfq-0123456789abcdef0123456789abcdef-1";
        let post_body = serde_json::json!({
            "data": { "id": format!("rfq-{key}"), "version": 1 }
        })
        .to_string();
        let detail_body = rfq_detail_body(&format!("rfq-{key}"), 1);
        let post_rec = SeqRec::new(vec![
            Ok((200, post_body.as_str())),
            Ok((200, detail_body.as_str())),
        ]);
        let input = RfqCreateInput {
            title: "Restock widgets".to_owned(),
            warehouse_id: "warehouse-1".to_owned(),
            needed_date: "2026-12-31".to_owned(),
            demand_evidence: "Demand evidence".to_owned(),
            lines: vec![RfqCreateLine {
                product_id: "product-1".to_owned(),
                quantity: "2".to_owned(),
            }],
        };
        let port = stale_port(post_rec.clone());
        let receipt = run(port.create_rfq(&input, key)).expect("rfq receipt");
        assert_eq!(receipt.id, format!("rfq-{key}"));
        let post_calls = post_rec.calls();
        assert_eq!(post_calls.len(), 2);
        assert_eq!(post_calls[0].0, "POST");
        check(&post_calls[0].2);
        assert_eq!(post_calls[1].0, "GET");
        check(&post_calls[1].2);

        let read_rec = PostRec::new(200, "{\"rows\":[]}");
        let port = stale_port(read_rec.clone());
        run(port.list_transfers()).expect("transfers");
        let read_calls = read_rec.calls();
        assert_eq!(read_calls.len(), 1);
        assert_eq!(read_calls[0].0, "POST");
        check(&read_calls[0].2);
    }

    #[test]
    fn http_transfers_reject_alien_company_rows() {
        fn port(rec: PostRec) -> HttpSupplyPort<PostRec> {
            HttpSupplyPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
                rec,
            )
            .with_context(
                Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
        }
        fn row(company: &str) -> String {
            serde_json::json!({
                "id": "tr1",
                "company_id": company,
                "number": "TR-1",
                "status": "draft",
                "version": 2,
                "transfer_date": "2027-01-20",
                "reason": "Rebalance branch stock",
                "total_value_minor": 125000,
                "currency": "THB",
                "source_warehouse_id": "wh1",
                "source_warehouse_name": "Main",
                "target_warehouse_id": "wh2",
                "target_warehouse_name": "Branch",
                "delivery_mode": "direct"
            })
            .to_string()
        }
        let own_list = format!("{{\"rows\":[{}]}}", row("co1"));
        assert_eq!(
            run(port(PostRec::new(200, &own_list)).list_transfers())
                .expect("own transfers")
                .items
                .len(),
            1
        );
        let alien_list = format!("{{\"rows\":[{}]}}", row("co2"));
        assert!(matches!(
            run(port(PostRec::new(200, &alien_list)).list_transfers()),
            Err(SupplyError::Unavailable(_))
        ));
        assert!(
            run(port(PostRec::new(200, &row("co1"))).get_transfer("tr1"))
                .expect("own transfer")
                .is_some()
        );
        assert!(matches!(
            run(port(PostRec::new(200, &row("co2"))).get_transfer("tr1")),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn scope_switch_keeps_pending_replies_separate() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        fn scoped<T: Transport>(rec: T, company: &str, branch: &str) -> HttpSupplyPort<T> {
            HttpSupplyPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
                rec,
            )
            .with_context(
                Context::new(company, "asg1", 7, 3, Some(branch.to_owned()), None)
                    .expect("context"),
            )
        }
        fn warehouses_body(id: &str, company: &str, code: &str) -> String {
            serde_json::json!({
                "data": {
                    "orders": [],
                    "parties": [],
                    "products": [],
                    "warehouses": [{
                        "id": id,
                        "company_id": company,
                        "branch_id": "branch-1",
                        "code": code,
                        "name": "Main warehouse",
                        "status": "active",
                        "version": 2
                    }],
                    "currency": "THB"
                }
            })
            .to_string()
        }

        let old_rec = PostRec::new(200, &warehouses_body("warehouse-1", "co1", "WH1"));
        let old_port = scoped(old_rec.clone(), "co1", "bkk");
        let new_rec = PostRec::new(200, &warehouses_body("warehouse-9", "co2", "WH9"));
        let new_port = scoped(new_rec.clone(), "co2", "cnx");
        let old_read = old_port.list_warehouses();
        let new_read = new_port.list_warehouses();
        let new_page = run(new_read).expect("new warehouses");
        let old_page = run(old_read).expect("old warehouses");
        assert_eq!(new_page.items[0].code, "WH9");
        assert_eq!(old_page.items[0].code, "WH1");
        let old_calls = old_rec.calls();
        let new_calls = new_rec.calls();
        assert_eq!(values(&old_calls[0].2, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&old_calls[0].2, "x-erpx-workspace-branch"), vec!["bkk"]);
        assert_eq!(values(&new_calls[0].2, "x-erpx-context-company"), vec!["co2"]);
        assert_eq!(values(&new_calls[0].2, "x-erpx-workspace-branch"), vec!["cnx"]);

        let denied_rec = PostRec::new(
            403,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"co1 detail\"}}",
        );
        let denied_port = scoped(denied_rec, "co1", "bkk");
        let denied = denied_port.list_warehouses();
        let allowed_port = scoped(
            PostRec::new(200, &warehouses_body("warehouse-9", "co2", "WH9")),
            "co2",
            "cnx",
        );
        let allowed = run(allowed_port.list_warehouses()).expect("allowed warehouses");
        assert_eq!(allowed.items[0].code, "WH9");
        assert_eq!(run(denied), Err(SupplyError::Forbidden));

        let key = "supply-rfq-0123456789abcdef0123456789abcdef-1";
        let input = RfqCreateInput {
            title: "Restock widgets".to_owned(),
            warehouse_id: "warehouse-1".to_owned(),
            needed_date: "2026-12-31".to_owned(),
            demand_evidence: "Demand evidence".to_owned(),
            lines: vec![RfqCreateLine {
                product_id: "product-1".to_owned(),
                quantity: "2".to_owned(),
            }],
        };
        let down_rec = PostRec::down("socket reset");
        let down_port = scoped(down_rec.clone(), "co1", "bkk");
        assert!(matches!(
            run(down_port.create_rfq(&input, key)),
            Err(SupplyError::Unavailable(message)) if message == "socket reset"
        ));
        let down_calls = down_rec.calls();
        assert_eq!(down_calls.len(), 1);
        assert_eq!(down_calls[0].0, "POST");
        assert_eq!(values(&down_calls[0].2, "idempotency-key"), vec![key]);
        let replay_body = serde_json::json!({
            "data": { "id": format!("rfq-{key}"), "version": 1 }
        })
        .to_string();
        let replay_detail = rfq_detail_body(&format!("rfq-{key}"), 1);
        let replay_rec = SeqRec::new(vec![
            Ok((200, replay_body.as_str())),
            Ok((200, replay_detail.as_str())),
        ]);
        let replay_port = scoped(replay_rec.clone(), "co2", "cnx");
        let receipt = run(replay_port.create_rfq(&input, key)).expect("replayed receipt");
        assert_eq!(receipt.id, format!("rfq-{key}"));
        let replay_calls = replay_rec.calls();
        assert_eq!(replay_calls.len(), 2);
        assert_eq!(replay_calls[1].0, "GET");
        assert_eq!(values(&replay_calls[1].2, "x-erpx-context-company"), vec!["co2"]);
        assert_eq!(values(&replay_calls[1].2, "x-erpx-workspace-branch"), vec!["cnx"]);
    }

    #[test]
    fn http_overview_lists_fail_closed_on_malformed_rows() {
        fn body(orders: Value, parties: Value, products: Value, warehouses: Value) -> String {
            serde_json::json!({
                "data": {
                    "orders": orders, "parties": parties, "products": products,
                    "warehouses": warehouses, "currency": "THB"
                }
            })
            .to_string()
        }
        let purchase = serde_json::json!({
            "id": "order-1", "company_id": "co1", "kind": "purchase", "number": "PO-1", "state": "confirmed",
            "version": 2, "party_name": "Acme", "warehouse_id": "wh-1",
            "currency": "THB", "order_date": "2026-12-01", "due_date": "2026-12-10",
            "subtotal_minor": 1000, "tax_minor": 70
        });
        let sales = serde_json::json!({
            "id": "order-2", "kind": "sales", "number": "SO-1", "state": "confirmed",
            "version": 1, "party_name": "Buyer", "warehouse_id": "wh-1",
            "currency": "THB", "order_date": "2026-12-01", "due_date": "2026-12-10",
            "subtotal_minor": 1000, "tax_minor": 70
        });
        let supplier = serde_json::json!({
            "id": "party-1", "kind": "supplier", "code": "SUP-1", "name": "Acme",
            "currency": "THB", "status": "active", "version": 1
        });
        let customer = serde_json::json!({
            "id": "party-2", "kind": "customer", "code": "CUS-1", "name": "Buyer",
            "currency": "THB", "status": "active", "version": 1
        });
        let product = serde_json::json!({
            "id": "prod-1", "sku": "AB-1", "name": "Widget", "unit": "each",
            "tracking_mode": "lot", "item_type": "stock", "price_minor": 990,
            "tax_bps": 700, "status": "active", "version": 2
        });
        let warehouse = serde_json::json!({
            "id": "warehouse-1", "branch_id": "branch-1", "code": "WH1",
            "name": "Main warehouse", "status": "active", "version": 2
        });
        let mixed = body(
            serde_json::json!([purchase.clone(), sales]),
            serde_json::json!([supplier.clone(), customer]),
            serde_json::json!([product.clone()]),
            serde_json::json!([warehouse.clone()]),
        );
        assert_eq!(run(post_http(PostRec::new(200, &mixed)).list_purchase_orders()).expect("orders").items.len(), 1);
        assert_eq!(run(post_http(PostRec::new(200, &mixed)).list_suppliers()).expect("suppliers").items.len(), 1);
        assert_eq!(run(post_http(PostRec::new(200, &mixed)).list_products()).expect("products").items.len(), 1);
        assert_eq!(run(post_http(PostRec::new(200, &mixed)).list_warehouses()).expect("warehouses").items.len(), 1);
        let mut bad_purchase = purchase;
        bad_purchase["order_date"] = serde_json::json!("2026-02-30");
        let bad_orders = body(serde_json::json!([bad_purchase]), serde_json::json!([]), serde_json::json!([]), serde_json::json!([]));
        assert!(matches!(
            run(post_http(PostRec::new(200, &bad_orders)).list_purchase_orders()),
            Err(SupplyError::Unavailable(_))
        ));
        let mut bad_supplier = supplier;
        bad_supplier["status"] = serde_json::json!("archived");
        let bad_parties = body(serde_json::json!([]), serde_json::json!([bad_supplier]), serde_json::json!([]), serde_json::json!([]));
        assert!(matches!(
            run(post_http(PostRec::new(200, &bad_parties)).list_suppliers()),
            Err(SupplyError::Unavailable(_))
        ));
        let mut bad_product = product;
        bad_product["status"] = serde_json::json!("blocked");
        let bad_products = body(serde_json::json!([]), serde_json::json!([]), serde_json::json!([bad_product]), serde_json::json!([]));
        assert!(matches!(
            run(post_http(PostRec::new(200, &bad_products)).list_products()),
            Err(SupplyError::Unavailable(_))
        ));
        let mut bad_warehouse = warehouse;
        bad_warehouse["status"] = serde_json::json!("pending");
        let bad_warehouses = body(serde_json::json!([]), serde_json::json!([]), serde_json::json!([]), serde_json::json!([bad_warehouse]));
        assert!(matches!(
            run(post_http(PostRec::new(200, &bad_warehouses)).list_warehouses()),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn http_list_purchase_orders_rejects_alien_company_row() {
        let row = |company: Option<Value>| {
            let mut row = serde_json::json!({
                "id": "order-1", "kind": "purchase", "number": "PO-1", "state": "confirmed",
                "version": 2, "party_name": "Acme", "warehouse_id": "wh-1",
                "currency": "THB", "order_date": "2026-12-01", "due_date": "2026-12-10",
                "subtotal_minor": 1000, "tax_minor": 70
            });
            if let Some(company) = company {
                row["company_id"] = company;
            }
            serde_json::json!({
                "data": {
                    "orders": [row], "parties": [], "products": [],
                    "warehouses": [], "currency": "THB"
                }
            })
            .to_string()
        };
        assert_eq!(
            run(post_http(PostRec::new(200, &row(Some(serde_json::json!("co1"))))).list_purchase_orders())
                .expect("orders")
                .items
                .len(),
            1
        );
        assert!(matches!(
            run(post_http(PostRec::new(200, &row(Some(serde_json::json!("co2"))))).list_purchase_orders()),
            Err(SupplyError::Unavailable(_))
        ));
        assert!(matches!(
            run(post_http(PostRec::new(200, &row(None))).list_purchase_orders()),
            Err(SupplyError::Unavailable(_))
        ));
        assert!(matches!(
            run(post_http(PostRec::new(200, &row(Some(Value::Null)))).list_purchase_orders()),
            Err(SupplyError::Unavailable(_))
        ));
        assert!(matches!(
            run(post_http(PostRec::new(200, &row(Some(serde_json::json!(1))))).list_purchase_orders()),
            Err(SupplyError::Unavailable(_))
        ));
    }

    #[test]
    fn http_save_warehouse_create_and_revise_shape_and_receipt() {
        let key = "supply-warehouse-0123456789abcdef0123456789abcdef-1";
        let create_body = format!(
            "{{\"data\":{{\"id\":\"warehouses-{key}\",\"version\":1}}}}"
        );
        let rec = PostRec::new(200, &create_body);
        let port = post_http(rec.clone());
        let receipt = run(port.save_warehouse(None, &warehouse_save_input(), key))
            .expect("create warehouse");
        assert_eq!(receipt.id, format!("warehouses-{key}"));
        assert_eq!(receipt.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0].1.ends_with("/commerce/warehouses"),
            "{}",
            calls[0].1
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == key));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["code"], "WH1");
        assert_eq!(sent["branchId"], "branch-1");
        assert_eq!(sent["status"], "active");
        assert!(sent.get("expectedVersion").is_none());
        let mut revise = warehouse_save_input();
        revise.expected_version = Some(2);
        revise.name = "Main warehouse west".to_owned();
        let rec = PostRec::new(
            200,
            "{\"data\":{\"id\":\"warehouse-1\",\"version\":3}}",
        );
        let port = post_http(rec.clone());
        let receipt = run(port.save_warehouse(Some("warehouse-1"), &revise, key))
            .expect("revise warehouse");
        assert_eq!(receipt.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].1.ends_with("/commerce/warehouses/warehouse-1"),
            "{}",
            calls[0].1
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["name"], "Main warehouse west");
    }

    #[test]
    fn http_save_warehouse_validation_forbidden_and_unknown_stay_distinct() {
        let key = "supply-warehouse-0123456789abcdef0123456789abcdef-1";
        let idle = PostRec::new(200, "{}");
        let port = post_http(idle.clone());
        let mut bad_code = warehouse_save_input();
        bad_code.code = "W".to_owned();
        assert!(matches!(
            run(port.save_warehouse(None, &bad_code, key)),
            Err(SupplyError::Invalid(_))
        ));
        let mut empty_branch = warehouse_save_input();
        empty_branch.branch_id = String::new();
        assert!(matches!(
            run(port.save_warehouse(None, &empty_branch, key)),
            Err(SupplyError::Invalid(_))
        ));
        let mut versioned_create = warehouse_save_input();
        versioned_create.expected_version = Some(1);
        assert!(matches!(
            run(port.save_warehouse(None, &versioned_create, key)),
            Err(SupplyError::Invalid(_))
        ));
        assert!(matches!(
            run(port.save_warehouse(Some("warehouse-1"), &warehouse_save_input(), key)),
            Err(SupplyError::Invalid(_))
        ));
        assert!(idle.calls().is_empty());
        let denied = PostRec::new(
            403,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Denied.\"}}",
        );
        assert_eq!(
            run(post_http(denied).save_warehouse(None, &warehouse_save_input(), key)),
            Err(SupplyError::Forbidden)
        );
        let conflict = PostRec::new(
            409,
            "{\"error\":{\"code\":\"WAREHOUSE_BRANCH_INVALID\",\"message\":\"Choose an active branch in this company.\"}}",
        );
        assert!(matches!(
            run(post_http(conflict).save_warehouse(None, &warehouse_save_input(), key)),
            Err(SupplyError::Conflict { code: Some(code), .. }) if code == "WAREHOUSE_BRANCH_INVALID"
        ));
        let down = PostRec::down("connection refused");
        assert!(matches!(
            run(post_http(down).save_warehouse(None, &warehouse_save_input(), key)),
            Err(SupplyError::Unavailable(_))
        ));
        let wrong_receipt = PostRec::new(
            200,
            "{\"data\":{\"id\":\"warehouse-9\",\"version\":1}}",
        );
        assert!(matches!(
            run(post_http(wrong_receipt).save_warehouse(None, &warehouse_save_input(), key)),
            Err(SupplyError::Unavailable(_))
        ));
    }

    fn receipt_input() -> ReceiptInput {
        ReceiptInput {
            expected_version: 3,
            date: "2026-12-05".to_owned(),
            lines: vec![ReceiptLineInput {
                line_id: "line-1".to_owned(),
                quantity: "2.5".to_owned(),
                allocations: vec![ReceiptAllocationInput {
                    lot_code: Some("LOT-1".to_owned()),
                    serial_number: None,
                    quantity: "2.5".to_owned(),
                    disposition: "available".to_owned(),
                    quarantine_reason: None,
                    quarantine_due_date: None,
                    manufactured_date: Some("2026-11-01".to_owned()),
                    expiry_date: None,
                }],
            }],
        }
    }

    #[test]
    fn receipt_posting_requires_canonical_line_order_quantity_and_total() {
        let mut input = receipt_input();
        let mut second = input.lines[0].clone();
        second.line_id = "line-2".into();
        input.lines.push(second);
        let mut receipt = ReceiptReceipt {
            order_id: "order-1".into(),
            fulfillment_id: "delivery-supply-receipt-test-1".into(),
            state: "fulfilled".into(),
            version: 4,
            total_value_minor: 6000,
            lines: input.lines.iter().map(|line| ReceiptLineReceipt {
                line_id: line.line_id.clone(),
                quantity_milli: 2500,
                value_minor: 3000,
            }).collect(),
        };
        let key = "supply-receipt-test-1";
        assert!(receipt.binds_posting(&input, key));
        assert!(!receipt.binds_posting(&input, "supply-receipt-test-2"));
        receipt.lines.swap(0, 1);
        assert!(!receipt.binds_posting(&input, key));
        receipt.lines.swap(0, 1);
        receipt.lines[1].quantity_milli += 1;
        assert!(!receipt.binds_posting(&input, key));
        receipt.lines[1].quantity_milli -= 1;
        receipt.lines[1].value_minor += 1;
        assert!(!receipt.binds_posting(&input, key));
    }

    #[test]
    fn receipt_milli_bounds() {
        assert_eq!(receipt_milli("1"), Some(1000));
        assert_eq!(receipt_milli("1.5"), Some(1500));
        assert_eq!(receipt_milli("0.001"), Some(1));
        assert_eq!(receipt_milli("0"), None);
        assert_eq!(receipt_milli("1.0001"), None);
        assert_eq!(receipt_milli(".5"), None);
        assert_eq!(receipt_milli("-1"), None);
        assert_eq!(receipt_milli("9007199254740991"), None);
    }

    #[test]
    fn receipt_body_and_receipt_match() {
        let key = "supply-receipt-0123456789abcdef0123456789abcdef-1";
        let input = receipt_input();
        let body = receipt_body(&input, key).expect("valid receipt");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(value["expectedVersion"], 3);
        assert_eq!(value["date"], "2026-12-05");
        assert_eq!(value["lines"][0]["lineId"], "line-1");
        assert_eq!(value["lines"][0]["quantity"], "2.5");
        assert_eq!(value["lines"][0]["allocations"][0]["lotCode"], "LOT-1");
        assert_eq!(value["lines"][0]["allocations"][0]["disposition"], "available");
        assert!(value.get("completionMode").is_none());
        let good = serde_json::json!({
            "orderId": "order-1",
            "fulfillmentId": "delivery-1",
            "state": "partially_fulfilled",
            "version": 4,
            "totalValueMinor": 3125,
            "lines": [{"lineId": "line-1", "quantityMilli": 2500, "valueMinor": 3125}],
        });
        let receipt = receipt_receipt_of(&good, "order-1", &input).expect("receipt");
        assert_eq!(receipt.version, 4);
        assert_eq!(receipt.lines[0].quantity_milli, 2500);
        let mut wrong_total = good.clone();
        wrong_total["totalValueMinor"] = Value::from(1);
        assert!(receipt_receipt_of(&wrong_total, "order-1", &input).is_err());
        let mut wrong_version = good.clone();
        wrong_version["version"] = Value::from(9);
        assert!(receipt_receipt_of(&wrong_version, "order-1", &input).is_err());
        let mut no_lines = receipt_input();
        no_lines.lines.clear();
        assert!(receipt_body(&no_lines, key).is_err());
        let mut serial = receipt_input();
        serial.lines[0].allocations[0].lot_code = None;
        serial.lines[0].allocations[0].serial_number = Some("SN-1".to_owned());
        assert!(receipt_body(&serial, key).is_err());
        let mut quarantined = receipt_input();
        quarantined.lines[0].allocations[0].disposition = "quarantine".to_owned();
        assert!(receipt_body(&quarantined, key).is_err());
        quarantined.lines[0].allocations[0].quarantine_reason =
            Some("Damaged carton".to_owned());
        quarantined.lines[0].allocations[0].quarantine_due_date =
            Some("2026-12-20".to_owned());
        let body = receipt_body(&quarantined, key).expect("quarantine receipt");
        let value: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(
            value["lines"][0]["allocations"][0]["quarantineReason"],
            "Damaged carton"
        );
    }

    #[test]
    fn receipt_source_parse_and_mismatch() {
        let good = serde_json::json!({
            "companyId": "company-1",
            "order": {
                "id": "order-1", "number": "PO-1", "kind": "purchase",
                "state": "confirmed", "version": 3, "warehouseId": "warehouse-1",
                "branchId": "branch-1", "departmentId": null,
                "orderDate": "2026-12-01", "currency": "THB",
                "partyName": "Acme Supplies",
            },
            "lines": [{
                "id": "line-1", "productId": "product-1", "sku": "SKU-1",
                "description": "Widget", "unit": "each", "trackingMode": "lot",
                "quantityMilli": 10000, "fulfilledMilli": 4000,
                "remainingMilli": 6000, "priceMinor": 1250, "taxBps": 700,
                "ordinal": 0, "stock": null,
                "lots": [{
                    "id": "lot-1", "lotCode": "LOT-1", "serialNumber": null,
                    "status": "active", "quantityMilli": 2000,
                    "valueMinor": 2500, "version": 2, "qualityHoldMilli": 0,
                    "qualityStatus": null,
                }],
                "lotsTruncated": false,
            }],
        });
        let source = receipt_source_of(&good, "order-1").expect("source");
        assert_eq!(source.order.state, "confirmed");
        assert_eq!(source.lines[0].remaining_milli, 6000);
        assert_eq!(source.lines[0].lots[0].lot_code.as_deref(), Some("LOT-1"));
        assert!(source.lines[0].stock.is_none());
        assert!(receipt_source_of(&good, "order-9").is_err());
        let mut bad_remaining = good.clone();
        bad_remaining["lines"][0]["remainingMilli"] = Value::from(5999);
        assert!(receipt_source_of(&bad_remaining, "order-1").is_err());
        let mut sales = good.clone();
        sales["order"]["kind"] = Value::String("sales".to_owned());
        assert!(receipt_source_of(&sales, "order-1").is_err());
    }

    fn bill_policy_data() -> Value {
        serde_json::json!({
            "matchingMode": "optional",
            "version": 2,
            "updatedByName": "Nida",
            "updatedAt": 1766000000000_i64,
            "canManage": true,
            "companyId": "co1",
            "events": [{
                "id": "evt-1",
                "company_id": "co1",
                "version": 2,
                "previous_mode": "required",
                "matching_mode": "optional",
                "actor_id": "user-1",
                "reason": "Quarter-end close needs direct AP.",
                "created_at": 1766000000000_i64,
                "actor_name": "Nida",
            }],
            "purchase": {
                "newWork": true,
                "settleExisting": false,
                "history": true,
                "revision": "rev-1",
            },
        })
    }

    #[test]
    fn bill_policy_view_parses_strictly() {
        let view = bill_policy_view_of(&bill_policy_data()).expect("policy view");
        assert_eq!(view.matching_mode, "optional");
        assert_eq!(view.version, 2);
        assert_eq!(view.updated_by_name.as_deref(), Some("Nida"));
        assert!(view.can_manage);
        assert_eq!(view.events.len(), 1);
        assert_eq!(view.events[0].previous_mode, "required");
        assert!(view.purchase.expect("purchase").new_work);
        let mut bad_mode = bill_policy_data();
        bad_mode["matchingMode"] = Value::String("sometimes".to_owned());
        assert!(bill_policy_view_of(&bad_mode).is_err());
        let mut bad_version = bill_policy_data();
        bad_version["version"] = Value::from(-1);
        assert!(bill_policy_view_of(&bad_version).is_err());
        let mut no_flag = bill_policy_data();
        no_flag.as_object_mut().expect("object").remove("canManage");
        assert!(bill_policy_view_of(&no_flag).is_err());
        let mut leaked = bill_policy_data();
        leaked["canManage"] = Value::Bool(false);
        assert!(bill_policy_view_of(&leaked).is_err());
        let mut alien = bill_policy_data();
        alien["events"][0]["company_id"] = Value::String("co2".to_owned());
        assert!(bill_policy_view_of(&alien).is_err());
        let mut bad_actor = bill_policy_data();
        bad_actor["events"][0]["actor_name"] = Value::String("x".repeat(401));
        assert!(bill_policy_view_of(&bad_actor).is_err());
    }

    #[test]
    fn bill_policy_body_mirrors_server_rules() {
        let input = BillPolicyInput {
            matching_mode: "required".to_owned(),
            expected_version: 2,
            reason: "  Require matching from January.  ".to_owned(),
        };
        let body: Value =
            serde_json::from_str(&bill_policy_body(&input, "supply-bill-policy-test-1").expect("body"))
                .expect("json");
        assert_eq!(body["matchingMode"], "required");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["reason"], "Require matching from January.");
        assert_eq!(body.as_object().expect("object").len(), 3);
        let mut bad_mode = input.clone();
        bad_mode.matching_mode = "sometimes".to_owned();
        assert!(bill_policy_body(&bad_mode, "supply-bill-policy-test-1").is_err());
        let mut bad_version = input.clone();
        bad_version.expected_version = -1;
        assert!(bill_policy_body(&bad_version, "supply-bill-policy-test-1").is_err());
        let mut bad_reason = input.clone();
        bad_reason.reason = "No".to_owned();
        assert!(bill_policy_body(&bad_reason, "supply-bill-policy-test-1").is_err());
        let mut long_reason = input.clone();
        long_reason.reason = "x".repeat(2001);
        assert!(bill_policy_body(&long_reason, "supply-bill-policy-test-1").is_err());
        assert!(bill_policy_body(&input, "short").is_err());
    }

    #[test]
    fn http_bill_detail_proof_is_fail_closed() {
        let detail = |flag: &str, line: &str| {
            let body = format!(
                "{{\"data\":{{\"bill\":{{\"id\":\"bill1\",\"reference\":\"INV-900\",\"status\":\"review\",\"currency\":\"THB\",\"subtotal_minor\":170000,\"tax_minor\":16400,\"supplier_name\":\"Acme\",\"order_number\":\"PO-1\",\"version\":3,\"order_id\":\"po1\",\"fulfillment_id\":\"ful1\",\"fulfillment_version\":2,\"invoice_date\":\"2027-01-20\",\"due_date\":\"2027-02-19\",\"invoice_id\":null,\"receipt_count\":1,\"variance_account_id\":null{flag}}},\"lines\":[{line}],\"receipts\":[],\"events\":[],\"accounts\":[],\"canReview\":true,\"canPrepare\":false}},\"context\":{{}}}}"
            );
            let found = run(http(Rec::new(200, &body)).get_bill_detail("bill1"))
                .expect("detail stays readable")
                .expect("bill present");
            (found.quantity_matches, found.price_variance)
        };
        let matched = "{\"id\":\"line1\",\"expected_quantity_milli\":10000,\"quantity_milli\":10000,\"expected_subtotal_minor\":170000,\"subtotal_minor\":170000,\"tax_minor\":16400}";
        assert_eq!(detail(",\"quantity_matches\":true", matched), (true, false));
        let short = matched.replace("\"quantity_milli\":10000", "\"quantity_milli\":5000");
        assert_eq!(detail(",\"quantity_matches\":true", &short), (false, false));
        assert_eq!(detail(",\"quantity_matches\":false", matched), (false, false));
        assert_eq!(detail("", matched), (false, false));
        let priced = matched.replace("\"subtotal_minor\":170000", "\"subtotal_minor\":170001");
        assert_eq!(detail(",\"quantity_matches\":true", &priced), (true, true));
        let malformed = matched.replace("\"quantity_milli\":10000", "\"quantity_milli\":\"10000\"");
        assert_eq!(detail(",\"quantity_matches\":true", &malformed), (false, true));
        assert_eq!(detail(",\"quantity_matches\":true", ""), (false, true));
    }

    #[test]
    fn bill_invoice_body_and_receipt_keep_handoff_guards() {
        let detail = BillDetail {
            bill: Bill {
                id: "bill1".to_owned(),
                reference: "INV-900".to_owned(),
                supplier: "Acme".to_owned(),
                order_number: "PO-1".to_owned(),
                total_minor: 186_400,
                currency: "THB".to_owned(),
                state: "approved".to_owned(),
            },
            version: 3,
            can_review: true,
            can_prepare: true,
            quantity_matches: true,
            price_variance: false,
            order_id: "po1".to_owned(),
            fulfillment_id: "ful1".to_owned(),
            fulfillment_version: 2,
            invoice_date: "2027-01-20".to_owned(),
            due_date: "2027-02-19".to_owned(),
            invoice_id: None,
            receipt_count: 1,
            variance_account_id: None,
            accounts: Vec::new(),
        };
        let request = bill_invoice_body(&detail, "supply-bill-test-1").expect("valid handoff");
        let body: Value = serde_json::from_str(&request).expect("handoff body");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["date"], "2027-01-20");
        assert_eq!(body["dueDate"], "2027-02-19");
        assert_eq!(body["matchId"], "bill1");
        assert_eq!(body["matchVersion"], 3);
        assert_eq!(body.as_object().expect("body object").len(), 5);
        let mut wrong_state = detail.clone();
        wrong_state.bill.state = "review".to_owned();
        assert!(matches!(
            bill_invoice_body(&wrong_state, "supply-bill-test-1"),
            Err(SupplyError::Invalid(_))
        ));
        let mut not_owner = detail.clone();
        not_owner.can_prepare = false;
        assert!(bill_invoice_body(&not_owner, "supply-bill-test-1").is_err());
        let mut mismatch = detail.clone();
        mismatch.quantity_matches = false;
        assert!(bill_invoice_body(&mismatch, "supply-bill-test-1").is_err());
        let mut variance = detail.clone();
        variance.price_variance = true;
        assert!(bill_invoice_body(&variance, "supply-bill-test-1").is_err());
        variance.variance_account_id = Some("acc1".to_owned());
        assert!(bill_invoice_body(&variance, "supply-bill-test-1").is_ok());
        let mut invoiced = detail.clone();
        invoiced.invoice_id = Some("invoice-1".to_owned());
        assert!(bill_invoice_body(&invoiced, "supply-bill-test-1").is_err());
        let mut no_receipts = detail.clone();
        no_receipts.receipt_count = 0;
        assert!(bill_invoice_body(&no_receipts, "supply-bill-test-1").is_err());
        let mut stale = detail.clone();
        stale.fulfillment_version = 0;
        assert!(bill_invoice_body(&stale, "supply-bill-test-1").is_err());
        let mut bad_dates = detail.clone();
        bad_dates.due_date = "2027-01-19".to_owned();
        assert!(bill_invoice_body(&bad_dates, "supply-bill-test-1").is_err());
        assert!(bill_invoice_body(&detail, "short").is_err());
        let good =
            serde_json::json!({"id": "po1", "invoiceId": "invoice-supply-bill-test-1"});
        let receipt = bill_invoice_receipt_of(&good, "supply-bill-test-1", "po1").expect("receipt");
        assert_eq!(receipt.id, "po1");
        assert_eq!(receipt.invoice_id, "invoice-supply-bill-test-1");
        assert_eq!(
            bill_invoice_receipt_of(
                &serde_json::json!({"id": "po1", "invoiceId": "invoice-other"}),
                "supply-bill-test-1",
                "po1",
            ),
            Err(SupplyError::Unavailable(
                "supplier bill invoice receipt id mismatch".to_owned()
            ))
        );
        for value in [
            serde_json::json!({"id": "po2", "invoiceId": "invoice-supply-bill-test-1"}),
            serde_json::json!({"id": "po1", "invoiceId": "invoice-supply-bill-test-1", "x": 1}),
            serde_json::json!({"id": "", "invoiceId": "invoice-supply-bill-test-1"}),
            serde_json::json!({"invoiceId": "invoice-supply-bill-test-1"}),
            serde_json::json!({"id": "po1", "invoiceId": 7}),
        ] {
            assert_eq!(
                bill_invoice_receipt_of(&value, "supply-bill-test-1", "po1"),
                Err(SupplyError::Unavailable(
                    "malformed supplier bill invoice receipt".to_owned()
                )),
                "{value}"
            );
        }
    }

    #[test]
    fn http_bill_invoice_posts_match_and_receipt() {
        let detail = BillDetail {
            bill: Bill {
                id: "bill1".to_owned(),
                reference: "INV-900".to_owned(),
                supplier: "Acme".to_owned(),
                order_number: "PO-1".to_owned(),
                total_minor: 186_400,
                currency: "THB".to_owned(),
                state: "approved".to_owned(),
            },
            version: 3,
            can_review: true,
            can_prepare: true,
            quantity_matches: true,
            price_variance: false,
            order_id: "po1".to_owned(),
            fulfillment_id: "ful1".to_owned(),
            fulfillment_version: 2,
            invoice_date: "2027-01-20".to_owned(),
            due_date: "2027-02-19".to_owned(),
            invoice_id: None,
            receipt_count: 1,
            variance_account_id: None,
            accounts: Vec::new(),
        };
        let body =
            "{\"data\":{\"id\":\"po1\",\"invoiceId\":\"invoice-supply-bill-test-1\"}}";
        let port = post_http(PostRec::new(200, body));
        let receipt = run(port.invoice_bill(&detail, "supply-bill-test-1")).expect("invoice bill");
        let mut confirmed = detail.clone();
        confirmed.bill.state = "invoiced".into();
        confirmed.invoice_id = Some(receipt.invoice_id.clone());
        let scoped = post_http(PostRec::new(200, body))
            .with_context(Context::new("co1", "asg1", 7, 3, None, None).unwrap());
        assert_eq!(port.bill_invoice_href(&confirmed), None);
        assert_eq!(scoped.bill_invoice_href(&detail), None);
        assert_eq!(
            scoped.bill_invoice_href(&confirmed).as_deref(),
            Some("/holdings/acme/finance/documents/invoices/invoice-supply-bill-test-1/overview")
        );
        confirmed.invoice_id = Some("invoice-../wrong".into());
        assert_eq!(scoped.bill_invoice_href(&confirmed), None);
        assert_eq!(receipt.id, "po1");
        assert_eq!(receipt.invoice_id, "invoice-supply-bill-test-1");
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0].1.contains("/commerce/fulfillments/ful1/invoice"),
            "{}",
            calls[0].1
        );
        assert!(calls[0].2.iter().any(|(name, value)| {
            name == "idempotency-key" && value == "supply-bill-test-1"
        }));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["matchId"], "bill1");
        assert_eq!(sent["matchVersion"], 3);
        assert_eq!(sent["expectedVersion"], 2);
        let denied_body =
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"denied\"}}";
        let denied = post_http(PostRec::new(403, denied_body));
        assert_eq!(
            run(denied.invoice_bill(&detail, "supply-bill-test-1")).expect_err("denied invoice"),
            SupplyError::Forbidden
        );
        let local = post_http(PostRec::new(200, body));
        let mut unapproved = detail.clone();
        unapproved.bill.state = "review".to_owned();
        assert!(matches!(
            run(local.invoice_bill(&unapproved, "supply-bill-test-1")),
            Err(SupplyError::Invalid(_))
        ));
        assert!(local.transport.calls().is_empty());
    }

    #[test]
    fn http_bill_policy_read_and_save_shapes() {
        let read_body = serde_json::json!({"data": bill_policy_data()}).to_string();
        let read_http = post_http(PostRec::new(200, &read_body));
        let view = run(read_http.get_bill_policy()).expect("read policy");
        assert_eq!(view.version, 2);
        let calls = read_http.transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.contains("/supplier-bills/policy"), "{}", calls[0].1);

        let denied_body = "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Finance read required.\"}}";
        let denied_http = post_http(PostRec::new(403, denied_body));
        assert_eq!(
            run(denied_http.get_bill_policy()).expect_err("denied read"),
            SupplyError::Forbidden
        );

        let input = BillPolicyInput {
            matching_mode: "required".to_owned(),
            expected_version: 2,
            reason: "Require matching from January.".to_owned(),
        };
        let save_body = "{\"data\":{\"id\":\"co1\",\"version\":3,\"receiptCount\":null,\"status\":null,\"matchingMode\":\"required\"}}";
        let save_http = post_http(PostRec::new(200, save_body));
        let receipt = run(save_http.save_bill_policy(&input, "supply-bill-policy-test-1"))
            .expect("save policy");
        assert_eq!(receipt.id, "co1");
        assert_eq!(receipt.version, 3);
        assert_eq!(receipt.matching_mode, "required");
        let calls = save_http.transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.contains("/supplier-bills/policy"), "{}", calls[0].1);
        assert!(calls[0].2.iter().any(|(name, value)| {
            name == "idempotency-key" && value == "supply-bill-policy-test-1"
        }));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["matchingMode"], "required");
        assert_eq!(sent["expectedVersion"], 2);

        let stale_body = "{\"error\":{\"code\":\"STALE_POLICY\",\"message\":\"The policy changed.\"}}";
        let stale_http = post_http(PostRec::new(409, stale_body));
        assert_eq!(
            run(stale_http.save_bill_policy(&input, "supply-bill-policy-test-1"))
                .expect_err("stale save"),
            SupplyError::Conflict {
                code: Some("STALE_POLICY".to_owned()),
                message: "The policy changed.".to_owned(),
            }
        );

        let wrong_mode_body = "{\"data\":{\"id\":\"co1\",\"version\":3,\"matchingMode\":\"optional\"}}";
        let wrong_http = post_http(PostRec::new(200, wrong_mode_body));
        assert!(matches!(
            run(wrong_http.save_bill_policy(&input, "supply-bill-policy-test-1"))
                .expect_err("wrong mode receipt"),
            SupplyError::Unavailable(_)
        ));

        let local_http = post_http(PostRec::new(200, save_body));
        let mut invalid = input.clone();
        invalid.reason = "No".to_owned();
        assert!(matches!(
            run(local_http.save_bill_policy(&invalid, "supply-bill-policy-test-1"))
                .expect_err("invalid stays local"),
            SupplyError::Invalid(_)
        ));
        assert!(local_http.transport.calls().is_empty());
    }

    #[test]
    fn bill_capture_and_decision_receipts_reject_cross_operation_shapes() {
        let capture_input = BillCaptureInput {
            receipts: vec![
                CaptureReceiptRef {
                    fulfillment_id: "ful1".to_owned(),
                    expected_version: 2,
                },
                CaptureReceiptRef {
                    fulfillment_id: "ful2".to_owned(),
                    expected_version: 1,
                },
            ],
            reference: "INV-900".to_owned(),
            invoice_date: "2027-01-20".to_owned(),
            due_date: "2027-02-19".to_owned(),
            evidence: "Verified against the goods receipts.".to_owned(),
            lines: Vec::new(),
        };
        let key = "supply-capture-test-1";
        let good_capture = serde_json::json!({
            "id": format!("bill-match-{key}"),
            "version": 1,
            "receiptCount": 2,
            "status": null,
            "matchingMode": null,
        });
        assert!(capture_receipt_of(&good_capture, key, &capture_input).is_ok());
        for hybrid in [
            serde_json::json!({"id": format!("bill-match-{key}"), "version": 1, "receiptCount": 2, "status": "approved", "matchingMode": null}),
            serde_json::json!({"id": format!("bill-match-{key}"), "version": 1, "receiptCount": 2, "status": null, "matchingMode": "optional"}),
            serde_json::json!({"id": format!("bill-match-{key}"), "version": 1, "receiptCount": 2, "status": null, "matchingMode": null, "voidedInvoiceId": "inv-1"}),
            serde_json::json!({"id": format!("bill-match-{key}"), "version": 1, "receiptCount": 2, "status": null, "matchingMode": null, "invoiceId": "inv-1"}),
        ] {
            assert_eq!(
                capture_receipt_of(&hybrid, key, &capture_input),
                Err(SupplyError::Unavailable(
                    "malformed supplier bill capture receipt".to_owned()
                )),
                "{hybrid}"
            );
        }
        let decide = |action: &str| BillDecisionInput {
            action: action.to_owned(),
            expected_version: 3,
            reason: "Verified against the goods receipt.".to_owned(),
            variance_account_id: None,
        };
        let good_approve = serde_json::json!({
            "id": "bill1",
            "version": 4,
            "receiptCount": null,
            "status": "approved",
            "matchingMode": null,
        });
        assert!(decide_receipt_of(&good_approve, "bill1", &decide("approve")).is_ok());
        let good_return = serde_json::json!({
            "id": "bill1",
            "version": 4,
            "receiptCount": null,
            "status": "returned",
            "matchingMode": null,
            "voidedInvoiceId": "inv-1",
        });
        assert!(decide_receipt_of(&good_return, "bill1", &decide("return")).is_ok());
        for (hybrid, action) in [
            (serde_json::json!({"id": "bill1", "version": 4, "receiptCount": null, "status": "approved", "matchingMode": null, "voidedInvoiceId": "inv-1"}), "approve"),
            (serde_json::json!({"id": "bill1", "version": 4, "receiptCount": 2, "status": "approved", "matchingMode": null}), "approve"),
            (serde_json::json!({"id": "bill1", "version": 4, "receiptCount": null, "status": "approved", "matchingMode": "required"}), "approve"),
            (serde_json::json!({"id": "bill1", "version": 4, "receiptCount": null, "status": "returned", "matchingMode": null, "voidedInvoiceId": 7}), "return"),
            (serde_json::json!({"id": "bill1", "version": 4, "receiptCount": null, "status": "returned", "matchingMode": null, "invoiceId": "inv-1"}), "return"),
        ] {
            assert_eq!(
                decide_receipt_of(&hybrid, "bill1", &decide(action)),
                Err(SupplyError::Unavailable(
                    "malformed supplier bill decision receipt".to_owned()
                )),
                "{hybrid}"
            );
        }
    }

    fn continue_req(next: Option<&str>, resume: bool) -> AccountContinueRequest {
        AccountContinueRequest {
            next: next.map(str::to_owned),
            company_id: Some("company-1".to_owned()),
            resume,
            account: resume.then(|| "u1".to_owned()),
        }
    }

    #[test]
    fn account_continue_href_keeps_safe_next_and_strips_callback_credentials() {
        let req = continue_req(
            Some("/holdings/acme/supply/stock?tab=runs&code=secret&state=s&token=t&session_token=x&_rsc=y&page=2"),
            false,
        );
        let href = "/account/continue?next=%2Fholdings%2Facme%2Fsupply%2Fstock%3Ftab%3Druns%26page%3D2&companyId=company-1";
        assert_eq!(account_continue_href(&req).expect("href"), href);
        let resume = continue_req(req.next.as_deref(), true);
        assert_eq!(
            account_continue_href(&resume).expect("resume href"),
            format!("{href}&resume=1&account=u1")
        );
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        assert_eq!(
            run(port.account_continue(&req)).expect("navigate"),
            ContinueOutcome::Navigate(href.to_owned())
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn account_continue_href_fails_closed_on_unsafe_next_and_bad_fields() {
        for next in [
            "//evil.example/phish",
            "https://evil.example/phish",
            "/login",
            "/sso/start?next=%2F",
            "/api/auth/callback",
            "/product-entry",
            "/%2f%2fevil.example",
            "/%5cevil.example",
            "/holdings/acme/supply\nforged",
            "/%zz",
            "",
            "relative/path",
        ] {
            let req = AccountContinueRequest {
                next: Some(next.to_owned()),
                company_id: None,
                resume: false,
                account: None,
            };
            assert_eq!(
                account_continue_href(&req).expect("href"),
                "/account/continue?next=%2F",
                "{next:?}"
            );
        }
        for req in [
            AccountContinueRequest {
                next: None,
                company_id: None,
                resume: true,
                account: None,
            },
            AccountContinueRequest {
                next: None,
                company_id: None,
                resume: true,
                account: Some(" u1 ".to_owned()),
            },
            AccountContinueRequest {
                next: None,
                company_id: None,
                resume: false,
                account: Some("u1".to_owned()),
            },
            AccountContinueRequest {
                next: None,
                company_id: Some(String::new()),
                resume: false,
                account: None,
            },
            AccountContinueRequest {
                next: None,
                company_id: Some(" company-1".to_owned()),
                resume: false,
                account: None,
            },
        ] {
            assert!(matches!(
                account_continue_href(&req),
                Err(SupplyError::Invalid(_))
            ));
        }
    }

    #[test]
    fn account_continue_resume_requires_exact_user_and_fails_closed() {
        let req = continue_req(Some("/holdings/acme/supply/stock"), true);
        let html = |ok: bool, user: &str| {
            format!(
                "<!doctype html><script nonce=\"n\">parent.postMessage({{\"type\":\"erpx:account-resumed\",\"ok\":{ok},\"userId\":\"{user}\"}},\"http://127.0.0.1:4100\")</script>"
            )
        };
        let port = http(Rec::new(200, &html(true, "u1")));
        assert_eq!(
            run(port.account_continue(&req)).expect("resumed"),
            ContinueOutcome::Resumed {
                ok: true,
                user_id: "u1".to_owned()
            }
        );
        let port = http(Rec::new(200, &html(true, "u2")));
        assert_eq!(
            run(port.account_continue(&req)).expect("other user"),
            ContinueOutcome::Resumed {
                ok: false,
                user_id: "u2".to_owned()
            }
        );
        let port = http(Rec::new(401, "{\"error\":{\"code\":\"UNAUTHENTICATED\"}}"));
        assert_eq!(
            run(port.account_continue(&req)).expect_err("signed out"),
            SupplyError::Unauthorized
        );
        let port = http(Rec::new(403, "{\"error\":{\"code\":\"FORBIDDEN\"}}"));
        assert_eq!(
            run(port.account_continue(&req)).expect_err("cross holding"),
            SupplyError::Forbidden
        );
        let port = http(Rec::new(200, "<html>no payload</html>"));
        assert!(matches!(
            run(port.account_continue(&req)).expect_err("malformed"),
            SupplyError::Unavailable(_)
        ));
        let resumed = account_resumed_of(&html(false, "u1")).expect("parsed");
        assert!(!account_resume_ok(&resumed, "u1"));
        assert!(!account_resume_ok(&resumed, ""));
    }
}
