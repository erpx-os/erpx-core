use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_code, error_message, escape};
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
    pub version: i64,
    pub can_review: bool,
    pub can_prepare: bool,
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountDetail {
    pub count: StockCount,
    pub currency: String,
    pub quality_hold_id: Option<String>,
    pub lines: Vec<StockCountLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockCountPage {
    pub items: Vec<StockCount>,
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
pub struct PromiseReceipt {
    pub id: String,
    pub promise_id: String,
    pub version: i64,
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
    fn list_movements<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, MovementPage> {
        Box::pin(async move {
            Err(SupplyError::Unavailable(
                "stock movements are not supported by this port".to_owned(),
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
    fn list_stock_counts<'a>(&'a self) -> Fut<'a, StockCountPage> {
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
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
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
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !CTX_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
            })
            .cloned()
            .collect();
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
        }
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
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
    row.get(key).and_then(Value::as_str).map(str::to_owned)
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
    if !bounded_at_least_zero(item.quantity_milli)
        || !bounded_at_least_zero(item.reserved_milli)
        || !bounded_at_least_zero(item.quarantined_milli)
        || !bounded_at_least_zero(item.in_transit_milli)
        || !bounded_at_least_zero(item.value_minor)
        || !bounded_at_least_zero(item.available_milli)
        || !(1..=MAX_SAFE).contains(&item.version)
    {
        return None;
    }
    Some(item)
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
    if key.is_empty() || key.len() > 200 {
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

fn receipt_of(data: &Value) -> Result<RfqReceipt, SupplyError> {
    let id = req_text(data, "id").filter(|value| !value.is_empty() && value.len() <= 200);
    let version = req_minor(data, "version").filter(|value| (1..=MAX_SAFE).contains(value));
    match (id, version) {
        (Some(id), Some(version)) => Ok(RfqReceipt { id, version }),
        _ => Err(SupplyError::Unavailable(
            "malformed quotation request receipt".into(),
        )),
    }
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
    (8..=180).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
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
    if rid != id || version != want_version || status != want_status {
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
    {
        return Err(bad());
    }
    Ok(BillCaptureReceipt {
        id: rid,
        version,
        receipt_count,
    })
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
    };
    if !bounded_at_least_zero(item.snapshot_quantity_milli)
        || !bounded_at_least_zero(item.counted_quantity_milli)
        || !bounded_at_least_zero(item.snapshot_value_minor)
        || !bounded_at_least_zero(item.counted_value_minor)
    {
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

fn data_of(body: &str) -> Result<Value, SupplyError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SupplyError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| SupplyError::Unavailable("missing data envelope".into()))
}

impl<T: Transport + Send + Sync> SupplyPort for HttpSupplyPort<T> {
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
        Box::pin(async move {
            let reply = self.get("/procurement-rfqs")?;
            let data = data_of(&reply.body)?;
            let rows = data.get("rfqs").and_then(Value::as_array).ok_or_else(|| {
                SupplyError::Unavailable("missing rfqs in Supply response".into())
            })?;
            let items = rows
                .iter()
                .map(|row| {
                    rfq_of(row).ok_or_else(|| SupplyError::Unavailable("malformed rfq row".into()))
                })
                .collect::<Result<Vec<Rfq>, SupplyError>>()?;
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
            let items = rows
                .iter()
                .map(|row| {
                    bill_of(row)
                        .ok_or_else(|| SupplyError::Unavailable("malformed bill row".into()))
                })
                .collect::<Result<Vec<Bill>, SupplyError>>()?;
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
            Ok(Some(BillDetail {
                bill,
                version,
                can_review,
                can_prepare,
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
            let rows = data_of(&reply.body)?.as_array().cloned().ok_or_else(|| {
                SupplyError::Unavailable("missing availability in Supply response".into())
            })?;
            let items = rows
                .iter()
                .map(|row| {
                    avail_of(row).ok_or_else(|| {
                        SupplyError::Unavailable("malformed availability row".into())
                    })
                })
                .collect::<Result<Vec<Availability>, SupplyError>>()?;
            Ok(AvailabilityPage { items, currency })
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

    fn create_rfq<'a>(&'a self, input: &'a RfqCreateInput, key: &'a str) -> Fut<'a, RfqReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let body = create_body(&input, &key)?;
            let reply = self.post("/procurement-rfqs", &body, &key)?;
            let data = data_of(&reply.body)?;
            receipt_of(&data)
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

    fn list_stock_counts<'a>(&'a self) -> Fut<'a, StockCountPage> {
        Box::pin(async move {
            let reply = self.get("/stock-counts")?;
            let data = data_of(&reply.body)?;
            if !matches!(data.get("options"), Some(Value::Object(_))) {
                return Err(SupplyError::Unavailable("missing options".into()));
            }
            let rows = data
                .get("counts")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    SupplyError::Unavailable("missing counts in Supply response".into())
                })?;
            let items = rows
                .iter()
                .map(|row| {
                    count_of(row)
                        .ok_or_else(|| SupplyError::Unavailable("malformed stock count row".into()))
                })
                .collect::<Result<Vec<StockCount>, SupplyError>>()?;
            Ok(StockCountPage { items })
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
            Ok(Some(StockCountDetail {
                count,
                currency,
                quality_hold_id,
                lines,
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
            let body = serde_json::json!({ "id": id }).to_string();
            let Some(reply) =
                self.post_read_opt("/inventory/native-transfer-detail/read", &body, &["TRANSFER_NOT_FOUND"])?
            else {
                return Ok(None);
            };
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SupplyError::Unavailable(error.to_string()))?;
            if !root.is_object() {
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
            let reply = self.get("/stock-transit")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| SupplyError::Unavailable("missing stock in transit".into()))?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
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
                lots.push(lot);
            }
            let mut events = Vec::new();
            for row in pick("events")?.iter() {
                let event = transit_event_of(row).ok_or_else(|| {
                    SupplyError::Unavailable("malformed stock in transit event row".into())
                })?;
                if events.iter().any(|seen: &TransitEvent| seen.id == event.id) {
                    return Err(SupplyError::Unavailable(
                        "duplicate stock in transit event row".into(),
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
}
