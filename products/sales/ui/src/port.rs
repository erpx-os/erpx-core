use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::legal_wire;
use erpx_client::wire::{cursor_suffix, error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

pub(crate) const MAX_SAFE_VERSION: i64 = legal_wire::SAFE_INT;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub id: String,
    pub number: String,
    pub counterparty: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocPage {
    pub items: Vec<Doc>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Submit,
    Approve,
    Return,
    Cancel,
    Convert,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Submit => "submit",
            Action::Approve => "approve",
            Action::Return => "return",
            Action::Cancel => "cancel",
            Action::Convert => "convert",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            Action::Submit => "submitted",
            Action::Approve => "confirmed",
            Action::Return => "draft",
            Action::Cancel => "cancelled",
            Action::Convert => "converted",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub product_id: String,
    pub tax_bps: i64,
    pub sku: String,
    pub description: String,
    pub quantity_milli: i64,
    pub fulfilled_milli: i64,
    pub price_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub ordinal: i64,
    pub item_type: String,
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub doc: Doc,
    pub party_id: String,
    pub warehouse_id: Option<String>,
    pub price_list_id: Option<String>,
    pub discount_reason: Option<String>,
    pub version: i64,
    pub order_date: String,
    pub due_date: String,
    pub note: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub discount_approval_required: bool,
    pub approved_by: Option<String>,
    pub discount_approved_by: Option<String>,
    pub discount_approved_at: Option<i64>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: String,
    pub state: String,
    pub version: i64,
    pub sales_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReserveAction {
    Reserve,
    Release,
}

impl ReserveAction {
    pub fn as_str(self) -> &'static str {
        match self {
            ReserveAction::Reserve => "reserve",
            ReserveAction::Release => "release",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReserveReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FulfillReceipt {
    pub id: String,
    pub fulfillment_id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FulRead {
    pub id: String,
    pub order_id: String,
    pub fulfillment_date: String,
    pub completion_kind: String,
    pub version: i64,
    pub invoice_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DlAllocationIn {
    pub lot_id: String,
    pub quantity_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DlLineIn {
    pub line_id: String,
    pub quantity_milli: i64,
    pub allocations: Vec<DlAllocationIn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceReceipt {
    pub id: String,
    pub invoice_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocLineIn {
    pub product_id: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocInput {
    pub kind: String,
    pub party_id: String,
    pub warehouse_id: Option<String>,
    pub order_date: String,
    pub due_date: String,
    pub note: String,
    pub price_list_id: Option<String>,
    pub discount_reason: Option<String>,
    pub lines: Vec<DocLineIn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdParty {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdProduct {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub status: String,
    pub item_type: String,
    pub price_minor: i64,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdWarehouse {
    pub id: String,
    pub name: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdPriceList {
    pub id: String,
    pub name: String,
    pub customer_id: Option<String>,
    pub valid_from: String,
    pub valid_until: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdPriceItem {
    pub price_list_id: String,
    pub product_id: String,
    pub price_minor: i64,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdView {
    pub currency: String,
    pub parties: Vec<EdParty>,
    pub products: Vec<EdProduct>,
    pub warehouses: Vec<EdWarehouse>,
    pub price_lists: Vec<EdPriceList>,
    pub price_items: Vec<EdPriceItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceList {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub currency: String,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    pub valid_from: String,
    pub valid_until: String,
    pub max_bps: i64,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub approval_reason: Option<String>,
    pub activated_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceItem {
    pub id: String,
    pub price_list_id: String,
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub ordinal: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceWorkspace {
    pub lists: Vec<PriceList>,
    pub items: Vec<PriceItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceDetail {
    pub list: PriceList,
    pub items: Vec<PriceItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceItemIn {
    pub product_id: String,
    pub price_minor: i64,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceInput {
    pub name: String,
    pub currency: String,
    pub customer_id: Option<String>,
    pub valid_from: String,
    pub valid_until: String,
    pub max_bps: i64,
    pub items: Vec<PriceItemIn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceAct {
    Activate,
    Cancel,
}

impl PriceAct {
    pub fn as_str(self) -> &'static str {
        match self {
            PriceAct::Activate => "activate",
            PriceAct::Cancel => "cancel",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcProduct {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcView {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub currency: Option<String>,
    pub can_create: bool,
    pub products: Vec<SvcProduct>,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcInput {
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub price_minor: i64,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuCustomer {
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
pub struct CuView {
    pub currency: String,
    pub customers: Vec<CuCustomer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuReviews {
    pub identity: i64,
    pub duplicates: i64,
    pub access: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuInput {
    pub code: String,
    pub name: String,
    pub payment_terms_days: i64,
    pub credit_limit_minor: i64,
    pub status: String,
    pub notification_email: String,
    pub notification_consent: String,
    pub expected_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuDupRow {
    pub id: String,
    pub company_id: String,
    pub left_customer_id: String,
    pub right_customer_id: String,
    pub left_name: String,
    pub right_name: String,
    pub left_code: String,
    pub right_code: String,
    pub left_tax_registration: Option<String>,
    pub right_tax_registration: Option<String>,
    pub left_status: String,
    pub right_status: String,
    pub left_merged_into_id: Option<String>,
    pub right_merged_into_id: Option<String>,
    pub status: String,
    pub canonical_customer_id: Option<String>,
    pub evidence: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub actor_eligible: bool,
    pub can_review: bool,
    pub can_reopen: bool,
    pub can_merge: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuDupEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub canonical_customer_id: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuDupDetail {
    pub row: CuDupRow,
    pub history: Vec<CuDupEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuDupCustomer {
    pub id: String,
    pub name: String,
    pub code: String,
    pub tax_registration: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuDupCreateInput {
    pub left_customer_id: String,
    pub right_customer_id: String,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuDupCreateReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuDupResolveInput {
    pub review_id: String,
    pub action: String,
    pub expected_version: i64,
    pub canonical_customer_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuDupResolveReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuDupView {
    pub rows: Vec<CuDupRow>,
    pub customers: Vec<CuDupCustomer>,
    pub can_create: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuAxRow {
    pub id: String,
    pub number: String,
    pub status: String,
    pub customer_id: String,
    pub email: String,
    pub version: i64,
    pub can_revoke: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuAxEvent {
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuAxRead {
    pub binding_version: i64,
    pub user_id: String,
    pub read_at: i64,
    pub projection_version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuAxReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuAxDetail {
    pub row: CuAxRow,
    pub events: Vec<CuAxEvent>,
    pub reads: Vec<CuAxRead>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuIxRow {
    pub id: String,
    pub customer_id: String,
    pub customer_name: String,
    pub customer_code: String,
    pub status: String,
    pub evidence: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub can_review: bool,
    pub can_resubmit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuIxView {
    pub rows: Vec<CuIxRow>,
    pub can_create: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CuIxDecideReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlCustomer {
    pub id: String,
    pub name: String,
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlItem {
    pub id: String,
    pub source_id: String,
    pub source_type: String,
    pub title: String,
    pub status: String,
    pub version: i64,
    pub at: i64,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerTimeline {
    pub customer: TlCustomer,
    pub items: Vec<TlItem>,
    pub has_more: bool,
    pub coverage: Vec<String>,
    pub limitations: String,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FuAct {
    Reassign,
    Complete,
    Cancel,
}

impl FuAct {
    pub fn as_str(self) -> &'static str {
        match self {
            FuAct::Reassign => "reassign",
            FuAct::Complete => "complete",
            FuAct::Cancel => "cancel",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            FuAct::Reassign => "open",
            FuAct::Complete => "completed",
            FuAct::Cancel => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuRecipient {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuItem {
    pub id: String,
    pub order_id: String,
    pub order_number: String,
    pub customer_name: String,
    pub owner_id: String,
    pub owner_name: String,
    pub owner_eligible: bool,
    pub due_date: String,
    pub next_action: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuSource {
    pub id: String,
    pub kind: String,
    pub number: String,
    pub party_name: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuView {
    pub order: Option<FuSource>,
    pub items: Vec<FuItem>,
    pub recipients: Vec<FuRecipient>,
    pub can_create: bool,
    pub can_manage: bool,
    pub user_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub due_date: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuDetail {
    pub item: FuItem,
    pub history: Vec<FuEvent>,
    pub recipients: Vec<FuRecipient>,
    pub can_complete: bool,
    pub can_manage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuCreate {
    pub order_id: String,
    pub owner_id: String,
    pub due_date: String,
    pub next_action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuChange {
    pub action: FuAct,
    pub owner_id: Option<String>,
    pub due_date: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MkcCandidate {
    pub id: String,
    pub contact_name: String,
    pub contact_detail: String,
    pub form_name: String,
    pub status: String,
    pub crm_lead_id: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MkcEvent {
    pub id: String,
    pub version: i64,
    pub event_type: String,
    pub channel: String,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MkcDetail {
    pub candidate: MkcCandidate,
    pub history: Vec<MkcEvent>,
}

pub const NT_CHANNELS: [&str; 4] = ["phone", "email", "meeting", "other"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NtCustomer {
    pub id: String,
    pub name: String,
    pub code: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NtOrder {
    pub id: String,
    pub party_id: String,
    pub party_name: String,
    pub number: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NtNote {
    pub id: String,
    pub company_id: String,
    pub customer_id: String,
    pub order_id: Option<String>,
    pub channel: String,
    pub occurred_at: i64,
    pub body: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub can_change: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NtHistory {
    pub id: String,
    pub note_id: String,
    pub version: i64,
    pub action: String,
    pub body: String,
    pub reason: String,
    pub actor_id: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotesView {
    pub customer: NtCustomer,
    pub order: NtOrder,
    pub notes: Vec<NtNote>,
    pub history: Vec<NtHistory>,
    pub can_create: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NtCreate {
    pub order_id: String,
    pub expected_version: i64,
    pub channel: String,
    pub occurred_at: i64,
    pub body: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NtAct {
    Correct,
    Archive,
}

impl NtAct {
    pub fn as_str(self) -> &'static str {
        match self {
            NtAct::Correct => "correct",
            NtAct::Archive => "archive",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            NtAct::Correct => "active",
            NtAct::Archive => "archived",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NtChange {
    pub id: String,
    pub expected_version: i64,
    pub action: NtAct,
    pub body: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NtReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepFilters {
    pub from: Option<String>,
    pub to: Option<String>,
    pub branch_id: Option<String>,
    pub property_id: Option<String>,
    pub campaign_id: Option<String>,
    pub owner_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepAccess {
    pub crm: bool,
    pub marketing: bool,
    pub hotel: bool,
    pub sales_revenue: bool,
    pub hotel_revenue: bool,
    pub costs: bool,
    pub revision: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RepValue {
    None,
    Int(i64),
    Float(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RepMetric {
    pub id: String,
    pub label: String,
    pub value: RepValue,
    pub unit: String,
    pub formula: String,
    pub source: String,
    pub drilldown: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepDef {
    pub id: String,
    pub unit: String,
    pub formula: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepBreak {
    pub name: String,
    pub count: i64,
    pub lead_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepOutcome {
    pub lead_id: String,
    pub source: String,
    pub source_id: String,
    pub state: String,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RepView {
    pub from: String,
    pub to: String,
    pub branch_id: Option<String>,
    pub property_id: Option<String>,
    pub campaign_id: Option<String>,
    pub owner_id: Option<String>,
    pub access: RepAccess,
    pub metrics: Vec<RepMetric>,
    pub definitions: Vec<RepDef>,
    pub transitions: Vec<RepBreak>,
    pub loss_reasons: Vec<RepBreak>,
    pub outcomes: Vec<RepOutcome>,
    pub branches: Vec<RepOption>,
    pub properties: Vec<RepOption>,
    pub campaigns: Vec<RepOption>,
    pub owners: Vec<RepOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TdFilters {
    pub kind: String,
    pub owner: String,
    pub status: String,
    pub search: String,
    pub order_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TdItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub queue: String,
    pub responsible_queue: Option<String>,
    pub next_action: Option<String>,
    pub due_at: Option<i64>,
    pub blocker: Option<String>,
    pub updated_at: i64,
    pub relationships: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TdView {
    pub items: Vec<TdItem>,
    pub unavailable: Vec<String>,
    pub observed_at: i64,
    pub can_create_followup: bool,
    pub can_read_crm: bool,
    pub can_read_documents: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlFilters {
    pub search: String,
    pub stage: Option<String>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlRow {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub title: String,
    pub contact_name: String,
    pub status: String,
    pub stage: Option<String>,
    pub opportunity_id: Option<String>,
    pub expected_minor: Option<i64>,
    pub currency: Option<String>,
    pub close_date: Option<String>,
    pub due_date: String,
    pub owner_id: String,
    pub owner_name: Option<String>,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    pub version: i64,
    pub opportunity_version: Option<i64>,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlForecast {
    pub currency: String,
    pub unweighted_minor: i64,
    pub weighted_minor: i64,
    pub won_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlView {
    pub items: Vec<PlRow>,
    pub forecast: Vec<PlForecast>,
    pub can_create: bool,
    pub purchase: Option<PlPurchase>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlLeadIn {
    pub branch_id: String,
    pub title: String,
    pub contact_name: String,
    pub contact_detail: String,
    pub source: String,
    pub source_evidence: Option<String>,
    pub source_kind: Option<String>,
    pub source_id: Option<String>,
    pub campaign_id: Option<String>,
    pub account_id: Option<String>,
    pub contact_id: Option<String>,
    pub brief: String,
    pub due_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlLeadReceipt {
    pub id: String,
    pub version: i64,
    pub opportunity_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlQualifyIn {
    pub customer_id: String,
    pub expected_value: String,
    pub close_date: String,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlLeadAct {
    Reassign,
    Disqualify,
    Reopen,
}

impl PlLeadAct {
    pub fn as_str(self) -> &'static str {
        match self {
            PlLeadAct::Reassign => "reassign",
            PlLeadAct::Disqualify => "disqualify",
            PlLeadAct::Reopen => "reopen",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlLeadChange {
    pub action: PlLeadAct,
    pub owner_id: Option<String>,
    pub due_date: Option<String>,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlOppAct {
    LinkQuote,
    Negotiate,
    Lose,
    Reopen,
    Win,
    WinPms,
}

impl PlOppAct {
    pub fn as_str(self) -> &'static str {
        match self {
            PlOppAct::LinkQuote => "link-quote",
            PlOppAct::Negotiate => "negotiate",
            PlOppAct::Lose => "lose",
            PlOppAct::Reopen => "reopen",
            PlOppAct::Win => "win",
            PlOppAct::WinPms => "win-pms",
        }
    }

    pub fn stage(self) -> &'static str {
        match self {
            PlOppAct::LinkQuote => "proposal",
            PlOppAct::Negotiate => "negotiation",
            PlOppAct::Lose => "lost",
            PlOppAct::Reopen => "discovery",
            PlOppAct::Win | PlOppAct::WinPms => "won",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlOppIn {
    pub action: PlOppAct,
    pub quote_id: Option<String>,
    pub quote_version: Option<i64>,
    pub loss_reason: Option<String>,
    pub sales_id: Option<String>,
    pub sales_version: Option<i64>,
    pub reservation_id: Option<String>,
    pub property_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlOppReceipt {
    pub id: String,
    pub version: i64,
    pub lead_version: i64,
    pub stage: String,
}

pub const PL_STAGE_FILTERS: [&str; 8] = [
    "open",
    "qualified",
    "disqualified",
    "discovery",
    "proposal",
    "negotiation",
    "won",
    "lost",
];

pub const PS_CATEGORIES: [&str; 7] = [
    "asset",
    "liability",
    "equity",
    "revenue",
    "expense",
    "other_income",
    "other_expense",
];

pub const PS_CONTROL_KINDS: [&str; 4] = ["none", "receivable", "payable", "bank"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsRate {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsDefault {
    pub id: String,
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: Option<String>,
    pub status: String,
    pub version: i64,
    pub reason: String,
    pub review_reason: Option<String>,
    pub can_review: bool,
    pub can_approve: bool,
    pub can_reject: bool,
    pub usable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsView {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<String>,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub can_prepare_defaults: bool,
    pub charts: Vec<PsChart>,
    pub accounts: Vec<PsAccount>,
    pub periods: Vec<PsPeriod>,
    pub rates: Vec<PsRate>,
    pub defaults: Vec<PsDefault>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PsDecide {
    Approve,
    Reject,
}

impl PsDecide {
    pub fn as_str(self) -> &'static str {
        match self {
            PsDecide::Approve => "approve",
            PsDecide::Reject => "reject",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            PsDecide::Approve => "approved",
            PsDecide::Reject => "rejected",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsChartIn {
    pub context_key: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsAccountIn {
    pub context_key: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub is_control: bool,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsPeriodIn {
    pub context_key: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsRateIn {
    pub context_key: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsDefaultsIn {
    pub context_key: String,
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsDecideIn {
    pub context_key: String,
    pub expected_version: i64,
    pub action: PsDecide,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PsReceipt {
    pub id: String,
    pub status: Option<String>,
    pub version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GdConfig {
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
pub struct GdDefaultRef {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GdView {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub version: Option<i64>,
    pub can_configure: bool,
    pub context_key: Option<String>,
    pub configuration: Option<GdConfig>,
    pub charts: Vec<PsChart>,
    pub accounts: Vec<PsAccount>,
    pub expected_sales_defaults: Option<GdDefaultRef>,
    pub requires_approved_defaults: bool,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GdIn {
    pub context_key: String,
    pub reason: String,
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
    pub expected_sales_defaults: Option<GdDefaultRef>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsAct {
    Submit,
    Approve,
    Post,
    Reject,
    Cancel,
}

impl IsAct {
    pub fn as_str(self) -> &'static str {
        match self {
            IsAct::Submit => "submit",
            IsAct::Approve => "approve",
            IsAct::Post => "post",
            IsAct::Reject => "reject",
            IsAct::Cancel => "cancel",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            IsAct::Submit => "submitted",
            IsAct::Approve => "approved",
            IsAct::Post => "posted",
            IsAct::Reject => "rejected",
            IsAct::Cancel => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsWarehouse {
    pub id: Option<String>,
    pub name: Option<String>,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsProduct {
    pub id: Option<String>,
    pub sku: Option<String>,
    pub name: Option<String>,
    pub unit: Option<String>,
    pub tracking_mode: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsBranch {
    pub id: Option<String>,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsSelection {
    pub warehouse_id: Option<String>,
    pub product_id: Option<String>,
    pub count_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsLot {
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: Option<String>,
    pub expiry_date: Option<String>,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsDecision {
    pub action: String,
    pub reason: Option<String>,
    pub actor_name: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsRecord {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub count_date: String,
    pub reason: String,
    pub warehouse_id: String,
    pub warehouse_name: String,
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub counted_quantity: String,
    pub counted_value: String,
    pub unit_cost: Option<String>,
    pub journal_id: Option<String>,
    pub can_submit: bool,
    pub can_approve: bool,
    pub can_post: bool,
    pub can_reject: bool,
    pub can_cancel: bool,
    pub lots: Vec<IsLot>,
    pub decisions: Vec<IsDecision>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsView {
    pub company_id: String,
    pub available: bool,
    pub currency: Option<String>,
    pub document_currency: Option<String>,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<String>,
    pub can_prepare: bool,
    pub can_create_warehouse: bool,
    pub can_create_product: bool,
    pub selection: IsSelection,
    pub goods_configured: bool,
    pub variance_account_available: bool,
    pub posting_period_available: bool,
    pub warehouses: Vec<IsWarehouse>,
    pub branches: Vec<IsBranch>,
    pub products: Vec<IsProduct>,
    pub record: Option<IsRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsSeedIn {
    pub context_key: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub count_date: String,
    pub reason: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsSeedReceipt {
    pub count_id: String,
    pub company_id: String,
    pub warehouse_id: String,
    pub branch_id: String,
    pub product_id: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsTransitionIn {
    pub expected_version: i64,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsWarehouseIn {
    pub code: String,
    pub name: String,
    pub branch_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsProductIn {
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub price_minor: i64,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsMasterReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CnAdapter {
    Disabled,
    Sandbox,
    Resend,
}

impl CnAdapter {
    pub fn as_str(self) -> &'static str {
        match self {
            CnAdapter::Disabled => "disabled",
            CnAdapter::Sandbox => "sandbox",
            CnAdapter::Resend => "resend",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "disabled" => Some(CnAdapter::Disabled),
            "sandbox" => Some(CnAdapter::Sandbox),
            "resend" => Some(CnAdapter::Resend),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CnSettingsReceipt {
    pub company_id: String,
    pub adapter: CnAdapter,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CnReceipt {
    pub id: String,
    pub order_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CnReconcileReceipt {
    pub id: String,
    pub order_id: String,
    pub status: String,
    pub version: i64,
    pub reconciliation_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RtAct {
    Approve,
    Reject,
}

impl RtAct {
    pub fn as_str(self) -> &'static str {
        match self {
            RtAct::Approve => "approve",
            RtAct::Reject => "reject",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            RtAct::Approve => "approved",
            RtAct::Reject => "rejected",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtAllocationIn {
    pub lot_id: String,
    pub quantity_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtLineIn {
    pub line_id: String,
    pub quantity_milli: i64,
    pub allocations: Vec<RtAllocationIn>,
    pub condition: String,
    pub condition_note: String,
    pub quality_due_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtRequestIn {
    pub expected_version: i64,
    pub date: String,
    pub reason: String,
    pub lines: Vec<RtLineIn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtReceipt {
    pub id: String,
    pub order_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtDecideReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub credit_journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtCompleteReceipt {
    pub id: String,
    pub order_id: String,
    pub status: String,
    pub version: i64,
    pub credited_minor: i64,
    pub refund_minor: i64,
    pub refund_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RtLine {
    pub id: String,
    pub fulfillment_id: String,
    pub order_line_id: String,
    pub quantity_milli: i64,
    pub value_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub product_id: String,
    pub item_type: String,
    pub description: String,
    pub sku: String,
    pub returned_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StInvoice {
    pub id: String,
    pub number: String,
    pub counterparty: String,
    pub currency: String,
    pub status: String,
    pub version: i64,
    pub invoice_date: String,
    pub outstanding_minor: i64,
    pub total_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StSettleIn {
    pub period_id: Option<String>,
    pub bank_account_id: Option<String>,
    pub payment_slip_id: Option<String>,
    pub attachment_set_ids: Vec<String>,
    pub expected_version: i64,
    pub date: String,
    pub amount_minor: i64,
    pub reference: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StReceipt {
    pub id: String,
    pub payment_id: String,
    pub outstanding_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcLine {
    pub id: String,
    pub listing_id: String,
    pub listing_version: i64,
    pub product_id: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
    pub ordinal: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcCart {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub channel_id: String,
    pub party_id: String,
    pub warehouse_id: String,
    pub currency: String,
    pub status: String,
    pub version: i64,
    pub lines: Vec<EcLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcCartSummary {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub channel_id: String,
    pub party_id: String,
    pub warehouse_id: String,
    pub currency: String,
    pub status: String,
    pub created_by: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcListing {
    pub id: String,
    pub company_id: String,
    pub channel_id: String,
    pub product_id: String,
    pub title: String,
    pub currency: String,
    pub price_minor: i64,
    pub status: String,
    pub product_name: String,
    pub channel_name: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcChannel {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub channel_type: String,
    pub configuration_json: String,
    pub status: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EcCheckout {
    pub id: String,
    pub cart_id: String,
    pub cart_version: i64,
    pub sales_order_id: String,
    pub sales_order_version: i64,
    pub status: String,
    pub created_by: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub channel_id: String,
    pub party_id: String,
    pub warehouse_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub number: String,
    pub order_state: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnRoute {
    Login,
    ProductEntry,
}

impl EnRoute {
    pub fn path(self) -> &'static str {
        match self {
            EnRoute::Login => "/login",
            EnRoute::ProductEntry => "/product-entry",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnOutcome {
    SignInForm,
    SignInRedirect,
    Workspace,
    NotFound,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnRecord {
    pub route: EnRoute,
    pub company: Option<String>,
    pub signed_in: bool,
    pub directory: bool,
    pub registration: bool,
    pub outcome: EnOutcome,
}

pub fn en_route(path: &str) -> Option<EnRoute> {
    match path {
        "/login" => Some(EnRoute::Login),
        "/product-entry" => Some(EnRoute::ProductEntry),
        _ => None,
    }
}

pub fn en_record(
    route: EnRoute,
    host: Option<&str>,
    context: Option<&Context>,
    directory: bool,
    registration: bool,
    failed: bool,
) -> Result<EnRecord, SalesError> {
    let company = context
        .map(|held| held.company().to_owned())
        .filter(|held| !held.is_empty());
    let signed_in = company.is_some();
    let base = EnRecord {
        route,
        company,
        signed_in,
        directory: false,
        registration: false,
        outcome: EnOutcome::NotFound,
    };
    match route {
        EnRoute::Login => Ok(EnRecord {
            directory,
            registration,
            outcome: EnOutcome::SignInForm,
            ..base
        }),
        EnRoute::ProductEntry => {
            if host != Some("sales") {
                return Ok(base);
            }
            if failed {
                return Err(SalesError::Unavailable(
                    "sales workspace entry unavailable".into(),
                ));
            }
            Ok(EnRecord {
                outcome: if signed_in {
                    EnOutcome::Workspace
                } else {
                    EnOutcome::SignInRedirect
                },
                ..base
            })
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SalesError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for SalesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SalesError::Unauthorized => write!(f, "unauthorized"),
            SalesError::Forbidden => write!(f, "forbidden"),
            SalesError::NotFound => write!(f, "not found"),
            SalesError::Conflict(message) => write!(f, "conflict: {message}"),
            SalesError::Unavailable(message) => write!(f, "unavailable: {message}"),
            SalesError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for SalesError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, SalesError>> + Send + 'a>>;

pub trait SalesPort: Send + Sync {
    fn list_quotes<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage>;
    fn get_quote<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>>;
    fn list_orders<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage>;
    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>>;
    fn get_quote_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Detail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "order detail is not available from this source".into(),
            ))
        })
    }
    fn get_order_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Detail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "order detail is not available from this source".into(),
            ))
        })
    }
    fn transition<'a>(
        &'a self,
        _id: &'a str,
        _action: Action,
        _expected_version: i64,
        _reason: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, Receipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "order status workflow is not available from this source".into(),
            ))
        })
    }
    fn cancel_confirmed_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, Receipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "confirmed sales-order cancellation is not available from this source".into(),
            ))
        })
    }
    fn change_reservation<'a>(
        &'a self,
        _id: &'a str,
        _action: ReserveAction,
        _expected_version: i64,
        _line_id: &'a str,
        _quantity_milli: i64,
        _expires_at: Option<i64>,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ReserveReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "stock reservation is not available from this source".into(),
            ))
        })
    }
    fn complete_service<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _date: &'a str,
        _evidence_note: &'a str,
        _lines: &'a [(String, i64)],
        _key: &'a str,
    ) -> Fut<'a, FulfillReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "service completion is not available from this source".into(),
            ))
        })
    }
    fn deliver_goods<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _date: &'a str,
        _reason: Option<&'a str>,
        _lines: &'a [DlLineIn],
        _key: &'a str,
    ) -> Fut<'a, FulfillReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "goods delivery is not available from this source".into(),
            ))
        })
    }
    fn invoice_fulfillment<'a>(
        &'a self,
        _fulfillment_id: &'a str,
        _expected_version: i64,
        _date: &'a str,
        _due_date: &'a str,
        _key: &'a str,
    ) -> Fut<'a, InvoiceReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "fulfillment invoicing is not available from this source".into(),
            ))
        })
    }
    fn order_fulfillments<'a>(&'a self, _order_id: &'a str) -> Fut<'a, Vec<FulRead>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "sales fulfillments are not available from this source".into(),
            ))
        })
    }
    fn create_document<'a>(&'a self, _input: &'a DocInput, _key: &'a str) -> Fut<'a, DocReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "document creation is not available from this source".into(),
            ))
        })
    }
    fn update_document<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a DocInput,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, DocReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "document update is not available from this source".into(),
            ))
        })
    }
    fn editor_options<'a>(&'a self) -> Fut<'a, EdView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "sales editor options are not available from this source".into(),
            ))
        })
    }
    fn list_quotes_filtered<'a>(
        &'a self,
        _cursor: Option<&'a str>,
        _search: &'a str,
        _status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "filtered quotation list is not available from this source".into(),
            ))
        })
    }
    fn list_orders_filtered<'a>(
        &'a self,
        _cursor: Option<&'a str>,
        _search: &'a str,
        _status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "filtered sales order list is not available from this source".into(),
            ))
        })
    }
    fn pricing_workspace<'a>(&'a self) -> Fut<'a, PriceWorkspace> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "price-list workspace is not available from this source".into(),
            ))
        })
    }
    fn price_list_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<PriceDetail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "price-list detail is not available from this source".into(),
            ))
        })
    }
    fn create_price_list<'a>(
        &'a self,
        _input: &'a PriceInput,
        _key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "price-list creation is not available from this source".into(),
            ))
        })
    }
    fn update_price_list<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a PriceInput,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "price-list update is not available from this source".into(),
            ))
        })
    }
    fn decide_price_list<'a>(
        &'a self,
        _id: &'a str,
        _act: PriceAct,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "price-list decision is not available from this source".into(),
            ))
        })
    }
    fn service_view<'a>(&'a self) -> Fut<'a, SvcView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "service catalogue is not available from this source".into(),
            ))
        })
    }
    fn create_service_product<'a>(
        &'a self,
        _input: &'a SvcInput,
        _key: &'a str,
    ) -> Fut<'a, SvcReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "service item creation is not available from this source".into(),
            ))
        })
    }
    fn followup_workspace<'a>(&'a self, _order_id: Option<&'a str>) -> Fut<'a, FuView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "follow-up workspace is not available from this source".into(),
            ))
        })
    }
    fn followup_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<FuDetail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "follow-up detail is not available from this source".into(),
            ))
        })
    }
    fn marketing_candidate_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<MkcDetail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "marketing candidate detail is not available from this source".into(),
            ))
        })
    }
    fn create_followup<'a>(&'a self, _input: &'a FuCreate, _key: &'a str) -> Fut<'a, FuReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "follow-up creation is not available from this source".into(),
            ))
        })
    }
    fn change_followup<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _input: &'a FuChange,
        _key: &'a str,
    ) -> Fut<'a, FuReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "follow-up change is not available from this source".into(),
            ))
        })
    }
    fn order_notes<'a>(&'a self, _order_id: &'a str) -> Fut<'a, NotesView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "document notes are not available from this source".into(),
            ))
        })
    }
    fn create_note<'a>(&'a self, _input: &'a NtCreate, _key: &'a str) -> Fut<'a, NtReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "contact note creation is not available from this source".into(),
            ))
        })
    }
    fn change_note<'a>(&'a self, _input: &'a NtChange, _key: &'a str) -> Fut<'a, NtReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "contact note change is not available from this source".into(),
            ))
        })
    }
    fn sales_report<'a>(&'a self, _filters: &'a RepFilters) -> Fut<'a, RepView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "sales report is not available from this source".into(),
            ))
        })
    }
    fn sales_today<'a>(&'a self, _filters: &'a TdFilters) -> Fut<'a, TdView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "sales today is not available from this source".into(),
            ))
        })
    }
    fn sales_pipeline<'a>(&'a self, _filters: &'a PlFilters) -> Fut<'a, PlView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "sales pipeline is not available from this source".into(),
            ))
        })
    }
    fn posting_view<'a>(&'a self) -> Fut<'a, PsView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "sales posting setup is not available from this source".into(),
            ))
        })
    }
    fn create_ps_chart<'a>(&'a self, _input: &'a PsChartIn, _key: &'a str) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "chart creation is not available from this source".into(),
            ))
        })
    }
    fn create_ps_account<'a>(
        &'a self,
        _input: &'a PsAccountIn,
        _key: &'a str,
    ) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "account creation is not available from this source".into(),
            ))
        })
    }
    fn create_ps_period<'a>(&'a self, _input: &'a PsPeriodIn, _key: &'a str) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "period creation is not available from this source".into(),
            ))
        })
    }
    fn confirm_ps_rate<'a>(&'a self, _input: &'a PsRateIn, _key: &'a str) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "rate confirmation is not available from this source".into(),
            ))
        })
    }
    fn prepare_ps_defaults<'a>(
        &'a self,
        _input: &'a PsDefaultsIn,
        _key: &'a str,
    ) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "sales defaults preparation is not available from this source".into(),
            ))
        })
    }
    fn decide_ps_default<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a PsDecideIn,
        _key: &'a str,
    ) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "sales defaults decision is not available from this source".into(),
            ))
        })
    }
    fn goods_posting_view<'a>(&'a self) -> Fut<'a, GdView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "goods posting setup is not available from this source".into(),
            ))
        })
    }
    fn init_goods_posting<'a>(&'a self, _input: &'a GdIn, _key: &'a str) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "goods posting setup is not available from this source".into(),
            ))
        })
    }
    fn initial_view<'a>(
        &'a self,
        _warehouse_id: Option<&'a str>,
        _product_id: Option<&'a str>,
        _count_date: Option<&'a str>,
    ) -> Fut<'a, IsView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "initial stock setup is not available from this source".into(),
            ))
        })
    }
    fn initial_record<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<IsView>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "initial stock setup is not available from this source".into(),
            ))
        })
    }
    fn capture_initial_seed<'a>(
        &'a self,
        _input: &'a IsSeedIn,
        _key: &'a str,
    ) -> Fut<'a, IsSeedReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "initial stock setup is not available from this source".into(),
            ))
        })
    }
    fn transition_initial<'a>(
        &'a self,
        _id: &'a str,
        _action: IsAct,
        _input: &'a IsTransitionIn,
        _key: &'a str,
    ) -> Fut<'a, IsReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "initial stock setup is not available from this source".into(),
            ))
        })
    }
    fn create_initial_warehouse<'a>(
        &'a self,
        _input: &'a IsWarehouseIn,
        _key: &'a str,
    ) -> Fut<'a, IsMasterReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "initial stock setup is not available from this source".into(),
            ))
        })
    }
    fn create_initial_product<'a>(
        &'a self,
        _input: &'a IsProductIn,
        _key: &'a str,
    ) -> Fut<'a, IsMasterReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "initial stock setup is not available from this source".into(),
            ))
        })
    }
    fn update_notification_settings<'a>(
        &'a self,
        _expected_version: i64,
        _adapter: CnAdapter,
        _key: &'a str,
    ) -> Fut<'a, CnSettingsReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer notification settings are not available from this source".into(),
            ))
        })
    }
    fn queue_notification<'a>(
        &'a self,
        _fulfillment_id: &'a str,
        _expected_version: i64,
        _note: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CnReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer notification queueing is not available from this source".into(),
            ))
        })
    }
    fn retry_notification<'a>(
        &'a self,
        _notification_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, CnReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer notification retry is not available from this source".into(),
            ))
        })
    }
    fn reconcile_notification<'a>(
        &'a self,
        _notification_id: &'a str,
        _expected_version: i64,
        _attempt_id: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CnReconcileReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer notification reconciliation is not available from this source".into(),
            ))
        })
    }
    fn request_return<'a>(
        &'a self,
        _fulfillment_id: &'a str,
        _input: &'a RtRequestIn,
        _key: &'a str,
    ) -> Fut<'a, RtReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer return request is not available from this source".into(),
            ))
        })
    }
    fn decide_return<'a>(
        &'a self,
        _id: &'a str,
        _act: RtAct,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, RtDecideReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer return decision is not available from this source".into(),
            ))
        })
    }
    fn complete_return<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _fx_gain_account_id: Option<&'a str>,
        _fx_loss_account_id: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, RtCompleteReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer return completion is not available from this source".into(),
            ))
        })
    }
    fn return_lines<'a>(&'a self, _order_id: &'a str) -> Fut<'a, Vec<RtLine>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "fulfilled return lines are not available from this source".into(),
            ))
        })
    }
    fn invoice_facts<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<StInvoice>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "invoice facts are not available from this source".into(),
            ))
        })
    }
    fn settle_invoice<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a StSettleIn,
        _key: &'a str,
    ) -> Fut<'a, StReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "invoice settlement is not available from this source".into(),
            ))
        })
    }
    fn ecommerce_cart<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: Option<i64>,
    ) -> Fut<'a, Option<EcCart>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "ecommerce cart is not available from this source".into(),
            ))
        })
    }
    fn ecommerce_workspace_carts<'a>(&'a self) -> Fut<'a, Vec<EcCartSummary>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "ecommerce workspace carts are not available from this source".into(),
            ))
        })
    }
    fn ecommerce_listing<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<EcListing>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "ecommerce listing is not available from this source".into(),
            ))
        })
    }
    fn ecommerce_channel<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<EcChannel>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "ecommerce channel is not available from this source".into(),
            ))
        })
    }
    fn checked_out_cart_order<'a>(&'a self, _cart: &'a EcCart) -> Fut<'a, EcCheckout> {
        Box::pin(async move { Err(SalesError::Forbidden) })
    }
    fn submit_ecommerce_cart<'a>(
        &'a self,
        _cart: &'a EcCart,
        _order_date: &'a str,
        _due_date: &'a str,
    ) -> Fut<'a, (EcCart, EcCheckout)> {
        Box::pin(async move {
            Err(SalesError::Unavailable("Cart checkout is unavailable.".into()))
        })
    }
    fn ecommerce_checkout<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<EcCheckout>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "ecommerce checkout is not available from this source".into(),
            ))
        })
    }
    fn create_lead<'a>(&'a self, _input: &'a PlLeadIn, _key: &'a str) -> Fut<'a, PlLeadReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "lead creation is not available from this source".into(),
            ))
        })
    }
    fn qualify_lead<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _input: &'a PlQualifyIn,
        _key: &'a str,
    ) -> Fut<'a, PlLeadReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "lead qualification is not available from this source".into(),
            ))
        })
    }
    fn change_lead<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _input: &'a PlLeadChange,
        _key: &'a str,
    ) -> Fut<'a, PlLeadReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "lead changes are not available from this source".into(),
            ))
        })
    }
    fn change_opportunity<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _lead_version: i64,
        _input: &'a PlOppIn,
        _key: &'a str,
    ) -> Fut<'a, PlOppReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "opportunity changes are not available from this source".into(),
            ))
        })
    }
    fn customer_workspace<'a>(&'a self) -> Fut<'a, CuView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "sales customers are not available from this source".into(),
            ))
        })
    }
    fn customer_timeline<'a>(
        &'a self,
        _id: &'a str,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, CustomerTimeline> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer timeline is not available from this source".into(),
            ))
        })
    }
    fn save_customer<'a>(
        &'a self,
        _id: Option<&'a str>,
        _input: &'a CuInput,
        _key: &'a str,
    ) -> Fut<'a, CuReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer saving is not available from this source".into(),
            ))
        })
    }
    fn customer_duplicate_detail<'a>(
        &'a self,
        _review_id: &'a str,
    ) -> Fut<'a, Option<CuDupDetail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer duplicate review is not available from this source".into(),
            ))
        })
    }
    fn customer_duplicate_workspace<'a>(&'a self) -> Fut<'a, CuDupView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer duplicate reviews are not available from this source".into(),
            ))
        })
    }
    fn create_customer_duplicate<'a>(
        &'a self,
        _input: &'a CuDupCreateInput,
        _key: &'a str,
    ) -> Fut<'a, CuDupCreateReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer duplicate request is not available from this source".into(),
            ))
        })
    }
    fn resolve_customer_duplicate<'a>(
        &'a self,
        _input: &'a CuDupResolveInput,
        _key: &'a str,
    ) -> Fut<'a, CuDupResolveReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer duplicate decision is not available from this source".into(),
            ))
        })
    }
    fn customer_access_detail<'a>(
        &'a self,
        _access_id: &'a str,
    ) -> Fut<'a, Option<CuAxDetail>> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer access review is not available from this source".into(),
            ))
        })
    }
    fn customer_identity_workspace<'a>(&'a self) -> Fut<'a, CuIxView> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer identity reviews are not available from this source".into(),
            ))
        })
    }
    fn customer_identity_decide<'a>(
        &'a self,
        _id: &'a str,
        _action: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CuIxDecideReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer identity decision is not available from this source".into(),
            ))
        })
    }
    fn customer_review_counts<'a>(&'a self) -> Fut<'a, CuReviews> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer review counts are not available from this source".into(),
            ))
        })
    }
    fn customer_access_revoke<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CuAxReceipt> {
        Box::pin(async move {
            Err(SalesError::Unavailable(
                "customer access revocation is not available from this source".into(),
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

const STALE_HEADERS: [&str; 6] = [
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-context-record",
];

pub struct HttpSalesPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
}

impl<T: Transport> HttpSalesPort<T> {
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
            context_user: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        if !user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch))
        {
            self.context_user = Some(user_id);
        } else {
            self.context_user = None;
        }
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = legal_wire::scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            !STALE_HEADERS
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
        });
        out
    }

    fn with_extra(&self, extra: &[(String, String)]) -> Vec<(String, String)> {
        let kept: Vec<(String, String)> = extra
            .iter()
            .filter(|(name, _)| {
                !STALE_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
                    && !CTX_HEADERS
                        .iter()
                        .any(|seen| seen.eq_ignore_ascii_case(name))
                    && !name.eq_ignore_ascii_case("x-erpx-context-user")
            })
            .cloned()
            .collect();
        let mut out = self.send_headers();
        out.retain(|(name, _)| {
            !kept
                .iter()
                .any(|(extra_name, _)| extra_name.eq_ignore_ascii_case(name))
        });
        out.extend(kept);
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
        if !seg_ok(&self.slug) {
            return Err(FetchError::Invalid("holding slug is invalid".into()));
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, SalesError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_with_extra(
        &self,
        suffix: &str,
        extra: &[(String, String)],
        record: Option<&str>,
    ) -> Result<TransportResponse, SalesError> {
        if self.slug.is_empty() {
            return Err(SalesError::Invalid("holding slug is required".into()));
        }
        if !seg_ok(&self.slug) {
            return Err(SalesError::Invalid("holding slug is invalid".into()));
        }
        let mut headers = self.with_extra(extra);
        if let Some(record) = record {
            headers.push(("x-erpx-context-record".to_owned(), record.to_owned()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &headers)
            .map_err(|message| SalesError::Unavailable(message))?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, SalesError> {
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

    fn post(
        &self,
        suffix: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, SalesError> {
        if self.slug.is_empty() {
            return Err(SalesError::Invalid("holding slug is required".into()));
        }
        if !seg_ok(&self.slug) {
            return Err(SalesError::Invalid("holding slug is invalid".into()));
        }
        let headers = self.with_extra(extra);
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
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
    fn into_error(self) -> SalesError {
        match self {
            FetchError::Transport(message) => SalesError::Unavailable(message),
            FetchError::Invalid(message) => SalesError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 => SalesError::Unauthorized,
                403 => SalesError::Forbidden,
                404 => SalesError::NotFound,
                409 => SalesError::Conflict(message),
                400 | 422 => SalesError::Invalid(message),
                _ => SalesError::Unavailable(message),
            },
        }
    }
}

fn text_req(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn num_req(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn doc_of(row: &Value, kind: &str) -> Option<Doc> {
    if row.get("kind").and_then(Value::as_str) != Some(kind) {
        return None;
    }
    let subtotal = num_req(row, "subtotal_minor")?;
    let tax = num_req(row, "tax_minor")?;
    if subtotal < 0 || tax < 0 {
        return None;
    }
    let total = subtotal.checked_add(tax)?;
    if let Some(declared) = row.get("total_minor") {
        if declared.as_i64() != Some(total) {
            return None;
        }
    }
    text_req(row, &["party_id"])?;
    Some(Doc {
        id: text_req(row, &["id"])?,
        number: text_req(row, &["number"])?,
        counterparty: text_req(row, &["party_name"])?,
        total_minor: total,
        currency: text_req(row, &["currency"])?,
        state: text_req(row, &["state", "status"])?,
    })
}

fn opt_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::Null) => Some(String::new()),
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

fn line_of(row: &Value) -> Option<Line> {
    let quantity = num_req(row, "quantity_milli")?;
    let fulfilled = num_req(row, "fulfilled_milli")?;
    let price = num_req(row, "price_minor")?;
    let subtotal = num_req(row, "subtotal_minor")?;
    let tax = num_req(row, "tax_minor")?;
    let ordinal = num_req(row, "ordinal")?;
    let tax_bps = num_req(row, "tax_bps")?;
    if quantity <= 0
        || fulfilled < 0
        || fulfilled > quantity
        || price < 0
        || subtotal < 0
        || tax < 0
        || ordinal < 0
        || !(0..=10_000).contains(&tax_bps)
    {
        return None;
    }
    let item_type = text_req(row, &["item_type"])?;
    if item_type != "stock" && item_type != "service" {
        return None;
    }
    Some(Line {
        id: text_req(row, &["id"])?,
        product_id: text_req(row, &["product_id"])?,
        tax_bps,
        sku: row.get("sku").and_then(Value::as_str)?.to_owned(),
        description: row.get("description").and_then(Value::as_str)?.to_owned(),
        quantity_milli: quantity,
        fulfilled_milli: fulfilled,
        price_minor: price,
        subtotal_minor: subtotal,
        tax_minor: tax,
        ordinal,
        item_type,
        unit: row.get("unit").and_then(Value::as_str)?.to_owned(),
    })
}

fn detail_of(
    data: &Value,
    kind: &str,
    id: &str,
    company: Option<&str>,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<Option<Detail>, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales document detail".into());
    let row = data
        .get("order")
        .filter(|value| value.is_object())
        .ok_or_else(bad)?;
    let found = text_req(row, &["kind"]).ok_or_else(bad)?;
    if found != kind {
        return Ok(None);
    }
    let rows = data
        .get("lines")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(bad)?;
    let doc = doc_of(row, kind).ok_or_else(bad)?;
    if doc.id != id {
        return Err(SalesError::Unavailable("sales document id mismatch".into()));
    }
    let scope_text = |key: &str| -> Result<Option<String>, SalesError> {
        match row.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            _ => Err(bad()),
        }
    };
    if let Some(want) = company {
        if scope_text("company_id")?.as_deref() != Some(want) {
            return Err(SalesError::Unavailable(
                "sales document company mismatch".into(),
            ));
        }
    }
    if let Some(want) = branch {
        if scope_text("branch_id")?.as_deref() != Some(want) {
            return Err(SalesError::Unavailable(
                "sales document branch mismatch".into(),
            ));
        }
    }
    if let Some(want) = department {
        if scope_text("department_id")?.as_deref() != Some(want) {
            return Err(SalesError::Unavailable(
                "sales document department mismatch".into(),
            ));
        }
    }
    let version = num_req(row, "version")
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(bad)?;
    let party_id = text_req(row, &["party_id"]).ok_or_else(bad)?;
    let opt_field = |key: &str| -> Result<Option<String>, SalesError> {
        match row.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            _ => Err(bad()),
        }
    };
    let warehouse_id = opt_field("warehouse_id")?;
    let price_list_id = opt_field("price_list_id")?;
    let discount_reason = opt_field("discount_reason")?;
    let mut lines = Vec::with_capacity(rows.len());
    for item in rows {
        lines.push(line_of(item).ok_or_else(bad)?);
    }
    lines.sort_by_key(|line| line.ordinal);
    let mut seen: Vec<&str> = Vec::with_capacity(lines.len());
    let mut ordinals: BTreeSet<i64> = BTreeSet::new();
    let mut products: BTreeSet<&str> = BTreeSet::new();
    let mut subtotal: i64 = 0;
    let mut tax: i64 = 0;
    for line in &lines {
        if seen.contains(&line.id.as_str())
            || !ordinals.insert(line.ordinal)
            || !products.insert(line.product_id.as_str())
        {
            return Err(bad());
        }
        seen.push(&line.id);
        subtotal = subtotal.checked_add(line.subtotal_minor).ok_or_else(bad)?;
        tax = tax.checked_add(line.tax_minor).ok_or_else(bad)?;
    }
    let order_subtotal = num_req(row, "subtotal_minor").ok_or_else(bad)?;
    let order_tax = num_req(row, "tax_minor").ok_or_else(bad)?;
    if subtotal != order_subtotal || tax != order_tax {
        return Err(bad());
    }
    let stamp_text = |key: &str| -> Result<Option<String>, SalesError> {
        match row.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
            _ => Err(bad()),
        }
    };
    let approved_by = stamp_text("approved_by")?;
    let discount_approved_by = stamp_text("discount_approved_by")?;
    let discount_approved_at = match row.get("discount_approved_at") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_i64()
                .filter(|held| (0..=MAX_SAFE_VERSION).contains(held))
                .ok_or_else(bad)?,
        ),
    };
    Ok(Some(Detail {
        doc,
        party_id,
        warehouse_id,
        price_list_id,
        discount_reason,
        version,
        order_date: opt_text(row, "order_date").ok_or_else(bad)?,
        due_date: opt_text(row, "due_date").ok_or_else(bad)?,
        note: opt_text(row, "note").ok_or_else(bad)?,
        subtotal_minor: order_subtotal,
        tax_minor: order_tax,
        discount_approval_required: match row
            .get("discount_approval_required")
            .and_then(Value::as_i64)
        {
            Some(0) => false,
            Some(1) => true,
            _ => return Err(bad()),
        },
        approved_by,
        discount_approved_by,
        discount_approved_at,
        lines,
    }))
}

fn receipt_of(
    data: &Value,
    id: &str,
    action: Action,
    expected_version: i64,
    key: &str,
) -> Result<Receipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed transition receipt".into());
    let row = data.as_object().ok_or_else(bad)?;
    if row.len() != 4 {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable(
            "transition receipt id mismatch".into(),
        ));
    }
    let state = text_req(data, &["state"]).ok_or_else(bad)?;
    if state != action.status() {
        return Err(SalesError::Unavailable(
            "transition receipt state mismatch".into(),
        ));
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if version != want {
        return Err(SalesError::Unavailable(
            "transition receipt version mismatch".into(),
        ));
    }
    let sales_id = match data.get("salesId") {
        Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return Err(bad()),
    };
    if action == Action::Convert {
        let want = format!("order-{key}");
        if sales_id.as_deref() != Some(want.as_str()) {
            return Err(SalesError::Unavailable(
                "transition receipt sales id mismatch".into(),
            ));
        }
    } else if sales_id.is_some() {
        return Err(bad());
    }
    Ok(Receipt {
        id: rid,
        state,
        version,
        sales_id,
    })
}

pub(crate) fn valid_date(value: &str) -> bool {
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
    let year = value[0..4].parse::<i32>().ok();
    let month = value[5..7].parse::<u32>().ok();
    let day = value[8..10].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (year, month, day) else {
        return false;
    };
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    day <= days
}

fn seg_ok(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value
            .bytes()
            .any(|byte| byte <= b' ' || byte == 0x7f || byte == b'/' || byte == b'\\')
}

fn qty_milli_text(milli: i64) -> String {
    let whole = milli / 1000;
    let frac = milli % 1000;
    if frac == 0 {
        format!("{whole}")
    } else {
        let text = format!("{frac:03}").trim_end_matches('0').to_owned();
        format!("{whole}.{text}")
    }
}

fn cancel_receipt_of(data: &Value, id: &str, expected_version: i64) -> Result<Receipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed cancellation receipt".into());
    let row = data.as_object().ok_or_else(bad)?;
    if row.len() != 4 {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id || rid.len() > 200 {
        return Err(SalesError::Unavailable(
            "cancellation receipt id mismatch".into(),
        ));
    }
    let state = text_req(data, &["state"]).ok_or_else(bad)?;
    if state != "cancelled" {
        return Err(bad());
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if version != want {
        return Err(SalesError::Unavailable(
            "cancellation receipt version mismatch".into(),
        ));
    }
    if !matches!(data.get("salesId"), Some(Value::Null)) {
        return Err(bad());
    }
    Ok(Receipt {
        id: rid,
        state,
        version,
        sales_id: None,
    })
}

fn reserve_receipt_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ReserveReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed reservation receipt".into());
    let row = data.as_object().ok_or_else(bad)?;
    if row.len() != 2 {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id || rid.len() > 200 {
        return Err(SalesError::Unavailable(
            "reservation receipt id mismatch".into(),
        ));
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if version != want {
        return Err(SalesError::Unavailable(
            "reservation receipt version mismatch".into(),
        ));
    }
    Ok(ReserveReceipt { id: rid, version })
}

fn fulfill_receipt_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    key: &str,
) -> Result<FulfillReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed fulfillment receipt".into());
    let row = data.as_object().ok_or_else(bad)?;
    if row.len() != 4 {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id || rid.len() > 200 {
        return Err(SalesError::Unavailable(
            "fulfillment receipt id mismatch".into(),
        ));
    }
    let fulfillment_id = text_req(data, &["fulfillmentId"]).ok_or_else(bad)?;
    if fulfillment_id != format!("delivery-{key}") {
        return Err(SalesError::Unavailable(
            "fulfillment receipt delivery id mismatch".into(),
        ));
    }
    let state = text_req(data, &["state"]).ok_or_else(bad)?;
    if !matches!(state.as_str(), "partially_fulfilled" | "fulfilled") {
        return Err(bad());
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if version != want {
        return Err(SalesError::Unavailable(
            "fulfillment receipt version mismatch".into(),
        ));
    }
    Ok(FulfillReceipt {
        id: rid,
        fulfillment_id,
        version,
        state,
    })
}

fn invoice_receipt_of(data: &Value, key: &str) -> Result<InvoiceReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed invoice receipt".into());
    let row = data.as_object().ok_or_else(bad)?;
    if row.len() != 2 {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid.len() > 200 {
        return Err(bad());
    }
    let invoice_id = text_req(data, &["invoiceId"]).ok_or_else(bad)?;
    if invoice_id != format!("invoice-{key}") {
        return Err(SalesError::Unavailable(
            "invoice receipt id mismatch".into(),
        ));
    }
    Ok(InvoiceReceipt {
        id: rid,
        invoice_id,
    })
}

fn cn_settings_receipt_of(
    data: &Value,
    expected_version: i64,
    company: Option<&str>,
) -> Result<CnSettingsReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer notification settings receipt".into());
    if !exact_keys(data, &["companyId", "adapter", "version"]) {
        return Err(bad());
    }
    let company_id = text_req(data, &["companyId"]).ok_or_else(bad)?;
    if company_id.len() > 200 || company.is_some_and(|held| held != company_id) {
        return Err(SalesError::Unavailable(
            "customer notification settings company mismatch".into(),
        ));
    }
    let adapter =
        CnAdapter::parse(&text_req(data, &["adapter"]).ok_or_else(bad)?).ok_or_else(bad)?;
    let version = num_req(data, "version").ok_or_else(bad)?;
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if version != want {
        return Err(SalesError::Unavailable(
            "customer notification settings version mismatch".into(),
        ));
    }
    Ok(CnSettingsReceipt {
        company_id,
        adapter,
        version,
    })
}

fn cn_receipt_of(
    data: &Value,
    notification_id: Option<&str>,
    expected_version: i64,
) -> Result<CnReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer notification receipt".into());
    if !exact_keys(data, &["id", "orderId", "status", "version"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if id.len() > 200 || notification_id.is_some_and(|held| held != id) {
        return Err(SalesError::Unavailable(
            "customer notification receipt id mismatch".into(),
        ));
    }
    let order_id = text_req(data, &["orderId"]).ok_or_else(bad)?;
    if order_id.len() > 200 {
        return Err(bad());
    }
    if text_req(data, &["status"]).as_deref() != Some("pending") {
        return Err(bad());
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if version != want {
        return Err(SalesError::Unavailable(
            "customer notification receipt version mismatch".into(),
        ));
    }
    Ok(CnReceipt {
        id,
        order_id,
        status: "pending".to_owned(),
        version,
    })
}

fn cn_reconcile_receipt_of(
    data: &Value,
    notification_id: &str,
    expected_version: i64,
) -> Result<CnReconcileReceipt, SalesError> {
    let bad =
        || SalesError::Unavailable("malformed customer notification reconciliation receipt".into());
    if !exact_keys(
        data,
        &["id", "orderId", "status", "version", "reconciliationId"],
    ) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if id.len() > 200 || id != notification_id {
        return Err(SalesError::Unavailable(
            "customer notification reconciliation id mismatch".into(),
        ));
    }
    let order_id = text_req(data, &["orderId"]).ok_or_else(bad)?;
    if order_id.len() > 200 {
        return Err(bad());
    }
    let status = text_req(data, &["status"]).ok_or_else(bad)?;
    if !matches!(status.as_str(), "sent" | "cancelled") {
        return Err(bad());
    }
    let reconciliation_id = text_req(data, &["reconciliationId"]).ok_or_else(bad)?;
    if reconciliation_id.len() > 200 {
        return Err(bad());
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if version != want {
        return Err(SalesError::Unavailable(
            "customer notification reconciliation version mismatch".into(),
        ));
    }
    Ok(CnReconcileReceipt {
        id,
        order_id,
        status,
        version,
        reconciliation_id,
    })
}

fn rt_request_receipt_of(data: &Value, key: &str) -> Result<RtReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer return receipt".into());
    if !exact_keys(data, &["id", "orderId", "status", "version"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if id != format!("return-{key}") {
        return Err(SalesError::Unavailable(
            "customer return receipt id mismatch".into(),
        ));
    }
    let order_id = text_req(data, &["orderId"]).ok_or_else(bad)?;
    if order_id.len() > 200 {
        return Err(bad());
    }
    if text_req(data, &["status"]).as_deref() != Some("requested") {
        return Err(bad());
    }
    if num_req(data, "version") != Some(1) {
        return Err(bad());
    }
    Ok(RtReceipt {
        id,
        order_id,
        status: "requested".to_owned(),
        version: 1,
    })
}

fn rt_decide_receipt_of(
    data: &Value,
    id: &str,
    act: RtAct,
    expected_version: i64,
) -> Result<RtDecideReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer return decision receipt".into());
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id || rid.len() > 200 {
        return Err(SalesError::Unavailable(
            "customer return decision receipt id mismatch".into(),
        ));
    }
    if text_req(data, &["status"]).as_deref() != Some(act.status()) {
        return Err(bad());
    }
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if num_req(data, "version") != Some(want) {
        return Err(SalesError::Unavailable(
            "customer return decision receipt version mismatch".into(),
        ));
    }
    let credit_journal_id = match act {
        RtAct::Approve => {
            let object = data.as_object().ok_or_else(bad)?;
            let allowed = [
                "id",
                "status",
                "version",
                "creditJournalId",
                "stockJournalId",
                "goodsFxJournalId",
            ];
            if object.len() < 4
                || object.len() > allowed.len()
                || object.keys().any(|held| !allowed.contains(&held.as_str()))
                || !object.contains_key("creditJournalId")
            {
                return Err(bad());
            }
            for key in ["stockJournalId", "goodsFxJournalId"] {
                if object.contains_key(key) {
                    let held = text_req(data, &[key]).ok_or_else(bad)?;
                    if held.is_empty() || held.len() > 200 {
                        return Err(bad());
                    }
                }
            }
            let credit = text_req(data, &["creditJournalId"]).ok_or_else(bad)?;
            if credit.is_empty() || credit.len() > 200 {
                return Err(bad());
            }
            Some(credit)
        }
        RtAct::Reject => {
            if !exact_keys(data, &["id", "status", "version"]) {
                return Err(bad());
            }
            None
        }
    };
    Ok(RtDecideReceipt {
        id: rid,
        status: act.status().to_owned(),
        version: want,
        credit_journal_id,
    })
}

fn rt_complete_receipt_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<RtCompleteReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer return completion receipt".into());
    if !exact_keys(
        data,
        &[
            "id",
            "orderId",
            "status",
            "version",
            "creditedMinor",
            "refundMinor",
            "refundId",
        ],
    ) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id || rid.len() > 200 {
        return Err(SalesError::Unavailable(
            "customer return completion receipt id mismatch".into(),
        ));
    }
    let order_id = text_req(data, &["orderId"]).ok_or_else(bad)?;
    if order_id.len() > 200 {
        return Err(bad());
    }
    if text_req(data, &["status"]).as_deref() != Some("posted") {
        return Err(bad());
    }
    let want = expected_version.checked_add(1).ok_or_else(bad)?;
    if num_req(data, "version") != Some(want) {
        return Err(SalesError::Unavailable(
            "customer return completion receipt version mismatch".into(),
        ));
    }
    let credited_minor = num_req(data, "creditedMinor").ok_or_else(bad)?;
    let refund_minor = num_req(data, "refundMinor").ok_or_else(bad)?;
    if credited_minor < 0 || refund_minor < 0 {
        return Err(bad());
    }
    let refund_id = match data.get("refundId") {
        Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() && text.len() <= 200 => Some(text.clone()),
        _ => return Err(bad()),
    };
    if (refund_minor > 0) != refund_id.is_some() {
        return Err(bad());
    }
    Ok(RtCompleteReceipt {
        id: rid,
        order_id,
        status: "posted".to_owned(),
        version: want,
        credited_minor,
        refund_minor,
        refund_id,
    })
}

fn st_invoice_of(data: &Value, id: &str) -> Result<StInvoice, SalesError> {
    let bad = || SalesError::Unavailable("malformed invoice row".into());
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id || rid.len() > 200 {
        return Err(SalesError::Unavailable("invoice row id mismatch".into()));
    }
    let number = text_req(data, &["invoice_number"]).ok_or_else(bad)?;
    if number.len() > 200 {
        return Err(bad());
    }
    let counterparty = text_req(data, &["party_name"]).ok_or_else(bad)?;
    if counterparty.len() > 500 {
        return Err(bad());
    }
    let currency = text_req(data, &["currency"]).ok_or_else(bad)?;
    if currency.len() > 200 {
        return Err(bad());
    }
    let status = text_req(data, &["status"]).ok_or_else(bad)?;
    if status.len() > 200 {
        return Err(bad());
    }
    let version = num_req(data, "version")
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(bad)?;
    let invoice_date = text_req(data, &["invoice_date"]).ok_or_else(bad)?;
    if !valid_date(&invoice_date) {
        return Err(bad());
    }
    let outstanding_minor = num_req(data, "outstanding_minor")
        .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(bad)?;
    let total_minor = num_req(data, "total_minor")
        .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(bad)?;
    Ok(StInvoice {
        id: rid,
        number,
        counterparty,
        currency,
        status,
        version,
        invoice_date,
        outstanding_minor,
        total_minor,
    })
}

fn ec_line_of(row: &Value) -> Option<EcLine> {
    if !exact_keys(
        row,
        &[
            "id",
            "listingId",
            "listingVersion",
            "productId",
            "quantityMilli",
            "priceMinor",
            "ordinal",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let listing_id = text_req(row, &["listingId"])?;
    let product_id = text_req(row, &["productId"])?;
    if !cart_id_like(&id) || !cart_id_like(&listing_id) || !cart_id_like(&product_id) {
        return None;
    }
    let listing_version = num_req(row, "listingVersion")?;
    let quantity_milli = num_req(row, "quantityMilli")?;
    let price_minor = num_req(row, "priceMinor")?;
    let ordinal = num_req(row, "ordinal")?;
    if !(1..=MAX_SAFE_VERSION).contains(&listing_version)
        || !(1..=MAX_SAFE_VERSION).contains(&quantity_milli)
        || !(0..=MAX_SAFE_VERSION).contains(&price_minor)
        || !(0..=MAX_SAFE_VERSION).contains(&ordinal)
    {
        return None;
    }
    Some(EcLine {
        id,
        listing_id,
        listing_version,
        product_id,
        quantity_milli,
        price_minor,
        ordinal,
    })
}

fn ec_verified_org<'a>(
    scope: &'a Value,
    context: &Context,
    actor: &str,
) -> Result<(Option<&'a str>, Option<&'a str>), SalesError> {
    let resolve = |slug_key: &str, id_key: &str, selected: Option<&str>| {
        match (scope.get(slug_key), scope.get(id_key), selected) {
            (Some(Value::Null), Some(Value::Null), None) => Ok(None),
            (Some(Value::String(slug)), Some(Value::String(id)), Some(wanted))
                if slug == wanted && cart_id_like(id) => Ok(Some(id.as_str())),
            _ => Err(SalesError::Forbidden),
        }
    };
    if scope["userId"].as_str() != Some(actor)
        || scope["companyId"].as_str() != Some(context.company())
        || scope["assignmentId"].as_str() != Some(context.assignment())
        || scope["assignmentVersion"].as_u64() != Some(context.assignment_version())
        || scope["revision"].as_u64() != Some(context.revision())
    {
        return Err(SalesError::Forbidden);
    }
    Ok((
        resolve("branchSlug", "branchId", context.branch())?,
        resolve("departmentSlug", "departmentId", context.department())?,
    ))
}

fn ec_cart_of(
    data: &Value,
    id: &str,
    company: Option<&str>,
    branch: Option<&str>,
    department: Option<&str>,
    expected_version: Option<i64>,
) -> Result<EcCart, SalesError> {
    let bad = || SalesError::Unavailable("malformed ecommerce cart".into());
    if !exact_keys(
        data,
        &[
            "id",
            "companyId",
            "branchId",
            "departmentId",
            "channelId",
            "partyId",
            "warehouseId",
            "currency",
            "status",
            "version",
            "lines",
        ],
    ) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if !cart_id_like(&rid) {
        return Err(bad());
    }
    if rid != id {
        return Err(SalesError::Unavailable(
            "ecommerce cart id mismatch".into(),
        ));
    }
    let company_id = text_req(data, &["companyId"]).ok_or_else(bad)?;
    if !cart_id_like(&company_id) || company.is_some_and(|held| held != company_id) {
        return Err(bad());
    }
    let branch_id = text_req(data, &["branchId"]).ok_or_else(bad)?;
    let channel_id = text_req(data, &["channelId"]).ok_or_else(bad)?;
    let party_id = text_req(data, &["partyId"]).ok_or_else(bad)?;
    let warehouse_id = text_req(data, &["warehouseId"]).ok_or_else(bad)?;
    if !cart_id_like(&branch_id)
        || !cart_id_like(&channel_id)
        || !cart_id_like(&party_id)
        || !cart_id_like(&warehouse_id)
        || branch.is_some_and(|held| held != branch_id)
    {
        return Err(bad());
    }
    let department_id = null_text(data, "departmentId").ok_or_else(bad)?;
    if department_id
        .as_deref()
        .is_some_and(|held| !cart_id_like(held))
        || department.is_some_and(|held| department_id.as_deref() != Some(held))
    {
        return Err(bad());
    }
    let currency = text_req(data, &["currency"]).ok_or_else(bad)?;
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(bad());
    }
    let status = text_req(data, &["status"]).ok_or_else(bad)?;
    if !matches!(status.as_str(), "open" | "checked_out" | "abandoned") {
        return Err(bad());
    }
    let version = num_req(data, "version")
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(bad)?;
    if expected_version.is_some_and(|held| held != version) {
        return Err(SalesError::Unavailable(
            "ecommerce cart version mismatch".into(),
        ));
    }
    let rows = data
        .get("lines")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let mut lines = Vec::with_capacity(rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut listings: BTreeSet<String> = BTreeSet::new();
    let mut ordinals: BTreeSet<i64> = BTreeSet::new();
    for row in rows {
        let line = ec_line_of(row).ok_or_else(bad)?;
        if !ids.insert(line.id.clone())
            || !listings.insert(line.listing_id.clone())
            || !ordinals.insert(line.ordinal)
        {
            return Err(bad());
        }
        lines.push(line);
    }
    lines.sort_by_key(|line| line.ordinal);
    Ok(EcCart {
        id: rid,
        company_id,
        branch_id,
        department_id,
        channel_id,
        party_id,
        warehouse_id,
        currency,
        status,
        version,
        lines,
    })
}

const EC_LIST_MAX: usize = 5000;

fn ec_cart_summary_of(
    row: &Value,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Option<EcCartSummary> {
    if !exact_keys(
        row,
        &[
            "id",
            "company_id",
            "branch_id",
            "department_id",
            "channel_id",
            "party_id",
            "warehouse_id",
            "currency",
            "status",
            "created_by",
            "version",
            "created_at",
            "updated_at",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let company_id = text_req(row, &["company_id"])?;
    let branch_id = text_req(row, &["branch_id"])?;
    let channel_id = text_req(row, &["channel_id"])?;
    let party_id = text_req(row, &["party_id"])?;
    let warehouse_id = text_req(row, &["warehouse_id"])?;
    let created_by = text_req(row, &["created_by"])?;
    if !id_like(&id)
        || !id_like(&company_id)
        || !id_like(&branch_id)
        || !id_like(&channel_id)
        || !id_like(&party_id)
        || !id_like(&warehouse_id)
        || !id_like(&created_by)
        || company_id != company
        || branch.is_some_and(|held| held != branch_id)
    {
        return None;
    }
    let department_id = null_text(row, "department_id")?;
    if department_id
        .as_deref()
        .is_some_and(|held| !id_like(held))
        || department.is_some_and(|held| department_id.as_deref() != Some(held))
    {
        return None;
    }
    let currency = text_req(row, &["currency"])?;
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    let status = text_req(row, &["status"])?;
    if !matches!(status.as_str(), "open" | "checked_out" | "abandoned") {
        return None;
    }
    let version = num_req(row, "version")?;
    let created_at = num_req(row, "created_at")?;
    let updated_at = num_req(row, "updated_at")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version)
        || !(0..=MAX_SAFE_VERSION).contains(&created_at)
        || !(0..=MAX_SAFE_VERSION).contains(&updated_at)
    {
        return None;
    }
    Some(EcCartSummary {
        id,
        company_id,
        branch_id,
        department_id,
        channel_id,
        party_id,
        warehouse_id,
        currency,
        status,
        created_by,
        version,
        created_at,
        updated_at,
    })
}

fn ec_channel_of(row: &Value, company: &str) -> Option<EcChannel> {
    if !exact_keys(
        row,
        &[
            "id",
            "company_id",
            "name",
            "channel_type",
            "configuration_json",
            "status",
            "created_by",
            "reviewed_by",
            "version",
            "created_at",
            "updated_at",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let company_id = text_req(row, &["company_id"])?;
    let name = text_req(row, &["name"])?;
    let channel_type = text_req(row, &["channel_type"])?;
    let configuration_json = text_req(row, &["configuration_json"])?;
    let status = text_req(row, &["status"])?;
    let created_by = text_req(row, &["created_by"])?;
    if !id_like(&id)
        || !id_like(&company_id)
        || company_id != company
        || !pl_text_ok(&name, 2048, false)
        || !matches!(channel_type.as_str(), "web" | "marketplace" | "social")
        || !pl_text_ok(&configuration_json, 64 * 1024, false)
        || !matches!(status.as_str(), "draft" | "active" | "rejected" | "retired")
        || !id_like(&created_by)
    {
        return None;
    }
    let reviewed_by = null_text(row, "reviewed_by")?;
    if reviewed_by.as_deref().is_some_and(|held| !id_like(held)) {
        return None;
    }
    let version = num_req(row, "version")?;
    let created_at = num_req(row, "created_at")?;
    let updated_at = num_req(row, "updated_at")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version)
        || !(0..=MAX_SAFE_VERSION).contains(&created_at)
        || !(0..=MAX_SAFE_VERSION).contains(&updated_at)
        || updated_at < created_at
    {
        return None;
    }
    Some(EcChannel {
        id,
        company_id,
        name,
        channel_type,
        configuration_json,
        status,
        created_by,
        reviewed_by,
        version,
        created_at,
        updated_at,
    })
}

fn ec_carts_of(
    body: &str,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<Vec<EcCartSummary>, SalesError> {
    let bad = || SalesError::Unavailable("malformed ecommerce workspace list".into());
    let root: Value = serde_json::from_str(body).map_err(|_| bad())?;
    if !exact_keys(&root, &["channels", "carts"]) {
        return Err(bad());
    }
    let channels = root
        .get("channels")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= EC_LIST_MAX)
        .ok_or_else(bad)?;
    let mut channel_ids: BTreeSet<String> = BTreeSet::new();
    for row in channels {
        let channel = ec_channel_of(row, company).ok_or_else(bad)?;
        if !channel_ids.insert(channel.id) {
            return Err(bad());
        }
    }
    let rows = root
        .get("carts")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= EC_LIST_MAX)
        .ok_or_else(bad)?;
    let mut carts = Vec::with_capacity(rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let cart = ec_cart_summary_of(row, company, branch, department).ok_or_else(bad)?;
        if !ids.insert(cart.id.clone()) {
            return Err(bad());
        }
        carts.push(cart);
    }
    Ok(carts)
}

fn ec_channel_lookup(
    body: &str,
    id: &str,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<Option<EcChannel>, SalesError> {
    let bad = || SalesError::Unavailable("malformed ecommerce channel".into());
    let root: Value = serde_json::from_str(body).map_err(|_| bad())?;
    if !exact_keys(&root, &["channels", "carts"]) {
        return Err(bad());
    }
    let channels = root
        .get("channels")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= EC_LIST_MAX)
        .ok_or_else(bad)?;
    let mut found = None;
    let mut channel_ids: BTreeSet<String> = BTreeSet::new();
    for row in channels {
        let channel = ec_channel_of(row, company).ok_or_else(bad)?;
        if !channel_ids.insert(channel.id.clone()) {
            return Err(bad());
        }
        if channel.id == id {
            found = Some(channel);
        }
    }
    let rows = root
        .get("carts")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= EC_LIST_MAX)
        .ok_or_else(bad)?;
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let cart = ec_cart_summary_of(row, company, branch, department).ok_or_else(bad)?;
        if !ids.insert(cart.id) {
            return Err(bad());
        }
    }
    Ok(found)
}

fn ec_listing_of(row: &Value, company: &str) -> Option<EcListing> {
    if !exact_keys(
        row,
        &[
            "id",
            "company_id",
            "channel_id",
            "product_id",
            "title",
            "currency",
            "price_minor",
            "status",
            "created_by",
            "reviewed_by",
            "version",
            "created_at",
            "updated_at",
            "product_name",
            "channel_name",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let company_id = text_req(row, &["company_id"])?;
    let channel_id = text_req(row, &["channel_id"])?;
    let product_id = text_req(row, &["product_id"])?;
    let created_by = text_req(row, &["created_by"])?;
    if !id_like(&id)
        || !id_like(&company_id)
        || company_id != company
        || !id_like(&channel_id)
        || !id_like(&product_id)
        || !id_like(&created_by)
    {
        return None;
    }
    let reviewed_by = null_text(row, "reviewed_by")?;
    if reviewed_by.as_deref().is_some_and(|held| !id_like(held)) {
        return None;
    }
    let title = text_req(row, &["title"])?;
    let product_name = text_req(row, &["product_name"])?;
    let channel_name = text_req(row, &["channel_name"])?;
    if !pl_text_ok(&title, 512, false)
        || !pl_text_ok(&product_name, 512, false)
        || !pl_text_ok(&channel_name, 512, false)
        || title.trim().is_empty()
        || product_name.trim().is_empty()
        || channel_name.trim().is_empty()
    {
        return None;
    }
    let currency = text_req(row, &["currency"])?;
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    let status = text_req(row, &["status"])?;
    if !matches!(status.as_str(), "draft" | "published" | "rejected" | "retired") {
        return None;
    }
    let price_minor = num_req(row, "price_minor")?;
    let version = num_req(row, "version")?;
    let created_at = num_req(row, "created_at")?;
    let updated_at = num_req(row, "updated_at")?;
    if !(0..=MAX_SAFE_VERSION).contains(&price_minor)
        || !(1..=MAX_SAFE_VERSION).contains(&version)
        || !(0..=MAX_SAFE_VERSION).contains(&created_at)
        || !(0..=MAX_SAFE_VERSION).contains(&updated_at)
        || updated_at < created_at
    {
        return None;
    }
    Some(EcListing {
        id,
        company_id,
        channel_id,
        product_id,
        title,
        currency,
        price_minor,
        status,
        product_name,
        channel_name,
        version,
    })
}

fn ec_listing_lookup(
    body: &str,
    id: &str,
    company: &str,
) -> Result<Option<EcListing>, SalesError> {
    let bad = || SalesError::Unavailable("malformed ecommerce listing".into());
    let root: Value = serde_json::from_str(body).map_err(|_| bad())?;
    if !exact_keys(&root, &["listings", "checkouts"]) {
        return Err(bad());
    }
    let checkouts = root
        .get("checkouts")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= EC_LIST_MAX)
        .ok_or_else(bad)?;
    for row in checkouts {
        let scalar = row.as_object().is_some_and(|object| {
            object.values().all(|value| {
                matches!(value, Value::Null | Value::String(_) | Value::Number(_))
            })
        });
        if !scalar
            || !text_req(row, &["id"]).is_some_and(|held| id_like(&held))
            || text_req(row, &["company_id"]).as_deref() != Some(company)
        {
            return Err(bad());
        }
    }
    let rows = root
        .get("listings")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= EC_LIST_MAX)
        .ok_or_else(bad)?;
    let mut found = None;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
    for row in rows {
        let listing = ec_listing_of(row, company).ok_or_else(bad)?;
        if !seen.insert(listing.id.clone())
            || !pairs.insert((listing.channel_id.clone(), listing.product_id.clone()))
        {
            return Err(bad());
        }
        if listing.id == id {
            found = Some(listing);
        }
    }
    Ok(found)
}

fn ec_checkout_of(
    body: &str,
    id: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<EcCheckout, SalesError> {
    let bad = || SalesError::Unavailable("malformed ecommerce checkout".into());
    let root: Value = serde_json::from_str(body).map_err(|_| bad())?;
    if !exact_keys(&root, &["checkout"]) {
        return Err(bad());
    }
    let data = root.get("checkout").ok_or_else(bad)?;
    if !exact_keys(
        data,
        &[
            "id",
            "cart_id",
            "cart_version",
            "sales_order_id",
            "sales_order_version",
            "status",
            "created_by",
            "version",
            "created_at",
            "updated_at",
            "channel_id",
            "party_id",
            "warehouse_id",
            "branch_id",
            "department_id",
            "number",
            "order_state",
        ],
    ) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if !cart_id_like(&rid) {
        return Err(bad());
    }
    if rid != id {
        return Err(SalesError::Unavailable(
            "ecommerce checkout id mismatch".into(),
        ));
    }
    let cart_id = text_req(data, &["cart_id"]).ok_or_else(bad)?;
    let sales_order_id = text_req(data, &["sales_order_id"]).ok_or_else(bad)?;
    let created_by = text_req(data, &["created_by"]).ok_or_else(bad)?;
    let channel_id = text_req(data, &["channel_id"]).ok_or_else(bad)?;
    let party_id = text_req(data, &["party_id"]).ok_or_else(bad)?;
    let warehouse_id = text_req(data, &["warehouse_id"]).ok_or_else(bad)?;
    let branch_id = text_req(data, &["branch_id"]).ok_or_else(bad)?;
    if !cart_id_like(&cart_id)
        || !cart_id_like(&sales_order_id)
        || !cart_id_like(&created_by)
        || !cart_id_like(&channel_id)
        || !cart_id_like(&party_id)
        || !cart_id_like(&warehouse_id)
        || !cart_id_like(&branch_id)
        || branch.is_some_and(|held| held != branch_id)
    {
        return Err(bad());
    }
    let department_id = null_text(data, "department_id").ok_or_else(bad)?;
    if department_id
        .as_deref()
        .is_some_and(|held| !cart_id_like(held))
        || department.is_some_and(|held| department_id.as_deref() != Some(held))
    {
        return Err(bad());
    }
    let status = text_req(data, &["status"]).ok_or_else(bad)?;
    if !matches!(
        status.as_str(),
        "submitted" | "confirmed" | "partially_fulfilled" | "fulfilled" | "cancelled"
    ) {
        return Err(bad());
    }
    let number = text_req(data, &["number"]).ok_or_else(bad)?;
    let order_state = text_req(data, &["order_state"]).ok_or_else(bad)?;
    if !pl_text_ok(&number, 512, false)
        || !matches!(
            order_state.as_str(),
            "draft"
                | "submitted"
                | "confirmed"
                | "partially_fulfilled"
                | "fulfilled"
                | "converted"
                | "cancelled"
        )
    {
        return Err(bad());
    }
    let cart_version = num_req(data, "cart_version").ok_or_else(bad)?;
    let sales_order_version = num_req(data, "sales_order_version").ok_or_else(bad)?;
    let version = num_req(data, "version").ok_or_else(bad)?;
    let created_at = num_req(data, "created_at").ok_or_else(bad)?;
    let updated_at = num_req(data, "updated_at").ok_or_else(bad)?;
    if !(1..=MAX_SAFE_VERSION).contains(&cart_version)
        || !(1..=MAX_SAFE_VERSION).contains(&sales_order_version)
        || !(1..=MAX_SAFE_VERSION).contains(&version)
        || !(0..=MAX_SAFE_VERSION).contains(&created_at)
        || !(0..=MAX_SAFE_VERSION).contains(&updated_at)
        || updated_at < created_at
    {
        return Err(bad());
    }
    Ok(EcCheckout {
        id: rid,
        cart_id,
        cart_version,
        sales_order_id,
        sales_order_version,
        status,
        created_by,
        version,
        created_at,
        updated_at,
        channel_id,
        party_id,
        warehouse_id,
        branch_id,
        department_id,
        number,
        order_state,
    })
}

fn rt_line_of(row: &Value) -> Option<RtLine> {
    if !exact_keys(
        row,
        &[
            "id",
            "fulfillment_id",
            "order_line_id",
            "quantity_milli",
            "value_minor",
            "subtotal_minor",
            "tax_minor",
            "product_id",
            "item_type",
            "description",
            "sku",
            "returned_milli",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let fulfillment_id = text_req(row, &["fulfillment_id"])?;
    let order_line_id = text_req(row, &["order_line_id"])?;
    let product_id = text_req(row, &["product_id"])?;
    if !id_like(&id)
        || !id_like(&fulfillment_id)
        || !id_like(&order_line_id)
        || !id_like(&product_id)
    {
        return None;
    }
    let item_type = text_req(row, &["item_type"])?;
    if item_type.chars().count() > 30 || item_type.chars().any(char::is_control) {
        return None;
    }
    let description = text_req(row, &["description"])?;
    if description.chars().count() > 2000 || description.chars().any(char::is_control) {
        return None;
    }
    let sku = text_req(row, &["sku"])?;
    if sku.chars().count() > 64 || sku.chars().any(char::is_control) {
        return None;
    }
    let quantity_milli = num_req(row, "quantity_milli")?;
    let value_minor = num_req(row, "value_minor")?;
    let subtotal_minor = num_req(row, "subtotal_minor")?;
    let tax_minor = num_req(row, "tax_minor")?;
    let returned_milli = num_req(row, "returned_milli")?;
    if ![
        quantity_milli,
        value_minor,
        subtotal_minor,
        tax_minor,
        returned_milli,
    ]
    .iter()
    .all(|value| (0..=MAX_SAFE_VERSION).contains(value))
    {
        return None;
    }
    Some(RtLine {
        id,
        fulfillment_id,
        order_line_id,
        quantity_milli,
        value_minor,
        subtotal_minor,
        tax_minor,
        product_id,
        item_type,
        description,
        sku,
        returned_milli,
    })
}

fn rt_lines_of(data: &Value) -> Result<Vec<RtLine>, SalesError> {
    let bad = || SalesError::Unavailable("malformed fulfilled return lines".into());
    let rows = data.as_array().ok_or_else(bad)?;
    if rows.len() > 500 {
        return Err(bad());
    }
    rows.iter()
        .map(rt_line_of)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(bad)
}

fn ful_read_of(row: &Value, order_id: &str) -> Option<FulRead> {
    if !exact_keys(
        row,
        &[
            "id",
            "order_id",
            "fulfillment_date",
            "completion_kind",
            "version",
            "invoice_id",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let row_order = text_req(row, &["order_id"])?;
    let fulfillment_date = text_req(row, &["fulfillment_date"])?;
    let completion_kind = text_req(row, &["completion_kind"])?;
    if !id_like(&id)
        || row_order != order_id
        || !valid_date(&fulfillment_date)
        || !matches!(completion_kind.as_str(), "goods" | "mixed" | "service")
    {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    let invoice_id = null_text(row, "invoice_id")?;
    if invoice_id
        .as_deref()
        .is_some_and(|value| !id_like(value))
    {
        return None;
    }
    Some(FulRead {
        id,
        order_id: row_order,
        fulfillment_date,
        completion_kind,
        version,
        invoice_id,
    })
}

fn ful_reads_of(data: &Value, order_id: &str) -> Result<Vec<FulRead>, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales fulfillments".into());
    let rows = data.as_array().ok_or_else(bad)?;
    if rows.len() > 500 {
        return Err(bad());
    }
    rows.iter()
        .map(|row| ful_read_of(row, order_id))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(bad)
}

fn st_receipt_of(data: &Value, key: &str) -> Result<StReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed invoice settlement receipt".into());
    if !exact_keys(data, &["id", "paymentId", "outstandingMinor"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if id.len() > 200 {
        return Err(bad());
    }
    let payment_id = match data.get("paymentId") {
        Some(Value::String(text)) if text.len() <= 200 => text.clone(),
        _ => return Err(bad()),
    };
    if !payment_id.is_empty() && payment_id != format!("payment-{key}") {
        return Err(SalesError::Unavailable(
            "invoice settlement receipt payment mismatch".into(),
        ));
    }
    let outstanding_minor = num_req(data, "outstandingMinor")
        .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(bad)?;
    Ok(StReceipt {
        id,
        payment_id,
        outstanding_minor,
    })
}

fn minor_text(minor: i64) -> String {
    format!("{}.{:02}", minor / 100, minor % 100)
}

fn st_opt_id(value: &Option<String>) -> Result<Option<String>, SalesError> {
    match value {
        None => Ok(None),
        Some(text) => {
            let held = text.trim();
            if held.is_empty() || held.chars().count() > 180 || held.chars().any(char::is_control) {
                return Err(SalesError::Invalid(
                    "invalid settlement reference id".into(),
                ));
            }
            Ok(Some(held.to_owned()))
        }
    }
}

fn note_ok(value: &str, limit: usize) -> bool {
    value.chars().count() <= limit
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

fn id_like(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.contains('/')
        && !value.contains('\\')
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn cart_id_like(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn exact_keys(row: &Value, keys: &[&str]) -> bool {
    legal_wire::exact_keys(row, keys)
}

fn null_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        _ => None,
    }
}

fn plist_of(row: &Value, company: Option<&str>) -> Option<PriceList> {
    if !exact_keys(
        row,
        &[
            "id",
            "company_id",
            "name",
            "currency",
            "customer_id",
            "valid_from",
            "valid_until",
            "max_auto_discount_bps",
            "status",
            "version",
            "created_by",
            "approved_by",
            "approval_reason",
            "activated_at",
            "created_at",
            "updated_at",
            "customer_name",
        ],
    ) {
        return None;
    }
    let company_id = text_req(row, &["company_id"])?;
    if company.is_some_and(|held| held != company_id) {
        return None;
    }
    let name = text_req(row, &["name"])?;
    if !(3..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return None;
    }
    let currency = text_req(row, &["currency"])?;
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    let valid_from = text_req(row, &["valid_from"])?;
    let valid_until = text_req(row, &["valid_until"])?;
    if !valid_date(&valid_from) || !valid_date(&valid_until) || valid_until < valid_from {
        return None;
    }
    let max_bps = num_req(row, "max_auto_discount_bps")?;
    if !(0..=10_000).contains(&max_bps) {
        return None;
    }
    let status = text_req(row, &["status"])?;
    if !matches!(
        status.as_str(),
        "draft" | "active" | "superseded" | "cancelled"
    ) {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    if !id_like(&id) {
        return None;
    }
    let created_by = text_req(row, &["created_by"])?;
    if !id_like(&created_by) {
        return None;
    }
    let customer_id = null_text(row, "customer_id")?;
    if customer_id.as_deref().is_some_and(|value| !id_like(value)) {
        return None;
    }
    let approved_by = null_text(row, "approved_by")?;
    if approved_by.as_deref().is_some_and(|value| !id_like(value)) {
        return None;
    }
    let approval_reason = null_text(row, "approval_reason")?;
    if approval_reason
        .as_deref()
        .is_some_and(|value| !note_ok(value, 1000))
    {
        return None;
    }
    let activated_at = match row.get("activated_at") {
        Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_i64()?),
        _ => return None,
    };
    if activated_at.is_some_and(|value| value < 0) {
        return None;
    }
    let created_at = num_req(row, "created_at")?;
    let updated_at = num_req(row, "updated_at")?;
    if created_at < 0 || updated_at < created_at {
        return None;
    }
    if status == "active"
        && (approved_by.is_none()
            || approved_by.as_deref() == Some(created_by.as_str())
            || approval_reason.is_none()
            || activated_at.is_none())
    {
        return None;
    }
    let customer_name = null_text(row, "customer_name")?;
    if customer_name
        .as_deref()
        .is_some_and(|value| value.chars().count() > 2000)
    {
        return None;
    }
    Some(PriceList {
        id,
        company_id,
        name,
        currency,
        customer_id,
        customer_name,
        valid_from,
        valid_until,
        max_bps,
        status,
        version,
        created_by,
        approved_by,
        approval_reason,
        activated_at,
    })
}

fn pitem_of(row: &Value) -> Option<PriceItem> {
    if !exact_keys(
        row,
        &[
            "id",
            "price_list_id",
            "product_id",
            "price_minor",
            "tax_bps",
            "ordinal",
            "sku",
            "product_name",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let price_list_id = text_req(row, &["price_list_id"])?;
    let product_id = text_req(row, &["product_id"])?;
    if !id_like(&id) || !id_like(&price_list_id) || !id_like(&product_id) {
        return None;
    }
    let price_minor = num_req(row, "price_minor")?;
    let tax_bps = num_req(row, "tax_bps")?;
    let ordinal = num_req(row, "ordinal")?;
    if price_minor < 0 || !(0..=10_000).contains(&tax_bps) || ordinal < 0 {
        return None;
    }
    let sku = row.get("sku").and_then(Value::as_str)?.to_owned();
    let product_name = row.get("product_name").and_then(Value::as_str)?.to_owned();
    if sku.chars().count() > 200 || product_name.chars().count() > 1024 {
        return None;
    }
    Some(PriceItem {
        id,
        price_list_id,
        product_id,
        sku,
        product_name,
        price_minor,
        tax_bps,
        ordinal,
    })
}

fn workspace_of(root: &Value, company: Option<&str>) -> Result<PriceWorkspace, SalesError> {
    let bad = || SalesError::Unavailable("malformed price-list workspace".into());
    let object = root.as_object().ok_or_else(bad)?;
    let data = if object.contains_key("lists") {
        if object.len() != 2 || !object.contains_key("items") {
            return Err(bad());
        }
        root.clone()
    } else {
        let held = root
            .get("data")
            .filter(|value| value.is_object())
            .ok_or_else(bad)?;
        if !exact_keys(held, &["lists", "items"]) {
            return Err(bad());
        }
        held.clone()
    };
    let list_rows = data
        .get("lists")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 500)
        .ok_or_else(bad)?;
    let item_rows = data
        .get("items")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 5000)
        .ok_or_else(bad)?;
    let mut lists = Vec::with_capacity(list_rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in list_rows {
        let list = plist_of(row, company).ok_or_else(bad)?;
        if !ids.insert(list.id.clone()) {
            return Err(bad());
        }
        lists.push(list);
    }
    let mut items = Vec::with_capacity(item_rows.len());
    let mut products: BTreeSet<(String, String)> = BTreeSet::new();
    let mut ordinals: BTreeSet<(String, i64)> = BTreeSet::new();
    for row in item_rows {
        let item = pitem_of(row).ok_or_else(bad)?;
        if !ids.contains(&item.price_list_id)
            || !products.insert((item.price_list_id.clone(), item.product_id.clone()))
            || !ordinals.insert((item.price_list_id.clone(), item.ordinal))
        {
            return Err(bad());
        }
        items.push(item);
    }
    Ok(PriceWorkspace { lists, items })
}

fn price_detail_of(
    root: &Value,
    id: &str,
    company: &str,
) -> Result<Option<PriceDetail>, SalesError> {
    let workspace = workspace_of(root, Some(company))?;
    let Some(list) = workspace.lists.into_iter().find(|held| held.id == id) else {
        return Ok(None);
    };
    let mut items: Vec<PriceItem> = workspace
        .items
        .into_iter()
        .filter(|item| item.price_list_id == id)
        .collect();
    items.sort_by(|left, right| {
        left.ordinal
            .cmp(&right.ordinal)
            .then(left.id.cmp(&right.id))
    });
    Ok(Some(PriceDetail { list, items }))
}

fn price_receipt_of(
    data: &Value,
    id: &str,
    status: &str,
    version: i64,
) -> Result<PriceReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed price-list receipt".into());
    if !exact_keys(data, &["id", "status", "version"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable(
            "price-list receipt id mismatch".into(),
        ));
    }
    let found = text_req(data, &["status"]).ok_or_else(bad)?;
    if found != status {
        return Err(bad());
    }
    let held = num_req(data, "version").ok_or_else(bad)?;
    if held != version {
        return Err(SalesError::Unavailable(
            "price-list receipt version mismatch".into(),
        ));
    }
    Ok(PriceReceipt {
        id: rid,
        status: found,
        version: held,
    })
}

fn svc_text(row: &Value, key: &str, limit: usize) -> Option<String> {
    let text = text_req(row, &[key])?;
    if text.chars().count() > limit || text.chars().any(char::is_control) {
        return None;
    }
    Some(text)
}

fn svc_product_of(row: &Value) -> Option<SvcProduct> {
    if !exact_keys(
        row,
        &[
            "id",
            "sku",
            "name",
            "unit",
            "priceMinor",
            "taxBps",
            "status",
            "version",
        ],
    ) {
        return None;
    }
    let id = svc_text(row, "id", 200)?;
    let sku = svc_text(row, "sku", 200)?;
    let name = svc_text(row, "name", 1024)?;
    let unit = svc_text(row, "unit", 200)?;
    let price_minor = num_req(row, "priceMinor")?;
    let tax_bps = num_req(row, "taxBps")?;
    let status = text_req(row, &["status"])?;
    let version = num_req(row, "version")?;
    if price_minor < 0
        || !(0..=10_000).contains(&tax_bps)
        || !matches!(status.as_str(), "active" | "archived")
        || !(1..=MAX_SAFE_VERSION).contains(&version)
    {
        return None;
    }
    Some(SvcProduct {
        id,
        sku,
        name,
        unit,
        price_minor,
        tax_bps,
        status,
        version,
    })
}

fn svc_view_of(data: &Value, company: Option<&str>) -> Result<SvcView, SalesError> {
    let bad = || SalesError::Unavailable("malformed service catalogue".into());
    if !exact_keys(
        data,
        &[
            "companyId",
            "available",
            "contextKey",
            "currency",
            "canCreate",
            "products",
            "unavailableReason",
        ],
    ) {
        return Err(bad());
    }
    let company_id = svc_text(data, "companyId", 200).ok_or_else(bad)?;
    if company.is_some_and(|held| held != company_id) {
        return Err(bad());
    }
    let available = data
        .get("available")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let can_create = data
        .get("canCreate")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let context_key = null_text(data, "contextKey").ok_or_else(bad)?;
    if context_key
        .as_deref()
        .is_some_and(|value| value.is_empty() || value.chars().count() > 2000)
    {
        return Err(bad());
    }
    let currency = null_text(data, "currency").ok_or_else(bad)?;
    if currency.as_deref().is_some_and(|value| {
        value.is_empty() || value.chars().count() > 32 || value.chars().any(char::is_control)
    }) {
        return Err(bad());
    }
    let unavailable_reason = null_text(data, "unavailableReason").ok_or_else(bad)?;
    if unavailable_reason.as_deref().is_some_and(|value| {
        !matches!(
            value,
            "authority-required" | "purchase-required" | "sales-posting-required"
        )
    }) {
        return Err(bad());
    }
    if !available && (can_create || context_key.is_some()) {
        return Err(bad());
    }
    let rows = data
        .get("products")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let mut products = Vec::with_capacity(rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let product = svc_product_of(row).ok_or_else(bad)?;
        if !ids.insert(product.id.clone()) {
            return Err(bad());
        }
        products.push(product);
    }
    Ok(SvcView {
        company_id,
        available,
        context_key,
        currency,
        can_create,
        products,
        unavailable_reason,
    })
}

fn svc_receipt_of(data: &Value, key: &str) -> Result<SvcReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed service item receipt".into());
    if !exact_keys(data, &["id", "version"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if id != format!("products-{key}") {
        return Err(SalesError::Unavailable(
            "service item receipt id mismatch".into(),
        ));
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    if version != 1 {
        return Err(SalesError::Unavailable(
            "service item receipt version mismatch".into(),
        ));
    }
    Ok(SvcReceipt { id, version })
}

fn svc_body(input: &SvcInput) -> Result<Value, SalesError> {
    let sku = input.sku.trim();
    if !(2..=40).contains(&sku.chars().count()) || sku.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Use a service code of 2 to 40 characters.".into(),
        ));
    }
    let name = input.name.trim();
    if !(2..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Use a service name of 2 to 160 characters.".into(),
        ));
    }
    let unit = input.unit.trim();
    let unit = if unit.is_empty() { "each" } else { unit };
    if !(1..=30).contains(&unit.chars().count()) || unit.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Use a unit of 1 to 30 characters.".into(),
        ));
    }
    if input.price_minor < 0 || !(0..=10_000).contains(&input.tax_bps) {
        return Err(SalesError::Invalid("Use one bounded service item.".into()));
    }
    Ok(serde_json::json!({
        "itemType": "service",
        "trackingMode": "none",
        "sku": sku,
        "name": name,
        "unit": unit,
        "price": price_wire(input.price_minor),
        "taxBps": input.tax_bps,
        "status": "active",
    }))
}

fn cu_terms_of(row: &Value) -> Option<i64> {
    match row.get("payment_terms_days") {
        None | Some(Value::Null) => Some(30),
        Some(value) => value.as_i64().filter(|days| (0..=365).contains(days)),
    }
}

fn cu_credit_of(row: &Value) -> Option<i64> {
    match row.get("credit_limit_minor") {
        None | Some(Value::Null) => Some(0),
        Some(value) => value
            .as_i64()
            .filter(|minor| (0..=MAX_SAFE_VERSION).contains(minor)),
    }
}

fn cu_email_of(row: &Value) -> Option<String> {
    match row.get("notification_email") {
        None | Some(Value::Null) => Some(String::new()),
        Some(Value::String(value)) => {
            let held = value.trim();
            if held.chars().count() <= 320 && !held.chars().any(char::is_control) {
                Some(held.to_owned())
            } else {
                None
            }
        }
        Some(_) => None,
    }
}

fn cu_consent_of(row: &Value) -> Option<String> {
    match row.get("notification_consent") {
        None | Some(Value::Null) => Some("unknown".to_owned()),
        Some(Value::String(value))
            if matches!(value.as_str(), "unknown" | "granted" | "revoked") =>
        {
            Some(value.clone())
        }
        Some(_) => None,
    }
}

fn cu_customer_of(row: &Value) -> Option<CuCustomer> {
    let id = svc_text(row, "id", 200)?;
    if !id_like(&id) {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    let status = text_req(row, &["status"])?;
    if !matches!(status.as_str(), "active" | "blocked") {
        return None;
    }
    Some(CuCustomer {
        id,
        code: svc_text(row, "code", 1024)?,
        name: svc_text(row, "name", 1024)?,
        currency: svc_text(row, "currency", 16)?,
        status,
        version,
        payment_terms_days: cu_terms_of(row)?,
        credit_limit_minor: cu_credit_of(row)?,
        notification_email: cu_email_of(row)?,
        notification_consent: cu_consent_of(row)?,
    })
}

fn cu_view_of(data: &Value, company: Option<&str>) -> Result<CuView, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales customers".into());
    let currency = svc_text(data, "currency", 3).ok_or_else(bad)?;
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(bad());
    }
    let rows = data
        .get("parties")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > 1000 {
        return Err(bad());
    }
    let mut customers = Vec::new();
    for row in rows {
        if row.get("kind").and_then(Value::as_str) != Some("customer") {
            continue;
        }
        let held_company = cu_dup_bounded(row, "company_id", 1, 200)
            .filter(|value| id_like(value))
            .ok_or_else(bad)?;
        if company.is_some_and(|want| want != held_company) {
            return Err(bad());
        }
        if !matches!(row.get("person_id"), None | Some(Value::Null)) {
            return Err(bad());
        }
        let customer = cu_customer_of(row).ok_or_else(bad)?;
        if customer.currency != currency
            || customer.code.trim().is_empty()
            || customer.name.trim().is_empty()
            || customers
                .iter()
                .any(|held: &CuCustomer| held.id == customer.id)
        {
            return Err(bad());
        }
        customers.push(customer);
    }
    Ok(CuView {
        currency,
        customers,
    })
}

fn cu_email_ok(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    if value.chars().count() > 320
        || value.chars().any(char::is_control)
        || value.chars().any(char::is_whitespace)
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

fn cu_body(input: &CuInput) -> Result<Value, SalesError> {
    let invalid = |message: &str| SalesError::Invalid(message.to_owned());
    let code = input.code.trim();
    if !(2..=40).contains(&code.chars().count()) || code.chars().any(char::is_control) {
        return Err(invalid("Use a customer code of 2 to 40 characters."));
    }
    let name = input.name.trim();
    if !(2..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(invalid("Use a customer name of 2 to 160 characters."));
    }
    if !(0..=365).contains(&input.payment_terms_days) {
        return Err(invalid("Use payment terms of 0 to 365 days."));
    }
    if !(0..=MAX_SAFE_VERSION).contains(&input.credit_limit_minor) {
        return Err(invalid(
            "Enter a credit limit with up to two decimal places.",
        ));
    }
    if !matches!(input.status.as_str(), "active" | "blocked") {
        return Err(invalid("Choose a customer status."));
    }
    let email = input.notification_email.trim();
    if !cu_email_ok(email) {
        return Err(invalid("Use a valid notification email address."));
    }
    if !matches!(
        input.notification_consent.as_str(),
        "unknown" | "granted" | "revoked"
    ) {
        return Err(invalid("Choose a notification consent state."));
    }
    if input
        .expected_version
        .is_some_and(|version| !(1..=MAX_SAFE_VERSION).contains(&version))
    {
        return Err(invalid("Refresh the customer before saving."));
    }
    let mut body = serde_json::json!({
        "kind": "customer",
        "code": code,
        "name": name,
        "paymentTermsDays": input.payment_terms_days,
        "creditLimit": price_wire(input.credit_limit_minor),
        "status": input.status,
        "notificationEmail": email,
        "notificationConsent": input.notification_consent,
    });
    if let Some(version) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(version);
    }
    Ok(body)
}

fn cu_receipt_of(data: &Value, want_id: &str, want_version: i64) -> Result<CuReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer receipt".into());
    if !exact_keys(data, &["id", "version"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    let version = num_req(data, "version").ok_or_else(bad)?;
    if id != want_id || !id_like(&id) || version != want_version {
        return Err(bad());
    }
    Ok(CuReceipt { id, version })
}

fn cu_dup_bounded(row: &Value, key: &str, min: usize, max: usize) -> Option<String> {
    let text = row.get(key)?.as_str()?;
    let count = text.chars().count();
    ((min..=max).contains(&count) && !text.chars().any(char::is_control)).then(|| text.to_owned())
}

fn cu_dup_bool(row: &Value, key: &str) -> Option<bool> {
    row.get(key).and_then(Value::as_bool)
}

fn cu_dup_opt_id(row: &Value, key: &str) -> Option<Option<String>> {
    null_text(row, key).and_then(|value| match &value {
        None => Some(None),
        Some(id) if id_like(id) => Some(Some(id.clone())),
        Some(_) => None,
    })
}

fn cu_dup_row_of(row: &Value) -> Option<CuDupRow> {
    let parsed = CuDupRow {
        id: cu_dup_bounded(row, "id", 1, 200)?,
        company_id: cu_dup_bounded(row, "company_id", 1, 200)?,
        left_customer_id: cu_dup_bounded(row, "left_customer_id", 1, 200)?,
        right_customer_id: cu_dup_bounded(row, "right_customer_id", 1, 200)?,
        left_name: cu_dup_bounded(row, "left_name", 1, 300)?,
        right_name: cu_dup_bounded(row, "right_name", 1, 300)?,
        left_code: cu_dup_bounded(row, "left_code", 0, 200)?,
        right_code: cu_dup_bounded(row, "right_code", 0, 200)?,
        left_tax_registration: null_text(row, "left_tax_registration")
            .filter(|value| value.as_deref().is_none_or(|text| text.chars().count() <= 200 && !text.chars().any(char::is_control)))?,
        right_tax_registration: null_text(row, "right_tax_registration")
            .filter(|value| value.as_deref().is_none_or(|text| text.chars().count() <= 200 && !text.chars().any(char::is_control)))?,
        left_status: text_req(row, &["left_status"])?,
        right_status: text_req(row, &["right_status"])?,
        left_merged_into_id: cu_dup_opt_id(row, "left_merged_into_id")?,
        right_merged_into_id: cu_dup_opt_id(row, "right_merged_into_id")?,
        status: text_req(row, &["status"])?,
        canonical_customer_id: cu_dup_opt_id(row, "canonical_customer_id")?,
        evidence: cu_dup_bounded(row, "evidence", 3, 2000)?,
        created_by: cu_dup_bounded(row, "created_by", 1, 200)?,
        reviewed_by: cu_dup_opt_id(row, "reviewed_by")?,
        version: num_req(row, "version")?,
        created_at: num_req(row, "created_at")?,
        updated_at: num_req(row, "updated_at")?,
        actor_eligible: cu_dup_bool(row, "actor_eligible")?,
        can_review: cu_dup_bool(row, "canReview")?,
        can_reopen: cu_dup_bool(row, "canReopen")?,
        can_merge: cu_dup_bool(row, "canMerge")?,
    };
    if !id_like(&parsed.id)
        || !id_like(&parsed.company_id)
        || !id_like(&parsed.left_customer_id)
        || !id_like(&parsed.right_customer_id)
        || parsed.left_customer_id == parsed.right_customer_id
        || !matches!(parsed.left_status.as_str(), "active" | "blocked")
        || !matches!(parsed.right_status.as_str(), "active" | "blocked")
        || !matches!(parsed.status.as_str(), "pending" | "distinct" | "duplicate" | "merged")
        || !id_like(&parsed.created_by)
        || !(1..=MAX_SAFE_VERSION).contains(&parsed.version)
        || !(0..=MAX_SAFE_VERSION).contains(&parsed.created_at)
        || !(0..=MAX_SAFE_VERSION).contains(&parsed.updated_at)
        || (parsed.can_review && parsed.status != "pending")
        || (parsed.can_merge && parsed.status != "duplicate")
        || (parsed.can_reopen && matches!(parsed.status.as_str(), "pending" | "merged"))
        || (parsed.can_review && !parsed.actor_eligible)
        || (parsed.can_merge && !parsed.actor_eligible)
        || (parsed.can_reopen && !parsed.actor_eligible)
    {
        return None;
    }
    match parsed.status.as_str() {
        "pending" | "distinct" => {
            if parsed.canonical_customer_id.is_some() {
                return None;
            }
        }
        _ => {
            let canonical = parsed.canonical_customer_id.as_deref()?;
            if canonical != parsed.left_customer_id && canonical != parsed.right_customer_id {
                return None;
            }
        }
    }
    Some(parsed)
}

fn cu_dup_event_of(row: &Value) -> Option<CuDupEvent> {
    let parsed = CuDupEvent {
        id: cu_dup_bounded(row, "id", 1, 200)?,
        version: num_req(row, "version")?,
        action: cu_dup_bounded(row, "action", 1, 200)?,
        actor_id: cu_dup_bounded(row, "actor_id", 1, 200)?,
        reason: cu_dup_bounded(row, "reason", 3, 2000)?,
        canonical_customer_id: cu_dup_opt_id(row, "canonical_customer_id")?,
        created_at: num_req(row, "created_at")?,
    };
    (id_like(&parsed.id)
        && (1..=1_000_000).contains(&parsed.version)
        && id_like(&parsed.actor_id)
        && (0..=MAX_SAFE_VERSION).contains(&parsed.created_at))
    .then_some(parsed)
}

fn cu_dup_detail_of(
    data: &Value,
    review_id: &str,
    company: Option<&str>,
) -> Result<CuDupDetail, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer duplicate review".into());
    let row = data
        .get("row")
        .and_then(cu_dup_row_of)
        .filter(|parsed| parsed.id == review_id)
        .filter(|parsed| company.is_none_or(|held| held == parsed.company_id))
        .ok_or_else(bad)?;
    let history_rows = data
        .get("history")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 500)
        .ok_or_else(bad)?;
    let mut history = Vec::new();
    let mut previous = 0i64;
    for entry in history_rows {
        let parsed = cu_dup_event_of(entry).ok_or_else(bad)?;
        if parsed.version <= previous
            || history.iter().any(|seen: &CuDupEvent| seen.id == parsed.id)
        {
            return Err(bad());
        }
        previous = parsed.version;
        history.push(parsed);
    }
    Ok(CuDupDetail { row, history })
}

fn cu_dup_customer_of(row: &Value) -> Option<CuDupCustomer> {
    let parsed = CuDupCustomer {
        id: cu_dup_bounded(row, "id", 1, 200)?,
        name: cu_dup_bounded(row, "name", 1, 300)?,
        code: cu_dup_bounded(row, "code", 0, 200)?,
        tax_registration: null_text(row, "tax_registration")
            .filter(|value| value.as_deref().is_none_or(|text| text.chars().count() <= 200 && !text.chars().any(char::is_control)))?,
        version: num_req(row, "version")?,
    };
    (id_like(&parsed.id)
        && !parsed.name.trim().is_empty()
        && (1..=MAX_SAFE_VERSION).contains(&parsed.version))
    .then_some(parsed)
}

fn cu_dup_view_of(data: &Value, company: Option<&str>) -> Result<CuDupView, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer duplicate reviews".into());
    let entries = data
        .get("rows")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 200)
        .ok_or_else(bad)?;
    let mut rows = Vec::new();
    for entry in entries {
        let parsed = cu_dup_row_of(entry).ok_or_else(bad)?;
        if company.is_some_and(|want| want != parsed.company_id) {
            return Err(bad());
        }
        if rows.iter().any(|seen: &CuDupRow| seen.id == parsed.id) {
            return Err(bad());
        }
        rows.push(parsed);
    }
    let customer_entries = data
        .get("customers")
        .and_then(Value::as_array)
        .filter(|customers| customers.len() <= 500)
        .ok_or_else(bad)?;
    let mut customers = Vec::new();
    for entry in customer_entries {
        let parsed = cu_dup_customer_of(entry).ok_or_else(bad)?;
        if customers
            .iter()
            .any(|seen: &CuDupCustomer| seen.id == parsed.id)
        {
            return Err(bad());
        }
        customers.push(parsed);
    }
    Ok(CuDupView {
        rows,
        customers,
        can_create: cu_dup_bool(data, "canCreate").ok_or_else(bad)?,
    })
}

pub(crate) fn cu_dup_bad_create_receipt() -> SalesError {
    SalesError::Unavailable("invalid customer duplicate result".into())
}

fn cu_dup_reason_text(value: &str) -> Option<String> {
    let reason = value.trim();
    ((3..=2000).contains(&reason.chars().count()) && !reason.chars().any(char::is_control))
        .then(|| reason.to_owned())
}

pub fn cu_dup_create_body(input: &CuDupCreateInput) -> Result<String, SalesError> {
    let invalid = |message: &str| SalesError::Invalid(message.to_owned());
    if !id_like(&input.left_customer_id)
        || !id_like(&input.right_customer_id)
        || input.left_customer_id == input.right_customer_id
    {
        return Err(invalid(
            "Choose two different customers for this duplicate review.",
        ));
    }
    let evidence = cu_dup_reason_text(&input.evidence)
        .ok_or_else(|| invalid("Record evidence between 3 and 2000 characters."))?;
    Ok(serde_json::json!({
        "leftCustomerId": input.left_customer_id,
        "rightCustomerId": input.right_customer_id,
        "evidence": evidence,
    })
    .to_string())
}

fn cu_dup_create_receipt_of(data: &Value, key: &str) -> Result<CuDupCreateReceipt, SalesError> {
    let bad = cu_dup_bad_create_receipt;
    if !exact_keys(data, &["id", "status", "version"]) {
        return Err(bad());
    }
    let receipt = CuDupCreateReceipt {
        id: text_req(data, &["id"]).ok_or_else(bad)?,
        status: text_req(data, &["status"]).ok_or_else(bad)?,
        version: num_req(data, "version").ok_or_else(bad)?,
    };
    if receipt.id != format!("customer-duplicate-{key}")
        || !id_like(&receipt.id)
        || receipt.status != "pending"
        || receipt.version != 1
    {
        return Err(bad());
    }
    Ok(receipt)
}

pub(crate) fn cu_dup_bad_resolve_receipt() -> SalesError {
    SalesError::Unavailable("invalid customer duplicate result".into())
}

pub fn cu_dup_resolve_body(input: &CuDupResolveInput) -> Result<String, SalesError> {
    let invalid = |message: &str| SalesError::Invalid(message.to_owned());
    if !id_like(&input.review_id) || input.review_id == "." || input.review_id == ".." {
        return Err(invalid(
            "Choose a duplicate review available in this workspace.",
        ));
    }
    if !matches!(input.action.as_str(), "distinct" | "duplicate") {
        return Err(invalid(
            "Choose whether these customers are duplicates or distinct.",
        ));
    }
    if !(1..=MAX_SAFE_VERSION).contains(&input.expected_version) {
        return Err(invalid(
            "Refresh the duplicate reviews before recording a decision.",
        ));
    }
    let reason = cu_dup_reason_text(&input.reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    let body = if input.action == "duplicate" {
        let canonical = input
            .canonical_customer_id
            .as_deref()
            .filter(|value| id_like(value))
            .ok_or_else(|| invalid("Choose the canonical customer record."))?;
        serde_json::json!({
            "id": input.review_id,
            "action": "duplicate",
            "expectedVersion": input.expected_version,
            "canonicalCustomerId": canonical,
            "reason": reason,
        })
    } else {
        if input.canonical_customer_id.is_some() {
            return Err(invalid(
                "Record a distinct decision without a canonical customer.",
            ));
        }
        serde_json::json!({
            "id": input.review_id,
            "action": "distinct",
            "expectedVersion": input.expected_version,
            "reason": reason,
        })
    };
    Ok(body.to_string())
}

fn cu_dup_resolve_receipt_of(
    data: &Value,
    input: &CuDupResolveInput,
) -> Result<CuDupResolveReceipt, SalesError> {
    let bad = cu_dup_bad_resolve_receipt;
    if !exact_keys(data, &["id", "status", "version"]) {
        return Err(bad());
    }
    let receipt = CuDupResolveReceipt {
        id: text_req(data, &["id"]).ok_or_else(bad)?,
        status: text_req(data, &["status"]).ok_or_else(bad)?,
        version: num_req(data, "version").ok_or_else(bad)?,
    };
    let want_version = input.expected_version.checked_add(1).ok_or_else(bad)?;
    if receipt.id != input.review_id
        || !id_like(&receipt.id)
        || receipt.status != input.action
        || receipt.version != want_version
    {
        return Err(bad());
    }
    Ok(receipt)
}

fn cu_ax_email_of(row: &Value) -> Option<String> {
    let email = row.get("email")?.as_str()?;
    let held = email.trim().to_ascii_lowercase();
    (held == email
        && (3..=254).contains(&held.chars().count())
        && !held.is_empty()
        && cu_email_ok(&held))
    .then_some(held)
}

fn cu_ax_row_of(row: &Value, company: Option<&str>) -> Option<CuAxRow> {
    let held_company = cu_dup_bounded(row, "company_id", 1, 200)?;
    if !id_like(&held_company) || !company.is_none_or(|want| want == held_company) {
        return None;
    }
    let parsed = CuAxRow {
        id: cu_dup_bounded(row, "id", 1, 200)?,
        number: cu_dup_bounded(row, "number", 1, 200)?,
        status: text_req(row, &["status"])?,
        customer_id: cu_dup_bounded(row, "customer_id", 1, 200)?,
        email: cu_ax_email_of(row)?,
        version: num_req(row, "version")?,
        can_revoke: cu_dup_bool(row, "canRevoke")?,
    };
    (id_like(&parsed.id)
        && id_like(&parsed.customer_id)
        && matches!(
            parsed.status.as_str(),
            "pending" | "approved" | "rejected" | "revoked"
        )
        && (!parsed.can_revoke || matches!(parsed.status.as_str(), "pending" | "approved"))
        && (1..=MAX_SAFE_VERSION).contains(&parsed.version))
    .then_some(parsed)
}

fn cu_ax_revoke_receipt_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<CuAxReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer access revocation receipt".into());
    if !exact_keys(data, &["id", "status", "version"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    let want_version = expected_version.checked_add(1).ok_or_else(bad)?;
    if rid != id
        || text_req(data, &["status"]).as_deref() != Some("revoked")
        || num_req(data, "version") != Some(want_version)
    {
        return Err(bad());
    }
    Ok(CuAxReceipt {
        id: rid,
        status: "revoked".to_owned(),
        version: want_version,
    })
}

fn cu_ax_event_of(row: &Value) -> Option<CuAxEvent> {
    let parsed = CuAxEvent {
        version: num_req(row, "version")?,
        action: cu_dup_bounded(row, "action", 1, 200)?,
        actor_id: cu_dup_bounded(row, "actor_id", 1, 200)?,
        reason: cu_dup_bounded(row, "reason", 3, 2000)?,
        created_at: num_req(row, "created_at")?,
    };
    ((1..=1_000_000).contains(&parsed.version)
        && parsed.action.trim() == parsed.action
        && id_like(&parsed.actor_id)
        && parsed.reason.trim() == parsed.reason
        && (0..=MAX_SAFE_VERSION).contains(&parsed.created_at))
    .then_some(parsed)
}

fn cu_ax_read_of(row: &Value) -> Option<CuAxRead> {
    let parsed = CuAxRead {
        binding_version: num_req(row, "binding_version")?,
        user_id: cu_dup_bounded(row, "user_id", 1, 200)?,
        read_at: num_req(row, "read_at")?,
        projection_version: cu_dup_bounded(row, "projection_version", 1, 200)?,
    };
    ((1..=MAX_SAFE_VERSION).contains(&parsed.binding_version)
        && id_like(&parsed.user_id)
        && (0..=MAX_SAFE_VERSION).contains(&parsed.read_at))
    .then_some(parsed)
}

fn cu_ax_detail_of(
    data: &Value,
    access_id: &str,
    company: Option<&str>,
) -> Result<CuAxDetail, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer access review".into());
    let row = data
        .get("binding")
        .and_then(|binding| cu_ax_row_of(binding, company))
        .filter(|parsed| parsed.id == access_id)
        .ok_or_else(bad)?;
    let event_rows = data
        .get("events")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 500)
        .ok_or_else(bad)?;
    let mut events = Vec::new();
    let mut previous = 0i64;
    for entry in event_rows {
        let parsed = cu_ax_event_of(entry).ok_or_else(bad)?;
        if parsed.version <= previous {
            return Err(bad());
        }
        previous = parsed.version;
        events.push(parsed);
    }
    let read_rows = data
        .get("reads")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut reads = Vec::new();
    for entry in read_rows {
        reads.push(cu_ax_read_of(entry).ok_or_else(bad)?);
    }
    Ok(CuAxDetail { row, events, reads })
}

fn cu_ix_row_of(row: &Value) -> Option<CuIxRow> {
    let parsed = CuIxRow {
        id: cu_dup_bounded(row, "id", 1, 200)?,
        customer_id: cu_dup_bounded(row, "customer_id", 1, 200)?,
        customer_name: cu_dup_bounded(row, "customer_name", 1, 300)?,
        customer_code: cu_dup_bounded(row, "customer_code", 0, 200)?,
        status: text_req(row, &["status"])?,
        evidence: cu_dup_bounded(row, "evidence", 3, 2000)?,
        version: num_req(row, "version")?,
        created_at: num_req(row, "created_at")?,
        updated_at: num_req(row, "updated_at")?,
        can_review: cu_dup_bool(row, "canReview")?,
        can_resubmit: cu_dup_bool(row, "canResubmit")?,
    };
    (id_like(&parsed.id)
        && id_like(&parsed.customer_id)
        && matches!(parsed.status.as_str(), "pending" | "applied" | "rejected")
        && (1..=MAX_SAFE_VERSION).contains(&parsed.version)
        && (0..=MAX_SAFE_VERSION).contains(&parsed.created_at)
        && (0..=MAX_SAFE_VERSION).contains(&parsed.updated_at)
        && !(parsed.can_review && parsed.status != "pending")
        && !(parsed.can_resubmit && parsed.status != "rejected"))
    .then_some(parsed)
}

fn cu_reviews_of(data: &Value) -> Result<CuReviews, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer review counts".into());
    let entries = data
        .get("reviews")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() == 3)
        .ok_or_else(bad)?;
    let mut counts = [0_i64; 3];
    for (index, entry) in entries.iter().enumerate() {
        let object = entry
            .as_object()
            .filter(|object| object.len() == 2)
            .ok_or_else(bad)?;
        if object.get("kind").and_then(Value::as_str)
            != Some(["identity", "duplicates", "access"][index])
        {
            return Err(bad());
        }
        counts[index] = object
            .get("count")
            .and_then(Value::as_i64)
            .filter(|count| (0..=MAX_SAFE_VERSION).contains(count))
            .ok_or_else(bad)?;
    }
    Ok(CuReviews {
        identity: counts[0],
        duplicates: counts[1],
        access: counts[2],
    })
}

fn cu_ix_view_of(data: &Value, company: Option<&str>) -> Result<CuIxView, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer identity reviews".into());
    let entries = data
        .get("rows")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 200)
        .ok_or_else(bad)?;
    let mut rows = Vec::new();
    for entry in entries {
        let held = cu_dup_bounded(entry, "company_id", 1, 200)
            .filter(|value| id_like(value))
            .ok_or_else(bad)?;
        if company.is_some_and(|want| want != held) {
            return Err(bad());
        }
        let parsed = cu_ix_row_of(entry).ok_or_else(bad)?;
        if rows.iter().any(|seen: &CuIxRow| seen.id == parsed.id) {
            return Err(bad());
        }
        rows.push(parsed);
    }
    Ok(CuIxView {
        rows,
        can_create: cu_dup_bool(data, "canCreate").ok_or_else(bad)?,
    })
}

fn cu_ix_action_status(action: &str) -> Option<&'static str> {
    match action {
        "apply" => Some("applied"),
        "reject" => Some("rejected"),
        _ => None,
    }
}

fn cu_ix_decide_receipt_of(
    data: &Value,
    id: &str,
    action: &str,
    expected_version: i64,
) -> Result<CuIxDecideReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer identity decision receipt".into());
    if !exact_keys(data, &["id", "status", "version"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    let want_status = cu_ix_action_status(action).ok_or_else(bad)?;
    let want_version = expected_version.checked_add(1).ok_or_else(bad)?;
    if rid != id
        || text_req(data, &["status"]).as_deref() != Some(want_status)
        || num_req(data, "version") != Some(want_version)
    {
        return Err(bad());
    }
    Ok(CuIxDecideReceipt {
        id: rid,
        status: want_status.to_owned(),
        version: want_version,
    })
}

fn tl_customer_ok(value: &str) -> bool {
    seg_ok(value)
        && id_like(value)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn tl_cursor_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 1000
        && !value.chars().any(char::is_control)
}

fn tl_customer_of(row: &Value, customer_id: &str) -> Option<TlCustomer> {
    if !exact_keys(row, &["id", "name", "code"]) {
        return None;
    }
    let id = svc_text(row, "id", 200)?;
    let name = svc_text(row, "name", 300)?;
    let code = svc_text(row, "code", 200)?;
    if id != customer_id || name.is_empty() || code.is_empty() {
        return None;
    }
    Some(TlCustomer { id, name, code })
}

fn href_ok(value: &str) -> bool {
    value.starts_with('/')
        && !value.starts_with("//")
        && !value.starts_with("/\\")
}

fn tl_item_of(row: &Value) -> Option<TlItem> {
    if !exact_keys(
        row,
        &[
            "id",
            "source_id",
            "source_type",
            "title",
            "status",
            "version",
            "at",
            "href",
        ],
    ) {
        return None;
    }
    let id = svc_text(row, "id", 300)?;
    let source_id = svc_text(row, "source_id", 200)?;
    let source_type = text_req(row, &["source_type"])?;
    let title = svc_text(row, "title", 500)?;
    let status = svc_text(row, "status", 200)?;
    let version = num_req(row, "version")?;
    let at = num_req(row, "at")?;
    let href = svc_text(row, "href", 500)?;
    let pair_ok = match source_type.as_str() {
        "order" => id.starts_with("order:"),
        "fulfillment" => id.starts_with("fulfillment:"),
        "return" => id.starts_with("return:"),
        "contact" => id.starts_with("contact:"),
        "followup" => id.starts_with("followup:"),
        "support" => id.starts_with("support:"),
        "field_service" => id.starts_with("service-agreement:") || id.starts_with("service-order:"),
        "legal" => id.starts_with("legal:"),
        "invoice" => id.starts_with("invoice:"),
        "crm" => id.starts_with("crm:"),
        "crm_activity" => id.starts_with("crm-activity:"),
        _ => false,
    };
    let suffix = id.split_once(':').map(|(_, suffix)| suffix).unwrap_or_default();
    if !pair_ok
        || !id_like(&id)
        || !id_like(suffix)
        || !id_like(&source_id)
        || title.is_empty()
        || status.is_empty()
        || !(1..=MAX_SAFE_VERSION).contains(&version)
        || !(0..=MAX_SAFE_VERSION).contains(&at)
        || !href_ok(&href)
    {
        return None;
    }
    Some(TlItem {
        id,
        source_id,
        source_type,
        title,
        status,
        version,
        at,
        href,
    })
}

fn tl_of(data: &Value, customer_id: &str) -> Result<CustomerTimeline, SalesError> {
    let bad = || SalesError::Unavailable("malformed customer timeline".into());
    if !exact_keys(
        data,
        &[
            "customer",
            "items",
            "hasMore",
            "nextCursor",
            "coverage",
            "limitations",
        ],
    ) {
        return Err(bad());
    }
    let customer = data
        .get("customer")
        .and_then(|row| tl_customer_of(row, customer_id))
        .ok_or_else(bad)?;
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut items = Vec::new();
    for row in rows {
        let item = tl_item_of(row).ok_or_else(bad)?;
        if items.iter().any(|seen: &TlItem| seen.id == item.id) {
            return Err(bad());
        }
        items.push(item);
    }
    let has_more = data
        .get("hasMore")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let next_cursor = match data.get("nextCursor") {
        Some(Value::Null) => None,
        Some(Value::String(cursor)) if tl_cursor_ok(cursor) => Some(cursor.clone()),
        _ => return Err(bad()),
    };
    if has_more != next_cursor.is_some() || (has_more && items.is_empty()) {
        return Err(bad());
    }
    let coverage_rows = data
        .get("coverage")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 12)
        .ok_or_else(bad)?;
    let mut coverage = Vec::new();
    for entry in coverage_rows {
        let text = entry.as_str().ok_or_else(bad)?;
        if text.is_empty()
            || text.chars().count() > 200
            || text.chars().any(char::is_control)
            || coverage.iter().any(|seen: &String| seen == text)
        {
            return Err(bad());
        }
        coverage.push(text.to_owned());
    }
    let limitations = svc_text(data, "limitations", 2000)
        .filter(|text| !text.is_empty())
        .ok_or_else(bad)?;
    Ok(CustomerTimeline {
        customer,
        items,
        has_more,
        coverage,
        limitations,
        next_cursor,
    })
}

fn ed_party_of(row: &Value, currency: &str) -> Option<EdParty> {
    if !exact_keys(row, &["id", "name", "kind", "status", "currency"]) {
        return None;
    }
    let id = svc_text(row, "id", 200)?;
    let name = svc_text(row, "name", 1024)?;
    let kind = text_req(row, &["kind"])?;
    let status = text_req(row, &["status"])?;
    let party_currency = text_req(row, &["currency"])?;
    if !id_like(&id) || kind != "customer" || status != "active" || party_currency != currency {
        return None;
    }
    Some(EdParty {
        id,
        name,
        kind,
        status,
        currency: party_currency,
    })
}

fn ed_product_of(row: &Value) -> Option<EdProduct> {
    if !exact_keys(
        row,
        &[
            "id",
            "sku",
            "name",
            "status",
            "item_type",
            "price_minor",
            "tax_bps",
        ],
    ) {
        return None;
    }
    let id = svc_text(row, "id", 200)?;
    let sku = svc_text(row, "sku", 200)?;
    let name = svc_text(row, "name", 1024)?;
    let status = text_req(row, &["status"])?;
    let item_type = text_req(row, &["item_type"])?;
    let price_minor = num_req(row, "price_minor")?;
    let tax_bps = num_req(row, "tax_bps")?;
    if !id_like(&id)
        || status != "active"
        || !matches!(item_type.as_str(), "service" | "stock")
        || price_minor < 0
        || !(0..=10_000).contains(&tax_bps)
    {
        return None;
    }
    Some(EdProduct {
        id,
        sku,
        name,
        status,
        item_type,
        price_minor,
        tax_bps,
    })
}

fn ed_warehouse_of(row: &Value) -> Option<EdWarehouse> {
    if !exact_keys(row, &["id", "name", "status"]) {
        return None;
    }
    let id = svc_text(row, "id", 200)?;
    let name = svc_text(row, "name", 1024)?;
    let status = text_req(row, &["status"])?;
    if !id_like(&id) || status != "active" {
        return None;
    }
    Some(EdWarehouse { id, name, status })
}

fn ed_price_list_of(row: &Value) -> Option<EdPriceList> {
    if !exact_keys(
        row,
        &["id", "name", "customer_id", "valid_from", "valid_until"],
    ) {
        return None;
    }
    let id = svc_text(row, "id", 200)?;
    let name = svc_text(row, "name", 1024)?;
    let customer_id = null_text(row, "customer_id")?;
    let valid_from = text_req(row, &["valid_from"])?;
    let valid_until = text_req(row, &["valid_until"])?;
    if !id_like(&id)
        || customer_id.as_deref().is_some_and(|value| !id_like(value))
        || !valid_date(&valid_from)
        || !valid_date(&valid_until)
        || valid_until < valid_from
    {
        return None;
    }
    Some(EdPriceList {
        id,
        name,
        customer_id,
        valid_from,
        valid_until,
    })
}

fn ed_price_item_of(row: &Value) -> Option<EdPriceItem> {
    if !exact_keys(
        row,
        &["price_list_id", "product_id", "price_minor", "tax_bps"],
    ) {
        return None;
    }
    let price_list_id = svc_text(row, "price_list_id", 200)?;
    let product_id = svc_text(row, "product_id", 200)?;
    let price_minor = num_req(row, "price_minor")?;
    let tax_bps = num_req(row, "tax_bps")?;
    if !id_like(&price_list_id)
        || !id_like(&product_id)
        || price_minor < 0
        || !(0..=10_000).contains(&tax_bps)
    {
        return None;
    }
    Some(EdPriceItem {
        price_list_id,
        product_id,
        price_minor,
        tax_bps,
    })
}

fn ed_rows<'a>(data: &'a Value, key: &str, cap: usize) -> Option<&'a Vec<Value>> {
    data.get(key)
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= cap)
}

fn ed_view_of(data: &Value, company: Option<&str>) -> Result<EdView, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales editor options".into());
    if !exact_keys(
        data,
        &[
            "companyId",
            "currency",
            "parties",
            "products",
            "warehouses",
            "nodes",
            "priceLists",
            "priceListItems",
        ],
    ) {
        return Err(bad());
    }
    let company_id = svc_text(data, "companyId", 200).ok_or_else(bad)?;
    if company_id.is_empty() || company.is_some_and(|held| held != company_id) {
        return Err(bad());
    }
    let currency = svc_text(data, "currency", 3).ok_or_else(bad)?;
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(bad());
    }
    let nodes = data
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if !nodes.is_empty() {
        return Err(bad());
    }
    let party_rows = ed_rows(data, "parties", 250).ok_or_else(bad)?;
    let mut parties = Vec::with_capacity(party_rows.len());
    let mut party_ids: BTreeSet<String> = BTreeSet::new();
    for row in party_rows {
        let party = ed_party_of(row, &currency).ok_or_else(bad)?;
        if !party_ids.insert(party.id.clone()) {
            return Err(bad());
        }
        parties.push(party);
    }
    let product_rows = ed_rows(data, "products", 250).ok_or_else(bad)?;
    let mut products = Vec::with_capacity(product_rows.len());
    let mut product_ids: BTreeSet<String> = BTreeSet::new();
    for row in product_rows {
        let product = ed_product_of(row).ok_or_else(bad)?;
        if !product_ids.insert(product.id.clone()) {
            return Err(bad());
        }
        products.push(product);
    }
    let warehouse_rows = ed_rows(data, "warehouses", 250).ok_or_else(bad)?;
    let mut warehouses = Vec::with_capacity(warehouse_rows.len());
    let mut warehouse_ids: BTreeSet<String> = BTreeSet::new();
    for row in warehouse_rows {
        let warehouse = ed_warehouse_of(row).ok_or_else(bad)?;
        if !warehouse_ids.insert(warehouse.id.clone()) {
            return Err(bad());
        }
        warehouses.push(warehouse);
    }
    let list_rows = ed_rows(data, "priceLists", 250).ok_or_else(bad)?;
    let mut price_lists = Vec::with_capacity(list_rows.len());
    let mut list_ids: BTreeSet<String> = BTreeSet::new();
    for row in list_rows {
        let list = ed_price_list_of(row).ok_or_else(bad)?;
        if !list_ids.insert(list.id.clone()) {
            return Err(bad());
        }
        price_lists.push(list);
    }
    let item_rows = ed_rows(data, "priceListItems", 2000).ok_or_else(bad)?;
    let mut price_items = Vec::with_capacity(item_rows.len());
    let mut item_keys: BTreeSet<(String, String)> = BTreeSet::new();
    for row in item_rows {
        let item = ed_price_item_of(row).ok_or_else(bad)?;
        if !list_ids.contains(&item.price_list_id)
            || !product_ids.contains(&item.product_id)
            || !item_keys.insert((item.price_list_id.clone(), item.product_id.clone()))
        {
            return Err(bad());
        }
        price_items.push(item);
    }
    Ok(EdView {
        currency,
        parties,
        products,
        warehouses,
        price_lists,
        price_items,
    })
}

fn fu_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | '?' | '#'))
}

fn fu_text(value: &str) -> Option<String> {
    let held = value.trim();
    if (3..=2000).contains(&held.chars().count()) {
        Some(held.to_owned())
    } else {
        None
    }
}

fn fu_item_of(row: &Value) -> Option<FuItem> {
    let id = text_req(row, &["id"])?;
    let order_id = text_req(row, &["order_id"])?;
    let owner_id = text_req(row, &["owner_id"])?;
    if !fu_id_ok(&id) || !fu_id_ok(&order_id) || !fu_id_ok(&owner_id) {
        return None;
    }
    let due_date = text_req(row, &["due_date"])?;
    if !valid_date(&due_date) {
        return None;
    }
    let status = text_req(row, &["status"])?;
    if !matches!(status.as_str(), "open" | "completed" | "cancelled") {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    let owner_eligible = match num_req(row, "owner_eligible") {
        Some(0) => false,
        Some(1) => true,
        _ => return None,
    };
    Some(FuItem {
        id,
        order_id,
        order_number: text_req(row, &["order_number"])?,
        customer_name: text_req(row, &["customer_name"])?,
        owner_id,
        owner_name: opt_text(row, "owner_name")?,
        owner_eligible,
        due_date,
        next_action: row.get("next_action")?.as_str()?.to_owned(),
        status,
        version,
    })
}

fn fu_source_of(row: &Value) -> Option<FuSource> {
    let kind = text_req(row, &["kind"])?;
    if kind != "quote" && kind != "sales" {
        return None;
    }
    Some(FuSource {
        id: text_req(row, &["id"])?,
        kind,
        number: text_req(row, &["number"])?,
        party_name: row.get("party_name")?.as_str()?.to_owned(),
        state: text_req(row, &["state"])?,
    })
}

fn fu_recipient_of(row: &Value) -> Option<FuRecipient> {
    Some(FuRecipient {
        id: text_req(row, &["id"])?,
        name: text_req(row, &["name"])?,
    })
}

fn fu_recipients_of(data: &Value) -> Option<Vec<FuRecipient>> {
    let rows = data.get("recipients")?.as_array()?;
    if rows.len() > 1000 {
        return None;
    }
    let mut out = Vec::with_capacity(rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let held = fu_recipient_of(row)?;
        if !ids.insert(held.id.clone()) {
            return None;
        }
        out.push(held);
    }
    Some(out)
}

fn fu_view_of(data: &Value, order_id: Option<&str>) -> Result<FuView, SalesError> {
    let bad = || SalesError::Unavailable("malformed follow-up workspace".into());
    let object = data.as_object().ok_or_else(bad)?;
    for key in [
        "order",
        "items",
        "recipients",
        "canCreate",
        "canManage",
        "userId",
    ] {
        if !object.contains_key(key) {
            return Err(bad());
        }
    }
    let can_create = data
        .get("canCreate")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let can_manage = data
        .get("canManage")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let user_id = text_req(data, &["userId"]).ok_or_else(bad)?;
    let order = match data.get("order") {
        Some(Value::Null) => None,
        Some(row) => Some(fu_source_of(row).ok_or_else(bad)?),
        None => return Err(bad()),
    };
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 5000)
        .ok_or_else(bad)?;
    let mut items = Vec::with_capacity(rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let item = fu_item_of(row).ok_or_else(bad)?;
        if !ids.insert(item.id.clone()) {
            return Err(bad());
        }
        items.push(item);
    }
    if let Some(want) = order_id {
        if order.as_ref().is_some_and(|source| source.id != want)
            || items.iter().any(|item| item.order_id != want)
        {
            return Err(SalesError::Unavailable(
                "follow-up workspace order mismatch".into(),
            ));
        }
    }
    Ok(FuView {
        order,
        items,
        recipients: fu_recipients_of(data).ok_or_else(bad)?,
        can_create,
        can_manage,
        user_id,
    })
}

fn fu_event_of(row: &Value) -> Option<FuEvent> {
    let action = text_req(row, &["action"])?;
    if !matches!(
        action.as_str(),
        "create" | "complete" | "cancel" | "reassign"
    ) {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    let due_date = text_req(row, &["due_date"])?;
    if !valid_date(&due_date) {
        return None;
    }
    Some(FuEvent {
        id: text_req(row, &["id"])?,
        version,
        action,
        due_date,
        reason: row.get("reason")?.as_str()?.to_owned(),
    })
}

fn fu_detail_of(data: &Value, id: &str) -> Result<FuDetail, SalesError> {
    let bad = || SalesError::Unavailable("malformed follow-up detail".into());
    let object = data.as_object().ok_or_else(bad)?;
    for key in ["row", "history", "recipients", "canComplete", "canManage"] {
        if !object.contains_key(key) {
            return Err(bad());
        }
    }
    let can_complete = data
        .get("canComplete")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let can_manage = data
        .get("canManage")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let item = fu_item_of(data.get("row").ok_or_else(bad)?).ok_or_else(bad)?;
    if item.id != id {
        return Err(SalesError::Unavailable(
            "follow-up detail id mismatch".into(),
        ));
    }
    let rows = data
        .get("history")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 5000)
        .ok_or_else(bad)?;
    let mut history = Vec::with_capacity(rows.len());
    for row in rows {
        history.push(fu_event_of(row).ok_or_else(bad)?);
    }
    Ok(FuDetail {
        item,
        history,
        recipients: fu_recipients_of(data).ok_or_else(bad)?,
        can_complete,
        can_manage,
    })
}

fn mkc_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= 200
        && !value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\' | '%'))
}

fn mkc_candidate_of(row: &Value) -> Option<MkcCandidate> {
    let status = text_req(row, &["status"])?;
    if !matches!(status.as_str(), "pending" | "handed_off" | "rejected") {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    let crm_lead_id = match row.get("crm_lead_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(_) => return None,
    };
    Some(MkcCandidate {
        id: text_req(row, &["id"])?,
        contact_name: text_req(row, &["contact_name"])?,
        contact_detail: text_req(row, &["contact_detail"])?,
        form_name: text_req(row, &["form_name"])?,
        status,
        crm_lead_id,
        version,
    })
}

fn mkc_event_of(row: &Value) -> Option<MkcEvent> {
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    Some(MkcEvent {
        id: text_req(row, &["id"])?,
        version,
        event_type: text_req(row, &["event_type"])?,
        channel: text_req(row, &["channel"])?,
        evidence: row.get("evidence")?.as_str()?.to_owned(),
    })
}

fn mkc_detail_of(data: &Value, id: &str) -> Result<MkcDetail, SalesError> {
    let bad = || SalesError::Unavailable("malformed marketing candidate detail".into());
    let object = data.as_object().ok_or_else(bad)?;
    for key in ["candidate", "history"] {
        if !object.contains_key(key) {
            return Err(bad());
        }
    }
    let candidate = mkc_candidate_of(data.get("candidate").ok_or_else(bad)?).ok_or_else(bad)?;
    if candidate.id != id {
        return Err(SalesError::Unavailable(
            "marketing candidate detail id mismatch".into(),
        ));
    }
    let rows = data
        .get("history")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 5000)
        .ok_or_else(bad)?;
    let mut history = Vec::with_capacity(rows.len());
    for row in rows {
        history.push(mkc_event_of(row).ok_or_else(bad)?);
    }
    Ok(MkcDetail { candidate, history })
}

fn fu_receipt_of(data: &Value, id: &str, status: &str, version: i64) -> Result<FuReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed follow-up receipt".into());
    if !exact_keys(data, &["id", "version", "status"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable(
            "follow-up receipt id mismatch".into(),
        ));
    }
    let found = text_req(data, &["status"]).ok_or_else(bad)?;
    if found != status {
        return Err(bad());
    }
    if num_req(data, "version") != Some(version) {
        return Err(SalesError::Unavailable(
            "follow-up receipt version mismatch".into(),
        ));
    }
    Ok(FuReceipt {
        id: rid,
        version,
        status: found,
    })
}

fn fu_create_body(input: &FuCreate) -> Result<Value, SalesError> {
    if !fu_id_ok(input.order_id.trim()) || !fu_id_ok(input.owner_id.trim()) {
        return Err(SalesError::Invalid(
            "A linked quotation or order and an owner are required.".into(),
        ));
    }
    let due_date = input.due_date.trim();
    if !valid_date(due_date) {
        return Err(SalesError::Invalid("Use a due date (YYYY-MM-DD).".into()));
    }
    let Some(next_action) = fu_text(&input.next_action) else {
        return Err(SalesError::Invalid(
            "Describe the next action (3 to 2,000 characters).".into(),
        ));
    };
    Ok(serde_json::json!({
        "orderId": input.order_id.trim(),
        "expectedVersion": 1,
        "ownerId": input.owner_id.trim(),
        "dueDate": due_date,
        "nextAction": next_action,
    }))
}

fn fu_change_body(input: &FuChange, expected_version: i64) -> Result<Value, SalesError> {
    if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
        return Err(SalesError::Invalid("expected version is required".into()));
    }
    let Some(reason) = fu_text(&input.reason) else {
        return Err(SalesError::Invalid(
            "Add a reason of 3 to 2,000 characters.".into(),
        ));
    };
    let mut body = serde_json::json!({
        "action": input.action.as_str(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    match input.action {
        FuAct::Reassign => {
            let owner_id = input.owner_id.as_deref().map(str::trim).unwrap_or("");
            let due_date = input.due_date.as_deref().map(str::trim).unwrap_or("");
            if !fu_id_ok(owner_id) || !valid_date(due_date) {
                return Err(SalesError::Invalid(
                    "Reassigning needs a new owner and due date (YYYY-MM-DD).".into(),
                ));
            }
            body["ownerId"] = serde_json::json!(owner_id);
            body["dueDate"] = serde_json::json!(due_date);
        }
        _ => {
            if input.owner_id.is_some() || input.due_date.is_some() {
                return Err(SalesError::Invalid(
                    "Only reassigning changes the owner and due date.".into(),
                ));
            }
        }
    }
    Ok(body)
}

fn nt_plain(row: &Value, key: &str, limit: usize) -> Option<String> {
    let text = row.get(key).and_then(Value::as_str)?;
    if text.chars().count() > limit
        || text
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return None;
    }
    Some(text.to_owned())
}

fn nt_required_text(row: &Value, key: &str, limit: usize) -> Option<String> {
    let text = nt_plain(row, key, limit)?;
    if text.trim().is_empty() {
        return None;
    }
    Some(text)
}

fn nt_customer_of(row: &Value) -> Option<NtCustomer> {
    if !exact_keys(row, &["id", "name", "code", "version"]) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    if !id_like(&id) {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    Some(NtCustomer {
        id,
        name: nt_required_text(row, "name", 1024)?,
        code: nt_plain(row, "code", 200)?,
        version,
    })
}

fn nt_order_of(row: &Value, order_id: &str, customer_id: &str) -> Option<NtOrder> {
    if !exact_keys(row, &["id", "party_id", "party_name", "number", "version"]) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    if id != order_id {
        return None;
    }
    let party_id = text_req(row, &["party_id"])?;
    if party_id != customer_id || !id_like(&party_id) {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    Some(NtOrder {
        id,
        party_id,
        party_name: nt_required_text(row, "party_name", 1024)?,
        number: nt_required_text(row, "number", 200)?,
        version,
    })
}

fn nt_note_of(
    row: &Value,
    order_id: &str,
    customer_id: &str,
    company: Option<&str>,
) -> Option<NtNote> {
    if !exact_keys(
        row,
        &[
            "id",
            "company_id",
            "customer_id",
            "order_id",
            "channel",
            "occurred_at",
            "body",
            "status",
            "version",
            "created_by",
            "created_at",
            "updated_at",
            "canChange",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let company_id = text_req(row, &["company_id"])?;
    let note_customer = text_req(row, &["customer_id"])?;
    if !id_like(&id) || !id_like(&company_id) || note_customer != customer_id {
        return None;
    }
    if company.is_some_and(|held| held != company_id) {
        return None;
    }
    let note_order = match row.get("order_id") {
        Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return None,
    };
    if note_order.as_deref() != Some(order_id) {
        return None;
    }
    let channel = text_req(row, &["channel"])?;
    if !NT_CHANNELS.contains(&channel.as_str()) {
        return None;
    }
    let occurred_at = num_req(row, "occurred_at")?;
    if !(0..=MAX_SAFE_VERSION).contains(&occurred_at) {
        return None;
    }
    let body = nt_required_text(row, "body", 4000)?;
    let status = text_req(row, &["status"])?;
    if !matches!(status.as_str(), "active" | "archived") {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    let created_by = text_req(row, &["created_by"])?;
    if !id_like(&created_by) {
        return None;
    }
    let created_at = num_req(row, "created_at")?;
    let updated_at = num_req(row, "updated_at")?;
    if created_at < 0 || updated_at < 0 {
        return None;
    }
    let can_change = row
        .get("canChange")
        .and_then(Value::as_bool)
        .filter(|held| !*held || status == "active")?;
    Some(NtNote {
        id,
        company_id,
        customer_id: note_customer,
        order_id: note_order,
        channel,
        occurred_at,
        body,
        status,
        version,
        created_by,
        created_at,
        updated_at,
        can_change,
    })
}

fn nt_history_of(row: &Value, note_ids: &BTreeSet<String>) -> Option<NtHistory> {
    if !exact_keys(
        row,
        &[
            "id",
            "note_id",
            "version",
            "action",
            "body",
            "reason",
            "actor_id",
            "created_at",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let note_id = text_req(row, &["note_id"])?;
    if !id_like(&id) || !note_ids.contains(&note_id) {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    let action = text_req(row, &["action"])?;
    if !matches!(action.as_str(), "create" | "correct" | "archive") {
        return None;
    }
    let actor_id = text_req(row, &["actor_id"])?;
    if !id_like(&actor_id) {
        return None;
    }
    let created_at = num_req(row, "created_at")?;
    if created_at < 0 {
        return None;
    }
    Some(NtHistory {
        id,
        note_id,
        version,
        action,
        body: nt_plain(row, "body", 4000)?,
        reason: nt_plain(row, "reason", 4000)?,
        actor_id,
        created_at,
    })
}

fn notes_view_of(
    data: &Value,
    order_id: &str,
    company: Option<&str>,
) -> Result<NotesView, SalesError> {
    let bad = || SalesError::Unavailable("malformed document notes".into());
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() > 5
        || !["customer", "order", "notes", "history", "canCreate"]
            .iter()
            .all(|key| object.contains_key(*key))
    {
        return Err(bad());
    }
    let can_create = data
        .get("canCreate")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let customer = nt_customer_of(data.get("customer").ok_or_else(bad)?).ok_or_else(bad)?;
    let order =
        nt_order_of(data.get("order").ok_or_else(bad)?, order_id, &customer.id).ok_or_else(bad)?;
    let rows = data
        .get("notes")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 5000)
        .ok_or_else(bad)?;
    let mut notes = Vec::with_capacity(rows.len());
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let note = nt_note_of(row, order_id, &customer.id, company).ok_or_else(bad)?;
        if !ids.insert(note.id.clone()) {
            return Err(bad());
        }
        notes.push(note);
    }
    let rows = data
        .get("history")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let mut history = Vec::with_capacity(rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let event = nt_history_of(row, &ids).ok_or_else(bad)?;
        if !seen.insert(event.id.clone()) {
            return Err(bad());
        }
        history.push(event);
    }
    Ok(NotesView {
        customer,
        order,
        notes,
        history,
        can_create,
    })
}

fn nt_receipt_of(
    data: &Value,
    id: &str,
    status: &str,
    version: i64,
) -> Result<NtReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed contact note receipt".into());
    if !exact_keys(data, &["id", "version", "status"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable(
            "contact note receipt id mismatch".into(),
        ));
    }
    let found = text_req(data, &["status"]).ok_or_else(bad)?;
    if found != status {
        return Err(bad());
    }
    let held = num_req(data, "version").ok_or_else(bad)?;
    if held != version {
        return Err(SalesError::Unavailable(
            "contact note receipt version mismatch".into(),
        ));
    }
    Ok(NtReceipt {
        id: rid,
        version: held,
        status: found,
    })
}

fn nt_body_text(value: &str, message: &str) -> Result<String, SalesError> {
    let held = value.trim();
    if !(3..=4000).contains(&held.chars().count()) || held.chars().any(char::is_control) {
        return Err(SalesError::Invalid(message.to_owned()));
    }
    Ok(held.to_owned())
}

fn nt_version_ok(version: i64) -> bool {
    (1..=MAX_SAFE_VERSION).contains(&version)
}

fn nt_create_body(input: &NtCreate) -> Result<Value, SalesError> {
    let order_id = input.order_id.trim();
    if !id_like(order_id) {
        return Err(SalesError::Invalid(
            "A linked quotation or order is required.".into(),
        ));
    }
    if !nt_version_ok(input.expected_version) {
        return Err(SalesError::Invalid("expected version is required".into()));
    }
    let channel = input.channel.trim();
    if !NT_CHANNELS.contains(&channel) {
        return Err(SalesError::Invalid(
            "Choose an available contact channel.".into(),
        ));
    }
    if !(0..=MAX_SAFE_VERSION).contains(&input.occurred_at) {
        return Err(SalesError::Invalid(
            "Record a contact that already happened.".into(),
        ));
    }
    let body = nt_body_text(
        &input.body,
        "Record a contact summary between 3 and 4000 characters.",
    )?;
    Ok(serde_json::json!({
        "orderId": order_id,
        "expectedVersion": input.expected_version,
        "channel": channel,
        "occurredAt": input.occurred_at,
        "body": body,
    }))
}

fn nt_change_body(input: &NtChange) -> Result<Value, SalesError> {
    let id = input.id.trim();
    if !id_like(id) {
        return Err(SalesError::Invalid(
            "Choose an available contact note.".into(),
        ));
    }
    if !nt_version_ok(input.expected_version) {
        return Err(SalesError::Invalid("expected version is required".into()));
    }
    let body = nt_body_text(
        &input.body,
        "Record a summary and reason between 3 and 4000 characters.",
    )?;
    let reason = nt_body_text(
        &input.reason,
        "Record a summary and reason between 3 and 4000 characters.",
    )?;
    Ok(serde_json::json!({
        "id": id,
        "expectedVersion": input.expected_version,
        "action": input.action.as_str(),
        "body": body,
        "reason": reason,
    }))
}

fn rep_text(row: &Value, key: &str, limit: usize, empty_ok: bool) -> Option<String> {
    let text = row.get(key)?.as_str()?;
    if text.chars().count() > limit
        || text.chars().any(char::is_control)
        || (!empty_ok && text.is_empty())
    {
        return None;
    }
    Some(text.to_owned())
}

fn rep_access_of(row: &Value) -> Option<RepAccess> {
    if !exact_keys(
        row,
        &[
            "crm",
            "marketing",
            "hotel",
            "salesRevenue",
            "hotelRevenue",
            "costs",
            "revision",
        ],
    ) {
        return None;
    }
    Some(RepAccess {
        crm: row.get("crm")?.as_bool()?,
        marketing: row.get("marketing")?.as_bool()?,
        hotel: row.get("hotel")?.as_bool()?,
        sales_revenue: row.get("salesRevenue")?.as_bool()?,
        hotel_revenue: row.get("hotelRevenue")?.as_bool()?,
        costs: row.get("costs")?.as_bool()?,
        revision: rep_text(row, "revision", 512, true)?,
    })
}

fn rep_ids_of(row: &Value, key: &str, cap: usize) -> Option<Vec<String>> {
    let rows = row.get(key)?.as_array()?;
    if rows.len() > cap {
        return None;
    }
    let mut out = Vec::with_capacity(rows.len());
    for item in rows {
        let text = item.as_str()?;
        if text.is_empty() || text.chars().count() > 200 || text.chars().any(char::is_control) {
            return None;
        }
        out.push(text.to_owned());
    }
    Some(out)
}

fn rep_value_of(row: &Value, unit: &str) -> Option<RepValue> {
    match row.get("value")? {
        Value::Null => Some(RepValue::None),
        Value::Number(number) => number.as_i64().map(RepValue::Int).or_else(|| {
            (unit == "ratio" || unit == "percent")
                .then(|| number.as_f64().filter(|value| value.is_finite()))
                .flatten()
                .map(RepValue::Float)
        }),
        _ => None,
    }
}

fn rep_metric_of(row: &Value, from: &str, to: &str) -> Option<RepMetric> {
    if !exact_keys(
        row,
        &[
            "id",
            "unit",
            "formula",
            "source",
            "from",
            "to",
            "timezone",
            "label",
            "value",
            "drilldown",
        ],
    ) || rep_text(row, "from", 10, false).as_deref() != Some(from)
        || rep_text(row, "to", 10, false).as_deref() != Some(to)
        || rep_text(row, "timezone", 32, false).as_deref() != Some("Asia/Bangkok")
    {
        return None;
    }
    let unit = rep_text(row, "unit", 64, false)?;
    Some(RepMetric {
        id: rep_text(row, "id", 200, false)?,
        label: rep_text(row, "label", 512, false)?,
        value: rep_value_of(row, &unit)?,
        unit,
        formula: rep_text(row, "formula", 2000, false)?,
        source: rep_text(row, "source", 512, false)?,
        drilldown: rep_ids_of(row, "drilldown", 10_000)?,
    })
}

fn rep_def_of(row: &Value, from: &str, to: &str) -> Option<RepDef> {
    if !exact_keys(
        row,
        &["id", "unit", "formula", "source", "from", "to", "timezone"],
    ) || rep_text(row, "from", 10, false).as_deref() != Some(from)
        || rep_text(row, "to", 10, false).as_deref() != Some(to)
        || rep_text(row, "timezone", 32, false).as_deref() != Some("Asia/Bangkok")
    {
        return None;
    }
    Some(RepDef {
        id: rep_text(row, "id", 200, false)?,
        unit: rep_text(row, "unit", 64, false)?,
        formula: rep_text(row, "formula", 2000, false)?,
        source: rep_text(row, "source", 512, false)?,
    })
}

fn rep_break_of(row: &Value, name_key: &str) -> Option<RepBreak> {
    let keys: [&str; 3] = [name_key, "count", "leadIds"];
    if !exact_keys(row, &keys) {
        return None;
    }
    let count = num_req(row, "count")?;
    if count < 0 {
        return None;
    }
    Some(RepBreak {
        name: rep_text(row, name_key, 512, false)?,
        count,
        lead_ids: rep_ids_of(row, "leadIds", 10_000)?,
    })
}

fn rep_outcome_of(row: &Value) -> Option<RepOutcome> {
    if !exact_keys(
        row,
        &[
            "leadId",
            "source",
            "sourceId",
            "currentSourceState",
            "sourceAvailable",
        ],
    ) {
        return None;
    }
    Some(RepOutcome {
        lead_id: rep_text(row, "leadId", 200, false)?,
        source: rep_text(row, "source", 200, true)?,
        source_id: rep_text(row, "sourceId", 200, true)?,
        state: rep_text(row, "currentSourceState", 512, true)?,
        available: row.get("sourceAvailable")?.as_bool()?,
    })
}

fn rep_option_of(row: &Value) -> Option<RepOption> {
    if !exact_keys(row, &["id", "name"]) {
        return None;
    }
    Some(RepOption {
        id: rep_text(row, "id", 200, false)?,
        name: rep_text(row, "name", 512, true)?,
    })
}

fn rep_options_of(row: &Value, key: &str) -> Option<Vec<RepOption>> {
    let rows = row.get(key)?.as_array()?;
    if rows.len() > 5000 {
        return None;
    }
    let mut out = Vec::with_capacity(rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for item in rows {
        let option = rep_option_of(item)?;
        if !seen.insert(option.id.clone()) {
            return None;
        }
        out.push(option);
    }
    Some(out)
}

fn rep_view_of(root: &Value, filters: &RepFilters) -> Result<RepView, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales report".into());
    let object = root.as_object().ok_or_else(bad)?;
    if object.len() > 3
        || !object.contains_key("data")
        || !object.contains_key("options")
        || object
            .keys()
            .any(|key| !matches!(key.as_str(), "data" | "options" | "context"))
        || object
            .get("context")
            .is_some_and(|context| !context.is_object())
    {
        return Err(bad());
    }
    let data = root.get("data").ok_or_else(bad)?;
    if !exact_keys(
        data,
        &[
            "filters",
            "access",
            "metrics",
            "definitions",
            "transitions",
            "lossReasons",
            "outcomes",
        ],
    ) {
        return Err(bad());
    }
    let echo = data.get("filters").ok_or_else(bad)?;
    let filter_object = echo.as_object().ok_or_else(bad)?;
    if filter_object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "from" | "to" | "branchId" | "propertyId" | "campaignId" | "ownerId"
        )
    }) || !filter_object.contains_key("from")
        || !filter_object.contains_key("to")
    {
        return Err(bad());
    }
    let from = rep_text(echo, "from", 10, false).ok_or_else(bad)?;
    let to = rep_text(echo, "to", 10, false).ok_or_else(bad)?;
    if !valid_date(&from) || !valid_date(&to) {
        return Err(bad());
    }
    let echo_id = |key: &str| -> Result<Option<String>, SalesError> {
        if !filter_object.contains_key(key) {
            return Ok(None);
        }
        rep_text(echo, key, 200, false).map(Some).ok_or_else(bad)
    };
    let branch_id = echo_id("branchId")?;
    let property_id = echo_id("propertyId")?;
    let campaign_id = echo_id("campaignId")?;
    let owner_id = echo_id("ownerId")?;
    let stale = || SalesError::Unavailable("sales report filter mismatch".into());
    if rep_date(&filters.from)
        .map_err(|_| bad())?
        .is_some_and(|held| held != from)
        || rep_date(&filters.to)
            .map_err(|_| bad())?
            .is_some_and(|held| held != to)
    {
        return Err(stale());
    }
    for (want, got) in [
        (rep_filter_id(&filters.branch_id).map_err(|_| bad())?, &branch_id),
        (
            rep_filter_id(&filters.property_id).map_err(|_| bad())?,
            &property_id,
        ),
        (
            rep_filter_id(&filters.campaign_id).map_err(|_| bad())?,
            &campaign_id,
        ),
        (rep_filter_id(&filters.owner_id).map_err(|_| bad())?, &owner_id),
    ] {
        if want != got.as_deref() {
            return Err(stale());
        }
    }
    let access = rep_access_of(data.get("access").ok_or_else(bad)?).ok_or_else(bad)?;
    let metric_rows = data
        .get("metrics")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut metrics = Vec::with_capacity(metric_rows.len());
    let mut metric_ids: BTreeSet<String> = BTreeSet::new();
    for row in metric_rows {
        let metric = rep_metric_of(row, &from, &to).ok_or_else(bad)?;
        if !metric_ids.insert(metric.id.clone()) {
            return Err(bad());
        }
        metrics.push(metric);
    }
    let def_rows = data
        .get("definitions")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut definitions = Vec::with_capacity(def_rows.len());
    let mut def_ids: BTreeSet<String> = BTreeSet::new();
    for row in def_rows {
        let def = rep_def_of(row, &from, &to).ok_or_else(bad)?;
        if !def_ids.insert(def.id.clone()) {
            return Err(bad());
        }
        definitions.push(def);
    }
    let break_rows = |key: &str, name_key: &str| -> Result<Vec<RepBreak>, SalesError> {
        let rows = data
            .get(key)
            .and_then(Value::as_array)
            .filter(|rows| rows.len() <= 1000)
            .ok_or_else(bad)?;
        let mut out = Vec::with_capacity(rows.len());
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for row in rows {
            let item = rep_break_of(row, name_key).ok_or_else(bad)?;
            if !seen.insert(item.name.clone()) {
                return Err(bad());
            }
            out.push(item);
        }
        Ok(out)
    };
    let transitions = break_rows("transitions", "action")?;
    let loss_reasons = break_rows("lossReasons", "reason")?;
    let outcome_rows = data
        .get("outcomes")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let mut outcomes = Vec::with_capacity(outcome_rows.len());
    for row in outcome_rows {
        outcomes.push(rep_outcome_of(row).ok_or_else(bad)?);
    }
    let options = root.get("options").ok_or_else(bad)?;
    if !exact_keys(
        options,
        &["branches", "properties", "campaigns", "owners", "access"],
    ) {
        return Err(bad());
    }
    let options_access = rep_access_of(options.get("access").ok_or_else(bad)?).ok_or_else(bad)?;
    if options_access != access {
        return Err(bad());
    }
    Ok(RepView {
        from,
        to,
        branch_id,
        property_id,
        campaign_id,
        owner_id,
        access,
        metrics,
        definitions,
        transitions,
        loss_reasons,
        outcomes,
        branches: rep_options_of(options, "branches").ok_or_else(bad)?,
        properties: rep_options_of(options, "properties").ok_or_else(bad)?,
        campaigns: rep_options_of(options, "campaigns").ok_or_else(bad)?,
        owners: rep_options_of(options, "owners").ok_or_else(bad)?,
    })
}

fn rep_date(value: &Option<String>) -> Result<Option<&str>, SalesError> {
    match value {
        None => Ok(None),
        Some(text) => {
            let held = text.trim();
            if held.is_empty() {
                Ok(None)
            } else if valid_date(held) {
                Ok(Some(held))
            } else {
                Err(SalesError::Invalid(
                    "Review the report filters and use valid ISO dates.".into(),
                ))
            }
        }
    }
}

fn rep_filter_id(value: &Option<String>) -> Result<Option<&str>, SalesError> {
    match value {
        None => Ok(None),
        Some(text) => {
            let held = text.trim();
            if held.is_empty() {
                Ok(None)
            } else if held.chars().count() > 200 || held.chars().any(char::is_control) {
                Err(SalesError::Invalid(
                    "Review the report filters and use valid ISO dates.".into(),
                ))
            } else {
                Ok(Some(held))
            }
        }
    }
}

fn rep_suffix(filters: &RepFilters) -> Result<String, SalesError> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(value) = rep_date(&filters.from)? {
        parts.push(format!("from={}", escape(value)));
    }
    if let Some(value) = rep_date(&filters.to)? {
        parts.push(format!("to={}", escape(value)));
    }
    if let Some(value) = rep_filter_id(&filters.branch_id)? {
        parts.push(format!("branchId={}", escape(value)));
    }
    if let Some(value) = rep_filter_id(&filters.property_id)? {
        parts.push(format!("propertyId={}", escape(value)));
    }
    if let Some(value) = rep_filter_id(&filters.campaign_id)? {
        parts.push(format!("campaignId={}", escape(value)));
    }
    if let Some(value) = rep_filter_id(&filters.owner_id)? {
        parts.push(format!("ownerId={}", escape(value)));
    }
    let query = parts.join("&");
    if query.chars().count() > 4096 {
        return Err(SalesError::Invalid(
            "Review the report filters and use valid ISO dates.".into(),
        ));
    }
    if query.is_empty() {
        Ok("/reports/sales-crm".to_owned())
    } else {
        Ok(format!("/reports/sales-crm?{query}"))
    }
}

const TD_KINDS: [&str; 4] = ["all", "crm", "followups", "documents"];

const TD_TYPES: [&str; 4] = ["crm_lead", "crm_activity", "customer_followup", "order"];

fn td_bounded(value: &str, max: usize) -> bool {
    !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn td_opt_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) if td_bounded(text, 500) => Some(Some(text.clone())),
        _ => None,
    }
}

fn td_item_of(row: &Value) -> Option<TdItem> {
    let id = text_req(row, &["id"])?;
    if !fu_id_ok(&id) {
        return None;
    }
    let kind = text_req(row, &["type"])?;
    if !TD_TYPES.contains(&kind.as_str()) {
        return None;
    }
    let title = text_req(row, &["title"])?;
    if !td_bounded(&title, 500) {
        return None;
    }
    let detail = text_req(row, &["detail"])?;
    if !td_bounded(&detail, 2000) {
        return None;
    }
    let href = text_req(row, &["href"])?;
    if !href_ok(&href) || !td_bounded(&href, 500) {
        return None;
    }
    let status = text_req(row, &["status"])?;
    if !td_bounded(&status, 100) {
        return None;
    }
    let queue = text_req(row, &["queue"])?;
    if !matches!(queue.as_str(), "todo" | "waiting" | "completed") {
        return None;
    }
    let updated_at = num_req(row, "updatedAt")?;
    if updated_at < 0 {
        return None;
    }
    let due_at = match row.get("dueAt") {
        None | Some(Value::Null) => None,
        Some(Value::Number(_)) => Some(num_req(row, "dueAt")?),
        _ => return None,
    };
    if due_at.is_some_and(|due| due < 0) {
        return None;
    }
    let mut relationships = Vec::new();
    match row.get("relationships") {
        None => {}
        Some(Value::Array(raw)) => {
            if raw.len() > 8 {
                return None;
            }
            for entry in raw {
                let held = entry.as_str()?;
                if !matches!(held, "requested" | "assigned" | "approval" | "team") {
                    return None;
                }
                relationships.push(held.to_owned());
            }
        }
        Some(_) => return None,
    }
    Some(TdItem {
        id,
        kind,
        title,
        detail,
        href,
        status,
        queue,
        responsible_queue: td_opt_text(row, "responsibleQueue")?,
        next_action: td_opt_text(row, "nextAction")?,
        due_at,
        blocker: td_opt_text(row, "blocker")?,
        updated_at,
        relationships,
    })
}

fn td_view_of(data: &Value) -> Result<TdView, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales today".into());
    let object = data.as_object().ok_or_else(bad)?;
    for key in [
        "items",
        "unavailable",
        "observedAt",
        "canCreateFollowup",
        "canReadCrm",
        "canReadDocuments",
    ] {
        if !object.contains_key(key) {
            return Err(bad());
        }
    }
    let observed_at = num_req(data, "observedAt")
        .filter(|value| *value >= 0)
        .ok_or_else(bad)?;
    let can_create_followup = data
        .get("canCreateFollowup")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let can_read_crm = data
        .get("canReadCrm")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let can_read_documents = data
        .get("canReadDocuments")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let labels = data
        .get("unavailable")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut unavailable = Vec::with_capacity(labels.len());
    for label in labels {
        let text = label.as_str().ok_or_else(bad)?;
        if !td_bounded(text, 200) {
            return Err(bad());
        }
        unavailable.push(text.to_owned());
    }
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 5000)
        .ok_or_else(bad)?;
    let mut items = Vec::with_capacity(rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let item = td_item_of(row).ok_or_else(bad)?;
        if !seen.insert(format!("{}:{}", item.kind, item.id)) {
            return Err(bad());
        }
        items.push(item);
    }
    Ok(TdView {
        items,
        unavailable,
        observed_at,
        can_create_followup,
        can_read_crm,
        can_read_documents,
    })
}

fn td_suffix(filters: &TdFilters) -> Result<String, SalesError> {
    let invalid = || SalesError::Invalid("Choose an available task filter.".into());
    let kind = filters.kind.trim();
    if !TD_KINDS.contains(&kind) {
        return Err(invalid());
    }
    let owner = filters.owner.trim();
    if !matches!(owner, "mine" | "team") {
        return Err(invalid());
    }
    let status = filters.status.trim();
    if !matches!(status, "open" | "all") {
        return Err(invalid());
    }
    let search = filters.search.trim();
    if search.chars().count() > 200 || search.chars().any(char::is_control) {
        return Err(invalid());
    }
    let mut suffix = format!(
        "/sales/today?kind={}&owner={}&status={}",
        escape(kind),
        escape(owner),
        escape(status)
    );
    if !search.is_empty() {
        suffix.push_str(&format!("&q={}", escape(search)));
    }
    if let Some(order_id) = &filters.order_id {
        let held = order_id.trim();
        if !fu_id_ok(held) {
            return Err(SalesError::Invalid(
                "linked quotation or order is invalid".into(),
            ));
        }
        suffix.push_str(&format!("&orderId={}", escape(held)));
    }
    Ok(suffix)
}

fn pl_id_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn pl_text_ok(value: &str, max: usize, empty_ok: bool) -> bool {
    (empty_ok || !value.is_empty())
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

fn pl_opt_id(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) if pl_id_ok(text) => Some(Some(text.clone())),
        _ => None,
    }
}

fn pl_opt_name(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) if pl_text_ok(text, 300, true) => Some(Some(text.clone())),
        _ => None,
    }
}

fn pl_currency_ok(value: &str) -> bool {
    value.chars().count() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn pl_amount(value: &str) -> Option<i64> {
    if value.is_empty() || value.chars().count() > 20 {
        return None;
    }
    if value != "0" && value.starts_with('0') {
        return None;
    }
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse::<i64>().ok()
}

fn pl_row_of(
    row: &Value,
    search: &str,
    stage: Option<&str>,
    company: Option<&str>,
    branch: Option<&str>,
    department: Option<&str>,
) -> Option<PlRow> {
    if !exact_keys(
        row,
        &[
            "id",
            "company_id",
            "branch_id",
            "department_id",
            "title",
            "contact_name",
            "status",
            "stage",
            "opportunity_id",
            "expected_minor",
            "currency",
            "close_date",
            "due_date",
            "owner_id",
            "owner_name",
            "customer_id",
            "customer_name",
            "version",
            "opportunity_version",
            "updated_at",
        ],
    ) {
        return None;
    }
    let id = text_req(row, &["id"])?;
    let company_id = text_req(row, &["company_id"])?;
    let branch_id = text_req(row, &["branch_id"])?;
    if !pl_id_ok(&id) || !pl_id_ok(&company_id) || !pl_id_ok(&branch_id) {
        return None;
    }
    let department_id = pl_opt_id(row, "department_id")?;
    let title = text_req(row, &["title"])?;
    if !pl_text_ok(&title, 160, false) {
        return None;
    }
    let contact_name = text_req(row, &["contact_name"])?;
    if !pl_text_ok(&contact_name, 300, false) {
        return None;
    }
    let status = text_req(row, &["status"])?;
    if !matches!(status.as_str(), "open" | "qualified" | "disqualified") {
        return None;
    }
    let due_date = text_req(row, &["due_date"])?;
    if !valid_date(&due_date) {
        return None;
    }
    let owner_id = text_req(row, &["owner_id"])?;
    if !pl_id_ok(&owner_id) {
        return None;
    }
    let owner_name = pl_opt_name(row, "owner_name")?;
    let customer_name = pl_opt_name(row, "customer_name")?;
    let version = num_req(row, "version").filter(|value| (1..=MAX_SAFE_VERSION).contains(value))?;
    let updated_at = num_req(row, "updated_at").filter(|value| *value >= 0)?;
    let stage_text = match row.get("stage") {
        Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        _ => return None,
    };
    let opportunity_id = pl_opt_id(row, "opportunity_id")?;
    let customer_id = pl_opt_id(row, "customer_id")?;
    let currency = match row.get("currency") {
        Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        _ => return None,
    };
    let close_date = match row.get("close_date") {
        Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        _ => return None,
    };
    let expected_minor = match row.get("expected_minor") {
        Some(Value::Null) => None,
        Some(Value::Number(_)) => Some(num_req(row, "expected_minor")?),
        _ => return None,
    };
    let opportunity_version = match row.get("opportunity_version") {
        Some(Value::Null) => None,
        Some(Value::Number(_)) => Some(num_req(row, "opportunity_version")?),
        _ => return None,
    };
    if opportunity_id.is_none() {
        if stage_text.is_some()
            || expected_minor.is_some()
            || currency.is_some()
            || close_date.is_some()
            || customer_id.is_some()
            || customer_name.is_some()
            || opportunity_version.is_some()
            || status == "qualified"
        {
            return None;
        }
    } else {
        let stage_ok = stage_text.as_deref().is_some_and(|held| {
            matches!(
                held,
                "discovery" | "proposal" | "negotiation" | "won" | "lost"
            )
        });
        let close_ok = close_date.as_deref().is_some_and(valid_date);
        if !stage_ok
            || customer_id.is_none()
            || !currency.as_deref().is_some_and(pl_currency_ok)
            || !close_ok
            || !expected_minor.is_some_and(|value| value >= 0)
            || !opportunity_version.is_some_and(|value| (1..=MAX_SAFE_VERSION).contains(&value))
            || status != "qualified"
        {
            return None;
        }
    }
    if company.is_some_and(|held| held != company_id) {
        return None;
    }
    if branch.is_some_and(|held| held != branch_id) {
        return None;
    }
    if department.is_some_and(|held| department_id.as_deref() != Some(held)) {
        return None;
    }
    if !search.is_empty() {
        let needle = search.to_lowercase();
        if !title.to_lowercase().contains(&needle) && !contact_name.to_lowercase().contains(&needle)
        {
            return None;
        }
    }
    if let Some(want) = stage {
        let held = stage_text.as_deref().unwrap_or(status.as_str());
        if held != want {
            return None;
        }
    }
    Some(PlRow {
        id,
        company_id,
        branch_id,
        department_id,
        title,
        contact_name,
        status,
        stage: stage_text,
        opportunity_id,
        expected_minor,
        currency,
        close_date,
        due_date,
        owner_id,
        owner_name,
        customer_id,
        customer_name,
        version,
        opportunity_version,
        updated_at,
    })
}

fn pl_forecast_of(data: &Value) -> Option<Vec<PlForecast>> {
    let object = data.get("forecast")?.as_object()?;
    if object.len() > 32 {
        return None;
    }
    let mut out = Vec::with_capacity(object.len());
    for (currency, total) in object {
        if !pl_currency_ok(currency) {
            return None;
        }
        if !exact_keys(total, &["unweightedMinor", "weightedMinor", "wonMinor"]) {
            return None;
        }
        out.push(PlForecast {
            currency: currency.clone(),
            unweighted_minor: pl_amount(total.get("unweightedMinor")?.as_str()?)?,
            weighted_minor: pl_amount(total.get("weightedMinor")?.as_str()?)?,
            won_minor: pl_amount(total.get("wonMinor")?.as_str()?)?,
        });
    }
    out.sort_by(|first, second| first.currency.cmp(&second.currency));
    Some(out)
}

fn pl_purchase_of(data: &Value) -> Option<Option<PlPurchase>> {
    match data.get("purchase") {
        Some(Value::Null) => Some(None),
        Some(row) => {
            if !exact_keys(row, &["newWork", "settleExisting", "history", "revision"]) {
                return None;
            }
            let revision = text_req(row, &["revision"])?;
            if !pl_text_ok(&revision, 200, false) {
                return None;
            }
            Some(Some(PlPurchase {
                new_work: row.get("newWork")?.as_bool()?,
                settle_existing: row.get("settleExisting")?.as_bool()?,
                history: row.get("history")?.as_bool()?,
                revision,
            }))
        }
        None => None,
    }
}

fn pl_view_of(
    data: &Value,
    filters: &PlFilters,
    company: Option<&str>,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<PlView, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales pipeline".into());
    if !exact_keys(
        data,
        &[
            "items",
            "forecast",
            "canCreate",
            "purchase",
            "nextCursor",
            "hasMore",
        ],
    ) {
        return Err(bad());
    }
    let can_create = data
        .get("canCreate")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let has_more = data
        .get("hasMore")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let next_cursor = match data.get("nextCursor") {
        Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() && text.chars().count() <= 4096 => {
            Some(text.clone())
        }
        _ => return Err(bad()),
    };
    if has_more != next_cursor.is_some() {
        return Err(bad());
    }
    let forecast = pl_forecast_of(data).ok_or_else(bad)?;
    let purchase = pl_purchase_of(data).ok_or_else(bad)?;
    let search = filters.search.trim();
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 30)
        .ok_or_else(bad)?;
    let mut items = Vec::with_capacity(rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut previous: Option<(i64, String)> = None;
    let stage = filters
        .stage
        .as_deref()
        .map(str::trim)
        .filter(|held| !held.is_empty());
    for row in rows {
        let item = pl_row_of(row, search, stage, company, branch, department).ok_or_else(bad)?;
        if !seen.insert(item.id.clone()) {
            return Err(bad());
        }
        let current = (item.updated_at, item.id.clone());
        if previous.as_ref().is_some_and(|held| current >= *held) {
            return Err(bad());
        }
        previous = Some(current);
        items.push(item);
    }
    Ok(PlView {
        items,
        forecast,
        can_create,
        purchase,
        next_cursor,
        has_more,
    })
}

pub const PL_LOSS_REASONS: [&str; 6] = [
    "price",
    "availability",
    "competitor",
    "timing",
    "no_response",
    "other",
];

fn pl_bounded_text(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.trim().chars().count())
}

fn pl_expected_value_ok(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 15 {
        return false;
    }
    let mut seen_dot = false;
    let mut int_digits = 0usize;
    let mut frac_digits = 0usize;
    for byte in value.bytes() {
        if byte == b'.' {
            if seen_dot {
                return false;
            }
            seen_dot = true;
        } else if byte.is_ascii_digit() {
            if seen_dot {
                frac_digits += 1;
                if frac_digits > 2 {
                    return false;
                }
            } else {
                int_digits += 1;
                if int_digits > 12 {
                    return false;
                }
            }
        } else {
            return false;
        }
    }
    int_digits >= 1 && (!seen_dot || frac_digits >= 1)
}

fn pl_lead_body(input: &PlLeadIn) -> Result<Value, SalesError> {
    let bad = |message: &str| SalesError::Invalid(message.to_owned());
    if !pl_id_ok(&input.branch_id) {
        return Err(bad("lead branch is required"));
    }
    if !pl_bounded_text(&input.title, 3, 160) {
        return Err(bad("lead title must be 3 to 160 characters"));
    }
    if !pl_bounded_text(&input.contact_name, 2, 160) {
        return Err(bad("lead contact name must be 2 to 160 characters"));
    }
    if !pl_bounded_text(&input.contact_detail, 3, 2000) {
        return Err(bad("lead contact detail must be 3 to 2,000 characters"));
    }
    if !pl_bounded_text(&input.source, 3, 2000) {
        return Err(bad("lead source must be 3 to 2,000 characters"));
    }
    if !pl_bounded_text(&input.brief, 3, 2000) {
        return Err(bad("lead brief must be 3 to 2,000 characters"));
    }
    if !valid_date(input.due_date.trim()) {
        return Err(bad("lead due date must be a valid date"));
    }
    if let Some(value) = &input.source_evidence {
        if !pl_bounded_text(value, 3, 2000) {
            return Err(bad("lead source evidence must be 3 to 2,000 characters"));
        }
    }
    if let Some(kind) = &input.source_kind {
        if !matches!(kind.as_str(), "staff" | "form" | "pms") {
            return Err(bad("lead source kind is invalid"));
        }
    }
    for value in [
        &input.source_id,
        &input.campaign_id,
        &input.account_id,
        &input.contact_id,
    ]
    .into_iter()
    .flatten()
    {
        if !pl_id_ok(value) {
            return Err(bad("lead linked identifier is invalid"));
        }
    }
    if input.account_id.is_none() && input.contact_id.is_some() {
        return Err(bad("lead account is required for a contact"));
    }
    let mut body = serde_json::json!({
        "branchId": input.branch_id,
        "title": input.title.trim(),
        "contactName": input.contact_name.trim(),
        "contactDetail": input.contact_detail.trim(),
        "source": input.source.trim(),
        "brief": input.brief.trim(),
        "dueDate": input.due_date.trim(),
    });
    let put = |body: &mut Value, name: &str, value: &Option<String>, trim: bool| {
        if let Some(held) = value {
            let text = if trim { held.trim() } else { held.as_str() };
            body[name] = Value::String(text.to_owned());
        }
    };
    put(&mut body, "sourceEvidence", &input.source_evidence, true);
    put(&mut body, "sourceKind", &input.source_kind, false);
    put(&mut body, "sourceId", &input.source_id, false);
    put(&mut body, "campaignId", &input.campaign_id, false);
    put(&mut body, "accountId", &input.account_id, false);
    put(&mut body, "contactId", &input.contact_id, false);
    Ok(body)
}

fn pl_reply_of(body: &str) -> Result<Value, SalesError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SalesError::Unavailable(error.to_string()))?;
    match root.get("data") {
        Some(Value::Object(_)) => Ok(root.get("data").cloned().unwrap_or(Value::Null)),
        _ => Ok(root),
    }
}

fn pl_create_receipt_of(data: &Value, key: &str) -> Result<PlLeadReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed lead receipt".into());
    if !exact_keys(data, &["id", "version"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if id != format!("lead-{key}") {
        return Err(SalesError::Unavailable("lead receipt id mismatch".into()));
    }
    let version = num_req(data, "version").ok_or_else(bad)?;
    if version != 1 {
        return Err(bad());
    }
    Ok(PlLeadReceipt {
        id,
        version,
        opportunity_id: None,
    })
}

fn pl_lead_receipt_of(
    data: &Value,
    id: &str,
    version: i64,
    need_opportunity: bool,
) -> Result<PlLeadReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed lead receipt".into());
    if !exact_keys(data, &["id", "opportunityId", "version"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable("lead receipt id mismatch".into()));
    }
    let held = num_req(data, "version").ok_or_else(bad)?;
    if held != version {
        return Err(SalesError::Unavailable(
            "lead receipt version mismatch".into(),
        ));
    }
    let opportunity_id = match data.get("opportunityId") {
        Some(Value::Null) => None,
        Some(Value::String(text)) if pl_id_ok(text) => Some(text.clone()),
        _ => return Err(bad()),
    };
    if need_opportunity && opportunity_id.is_none() {
        return Err(bad());
    }
    Ok(PlLeadReceipt {
        id: rid,
        version: held,
        opportunity_id,
    })
}

fn pl_opp_receipt_of(
    data: &Value,
    id: &str,
    version: i64,
    lead_version: i64,
    stage: &str,
) -> Result<PlOppReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed opportunity receipt".into());
    if !exact_keys(data, &["id", "version", "leadVersion", "stage"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable(
            "opportunity receipt id mismatch".into(),
        ));
    }
    let held = num_req(data, "version").ok_or_else(bad)?;
    if held != version {
        return Err(SalesError::Unavailable(
            "opportunity receipt version mismatch".into(),
        ));
    }
    let held_lead = num_req(data, "leadVersion").ok_or_else(bad)?;
    if held_lead != lead_version {
        return Err(SalesError::Unavailable(
            "opportunity receipt lead version mismatch".into(),
        ));
    }
    let held_stage = text_req(data, &["stage"]).ok_or_else(bad)?;
    if held_stage != stage {
        return Err(bad());
    }
    Ok(PlOppReceipt {
        id: rid,
        version: held,
        lead_version: held_lead,
        stage: held_stage,
    })
}

fn pl_suffix(filters: &PlFilters) -> Result<String, SalesError> {
    let invalid = || SalesError::Invalid("Choose an available pipeline filter.".into());
    let search = filters.search.trim();
    if search.chars().count() > 200 || search.chars().any(char::is_control) {
        return Err(invalid());
    }
    let stage = filters
        .stage
        .as_deref()
        .map(str::trim)
        .filter(|held| !held.is_empty());
    if stage.is_some_and(|held| !PL_STAGE_FILTERS.contains(&held)) {
        return Err(invalid());
    }
    if let Some(cursor) = &filters.cursor {
        if cursor.is_empty() || cursor.chars().count() > 4096 {
            return Err(SalesError::Invalid(
                "Restart this pipeline search to load more results.".into(),
            ));
        }
    }
    let mut parts: Vec<String> = Vec::new();
    if !search.is_empty() {
        parts.push(format!("q={}", escape(search)));
    }
    if let Some(held) = stage {
        parts.push(format!("stage={}", escape(held)));
    }
    if let Some(cursor) = &filters.cursor {
        parts.push(format!("cursor={}", escape(cursor)));
    }
    if parts.is_empty() {
        Ok("/crm/leads".to_owned())
    } else {
        Ok(format!("/crm/leads?{}", parts.join("&")))
    }
}

fn ps_ctx_ok(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn ps_trim(value: &str, min: usize, max: usize) -> Option<String> {
    let held = value.trim();
    if (min..=max).contains(&held.chars().count()) && !held.chars().any(char::is_control) {
        Some(held.to_owned())
    } else {
        None
    }
}

fn ps_upper3(value: &str) -> Option<String> {
    let held = value.trim();
    if held.chars().count() == 3 && !held.chars().any(char::is_control) {
        Some(held.to_uppercase())
    } else {
        None
    }
}

fn ps_upper3_strict(value: &str) -> Option<String> {
    let held = value.trim();
    if held.len() == 3 && held.bytes().all(|byte| byte.is_ascii_uppercase()) {
        Some(held.to_owned())
    } else {
        None
    }
}

fn ps_cur_ok(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn ps_id_text(value: &str) -> Option<String> {
    let held = ps_trim(value, 1, 200)?;
    if id_like(&held) { Some(held) } else { None }
}

fn ps_ctx_req(value: &str) -> Result<String, SalesError> {
    let held = value.trim();
    if ps_ctx_ok(held) {
        Ok(held.to_owned())
    } else {
        Err(SalesError::Invalid(
            "Review current sales posting references before submitting.".into(),
        ))
    }
}

fn ps_chart_of(row: &Value) -> Option<PsChart> {
    if !exact_keys(row, &["id", "name", "baseCurrency"]) {
        return None;
    }
    let id = rep_text(row, "id", 200, false)?;
    if !id_like(&id) {
        return None;
    }
    let name = rep_text(row, "name", 512, false)?;
    let base = rep_text(row, "baseCurrency", 32, false)?;
    if !ps_cur_ok(&base) {
        return None;
    }
    Some(PsChart {
        id,
        name,
        base_currency: base,
    })
}

fn ps_account_of(row: &Value) -> Option<PsAccount> {
    if !exact_keys(
        row,
        &[
            "id",
            "chartId",
            "code",
            "name",
            "category",
            "currency",
            "controlKind",
        ],
    ) {
        return None;
    }
    let id = rep_text(row, "id", 200, false)?;
    let chart_id = rep_text(row, "chartId", 200, false)?;
    if !id_like(&id) || !id_like(&chart_id) {
        return None;
    }
    let code = rep_text(row, "code", 512, false)?;
    let name = rep_text(row, "name", 512, false)?;
    let category = rep_text(row, "category", 200, false)?;
    if !PS_CATEGORIES.contains(&category.as_str()) {
        return None;
    }
    let currency = rep_text(row, "currency", 32, true)?;
    if !currency.is_empty() && !ps_cur_ok(&currency) {
        return None;
    }
    let control_kind = rep_text(row, "controlKind", 200, false)?;
    if !PS_CONTROL_KINDS.contains(&control_kind.as_str()) {
        return None;
    }
    Some(PsAccount {
        id,
        chart_id,
        code,
        name,
        category,
        currency,
        control_kind,
    })
}

fn ps_period_of(row: &Value) -> Option<PsPeriod> {
    if !exact_keys(
        row,
        &["id", "name", "startDate", "endDate", "state", "version"],
    ) {
        return None;
    }
    let id = rep_text(row, "id", 200, false)?;
    if !id_like(&id) {
        return None;
    }
    let name = rep_text(row, "name", 512, false)?;
    let start = rep_text(row, "startDate", 32, false)?;
    let end = rep_text(row, "endDate", 32, false)?;
    if !valid_date(&start) || !valid_date(&end) {
        return None;
    }
    let state = rep_text(row, "state", 200, false)?;
    let version = num_req(row, "version")?;
    if version < 0 {
        return None;
    }
    Some(PsPeriod {
        id,
        name,
        start_date: start,
        end_date: end,
        state,
        version,
    })
}

fn ps_rate_of(row: &Value) -> Option<PsRate> {
    if !exact_keys(
        row,
        &[
            "id",
            "currency",
            "effectiveDate",
            "currencyPerUsd",
            "confirmedAt",
        ],
    ) {
        return None;
    }
    let id = rep_text(row, "id", 200, false)?;
    if !id_like(&id) {
        return None;
    }
    let currency = rep_text(row, "currency", 32, false)?;
    let effective = rep_text(row, "effectiveDate", 32, false)?;
    if !ps_cur_ok(&currency) || !valid_date(&effective) {
        return None;
    }
    let quote = rep_text(row, "currencyPerUsd", 512, false)?;
    let confirmed = num_req(row, "confirmedAt")?;
    if confirmed < 0 {
        return None;
    }
    Some(PsRate {
        id,
        currency,
        effective_date: effective,
        currency_per_usd: quote,
        confirmed_at: confirmed,
    })
}

fn ps_default_of(row: &Value) -> Option<PsDefault> {
    if !exact_keys(
        row,
        &[
            "id",
            "chartId",
            "currency",
            "receivableAccountId",
            "revenueAccountId",
            "taxAccountId",
            "status",
            "version",
            "reason",
            "reviewReason",
            "canReview",
            "canApprove",
            "canReject",
            "usable",
        ],
    ) {
        return None;
    }
    let id = rep_text(row, "id", 200, false)?;
    let chart_id = rep_text(row, "chartId", 200, false)?;
    let receivable = rep_text(row, "receivableAccountId", 200, false)?;
    let revenue = rep_text(row, "revenueAccountId", 200, false)?;
    if !id_like(&id) || !id_like(&chart_id) || !id_like(&receivable) || !id_like(&revenue) {
        return None;
    }
    let currency = rep_text(row, "currency", 32, false)?;
    if !ps_cur_ok(&currency) {
        return None;
    }
    let tax = null_text(row, "taxAccountId")?;
    if tax.as_deref().is_some_and(|value| !id_like(value)) {
        return None;
    }
    let status = rep_text(row, "status", 200, false)?;
    if !matches!(
        status.as_str(),
        "draft" | "approved" | "rejected" | "superseded"
    ) {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    let reason = rep_text(row, "reason", 2000, false)?;
    let review_reason = null_text(row, "reviewReason")?;
    if review_reason
        .as_deref()
        .is_some_and(|value| value.chars().count() > 2000 || value.chars().any(char::is_control))
    {
        return None;
    }
    let can_review = row.get("canReview").and_then(Value::as_bool)?;
    let can_approve = row.get("canApprove").and_then(Value::as_bool)?;
    let can_reject = row.get("canReject").and_then(Value::as_bool)?;
    let usable = row.get("usable").and_then(Value::as_bool)?;
    Some(PsDefault {
        id,
        chart_id,
        currency,
        receivable_account_id: receivable,
        revenue_account_id: revenue,
        tax_account_id: tax,
        status,
        version,
        reason,
        review_reason,
        can_review,
        can_approve,
        can_reject,
        usable,
    })
}

fn ps_bool(data: &Value, key: &str) -> Option<bool> {
    data.get(key).and_then(Value::as_bool)
}

fn ps_view_of(data: &Value, company: Option<&str>) -> Result<PsView, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales posting setup".into());
    if !exact_keys(
        data,
        &[
            "companyId",
            "available",
            "contextKey",
            "unavailableReason",
            "canCreateChart",
            "canCreateAccount",
            "canCreatePeriod",
            "canConfirmRate",
            "canPrepareDefaults",
            "charts",
            "accounts",
            "periods",
            "rates",
            "defaults",
        ],
    ) {
        return Err(bad());
    }
    let company_id = rep_text(data, "companyId", 200, false).ok_or_else(bad)?;
    if company != Some(company_id.as_str()) {
        return Err(bad());
    }
    let available = ps_bool(data, "available").ok_or_else(bad)?;
    let can_chart = ps_bool(data, "canCreateChart").ok_or_else(bad)?;
    let can_account = ps_bool(data, "canCreateAccount").ok_or_else(bad)?;
    let can_period = ps_bool(data, "canCreatePeriod").ok_or_else(bad)?;
    let can_rate = ps_bool(data, "canConfirmRate").ok_or_else(bad)?;
    let can_defaults = ps_bool(data, "canPrepareDefaults").ok_or_else(bad)?;
    let context_key = null_text(data, "contextKey").ok_or_else(bad)?;
    if context_key
        .as_deref()
        .is_some_and(|value| !ps_ctx_ok(value))
    {
        return Err(bad());
    }
    let reason = null_text(data, "unavailableReason").ok_or_else(bad)?;
    if reason
        .as_deref()
        .is_some_and(|value| !matches!(value, "authority-required" | "purchase-required"))
    {
        return Err(bad());
    }
    let collect = |key: &str| {
        data.get(key)
            .and_then(Value::as_array)
            .filter(|rows| rows.len() <= 10_000)
            .ok_or_else(bad)
    };
    let chart_rows = collect("charts")?.clone();
    let account_rows = collect("accounts")?.clone();
    let period_rows = collect("periods")?.clone();
    let rate_rows = collect("rates")?.clone();
    let default_rows = collect("defaults")?.clone();
    if !available
        && (context_key.is_some()
            || can_chart
            || can_account
            || can_period
            || can_rate
            || can_defaults
            || !chart_rows.is_empty()
            || !account_rows.is_empty()
            || !period_rows.is_empty()
            || !rate_rows.is_empty()
            || !default_rows.is_empty()
            || !matches!(
                reason.as_deref(),
                Some("authority-required" | "purchase-required")
            ))
    {
        return Err(bad());
    }
    if available && (context_key.is_none() || reason.is_some()) {
        return Err(bad());
    }
    let mut charts = Vec::with_capacity(chart_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in &chart_rows {
        let item = ps_chart_of(row).ok_or_else(bad)?;
        if !seen.insert(item.id.clone()) {
            return Err(bad());
        }
        charts.push(item);
    }
    let mut accounts = Vec::with_capacity(account_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in &account_rows {
        let item = ps_account_of(row).ok_or_else(bad)?;
        if !seen.insert(item.id.clone()) {
            return Err(bad());
        }
        accounts.push(item);
    }
    let mut periods = Vec::with_capacity(period_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in &period_rows {
        let item = ps_period_of(row).ok_or_else(bad)?;
        if !seen.insert(item.id.clone()) {
            return Err(bad());
        }
        periods.push(item);
    }
    let mut rates = Vec::with_capacity(rate_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in &rate_rows {
        let item = ps_rate_of(row).ok_or_else(bad)?;
        if !seen.insert(item.id.clone()) {
            return Err(bad());
        }
        rates.push(item);
    }
    let mut defaults = Vec::with_capacity(default_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in &default_rows {
        let item = ps_default_of(row).ok_or_else(bad)?;
        if !seen.insert(item.id.clone()) {
            return Err(bad());
        }
        defaults.push(item);
    }
    Ok(PsView {
        company_id,
        available,
        context_key,
        unavailable_reason: reason,
        can_create_chart: can_chart,
        can_create_account: can_account,
        can_create_period: can_period,
        can_confirm_rate: can_rate,
        can_prepare_defaults: can_defaults,
        charts,
        accounts,
        periods,
        rates,
        defaults,
    })
}

fn gd_config_of(row: &Value) -> Option<GdConfig> {
    if !exact_keys(
        row,
        &[
            "chartId",
            "currency",
            "receivableAccountId",
            "payableAccountId",
            "revenueAccountId",
            "inventoryAccountId",
            "clearingAccountId",
            "cogsAccountId",
            "inputTaxAccountId",
            "outputTaxAccountId",
            "cashAccountId",
        ],
    ) {
        return None;
    }
    let chart_id = rep_text(row, "chartId", 200, false)?;
    let currency = rep_text(row, "currency", 32, false)?;
    if !id_like(&chart_id) || !ps_cur_ok(&currency) {
        return None;
    }
    let receivable = rep_text(row, "receivableAccountId", 200, false)?;
    let payable = rep_text(row, "payableAccountId", 200, false)?;
    let revenue = rep_text(row, "revenueAccountId", 200, false)?;
    let inventory = rep_text(row, "inventoryAccountId", 200, false)?;
    let clearing = rep_text(row, "clearingAccountId", 200, false)?;
    let cogs = rep_text(row, "cogsAccountId", 200, false)?;
    let input_tax = rep_text(row, "inputTaxAccountId", 200, false)?;
    let output_tax = rep_text(row, "outputTaxAccountId", 200, false)?;
    let cash = rep_text(row, "cashAccountId", 200, false)?;
    if ![
        &receivable,
        &payable,
        &revenue,
        &inventory,
        &clearing,
        &cogs,
        &input_tax,
        &output_tax,
        &cash,
    ]
    .iter()
    .all(|value| id_like(value))
    {
        return None;
    }
    Some(GdConfig {
        chart_id,
        currency,
        receivable_account_id: receivable,
        payable_account_id: payable,
        revenue_account_id: revenue,
        inventory_account_id: inventory,
        clearing_account_id: clearing,
        cogs_account_id: cogs,
        input_tax_account_id: input_tax,
        output_tax_account_id: output_tax,
        cash_account_id: cash,
    })
}

fn gd_ref_of(row: &Value) -> Option<GdDefaultRef> {
    if !exact_keys(row, &["id", "version"]) {
        return None;
    }
    let id = rep_text(row, "id", 200, false)?;
    if !id_like(&id) {
        return None;
    }
    let version = num_req(row, "version")?;
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        return None;
    }
    Some(GdDefaultRef { id, version })
}

fn gd_view_of(data: &Value, company: Option<&str>) -> Result<GdView, SalesError> {
    let bad = || SalesError::Unavailable("malformed goods posting setup".into());
    if !exact_keys(
        data,
        &[
            "companyId",
            "available",
            "configured",
            "version",
            "canConfigure",
            "contextKey",
            "configuration",
            "charts",
            "accounts",
            "expectedSalesDefaults",
            "requiresApprovedDefaults",
            "unavailableReason",
        ],
    ) {
        return Err(bad());
    }
    let company_id = rep_text(data, "companyId", 200, false).ok_or_else(bad)?;
    if company != Some(company_id.as_str()) {
        return Err(bad());
    }
    let available = ps_bool(data, "available").ok_or_else(bad)?;
    let can_configure = ps_bool(data, "canConfigure").ok_or_else(bad)?;
    let requires = ps_bool(data, "requiresApprovedDefaults").ok_or_else(bad)?;
    let context_key = null_text(data, "contextKey").ok_or_else(bad)?;
    if context_key
        .as_deref()
        .is_some_and(|value| !ps_ctx_ok(value))
    {
        return Err(bad());
    }
    let configured = match data.get("configured") {
        Some(Value::Null) => None,
        Some(Value::Bool(held)) => Some(*held),
        _ => return Err(bad()),
    };
    let version = match data.get("version") {
        Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_i64().ok_or_else(bad)?),
        _ => return Err(bad()),
    };
    if !matches!(version, None | Some(0) | Some(1)) {
        return Err(bad());
    }
    let reason = null_text(data, "unavailableReason").ok_or_else(bad)?;
    if reason.as_deref().is_some_and(|value| {
        !matches!(
            value,
            "authority-required"
                | "purchase-required"
                | "goods-history-requires-review"
                | "sales-defaults-required"
        )
    }) {
        return Err(bad());
    }
    let expected = match data.get("expectedSalesDefaults") {
        Some(Value::Null) => None,
        Some(row) => Some(gd_ref_of(row).ok_or_else(bad)?),
        None => return Err(bad()),
    };
    let configuration = match data.get("configuration") {
        Some(Value::Null) => None,
        Some(row) => Some(gd_config_of(row).ok_or_else(bad)?),
        None => return Err(bad()),
    };
    let chart_rows = data
        .get("charts")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let account_rows = data
        .get("accounts")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let mut charts = Vec::with_capacity(chart_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in chart_rows {
        let item = ps_chart_of(row).ok_or_else(bad)?;
        if !seen.insert(item.id.clone()) {
            return Err(bad());
        }
        charts.push(item);
    }
    let mut accounts = Vec::with_capacity(account_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in account_rows {
        let item = ps_account_of(row).ok_or_else(bad)?;
        if !seen.insert(item.id.clone()) {
            return Err(bad());
        }
        accounts.push(item);
    }
    if !available {
        if configured.is_some()
            || version.is_some()
            || context_key.is_some()
            || configuration.is_some()
            || can_configure
            || requires
            || expected.is_some()
            || !charts.is_empty()
            || !accounts.is_empty()
            || !matches!(
                reason.as_deref(),
                Some("authority-required" | "purchase-required")
            )
        {
            return Err(bad());
        }
    } else {
        if context_key.is_none() {
            return Err(bad());
        }
        if !matches!(
            reason.as_deref(),
            None | Some("goods-history-requires-review" | "sales-defaults-required")
        ) {
            return Err(bad());
        }
        if can_configure && (reason.is_some() || (requires && expected.is_none())) {
            return Err(bad());
        }
        if configured == Some(true) {
            if version != Some(1) || can_configure || configuration.is_none() {
                return Err(bad());
            }
        } else if configured == Some(false) {
            if version != Some(0) || configuration.is_some() {
                return Err(bad());
            }
        } else {
            return Err(bad());
        }
    }
    Ok(GdView {
        company_id,
        available,
        configured,
        version,
        can_configure,
        context_key,
        configuration,
        charts,
        accounts,
        expected_sales_defaults: expected,
        requires_approved_defaults: requires,
        unavailable_reason: reason,
    })
}

fn ps_invalid(message: &str) -> SalesError {
    SalesError::Invalid(message.to_owned())
}

fn ps_chart_norm(input: &PsChartIn) -> Result<(String, String, String), SalesError> {
    let name = ps_trim(&input.name, 1, 160)
        .ok_or_else(|| ps_invalid("Use a chart name of 1 to 160 characters."))?;
    let base = ps_upper3(&input.base_currency)
        .ok_or_else(|| ps_invalid("Use a three-letter base currency."))?;
    let basis = input.accounting_basis.trim();
    if basis.chars().count() > 40 || basis.chars().any(char::is_control) {
        return Err(ps_invalid(
            "Use an accounting basis of at most 40 characters.",
        ));
    }
    let basis = if basis.is_empty() {
        "IFRS".to_owned()
    } else {
        basis.to_owned()
    };
    Ok((name, base, basis))
}

fn ps_chart_body(input: &PsChartIn) -> Result<Value, SalesError> {
    let ctx = ps_ctx_req(&input.context_key)?;
    let (name, base, basis) = ps_chart_norm(input)?;
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": ctx,
        "input": {"name": name, "baseCurrency": base, "accountingBasis": basis},
    }))
}

struct PsAccountNorm {
    chart_id: String,
    code: String,
    name: String,
    category: String,
    currency: String,
    control_kind: String,
}

fn ps_account_norm(input: &PsAccountIn) -> Result<PsAccountNorm, SalesError> {
    let chart_id =
        ps_id_text(&input.chart_id).ok_or_else(|| ps_invalid("Use a chart for the account."))?;
    let code = ps_trim(&input.code, 1, 40)
        .ok_or_else(|| ps_invalid("Use an account code of 1 to 40 characters."))?;
    let name = ps_trim(&input.name, 1, 160)
        .ok_or_else(|| ps_invalid("Use an account name of 1 to 160 characters."))?;
    let category = input.category.trim().to_owned();
    if !PS_CATEGORIES.contains(&category.as_str()) {
        return Err(ps_invalid("Use a known account category."));
    }
    let currency = ps_upper3(&input.currency)
        .ok_or_else(|| ps_invalid("Use a three-letter account currency."))?;
    let control_kind = input.control_kind.trim().to_owned();
    if !PS_CONTROL_KINDS.contains(&control_kind.as_str()) {
        return Err(ps_invalid("Use a known account control kind."));
    }
    Ok(PsAccountNorm {
        chart_id,
        code,
        name,
        category,
        currency,
        control_kind,
    })
}

fn ps_account_body(input: &PsAccountIn) -> Result<Value, SalesError> {
    let ctx = ps_ctx_req(&input.context_key)?;
    let norm = ps_account_norm(input)?;
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": ctx,
        "input": {
            "chartId": norm.chart_id,
            "code": norm.code,
            "name": norm.name,
            "category": norm.category,
            "currency": norm.currency,
            "isControl": input.is_control,
            "controlKind": norm.control_kind,
        },
    }))
}

fn ps_period_body(input: &PsPeriodIn) -> Result<Value, SalesError> {
    let ctx = ps_ctx_req(&input.context_key)?;
    let name = ps_trim(&input.name, 1, 100)
        .ok_or_else(|| ps_invalid("Use a period name of 1 to 100 characters."))?;
    let start = input.start_date.trim();
    let end = input.end_date.trim();
    if !valid_date(start) || !valid_date(end) {
        return Err(ps_invalid("Use valid period start and end dates."));
    }
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": ctx,
        "input": {"name": name, "startDate": start, "endDate": end},
    }))
}

fn ps_rate_quote_ok(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    (1..=20).contains(&whole.chars().count())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&fraction.chars().count())
                    && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
}

fn ps_rate_body(input: &PsRateIn) -> Result<Value, SalesError> {
    let ctx = ps_ctx_req(&input.context_key)?;
    let currency = ps_upper3_strict(&input.currency)
        .ok_or_else(|| ps_invalid("Use a current ISO 4217 code."))?;
    if currency == "USD" {
        return Err(ps_invalid("USD has a fixed rate of 1."));
    }
    let date = input.effective_date.trim();
    let quote = input.currency_per_usd.trim();
    if !valid_date(date) || !ps_rate_quote_ok(quote) {
        return Err(ps_invalid(
            "Enter a positive decimal rate with a valid effective date.",
        ));
    }
    let note = ps_trim(&input.note, 0, 500)
        .ok_or_else(|| ps_invalid("Use a rate note of at most 500 characters."))?;
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": ctx,
        "input": {
            "currency": currency,
            "effectiveDate": date,
            "currencyPerUsd": quote,
            "note": note,
        },
    }))
}

fn ps_defaults_body(input: &PsDefaultsIn) -> Result<Value, SalesError> {
    let ctx = ps_ctx_req(&input.context_key)?;
    let chart_id = ps_id_text(&input.chart_id)
        .ok_or_else(|| ps_invalid("Choose a chart and receivable and revenue accounts."))?;
    let receivable = ps_id_text(&input.receivable_account_id)
        .ok_or_else(|| ps_invalid("Choose a chart and receivable and revenue accounts."))?;
    let revenue = ps_id_text(&input.revenue_account_id)
        .ok_or_else(|| ps_invalid("Choose a chart and receivable and revenue accounts."))?;
    let currency =
        ps_upper3(&input.currency).ok_or_else(|| ps_invalid("Use a three-letter currency."))?;
    let tax = match &input.tax_account_id {
        None => None,
        Some(value) => {
            Some(ps_id_text(value).ok_or_else(|| ps_invalid("Use a VAT account or omit it."))?)
        }
    };
    let reason = ps_trim(&input.reason, 10, 2000)
        .ok_or_else(|| ps_invalid("Use a reason of 10 to 2000 characters."))?;
    let mut inner = serde_json::json!({
        "chartId": chart_id,
        "currency": currency,
        "receivableAccountId": receivable,
        "revenueAccountId": revenue,
        "reason": reason,
    });
    if let Some(tax) = tax {
        inner
            .as_object_mut()
            .expect("defaults input object")
            .insert("taxAccountId".to_owned(), Value::String(tax));
    }
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": ctx,
        "input": inner,
    }))
}

fn ps_decide_body(input: &PsDecideIn) -> Result<Value, SalesError> {
    let ctx = ps_ctx_req(&input.context_key)?;
    if !(1..=MAX_SAFE_VERSION).contains(&input.expected_version) {
        return Err(ps_invalid("Use a positive expected version."));
    }
    let reason = ps_trim(&input.reason, 10, 2000)
        .ok_or_else(|| ps_invalid("Use a reason of 10 to 2000 characters."))?;
    Ok(serde_json::json!({
        "contextKey": ctx,
        "input": {
            "expectedVersion": input.expected_version,
            "action": input.action.as_str(),
            "reason": reason,
        },
    }))
}

fn gd_account_text(value: &str) -> Option<String> {
    ps_trim(value, 1, 180)
}

fn gd_body(input: &GdIn) -> Result<Value, SalesError> {
    let ctx = ps_ctx_req(&input.context_key)?;
    let reason = ps_trim(&input.reason, 3, 1000)
        .ok_or_else(|| ps_invalid("Use a reason of 3 to 1000 characters."))?;
    let currency = ps_upper3_strict(&input.currency)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let chart_id =
        gd_account_text(&input.chart_id).ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let receivable = gd_account_text(&input.receivable_account_id)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let payable = gd_account_text(&input.payable_account_id)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let revenue = gd_account_text(&input.revenue_account_id)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let inventory = gd_account_text(&input.inventory_account_id)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let clearing = gd_account_text(&input.clearing_account_id)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let cogs = gd_account_text(&input.cogs_account_id)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let input_tax = gd_account_text(&input.input_tax_account_id)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let output_tax = gd_account_text(&input.output_tax_account_id)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let cash = gd_account_text(&input.cash_account_id)
        .ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
    let expected = match &input.expected_sales_defaults {
        None => Value::Null,
        Some(held) => {
            let id =
                ps_id_text(&held.id).ok_or_else(|| ps_invalid("Use a valid posting setup."))?;
            if !(1..=MAX_SAFE_VERSION).contains(&held.version) {
                return Err(ps_invalid("Use a valid posting setup."));
            }
            serde_json::json!({"id": id, "version": held.version})
        }
    };
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": ctx,
        "reason": reason,
        "chartId": chart_id,
        "currency": currency,
        "receivableAccountId": receivable,
        "payableAccountId": payable,
        "revenueAccountId": revenue,
        "inventoryAccountId": inventory,
        "clearingAccountId": clearing,
        "cogsAccountId": cogs,
        "inputTaxAccountId": input_tax,
        "outputTaxAccountId": output_tax,
        "cashAccountId": cash,
        "expectedSalesDefaults": expected,
    }))
}

fn ps_company_ok(data: &Value, company: Option<&str>) -> bool {
    match text_req(data, &["companyId"]) {
        Some(held) => company == Some(held.as_str()),
        None => false,
    }
}

fn ps_chart_receipt_of(
    data: &Value,
    input: &PsChartIn,
    company: Option<&str>,
) -> Result<PsReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed chart receipt".into());
    if !exact_keys(
        data,
        &[
            "id",
            "name",
            "baseCurrency",
            "accountingBasis",
            "companyId",
            "version",
        ],
    ) {
        return Err(bad());
    }
    let (name, base, basis) = ps_chart_norm(input).map_err(|_| bad())?;
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if !id_like(&id)
        || !ps_company_ok(data, company)
        || text_req(data, &["name"]).as_deref() != Some(name.as_str())
        || text_req(data, &["baseCurrency"]).as_deref() != Some(base.as_str())
        || text_req(data, &["accountingBasis"]).as_deref() != Some(basis.as_str())
        || num_req(data, "version") != Some(1)
    {
        return Err(SalesError::Unavailable("chart receipt mismatch".into()));
    }
    Ok(PsReceipt {
        id,
        status: None,
        version: Some(1),
    })
}

fn ps_account_receipt_of(
    data: &Value,
    input: &PsAccountIn,
    company: Option<&str>,
) -> Result<PsReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed account receipt".into());
    if !exact_keys(
        data,
        &[
            "id",
            "chartId",
            "code",
            "name",
            "category",
            "currency",
            "isControl",
            "controlKind",
            "companyId",
            "version",
        ],
    ) {
        return Err(bad());
    }
    let norm = ps_account_norm(input).map_err(|_| bad())?;
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if !id_like(&id)
        || !ps_company_ok(data, company)
        || text_req(data, &["chartId"]).as_deref() != Some(norm.chart_id.as_str())
        || text_req(data, &["code"]).as_deref() != Some(norm.code.as_str())
        || text_req(data, &["name"]).as_deref() != Some(norm.name.as_str())
        || text_req(data, &["category"]).as_deref() != Some(norm.category.as_str())
        || text_req(data, &["currency"]).as_deref() != Some(norm.currency.as_str())
        || data.get("isControl").and_then(Value::as_bool) != Some(input.is_control)
        || text_req(data, &["controlKind"]).as_deref() != Some(norm.control_kind.as_str())
        || num_req(data, "version") != Some(1)
    {
        return Err(SalesError::Unavailable("account receipt mismatch".into()));
    }
    Ok(PsReceipt {
        id,
        status: None,
        version: Some(1),
    })
}

fn ps_period_receipt_of(
    data: &Value,
    input: &PsPeriodIn,
    company: Option<&str>,
) -> Result<PsReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed period receipt".into());
    if !exact_keys(
        data,
        &[
            "id",
            "name",
            "startDate",
            "endDate",
            "state",
            "companyId",
            "version",
        ],
    ) {
        return Err(bad());
    }
    let name = ps_trim(&input.name, 1, 100).ok_or_else(bad)?;
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if !id_like(&id)
        || !ps_company_ok(data, company)
        || text_req(data, &["name"]).as_deref() != Some(name.as_str())
        || text_req(data, &["startDate"]).as_deref() != Some(input.start_date.trim())
        || text_req(data, &["endDate"]).as_deref() != Some(input.end_date.trim())
        || text_req(data, &["state"]).as_deref() != Some("open")
        || num_req(data, "version") != Some(0)
    {
        return Err(SalesError::Unavailable("period receipt mismatch".into()));
    }
    Ok(PsReceipt {
        id,
        status: Some("open".to_owned()),
        version: Some(0),
    })
}

fn ps_rate_receipt_of(data: &Value, input: &PsRateIn) -> Result<PsReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed rate receipt".into());
    if !exact_keys(
        data,
        &[
            "id",
            "currency",
            "effectiveDate",
            "currencyPerUsd",
            "confirmedAt",
        ],
    ) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    let confirmed = num_req(data, "confirmedAt").ok_or_else(bad)?;
    if !id_like(&id)
        || confirmed < 0
        || text_req(data, &["currency"]).as_deref() != Some(input.currency.trim())
        || text_req(data, &["effectiveDate"]).as_deref() != Some(input.effective_date.trim())
        || text_req(data, &["currencyPerUsd"]).as_deref() != Some(input.currency_per_usd.trim())
    {
        return Err(SalesError::Unavailable("rate receipt mismatch".into()));
    }
    Ok(PsReceipt {
        id,
        status: None,
        version: None,
    })
}

fn ps_defaults_receipt_of(data: &Value, key: &str) -> Result<PsReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales defaults receipt".into());
    if !exact_keys(data, &["id", "status", "version"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if id != format!("sales-defaults-{key}")
        || text_req(data, &["status"]).as_deref() != Some("draft")
        || num_req(data, "version") != Some(1)
    {
        return Err(SalesError::Unavailable(
            "sales defaults receipt mismatch".into(),
        ));
    }
    Ok(PsReceipt {
        id,
        status: Some("draft".to_owned()),
        version: Some(1),
    })
}

fn ps_decide_receipt_of(
    data: &Value,
    id: &str,
    input: &PsDecideIn,
) -> Result<PsReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales defaults decision receipt".into());
    if !exact_keys(data, &["id", "status", "version"]) {
        return Err(bad());
    }
    let want = input
        .expected_version
        .checked_add(1)
        .ok_or_else(|| SalesError::Unavailable("sales defaults receipt mismatch".into()))?;
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id
        || text_req(data, &["status"]).as_deref() != Some(input.action.status())
        || num_req(data, "version") != Some(want)
    {
        return Err(SalesError::Unavailable(
            "sales defaults decision receipt mismatch".into(),
        ));
    }
    Ok(PsReceipt {
        id: rid,
        status: Some(input.action.status().to_owned()),
        version: Some(want),
    })
}

fn gd_receipt_of(data: &Value, company: Option<&str>) -> Result<PsReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed goods posting receipt".into());
    if !exact_keys(data, &["id", "status", "version"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    if !id_like(&id)
        || company != Some(id.as_str())
        || text_req(data, &["status"]).as_deref() != Some("configured")
        || num_req(data, "version") != Some(1)
    {
        return Err(SalesError::Unavailable(
            "goods posting receipt mismatch".into(),
        ));
    }
    Ok(PsReceipt {
        id,
        status: Some("configured".to_owned()),
        version: Some(1),
    })
}

fn is_bad() -> SalesError {
    SalesError::Unavailable("malformed initial stock setup".into())
}

fn is_opt(row: &Value, key: &str, limit: usize) -> Option<Option<String>> {
    let text = null_text(row, key)?;
    match text {
        None => Some(None),
        Some(held) if held.chars().count() <= limit && !held.chars().any(char::is_control) => {
            Some(Some(held))
        }
        _ => None,
    }
}

fn is_decimal(value: &str, digits: usize) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 12
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|held| {
            !held.is_empty()
                && held.chars().count() <= digits
                && held.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn is_decimal_opt(row: &Value, key: &str, digits: usize) -> Option<Option<String>> {
    let text = null_text(row, key)?;
    match text {
        None => Some(None),
        Some(held) if is_decimal(&held, digits) => Some(Some(held)),
        _ => None,
    }
}

fn is_warehouse_of(row: &Value) -> Option<IsWarehouse> {
    if !exact_keys(row, &["id", "name", "branchId"]) {
        return None;
    }
    let id = is_opt(row, "id", 200)?;
    let name = is_opt(row, "name", 512)?;
    let branch_id = is_opt(row, "branchId", 200)?;
    if id.as_deref().is_some_and(|held| !id_like(held))
        || branch_id.as_deref().is_some_and(|held| !id_like(held))
    {
        return None;
    }
    Some(IsWarehouse {
        id,
        name,
        branch_id,
    })
}

fn is_product_of(row: &Value) -> Option<IsProduct> {
    if !exact_keys(row, &["id", "sku", "name", "unit", "trackingMode"]) {
        return None;
    }
    let id = is_opt(row, "id", 200)?;
    let sku = is_opt(row, "sku", 512)?;
    let name = is_opt(row, "name", 512)?;
    let unit = is_opt(row, "unit", 200)?;
    let tracking_mode = is_opt(row, "trackingMode", 200)?;
    if id.as_deref().is_some_and(|held| !id_like(held)) {
        return None;
    }
    Some(IsProduct {
        id,
        sku,
        name,
        unit,
        tracking_mode,
    })
}

fn is_branch_of(row: &Value) -> Option<IsBranch> {
    if !exact_keys(row, &["id", "name"]) {
        return None;
    }
    let id = is_opt(row, "id", 200)?;
    let name = is_opt(row, "name", 512)?;
    if id.as_deref().is_some_and(|held| !id_like(held)) {
        return None;
    }
    Some(IsBranch { id, name })
}

fn is_date_opt(row: &Value, key: &str) -> Option<Option<String>> {
    let text = is_opt(row, key, 32)?;
    match &text {
        None => Some(None),
        Some(held) if held.is_empty() || valid_date(held) => Some(text),
        _ => None,
    }
}

fn is_lot_of(row: &Value) -> Option<IsLot> {
    if !exact_keys(
        row,
        &[
            "lotCode",
            "serialNumber",
            "manufacturedDate",
            "expiryDate",
            "countedQuantity",
            "unitCost",
        ],
    ) {
        return None;
    }
    let counted = rep_text(row, "countedQuantity", 32, false)?;
    if !is_decimal(&counted, 3) {
        return None;
    }
    Some(IsLot {
        lot_code: is_opt(row, "lotCode", 512)?,
        serial_number: is_opt(row, "serialNumber", 512)?,
        manufactured_date: is_date_opt(row, "manufacturedDate")?,
        expiry_date: is_date_opt(row, "expiryDate")?,
        counted_quantity: counted,
        unit_cost: is_decimal_opt(row, "unitCost", 2)?,
    })
}

fn is_decision_of(row: &Value) -> Option<IsDecision> {
    if !exact_keys(row, &["action", "reason", "actorName", "createdAt"]) {
        return None;
    }
    let created = num_req(row, "createdAt").filter(|held| *held >= 0)?;
    Some(IsDecision {
        action: rep_text(row, "action", 200, false)?,
        reason: is_opt(row, "reason", 2000)?,
        actor_name: rep_text(row, "actorName", 512, false)?,
        created_at: created,
    })
}

fn is_record_of(row: &Value) -> Option<IsRecord> {
    if !exact_keys(
        row,
        &[
            "sourceKind",
            "id",
            "number",
            "status",
            "version",
            "countDate",
            "reason",
            "warehouseId",
            "warehouseName",
            "productId",
            "sku",
            "productName",
            "unit",
            "trackingMode",
            "countedQuantity",
            "countedValue",
            "unitCost",
            "lots",
            "journalId",
            "canSubmit",
            "canApprove",
            "canPost",
            "canReject",
            "canCancel",
            "decisions",
        ],
    ) {
        return None;
    }
    if rep_text(row, "sourceKind", 200, false).as_deref() != Some("initial-physical-stock-count") {
        return None;
    }
    let status = rep_text(row, "status", 200, false)?;
    if !matches!(
        status.as_str(),
        "draft" | "submitted" | "approved" | "rejected" | "cancelled" | "posted"
    ) {
        return None;
    }
    let version = num_req(row, "version").filter(|held| (1..=MAX_SAFE_VERSION).contains(held))?;
    let count_date = rep_text(row, "countDate", 32, false)?;
    if !valid_date(&count_date) {
        return None;
    }
    let warehouse_id = rep_text(row, "warehouseId", 200, false)?;
    let product_id = rep_text(row, "productId", 200, false)?;
    let id = rep_text(row, "id", 200, false)?;
    if !id_like(&id) || !id_like(&warehouse_id) || !id_like(&product_id) {
        return None;
    }
    let counted = rep_text(row, "countedQuantity", 32, false)?;
    let valued = rep_text(row, "countedValue", 32, false)?;
    if !is_decimal(&counted, 3) || !is_decimal(&valued, 2) {
        return None;
    }
    let journal = is_opt(row, "journalId", 200)?;
    if journal.as_deref().is_some_and(|held| !id_like(held)) {
        return None;
    }
    let lot_rows = row.get("lots").and_then(Value::as_array)?;
    if lot_rows.len() > 500 {
        return None;
    }
    let mut lots = Vec::with_capacity(lot_rows.len());
    for lot in lot_rows {
        lots.push(is_lot_of(lot)?);
    }
    let decision_rows = row.get("decisions").and_then(Value::as_array)?;
    if decision_rows.len() > 10_000 {
        return None;
    }
    let mut decisions = Vec::with_capacity(decision_rows.len());
    for decision in decision_rows {
        decisions.push(is_decision_of(decision)?);
    }
    Some(IsRecord {
        id,
        number: rep_text(row, "number", 512, false)?,
        status,
        version,
        count_date,
        reason: rep_text(row, "reason", 2000, false)?,
        warehouse_id,
        warehouse_name: rep_text(row, "warehouseName", 512, false)?,
        product_id,
        sku: rep_text(row, "sku", 512, false)?,
        product_name: rep_text(row, "productName", 512, false)?,
        unit: rep_text(row, "unit", 200, false)?,
        tracking_mode: rep_text(row, "trackingMode", 200, false)?,
        counted_quantity: counted,
        counted_value: valued,
        unit_cost: is_decimal_opt(row, "unitCost", 2)?,
        journal_id: journal,
        can_submit: ps_bool(row, "canSubmit")?,
        can_approve: ps_bool(row, "canApprove")?,
        can_post: ps_bool(row, "canPost")?,
        can_reject: ps_bool(row, "canReject")?,
        can_cancel: ps_bool(row, "canCancel")?,
        lots,
        decisions,
    })
}

fn is_selection_of(row: &Value) -> Option<IsSelection> {
    if !exact_keys(row, &["warehouseId", "productId", "countDate"]) {
        return None;
    }
    let warehouse_id = is_opt(row, "warehouseId", 200)?;
    let product_id = is_opt(row, "productId", 200)?;
    let count_date = is_opt(row, "countDate", 32)?;
    if warehouse_id.as_deref().is_some_and(|held| !id_like(held))
        || product_id.as_deref().is_some_and(|held| !id_like(held))
        || count_date.as_deref().is_some_and(|held| !valid_date(held))
    {
        return None;
    }
    Some(IsSelection {
        warehouse_id,
        product_id,
        count_date,
    })
}

fn is_currency_opt(row: &Value, key: &str) -> Option<Option<String>> {
    let text = null_text(row, key)?;
    match text {
        None => Some(None),
        Some(held) if ps_cur_ok(&held) => Some(Some(held)),
        _ => None,
    }
}

fn is_view_of(data: &Value, company: Option<&str>) -> Result<IsView, SalesError> {
    let bad = is_bad;
    if !exact_keys(
        data,
        &[
            "companyId",
            "available",
            "currency",
            "documentCurrency",
            "contextKey",
            "unavailableReason",
            "canPrepare",
            "canCreateWarehouse",
            "canCreateProduct",
            "selection",
            "readiness",
            "warehouses",
            "branches",
            "products",
            "record",
        ],
    ) {
        return Err(bad());
    }
    let company_id = rep_text(data, "companyId", 200, false).ok_or_else(bad)?;
    if !id_like(&company_id) || company.is_some_and(|held| held != company_id) {
        return Err(bad());
    }
    let available = ps_bool(data, "available").ok_or_else(bad)?;
    let can_prepare = ps_bool(data, "canPrepare").ok_or_else(bad)?;
    let can_create_warehouse = ps_bool(data, "canCreateWarehouse").ok_or_else(bad)?;
    let can_create_product = ps_bool(data, "canCreateProduct").ok_or_else(bad)?;
    let currency = is_currency_opt(data, "currency").ok_or_else(bad)?;
    let document_currency = is_currency_opt(data, "documentCurrency").ok_or_else(bad)?;
    let context_key = null_text(data, "contextKey").ok_or_else(bad)?;
    if context_key.as_deref().is_some_and(|held| !ps_ctx_ok(held)) {
        return Err(bad());
    }
    let reason = null_text(data, "unavailableReason").ok_or_else(bad)?;
    if reason.as_deref().is_some_and(|held| {
        !matches!(
            held,
            "stock-authority-required"
                | "goods-posting-required"
                | "selection-required"
                | "selection-unavailable"
                | "prior-stock-history"
                | "variance-account-required"
                | "period-required"
        )
    }) {
        return Err(bad());
    }
    let selection_row = data.get("selection").ok_or_else(bad)?;
    let selection = is_selection_of(selection_row).ok_or_else(bad)?;
    let readiness = data.get("readiness").ok_or_else(bad)?;
    if !exact_keys(
        readiness,
        &[
            "goodsConfigured",
            "varianceAccountAvailable",
            "postingPeriodAvailable",
        ],
    ) {
        return Err(bad());
    }
    let goods = ps_bool(readiness, "goodsConfigured").ok_or_else(bad)?;
    let variance = ps_bool(readiness, "varianceAccountAvailable").ok_or_else(bad)?;
    let period = ps_bool(readiness, "postingPeriodAvailable").ok_or_else(bad)?;
    let warehouse_rows = data
        .get("warehouses")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let branch_rows = data
        .get("branches")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let product_rows = data
        .get("products")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 10_000)
        .ok_or_else(bad)?;
    let mut warehouses = Vec::with_capacity(warehouse_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in warehouse_rows {
        let item = is_warehouse_of(row).ok_or_else(bad)?;
        if item
            .id
            .as_ref()
            .is_some_and(|held| !seen.insert(held.clone()))
        {
            return Err(bad());
        }
        warehouses.push(item);
    }
    let mut branches = Vec::with_capacity(branch_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in branch_rows {
        let item = is_branch_of(row).ok_or_else(bad)?;
        if item
            .id
            .as_ref()
            .is_some_and(|held| !seen.insert(held.clone()))
        {
            return Err(bad());
        }
        branches.push(item);
    }
    let mut products = Vec::with_capacity(product_rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in product_rows {
        let item = is_product_of(row).ok_or_else(bad)?;
        if item
            .id
            .as_ref()
            .is_some_and(|held| !seen.insert(held.clone()))
        {
            return Err(bad());
        }
        products.push(item);
    }
    let record = match data.get("record") {
        Some(Value::Null) => None,
        Some(row) => Some(is_record_of(row).ok_or_else(bad)?),
        None => return Err(bad()),
    };
    if !available {
        if currency.is_some()
            || document_currency.is_some()
            || context_key.is_some()
            || can_prepare
            || can_create_warehouse
            || can_create_product
            || goods
            || variance
            || period
            || selection.warehouse_id.is_some()
            || selection.product_id.is_some()
            || selection.count_date.is_some()
            || !warehouses.is_empty()
            || !branches.is_empty()
            || !products.is_empty()
            || record.is_some()
            || reason.as_deref() != Some("stock-authority-required")
        {
            return Err(bad());
        }
    } else {
        if reason.as_deref() == Some("stock-authority-required") {
            return Err(bad());
        }
        if can_prepare && (reason.is_some() || context_key.is_none()) {
            return Err(bad());
        }
        if context_key.is_some() && !can_prepare {
            return Err(bad());
        }
        if !goods
            && (reason.as_deref() != Some("goods-posting-required")
                || can_create_warehouse
                || can_create_product
                || variance
                || period)
        {
            return Err(bad());
        }
        if reason.as_deref() == Some("variance-account-required") && variance {
            return Err(bad());
        }
        if reason.as_deref() == Some("period-required") && (!variance || period) {
            return Err(bad());
        }
        if reason.is_none() && record.is_none() && (!variance || !period) {
            return Err(bad());
        }
    }
    Ok(IsView {
        company_id,
        available,
        currency,
        document_currency,
        context_key,
        unavailable_reason: reason,
        can_prepare,
        can_create_warehouse,
        can_create_product,
        selection,
        goods_configured: goods,
        variance_account_available: variance,
        posting_period_available: period,
        warehouses,
        branches,
        products,
        record,
    })
}

fn is_seed_id(value: &str) -> Result<String, SalesError> {
    let held = ps_id_text(value)
        .ok_or_else(|| SalesError::Invalid("Use a valid initial stock selection.".into()))?;
    Ok(held)
}

fn is_seed_body(input: &IsSeedIn) -> Result<Value, SalesError> {
    let ctx = input.context_key.trim();
    if !ps_ctx_ok(ctx) {
        return Err(SalesError::Invalid(
            "Refresh initial stock status before submitting.".into(),
        ));
    }
    let warehouse_id = is_seed_id(&input.warehouse_id)?;
    let product_id = is_seed_id(&input.product_id)?;
    let count_date = input.count_date.trim();
    if !valid_date(count_date) {
        return Err(SalesError::Invalid("Use a valid count date.".into()));
    }
    let reason = ps_trim(&input.reason, 5, 2000)
        .ok_or_else(|| SalesError::Invalid("Use a reason of 5 to 2000 characters.".into()))?;
    let counted = input.counted_quantity.trim();
    if !is_decimal(counted, 3) {
        return Err(SalesError::Invalid(
            "Enter a counted quantity with up to three decimals.".into(),
        ));
    }
    let unit_cost = match &input.unit_cost {
        None => Value::Null,
        Some(held) if held.trim().is_empty() => Value::Null,
        Some(held) => {
            let held = held.trim();
            if !is_decimal(held, 2) {
                return Err(SalesError::Invalid(
                    "Enter a unit cost with up to two decimals.".into(),
                ));
            }
            Value::String(held.to_owned())
        }
    };
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": ctx,
        "input": {
            "warehouseId": warehouse_id,
            "countDate": count_date,
            "reason": reason,
            "lines": [{
                "productId": product_id,
                "countedQuantity": counted,
                "unitCost": unit_cost,
            }],
        },
    }))
}

fn is_seed_receipt_of(
    data: &Value,
    input: &IsSeedIn,
    key: &str,
    company: Option<&str>,
) -> Result<IsSeedReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed initial stock seed receipt".into());
    if !exact_keys(data, &["input", "seed"]) || !data["input"].is_object() {
        return Err(bad());
    }
    let seed = data.get("seed").ok_or_else(bad)?;
    if !exact_keys(seed, &["kind", "proof"]) || seed["kind"] != Value::String("initial".into()) {
        return Err(bad());
    }
    let proof = seed.get("proof").ok_or_else(bad)?;
    if !exact_keys(
        proof,
        &[
            "kind",
            "countId",
            "companyId",
            "warehouseId",
            "branchId",
            "productId",
            "countCommandId",
            "goodsSetupCommandId",
            "goodsSetupRequestHash",
            "chartId",
            "inventoryAccountId",
            "varianceAccountId",
            "currency",
        ],
    ) {
        return Err(bad());
    }
    let count_id = rep_text(proof, "countId", 512, false).ok_or_else(bad)?;
    let company_id = rep_text(proof, "companyId", 200, false).ok_or_else(bad)?;
    let warehouse_id = rep_text(proof, "warehouseId", 200, false).ok_or_else(bad)?;
    let branch_id = rep_text(proof, "branchId", 200, false).ok_or_else(bad)?;
    let product_id = rep_text(proof, "productId", 200, false).ok_or_else(bad)?;
    let currency = rep_text(proof, "currency", 32, false).ok_or_else(bad)?;
    let hashes_ok = [
        "goodsSetupCommandId",
        "chartId",
        "inventoryAccountId",
        "varianceAccountId",
    ]
    .iter()
    .all(|key| rep_text(proof, key, 200, false).is_some_and(|held| id_like(&held)));
    let request_hash = rep_text(proof, "goodsSetupRequestHash", 512, false);
    if rep_text(proof, "kind", 200, false).as_deref() != Some("initial-physical-stock-count")
        || count_id != format!("count-{key}")
        || rep_text(proof, "countCommandId", 512, false).as_deref() != Some(key)
        || warehouse_id != input.warehouse_id.trim()
        || product_id != input.product_id.trim()
        || company.is_some_and(|held| held != company_id)
        || !id_like(&company_id)
        || !id_like(&warehouse_id)
        || !id_like(&branch_id)
        || !id_like(&product_id)
        || !ps_cur_ok(&currency)
        || !hashes_ok
        || request_hash.is_none()
    {
        return Err(SalesError::Unavailable(
            "initial stock seed receipt mismatch".into(),
        ));
    }
    Ok(IsSeedReceipt {
        count_id,
        company_id,
        warehouse_id,
        branch_id,
        product_id,
        currency,
    })
}

fn is_transition_body(input: &IsTransitionIn) -> Result<Value, SalesError> {
    if !(1..=MAX_SAFE_VERSION).contains(&input.expected_version) {
        return Err(SalesError::Invalid(
            "Refresh the stock count before continuing.".into(),
        ));
    }
    let mut body = serde_json::json!({"expectedVersion": input.expected_version});
    if let Some(raw) = &input.reason {
        let reason = ps_trim(raw, 3, 2000)
            .ok_or_else(|| SalesError::Invalid("Use a reason of 3 to 2000 characters.".into()))?;
        body["reason"] = Value::String(reason);
    }
    Ok(body)
}

fn is_receipt_of(
    data: &Value,
    id: &str,
    action: IsAct,
    expected_version: i64,
) -> Result<IsReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed initial stock receipt".into());
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() < 3
        || object.len() > 4
        || !object.contains_key("id")
        || !object.contains_key("status")
        || !object.contains_key("version")
        || (object.len() == 4 && !object.contains_key("journalId"))
    {
        return Err(bad());
    }
    let journal_ok = match data.get("journalId") {
        None | Some(Value::Null) => true,
        Some(Value::String(held)) => !held.is_empty() && held.chars().count() <= 200,
        Some(_) => false,
    };
    let want = expected_version
        .checked_add(1)
        .ok_or_else(|| SalesError::Unavailable("initial stock receipt mismatch".into()))?;
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    let status = text_req(data, &["status"]).ok_or_else(bad)?;
    if rid != id
        || status != action.status()
        || num_req(data, "version") != Some(want)
        || !journal_ok
    {
        return Err(SalesError::Unavailable(
            "initial stock receipt mismatch".into(),
        ));
    }
    Ok(IsReceipt {
        id: rid,
        status,
        version: want,
    })
}

fn is_warehouse_body(input: &IsWarehouseIn) -> Result<Value, SalesError> {
    let invalid = |message: &str| SalesError::Invalid(message.to_owned());
    let code = ps_trim(&input.code, 2, 40)
        .ok_or_else(|| invalid("Use a warehouse code of 2 to 40 characters."))?;
    let name = ps_trim(&input.name, 2, 160)
        .ok_or_else(|| invalid("Use a warehouse name of 2 to 160 characters."))?;
    if input.branch_id.is_empty() || input.branch_id.chars().any(char::is_control) {
        return Err(invalid("Choose an active branch in this company."));
    }
    Ok(serde_json::json!({
        "code": code,
        "name": name,
        "branchId": input.branch_id,
        "status": "active",
    }))
}

fn is_product_body(input: &IsProductIn) -> Result<Value, SalesError> {
    let invalid = |message: &str| SalesError::Invalid(message.to_owned());
    let sku = ps_trim(&input.sku, 2, 40)
        .ok_or_else(|| invalid("Use a stock item code of 2 to 40 characters."))?;
    let name = ps_trim(&input.name, 2, 160)
        .ok_or_else(|| invalid("Use a stock item name of 2 to 160 characters."))?;
    let unit = ps_trim(&input.unit, 1, 30)
        .ok_or_else(|| invalid("Use a stock item unit of 1 to 30 characters."))?;
    if !matches!(input.tracking_mode.as_str(), "none" | "lot" | "serial") {
        return Err(invalid("Choose a stock item tracking mode."));
    }
    if !(0..=MAX_SAFE_VERSION).contains(&input.price_minor) {
        return Err(invalid("Enter a stock item price with up to two decimals."));
    }
    if !(0..=10000).contains(&input.tax_bps) {
        return Err(invalid(
            "Use a stock item tax rate of 0 to 10000 basis points.",
        ));
    }
    Ok(serde_json::json!({
        "itemType": "stock",
        "sku": sku,
        "name": name,
        "unit": unit,
        "trackingMode": input.tracking_mode,
        "price": price_wire(input.price_minor),
        "taxBps": input.tax_bps,
        "status": "active",
    }))
}

fn is_master_receipt_of(
    data: &Value,
    kind: &str,
    key: &str,
) -> Result<IsMasterReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed initial stock master receipt".into());
    if !exact_keys(data, &["id", "version"]) {
        return Err(bad());
    }
    let id = text_req(data, &["id"]).ok_or_else(bad)?;
    let version = num_req(data, "version").ok_or_else(bad)?;
    if id != format!("{kind}-{key}") || !id_like(&id) || version != 1 {
        return Err(bad());
    }
    Ok(IsMasterReceipt { id, version })
}

fn is_count_id(id: &str) -> Result<String, SalesError> {
    let held = id.trim();
    if held.is_empty() || held.chars().count() > 200 || !seg_ok(held) {
        return Err(SalesError::Invalid("Use a current stock count.".into()));
    }
    Ok(held.to_owned())
}

fn doc_id_text(value: &str, message: &str) -> Result<String, SalesError> {
    let value = value.trim();
    if !id_like(value) {
        return Err(SalesError::Invalid(message.into()));
    }
    Ok(value.to_owned())
}

fn doc_body(input: &DocInput, expected: Option<i64>) -> Result<Value, SalesError> {
    let kind = input.kind.trim();
    if !matches!(kind, "quote" | "sales") {
        return Err(SalesError::Invalid(
            "Choose a quotation or a sales order.".into(),
        ));
    }
    let party_id = doc_id_text(&input.party_id, "Choose a customer for this document.")?;
    let warehouse_id = match &input.warehouse_id {
        Some(value) if !value.trim().is_empty() => Some(doc_id_text(
            value,
            "Choose a valid warehouse for this document.",
        )?),
        _ => None,
    };
    let order_date = input.order_date.trim();
    let due_date = input.due_date.trim();
    if !valid_date(order_date) || !valid_date(due_date) {
        return Err(SalesError::Invalid(
            "Use order and due dates (YYYY-MM-DD).".into(),
        ));
    }
    if due_date < order_date {
        return Err(SalesError::Invalid(
            "The due date must be on or after the order date.".into(),
        ));
    }
    let note = input.note.trim();
    if !note_ok(note, 2000) {
        return Err(SalesError::Invalid(
            "Keep the note to 2,000 characters.".into(),
        ));
    }
    let price_list_id = match &input.price_list_id {
        Some(value) if !value.trim().is_empty() => Some(doc_id_text(
            value,
            "Choose a valid price list for this document.",
        )?),
        _ => None,
    };
    let discount_reason = match &input.discount_reason {
        Some(value) if !value.trim().is_empty() => {
            let value = value.trim();
            if !note_ok(value, 1000) {
                return Err(SalesError::Invalid(
                    "Keep the discount reason to 1,000 characters.".into(),
                ));
            }
            Some(value.to_owned())
        }
        _ => None,
    };
    if input.lines.is_empty() || input.lines.len() > 20 {
        return Err(SalesError::Invalid(
            "Add 1 to 20 product lines to this document.".into(),
        ));
    }
    let mut seen: Vec<String> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let product_id = doc_id_text(&line.product_id, "Every line needs a product.")?;
        if seen.iter().any(|held| held == &product_id) {
            return Err(SalesError::Invalid(
                "Each product may appear once on a document.".into(),
            ));
        }
        seen.push(product_id.clone());
        if line.quantity_milli <= 0 {
            return Err(SalesError::Invalid(
                "Every line quantity must be above zero.".into(),
            ));
        }
        if line.price_minor < 0 {
            return Err(SalesError::Invalid(
                "Line prices cannot be negative.".into(),
            ));
        }
        if !(0..=10_000).contains(&line.tax_bps) {
            return Err(SalesError::Invalid(
                "Use a tax rate from 0 to 10000 basis points.".into(),
            ));
        }
        lines.push(serde_json::json!({
            "productId": product_id,
            "quantity": qty_milli_text(line.quantity_milli),
            "price": price_wire(line.price_minor),
            "taxBps": line.tax_bps,
        }));
    }
    let mut body = serde_json::Map::new();
    body.insert("kind".into(), Value::String(kind.to_owned()));
    body.insert("partyId".into(), Value::String(party_id));
    if let Some(value) = warehouse_id {
        body.insert("warehouseId".into(), Value::String(value));
    }
    body.insert("orderDate".into(), Value::String(order_date.to_owned()));
    body.insert("dueDate".into(), Value::String(due_date.to_owned()));
    body.insert("note".into(), Value::String(note.to_owned()));
    if let Some(value) = price_list_id {
        body.insert("priceListId".into(), Value::String(value));
    }
    if let Some(value) = discount_reason {
        body.insert("discountReason".into(), Value::String(value));
    }
    body.insert("lines".into(), Value::Array(lines));
    if let Some(value) = expected {
        if !(1..=MAX_SAFE_VERSION).contains(&value) {
            return Err(SalesError::Invalid("expected version is required".into()));
        }
        body.insert("expectedVersion".into(), serde_json::json!(value));
    }
    Ok(Value::Object(body))
}

fn doc_receipt_of(data: &Value, id: &str, version: i64) -> Result<DocReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed document receipt".into());
    if !exact_keys(data, &["id", "version"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable(
            "document receipt id mismatch".into(),
        ));
    }
    let held = num_req(data, "version").ok_or_else(bad)?;
    if held != version {
        return Err(SalesError::Unavailable(
            "document receipt version mismatch".into(),
        ));
    }
    Ok(DocReceipt {
        id: rid,
        version: held,
    })
}

fn price_wire(minor: i64) -> String {
    format!("{}.{:02}", minor / 100, minor % 100)
}

fn price_body(input: &PriceInput, expected: Option<i64>) -> Result<Value, SalesError> {
    let name = input.name.trim();
    if !(3..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Use a price-list name of 3 to 160 characters.".into(),
        ));
    }
    let currency = input.currency.trim().to_ascii_uppercase();
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(SalesError::Invalid("Use a three-letter currency.".into()));
    }
    let customer = input
        .customer_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if customer.is_some_and(|value| !id_like(value)) {
        return Err(SalesError::Invalid(
            "Choose an active customer in this currency.".into(),
        ));
    }
    let from = input.valid_from.trim();
    let until = input.valid_until.trim();
    if !valid_date(from) || !valid_date(until) {
        return Err(SalesError::Invalid(
            "Use valid-from and valid-until dates (YYYY-MM-DD).".into(),
        ));
    }
    if until < from {
        return Err(SalesError::Invalid(
            "The end date must be on or after the start date.".into(),
        ));
    }
    if !(0..=10_000).contains(&input.max_bps) {
        return Err(SalesError::Invalid(
            "Use a discount limit from 0 to 10000 basis points.".into(),
        ));
    }
    if input.items.is_empty() || input.items.len() > 500 {
        return Err(SalesError::Invalid(
            "Add 1 to 500 products to this price list.".into(),
        ));
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut wire_items = Vec::with_capacity(input.items.len());
    for item in &input.items {
        let product = item.product_id.trim();
        if !id_like(product) {
            return Err(SalesError::Invalid(
                "Every price-list product must be active.".into(),
            ));
        }
        if item.price_minor < 0 || !(0..=10_000).contains(&item.tax_bps) {
            return Err(SalesError::Invalid(
                "Use one bounded price-list request.".into(),
            ));
        }
        if !seen.insert(product) {
            return Err(SalesError::Invalid("Each product may appear once.".into()));
        }
        wire_items.push(serde_json::json!({
            "productId": product,
            "price": price_wire(item.price_minor),
            "taxBps": item.tax_bps,
        }));
    }
    let mut body = serde_json::json!({
        "name": name,
        "currency": currency,
        "customerId": customer,
        "validFrom": from,
        "validUntil": until,
        "maxAutoDiscountBps": input.max_bps,
        "items": wire_items,
    });
    if let Some(version) = expected {
        if !(1..=MAX_SAFE_VERSION).contains(&version) {
            return Err(SalesError::Invalid("expected version is required".into()));
        }
        if let Some(object) = body.as_object_mut() {
            object.insert("expectedVersion".to_owned(), serde_json::json!(version));
        }
    }
    Ok(body)
}

fn price_key_ok(key: &str) -> bool {
    valid_command_key(key) && key.chars().count() <= 100
}

fn data_of(body: &str) -> Result<Value, SalesError> {
    legal_wire::data_of(body).map_err(SalesError::Unavailable)
}

fn kind_suffix(kind: &str, cursor: Option<&str>) -> Result<String, SalesError> {
    if !matches!(kind, "quote" | "sales") {
        return Err(SalesError::Invalid("invalid sales document kind".into()));
    }
    let mut suffix = format!("/sales/documents?kind={}", escape(kind));
    if let Some(cursor) = cursor.filter(|value| !value.is_empty()) {
        suffix.push_str(&format!("&cursor={}", escape(cursor)));
    }
    Ok(suffix)
}

fn filtered_suffix(
    kind: &str,
    cursor: Option<&str>,
    search: &str,
    status: Option<&str>,
) -> Result<String, SalesError> {
    if !matches!(kind, "quote" | "sales") {
        return Err(SalesError::Invalid("invalid sales document kind".into()));
    }
    let search = search.trim();
    if search.chars().count() > 200 || search.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Search must be 200 characters or fewer without control characters.".into(),
        ));
    }
    let status = status.map(str::trim).filter(|value| !value.is_empty());
    if let Some(value) = status {
        if !matches!(
            value,
            "draft"
                | "submitted"
                | "confirmed"
                | "partially_fulfilled"
                | "fulfilled"
                | "converted"
                | "cancelled"
        ) {
            return Err(SalesError::Invalid(
                "Choose an available sales document status.".into(),
            ));
        }
    }
    if let Some(value) = cursor {
        if value.len() > 4_096 {
            return Err(SalesError::Invalid(
                "Restart this sales document search to load results.".into(),
            ));
        }
    }
    let mut suffix = format!("/sales/documents?kind={}", escape(kind));
    if !search.is_empty() {
        suffix.push_str(&format!("&q={}", escape(search)));
    }
    if let Some(value) = status {
        suffix.push_str(&format!("&status={}", escape(value)));
    }
    if let Some(value) = cursor.filter(|value| !value.is_empty()) {
        suffix.push_str(&format!("&cursor={}", escape(value)));
    }
    Ok(suffix)
}

fn page_of(data: &Value, kind: &str) -> Result<DocPage, SalesError> {
    let rows = data.get("items").and_then(Value::as_array).ok_or_else(|| {
        SalesError::Unavailable("missing items in sales documents response".into())
    })?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(
            doc_of(row, kind)
                .ok_or_else(|| SalesError::Unavailable("malformed sales document row".into()))?,
        );
    }
    Ok(DocPage {
        items,
        next_cursor: cursor_of(data)?,
    })
}

fn cursor_of(data: &Value) -> Result<Option<String>, SalesError> {
    for key in ["nextCursor", "next_cursor"] {
        if let Some(value) = data.get(key) {
            return match value {
                Value::Null => Ok(None),
                Value::String(text) => Ok(Some(text.clone())),
                _ => Err(SalesError::Unavailable(
                    "malformed nextCursor in sales documents response".into(),
                )),
            };
        }
    }
    Err(SalesError::Unavailable(
        "missing nextCursor in sales documents response".into(),
    ))
}

impl<T: Transport + Send + Sync> SalesPort for HttpSalesPort<T> {
    fn list_quotes<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&kind_suffix("quote", cursor)?)?;
            page_of(&data_of(&reply.body)?, "quote")
        })
    }

    fn get_quote<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move { self.get_doc(id, "quote", "quote id is required").await })
    }

    fn list_orders<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&kind_suffix("sales", cursor)?)?;
            page_of(&data_of(&reply.body)?, "sales")
        })
    }

    fn list_quotes_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&filtered_suffix("quote", cursor, search, status)?)?;
            page_of(&data_of(&reply.body)?, "quote")
        })
    }

    fn list_orders_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get(&filtered_suffix("sales", cursor, search, status)?)?;
            page_of(&data_of(&reply.body)?, "sales")
        })
    }

    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move {
            self.get_doc(id, "sales", "sales order id is required")
                .await
        })
    }

    fn get_quote_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Detail>> {
        Box::pin(async move { self.get_detail(id, "quote", "quote id is required").await })
    }

    fn get_order_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Detail>> {
        Box::pin(async move {
            self.get_detail(id, "sales", "sales order id is required")
                .await
        })
    }

    fn transition<'a>(
        &'a self,
        id: &'a str,
        action: Action,
        expected_version: i64,
        reason: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, Receipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let reason = reason.map(str::trim).filter(|value| !value.is_empty());
            if let Some(value) = reason {
                if value.chars().count() > 1000 {
                    return Err(SalesError::Invalid("reason is too long".into()));
                }
            }
            let body = match reason {
                Some(value) => serde_json::json!({
                    "action": action.as_str(),
                    "expectedVersion": expected_version,
                    "reason": value,
                }),
                None => serde_json::json!({
                    "action": action.as_str(),
                    "expectedVersion": expected_version,
                }),
            };
            let suffix = format!("/commerce/orders/{}/transition", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let receipt = receipt_of(&data_of(&reply.body)?, id, action, expected_version, key)?;
            self.transition_readback(id, action, &receipt).await?;
            Ok(receipt)
        })
    }

    fn cancel_confirmed_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, Receipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
            });
            let suffix = format!("/sales/orders/{}/cancel", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let receipt = cancel_receipt_of(&data_of(&reply.body)?, id, expected_version)?;
            self.cancel_readback(&receipt).await?;
            Ok(receipt)
        })
    }

    fn change_reservation<'a>(
        &'a self,
        id: &'a str,
        action: ReserveAction,
        expected_version: i64,
        line_id: &'a str,
        quantity_milli: i64,
        expires_at: Option<i64>,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ReserveReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if line_id.is_empty() {
                return Err(SalesError::Invalid("order line is required".into()));
            }
            if quantity_milli <= 0 {
                return Err(SalesError::Invalid("quantity is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let reason = reason.trim();
            if !(3..=500).contains(&reason.chars().count()) {
                return Err(SalesError::Invalid(
                    "Add a reservation reason of 3 to 500 characters.".into(),
                ));
            }
            let expiry = match action {
                ReserveAction::Reserve => {
                    let value = expires_at.filter(|held| *held >= 1).ok_or_else(|| {
                        SalesError::Invalid("reservation expiry is required".into())
                    })?;
                    Some(value)
                }
                ReserveAction::Release => None,
            };
            let quantity = qty_milli_text(quantity_milli);
            let body = match expiry {
                Some(value) => serde_json::json!({
                    "expectedVersion": expected_version,
                    "action": action.as_str(),
                    "lineId": line_id,
                    "quantity": quantity,
                    "expiresAt": value,
                    "reason": reason,
                }),
                None => serde_json::json!({
                    "expectedVersion": expected_version,
                    "action": action.as_str(),
                    "lineId": line_id,
                    "quantity": quantity,
                    "reason": reason,
                }),
            };
            let suffix = format!("/commerce/orders/{}/reservations", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let receipt = reserve_receipt_of(&data_of(&reply.body)?, id, expected_version)?;
            self.doc_readback(&receipt.id, "sales", receipt.version).await?;
            Ok(receipt)
        })
    }

    fn complete_service<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        date: &'a str,
        evidence_note: &'a str,
        lines: &'a [(String, i64)],
        key: &'a str,
    ) -> Fut<'a, FulfillReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let date = date.trim();
            if !valid_date(date) {
                return Err(SalesError::Invalid(
                    "Use a completion date (YYYY-MM-DD).".into(),
                ));
            }
            let note = evidence_note.trim();
            if !(3..=1000).contains(&note.chars().count()) {
                return Err(SalesError::Invalid(
                    "Describe the service completed and who confirmed it (3 to 1,000 characters)."
                        .into(),
                ));
            }
            if lines.is_empty() || lines.len() > 20 {
                return Err(SalesError::Invalid(
                    "complete at least one service line".into(),
                ));
            }
            let mut wire_lines = Vec::with_capacity(lines.len());
            for (line_id, quantity_milli) in lines {
                if line_id.is_empty() || line_id.len() > 200 || *quantity_milli <= 0 {
                    return Err(SalesError::Invalid("invalid service line quantity".into()));
                }
                wire_lines.push(serde_json::json!({
                    "lineId": line_id,
                    "quantity": qty_milli_text(*quantity_milli),
                }));
            }
            let body = serde_json::json!({
                "completionMode": "service",
                "expectedVersion": expected_version,
                "date": date,
                "evidenceNote": note,
                "lines": wire_lines,
            });
            let suffix = format!("/commerce/orders/{}/fulfill", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let receipt = fulfill_receipt_of(&data_of(&reply.body)?, id, expected_version, key)?;
            self.fulfill_readback(id, &receipt).await?;
            Ok(receipt)
        })
    }

    fn deliver_goods<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        date: &'a str,
        reason: Option<&'a str>,
        lines: &'a [DlLineIn],
        key: &'a str,
    ) -> Fut<'a, FulfillReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let date = date.trim();
            if !valid_date(date) {
                return Err(SalesError::Invalid(
                    "Use a delivery date (YYYY-MM-DD).".into(),
                ));
            }
            let reason = match reason {
                None => None,
                Some(text) => {
                    let text = text.trim();
                    if !(1..=1000).contains(&text.chars().count()) {
                        return Err(SalesError::Invalid(
                            "Keep the delivery note between 1 and 1,000 characters.".into(),
                        ));
                    }
                    Some(text)
                }
            };
            if lines.is_empty() || lines.len() > 20 {
                return Err(SalesError::Invalid(
                    "deliver at least one stock line".into(),
                ));
            }
            let mut seen: Vec<String> = Vec::with_capacity(lines.len());
            let mut wire_lines = Vec::with_capacity(lines.len());
            for line in lines {
                let line_id = line.line_id.trim();
                if line_id.is_empty()
                    || line_id.len() > 200
                    || seen.iter().any(|held| held == line_id)
                {
                    return Err(SalesError::Invalid("invalid stock line".into()));
                }
                seen.push(line_id.to_owned());
                if line.quantity_milli <= 0 {
                    return Err(SalesError::Invalid("invalid stock line quantity".into()));
                }
                if line.allocations.len() > 20 {
                    return Err(SalesError::Invalid("invalid lot allocation".into()));
                }
                let mut lots: Vec<String> = Vec::with_capacity(line.allocations.len());
                let mut allocated: i64 = 0;
                let mut wire_allocations = Vec::with_capacity(line.allocations.len());
                for allocation in &line.allocations {
                    let lot_id = allocation.lot_id.trim();
                    if lot_id.is_empty()
                        || lot_id.len() > 200
                        || lots.iter().any(|held| held == lot_id)
                    {
                        return Err(SalesError::Invalid("invalid lot allocation".into()));
                    }
                    if allocation.quantity_milli <= 0 {
                        return Err(SalesError::Invalid("invalid lot quantity".into()));
                    }
                    lots.push(lot_id.to_owned());
                    allocated = allocated
                        .checked_add(allocation.quantity_milli)
                        .ok_or_else(|| SalesError::Invalid("invalid lot quantity".into()))?;
                    wire_allocations.push(serde_json::json!({
                        "lotId": lot_id,
                        "quantity": qty_milli_text(allocation.quantity_milli),
                    }));
                }
                if !line.allocations.is_empty() && allocated != line.quantity_milli {
                    return Err(SalesError::Invalid(
                        "Lot quantities must equal the delivered quantity.".into(),
                    ));
                }
                wire_lines.push(serde_json::json!({
                    "lineId": line_id,
                    "quantity": qty_milli_text(line.quantity_milli),
                    "allocations": wire_allocations,
                }));
            }
            let body = match reason {
                Some(text) => serde_json::json!({
                    "completionMode": "goods",
                    "expectedVersion": expected_version,
                    "date": date,
                    "reason": text,
                    "lines": wire_lines,
                }),
                None => serde_json::json!({
                    "completionMode": "goods",
                    "expectedVersion": expected_version,
                    "date": date,
                    "lines": wire_lines,
                }),
            };
            let suffix = format!("/commerce/orders/{}/fulfill", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let receipt = fulfill_receipt_of(&data_of(&reply.body)?, id, expected_version, key)?;
            self.fulfill_readback(id, &receipt).await?;
            Ok(receipt)
        })
    }

    fn invoice_fulfillment<'a>(
        &'a self,
        fulfillment_id: &'a str,
        expected_version: i64,
        date: &'a str,
        due_date: &'a str,
        key: &'a str,
    ) -> Fut<'a, InvoiceReceipt> {
        Box::pin(async move {
            if fulfillment_id.is_empty() {
                return Err(SalesError::Invalid("fulfillment id is required".into()));
            }
            if !seg_ok(fulfillment_id) {
                return Err(SalesError::Invalid("invalid fulfillment id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let date = date.trim();
            if !valid_date(date) {
                return Err(SalesError::Invalid(
                    "Use an invoice date (YYYY-MM-DD).".into(),
                ));
            }
            let due_date = due_date.trim();
            if !valid_date(due_date) || due_date < date {
                return Err(SalesError::Invalid(
                    "Use a due date on or after the invoice date.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "date": date,
                "dueDate": due_date,
            });
            let suffix = format!("/commerce/fulfillments/{}/invoice", escape(fulfillment_id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let receipt = invoice_receipt_of(&data_of(&reply.body)?, key)?;
            self.invoice_readback(&receipt).await?;
            Ok(receipt)
        })
    }

    fn create_document<'a>(&'a self, input: &'a DocInput, key: &'a str) -> Fut<'a, DocReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = doc_body(input, None)?;
            let reply = self.post(
                "/commerce/orders",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = format!("order-{key}");
            let receipt = doc_receipt_of(&data_of(&reply.body)?, &want, 1)?;
            self.doc_readback(&receipt.id, input.kind.trim(), receipt.version).await?;
            Ok(receipt)
        })
    }

    fn update_document<'a>(
        &'a self,
        id: &'a str,
        input: &'a DocInput,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, DocReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = doc_body(input, Some(expected_version))?;
            let suffix = format!("/commerce/orders/{}", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = expected_version.checked_add(1).ok_or_else(|| {
                SalesError::Unavailable("document receipt version mismatch".into())
            })?;
            let receipt = doc_receipt_of(&data_of(&reply.body)?, id, want)?;
            self.doc_readback(&receipt.id, input.kind.trim(), receipt.version).await?;
            Ok(receipt)
        })
    }

    fn editor_options<'a>(&'a self) -> Fut<'a, EdView> {
        Box::pin(async move {
            let reply = self.get("/commerce/editor-options")?;
            ed_view_of(
                &data_of(&reply.body)?,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn pricing_workspace<'a>(&'a self) -> Fut<'a, PriceWorkspace> {
        Box::pin(async move {
            let reply = self.get("/sales/price-list-workspace")?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SalesError::Unavailable(error.to_string()))?;
            workspace_of(&root, self.context.as_ref().map(|held| held.company()))
        })
    }

    fn price_list_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PriceDetail>> {
        Box::pin(async move {
            if !id_like(id) {
                return Err(SalesError::Invalid("invalid price list id".into()));
            }
            let Some(context) = self.context.as_ref() else {
                return Err(SalesError::Invalid(
                    "price list context is required".into(),
                ));
            };
            let company = context.company().to_owned();
            if !id_like(&company) {
                return Err(SalesError::Invalid(
                    "price list context is required".into(),
                ));
            }
            if context.branch().is_some_and(|held| !held.is_empty())
                || context.department().is_some_and(|held| !held.is_empty())
            {
                return Err(SalesError::Forbidden);
            }
            let reply = self.get("/sales/price-list-workspace")?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SalesError::Unavailable(error.to_string()))?;
            price_detail_of(&root, id, &company)
        })
    }

    fn create_price_list<'a>(
        &'a self,
        input: &'a PriceInput,
        key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            if !price_key_ok(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = price_body(input, None)?;
            let reply = self.post(
                "/sales/pricing",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = format!("price-list-{key}");
            price_receipt_of(&data_of(&reply.body)?, &want, "draft", 1)
        })
    }

    fn update_price_list<'a>(
        &'a self,
        id: &'a str,
        input: &'a PriceInput,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("price list id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid price list id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !price_key_ok(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = price_body(input, Some(expected_version))?;
            let suffix = format!("/sales/pricing/{}/edit", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = expected_version.checked_add(1).ok_or_else(|| {
                SalesError::Unavailable("price-list receipt version mismatch".into())
            })?;
            price_receipt_of(&data_of(&reply.body)?, id, "draft", want)
        })
    }

    fn decide_price_list<'a>(
        &'a self,
        id: &'a str,
        act: PriceAct,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PriceReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("price list id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid price list id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !price_key_ok(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let reason = reason.trim();
            if !(5..=1000).contains(&reason.chars().count()) || !note_ok(reason, 1000) {
                return Err(SalesError::Invalid(
                    "Add a decision reason of 5 to 1,000 characters.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "action": act.as_str(),
                "reason": reason,
            });
            let suffix = format!("/sales/pricing/{}", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = expected_version.checked_add(1).ok_or_else(|| {
                SalesError::Unavailable("price-list receipt version mismatch".into())
            })?;
            let status = match act {
                PriceAct::Activate => "active",
                PriceAct::Cancel => "cancelled",
            };
            price_receipt_of(&data_of(&reply.body)?, id, status, want)
        })
    }

    fn service_view<'a>(&'a self) -> Fut<'a, SvcView> {
        Box::pin(async move {
            let reply = self.get("/commerce/sales-service-products")?;
            svc_view_of(
                &data_of(&reply.body)?,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn create_service_product<'a>(
        &'a self,
        input: &'a SvcInput,
        key: &'a str,
    ) -> Fut<'a, SvcReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = svc_body(input)?;
            let reply = self.post(
                "/commerce/sales-service-products",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            svc_receipt_of(&data_of(&reply.body)?, key)
        })
    }

    fn customer_workspace<'a>(&'a self) -> Fut<'a, CuView> {
        Box::pin(async move {
            let reply = self.get("/commerce")?;
            let company = self.context.as_ref().map(|held| held.company());
            cu_view_of(&data_of(&reply.body)?, company)
        })
    }

    fn customer_timeline<'a>(
        &'a self,
        id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, CustomerTimeline> {
        let id = id.to_owned();
        let cursor = cursor.map(str::to_owned);
        Box::pin(async move {
            if !tl_customer_ok(&id) {
                return Err(SalesError::Invalid(
                    "Choose a customer available in this workspace.".into(),
                ));
            }
            if let Some(value) = cursor.as_deref() {
                if !tl_cursor_ok(value) {
                    return Err(SalesError::Invalid(
                        "Restart this customer timeline to load history.".into(),
                    ));
                }
            }
            let suffix = format!(
                "/customers/{}/timeline{}",
                escape(&id),
                cursor_suffix(cursor.as_deref())
            );
            let reply = self.get(&suffix)?;
            tl_of(&data_of(&reply.body)?, &id)
        })
    }

    fn save_customer<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a CuInput,
        key: &'a str,
    ) -> Fut<'a, CuReceipt> {
        let id = id.map(str::to_owned);
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_command_key(&key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            if let Some(value) = &id {
                if !id_like(value) || input.expected_version.is_none() {
                    return Err(SalesError::Invalid(
                        "Refresh the customer before saving.".into(),
                    ));
                }
            } else if input.expected_version.is_some() {
                return Err(SalesError::Invalid(
                    "Refresh the customer before saving.".into(),
                ));
            }
            let body = cu_body(&input)?;
            let want_version = match input.expected_version {
                Some(version) => version.checked_add(1).ok_or_else(|| {
                    SalesError::Invalid("Refresh the customer before saving.".into())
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
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.clone()),
                ],
            )?;
            cu_receipt_of(&data_of(&reply.body)?, &want_id, want_version)
        })
    }

    fn customer_duplicate_detail<'a>(
        &'a self,
        review_id: &'a str,
    ) -> Fut<'a, Option<CuDupDetail>> {
        let review_id = review_id.to_owned();
        Box::pin(async move {
            if !id_like(&review_id) || review_id == "." || review_id == ".." {
                return Err(SalesError::Invalid(
                    "Choose a duplicate review available in this workspace.".into(),
                ));
            }
            let suffix = format!("/customer-duplicates?id={}", escape(&review_id));
            let Some(reply) =
                self.get_opt(&suffix, &["CUSTOMER_DUPLICATE_NOT_FOUND"])?
            else {
                return Ok(None);
            };
            let company = self.context.as_ref().map(|held| held.company());
            Ok(Some(cu_dup_detail_of(
                &data_of(&reply.body)?,
                &review_id,
                company,
            )?))
        })
    }

    fn customer_duplicate_workspace<'a>(&'a self) -> Fut<'a, CuDupView> {
        Box::pin(async move {
            let reply = self.get("/customer-duplicates")?;
            let company = self.context.as_ref().map(|held| held.company());
            cu_dup_view_of(&data_of(&reply.body)?, company)
        })
    }

    fn create_customer_duplicate<'a>(
        &'a self,
        input: &'a CuDupCreateInput,
        key: &'a str,
    ) -> Fut<'a, CuDupCreateReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_command_key(&key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = cu_dup_create_body(&input)?;
            let reply = self.post(
                "/customer-duplicates",
                &body,
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.clone()),
                ],
            )?;
            cu_dup_create_receipt_of(&data_of(&reply.body)?, &key)
        })
    }

    fn resolve_customer_duplicate<'a>(
        &'a self,
        input: &'a CuDupResolveInput,
        key: &'a str,
    ) -> Fut<'a, CuDupResolveReceipt> {
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            if !valid_command_key(&key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = cu_dup_resolve_body(&input)?;
            let reply = self.post(
                "/customer-duplicates",
                &body,
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.clone()),
                ],
            )?;
            cu_dup_resolve_receipt_of(&data_of(&reply.body)?, &input)
        })
    }

    fn customer_access_detail<'a>(
        &'a self,
        access_id: &'a str,
    ) -> Fut<'a, Option<CuAxDetail>> {
        let access_id = access_id.to_owned();
        Box::pin(async move {
            if !id_like(&access_id) || access_id == "." || access_id == ".." {
                return Err(SalesError::Invalid(
                    "Choose a customer access review available in this workspace.".into(),
                ));
            }
            let suffix = format!("/customer-access/{}/detail-history", escape(&access_id));
            let Some(reply) =
                self.get_opt(&suffix, &["CUSTOMER_ACCESS_NOT_FOUND"])?
            else {
                return Ok(None);
            };
            let company = self.context.as_ref().map(|held| held.company());
            Ok(Some(cu_ax_detail_of(
                &data_of(&reply.body)?,
                &access_id,
                company,
            )?))
        })
    }

    fn customer_identity_workspace<'a>(&'a self) -> Fut<'a, CuIxView> {
        Box::pin(async move {
            let reply = self.get("/customer-identity")?;
            let company = self.context.as_ref().map(|held| held.company());
            cu_ix_view_of(&data_of(&reply.body)?, company)
        })
    }

    fn customer_identity_decide<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CuIxDecideReceipt> {
        Box::pin(async move {
            if id.is_empty() || !id_like(id) {
                return Err(SalesError::Invalid(
                    "customer identity review id is required".into(),
                ));
            }
            if cu_ix_action_status(action).is_none() {
                return Err(SalesError::Invalid(
                    "choose a customer identity decision".into(),
                ));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid(
                    "refresh the customer identity review before deciding".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let reason = reason.trim();
            if !(3..=2000).contains(&reason.chars().count())
                || reason.chars().any(char::is_control)
            {
                return Err(SalesError::Invalid(
                    "record a decision reason of 3 to 2000 characters".into(),
                ));
            }
            let body = serde_json::json!({
                "id": id,
                "action": action,
                "expectedVersion": expected_version,
                "reason": reason,
            });
            let reply = self.post(
                "/customer-identity",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            cu_ix_decide_receipt_of(&data_of(&reply.body)?, id, action, expected_version)
        })
    }

    fn customer_access_revoke<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CuAxReceipt> {
        Box::pin(async move {
            if id.is_empty() || !id_like(id) {
                return Err(SalesError::Invalid(
                    "customer access review id is required".into(),
                ));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid(
                    "refresh the customer access review before revoking".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let reason = reason.trim();
            if !(3..=2000).contains(&reason.chars().count())
                || reason.chars().any(char::is_control)
            {
                return Err(SalesError::Invalid(
                    "record a revocation reason of 3 to 2000 characters".into(),
                ));
            }
            let body = serde_json::json!({
                "action": "revoke",
                "expectedVersion": expected_version,
                "reason": reason,
            });
            let suffix = format!("/customer-access/{}", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            cu_ax_revoke_receipt_of(&data_of(&reply.body)?, id, expected_version)
        })
    }

    fn customer_review_counts<'a>(&'a self) -> Fut<'a, CuReviews> {
        Box::pin(async move {
            let reply = self.get("/customer-reviews/counts")?;
            cu_reviews_of(&data_of(&reply.body)?)
        })
    }

    fn followup_workspace<'a>(&'a self, order_id: Option<&'a str>) -> Fut<'a, FuView> {
        Box::pin(async move {
            let suffix = match order_id {
                Some(value) => {
                    let held = value.trim();
                    if !fu_id_ok(held) {
                        return Err(SalesError::Invalid(
                            "linked quotation or order is required".into(),
                        ));
                    }
                    format!("/customer-followups?orderId={}", escape(held))
                }
                None => "/customer-followups".to_owned(),
            };
            let reply = self.get(&suffix)?;
            fu_view_of(&data_of(&reply.body)?, order_id.map(str::trim))
        })
    }

    fn followup_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<FuDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("follow-up id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid follow-up id".into()));
            }
            let suffix = format!("/customer-followups/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["CUSTOMER_FOLLOWUP_NOT_FOUND"])? else {
                return Ok(None);
            };
            Ok(Some(fu_detail_of(&data_of(&reply.body)?, id)?))
        })
    }

    fn marketing_candidate_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<MkcDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("candidate id is required".into()));
            }
            if !mkc_id_ok(id) {
                return Err(SalesError::Invalid("invalid candidate id".into()));
            }
            let suffix = format!("/marketing?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["MARKETING_CANDIDATE_NOT_FOUND"])? else {
                return Ok(None);
            };
            Ok(Some(mkc_detail_of(&data_of(&reply.body)?, id)?))
        })
    }

    fn create_followup<'a>(&'a self, input: &'a FuCreate, key: &'a str) -> Fut<'a, FuReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = fu_create_body(input)?;
            let reply = self.post(
                "/customer-followups",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            fu_receipt_of(&data_of(&reply.body)?, &format!("followup-{key}"), "open", 1)
        })
    }

    fn change_followup<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        input: &'a FuChange,
        key: &'a str,
    ) -> Fut<'a, FuReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("follow-up id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid follow-up id".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = fu_change_body(input, expected_version)?;
            let suffix = format!("/customer-followups/{}", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = expected_version.checked_add(1).ok_or_else(|| {
                SalesError::Unavailable("follow-up receipt version mismatch".into())
            })?;
            fu_receipt_of(&data_of(&reply.body)?, id, input.action.status(), want)
        })
    }

    fn order_notes<'a>(&'a self, order_id: &'a str) -> Fut<'a, NotesView> {
        Box::pin(async move {
            if order_id.is_empty() {
                return Err(SalesError::Invalid("order id is required".into()));
            }
            if !seg_ok(order_id) {
                return Err(SalesError::Invalid("invalid order id".into()));
            }
            let suffix = format!("/customer-notes?orderId={}", escape(order_id));
            let reply = self.get(&suffix)?;
            notes_view_of(
                &data_of(&reply.body)?,
                order_id,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn create_note<'a>(&'a self, input: &'a NtCreate, key: &'a str) -> Fut<'a, NtReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = nt_create_body(input)?;
            let reply = self.post(
                "/customer-notes",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            nt_receipt_of(
                &data_of(&reply.body)?,
                &format!("contact-{key}"),
                "active",
                1,
            )
        })
    }

    fn change_note<'a>(&'a self, input: &'a NtChange, key: &'a str) -> Fut<'a, NtReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = nt_change_body(input)?;
            let want = input
                .expected_version
                .checked_add(1)
                .ok_or_else(|| SalesError::Invalid("expected version is required".into()))?;
            let reply = self.post(
                "/customer-notes",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            nt_receipt_of(
                &data_of(&reply.body)?,
                input.id.trim(),
                input.action.status(),
                want,
            )
        })
    }

    fn sales_report<'a>(&'a self, filters: &'a RepFilters) -> Fut<'a, RepView> {
        Box::pin(async move {
            let suffix = rep_suffix(filters)?;
            let reply = self.get(&suffix)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| SalesError::Unavailable(error.to_string()))?;
            rep_view_of(&root, filters)
        })
    }

    fn sales_today<'a>(&'a self, filters: &'a TdFilters) -> Fut<'a, TdView> {
        Box::pin(async move {
            let suffix = td_suffix(filters)?;
            let reply = self.get(&suffix)?;
            td_view_of(&data_of(&reply.body)?)
        })
    }

    fn sales_pipeline<'a>(&'a self, filters: &'a PlFilters) -> Fut<'a, PlView> {
        Box::pin(async move {
            let suffix = pl_suffix(filters)?;
            let reply = self.get(&suffix)?;
            let company = self.context.as_ref().map(|held| held.company());
            let branch = self.context.as_ref().and_then(|held| held.branch());
            let department = self.context.as_ref().and_then(|held| held.department());
            pl_view_of(&data_of(&reply.body)?, filters, company, branch, department)
        })
    }

    fn create_lead<'a>(&'a self, input: &'a PlLeadIn, key: &'a str) -> Fut<'a, PlLeadReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            if let Some(branch) = self.context.as_ref().and_then(|held| held.branch()) {
                if branch != input.branch_id.trim() {
                    return Err(SalesError::Invalid(
                        "lead branch must match the workspace branch".into(),
                    ));
                }
            }
            let body = pl_lead_body(input)?;
            let reply = self.post(
                "/crm/leads",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            pl_create_receipt_of(&data_of(&reply.body)?, key)
        })
    }

    fn qualify_lead<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        input: &'a PlQualifyIn,
        key: &'a str,
    ) -> Fut<'a, PlLeadReceipt> {
        Box::pin(async move {
            if !pl_id_ok(id) || !seg_ok(id) {
                return Err(SalesError::Invalid("invalid lead id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            if !pl_id_ok(&input.customer_id) {
                return Err(SalesError::Invalid("qualify customer is required".into()));
            }
            if !pl_expected_value_ok(&input.expected_value) {
                return Err(SalesError::Invalid(
                    "expected value must be an amount with up to two decimals".into(),
                ));
            }
            if !valid_date(input.close_date.trim()) {
                return Err(SalesError::Invalid(
                    "close date must be a valid date".into(),
                ));
            }
            if !pl_bounded_text(&input.reason, 3, 2000) {
                return Err(SalesError::Invalid(
                    "qualification reason must be 3 to 2,000 characters".into(),
                ));
            }
            let body = serde_json::json!({
                "action": "qualify",
                "expectedVersion": expected_version,
                "customerId": input.customer_id,
                "expectedValue": input.expected_value,
                "closeDate": input.close_date.trim(),
                "reason": input.reason.trim(),
            });
            let suffix = format!("/crm/leads/{}/qualification/changes", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = expected_version
                .checked_add(1)
                .ok_or_else(|| SalesError::Unavailable("lead receipt version mismatch".into()))?;
            pl_lead_receipt_of(&data_of(&reply.body)?, id, want, true)
        })
    }

    fn change_lead<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        input: &'a PlLeadChange,
        key: &'a str,
    ) -> Fut<'a, PlLeadReceipt> {
        Box::pin(async move {
            if !pl_id_ok(id) || !seg_ok(id) {
                return Err(SalesError::Invalid("invalid lead id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            if !pl_bounded_text(&input.reason, 3, 2000) {
                return Err(SalesError::Invalid(
                    "lead change reason must be 3 to 2,000 characters".into(),
                ));
            }
            let mut body = serde_json::json!({
                "action": input.action.as_str(),
                "expectedVersion": expected_version,
                "reason": input.reason.trim(),
            });
            if input.action == PlLeadAct::Reassign {
                let owner = input.owner_id.as_deref().unwrap_or("");
                let due = input.due_date.as_deref().unwrap_or("");
                if !pl_id_ok(owner) || !valid_date(due.trim()) {
                    return Err(SalesError::Invalid(
                        "reassign owner and a valid due date are required".into(),
                    ));
                }
                body["ownerId"] = Value::String(owner.to_owned());
                body["dueDate"] = Value::String(due.trim().to_owned());
            }
            let suffix = format!("/crm/leads/{}/changes", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = expected_version
                .checked_add(1)
                .ok_or_else(|| SalesError::Unavailable("lead receipt version mismatch".into()))?;
            pl_lead_receipt_of(&pl_reply_of(&reply.body)?, id, want, false)
        })
    }

    fn change_opportunity<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        lead_version: i64,
        input: &'a PlOppIn,
        key: &'a str,
    ) -> Fut<'a, PlOppReceipt> {
        Box::pin(async move {
            if !pl_id_ok(id) || !seg_ok(id) {
                return Err(SalesError::Invalid("invalid lead id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version)
                || !(1..=MAX_SAFE_VERSION).contains(&lead_version)
            {
                return Err(SalesError::Invalid("expected versions are required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            if !pl_bounded_text(&input.reason, 3, 2000) {
                return Err(SalesError::Invalid(
                    "opportunity reason must be 3 to 2,000 characters".into(),
                ));
            }
            let mut body = serde_json::json!({
                "action": input.action.as_str(),
                "expectedVersion": expected_version,
                "leadVersion": lead_version,
                "reason": input.reason.trim(),
            });
            match input.action {
                PlOppAct::LinkQuote => {
                    let quote = input.quote_id.as_deref().unwrap_or("");
                    let version = input.quote_version.unwrap_or(0);
                    if !pl_id_ok(quote) || !(1..=MAX_SAFE_VERSION).contains(&version) {
                        return Err(SalesError::Invalid(
                            "link quote id and version are required".into(),
                        ));
                    }
                    body["quoteId"] = Value::String(quote.to_owned());
                    body["quoteVersion"] = Value::from(version);
                }
                PlOppAct::Win => {
                    let sales = input.sales_id.as_deref().unwrap_or("");
                    let version = input.sales_version.unwrap_or(0);
                    if !pl_id_ok(sales) || !(1..=MAX_SAFE_VERSION).contains(&version) {
                        return Err(SalesError::Invalid(
                            "win sales order id and version are required".into(),
                        ));
                    }
                    body["salesId"] = Value::String(sales.to_owned());
                    body["salesVersion"] = Value::from(version);
                }
                PlOppAct::WinPms => {
                    let reservation = input.reservation_id.as_deref().unwrap_or("");
                    let property = input.property_id.as_deref().unwrap_or("");
                    if !pl_id_ok(reservation) || !pl_id_ok(property) {
                        return Err(SalesError::Invalid(
                            "win reservation and property are required".into(),
                        ));
                    }
                    body["reservationId"] = Value::String(reservation.to_owned());
                    body["propertyId"] = Value::String(property.to_owned());
                }
                PlOppAct::Lose => {
                    let loss = input.loss_reason.as_deref().unwrap_or("other");
                    if !PL_LOSS_REASONS.contains(&loss) {
                        return Err(SalesError::Invalid(
                            "opportunity loss reason is invalid".into(),
                        ));
                    }
                    body["lossReason"] = Value::String(loss.to_owned());
                }
                PlOppAct::Negotiate | PlOppAct::Reopen => {}
            }
            let suffix = format!("/crm/leads/{}/opportunity/changes", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let want = expected_version.checked_add(1).ok_or_else(|| {
                SalesError::Unavailable("opportunity receipt version mismatch".into())
            })?;
            let want_lead = lead_version.checked_add(1).ok_or_else(|| {
                SalesError::Unavailable("opportunity receipt lead version mismatch".into())
            })?;
            pl_opp_receipt_of(
                &pl_reply_of(&reply.body)?,
                id,
                want,
                want_lead,
                input.action.stage(),
            )
        })
    }

    fn posting_view<'a>(&'a self) -> Fut<'a, PsView> {
        Box::pin(async move {
            let reply = self.get("/commerce/sales-posting-setup")?;
            ps_view_of(
                &data_of(&reply.body)?,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn create_ps_chart<'a>(&'a self, input: &'a PsChartIn, key: &'a str) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = ps_chart_body(input)?;
            let reply = self.post(
                "/commerce/sales-posting-setup/charts",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            ps_chart_receipt_of(
                &data_of(&reply.body)?,
                input,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn create_ps_account<'a>(&'a self, input: &'a PsAccountIn, key: &'a str) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = ps_account_body(input)?;
            let reply = self.post(
                "/commerce/sales-posting-setup/accounts",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            ps_account_receipt_of(
                &data_of(&reply.body)?,
                input,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn create_ps_period<'a>(&'a self, input: &'a PsPeriodIn, key: &'a str) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = ps_period_body(input)?;
            let reply = self.post(
                "/commerce/sales-posting-setup/periods",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            ps_period_receipt_of(
                &data_of(&reply.body)?,
                input,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn confirm_ps_rate<'a>(&'a self, input: &'a PsRateIn, key: &'a str) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = ps_rate_body(input)?;
            let reply = self.post(
                "/commerce/sales-posting-setup/rates",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            ps_rate_receipt_of(&data_of(&reply.body)?, input)
        })
    }

    fn prepare_ps_defaults<'a>(
        &'a self,
        input: &'a PsDefaultsIn,
        key: &'a str,
    ) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = ps_defaults_body(input)?;
            let reply = self.post(
                "/commerce/sales-posting-setup/defaults",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            ps_defaults_receipt_of(&data_of(&reply.body)?, key)
        })
    }

    fn decide_ps_default<'a>(
        &'a self,
        id: &'a str,
        input: &'a PsDecideIn,
        key: &'a str,
    ) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            let held = id.trim();
            if !id_like(held) {
                return Err(SalesError::Invalid("sales defaults id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = ps_decide_body(input)?;
            let suffix = format!(
                "/commerce/sales-posting-setup/defaults/{}/decide",
                escape(held)
            );
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            ps_decide_receipt_of(&data_of(&reply.body)?, held, input)
        })
    }

    fn goods_posting_view<'a>(&'a self) -> Fut<'a, GdView> {
        Box::pin(async move {
            let reply = self.get("/commerce/sales-goods-posting-setup")?;
            gd_view_of(
                &data_of(&reply.body)?,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn init_goods_posting<'a>(&'a self, input: &'a GdIn, key: &'a str) -> Fut<'a, PsReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = gd_body(input)?;
            let reply = self.post(
                "/commerce/sales-goods-posting-setup",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            gd_receipt_of(
                &data_of(&reply.body)?,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn initial_view<'a>(
        &'a self,
        warehouse_id: Option<&'a str>,
        product_id: Option<&'a str>,
        count_date: Option<&'a str>,
    ) -> Fut<'a, IsView> {
        Box::pin(async move {
            let mut suffix = "/stock-counts/initial-physical".to_owned();
            let mut first = true;
            let push = |suffix: &mut String, first: &mut bool, name: &str, value: &str| {
                suffix.push(if *first { '?' } else { '&' });
                *first = false;
                suffix.push_str(name);
                suffix.push('=');
                suffix.push_str(&escape(value));
            };
            if let Some(held) = warehouse_id {
                let held = is_seed_id(held)?;
                push(&mut suffix, &mut first, "warehouseId", &held);
            }
            if let Some(held) = product_id {
                let held = is_seed_id(held)?;
                push(&mut suffix, &mut first, "productId", &held);
            }
            if let Some(held) = count_date {
                let held = held.trim();
                if !valid_date(held) {
                    return Err(SalesError::Invalid("Use a valid count date.".into()));
                }
                push(&mut suffix, &mut first, "countDate", held);
            }
            let reply = self.get(&suffix)?;
            is_view_of(
                &data_of(&reply.body)?,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn initial_record<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IsView>> {
        Box::pin(async move {
            let held = is_count_id(id)?;
            let suffix = format!("/stock-counts/initial-physical/{}", escape(&held));
            let Some(reply) = self.get_opt(&suffix, &["COUNT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let view = is_view_of(
                &data_of(&reply.body)?,
                self.context.as_ref().map(|held| held.company()),
            )?;
            match &view.record {
                Some(record) if record.id == held => Ok(Some(view)),
                None if !view.available => Ok(Some(view)),
                _ => Ok(None),
            }
        })
    }

    fn capture_initial_seed<'a>(
        &'a self,
        input: &'a IsSeedIn,
        key: &'a str,
    ) -> Fut<'a, IsSeedReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = is_seed_body(input)?;
            let reply = self.post(
                "/stock-counts/initial-physical",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            is_seed_receipt_of(
                &data_of(&reply.body)?,
                input,
                key,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn transition_initial<'a>(
        &'a self,
        id: &'a str,
        action: IsAct,
        input: &'a IsTransitionIn,
        key: &'a str,
    ) -> Fut<'a, IsReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let held = is_count_id(id)?;
            let body = is_transition_body(input)?;
            let suffix = format!(
                "/stock-counts/initial-physical/{}/{}",
                escape(&held),
                action.as_str()
            );
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            is_receipt_of(
                &data_of(&reply.body)?,
                &held,
                action,
                input.expected_version,
            )
        })
    }

    fn create_initial_warehouse<'a>(
        &'a self,
        input: &'a IsWarehouseIn,
        key: &'a str,
    ) -> Fut<'a, IsMasterReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = is_warehouse_body(input)?;
            let reply = self.post(
                "/commerce/warehouses",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            is_master_receipt_of(&data_of(&reply.body)?, "warehouses", key)
        })
    }

    fn create_initial_product<'a>(
        &'a self,
        input: &'a IsProductIn,
        key: &'a str,
    ) -> Fut<'a, IsMasterReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = is_product_body(input)?;
            let reply = self.post(
                "/commerce/products",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            is_master_receipt_of(&data_of(&reply.body)?, "products", key)
        })
    }

    fn update_notification_settings<'a>(
        &'a self,
        expected_version: i64,
        adapter: CnAdapter,
        key: &'a str,
    ) -> Fut<'a, CnSettingsReceipt> {
        Box::pin(async move {
            if !(0..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "adapter": adapter.as_str(),
            });
            let reply = self.post(
                "/customer-notifications/settings",
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            cn_settings_receipt_of(
                &data_of(&reply.body)?,
                expected_version,
                self.context.as_ref().map(|held| held.company()),
            )
        })
    }

    fn queue_notification<'a>(
        &'a self,
        fulfillment_id: &'a str,
        expected_version: i64,
        note: &'a str,
        key: &'a str,
    ) -> Fut<'a, CnReceipt> {
        Box::pin(async move {
            if fulfillment_id.is_empty() {
                return Err(SalesError::Invalid("fulfillment id is required".into()));
            }
            if !seg_ok(fulfillment_id) {
                return Err(SalesError::Invalid("invalid fulfillment id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let note = note.trim();
            if !(3..=500).contains(&note.chars().count()) {
                return Err(SalesError::Invalid(
                    "Add a delivery update of 3 to 500 characters.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "note": note,
            });
            let suffix = format!("/fulfillments/{}/notify", escape(fulfillment_id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            cn_receipt_of(&data_of(&reply.body)?, None, 0)
        })
    }

    fn retry_notification<'a>(
        &'a self,
        notification_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, CnReceipt> {
        Box::pin(async move {
            if notification_id.is_empty() {
                return Err(SalesError::Invalid(
                    "customer notification id is required".into(),
                ));
            }
            if !seg_ok(notification_id) {
                return Err(SalesError::Invalid(
                    "invalid customer notification id".into(),
                ));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
            });
            let suffix = format!("/customer-notifications/{}/retry", escape(notification_id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            cn_receipt_of(
                &data_of(&reply.body)?,
                Some(notification_id),
                expected_version,
            )
        })
    }

    fn reconcile_notification<'a>(
        &'a self,
        notification_id: &'a str,
        expected_version: i64,
        attempt_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CnReconcileReceipt> {
        Box::pin(async move {
            if notification_id.is_empty() {
                return Err(SalesError::Invalid(
                    "customer notification id is required".into(),
                ));
            }
            if !seg_ok(notification_id) {
                return Err(SalesError::Invalid(
                    "invalid customer notification id".into(),
                ));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let attempt_id = attempt_id.trim();
            if attempt_id.is_empty()
                || attempt_id.chars().count() > 256
                || attempt_id.chars().any(char::is_control)
            {
                return Err(SalesError::Invalid(
                    "provider attempt id is required".into(),
                ));
            }
            let reason = reason.trim();
            if !(5..=1000).contains(&reason.chars().count()) {
                return Err(SalesError::Invalid(
                    "Add a review reason of 5 to 1,000 characters.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "attemptId": attempt_id,
                "reason": reason,
            });
            let suffix = format!(
                "/customer-notifications/{}/reconcile",
                escape(notification_id)
            );
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            cn_reconcile_receipt_of(&data_of(&reply.body)?, notification_id, expected_version)
        })
    }

    fn request_return<'a>(
        &'a self,
        fulfillment_id: &'a str,
        input: &'a RtRequestIn,
        key: &'a str,
    ) -> Fut<'a, RtReceipt> {
        Box::pin(async move {
            if fulfillment_id.is_empty() {
                return Err(SalesError::Invalid("fulfillment id is required".into()));
            }
            if !seg_ok(fulfillment_id) {
                return Err(SalesError::Invalid("invalid fulfillment id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&input.expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let date = input.date.trim();
            if !valid_date(date) {
                return Err(SalesError::Invalid(
                    "Use a return date (YYYY-MM-DD).".into(),
                ));
            }
            let reason = input.reason.trim();
            if !(3..=500).contains(&reason.chars().count()) {
                return Err(SalesError::Invalid(
                    "Add a return reason of 3 to 500 characters.".into(),
                ));
            }
            if input.lines.is_empty() || input.lines.len() > 20 {
                return Err(SalesError::Invalid(
                    "return at least one fulfillment line".into(),
                ));
            }
            let mut seen: Vec<String> = Vec::with_capacity(input.lines.len());
            let mut wire_lines = Vec::with_capacity(input.lines.len());
            for line in &input.lines {
                let line_id = line.line_id.trim();
                if line_id.is_empty()
                    || line_id.len() > 200
                    || seen.iter().any(|held| held == line_id)
                {
                    return Err(SalesError::Invalid("invalid fulfillment line".into()));
                }
                seen.push(line_id.to_owned());
                if line.quantity_milli <= 0 {
                    return Err(SalesError::Invalid("invalid return quantity".into()));
                }
                let condition = line.condition.trim();
                if !["unopened", "damaged", "unknown"].contains(&condition) {
                    return Err(SalesError::Invalid("invalid item condition".into()));
                }
                let condition_note = line.condition_note.trim();
                if condition_note.chars().count() > 500 {
                    return Err(SalesError::Invalid(
                        "Keep the condition note to 500 characters or fewer.".into(),
                    ));
                }
                let quality_due_date = line.quality_due_date.trim();
                if !quality_due_date.is_empty() && !valid_date(quality_due_date) {
                    return Err(SalesError::Invalid(
                        "Use a quality review date (YYYY-MM-DD).".into(),
                    ));
                }
                if line.allocations.len() > 200 {
                    return Err(SalesError::Invalid("invalid lot allocation".into()));
                }
                let mut lots: Vec<String> = Vec::with_capacity(line.allocations.len());
                let mut allocated: i64 = 0;
                let mut wire_allocations = Vec::with_capacity(line.allocations.len());
                for allocation in &line.allocations {
                    let lot_id = allocation.lot_id.trim();
                    if lot_id.is_empty()
                        || lot_id.len() > 200
                        || lots.iter().any(|held| held == lot_id)
                    {
                        return Err(SalesError::Invalid("invalid lot allocation".into()));
                    }
                    if allocation.quantity_milli <= 0 {
                        return Err(SalesError::Invalid("invalid lot quantity".into()));
                    }
                    lots.push(lot_id.to_owned());
                    allocated = allocated
                        .checked_add(allocation.quantity_milli)
                        .ok_or_else(|| SalesError::Invalid("invalid lot quantity".into()))?;
                    wire_allocations.push(serde_json::json!({
                        "lotId": lot_id,
                        "quantity": qty_milli_text(allocation.quantity_milli),
                    }));
                }
                if !line.allocations.is_empty() && allocated != line.quantity_milli {
                    return Err(SalesError::Invalid(
                        "Lot quantities must equal the returned quantity.".into(),
                    ));
                }
                wire_lines.push(serde_json::json!({
                    "lineId": line_id,
                    "quantity": qty_milli_text(line.quantity_milli),
                    "allocations": wire_allocations,
                    "condition": condition,
                    "conditionNote": condition_note,
                    "qualityDueDate": quality_due_date,
                }));
            }
            let body = serde_json::json!({
                "expectedVersion": input.expected_version,
                "date": date,
                "reason": reason,
                "lines": wire_lines,
            });
            let suffix = format!("/commerce/fulfillments/{}/returns", escape(fulfillment_id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            rt_request_receipt_of(&data_of(&reply.body)?, key)
        })
    }

    fn decide_return<'a>(
        &'a self,
        id: &'a str,
        act: RtAct,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RtDecideReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("return id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid return id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let reason = reason.trim();
            if !(3..=500).contains(&reason.chars().count()) {
                return Err(SalesError::Invalid(
                    "Add a decision reason of 3 to 500 characters.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason,
            });
            let suffix = format!("/commerce/returns/{}/{}", escape(id), act.as_str());
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            rt_decide_receipt_of(&data_of(&reply.body)?, id, act, expected_version)
        })
    }

    fn complete_return<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        fx_gain_account_id: Option<&'a str>,
        fx_loss_account_id: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, RtCompleteReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("return id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid return id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let fx_text = |value: Option<&str>| -> Result<Option<String>, SalesError> {
                match value {
                    None => Ok(None),
                    Some(text) => {
                        let held = text.trim();
                        if held.is_empty()
                            || held.chars().count() > 180
                            || held.chars().any(char::is_control)
                        {
                            return Err(SalesError::Invalid("FX account id is invalid.".into()));
                        }
                        Ok(Some(held.to_owned()))
                    }
                }
            };
            let gain = fx_text(fx_gain_account_id)?;
            let loss = fx_text(fx_loss_account_id)?;
            let mut object = serde_json::Map::new();
            object.insert("expectedVersion".to_owned(), Value::from(expected_version));
            if let Some(held) = gain {
                object.insert("fxGainAccountId".to_owned(), Value::String(held));
            }
            if let Some(held) = loss {
                object.insert("fxLossAccountId".to_owned(), Value::String(held));
            }
            let body = Value::Object(object);
            let suffix = format!("/commerce/returns/{}/complete", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            rt_complete_receipt_of(&data_of(&reply.body)?, id, expected_version)
        })
    }

    fn return_lines<'a>(&'a self, order_id: &'a str) -> Fut<'a, Vec<RtLine>> {
        Box::pin(async move {
            let order_id = order_id.trim();
            if !id_like(order_id) {
                return Err(SalesError::Invalid("invalid sales order id".into()));
            }
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            if !company.is_some_and(|value| id_like(&value)) {
                return Err(SalesError::Invalid("company context is required".into()));
            }
            let reply = self.get_with_extra("/commerce/return-lines", &[], Some(order_id))?;
            rt_lines_of(&data_of(&reply.body)?)
        })
    }

    fn order_fulfillments<'a>(&'a self, order_id: &'a str) -> Fut<'a, Vec<FulRead>> {
        Box::pin(async move {
            if order_id.is_empty() {
                return Err(SalesError::Invalid("sales order id is required".into()));
            }
            if !seg_ok(order_id) {
                return Err(SalesError::Invalid("invalid sales document id".into()));
            }
            let suffix = format!("/commerce/orders/{}/fulfillments", escape(order_id));
            let reply = self.get(&suffix)?;
            ful_reads_of(&data_of(&reply.body)?, order_id)
        })
    }

    fn invoice_facts<'a>(&'a self, id: &'a str) -> Fut<'a, Option<StInvoice>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("invoice id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid invoice id".into()));
            }
            let suffix = format!("/finance/invoices/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["INVOICE_NOT_FOUND"])? else {
                return Ok(None);
            };
            Ok(Some(st_invoice_of(&data_of(&reply.body)?, id)?))
        })
    }

    fn settle_invoice<'a>(
        &'a self,
        id: &'a str,
        input: &'a StSettleIn,
        key: &'a str,
    ) -> Fut<'a, StReceipt> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SalesError::Invalid("invoice id is required".into()));
            }
            if !seg_ok(id) {
                return Err(SalesError::Invalid("invalid invoice id".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&input.expected_version) {
                return Err(SalesError::Invalid("expected version is required".into()));
            }
            if !valid_command_key(key) {
                return Err(SalesError::Invalid("idempotency key is required".into()));
            }
            let date = input.date.trim();
            if !valid_date(date) {
                return Err(SalesError::Invalid(
                    "Use a payment date (YYYY-MM-DD).".into(),
                ));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&input.amount_minor) {
                return Err(SalesError::Invalid("Enter an amount above zero.".into()));
            }
            let reference = input.reference.trim();
            if !(2..=100).contains(&reference.chars().count()) {
                return Err(SalesError::Invalid(
                    "Add a payment reference of 2 to 100 characters.".into(),
                ));
            }
            let period_id = st_opt_id(&input.period_id)?;
            let bank_account_id = st_opt_id(&input.bank_account_id)?;
            let payment_slip_id = st_opt_id(&input.payment_slip_id)?;
            if input.attachment_set_ids.len() > 10 {
                return Err(SalesError::Invalid("invalid attachment set".into()));
            }
            let mut seen: Vec<String> = Vec::with_capacity(input.attachment_set_ids.len());
            let mut attachment_set_ids = Vec::with_capacity(input.attachment_set_ids.len());
            for held in &input.attachment_set_ids {
                let text = held.trim();
                if text.is_empty()
                    || text.chars().count() > 180
                    || text.chars().any(char::is_control)
                    || seen.iter().any(|seen| seen == text)
                {
                    return Err(SalesError::Invalid("invalid attachment set".into()));
                }
                seen.push(text.to_owned());
                attachment_set_ids.push(text.to_owned());
            }
            let mut object = serde_json::Map::new();
            if let Some(held) = period_id {
                object.insert("periodId".to_owned(), Value::String(held));
            }
            if let Some(held) = bank_account_id {
                object.insert("bankAccountId".to_owned(), Value::String(held));
            }
            if let Some(held) = payment_slip_id {
                object.insert("paymentSlipId".to_owned(), Value::String(held));
            }
            if !attachment_set_ids.is_empty() {
                object.insert(
                    "attachmentSetIds".to_owned(),
                    Value::Array(attachment_set_ids.into_iter().map(Value::String).collect()),
                );
            }
            object.insert(
                "expectedVersion".to_owned(),
                Value::from(input.expected_version),
            );
            object.insert("date".to_owned(), Value::String(date.to_owned()));
            object.insert(
                "amount".to_owned(),
                Value::String(minor_text(input.amount_minor)),
            );
            object.insert("reference".to_owned(), Value::String(reference.to_owned()));
            let body = Value::Object(object);
            let suffix = format!("/commerce/invoices/{}/settle", escape(id));
            let reply = self.post(
                &suffix,
                &body.to_string(),
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            st_receipt_of(&data_of(&reply.body)?, key)
        })
    }

    fn ecommerce_cart<'a>(
        &'a self,
        id: &'a str,
        expected_version: Option<i64>,
    ) -> Fut<'a, Option<EcCart>> {
        Box::pin(async move {
            if !cart_id_like(id) {
                return Err(SalesError::Invalid("invalid ecommerce cart id".into()));
            }
            if expected_version
                .is_some_and(|held| !(1..=MAX_SAFE_VERSION).contains(&held))
            {
                return Err(SalesError::Invalid("invalid ecommerce cart version".into()));
            }
            let Some(context) = self.context.as_ref() else {
                return Err(SalesError::Invalid(
                    "ecommerce cart context is required".into(),
                ));
            };
            let actor = self.context_user.as_deref().filter(|id| cart_id_like(id))
                .ok_or(SalesError::Forbidden)?;
            if !cart_id_like(context.company()) {
                return Err(SalesError::Forbidden);
            }
            let suffix = format!("/ecommerce/carts/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["CART_NOT_FOUND"])? else {
                return Ok(None);
            };
            let envelope: Value = serde_json::from_str(&reply.body)
                .map_err(|_| SalesError::Unavailable("malformed ecommerce cart".into()))?;
            let (branch, department) = ec_verified_org(&envelope["context"], context, actor)?;
            Ok(Some(ec_cart_of(
                &envelope["data"],
                id,
                Some(context.company()),
                branch,
                department,
                expected_version,
            )?))
        })
    }

    fn ecommerce_workspace_carts<'a>(&'a self) -> Fut<'a, Vec<EcCartSummary>> {
        Box::pin(async move {
            let Some(context) = self.context.as_ref() else {
                return Err(SalesError::Invalid(
                    "ecommerce workspace context is required".into(),
                ));
            };
            let company = context.company().to_owned();
            let branch = context.branch().map(str::to_owned);
            let department = context.department().map(str::to_owned);
            if !id_like(&company) {
                return Err(SalesError::Invalid(
                    "ecommerce workspace context is required".into(),
                ));
            }
            let reply = self.post("/ecommerce/lane39-workspace-lists", "{}", &[])?;
            ec_carts_of(
                &reply.body,
                &company,
                branch.as_deref(),
                department.as_deref(),
            )
        })
    }

    fn ecommerce_listing<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EcListing>> {
        Box::pin(async move {
            if !id_like(id) {
                return Err(SalesError::Invalid("invalid ecommerce listing id".into()));
            }
            let Some(context) = self.context.as_ref() else {
                return Err(SalesError::Invalid(
                    "ecommerce listing context is required".into(),
                ));
            };
            let company = context.company().to_owned();
            if !id_like(&company) {
                return Err(SalesError::Invalid(
                    "ecommerce listing context is required".into(),
                ));
            }
            let reply = self.post("/ecommerce/lane39-workspace-rows", "{}", &[])?;
            ec_listing_lookup(&reply.body, id, &company)
        })
    }

    fn ecommerce_channel<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EcChannel>> {
        Box::pin(async move {
            if !id_like(id) {
                return Err(SalesError::Invalid("invalid ecommerce channel id".into()));
            }
            let Some(context) = self.context.as_ref() else {
                return Err(SalesError::Invalid(
                    "ecommerce channel context is required".into(),
                ));
            };
            let company = context.company().to_owned();
            let branch = context.branch().map(str::to_owned);
            let department = context.department().map(str::to_owned);
            if !id_like(&company) {
                return Err(SalesError::Invalid(
                    "ecommerce channel context is required".into(),
                ));
            }
            let reply = self.post("/ecommerce/lane39-workspace-lists", "{}", &[])?;
            ec_channel_lookup(
                &reply.body,
                id,
                &company,
                branch.as_deref(),
                department.as_deref(),
            )
        })
    }

    fn checked_out_cart_order<'a>(&'a self, cart: &'a EcCart) -> Fut<'a, EcCheckout> {
        Box::pin(async move { self.read_cart_order(cart, None) })
    }
    fn submit_ecommerce_cart<'a>(
        &'a self,
        cart: &'a EcCart,
        order_date: &'a str,
        due_date: &'a str,
    ) -> Fut<'a, (EcCart, EcCheckout)> {
        Box::pin(async move {
            let (context, actor) = self.cart_actor(cart)?;
            if !cart_id_like(&cart.id)
                || cart.status != "open"
                || cart.lines.is_empty()
                || !(1..MAX_SAFE_VERSION).contains(&cart.version)
                || !valid_date(order_date)
                || !valid_date(due_date)
                || due_date < order_date
            {
                return Err(SalesError::Invalid("Check the open cart and order dates.".into()));
            }
            let current = self.ecommerce_cart(&cart.id, Some(cart.version)).await?;
            if current.as_ref() != Some(cart) {
                return Err(SalesError::Conflict("Refresh the cart before checkout.".into()));
            }
            let body = serde_json::json!({
                "entity": "checkout",
                "cartId": cart.id,
                "expectedVersion": cart.version,
                "orderDate": order_date,
                "dueDate": due_date,
            });
            let key = erpx_client::wire::command_key(
                "ecommerce.checkout",
                &[
                    &self.slug,
                    context.company(),
                    context.assignment(),
                    actor,
                    &cart.id,
                    &cart.version.to_string(),
                    order_date,
                    due_date,
                ],
            );
            let reply = self.post(
                "/ecommerce",
                &body.to_string(),
                &[
                    ("content-type".into(), "application/json".into()),
                    ("idempotency-key".into(), key),
                ],
            );
            let unknown = || SalesError::Unavailable(
                "Checkout could not be verified. Refresh the cart before changing the order.".into(),
            );
            let id = format!("ecommerce-checkout-{}", cart.id);
            let conflicting_receipt = match reply {
                Ok(reply) => {
                    let envelope: Value = serde_json::from_str(&reply.body).unwrap_or(Value::Null);
                    let receipt = &envelope["data"];
                    let scope = &envelope["context"];
                    scope["companyId"].as_str().is_some_and(|value| value != context.company())
                        || scope["userId"].as_str().is_some_and(|value| value != actor)
                        || receipt["id"].as_str().is_some_and(|value| value != id)
                        || receipt["status"].as_str().is_some_and(|value| value != "submitted")
                        || receipt["version"].as_i64().is_some_and(|value| value != 1)
                }
                Err(SalesError::Unavailable(_)) => false,
                Err(reason) => return Err(reason),
            };
            let persisted = self.ecommerce_cart(&cart.id, Some(cart.version + 1)).await?
                .ok_or_else(unknown)?;
            let mut expected = cart.clone();
            expected.status = "checked_out".into();
            expected.version += 1;
            if persisted != expected || conflicting_receipt {
                return Err(unknown());
            }
            let checkout = self.read_cart_order(&persisted, Some((order_date, due_date)))?;
            Ok((persisted, checkout))
        })
    }
    fn ecommerce_checkout<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EcCheckout>> {
        Box::pin(async move {
            if !cart_id_like(id) {
                return Err(SalesError::Invalid("invalid ecommerce checkout id".into()));
            }
            let Some(context) = self.context.as_ref() else {
                return Err(SalesError::Invalid(
                    "ecommerce checkout context is required".into(),
                ));
            };
            let company = context.company().to_owned();
            let branch = context.branch().map(str::to_owned);
            let department = context.department().map(str::to_owned);
            if !cart_id_like(&company)
                || branch
                    .as_deref()
                    .is_some_and(|held| !cart_id_like(held))
                || department
                    .as_deref()
                    .is_some_and(|held| !cart_id_like(held))
            {
                return Err(SalesError::Invalid(
                    "ecommerce checkout context is required".into(),
                ));
            }
            let suffix = format!("/ecommerce/checkouts/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["CHECKOUT_NOT_FOUND"])? else {
                return Ok(None);
            };
            Ok(Some(ec_checkout_of(
                &reply.body,
                id,
                branch.as_deref(),
                department.as_deref(),
            )?))
        })
    }
}

impl<T: Transport> HttpSalesPort<T> {
    fn cart_actor(&self, cart: &EcCart) -> Result<(&Context, &str), SalesError> {
        let context = self.context.as_ref().ok_or(SalesError::Forbidden)?;
        if !cart_id_like(context.company())
            || context.company() != cart.company_id
            || !cart_id_like(&cart.branch_id)
            || cart.department_id.as_deref().is_some_and(|id| !cart_id_like(id))
        {
            return Err(SalesError::Forbidden);
        }
        let actor = self.context_user.as_deref().filter(|user| cart_id_like(user))
            .ok_or(SalesError::Forbidden)?;
        Ok((context, actor))
    }

    fn read_cart_order(
        &self,
        cart: &EcCart,
        dates: Option<(&str, &str)>,
    ) -> Result<EcCheckout, SalesError> {
        let (context, actor) = self.cart_actor(cart)?;
        let unknown = || SalesError::Unavailable("The sales order could not be verified.".into());
        if !cart_id_like(&cart.id) || cart.status != "checked_out" || !(2..=MAX_SAFE_VERSION).contains(&cart.version) {
            return Err(unknown());
        }
        let id = format!("ecommerce-checkout-{}", cart.id);
        let detail = self.get_opt(&format!("/ecommerce?id={}", escape(&id)), &["CHECKOUT_NOT_FOUND"])?
            .ok_or_else(unknown)?;
        let envelope: Value = serde_json::from_str(&detail.body).map_err(|_| unknown())?;
        let (branch, department) = ec_verified_org(&envelope["context"], context, actor)?;
        let data = &envelope["data"];
        let checkout = ec_checkout_of(
            &serde_json::json!({"checkout": data["checkout"]}).to_string(),
            &id,
            branch,
            department,
        )?;
        let order = &data["order"]["order"];
        if checkout.cart_id != cart.id
            || checkout.cart_version != cart.version - 1
            || checkout.channel_id != cart.channel_id
            || checkout.party_id != cart.party_id
            || checkout.warehouse_id != cart.warehouse_id
            || checkout.branch_id != cart.branch_id
            || checkout.department_id != cart.department_id
            || checkout.status != checkout.order_state
            || checkout.sales_order_id != format!("order-ecommerce-order-{}", cart.id)
            || actor != checkout.created_by
            || order["id"].as_str() != Some(checkout.sales_order_id.as_str())
            || order["company_id"].as_str() != Some(context.company())
            || order["branch_id"].as_str() != Some(cart.branch_id.as_str())
            || null_text(order, "department_id") != Some(cart.department_id.clone())
            || order["party_id"].as_str() != Some(cart.party_id.as_str())
            || order["warehouse_id"].as_str() != Some(cart.warehouse_id.as_str())
            || order["currency"].as_str() != Some(cart.currency.as_str())
            || order["kind"] != "sales"
            || order["state"].as_str() != Some(checkout.order_state.as_str())
            || order["number"].as_str() != Some(checkout.number.as_str())
            || order["version"] != checkout.sales_order_version
            || order["created_by"].as_str() != Some(actor)
            || dates.is_some_and(|(order_date, due_date)| {
                checkout.status != "submitted"
                    || checkout.version != 1
                    || order["order_date"] != order_date
                    || order["due_date"] != due_date
            })
        {
            return Err(unknown());
        }
        Ok(checkout)
    }

    async fn get_detail(
        &self,
        id: &str,
        kind: &str,
        missing: &str,
    ) -> Result<Option<Detail>, SalesError> {
        if id.is_empty() {
            return Err(SalesError::Invalid(missing.into()));
        }
        if !seg_ok(id) {
            return Err(SalesError::Invalid("invalid sales document id".into()));
        }
        let suffix = format!("/commerce/orders/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["ORDER_NOT_FOUND"])? else {
            return Ok(None);
        };
        detail_of(
            &data_of(&reply.body)?,
            kind,
            id,
            self.context.as_ref().map(|held| held.company()),
            self.context.as_ref().and_then(|held| held.branch()),
            self.context.as_ref().and_then(|held| held.department()),
        )
    }

    async fn transition_readback(
        &self,
        id: &str,
        action: Action,
        receipt: &Receipt,
    ) -> Result<(), SalesError> {
        let unknown = || {
            SalesError::Unavailable(
                "transition acknowledged but readback outcome unknown; retry with the same idempotency key"
                    .into(),
            )
        };
        for kind in ["sales", "quote"] {
            match self.get_detail(id, kind, "sales order id is required").await {
                Ok(Some(detail)) => {
                    let approval_ok = action != Action::Approve
                        || (detail.approved_by.is_some()
                            && (!detail.discount_approval_required
                                || (detail.discount_approved_by.is_some()
                                    && detail.discount_approved_at.is_some())));
                    return if detail.doc.id == receipt.id
                        && detail.doc.state == receipt.state
                        && detail.version == receipt.version
                        && approval_ok
                    {
                        Ok(())
                    } else {
                        Err(unknown())
                    };
                }
                Ok(None) => {}
                Err(_) => return Err(unknown()),
            }
        }
        Err(unknown())
    }

    async fn fulfill_readback(
        &self,
        id: &str,
        receipt: &FulfillReceipt,
    ) -> Result<(), SalesError> {
        let unknown = || {
            SalesError::Unavailable(
                "fulfillment acknowledged but readback outcome unknown; retry with the same idempotency key"
                    .into(),
            )
        };
        match self.get_detail(id, "sales", "sales order id is required").await {
            Ok(Some(detail))
                if detail.doc.id == receipt.id
                    && detail.doc.state == receipt.state
                    && detail.version == receipt.version =>
            {
                Ok(())
            }
            _ => Err(unknown()),
        }
    }

    async fn cancel_readback(&self, receipt: &Receipt) -> Result<(), SalesError> {
        let unknown = || {
            SalesError::Unavailable(
                "cancellation acknowledged but readback outcome unknown; retry with the same idempotency key"
                    .into(),
            )
        };
        match self.get_detail(&receipt.id, "sales", "sales order id is required").await {
            Ok(Some(detail))
                if detail.doc.id == receipt.id
                    && detail.doc.state == receipt.state
                    && detail.version == receipt.version =>
            {
                Ok(())
            }
            _ => Err(unknown()),
        }
    }

    async fn doc_readback(&self, id: &str, kind: &str, version: i64) -> Result<(), SalesError> {
        let unknown = || {
            SalesError::Unavailable(
                "document acknowledged but readback outcome unknown; retry with the same idempotency key"
                    .into(),
            )
        };
        match self.get_detail(id, kind, "sales order id is required").await {
            Ok(Some(detail)) if detail.doc.id == id && detail.version == version => Ok(()),
            _ => Err(unknown()),
        }
    }

    async fn invoice_readback(&self, receipt: &InvoiceReceipt) -> Result<(), SalesError> {
        let unknown = || {
            SalesError::Unavailable(
                "invoice acknowledged but readback outcome unknown; retry with the same idempotency key"
                    .into(),
            )
        };
        let suffix = format!("/finance/invoices/{}", escape(&receipt.invoice_id));
        let reply = match self.get_opt(&suffix, &["INVOICE_NOT_FOUND"]) {
            Ok(Some(reply)) => reply,
            _ => return Err(unknown()),
        };
        let found = (|| {
            let data = data_of(&reply.body)?;
            st_invoice_of(&data, &receipt.invoice_id)
        })();
        match found {
            Ok(invoice) if invoice.id == receipt.invoice_id => Ok(()),
            _ => Err(unknown()),
        }
    }

    async fn get_doc(
        &self,
        id: &str,
        kind: &str,
        missing: &str,
    ) -> Result<Option<Doc>, SalesError> {
        Ok(self
            .get_detail(id, kind, missing)
            .await?
            .map(|detail| detail.doc))
    }
}

#[cfg(test)]
mod cn_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct CnRec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: Arc<(u16, String)>,
    }

    impl CnRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for CnRec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("get is not used by commands".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                format!("POST {body}"),
                url.to_owned(),
                headers.to_vec(),
            ));
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by commands".to_owned())
        }
    }

    fn cn_http(rec: CnRec) -> HttpSalesPort<CnRec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn cn_adapter_parse_roundtrip() {
        for (adapter, text) in [
            (CnAdapter::Disabled, "disabled"),
            (CnAdapter::Sandbox, "sandbox"),
            (CnAdapter::Resend, "resend"),
        ] {
            assert_eq!(adapter.as_str(), text);
            assert_eq!(CnAdapter::parse(text), Some(adapter));
            assert_eq!(CnAdapter::parse(&format!("  {text} ")), Some(adapter));
        }
        assert_eq!(CnAdapter::parse("pigeon"), None);
        assert_eq!(CnAdapter::parse(""), None);
    }

    #[test]
    fn cn_http_settings_shape_and_receipt() {
        let rec = CnRec::new(
            200,
            r#"{"data":{"companyId":"co1","adapter":"sandbox","version":1},"context":{}}"#,
        );
        let port = cn_http(rec.clone());
        let got = run(port.update_notification_settings(
            0,
            CnAdapter::Sandbox,
            "sales-notify-settings-company-v0-abcdef0123456789",
        ))
        .expect("settings");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.adapter, CnAdapter::Sandbox);
        assert_eq!(got.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/customer-notifications/settings"
        );
        assert!(
            calls[0].0.contains("\"expectedVersion\":0"),
            "{}",
            calls[0].0
        );
        assert!(
            calls[0].0.contains("\"adapter\":\"sandbox\""),
            "{}",
            calls[0].0
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("sales-notify-settings-company-v0-abcdef0123456789")
        );
    }

    #[test]
    fn cn_http_queue_shape_and_receipt() {
        let rec = CnRec::new(
            200,
            r#"{"data":{"id":"ntf1","orderId":"o1","status":"pending","version":1},"context":{}}"#,
        );
        let port = cn_http(rec.clone());
        let got = run(port.queue_notification(
            "ful1",
            1,
            "  Carrier left it at the gate  ",
            "sales-notify-ful1-v1-abcdef0123456789",
        ))
        .expect("queue");
        assert_eq!(got.id, "ntf1");
        assert_eq!(got.order_id, "o1");
        assert_eq!(got.status, "pending");
        assert_eq!(got.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/fulfillments/ful1/notify"
        );
        assert!(
            calls[0].0.contains("\"expectedVersion\":1"),
            "{}",
            calls[0].0
        );
        assert!(
            calls[0]
                .0
                .contains("\"note\":\"Carrier left it at the gate\""),
            "{}",
            calls[0].0
        );
    }

    #[test]
    fn cn_http_retry_and_reconcile_shapes() {
        let rec = CnRec::new(
            200,
            r#"{"data":{"id":"ntf1","orderId":"o1","status":"pending","version":2},"context":{}}"#,
        );
        let port = cn_http(rec.clone());
        let got =
            run(port.retry_notification("ntf1", 1, "sales-notify-retry-ntf1-v1-abcdef0123456789"))
                .expect("retry");
        assert_eq!(got.version, 2);
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/customer-notifications/ntf1/retry"
        );
        assert!(
            calls[0].0.contains("\"expectedVersion\":1"),
            "{}",
            calls[0].0
        );

        let rec = CnRec::new(
            200,
            r#"{"data":{"id":"ntf1","orderId":"o1","status":"sent","version":2,"reconciliationId":"rec1"},"context":{}}"#,
        );
        let port = cn_http(rec.clone());
        let got = run(port.reconcile_notification(
            "ntf1",
            1,
            "att1",
            "Provider dashboard confirms delivery",
            "sales-notify-reconcile-ntf1-v1-abcdef0123456789",
        ))
        .expect("reconcile");
        assert_eq!(got.status, "sent");
        assert_eq!(got.reconciliation_id, "rec1");
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/customer-notifications/ntf1/reconcile"
        );
        assert!(
            calls[0].0.contains("\"attemptId\":\"att1\""),
            "{}",
            calls[0].0
        );
        assert!(
            calls[0]
                .0
                .contains("\"reason\":\"Provider dashboard confirms delivery\""),
            "{}",
            calls[0].0
        );
    }

    #[test]
    fn cn_validation_stays_local() {
        let key = "sales-notify-ful1-v1-abcdef0123456789";
        let cases: Vec<Box<dyn Fn(HttpSalesPort<CnRec>) -> Result<(), SalesError>>> = vec![
            Box::new(|port| run(port.queue_notification("ful1", 1, "ab", key)).map(|_| ())),
            Box::new(|port| {
                run(port.queue_notification("ful/1", 1, "Valid note here", key)).map(|_| ())
            }),
            Box::new(|port| {
                run(port.queue_notification("ful1", 0, "Valid note here", key)).map(|_| ())
            }),
            Box::new(|port| {
                run(port.queue_notification("ful1", 1, "Valid note here", "")).map(|_| ())
            }),
            Box::new(|port| {
                run(port.update_notification_settings(-1, CnAdapter::Disabled, key)).map(|_| ())
            }),
            Box::new(|port| run(port.retry_notification("ntf1", 0, key)).map(|_| ())),
            Box::new(|port| {
                run(port.reconcile_notification("ntf1", 1, "att1", "thin", key)).map(|_| ())
            }),
            Box::new(|port| {
                run(port.reconcile_notification("ntf1", 1, "  ", "A sufficient reason", key))
                    .map(|_| ())
            }),
        ];
        for run_case in cases {
            let rec = CnRec::new(200, "{}");
            let port = cn_http(rec.clone());
            let err = run_case(port).expect_err("invalid input must fail locally");
            assert!(matches!(err, SalesError::Invalid(_)), "got {err:?}");
            assert!(rec.calls().is_empty());
        }
        let rec = CnRec::new(200, "{}");
        let port = cn_http(rec.clone());
        let long = "é".repeat(501);
        let err = run(port.queue_notification("ful1", 1, &long, key))
            .expect_err("overlong note must fail locally");
        assert_eq!(
            err,
            SalesError::Invalid("Add a delivery update of 3 to 500 characters.".to_owned())
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn cn_receipt_mismatch_and_malformed_are_unavailable() {
        let key = "sales-notify-x-v1-abcdef0123456789";
        let cases: Vec<(String, Box<dyn Fn(HttpSalesPort<CnRec>) -> Result<(), SalesError>>)> = vec![
            (
                r#"{"data":{"companyId":"co1","adapter":"sandbox","version":5},"context":{}}"#
                    .to_owned(),
                Box::new(|port| {
                    run(port.update_notification_settings(0, CnAdapter::Sandbox, key)).map(|_| ())
                }),
            ),
            (
                r#"{"data":{"companyId":"other","adapter":"sandbox","version":1},"context":{}}"#
                    .to_owned(),
                Box::new(|port| {
                    run(port.update_notification_settings(0, CnAdapter::Sandbox, key)).map(|_| ())
                }),
            ),
            (
                r#"{"data":{"id":"ntf1","orderId":"o1","status":"sent","version":1},"context":{}}"#
                    .to_owned(),
                Box::new(|port| {
                    run(port.queue_notification("ful1", 1, "Valid note here", key)).map(|_| ())
                }),
            ),
            (
                r#"{"data":{"id":"ntf9","orderId":"o1","status":"pending","version":2},"context":{}}"#
                    .to_owned(),
                Box::new(|port| {
                    run(port.retry_notification("ntf1", 1, key)).map(|_| ())
                }),
            ),
            (
                r#"{"data":{"id":"ntf1","orderId":"o1","status":"pending","version":2,"reconciliationId":"rec1"},"context":{}}"#
                    .to_owned(),
                Box::new(|port| {
                    run(port.reconcile_notification(
                        "ntf1",
                        1,
                        "att1",
                        "A sufficient reason",
                        key,
                    ))
                    .map(|_| ())
                }),
            ),
        ];
        for (body, run_case) in cases {
            let rec = CnRec::new(200, &body);
            let port = cn_http(rec);
            let err = run_case(port).expect_err("bad receipt must fail");
            assert!(
                matches!(err, SalesError::Unavailable(_)),
                "expected unavailable for {body}, got {err:?}"
            );
        }
    }

    #[test]
    fn cn_http_forbidden_maps_both_roles() {
        let denied = r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#;
        let rec = CnRec::new(403, denied);
        let port = cn_http(rec);
        assert_eq!(
            run(port.update_notification_settings(
                0,
                CnAdapter::Resend,
                "sales-notify-settings-company-v0-abcdef0123456789",
            ))
            .expect_err("denied settings must fail"),
            SalesError::Forbidden
        );
        let rec = CnRec::new(403, denied);
        let port = cn_http(rec);
        assert_eq!(
            run(port.queue_notification(
                "ful1",
                1,
                "Valid note here",
                "sales-notify-ful1-v1-abcdef0123456789",
            ))
            .expect_err("denied queue must fail"),
            SalesError::Forbidden
        );
        let rec = CnRec::new(
            409,
            r#"{"error":{"code":"VERSION_CONFLICT","message":"Refresh"}}"#,
        );
        let port = cn_http(rec);
        assert!(matches!(
            run(port.queue_notification(
                "ful1",
                1,
                "Valid note here",
                "sales-notify-ful1-v1-abcdef0123456789",
            ))
            .expect_err("conflict must fail"),
            SalesError::Conflict(_)
        ));
    }

    struct CnStub;

    impl SalesPort for CnStub {
        fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
            Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
        }
        fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
            Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
        }
        fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
            Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
        }
        fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
            Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
        }
    }

    #[test]
    fn cn_default_port_is_unavailable() {
        let port = CnStub;
        let err = run(port.update_notification_settings(
            0,
            CnAdapter::Disabled,
            "sales-notify-settings-company-v0-abcdef0123456789",
        ))
        .expect_err("default settings must be unavailable");
        assert!(matches!(err, SalesError::Unavailable(_)));
        let err = run(port.queue_notification(
            "ful1",
            1,
            "Valid note here",
            "sales-notify-ful1-v1-abcdef0123456789",
        ))
        .expect_err("default queue must be unavailable");
        assert!(matches!(err, SalesError::Unavailable(_)));
    }

    #[test]
    fn receipt_binds_state_and_version() {
        let ok = |action: Action, state: &str, sales_id: Value| {
            let data = serde_json::json!({
                "id": "q1", "state": state, "version": 3, "salesId": sales_id,
            });
            let got = receipt_of(&data, "q1", action, 2, "sales-transition-convert-1")
                .expect("bound receipt");
            assert_eq!(got.state, state);
            assert_eq!(got.version, 3);
            got
        };
        assert_eq!(ok(Action::Submit, "submitted", Value::Null).sales_id, None);
        assert_eq!(ok(Action::Approve, "confirmed", Value::Null).sales_id, None);
        assert_eq!(ok(Action::Return, "draft", Value::Null).sales_id, None);
        assert_eq!(ok(Action::Cancel, "cancelled", Value::Null).sales_id, None);
        assert_eq!(
            ok(
                Action::Convert,
                "converted",
                Value::String("order-sales-transition-convert-1".to_owned())
            )
            .sales_id
            .as_deref(),
            Some("order-sales-transition-convert-1")
        );
        let bad_cases: Vec<(Value, Action)> = vec![
            (
                serde_json::json!({"id":"q1","state":"confirmed","version":3,"salesId":null}),
                Action::Submit,
            ),
            (
                serde_json::json!({"id":"q1","state":"submitted","version":3,"salesId":null}),
                Action::Approve,
            ),
            (
                serde_json::json!({"id":"q1","state":"draft","version":3,"salesId":null}),
                Action::Cancel,
            ),
            (
                serde_json::json!({"id":"q1","state":"submitted","version":5,"salesId":null}),
                Action::Submit,
            ),
            (
                serde_json::json!({"id":"q1","state":"submitted","version":2,"salesId":null}),
                Action::Submit,
            ),
            (
                serde_json::json!({"id":"q1","state":"converted","version":3,"salesId":"q1"}),
                Action::Convert,
            ),
            (
                serde_json::json!({"id":"q1","state":"converted","version":3,"salesId":null}),
                Action::Convert,
            ),
            (
                serde_json::json!({"id":"q1","state":"converted","version":3,"salesId":""}),
                Action::Convert,
            ),
            (
                serde_json::json!({"id":"q1","state":"converted","version":3,"salesId":"order-sales-transition-convert-2"}),
                Action::Convert,
            ),
            (
                serde_json::json!({"id":"q1","state":"converted","version":3,"salesId":"o9"}),
                Action::Convert,
            ),
            (
                serde_json::json!({"id":"q1","state":"submitted","version":3,"salesId":"o9"}),
                Action::Submit,
            ),
        ];
        for (data, action) in bad_cases {
            let err = receipt_of(&data, "q1", action, 2, "sales-transition-convert-1")
                .expect_err("unbound receipt");
            assert!(
                matches!(err, SalesError::Unavailable(_)),
                "expected unavailable for {data} {action:?}, got {err:?}"
            );
        }
        let data = serde_json::json!({"id":"q9","state":"submitted","version":3,"salesId":null});
        assert_eq!(
            receipt_of(&data, "q1", Action::Submit, 2, "sales-transition-submit-1")
                .expect_err("id mismatch"),
            SalesError::Unavailable("transition receipt id mismatch".to_owned())
        );
        let data = serde_json::json!({"id":"q1","state":"submitted","version":3,"salesId":null});
        assert!(matches!(
            receipt_of(&data, "q1", Action::Submit, i64::MAX, "sales-transition-submit-1")
                .expect_err("overflow"),
            SalesError::Unavailable(_)
        ));
    }

    #[test]
    fn fu_receipt_binds_id_and_version() {
        let data = serde_json::json!({"id": "followup-k1", "version": 1, "status": "open"});
        assert_eq!(
            fu_receipt_of(&data, "followup-k1", "open", 1).expect("bound"),
            FuReceipt {
                id: "followup-k1".to_owned(),
                version: 1,
                status: "open".to_owned(),
            }
        );
        let wrong_id = serde_json::json!({"id": "followup-other", "version": 1, "status": "open"});
        assert_eq!(
            fu_receipt_of(&wrong_id, "followup-k1", "open", 1).expect_err("id mismatch"),
            SalesError::Unavailable("follow-up receipt id mismatch".to_owned())
        );
        let wrong_version = serde_json::json!({"id": "followup-k1", "version": 9, "status": "open"});
        assert_eq!(
            fu_receipt_of(&wrong_version, "followup-k1", "open", 1).expect_err("version mismatch"),
            SalesError::Unavailable("follow-up receipt version mismatch".to_owned())
        );
        let mut view: Value = serde_json::from_str(
            r#"{"order":{"id":"o1","kind":"sales","number":"SO-1","party_name":"Northstar","state":"confirmed"},"items":[{"id":"f1","order_id":"o1","order_number":"SO-1","customer_name":"Northstar","owner_id":"owner","owner_name":"Ada Owner","owner_eligible":1,"due_date":"2026-10-01","next_action":"Call customer","status":"open","version":2}],"recipients":[],"canCreate":true,"canManage":false,"userId":"owner"}"#,
        )
        .expect("view json");
        assert!(fu_view_of(&view, Some("o1")).is_ok());
        assert!(fu_view_of(&view, Some("o2")).is_err());
        view["items"][0]["order_id"] = Value::String("o2".to_owned());
        assert!(fu_view_of(&view, Some("o1")).is_err());
        assert!(fu_view_of(&view, None).is_ok());
    }

    #[test]
    fn doc_rejects_negative_money() {
        let row = |subtotal: i64, tax: i64| {
            serde_json::json!({
                "kind": "sales", "id": "o1", "number": "ORD-1", "party_id": "p1",
                "party_name": "Party A", "state": "draft", "currency": "THB",
                "subtotal_minor": subtotal, "tax_minor": tax,
            })
        };
        assert_eq!(
            doc_of(&row(0, 0), "sales").expect("zero doc").total_minor,
            0
        );
        assert_eq!(
            doc_of(&row(4000, 1000), "sales")
                .expect("positive doc")
                .total_minor,
            5000
        );
        assert_eq!(doc_of(&row(-1, 0), "sales"), None);
        assert_eq!(doc_of(&row(0, -1), "sales"), None);
        assert_eq!(doc_of(&row(-100, -100), "sales"), None);
    }

    #[test]
    fn detail_rejects_duplicate_ordinal_and_product() {
        let data = |ordinal2: i64, product2: &str| {
            serde_json::json!({
                "order": {
                    "id": "o1", "kind": "sales", "number": "ORD-1", "party_id": "p1",
                    "party_name": "Party A", "state": "confirmed", "currency": "THB",
                    "order_date": "2026-01-01", "due_date": "2026-01-15", "note": "",
                    "version": 3, "subtotal_minor": 3000, "tax_minor": 300,
                    "discount_approval_required": 0,
                },
                "lines": [
                    {
                        "id": "l1", "product_id": "prod1", "sku": "S1", "description": "One",
                        "quantity_milli": 1000, "fulfilled_milli": 0, "price_minor": 1000,
                        "subtotal_minor": 1000, "tax_minor": 100, "ordinal": 0,
                        "item_type": "stock", "unit": "pcs", "tax_bps": 1000,
                    },
                    {
                        "id": "l2", "product_id": product2, "sku": "S2", "description": "Two",
                        "quantity_milli": 1000, "fulfilled_milli": 0, "price_minor": 2000,
                        "subtotal_minor": 2000, "tax_minor": 200, "ordinal": ordinal2,
                        "item_type": "stock", "unit": "pcs", "tax_bps": 1000,
                    },
                ],
            })
        };
        let held = detail_of(&data(1, "prod2"), "sales", "o1", None, None, None)
            .expect("valid detail")
            .expect("some detail");
        assert_eq!(held.lines.len(), 2);
        for bad_data in [data(0, "prod2"), data(1, "prod1")] {
            let err = detail_of(&bad_data, "sales", "o1", None, None, None)
                .expect_err("duplicate must fail");
            assert!(
                matches!(err, SalesError::Unavailable(_)),
                "expected unavailable, got {err:?}"
            );
        }
    }

    #[test]
    fn detail_scope_binds_company_branch_and_department() {
        let data = |company: Value, branch: Value, department: Value| {
            serde_json::json!({
                "order": {
                    "id": "q1", "kind": "quote", "company_id": company,
                    "branch_id": branch, "department_id": department,
                    "number": "QT-1", "party_id": "p1", "party_name": "Party A",
                    "state": "draft", "currency": "THB",
                    "order_date": "2026-01-01", "due_date": "2026-01-15", "note": "",
                    "version": 2, "subtotal_minor": 1000, "tax_minor": 100,
                    "discount_approval_required": 0,
                },
                "lines": [{
                    "id": "l1", "product_id": "prod1", "sku": "S1", "description": "One",
                    "quantity_milli": 1000, "fulfilled_milli": 0, "price_minor": 1000,
                    "subtotal_minor": 1000, "tax_minor": 100, "ordinal": 0,
                    "item_type": "stock", "unit": "pcs", "tax_bps": 1000,
                }],
            })
        };
        let held = detail_of(
            &data(
                Value::String("co1".into()),
                Value::String("bkk".into()),
                Value::Null,
            ),
            "quote",
            "q1",
            Some("co1"),
            Some("bkk"),
            None,
        )
        .expect("matching scope")
        .expect("some detail");
        assert_eq!(held.doc.id, "q1");
        for (held_data, company, branch, department) in [
            (
                data(
                    Value::String("co2".into()),
                    Value::String("bkk".into()),
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                None,
            ),
            (
                data(
                    Value::String("co1".into()),
                    Value::String("chiangmai".into()),
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                None,
            ),
            (
                data(
                    Value::String("co1".into()),
                    Value::String("bkk".into()),
                    Value::String("ops".into()),
                ),
                Some("co1"),
                Some("bkk"),
                Some("sales"),
            ),
            (
                data(
                    Value::Null,
                    Value::String("bkk".into()),
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                None,
            ),
            (
                data(
                    Value::String("co1".into()),
                    Value::Null,
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                None,
            ),
            (
                data(
                    Value::String("co1".into()),
                    Value::String("bkk".into()),
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                Some("sales"),
            ),
            (
                data(
                    serde_json::json!(7),
                    Value::String("bkk".into()),
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                None,
            ),
        ] {
            let err = detail_of(&held_data, "quote", "q1", company, branch, department)
                .expect_err("scope mismatch must fail");
            assert!(
                matches!(err, SalesError::Unavailable(_)),
                "expected unavailable, got {err:?}"
            );
        }
        assert_eq!(
            detail_of(
                &data(
                    Value::String("co2".into()),
                    Value::String("bkk".into()),
                    Value::Null,
                ),
                "quote",
                "q1",
                Some("co1"),
                Some("bkk"),
                None,
            ),
            Err(SalesError::Unavailable(
                "sales document company mismatch".into()
            ))
        );
    }

    #[test]
    fn rep_float_only_for_ratio_and_percent() {
        let row = |value: Value| serde_json::json!({ "value": value });
        assert_eq!(
            rep_value_of(&row(serde_json::json!(0.5)), "ratio"),
            Some(RepValue::Float(0.5))
        );
        assert_eq!(
            rep_value_of(&row(serde_json::json!(0.5)), "percent"),
            Some(RepValue::Float(0.5))
        );
        assert_eq!(rep_value_of(&row(serde_json::json!(0.5)), "count"), None);
        assert_eq!(
            rep_value_of(&row(serde_json::json!(0.5)), "minor THB"),
            None
        );
        assert_eq!(
            rep_value_of(&row(serde_json::json!(3)), "count"),
            Some(RepValue::Int(3))
        );
        assert_eq!(
            rep_value_of(&row(Value::Null), "count"),
            Some(RepValue::None)
        );
        let metric = |unit: &str, value: Value| {
            serde_json::json!({
                "id": "m1", "unit": unit, "formula": "f", "source": "s",
                "from": "2026-01-01", "to": "2026-01-31", "timezone": "Asia/Bangkok",
                "label": "L", "value": value, "drilldown": [],
            })
        };
        assert!(
            rep_metric_of(
                &metric("ratio", serde_json::json!(0.5)),
                "2026-01-01",
                "2026-01-31"
            )
            .is_some()
        );
        assert!(
            rep_metric_of(
                &metric("count", serde_json::json!(0.5)),
                "2026-01-01",
                "2026-01-31"
            )
            .is_none()
        );
        assert!(
            rep_metric_of(
                &metric("minor THB", serde_json::json!(1.5)),
                "2026-01-01",
                "2026-01-31"
            )
            .is_none()
        );
    }

    #[test]
    fn version_guards_use_max_safe_bound() {
        assert_eq!(MAX_SAFE_VERSION, 9_007_199_254_740_991);
        let rec = CnRec::new(200, "{}");
        let port = cn_http(rec.clone());
        for version in [0, -1, MAX_SAFE_VERSION + 1] {
            let err = run(port.transition(
                "q1",
                Action::Submit,
                version,
                None,
                "sales-transition-submit-1",
            ))
            .expect_err("out-of-range version must fail locally");
            assert!(
                matches!(err, SalesError::Invalid(_)),
                "version {version} got {err:?}"
            );
        }
        assert!(rec.calls().is_empty());
        let err = run(port.transition(
            "q1",
            Action::Submit,
            MAX_SAFE_VERSION,
            None,
            "sales-transition-submit-1",
        ))
        .expect_err("empty reply cannot bind");
        assert!(matches!(err, SalesError::Unavailable(_)));
    }

    #[test]
    fn transition_readback_failure_is_unknown_outcome_without_resubmission() {
        #[derive(Clone)]
        struct SeqRec {
            log: Arc<std::sync::Mutex<Vec<String>>>,
            replies: Arc<
                std::sync::Mutex<std::collections::VecDeque<(u16, String)>>,
            >,
        }

        impl SeqRec {
            fn new(replies: Vec<(u16, String)>) -> Self {
                Self {
                    log: Arc::new(std::sync::Mutex::new(Vec::new())),
                    replies: Arc::new(std::sync::Mutex::new(replies.into())),
                }
            }

            fn posts(&self) -> usize {
                self.log
                    .lock()
                    .expect("log lock")
                    .iter()
                    .filter(|entry| entry.starts_with("POST "))
                    .count()
            }

            fn next(&self) -> Result<TransportResponse, String> {
                self.replies
                    .lock()
                    .expect("reply lock")
                    .pop_front()
                    .map(|(status, body)| TransportResponse { status, body })
                    .ok_or_else(|| "no reply queued".to_owned())
            }
        }

        impl Transport for SeqRec {
            fn get(
                &self,
                url: &str,
                _headers: &[(String, String)],
            ) -> Result<TransportResponse, String> {
                self.log
                    .lock()
                    .expect("log lock")
                    .push(format!("GET {url}"));
                self.next()
            }

            fn post(
                &self,
                url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<TransportResponse, String> {
                self.log
                    .lock()
                    .expect("log lock")
                    .push(format!("POST {url}"));
                self.next()
            }

            fn patch(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<TransportResponse, String> {
                Err("patch is not used".to_owned())
            }
        }

        fn seq_port(rec: SeqRec) -> HttpSalesPort<SeqRec> {
            HttpSalesPort::new(
                "http://127.0.0.1:4100",
                "acme",
                Vec::new(),
                rec,
            )
            .with_context(
                Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
        }

        fn detail_body(company: &str, state: &str, version: i64) -> String {
            let approved_by = if state == "confirmed" {
                Value::String("approver-1".to_owned())
            } else {
                Value::Null
            };
            serde_json::json!({
                "data": {
                    "order": {
                        "id": "q1", "kind": "quote", "company_id": company,
                        "branch_id": "bkk", "department_id": Value::Null,
                        "number": "QT-1", "party_id": "p1", "party_name": "Party A",
                        "state": state, "currency": "THB",
                        "order_date": "2026-01-01", "due_date": "2026-01-15", "note": "",
                        "version": version, "subtotal_minor": 1000, "tax_minor": 100,
                        "discount_approval_required": 0,
                        "approved_by": approved_by,
                        "discount_approved_by": Value::Null,
                        "discount_approved_at": Value::Null,
                    },
                    "lines": [{
                        "id": "l1", "product_id": "prod1", "sku": "S1",
                        "description": "One", "quantity_milli": 1000,
                        "fulfilled_milli": 0, "price_minor": 1000,
                        "subtotal_minor": 1000, "tax_minor": 100, "ordinal": 0,
                        "item_type": "stock", "unit": "pcs", "tax_bps": 1000,
                    }],
                },
                "context": {},
            })
            .to_string()
        }

        let ack = r#"{"data":{"id":"q1","state":"submitted","version":3,"salesId":null},"context":{}}"#
            .to_owned();
        let run_transition = |rec: SeqRec| {
            run(seq_port(rec).transition(
                "q1",
                Action::Submit,
                2,
                None,
                "sales-transition-submit-1",
            ))
        };
        let assert_unknown = |err: SalesError| {
            assert!(
                matches!(&err, SalesError::Unavailable(message)
                    if message.contains("readback outcome unknown")
                        && message.contains("same idempotency key")),
                "{err:?}"
            );
        };

        let rec = SeqRec::new(vec![
            (200, ack.clone()),
            (
                500,
                r#"{"error":{"code":"INTERNAL","message":"boom"}}"#.to_owned(),
            ),
        ]);
        let seen = rec.clone();
        assert_unknown(run_transition(rec).expect_err("failed readback must fail"));
        assert_eq!(seen.posts(), 1);

        let foreign = detail_body("co2", "submitted", 3);
        let rec = SeqRec::new(vec![
            (200, ack.clone()),
            (200, foreign.clone()),
            (200, foreign),
        ]);
        let seen = rec.clone();
        assert_unknown(run_transition(rec).expect_err("foreign readback must fail"));
        assert_eq!(seen.posts(), 1);

        let saved = detail_body("co1", "submitted", 3);
        let rec = SeqRec::new(vec![
            (200, ack),
            (200, saved.clone()),
            (200, saved),
        ]);
        let seen = rec.clone();
        let receipt = run_transition(rec).expect("matching readback");
        assert_eq!(receipt.version, 3);
        assert_eq!(receipt.state, "submitted");
        assert_eq!(seen.posts(), 1);

        let ack_confirmed = r#"{"data":{"id":"q1","state":"confirmed","version":3,"salesId":null},"context":{}}"#
            .to_owned();
        let run_approve = |rec: SeqRec| {
            run(seq_port(rec).transition(
                "q1",
                Action::Approve,
                2,
                None,
                "sales-transition-approve-1",
            ))
        };
        let saved = detail_body("co1", "confirmed", 3);
        let rec = SeqRec::new(vec![
            (200, ack_confirmed.clone()),
            (200, saved.clone()),
            (200, saved),
        ]);
        let seen = rec.clone();
        let receipt = run_approve(rec).expect("stamped approval readback");
        assert_eq!(receipt.version, 3);
        assert_eq!(receipt.state, "confirmed");
        assert_eq!(seen.posts(), 1);

        let unstamped =
            detail_body("co1", "confirmed", 3).replace("\"approver-1\"", "null");
        let rec = SeqRec::new(vec![
            (200, ack_confirmed),
            (200, unstamped.clone()),
            (200, unstamped),
        ]);
        let seen = rec.clone();
        assert_unknown(run_approve(rec).expect_err("unstamped approval must fail"));
        assert_eq!(seen.posts(), 1);
    }
}

#[cfg(test)]
mod pl_tests {
    use super::*;
    use std::future::Future;
    use std::sync::Arc;
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct PlRec {
        log: Arc<std::sync::Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: Arc<(u16, String)>,
    }

    impl PlRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(std::sync::Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for PlRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by pipeline reads".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by pipeline reads".to_owned())
        }
    }

    fn pl_http(rec: PlRec) -> HttpSalesPort<PlRec> {
        let context =
            Context::new("co1", "as1", 3, 1, Some("br1".to_owned()), None).expect("valid context");
        HttpSalesPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec).with_context(context)
    }

    const LEAD: &str = r#"{"id":"lead-1","company_id":"co1","branch_id":"br1","department_id":null,"title":"Office inquiry","contact_name":"Somchai","status":"open","stage":null,"opportunity_id":null,"expected_minor":null,"currency":null,"close_date":null,"due_date":"2026-12-01","owner_id":"u1","owner_name":null,"customer_id":null,"customer_name":null,"version":1,"opportunity_version":null,"updated_at":200}"#;
    const OPP: &str = r#"{"id":"lead-2","company_id":"co1","branch_id":"br1","department_id":null,"title":"Office installation","contact_name":"Nid","status":"qualified","stage":"discovery","opportunity_id":"opp1","expected_minor":150000,"currency":"THB","close_date":"2026-12-20","due_date":"2026-12-05","owner_id":"u1","owner_name":"Nid","customer_id":"cust1","customer_name":"Northstar","version":2,"opportunity_version":1,"updated_at":100}"#;
    const PAGE: &str = r#"{"data":{"items":[__LEAD__,__OPP__],"forecast":{"USD":{"unweightedMinor":"500","weightedMinor":"250","wonMinor":"0"},"THB":{"unweightedMinor":"150000","weightedMinor":"75000","wonMinor":"0"}},"canCreate":true,"purchase":{"newWork":true,"settleExisting":false,"history":true,"revision":"r1"},"nextCursor":"cur1","hasMore":true},"context":{}}"#;

    fn page() -> String {
        PAGE.replace("__LEAD__", LEAD).replace("__OPP__", OPP)
    }

    fn filters() -> PlFilters {
        PlFilters {
            search: String::new(),
            stage: None,
            cursor: None,
        }
    }

    #[test]
    fn pl_suffix_builds_and_rejects_locally() {
        assert_eq!(pl_suffix(&filters()).expect("empty"), "/crm/leads");
        let full = PlFilters {
            search: " office ".to_owned(),
            stage: Some("won".to_owned()),
            cursor: Some("cur/1?x".to_owned()),
        };
        let suffix = pl_suffix(&full).expect("full");
        assert!(
            suffix.starts_with("/crm/leads?q=office&stage=won&cursor="),
            "{suffix}"
        );
        assert!(!suffix.contains("cur/1"), "{suffix}");
        for bad in [
            PlFilters {
                search: "x".repeat(201),
                stage: None,
                cursor: None,
            },
            PlFilters {
                search: "a\nb".to_owned(),
                stage: None,
                cursor: None,
            },
            PlFilters {
                search: String::new(),
                stage: Some("closed".to_owned()),
                cursor: None,
            },
            PlFilters {
                search: String::new(),
                stage: None,
                cursor: Some(String::new()),
            },
            PlFilters {
                search: String::new(),
                stage: None,
                cursor: Some("x".repeat(4097)),
            },
        ] {
            let err = pl_suffix(&bad).expect_err("must reject locally");
            assert!(matches!(err, SalesError::Invalid(_)), "{err:?}");
        }
    }

    #[test]
    fn pl_http_reads_page_and_sends_bounded_query() {
        let rec = PlRec::new(200, &page());
        let port = pl_http(rec.clone());
        let wanted = PlFilters {
            search: "office".to_owned(),
            stage: None,
            cursor: None,
        };
        let view = run(port.sales_pipeline(&wanted)).expect("pipeline read");
        assert_eq!(view.items.len(), 2);
        assert_eq!(view.items[0].id, "lead-1");
        assert_eq!(view.items[1].stage.as_deref(), Some("discovery"));
        assert_eq!(view.forecast.len(), 2);
        assert_eq!(view.forecast[0].currency, "THB");
        assert_eq!(view.forecast[1].currency, "USD");
        assert_eq!(view.forecast[0].unweighted_minor, 150_000);
        assert!(view.can_create);
        assert_eq!(view.next_cursor.as_deref(), Some("cur1"));
        assert!(view.has_more);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/crm/leads?q=office"
        );
    }

    #[test]
    fn pl_http_rejects_bad_filters_before_sending() {
        let rec = PlRec::new(200, &page());
        let port = pl_http(rec.clone());
        let bad = PlFilters {
            search: String::new(),
            stage: Some("nope".to_owned()),
            cursor: None,
        };
        let err = run(port.sales_pipeline(&bad)).expect_err("stage must fail locally");
        assert!(matches!(err, SalesError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn pl_http_forbidden_maps_for_denied_roles() {
        let body = r#"{"error":{"code":"CRM_PERMISSION_REQUIRED","message":"Your selected role does not grant CRM read access."}}"#;
        let rec = PlRec::new(403, body);
        let port = pl_http(rec);
        let err = run(port.sales_pipeline(&filters())).expect_err("denied role must fail");
        assert!(matches!(err, SalesError::Forbidden), "{err:?}");
    }

    #[test]
    fn pl_view_rejects_malformed_pages() {
        let body = page();
        let data = data_of(&body).expect("data");
        let ok = pl_view_of(&data, &filters(), Some("co1"), Some("br1"), None).expect("valid page");
        assert_eq!(ok.items.len(), 2);
        let mut extra = data.clone();
        extra
            .as_object_mut()
            .expect("object")
            .insert("surprise".to_owned(), Value::Null);
        assert!(pl_view_of(&extra, &filters(), None, None, None).is_err());
        let mut mismatch = data.clone();
        mismatch["hasMore"] = Value::Bool(false);
        assert!(pl_view_of(&mismatch, &filters(), None, None, None).is_err());
        let mut wrong_company = data.clone();
        assert!(pl_view_of(&wrong_company, &filters(), Some("other"), None, None).is_err());
        wrong_company["items"][0]["company_id"] = Value::String("other".to_owned());
        wrong_company["items"][1]["company_id"] = Value::String("other".to_owned());
        assert!(pl_view_of(&wrong_company, &filters(), Some("other"), None, None).is_ok());
        let discovery = PlFilters {
            search: String::new(),
            stage: Some("discovery".to_owned()),
            cursor: None,
        };
        assert!(pl_view_of(&data, &discovery, None, None, None).is_err());
        let mut duplicate = data.clone();
        duplicate["items"][1]["id"] = Value::String("lead-1".to_owned());
        assert!(pl_view_of(&duplicate, &filters(), None, None, None).is_err());
        let mut flat = data.clone();
        flat["items"][1]["updated_at"] = Value::from(200);
        assert!(pl_view_of(&flat, &filters(), None, None, None).is_err());
        let mut unqualified = data.clone();
        unqualified["items"][1]["status"] = Value::String("open".to_owned());
        assert!(pl_view_of(&unqualified, &filters(), None, None, None).is_err());
        let mut padded_amount = data.clone();
        padded_amount["forecast"]["THB"]["unweightedMinor"] = Value::String("0150".to_owned());
        assert!(pl_view_of(&padded_amount, &filters(), None, None, None).is_err());
        let mut loose_purchase = data.clone();
        loose_purchase["purchase"]["extra"] = Value::Bool(true);
        assert!(pl_view_of(&loose_purchase, &filters(), None, None, None).is_err());
    }

    #[test]
    fn pl_view_accepts_equal_timestamps_in_id_order() {
        let data = data_of(&page()).expect("data");
        let mut tied = data.clone();
        tied["items"][0]["id"] = Value::String("lead-2".to_owned());
        tied["items"][1]["id"] = Value::String("lead-1".to_owned());
        tied["items"][1]["updated_at"] = Value::from(200);
        let ok = pl_view_of(&tied, &filters(), Some("co1"), Some("br1"), None).expect("tied page");
        assert_eq!(ok.items[0].id, "lead-2");
        assert_eq!(ok.items[1].id, "lead-1");
        let mut reversed = data.clone();
        reversed["items"][1]["updated_at"] = Value::from(200);
        assert!(pl_view_of(&reversed, &filters(), None, None, None).is_err());
    }

    #[test]
    fn pl_default_port_is_unavailable() {
        struct Stub;
        impl SalesPort for Stub {
            fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
        }
        let err = run(Stub.sales_pipeline(&filters())).expect_err("default must fail closed");
        assert!(matches!(err, SalesError::Unavailable(_)));
    }
}

#[cfg(test)]
mod ed_tests {
    use super::*;
    use std::future::Future;
    use std::sync::Arc;
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct EdRec {
        log: Arc<std::sync::Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: Arc<(u16, String)>,
    }

    impl EdRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(std::sync::Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for EdRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by editor option reads".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by editor option reads".to_owned())
        }
    }

    fn ed_http(rec: EdRec) -> HttpSalesPort<EdRec> {
        let context =
            Context::new("co1", "as1", 3, 1, Some("br1".to_owned()), None).expect("valid context");
        HttpSalesPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec).with_context(context)
    }

    const BODY: &str = r#"{"data":{"companyId":"co1","currency":"THB","parties":[{"id":"cust-1","name":"Customer One","kind":"customer","status":"active","currency":"THB"}],"products":[{"id":"prod-1","sku":"SKU-1","name":"Widget","status":"active","item_type":"stock","price_minor":12000,"tax_bps":1000},{"id":"prod-2","sku":"SVC-1","name":"Install","status":"active","item_type":"service","price_minor":5000,"tax_bps":700}],"warehouses":[{"id":"wh-1","name":"Main warehouse","status":"active"}],"nodes":[],"priceLists":[{"id":"list-1","name":"Trade","customer_id":null,"valid_from":"2026-01-01","valid_until":"2026-12-31"}],"priceListItems":[{"price_list_id":"list-1","product_id":"prod-1","price_minor":9000,"tax_bps":700}]},"context":{"userId":"user-1"}}"#;

    #[test]
    fn ed_http_reads_options_and_sends_get() {
        let rec = EdRec::new(200, BODY);
        let port = ed_http(rec.clone());
        let view = run(port.editor_options()).expect("editor options read");
        assert_eq!(view.currency, "THB");
        assert_eq!(view.parties.len(), 1);
        assert_eq!(view.parties[0].id, "cust-1");
        assert_eq!(view.products.len(), 2);
        assert_eq!(view.products[1].item_type, "service");
        assert_eq!(view.products[0].price_minor, 12_000);
        assert_eq!(view.warehouses[0].name, "Main warehouse");
        assert_eq!(view.price_lists[0].customer_id, None);
        assert_eq!(view.price_items[0].price_minor, 9_000);
        assert_eq!(view.price_items[0].tax_bps, 700);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/editor-options"
        );
    }

    #[test]
    fn ed_view_rejects_malformed_bodies() {
        let data = data_of(BODY).expect("data");
        let ok = ed_view_of(&data, Some("co1")).expect("valid options");
        assert_eq!(ok.products.len(), 2);
        assert!(ed_view_of(&data, Some("co9")).is_err());
        assert!(ed_view_of(&data, None).is_ok());
        let mut other_company = data.clone();
        other_company["companyId"] = Value::String("co9".to_owned());
        assert!(ed_view_of(&other_company, Some("co1")).is_err());
        let mut no_company = data.clone();
        no_company
            .as_object_mut()
            .expect("object")
            .remove("companyId");
        assert!(ed_view_of(&no_company, Some("co1")).is_err());
        let mut extra = data.clone();
        extra
            .as_object_mut()
            .expect("object")
            .insert("surprise".to_owned(), Value::Null);
        assert!(ed_view_of(&extra, Some("co1")).is_err());
        let mut wrong_currency = data.clone();
        wrong_currency["parties"][0]["currency"] = Value::String("USD".to_owned());
        assert!(ed_view_of(&wrong_currency, Some("co1")).is_err());
        let mut supplier = data.clone();
        supplier["parties"][0]["kind"] = Value::String("supplier".to_owned());
        assert!(ed_view_of(&supplier, Some("co1")).is_err());
        let mut bad_type = data.clone();
        bad_type["products"][0]["item_type"] = Value::String("bundle".to_owned());
        assert!(ed_view_of(&bad_type, Some("co1")).is_err());
        let mut nodes = data.clone();
        nodes["nodes"] = serde_json::json!([{"id":"n1"}]);
        assert!(ed_view_of(&nodes, Some("co1")).is_err());
        let mut duplicate = data.clone();
        duplicate["products"][1]["id"] = Value::String("prod-1".to_owned());
        assert!(ed_view_of(&duplicate, Some("co1")).is_err());
        let mut orphan = data.clone();
        orphan["priceListItems"][0]["product_id"] = Value::String("prod-9".to_owned());
        assert!(ed_view_of(&orphan, Some("co1")).is_err());
        let mut bad_dates = data.clone();
        bad_dates["priceLists"][0]["valid_until"] = Value::String("2025-12-31".to_owned());
        assert!(ed_view_of(&bad_dates, Some("co1")).is_err());
        let mut negative = data.clone();
        negative["products"][0]["price_minor"] = Value::from(-1);
        assert!(ed_view_of(&negative, Some("co1")).is_err());
    }

    #[test]
    fn ed_http_denied_roles_and_setup_map() {
        let forbidden = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#;
        let port = ed_http(EdRec::new(403, forbidden));
        let err = run(port.editor_options()).expect_err("denied role must fail");
        assert!(matches!(err, SalesError::Forbidden), "{err:?}");
        let setup = r#"{"error":{"code":"COMMERCE_SETUP_REQUIRED","message":"Prepare and independently approve service Sales posting defaults."}}"#;
        let port = ed_http(EdRec::new(409, setup));
        let err = run(port.editor_options()).expect_err("setup required must fail");
        assert!(matches!(err, SalesError::Conflict(_)), "{err:?}");
        let port = ed_http(EdRec::new(401, forbidden));
        let err = run(port.editor_options()).expect_err("signed out must fail");
        assert!(matches!(err, SalesError::Unauthorized), "{err:?}");
    }

    #[test]
    fn ed_default_port_is_unavailable() {
        struct Stub;
        impl SalesPort for Stub {
            fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
        }
        let err = run(Stub.editor_options()).expect_err("default must fail closed");
        assert!(matches!(err, SalesError::Unavailable(_)));
    }
}

#[cfg(test)]
mod dl_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct DlRec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: Arc<(u16, String)>,
        get_reply: Arc<Mutex<Option<(u16, String)>>>,
    }

    impl DlRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
                get_reply: Arc::new(Mutex::new(None)),
            }
        }

        fn queue_get(&self, status: u16, body: &str) {
            *self.get_reply.lock().expect("get lock") = Some((status, body.to_owned()));
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for DlRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            let queued = self
                .get_reply
                .lock()
                .expect("get lock")
                .take()
                .ok_or_else(|| "no get reply queued".to_owned())?;
            Ok(TransportResponse {
                status: queued.0,
                body: queued.1,
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                format!("POST {body}"),
                url.to_owned(),
                headers.to_vec(),
            ));
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by commands".to_owned())
        }
    }

    fn dl_http(rec: DlRec) -> HttpSalesPort<DlRec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn line(line_id: &str, quantity_milli: i64, allocations: Vec<DlAllocationIn>) -> DlLineIn {
        DlLineIn {
            line_id: line_id.to_owned(),
            quantity_milli,
            allocations,
        }
    }

    fn lot(lot_id: &str, quantity_milli: i64) -> DlAllocationIn {
        DlAllocationIn {
            lot_id: lot_id.to_owned(),
            quantity_milli,
        }
    }

    const KEY: &str = "sales-deliver-o1-v2-abcdef0123456789";

    fn sales_detail_body(state: &str, version: i64) -> String {
        serde_json::json!({
            "data": {
                "order": {
                    "id": "o1", "kind": "sales", "company_id": "co1",
                    "branch_id": "bkk", "department_id": Value::Null,
                    "number": "ORD-1", "party_id": "p1", "party_name": "Party A",
                    "state": state, "currency": "THB",
                    "order_date": "2026-01-01", "due_date": "2026-01-15", "note": "",
                    "version": version, "subtotal_minor": 1000, "tax_minor": 100,
                    "discount_approval_required": 0,
                },
                "lines": [{
                    "id": "line-1", "product_id": "prod-1", "sku": "S1",
                    "description": "One", "quantity_milli": 2000,
                    "fulfilled_milli": 2000, "price_minor": 500,
                    "subtotal_minor": 1000, "tax_minor": 100, "ordinal": 0,
                    "item_type": "stock", "unit": "pcs", "tax_bps": 1000,
                }],
            },
            "context": {},
        })
        .to_string()
    }

    fn posts(rec: &DlRec) -> usize {
        rec.calls()
            .iter()
            .filter(|call| call.0.starts_with("POST "))
            .count()
    }

    #[test]
    fn dl_http_goods_shape_and_receipt() {
        let rec = DlRec::new(
            200,
            r#"{"data":{"id":"o1","fulfillmentId":"delivery-sales-deliver-o1-v2-abcdef0123456789","state":"partially_fulfilled","version":3},"context":{}}"#,
        );
        let port = dl_http(rec.clone());
        rec.queue_get(200, &sales_detail_body("partially_fulfilled", 3));
        let lines = vec![line("line-1", 2000, Vec::new())];
        let got = run(port.deliver_goods(
            "o1",
            2,
            "2026-12-01",
            Some("  Van left at noon  "),
            &lines,
            KEY,
        ))
        .expect("deliver");
        assert_eq!(got.id, "o1");
        assert_eq!(
            got.fulfillment_id,
            "delivery-sales-deliver-o1-v2-abcdef0123456789"
        );
        assert_eq!(got.state, "partially_fulfilled");
        assert_eq!(got.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1/fulfill"
        );
        assert!(
            calls[0].0.contains("\"completionMode\":\"goods\""),
            "{}",
            calls[0].0
        );
        assert!(
            calls[0].0.contains("\"expectedVersion\":2"),
            "{}",
            calls[0].0
        );
        assert!(
            calls[0].0.contains("\"date\":\"2026-12-01\""),
            "{}",
            calls[0].0
        );
        assert!(
            calls[0].0.contains("\"reason\":\"Van left at noon\""),
            "{}",
            calls[0].0
        );
        assert!(
            calls[0].0.contains("\"lineId\":\"line-1\""),
            "{}",
            calls[0].0
        );
        assert!(calls[0].0.contains("\"quantity\":\"2\""), "{}", calls[0].0);
        assert!(calls[0].0.contains("\"allocations\":[]"), "{}", calls[0].0);
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(KEY));
    }

    #[test]
    fn dl_http_tracked_allocation_and_omitted_reason() {
        let rec = DlRec::new(
            200,
            r#"{"data":{"id":"o1","fulfillmentId":"delivery-sales-deliver-o1-v2-abcdef0123456789","state":"fulfilled","version":3},"context":{}}"#,
        );
        let port = dl_http(rec.clone());
        rec.queue_get(200, &sales_detail_body("fulfilled", 3));
        let lines = vec![line("line-1", 1500, vec![lot("lot-1", 1500)])];
        let got = run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY))
            .expect("deliver tracked");
        assert_eq!(got.state, "fulfilled");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].0.contains("\"lotId\":\"lot-1\""), "{}", calls[0].0);
        assert!(
            calls[0].0.contains("\"quantity\":\"1.5\""),
            "{}",
            calls[0].0
        );
        assert!(!calls[0].0.contains("reason"), "{}", calls[0].0);
    }

    #[test]
    fn dl_validation_stays_local() {
        let cases: Vec<Box<dyn Fn(HttpSalesPort<DlRec>) -> Result<(), SalesError>>> = vec![
            Box::new(|port| {
                run(port.deliver_goods("o1", 2, "2026-12-01", None, &[], KEY)).map(|_| ())
            }),
            Box::new(|port| {
                let lines = vec![
                    line("line-1", 1000, Vec::new()),
                    line("line-1", 1000, Vec::new()),
                ];
                run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY)).map(|_| ())
            }),
            Box::new(|port| {
                let lines = vec![line("line-1", 2000, vec![lot("lot-1", 1000)])];
                run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY)).map(|_| ())
            }),
            Box::new(|port| {
                let lines = vec![line("line-1", 1000, vec![lot("  ", 1000)])];
                run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY)).map(|_| ())
            }),
            Box::new(|port| {
                let lines = vec![line(
                    "line-1",
                    1000,
                    vec![lot("lot-1", 500), lot("lot-1", 500)],
                )];
                run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY)).map(|_| ())
            }),
            Box::new(|port| {
                let lines = vec![line("line-1", 0, Vec::new())];
                run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY)).map(|_| ())
            }),
            Box::new(|port| {
                let lines = vec![line("line-1", 1000, Vec::new())];
                run(port.deliver_goods("o1", 2, "2026-12-01", Some("  "), &lines, KEY)).map(|_| ())
            }),
            Box::new(|port| {
                let lines = vec![line("line-1", 1000, Vec::new())];
                run(port.deliver_goods("o1", 2, "2026-02-30", None, &lines, KEY)).map(|_| ())
            }),
            Box::new(|port| {
                let lines = vec![line("line-1", 1000, Vec::new())];
                run(port.deliver_goods("o1", 0, "2026-12-01", None, &lines, KEY)).map(|_| ())
            }),
            Box::new(|port| {
                let lines = vec![line("line-1", 1000, Vec::new())];
                run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, "")).map(|_| ())
            }),
        ];
        for run_case in cases {
            let rec = DlRec::new(200, "{}");
            let port = dl_http(rec.clone());
            let err = run_case(port).expect_err("invalid input must fail locally");
            assert!(matches!(err, SalesError::Invalid(_)), "got {err:?}");
            assert!(rec.calls().is_empty());
        }
    }

    #[test]
    fn dl_http_denied_roles_map() {
        let lines = vec![line("line-1", 1000, Vec::new())];
        let denied = r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#;
        let port = dl_http(DlRec::new(403, denied));
        assert_eq!(
            run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY))
                .expect_err("denied role must fail"),
            SalesError::Forbidden
        );
        let port = dl_http(DlRec::new(401, denied));
        assert_eq!(
            run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY))
                .expect_err("signed-out role must fail"),
            SalesError::Unauthorized
        );
    }

    #[test]
    fn dl_http_rejects_wrong_missing_and_partial_fulfillment_receipt() {
        let lines = vec![line("line-1", 1000, Vec::new())];
        for body in [
            r#"{"data":{"id":"o1","fulfillmentId":"delivery-other-key","state":"fulfilled","version":3},"context":{}}"#,
            r#"{"data":{"id":"o1","fulfillmentId":"","state":"fulfilled","version":3},"context":{}}"#,
            r#"{"data":{"id":"o1","state":"fulfilled","version":3},"context":{}}"#,
            r#"{"data":{"id":"o2","fulfillmentId":"delivery-sales-deliver-o1-v2-abcdef0123456789","state":"fulfilled","version":3},"context":{}}"#,
        ] {
            let port = dl_http(DlRec::new(200, body));
            let err = run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY))
                .expect_err("unbound receipt must fail");
            assert!(
                matches!(err, SalesError::Unavailable(_)),
                "got {err:?} for {body}"
            );
        }
        let wrong = dl_http(DlRec::new(
            200,
            r#"{"data":{"id":"o1","fulfillmentId":"delivery-other-key","state":"fulfilled","version":3},"context":{}}"#,
        ));
        assert_eq!(
            run(wrong.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY)),
            Err(SalesError::Unavailable(
                "fulfillment receipt delivery id mismatch".to_owned()
            ))
        );
    }

    #[test]
    fn dl_default_port_is_unavailable() {
        struct Stub;
        impl SalesPort for Stub {
            fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
        }
        let lines = vec![line("line-1", 1000, Vec::new())];
        let err = run(Stub.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY))
            .expect_err("default must fail closed");
        assert!(matches!(err, SalesError::Unavailable(_)));
    }

    #[test]
    fn dl_readback_failure_is_unknown_outcome_without_resubmission() {
        let rec = DlRec::new(
            200,
            r#"{"data":{"id":"o1","fulfillmentId":"delivery-sales-deliver-o1-v2-abcdef0123456789","state":"fulfilled","version":3},"context":{}}"#,
        );
        rec.queue_get(
            500,
            r#"{"error":{"code":"INTERNAL","message":"boom"}}"#,
        );
        let port = dl_http(rec.clone());
        let lines = vec![line("line-1", 2000, Vec::new())];
        let err = run(port.deliver_goods("o1", 2, "2026-12-01", None, &lines, KEY))
            .expect_err("failed readback must fail");
        assert!(
            matches!(&err, SalesError::Unavailable(message)
                if message.contains("readback outcome unknown")
                    && message.contains("same idempotency key")),
            "{err:?}"
        );
        assert_eq!(posts(&rec), 1);
    }

    #[test]
    fn service_completion_readback_success() {
        let rec = DlRec::new(
            200,
            r#"{"data":{"id":"o1","fulfillmentId":"delivery-sales-deliver-o1-v2-abcdef0123456789","state":"fulfilled","version":3},"context":{}}"#,
        );
        rec.queue_get(200, &sales_detail_body("fulfilled", 3));
        let port = dl_http(rec.clone());
        let lines = vec![("line-1".to_owned(), 2000)];
        let got = run(port.complete_service(
            "o1",
            2,
            "2026-12-01",
            "Customer confirmed completion",
            &lines,
            KEY,
        ))
        .expect("complete service");
        assert_eq!(got.state, "fulfilled");
        assert_eq!(got.version, 3);
        assert_eq!(posts(&rec), 1);
    }

    #[test]
    fn invoice_readback_success_and_failure() {
        let key = "sales-invoice-ful1-v1-abcdef0123456789";
        let invoice_id = format!("invoice-{key}");
        let ack = format!(r#"{{"data":{{"id":"o1","invoiceId":"{invoice_id}"}},"context":{{}}}}"#);
        let invoice_body = format!(
            r#"{{"data":{{"id":"{invoice_id}","invoice_number":"INV-9","party_name":"Party A","currency":"THB","status":"open","version":1,"invoice_date":"2026-12-01","outstanding_minor":1100,"total_minor":1100}},"context":{{}}}}"#
        );
        let rec = DlRec::new(200, &ack);
        rec.queue_get(200, &invoice_body);
        let port = dl_http(rec.clone());
        let got = run(port.invoice_fulfillment(
            "delivery-sales-deliver-o1-v2-abcdef0123456789",
            1,
            "2026-12-01",
            "2026-12-15",
            key,
        ))
        .expect("invoice fulfillment");
        assert_eq!(got.id, "o1");
        assert_eq!(got.invoice_id, invoice_id);
        assert_eq!(posts(&rec), 1);
        let rec = DlRec::new(200, &ack);
        rec.queue_get(
            500,
            r#"{"error":{"code":"INTERNAL","message":"boom"}}"#,
        );
        let port = dl_http(rec.clone());
        let err = run(port.invoice_fulfillment(
            "delivery-sales-deliver-o1-v2-abcdef0123456789",
            1,
            "2026-12-01",
            "2026-12-15",
            key,
        ))
        .expect_err("failed invoice readback must fail");
        assert!(
            matches!(&err, SalesError::Unavailable(message)
                if message.contains("readback outcome unknown")
                    && message.contains("same idempotency key")),
            "{err:?}"
        );
        assert_eq!(posts(&rec), 1);
    }

    #[test]
    fn order_fulfillments_http_parses_scoped_rows() {
        let body = serde_json::json!({
            "data": [
                {
                    "id": "ful-1", "order_id": "o1",
                    "fulfillment_date": "2026-12-01",
                    "completion_kind": "service", "version": 3,
                    "invoice_id": null,
                },
                {
                    "id": "ful-2", "order_id": "o1",
                    "fulfillment_date": "2026-12-02",
                    "completion_kind": "goods", "version": 2,
                    "invoice_id": "invoice-9",
                },
            ],
            "context": {},
        })
        .to_string();
        let rec = DlRec::new(500, "unused");
        rec.queue_get(200, &body);
        let port = dl_http(rec.clone());
        let rows = run(port.order_fulfillments("o1")).expect("fulfillments");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "ful-1");
        assert_eq!(rows[0].version, 3);
        assert_eq!(rows[0].invoice_id, None);
        assert_eq!(rows[1].invoice_id.as_deref(), Some("invoice-9"));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1/fulfillments"
        );
    }

    #[test]
    fn order_fulfillments_http_rejects_malformed_rows_and_bad_ids() {
        fn row(mutate: &dyn Fn(&mut serde_json::Map<String, serde_json::Value>)) -> String {
            let mut value = serde_json::json!({
                "id": "ful-1", "order_id": "o1",
                "fulfillment_date": "2026-12-01",
                "completion_kind": "service", "version": 1,
                "invoice_id": null,
            });
            mutate(value.as_object_mut().expect("object"));
            serde_json::json!({"data": [value], "context": {}}).to_string()
        }
        let bodies = [
            row(&|object| {
                object.insert("order_id".to_owned(), serde_json::json!("other"));
            }),
            row(&|object| {
                object.remove("invoice_id");
            }),
            row(&|object| {
                object.insert("extra".to_owned(), serde_json::json!(1));
            }),
            row(&|object| {
                object.insert(
                    "fulfillment_date".to_owned(),
                    serde_json::json!("2026-02-30"),
                );
            }),
            row(&|object| {
                object.insert(
                    "completion_kind".to_owned(),
                    serde_json::json!("express"),
                );
            }),
            row(&|object| {
                object.insert("version".to_owned(), serde_json::json!(0));
            }),
        ];
        for body in bodies {
            let rec = DlRec::new(500, "unused");
            rec.queue_get(200, &body);
            let port = dl_http(rec.clone());
            let err = run(port.order_fulfillments("o1")).expect_err("malformed must fail");
            assert!(
                matches!(&err, SalesError::Unavailable(message) if message.contains("malformed sales fulfillments")),
                "{err:?} for {body}"
            );
        }
        let rec = DlRec::new(500, "unused");
        let port = dl_http(rec.clone());
        assert!(matches!(
            run(port.order_fulfillments("")),
            Err(SalesError::Invalid(_))
        ));
        assert!(matches!(
            run(port.order_fulfillments("a/b")),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }
}

#[cfg(test)]
mod pl_write_tests {
    use super::*;
    use std::future::Future;
    use std::sync::Arc;
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct Rec {
        log: Arc<std::sync::Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        reply: Arc<(u16, String)>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(std::sync::Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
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
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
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
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used".to_owned())
        }
    }

    fn http(rec: Rec) -> HttpSalesPort<Rec> {
        HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            vec![("authorization".to_owned(), "Bearer test".to_owned())],
            rec,
        )
    }

    fn http_branch(rec: Rec) -> HttpSalesPort<Rec> {
        let context = Context::new("co1", "as1", 3, 1, Some("branch-1".to_owned()), None)
            .expect("valid context");
        HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            vec![("authorization".to_owned(), "Bearer test".to_owned())],
            rec,
        )
        .with_context(context)
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(held, _)| held.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn http_context_user_stamp_reaches_quotes_and_orders_once() {
        let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(Context::new("co1", "as1", 3, 1, None, None).expect("valid context"))
        .with_context_user("u-1");
        run(port.list_quotes(None)).expect("quote list");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            1
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec.clone(),
        )
        .with_context(Context::new("co1", "as1", 3, 1, None, None).expect("valid context"))
        .with_context_user("u-1");
        run(port.list_orders(None)).expect("order list");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context(Context::new("co1", "as1", 3, 1, None, None).expect("valid context"))
        .with_context_user("");
        run(port.list_quotes(None)).expect("quote list denial");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            0
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
        let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context(Context::new("co1", "as1", 3, 1, None, None).expect("valid context"))
        .with_context_user("u-1")
        .with_context_user("bad\nuser");
        run(port.list_orders(None)).expect("order list denial");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            0
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
        let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context(Context::new("co1", "as1", 3, 1, None, None).expect("valid context"))
        .with_context_user("bad\nuser")
        .with_context_user("u-2");
        run(port.list_quotes(None)).expect("quote list control");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            1
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-2"));
    }

    #[test]
    fn http_list_orders_filtered_shape_and_local_validation() {
        let rec = Rec::new(200, r#"{"data":{"items":[{"id":"o1","kind":"sales","number":"SO-1","party_id":"p1","party_name":"Northstar","state":"confirmed","currency":"THB","subtotal_minor":4000,"tax_minor":1000,"total_minor":5000}],"nextCursor":null}}"#);
        let port = http(rec.clone());
        let page = run(port.list_orders_filtered(Some("cur/1"), "north star", Some("confirmed")))
            .expect("filtered order list");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "o1");
        assert_eq!(page.items[0].state, "confirmed");
        assert_eq!(page.next_cursor, None);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://sales.example.test/api/v1/holdings/acme/sales/documents?kind=sales&q=north%20star&status=confirmed&cursor=cur%2F1"
        );
        let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
        let port = http(rec.clone());
        assert_eq!(
            run(port.list_orders_filtered(None, "", Some("bogus")))
                .expect_err("invalid status stays local"),
            SalesError::Invalid("Choose an available sales document status.".to_owned())
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_invalid_context_user_replacement_clears_prior_actor() {
        let long = "a".repeat(257);
        for replacement in ["", long.as_str()] {
            let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
            let port = HttpSalesPort::new(
                "https://sales.example.test",
                "acme",
                vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
                rec.clone(),
            )
            .with_context(Context::new("co1", "as1", 3, 1, None, None).expect("valid context"))
            .with_context_user("u-1")
            .with_context_user(replacement);
            run(port.list_quotes(None)).expect("quote list denial");
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(
                calls[0]
                    .2
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                    .count(),
                0
            );
            assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
        }
        let boundary = "b".repeat(256);
        let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context_user("u-1")
        .with_context_user(boundary.as_str());
        run(port.list_orders(None)).expect("order list");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            header(&calls[0].2, "x-erpx-context-user"),
            Some(boundary.as_str())
        );
        let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context_user("u-1")
        .with_context(Context::new("co2", "as2", 4, 2, None, None).expect("valid context"));
        run(port.list_orders(None)).expect("order list");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co2"));
    }

    #[test]
    fn http_stale_identity_headers_never_override_current_scope() {
        let stale = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let base_headers = vec![
            stale("authorization", "Bearer test"),
            stale("x-erpx-context-company", "stale-co"),
            stale("X-ERPX-CONTEXT-COMPANY", "stale-co-2"),
            stale("x-erpx-context-assignment", "stale-asg"),
            stale("x-erpx-context-revision", "99"),
            stale("x-erpx-context-assignment-version", "99"),
            stale("x-erpx-workspace-branch", "stale-branch"),
            stale("x-erpx-workspace-department", "stale-dept"),
            stale("x-erpx-context-module", "stale-module"),
            stale("x-erpx-context-destination", "stale-dest"),
            stale("x-erpx-context-proof", "stale-proof"),
            stale("x-erpx-context-role", "stale-role"),
            stale("x-erpx-context-roles", "stale-roles"),
            stale("x-erpx-context-record", "stale-record"),
            stale("content-type", "text/plain"),
            stale("idempotency-key", "stale-key"),
        ];
        let context = Context::new(
            "co1",
            "as1",
            3,
            1,
            Some("branch-1".to_owned()),
            Some("dept-1".to_owned()),
        )
        .expect("valid context");
        let rec = Rec::new(200, r#"{"data":{"items":[],"nextCursor":null}}"#);
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            base_headers.clone(),
            rec.clone(),
        )
        .with_context(context.clone());
        run(port.list_quotes(None)).expect("quote list");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let sent = &calls[0].2;
        let count = |name: &str| {
            sent.iter()
                .filter(|(held, _)| held.eq_ignore_ascii_case(name))
                .count()
        };
        assert_eq!(count("authorization"), 1);
        assert_eq!(header(sent, "authorization"), Some("Bearer test"));
        assert_eq!(count("x-erpx-context-company"), 1);
        assert_eq!(header(sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(sent, "x-erpx-context-assignment"), Some("as1"));
        assert_eq!(header(sent, "x-erpx-context-revision"), Some("3"));
        assert_eq!(
            header(sent, "x-erpx-context-assignment-version"),
            Some("1")
        );
        assert_eq!(count("x-erpx-workspace-branch"), 1);
        assert_eq!(header(sent, "x-erpx-workspace-branch"), Some("branch-1"));
        assert_eq!(count("x-erpx-workspace-department"), 1);
        assert_eq!(
            header(sent, "x-erpx-workspace-department"),
            Some("dept-1")
        );
        for name in [
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-record",
        ] {
            assert_eq!(count(name), 0, "{name}");
        }
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"lead-sales-lead-new-0123456789abcdef0123456789ab","version":1},"context":{"companyId":"co"}}"#,
        );
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            base_headers,
            rec.clone(),
        )
        .with_context(context);
        run(port.create_lead(&lead_in(), KEY)).expect("create must succeed");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let sent = &calls[0].2;
        let count = |name: &str| {
            sent.iter()
                .filter(|(held, _)| held.eq_ignore_ascii_case(name))
                .count()
        };
        assert_eq!(count("content-type"), 1);
        assert_eq!(header(sent, "content-type"), Some("application/json"));
        assert_eq!(count("idempotency-key"), 1);
        assert_eq!(header(sent, "idempotency-key"), Some(KEY));
        assert_eq!(count("x-erpx-context-company"), 1);
        assert_eq!(header(sent, "x-erpx-context-company"), Some("co1"));
    }

    #[test]
    fn http_extra_cannot_smuggle_stale_record_or_scope() {
        let stale = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let base = vec![
            stale("x-erpx-context-record", "stale-1"),
            stale("X-ERPX-CONTEXT-RECORD", "stale-2"),
            stale("x-erpx-context-module", "stale-module"),
            stale("x-erpx-context-proof", "stale-proof"),
            stale("x-erpx-context-role", "stale-role"),
            stale("x-erpx-context-company", "stale-co"),
            stale("x-erpx-context-user", "stale-user"),
        ];
        let hostile = vec![
            stale("x-erpx-context-record", "smuggled-1"),
            stale("X-ERPX-CONTEXT-RECORD", "smuggled-2"),
            stale("x-erpx-context-module", "smuggled-module"),
            stale("x-erpx-context-proof", "smuggled-proof"),
            stale("x-erpx-context-company", "smuggled-co"),
            stale("x-erpx-context-user", "smuggled-user"),
            stale("x-custom", "kept"),
        ];
        let context =
            Context::new("co1", "as1", 3, 1, Some("branch-1".to_owned()), None).expect("context");
        fn values<'a>(sent: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            sent.iter()
                .filter(|(held, _)| held.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>()
        }
        let rec = Rec::new(200, "{}");
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            base.clone(),
            rec.clone(),
        )
        .with_context(context.clone())
        .with_context_user("u-1");
        port.get_with_extra("/commerce/return-lines", &hostile, Some("order-9"))
            .expect("get");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let sent = &calls[0].2;
        assert_eq!(values(sent, "x-erpx-context-record"), vec!["order-9"]);
        assert_eq!(values(sent, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(sent, "x-erpx-context-user"), vec!["u-1"]);
        assert_eq!(values(sent, "x-custom"), vec!["kept"]);
        for name in [
            "x-erpx-context-module",
            "x-erpx-context-proof",
            "x-erpx-context-role",
        ] {
            assert!(values(sent, name).is_empty(), "{name}");
        }
        assert_eq!(
            sent.last().map(|held| held.0.as_str()),
            Some("x-erpx-context-record")
        );
        let rec = Rec::new(200, "{}");
        let port = HttpSalesPort::new(
            "https://sales.example.test",
            "acme",
            base,
            rec.clone(),
        )
        .with_context(context)
        .with_context_user("u-1");
        let mut post_extra = hostile;
        post_extra.push(stale("content-type", "application/json"));
        port.post("/crm/leads", "{}", &post_extra).expect("post");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let sent = &calls[0].2;
        assert!(values(sent, "x-erpx-context-record").is_empty());
        assert_eq!(values(sent, "content-type"), vec!["application/json"]);
        assert_eq!(values(sent, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(sent, "x-erpx-context-user"), vec!["u-1"]);
        for name in [
            "x-erpx-context-module",
            "x-erpx-context-proof",
            "x-erpx-context-role",
        ] {
            assert!(values(sent, name).is_empty(), "{name}");
        }
    }

    fn lead_in() -> PlLeadIn {
        PlLeadIn {
            branch_id: "branch-1".to_owned(),
            title: "Office installation".to_owned(),
            contact_name: "Synthetic contact".to_owned(),
            contact_detail: "contact@example.test".to_owned(),
            source: "referral".to_owned(),
            source_evidence: None,
            source_kind: None,
            source_id: None,
            campaign_id: None,
            account_id: None,
            contact_id: None,
            brief: "Install office".to_owned(),
            due_date: "2026-11-20".to_owned(),
        }
    }

    const KEY: &str = "sales-lead-new-0123456789abcdef0123456789ab";

    #[test]
    fn pl_create_shape_and_receipt() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"lead-sales-lead-new-0123456789abcdef0123456789ab","version":1},"context":{"companyId":"co"}}"#,
        );
        let port = http(rec.clone());
        let receipt = run(port.create_lead(&lead_in(), KEY)).expect("create must succeed");
        assert_eq!(receipt.id, "lead-sales-lead-new-0123456789abcdef0123456789ab");
        assert_eq!(receipt.version, 1);
        assert_eq!(receipt.opportunity_id, None);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let (method, url, headers, body) = &calls[0];
        assert_eq!(method, "POST");
        assert!(url.ends_with("/crm/leads"), "{url}");
        assert_eq!(header(headers, "idempotency-key"), Some(KEY));
        assert_eq!(header(headers, "content-type"), Some("application/json"));
        let sent: Value = serde_json::from_str(body).expect("json body");
        assert_eq!(
            sent.get("branchId").and_then(Value::as_str),
            Some("branch-1")
        );
        assert_eq!(
            sent.get("title").and_then(Value::as_str),
            Some("Office installation")
        );
        assert_eq!(
            sent.get("dueDate").and_then(Value::as_str),
            Some("2026-11-20")
        );
        assert!(
            sent.get("sourceKind").is_none(),
            "absent optionals stay absent"
        );
        assert!(sent.get("accountId").is_none());
        assert!(sent.get("unknown").is_none());
    }

    #[test]
    fn pl_create_validation_stays_local() {
        let rec = Rec::new(200, r#"{"data":{"id":"lead-1","version":1}}"#);
        let port = http(rec.clone());
        let mut bad_title = lead_in();
        bad_title.title = "ab".to_owned();
        assert!(matches!(
            run(port.create_lead(&bad_title, KEY)),
            Err(SalesError::Invalid(_))
        ));
        let mut contact_only = lead_in();
        contact_only.contact_id = Some("contact-1".to_owned());
        assert!(matches!(
            run(port.create_lead(&contact_only, KEY)),
            Err(SalesError::Invalid(_))
        ));
        let mut bad_due = lead_in();
        bad_due.due_date = "2026-02-30".to_owned();
        assert!(matches!(
            run(port.create_lead(&bad_due, KEY)),
            Err(SalesError::Invalid(_))
        ));
        let mut bad_kind = lead_in();
        bad_kind.source_kind = Some("carrier-pigeon".to_owned());
        assert!(matches!(
            run(port.create_lead(&bad_kind, KEY)),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty(), "invalid creates must not send");
    }

    #[test]
    fn pl_create_rejects_other_branch_without_sending() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"lead-sales-lead-new-0123456789abcdef0123456789ab","version":1},"context":{}}"#,
        );
        let port = http_branch(rec.clone());
        let mut other = lead_in();
        other.branch_id = "branch-2".to_owned();
        assert!(matches!(
            run(port.create_lead(&other, KEY)),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty(), "branch mismatch must not send");
        let receipt = run(port.create_lead(&lead_in(), KEY)).expect("matching branch creates");
        assert_eq!(receipt.id, "lead-sales-lead-new-0123456789abcdef0123456789ab");
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn pl_qualify_shape_and_receipt() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"lead-1","opportunityId":"opp-1","version":2},"context":{}}"#,
        );
        let port = http(rec.clone());
        let input = PlQualifyIn {
            customer_id: "customer-1".to_owned(),
            expected_value: "1000.00".to_owned(),
            close_date: "2026-11-30".to_owned(),
            reason: "Reviewed customer".to_owned(),
        };
        let receipt = run(port.qualify_lead("lead-1", 1, &input, KEY)).expect("qualify");
        assert_eq!(receipt.opportunity_id.as_deref(), Some("opp-1"));
        assert_eq!(receipt.version, 2);
        let calls = rec.calls();
        let (method, url, _, body) = &calls[0];
        assert_eq!(method, "POST");
        assert!(
            url.ends_with("/crm/leads/lead-1/qualification/changes"),
            "{url}"
        );
        let sent: Value = serde_json::from_str(body).expect("json body");
        assert_eq!(sent.get("action").and_then(Value::as_str), Some("qualify"));
        assert_eq!(sent.get("expectedVersion").and_then(Value::as_i64), Some(1));
        assert_eq!(
            sent.get("customerId").and_then(Value::as_str),
            Some("customer-1")
        );
        assert_eq!(
            sent.get("expectedValue").and_then(Value::as_str),
            Some("1000.00")
        );
    }

    #[test]
    fn pl_qualify_validation_and_mismatch_fail_closed() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"lead-1","opportunityId":"opp-1","version":2}}"#,
        );
        let port = http(rec.clone());
        let bad_value = PlQualifyIn {
            customer_id: "customer-1".to_owned(),
            expected_value: "1.005".to_owned(),
            close_date: "2026-11-30".to_owned(),
            reason: "Reviewed customer".to_owned(),
        };
        assert!(matches!(
            run(port.qualify_lead("lead-1", 1, &bad_value, KEY)),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let good = PlQualifyIn {
            expected_value: "1000.00".to_owned(),
            ..bad_value
        };
        let wrong_version = Rec::new(
            200,
            r#"{"data":{"id":"lead-1","opportunityId":"opp-1","version":9}}"#,
        );
        let port2 = http(wrong_version);
        assert!(matches!(
            run(port2.qualify_lead("lead-1", 1, &good, KEY)),
            Err(SalesError::Unavailable(_))
        ));
        let no_opportunity = Rec::new(
            200,
            r#"{"data":{"id":"lead-1","opportunityId":null,"version":2}}"#,
        );
        let port3 = http(no_opportunity);
        assert!(matches!(
            run(port3.qualify_lead("lead-1", 1, &good, KEY)),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn pl_change_lead_shapes_bare_receipt() {
        let rec = Rec::new(200, r#"{"id":"lead-1","opportunityId":null,"version":2}"#);
        let port = http(rec.clone());
        let change = PlLeadChange {
            action: PlLeadAct::Reassign,
            owner_id: Some("user-2".to_owned()),
            due_date: Some("2026-12-01".to_owned()),
            reason: "Owner on leave".to_owned(),
        };
        let receipt = run(port.change_lead("lead-1", 1, &change, KEY)).expect("reassign");
        assert_eq!(receipt.version, 2);
        assert_eq!(receipt.opportunity_id, None);
        let calls = rec.calls();
        assert!(
            calls[0].1.ends_with("/crm/leads/lead-1/changes"),
            "{}",
            calls[0].1
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("json body");
        assert_eq!(sent.get("action").and_then(Value::as_str), Some("reassign"));
        assert_eq!(sent.get("ownerId").and_then(Value::as_str), Some("user-2"));
        assert_eq!(
            sent.get("dueDate").and_then(Value::as_str),
            Some("2026-12-01")
        );
        let disqualify = PlLeadChange {
            action: PlLeadAct::Disqualify,
            owner_id: None,
            due_date: None,
            reason: "Not a fit".to_owned(),
        };
        let rec2 = Rec::new(
            200,
            r#"{"data":{"id":"lead-1","opportunityId":null,"version":2},"context":{}}"#,
        );
        let port2 = http(rec2.clone());
        run(port2.change_lead("lead-1", 1, &disqualify, KEY)).expect("disqualify");
        let sent2: Value = serde_json::from_str(&rec2.calls()[0].3).expect("json body");
        assert_eq!(
            sent2.get("action").and_then(Value::as_str),
            Some("disqualify")
        );
        assert!(sent2.get("ownerId").is_none());
        assert!(sent2.get("dueDate").is_none());
        let bad = PlLeadChange {
            action: PlLeadAct::Reassign,
            owner_id: None,
            due_date: None,
            reason: "Owner on leave".to_owned(),
        };
        assert!(matches!(
            run(port.change_lead("lead-1", 1, &bad, KEY)),
            Err(SalesError::Invalid(_))
        ));
    }

    #[test]
    fn pl_change_opportunity_shapes_and_local_validation() {
        let link = PlOppIn {
            action: PlOppAct::LinkQuote,
            quote_id: Some("quote-1".to_owned()),
            quote_version: Some(3),
            loss_reason: None,
            sales_id: None,
            sales_version: None,
            reservation_id: None,
            property_id: None,
            reason: "Quotation approved".to_owned(),
        };
        let rec = Rec::new(
            200,
            r#"{"id":"lead-1","version":5,"leadVersion":2,"stage":"proposal"}"#,
        );
        let port = http(rec.clone());
        let receipt = run(port.change_opportunity("lead-1", 4, 1, &link, KEY)).expect("link");
        assert_eq!(receipt.stage, "proposal");
        assert_eq!(receipt.lead_version, 2);
        let sent: Value = serde_json::from_str(&rec.calls()[0].3).expect("json body");
        assert_eq!(
            sent.get("action").and_then(Value::as_str),
            Some("link-quote")
        );
        assert_eq!(sent.get("quoteId").and_then(Value::as_str), Some("quote-1"));
        assert_eq!(sent.get("quoteVersion").and_then(Value::as_i64), Some(3));
        assert_eq!(sent.get("expectedVersion").and_then(Value::as_i64), Some(4));
        assert_eq!(sent.get("leadVersion").and_then(Value::as_i64), Some(1));
        let win_pms = PlOppIn {
            action: PlOppAct::WinPms,
            quote_id: None,
            quote_version: None,
            loss_reason: None,
            sales_id: None,
            sales_version: None,
            reservation_id: Some("reservation-1".to_owned()),
            property_id: None,
            reason: "Stay confirmed".to_owned(),
        };
        assert!(matches!(
            run(port.change_opportunity("lead-1", 4, 1, &win_pms, KEY)),
            Err(SalesError::Invalid(_))
        ));
        assert_eq!(rec.calls().len(), 1, "invalid win-pms must not send");
        let lose = PlOppIn {
            action: PlOppAct::Lose,
            loss_reason: None,
            reason: "Budget cut".to_owned(),
            ..win_pms
        };
        let rec2 = Rec::new(
            200,
            r#"{"id":"lead-1","version":5,"leadVersion":2,"stage":"lost"}"#,
        );
        let port2 = http(rec2.clone());
        run(port2.change_opportunity("lead-1", 4, 1, &lose, KEY)).expect("lose");
        let sent2: Value = serde_json::from_str(&rec2.calls()[0].3).expect("json body");
        assert_eq!(
            sent2.get("lossReason").and_then(Value::as_str),
            Some("other")
        );
    }

    #[test]
    fn pl_write_forbidden_and_receipt_mismatch() {
        let denied = Rec::new(
            403,
            r#"{"error":{"code":"CRM_LEAD_SALES_REQUIRED","message":"no sales"}}"#,
        );
        let port = http(denied);
        assert!(matches!(
            run(port.create_lead(&lead_in(), KEY)),
            Err(SalesError::Forbidden)
        ));
        let extra = Rec::new(
            200,
            r#"{"data":{"id":"lead-sales-lead-new-0123456789abcdef0123456789ab","version":1,"unexpected":true}}"#,
        );
        let port2 = http(extra);
        assert!(matches!(
            run(port2.create_lead(&lead_in(), KEY)),
            Err(SalesError::Unavailable(_))
        ));
        let wrong = Rec::new(
            200,
            r#"{"data":{"id":"lead-9","version":1}}"#,
        );
        let port2 = http(wrong);
        assert!(matches!(
            run(port2.create_lead(&lead_in(), KEY)),
            Err(SalesError::Unavailable(_))
        ));
        let opp_stage = Rec::new(
            200,
            r#"{"id":"lead-1","version":5,"leadVersion":2,"stage":"won"}"#,
        );
        let port3 = http(opp_stage);
        let link = PlOppIn {
            action: PlOppAct::LinkQuote,
            quote_id: Some("quote-1".to_owned()),
            quote_version: Some(3),
            loss_reason: None,
            sales_id: None,
            sales_version: None,
            reservation_id: None,
            property_id: None,
            reason: "Quotation approved".to_owned(),
        };
        assert!(matches!(
            run(port3.change_opportunity("lead-1", 4, 1, &link, KEY)),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn pl_write_default_port_is_unavailable() {
        struct Stub;
        impl SalesPort for Stub {
            fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
        }
        assert!(matches!(
            run(Stub.create_lead(&lead_in(), KEY)),
            Err(SalesError::Unavailable(_))
        ));
        let qualify = PlQualifyIn {
            customer_id: "customer-1".to_owned(),
            expected_value: "10.00".to_owned(),
            close_date: "2026-11-30".to_owned(),
            reason: "Reviewed customer".to_owned(),
        };
        assert!(matches!(
            run(Stub.qualify_lead("lead-1", 1, &qualify, KEY)),
            Err(SalesError::Unavailable(_))
        ));
    }
}

#[cfg(test)]
mod rt_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct RtRec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: Arc<(u16, String)>,
    }

    impl RtRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for RtRec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("get is not used by commands".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                format!("POST {body}"),
                url.to_owned(),
                headers.to_vec(),
            ));
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by commands".to_owned())
        }
    }

    fn rt_http(rec: RtRec) -> HttpSalesPort<RtRec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn request_in() -> RtRequestIn {
        RtRequestIn {
            expected_version: 2,
            date: "2026-12-01".to_owned(),
            reason: "Customer refused the goods".to_owned(),
            lines: vec![RtLineIn {
                line_id: "fline-1".to_owned(),
                quantity_milli: 1500,
                allocations: vec![RtAllocationIn {
                    lot_id: "lot-1".to_owned(),
                    quantity_milli: 1500,
                }],
                condition: "damaged".to_owned(),
                condition_note: "Crushed corner on arrival".to_owned(),
                quality_due_date: "2026-12-05".to_owned(),
            }],
        }
    }

    #[test]
    fn rt_http_request_shape_and_receipt() {
        let rec = RtRec::new(
            200,
            r#"{"data":{"id":"return-sales-return-request-ful-1-v2-abcdef0123456789","orderId":"order-1","status":"requested","version":1},"context":{}}"#,
        );
        let port = rt_http(rec.clone());
        let got = run(port.request_return(
            "ful-1",
            &request_in(),
            "sales-return-request-ful-1-v2-abcdef0123456789",
        ))
        .expect("request");
        assert_eq!(got.id, "return-sales-return-request-ful-1-v2-abcdef0123456789");
        assert_eq!(got.order_id, "order-1");
        assert_eq!(got.status, "requested");
        assert_eq!(got.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/fulfillments/ful-1/returns"
        );
        let sent: Value =
            serde_json::from_str(calls[0].0.trim_start_matches("POST ")).expect("body");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["date"], "2026-12-01");
        assert_eq!(sent["reason"], "Customer refused the goods");
        assert_eq!(sent["lines"][0]["lineId"], "fline-1");
        assert_eq!(sent["lines"][0]["quantity"], "1.5");
        assert_eq!(sent["lines"][0]["allocations"][0]["lotId"], "lot-1");
        assert_eq!(sent["lines"][0]["allocations"][0]["quantity"], "1.5");
        assert_eq!(sent["lines"][0]["condition"], "damaged");
        assert_eq!(
            sent["lines"][0]["conditionNote"],
            "Crushed corner on arrival"
        );
        assert_eq!(sent["lines"][0]["qualityDueDate"], "2026-12-05");
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("sales-return-request-ful-1-v2-abcdef0123456789")
        );
    }

    #[test]
    fn rt_http_decide_shapes_and_receipts() {
        let rec = RtRec::new(
            200,
            r#"{"data":{"id":"return-1","status":"approved","version":2,"creditJournalId":"credit-1","stockJournalId":"stock-1"},"context":{}}"#,
        );
        let port = rt_http(rec.clone());
        let got = run(port.decide_return(
            "return-1",
            RtAct::Approve,
            1,
            "Goods checked and accepted",
            "sales-return-decide-return-1-approve-v1-abcdef0123456789",
        ))
        .expect("approve");
        assert_eq!(got.status, "approved");
        assert_eq!(got.version, 2);
        assert_eq!(got.credit_journal_id.as_deref(), Some("credit-1"));
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/returns/return-1/approve"
        );
        let sent: Value =
            serde_json::from_str(calls[0].0.trim_start_matches("POST ")).expect("body");
        assert_eq!(sent["expectedVersion"], 1);
        assert_eq!(sent["reason"], "Goods checked and accepted");
        let rec = RtRec::new(
            200,
            r#"{"data":{"id":"return-1","status":"rejected","version":2},"context":{}}"#,
        );
        let port = rt_http(rec.clone());
        let got = run(port.decide_return(
            "return-1",
            RtAct::Reject,
            1,
            "Goods already consumed",
            "sales-return-decide-return-1-reject-v1-abcdef0123456789",
        ))
        .expect("reject");
        assert_eq!(got.status, "rejected");
        assert_eq!(got.credit_journal_id, None);
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/returns/return-1/reject"
        );
    }

    #[test]
    fn rt_http_complete_shape_and_receipts() {
        let rec = RtRec::new(
            200,
            r#"{"data":{"id":"return-1","orderId":"order-1","status":"posted","version":3,"creditedMinor":1000,"refundMinor":250,"refundId":"refund-return-1"},"context":{}}"#,
        );
        let port = rt_http(rec.clone());
        let got = run(port.complete_return(
            "return-1",
            2,
            Some("fx-gain-1"),
            None,
            "sales-return-complete-return-1-v2-abcdef0123456789",
        ))
        .expect("complete");
        assert_eq!(got.status, "posted");
        assert_eq!(got.credited_minor, 1000);
        assert_eq!(got.refund_minor, 250);
        assert_eq!(got.refund_id.as_deref(), Some("refund-return-1"));
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/returns/return-1/complete"
        );
        let sent: Value =
            serde_json::from_str(calls[0].0.trim_start_matches("POST ")).expect("body");
        assert_eq!(sent["fxGainAccountId"], "fx-gain-1");
        assert!(
            sent.get("fxLossAccountId").is_none(),
            "absent optionals stay absent"
        );
        let rec = RtRec::new(
            200,
            r#"{"data":{"id":"return-1","orderId":"order-1","status":"posted","version":3,"creditedMinor":1250,"refundMinor":0,"refundId":null},"context":{}}"#,
        );
        let port = rt_http(rec.clone());
        let got = run(port.complete_return(
            "return-1",
            2,
            None,
            None,
            "sales-return-complete-return-1-v2-abcdef0123456789",
        ))
        .expect("complete without refund");
        assert_eq!(got.refund_id, None);
    }

    #[test]
    fn rt_validation_stays_local() {
        let key = "sales-return-request-ful-1-v2-abcdef0123456789";
        let mut cases: Vec<RtRequestIn> = Vec::new();
        let mut bad = request_in();
        bad.lines[0].quantity_milli = 0;
        cases.push(bad);
        let mut bad = request_in();
        bad.lines[0].condition = "broken".to_owned();
        cases.push(bad);
        let mut bad = request_in();
        bad.reason = "no".to_owned();
        cases.push(bad);
        let mut bad = request_in();
        bad.date = "2026-13-01".to_owned();
        cases.push(bad);
        let mut bad = request_in();
        bad.lines.push(bad.lines[0].clone());
        cases.push(bad);
        let mut bad = request_in();
        bad.lines[0].allocations[0].quantity_milli = 1000;
        cases.push(bad);
        let mut bad = request_in();
        let dup_lot = bad.lines[0].allocations[0].clone();
        bad.lines[0].allocations.push(dup_lot);
        cases.push(bad);
        for input in &cases {
            let rec = RtRec::new(200, "{}");
            let port = rt_http(rec.clone());
            assert!(
                matches!(
                    run(port.request_return("ful-1", input, key)),
                    Err(SalesError::Invalid(_))
                ),
                "{input:?}"
            );
            assert!(rec.calls().is_empty(), "invalid returns must not send");
        }
        let rec = RtRec::new(200, "{}");
        let port = rt_http(rec.clone());
        assert!(matches!(
            run(port.complete_return("return-1", 2, Some(""), None, key)),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty(), "invalid completion must not send");
    }

    #[test]
    fn rt_receipt_mismatch_and_denied_fail_closed() {
        let rec = RtRec::new(
            200,
            r#"{"data":{"id":"return-9","orderId":"order-1","status":"requested","version":1},"context":{}}"#,
        );
        let port = rt_http(rec.clone());
        assert!(matches!(
            run(port.request_return(
                "ful-1",
                &request_in(),
                "sales-return-request-ful-1-v2-abcdef0123456789"
            )),
            Err(SalesError::Unavailable(_))
        ));
        let rec = RtRec::new(
            200,
            r#"{"data":{"id":"return-9","status":"approved","version":2,"creditJournalId":"credit-1"},"context":{}}"#,
        );
        let port = rt_http(rec.clone());
        assert!(matches!(
            run(port.decide_return(
                "return-1",
                RtAct::Approve,
                1,
                "Checked goods",
                "sales-return-decide-return-1-approve-v1-abcdef0123456789"
            )),
            Err(SalesError::Unavailable(_))
        ));
        let rec = RtRec::new(
            200,
            r#"{"data":{"id":"return-1","orderId":"order-1","status":"posted","version":3,"creditedMinor":100,"refundMinor":50,"refundId":null},"context":{}}"#,
        );
        let port = rt_http(rec.clone());
        assert!(matches!(
            run(port.complete_return(
                "return-1",
                2,
                None,
                None,
                "sales-return-complete-return-1-v2-abcdef0123456789"
            )),
            Err(SalesError::Unavailable(_))
        ));
        let rec = RtRec::new(
            403,
            r#"{"error":{"code":"INDEPENDENT_APPROVER_REQUIRED","message":"A different commerce manager must review the return."}}"#,
        );
        let port = rt_http(rec.clone());
        assert!(matches!(
            run(port.decide_return(
                "return-1",
                RtAct::Approve,
                1,
                "Checked goods",
                "sales-return-decide-return-1-approve-v1-abcdef0123456789"
            )),
            Err(SalesError::Forbidden)
        ));
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn rt_default_port_is_unavailable() {
        struct Stub;

        impl SalesPort for Stub {
            fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
        }

        assert!(matches!(
            run(Stub.request_return(
                "ful-1",
                &request_in(),
                "sales-return-request-ful-1-v2-abcdef0123456789"
            )),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.decide_return(
                "return-1",
                RtAct::Approve,
                1,
                "Checked goods",
                "sales-return-decide-return-1-approve-v1-abcdef0123456789"
            )),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.complete_return(
                "return-1",
                2,
                None,
                None,
                "sales-return-complete-return-1-v2-abcdef0123456789"
            )),
            Err(SalesError::Unavailable(_))
        ));
    }
}

#[cfg(test)]
mod st_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct StRec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: Arc<(u16, String)>,
        reads: Vec<(String, String)>,
        lost_post: bool,
        first_cart: Option<String>,
    }

    impl StRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reads: Vec::new(),
                lost_post: false,
                first_cart: None,
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for StRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            if let Some(body) = &self.first_cart {
                if self.calls().len() == 1 && url.ends_with("/ecommerce/carts/cart-1") {
                    return Ok(TransportResponse { status: 200, body: body.clone() });
                }
            }
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reads.iter()
                    .find(|(suffix, _)| url.ends_with(suffix.as_str()))
                    .map(|(_, body)| body.clone())
                    .unwrap_or_else(|| self.reply.1.clone()),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                format!("POST {body}"),
                url.to_owned(),
                headers.to_vec(),
            ));
            if self.lost_post {
                return Err("Connection interrupted.".into());
            }
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by settlement".to_owned())
        }
    }

    fn st_http(rec: StRec) -> HttpSalesPort<StRec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn invoice_row() -> Value {
        serde_json::json!({
            "id": "inv-1",
            "invoice_number": "INV-1",
            "party_name": "Globex",
            "currency": "THB",
            "status": "posted",
            "version": 3,
            "kind": "receivable",
            "source_type": "commerce_fulfillment",
            "invoice_date": "2026-12-01",
            "outstanding_minor": 2550,
            "total_minor": 10000
        })
    }

    fn settle_in() -> StSettleIn {
        StSettleIn {
            period_id: None,
            bank_account_id: Some(" bank-1 ".to_owned()),
            payment_slip_id: None,
            attachment_set_ids: vec!["set-1".to_owned(), "set-2".to_owned()],
            expected_version: 2,
            date: "2026-12-02".to_owned(),
            amount_minor: 2550,
            reference: " PAY-1 ".to_owned(),
        }
    }

    #[test]
    fn facts_parse_the_finance_invoice_row() {
        let rec = StRec::new(200, &serde_json::json!({"data": invoice_row()}).to_string());
        let port = st_http(rec.clone());
        let got = run(port.invoice_facts("inv-1")).expect("facts");
        assert_eq!(
            got,
            Some(StInvoice {
                id: "inv-1".to_owned(),
                number: "INV-1".to_owned(),
                counterparty: "Globex".to_owned(),
                currency: "THB".to_owned(),
                status: "posted".to_owned(),
                version: 3,
                invoice_date: "2026-12-01".to_owned(),
                outstanding_minor: 2550,
                total_minor: 10000,
            })
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0].1.ends_with("/finance/invoices/inv-1"),
            "{}",
            calls[0].1
        );
    }

    fn ec_cart_row() -> Value {
        serde_json::json!({
            "id": "cart-1",
            "companyId": "co1",
            "branchId": "bkk",
            "departmentId": null,
            "channelId": "chan-1",
            "partyId": "party-1",
            "warehouseId": "wh-1",
            "currency": "THB",
            "status": "open",
            "version": 2,
            "lines": [{
                "id": "line-1",
                "listingId": "lst-1",
                "listingVersion": 3,
                "productId": "prod-1",
                "quantityMilli": 1500,
                "priceMinor": 2500,
                "ordinal": 0
            }]
        })
    }

    #[test]
    fn ec_cart_parses_scoped_row_and_rejects_foreign_stale_and_other_id() {
        let bad = SalesError::Unavailable("malformed ecommerce cart".to_owned());
        let got =
            ec_cart_of(&ec_cart_row(), "cart-1", Some("co1"), Some("bkk"), None, Some(2))
                .expect("cart");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.branch_id, "bkk");
        assert_eq!(got.department_id, None);
        assert_eq!(got.lines.len(), 1);
        assert_eq!(got.lines[0].quantity_milli, 1500);
        assert_eq!(
            ec_cart_of(&ec_cart_row(), "cart-1", Some("co2"), Some("bkk"), None, None),
            Err(bad.clone())
        );
        assert_eq!(
            ec_cart_of(&ec_cart_row(), "cart-1", Some("co1"), Some("other"), None, None),
            Err(bad.clone())
        );
        assert_eq!(
            ec_cart_of(&ec_cart_row(), "cart-1", Some("co1"), Some("bkk"), Some("sales"), None),
            Err(bad.clone())
        );
        assert_eq!(
            ec_cart_of(&ec_cart_row(), "cart-1", Some("co1"), Some("bkk"), None, Some(1)),
            Err(SalesError::Unavailable(
                "ecommerce cart version mismatch".to_owned()
            ))
        );
        assert_eq!(
            ec_cart_of(&ec_cart_row(), "cart-9", Some("co1"), Some("bkk"), None, None),
            Err(SalesError::Unavailable(
                "ecommerce cart id mismatch".to_owned()
            ))
        );
        let mut dup = ec_cart_row();
        let first_line = dup["lines"][0].clone();
        dup["lines"]
            .as_array_mut()
            .expect("lines")
            .push(first_line);
        assert!(ec_cart_of(&dup, "cart-1", Some("co1"), Some("bkk"), None, None).is_err());
        for field in ["branchId", "channelId", "partyId", "warehouseId"] {
            let mut dotted = ec_cart_row();
            dotted[field] = Value::String("..".to_owned());
            assert_eq!(
                ec_cart_of(&dotted, "cart-1", Some("co1"), Some("bkk"), None, None),
                Err(bad.clone()),
                "{field}"
            );
        }
        let mut dotted_line = ec_cart_row();
        dotted_line["lines"][0]["productId"] = Value::String(".".to_owned());
        assert_eq!(
            ec_cart_of(&dotted_line, "cart-1", Some("co1"), Some("bkk"), None, None),
            Err(bad.clone())
        );
        let mut unicode = ec_cart_row();
        unicode["id"] = Value::String("\u{304b}\u{3054}-\u{fc}-1".to_owned());
        unicode["lines"][0]["listingId"] = Value::String("\u{76ee}\u{9332}-0".to_owned());
        assert!(
            ec_cart_of(
                &unicode,
                "\u{304b}\u{3054}-\u{fc}-1",
                Some("co1"),
                Some("bkk"),
                None,
                None
            )
            .is_ok()
        );
    }

    fn ec_scope() -> Value {
        serde_json::json!({
            "userId": "user-1", "companyId": "co1", "assignmentId": "asg1",
            "revision": 7, "assignmentVersion": 3,
            "branchSlug": "bkk", "branchId": "bkk",
            "departmentSlug": null, "departmentId": null
        })
    }

    #[test]
    fn ec_http_cart_matches_selected_slugs_to_authorized_ids_only() {
        let mut scope = ec_scope();
        scope["branchId"] = "branch-42".into();
        scope["departmentSlug"] = "shop".into();
        scope["departmentId"] = "dept-12".into();
        let mut cart = ec_cart_row();
        cart["branchId"] = "branch-42".into();
        cart["departmentId"] = "dept-12".into();
        let read = |scope: &Value, row: &Value| {
            let body = serde_json::json!({"context": scope, "data": row}).to_string();
            let rec = StRec::new(200, &body);
            let port = st_http(rec.clone()).with_context_user("user-1").with_context(
                Context::new("co1", "asg1", 7, 3, Some("bkk".into()), Some("shop".into())).expect("scope"),
            );
            let result = run(port.ecommerce_cart("cart-1", Some(2)));
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert!(calls[0].2.iter().any(|(key, value)| key == "x-erpx-workspace-branch" && value == "bkk"));
            assert!(calls[0].2.iter().any(|(key, value)| key == "x-erpx-workspace-department" && value == "shop"));
            result
        };
        let got = read(&scope, &cart).expect("scope").expect("cart");
        assert_eq!(got.branch_id, "branch-42");
        assert_eq!(got.department_id.as_deref(), Some("dept-12"));
        for key in ["branchId", "branchSlug", "departmentId", "departmentSlug", "userId",
            "companyId", "assignmentId", "assignmentVersion", "revision"] {
            let mut other = scope.clone();
            other[key] = "other".into();
            assert!(read(&other, &cart).is_err(), "{key}");
            other[key] = Value::Null;
            assert!(read(&other, &cart).is_err(), "{key}");
        }
        cart["branchId"] = "bkk".into();
        assert!(read(&scope, &cart).is_err());
    }

    #[test]
    fn ec_http_cart_gets_scoped_detail_with_current_context() {
        let body = serde_json::json!({
            "data": ec_cart_row(),
            "context": ec_scope()
        })
        .to_string();
        let rec = StRec::new(200, &body);
        let port = st_http(rec.clone()).with_context_user("user-1");
        let got = run(port.ecommerce_cart("cart-1", Some(2)))
            .expect("cart")
            .expect("match");
        assert_eq!(got.id, "cart-1");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.branch_id, "bkk");
        assert_eq!(got.version, 2);
        assert_eq!(got.lines.len(), 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/ecommerce/carts/cart-1"),
            "{}",
            calls[0].1
        );
        let sent = |name: &str| {
            calls[0]
                .2
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        assert_eq!(sent("x-erpx-context-company").as_deref(), Some("co1"));
        assert_eq!(sent("x-erpx-workspace-branch").as_deref(), Some("bkk"));
        assert_eq!(sent("x-erpx-workspace-department"), None);
    }

    #[test]
    fn ec_http_cart_denies_bad_id_version_missing_context_forbidden_and_foreign_row() {
        let rec = StRec::new(200, "{}");
        let port = st_http(rec.clone()).with_context_user("user-1");
        assert!(matches!(
            run(port.ecommerce_cart("bad/id", None)),
            Err(SalesError::Invalid(_))
        ));
        for dotted in [".", "..", "../cart-1", " cart-1", "cart-1 "] {
            assert!(
                matches!(
                    run(port.ecommerce_cart(dotted, None)),
                    Err(SalesError::Invalid(_))
                ),
                "{dotted:?}"
            );
        }
        assert!(matches!(
            run(port.ecommerce_cart(&"\u{1f600}".repeat(101), None)),
            Err(SalesError::Invalid(_))
        ));
        assert!(matches!(
            run(port.ecommerce_cart("cart-1", Some(0))),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let bare_rec = StRec::new(200, "{}");
        let bare = HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            bare_rec.clone(),
        );
        assert!(matches!(
            run(bare.ecommerce_cart("cart-1", None)),
            Err(SalesError::Invalid(_))
        ));
        assert!(bare_rec.calls().is_empty());
        let denied = st_http(StRec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
        )).with_context_user("user-1");
        assert_eq!(
            run(denied.ecommerce_cart("cart-1", None)),
            Err(SalesError::Forbidden)
        );
        let missing = st_http(StRec::new(
            404,
            r#"{"error":{"code":"CART_NOT_FOUND","message":"Cart not found."}}"#,
        )).with_context_user("user-1");
        assert_eq!(run(missing.ecommerce_cart("cart-9", None)), Ok(None));
        let unmounted = st_http(StRec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )).with_context_user("user-1");
        assert_eq!(
            run(unmounted.ecommerce_cart("cart-1", None)),
            Err(SalesError::NotFound)
        );
        let mut foreign = ec_cart_row();
        foreign["companyId"] = Value::String("co2".to_owned());
        let stale = st_http(StRec::new(
            200,
            &serde_json::json!({"data": foreign, "context": ec_scope()}).to_string(),
        )).with_context_user("user-1");
        assert_eq!(
            run(stale.ecommerce_cart("cart-1", None)),
            Err(SalesError::Unavailable(
                "malformed ecommerce cart".to_owned()
            ))
        );
        let mut other = ec_cart_row();
        other["id"] = Value::String("cart-9".to_owned());
        let wrong = st_http(StRec::new(
            200,
            &serde_json::json!({"data": other, "context": ec_scope()}).to_string(),
        )).with_context_user("user-1");
        assert_eq!(
            run(wrong.ecommerce_cart("cart-1", None)),
            Err(SalesError::Unavailable(
                "ecommerce cart id mismatch".to_owned()
            ))
        );
    }

    fn ec_list_row() -> Value {
        serde_json::json!({
            "id": "cart-1",
            "company_id": "co1",
            "branch_id": "bkk",
            "department_id": null,
            "channel_id": "chan-1",
            "party_id": "party-1",
            "warehouse_id": "wh-1",
            "currency": "THB",
            "status": "open",
            "created_by": "user-1",
            "version": 2,
            "created_at": 10,
            "updated_at": 20
        })
    }

    fn ec_list_body(carts: Value) -> String {
        serde_json::json!({"channels": [], "carts": carts}).to_string()
    }

    #[test]
    fn ec_carts_parses_scoped_rows_and_rejects_stale_foreign_duplicate_and_oversized() {
        let bad = SalesError::Unavailable("malformed ecommerce workspace list".to_owned());
        let got = ec_carts_of(&ec_list_body(serde_json::json!([ec_list_row()])), "co1", Some("bkk"), None)
            .expect("carts");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id, "cart-1");
        assert_eq!(got[0].department_id, None);
        assert_eq!(got[0].version, 2);
        let mut foreign = ec_list_row();
        foreign["company_id"] = Value::String("co2".to_owned());
        assert_eq!(
            ec_carts_of(&ec_list_body(serde_json::json!([foreign])), "co1", Some("bkk"), None),
            Err(bad.clone())
        );
        let mut stale_branch = ec_list_row();
        stale_branch["branch_id"] = Value::String("other".to_owned());
        assert_eq!(
            ec_carts_of(
                &ec_list_body(serde_json::json!([stale_branch])),
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        assert_eq!(
            ec_carts_of(&ec_list_body(serde_json::json!([ec_list_row()])), "co1", Some("bkk"), Some("sales")),
            Err(bad.clone())
        );
        assert_eq!(
            ec_carts_of(
                &ec_list_body(serde_json::json!([ec_list_row(), ec_list_row()])),
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        let many: Vec<Value> = (0..=EC_LIST_MAX).map(|_| ec_list_row()).collect();
        assert_eq!(
            ec_carts_of(&ec_list_body(Value::Array(many)), "co1", Some("bkk"), None),
            Err(bad)
        );
    }

    fn ec_channel_row() -> Value {
        serde_json::json!({
            "id": "chan-1",
            "company_id": "co1",
            "name": "Web",
            "channel_type": "web",
            "configuration_json": "{}",
            "status": "active",
            "created_by": "user-1",
            "reviewed_by": null,
            "version": 1,
            "created_at": 10,
            "updated_at": 20
        })
    }

    fn ec_list_body_ch(channels: Value, carts: Value) -> String {
        serde_json::json!({"channels": channels, "carts": carts}).to_string()
    }

    #[test]
    fn ec_carts_rejects_malformed_foreign_duplicate_channels_without_partial() {
        let bad = SalesError::Unavailable("malformed ecommerce workspace list".to_owned());
        let carts = serde_json::json!([ec_list_row()]);
        let got = ec_carts_of(
            &ec_list_body_ch(serde_json::json!([ec_channel_row()]), carts.clone()),
            "co1",
            Some("bkk"),
            None,
        )
        .expect("carts");
        assert_eq!(got.len(), 1);
        let mut foreign = ec_channel_row();
        foreign["company_id"] = Value::String("co2".to_owned());
        assert_eq!(
            ec_carts_of(
                &ec_list_body_ch(serde_json::json!([foreign]), carts.clone()),
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        let mut drifted = ec_channel_row();
        drifted["status"] = Value::String("unknown".to_owned());
        assert_eq!(
            ec_carts_of(
                &ec_list_body_ch(serde_json::json!([drifted]), carts.clone()),
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        let mut extra = ec_channel_row();
        extra["leak"] = Value::String("x".to_owned());
        assert_eq!(
            ec_carts_of(
                &ec_list_body_ch(serde_json::json!([extra]), carts.clone()),
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        let mut stale = ec_channel_row();
        stale["updated_at"] = serde_json::json!(5);
        assert_eq!(
            ec_carts_of(
                &ec_list_body_ch(serde_json::json!([stale]), carts.clone()),
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        assert_eq!(
            ec_carts_of(
                &ec_list_body_ch(
                    serde_json::json!([ec_channel_row(), ec_channel_row()]),
                    carts
                ),
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad)
        );
    }

    #[test]
    fn ec_channel_lookup_matches_exact_unique_id_and_rejects_foreign_duplicate_and_extra() {
        let bad = SalesError::Unavailable("malformed ecommerce channel".to_owned());
        let carts = serde_json::json!([ec_list_row()]);
        let body = |channels: Value| ec_list_body_ch(channels, carts.clone());
        let got = ec_channel_lookup(
            &body(serde_json::json!([ec_channel_row()])),
            "chan-1",
            "co1",
            Some("bkk"),
            None,
        )
        .expect("channel")
        .expect("match");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.name, "Web");
        assert_eq!(got.channel_type, "web");
        assert_eq!(got.status, "active");
        assert_eq!(got.version, 1);
        assert_eq!(
            ec_channel_lookup(
                &body(serde_json::json!([ec_channel_row()])),
                "chan-9",
                "co1",
                Some("bkk"),
                None
            ),
            Ok(None)
        );
        let mut foreign = ec_channel_row();
        foreign["company_id"] = Value::String("co2".to_owned());
        assert_eq!(
            ec_channel_lookup(
                &body(serde_json::json!([foreign])),
                "chan-1",
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        assert_eq!(
            ec_channel_lookup(
                &body(serde_json::json!([ec_channel_row(), ec_channel_row()])),
                "chan-1",
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        let mut extra = ec_channel_row();
        extra["leak"] = Value::String("x".to_owned());
        assert_eq!(
            ec_channel_lookup(
                &body(serde_json::json!([extra])),
                "chan-1",
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        let mut stale = ec_channel_row();
        stale["updated_at"] = serde_json::json!(5);
        assert_eq!(
            ec_channel_lookup(
                &body(serde_json::json!([stale])),
                "chan-1",
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad.clone())
        );
        let mut drifted = ec_channel_row();
        drifted["status"] = Value::String("unknown".to_owned());
        assert_eq!(
            ec_channel_lookup(
                &body(serde_json::json!([drifted])),
                "chan-1",
                "co1",
                Some("bkk"),
                None
            ),
            Err(bad)
        );
    }

    #[test]
    fn ec_http_channel_lookup_posts_to_workspace_lists_with_current_scope() {
        let rec = StRec::new(
            200,
            &ec_list_body_ch(
                serde_json::json!([ec_channel_row()]),
                serde_json::json!([ec_list_row()]),
            ),
        );
        let port = st_http(rec.clone());
        let got = run(port.ecommerce_channel("chan-1"))
            .expect("channel")
            .expect("match");
        assert_eq!(got.id, "chan-1");
        assert_eq!(got.name, "Web");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.starts_with("POST"), "{}", calls[0].0);
        assert!(
            calls[0]
                .1
                .ends_with("/ecommerce/lane39-workspace-lists"),
            "{}",
            calls[0].1
        );
        let sent = |name: &str| {
            calls[0]
                .2
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        assert_eq!(sent("x-erpx-context-company").as_deref(), Some("co1"));
        assert_eq!(sent("x-erpx-workspace-branch").as_deref(), Some("bkk"));
        assert_eq!(sent("x-erpx-workspace-department"), None);
        assert_eq!(run(port.ecommerce_channel("chan-9")), Ok(None));
        assert!(matches!(
            run(st_http(StRec::new(
                200,
                &ec_list_body_ch(serde_json::json!([ec_channel_row()]), serde_json::json!([ec_list_row()])),
            ))
            .ecommerce_channel("bad/id")),
            Err(SalesError::Invalid(_))
        ));
        let denied = st_http(StRec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
        ));
        assert_eq!(
            run(denied.ecommerce_channel("chan-1")),
            Err(SalesError::Forbidden)
        );
        let mut foreign = ec_channel_row();
        foreign["company_id"] = Value::String("co2".to_owned());
        let stale = st_http(StRec::new(
            200,
            &ec_list_body_ch(
                serde_json::json!([foreign]),
                serde_json::json!([ec_list_row()]),
            ),
        ));
        assert_eq!(
            run(stale.ecommerce_channel("chan-1")),
            Err(SalesError::Unavailable(
                "malformed ecommerce channel".to_owned()
            ))
        );
    }

    fn pl_detail_list_row(id: &str) -> Value {
        serde_json::json!({
            "id": id,
            "company_id": "co1",
            "name": "Standard THB",
            "currency": "THB",
            "customer_id": null,
            "valid_from": "2026-01-01",
            "valid_until": "2026-12-31",
            "max_auto_discount_bps": 500,
            "status": "draft",
            "version": 2,
            "created_by": "user-1",
            "approved_by": null,
            "approval_reason": null,
            "activated_at": null,
            "created_at": 100,
            "updated_at": 200,
            "customer_name": null
        })
    }

    fn pl_detail_item_row(id: &str, list_id: &str, ordinal: i64) -> Value {
        serde_json::json!({
            "id": id,
            "price_list_id": list_id,
            "product_id": format!("prod-{id}"),
            "price_minor": 19900,
            "tax_bps": 700,
            "ordinal": ordinal,
            "sku": "SKU1",
            "product_name": "Widget"
        })
    }

    fn pl_http(rec: StRec) -> HttpSalesPort<StRec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
        .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
    }

    fn pl_detail_body() -> String {
        serde_json::json!({
            "lists": [pl_detail_list_row("pl1"), pl_detail_list_row("pl2")],
            "items": [
                pl_detail_item_row("i2", "pl1", 2),
                pl_detail_item_row("i1", "pl1", 1),
                pl_detail_item_row("i3", "pl2", 0)
            ]
        })
        .to_string()
    }

    #[test]
    fn http_price_list_detail_reads_exact_record_in_context() {
        let rec = StRec::new(200, &pl_detail_body());
        let port = pl_http(rec.clone());
        let got = run(port.price_list_detail("pl1"))
            .expect("detail")
            .expect("match");
        assert_eq!(got.list.id, "pl1");
        assert_eq!(got.list.company_id, "co1");
        assert_eq!(got.items.len(), 2);
        assert_eq!(got.items[0].id, "i1");
        assert_eq!(got.items[1].id, "i2");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.starts_with("GET"), "{}", calls[0].0);
        assert!(
            calls[0].1.ends_with("/sales/price-list-workspace"),
            "{}",
            calls[0].1
        );
        assert_eq!(
            calls[0]
                .2
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("x-erpx-context-company"))
                .map(|(_, value)| value.as_str()),
            Some("co1")
        );
        assert_eq!(run(port.price_list_detail("pl9")), Ok(None));
        assert!(matches!(
            run(port.price_list_detail("bad/id")),
            Err(SalesError::Invalid(_))
        ));
        let denied = pl_http(StRec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
        ));
        assert_eq!(
            run(denied.price_list_detail("pl1")),
            Err(SalesError::Forbidden)
        );
    }

    #[test]
    fn http_price_list_detail_denies_foreign_company_and_missing_context() {
        let mut foreign = pl_detail_list_row("pl1");
        foreign["company_id"] = Value::String("co2".to_owned());
        let body = serde_json::json!({"lists": [foreign], "items": []}).to_string();
        let stale = pl_http(StRec::new(200, &body));
        assert_eq!(
            run(stale.price_list_detail("pl1")),
            Err(SalesError::Unavailable(
                "malformed price-list workspace".to_owned()
            ))
        );
        let rec = StRec::new(200, &pl_detail_body());
        let bare = HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec.clone(),
        );
        assert_eq!(
            run(bare.price_list_detail("pl1")),
            Err(SalesError::Invalid(
                "price list context is required".to_owned()
            ))
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_price_list_detail_denies_scoped_context_before_request() {
        let rec = StRec::new(200, &pl_detail_body());
        let branched = st_http(rec.clone());
        assert_eq!(
            run(branched.price_list_detail("pl1")),
            Err(SalesError::Forbidden)
        );
        let dept_rec = StRec::new(200, &pl_detail_body());
        let departmented = HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            dept_rec.clone(),
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, None, Some("ops".to_owned())).expect("context"),
        );
        assert_eq!(
            run(departmented.price_list_detail("pl1")),
            Err(SalesError::Forbidden)
        );
        assert!(rec.calls().is_empty());
        assert!(dept_rec.calls().is_empty());
    }

    #[test]
    fn ec_http_workspace_lists_posts_to_registered_backend_with_current_scope() {
        let rec = StRec::new(200, &ec_list_body(serde_json::json!([ec_list_row()])));
        let port = st_http(rec.clone());
        let got = run(port.ecommerce_workspace_carts()).expect("carts");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id, "cart-1");
        assert_eq!(got[0].company_id, "co1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.starts_with("POST"), "{}", calls[0].0);
        assert!(
            calls[0]
                .1
                .ends_with("/ecommerce/lane39-workspace-lists"),
            "{}",
            calls[0].1
        );
        let sent = |name: &str| {
            calls[0]
                .2
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        assert_eq!(sent("x-erpx-context-company").as_deref(), Some("co1"));
        assert_eq!(sent("x-erpx-workspace-branch").as_deref(), Some("bkk"));
        assert_eq!(sent("x-erpx-workspace-department"), None);
    }

    #[test]
    fn ec_http_workspace_lists_denies_stale_response_and_missing_context_without_scope() {
        let mut stale = ec_list_row();
        stale["company_id"] = Value::String("co2".to_owned());
        let rec = StRec::new(200, &ec_list_body(serde_json::json!([stale])));
        let port = st_http(rec.clone());
        assert_eq!(
            run(port.ecommerce_workspace_carts()),
            Err(SalesError::Unavailable(
                "malformed ecommerce workspace list".to_owned()
            ))
        );
        assert_eq!(rec.calls().len(), 1);
        let bare_rec = StRec::new(200, &ec_list_body(serde_json::json!([ec_list_row()])));
        let bare = HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            bare_rec.clone(),
        );
        assert!(matches!(
            run(bare.ecommerce_workspace_carts()),
            Err(SalesError::Invalid(_))
        ));
        assert!(bare_rec.calls().is_empty());
    }

    fn ec_listing_row() -> Value {
        serde_json::json!({
            "id": "lst-1",
            "company_id": "co1",
            "channel_id": "chan-1",
            "product_id": "prod-1",
            "title": "Tea",
            "currency": "THB",
            "price_minor": 2500,
            "status": "published",
            "created_by": "user-1",
            "reviewed_by": null,
            "version": 3,
            "created_at": 10,
            "updated_at": 20,
            "product_name": "Green Tea",
            "channel_name": "Web"
        })
    }

    fn ec_rows_body(listings: Value) -> String {
        serde_json::json!({"listings": listings, "checkouts": []}).to_string()
    }

    #[test]
    fn ec_listing_lookup_matches_exact_unique_id_and_rejects_foreign_duplicate_and_extra() {
        let bad = SalesError::Unavailable("malformed ecommerce listing".to_owned());
        let got = ec_listing_lookup(&ec_rows_body(serde_json::json!([ec_listing_row()])), "lst-1", "co1")
            .expect("listing")
            .expect("match");
        assert_eq!(got.company_id, "co1");
        assert_eq!(got.product_id, "prod-1");
        assert_eq!(got.price_minor, 2500);
        assert_eq!(got.version, 3);
        assert_eq!(
            ec_listing_lookup(&ec_rows_body(serde_json::json!([ec_listing_row()])), "lst-9", "co1"),
            Ok(None)
        );
        let mut foreign = ec_listing_row();
        foreign["company_id"] = Value::String("co2".to_owned());
        assert_eq!(
            ec_listing_lookup(&ec_rows_body(serde_json::json!([foreign])), "lst-1", "co1"),
            Err(bad.clone())
        );
        assert_eq!(
            ec_listing_lookup(
                &ec_rows_body(serde_json::json!([ec_listing_row(), ec_listing_row()])),
                "lst-1",
                "co1"
            ),
            Err(bad.clone())
        );
        let mut extra = ec_listing_row();
        extra["created_by_note"] = Value::String("leak".to_owned());
        assert_eq!(
            ec_listing_lookup(&ec_rows_body(serde_json::json!([extra])), "lst-1", "co1"),
            Err(bad)
        );
    }

    #[test]
    fn ec_listing_lookup_rejects_drifted_timestamps_names_pairs_and_checkouts() {
        let bad = SalesError::Unavailable("malformed ecommerce listing".to_owned());
        let mut stale = ec_listing_row();
        stale["updated_at"] = serde_json::json!(5);
        assert_eq!(
            ec_listing_lookup(&ec_rows_body(serde_json::json!([stale])), "lst-1", "co1"),
            Err(bad.clone())
        );
        let mut blank = ec_listing_row();
        blank["title"] = Value::String("   ".to_owned());
        assert_eq!(
            ec_listing_lookup(&ec_rows_body(serde_json::json!([blank])), "lst-1", "co1"),
            Err(bad.clone())
        );
        let mut twin = ec_listing_row();
        twin["id"] = Value::String("lst-2".to_owned());
        assert_eq!(
            ec_listing_lookup(
                &ec_rows_body(serde_json::json!([ec_listing_row(), twin])),
                "lst-1",
                "co1"
            ),
            Err(bad.clone())
        );
        let foreign_checkout = serde_json::json!({
            "listings": [ec_listing_row()],
            "checkouts": [{"id": "x-1", "company_id": "co2"}]
        })
        .to_string();
        assert_eq!(
            ec_listing_lookup(&foreign_checkout, "lst-1", "co1"),
            Err(bad.clone())
        );
        let nested_checkout = serde_json::json!({
            "listings": [ec_listing_row()],
            "checkouts": [{"id": "x-1", "company_id": "co1", "meta": {"leak": true}}]
        })
        .to_string();
        assert_eq!(ec_listing_lookup(&nested_checkout, "lst-1", "co1"), Err(bad));
        let sound_checkout = serde_json::json!({
            "listings": [ec_listing_row()],
            "checkouts": [{"id": "x-1", "company_id": "co1", "status": "confirmed"}]
        })
        .to_string();
        assert!(
            ec_listing_lookup(&sound_checkout, "lst-1", "co1")
                .expect("listing")
                .is_some()
        );
    }

    #[test]
    fn ec_http_listing_lookup_posts_to_workspace_rows_with_current_scope() {
        let rec = StRec::new(200, &ec_rows_body(serde_json::json!([ec_listing_row()])));
        let port = st_http(rec.clone());
        let got = run(port.ecommerce_listing("lst-1"))
            .expect("listing")
            .expect("match");
        assert_eq!(got.id, "lst-1");
        assert_eq!(got.channel_name, "Web");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.starts_with("POST"), "{}", calls[0].0);
        assert!(
            calls[0].1.ends_with("/ecommerce/lane39-workspace-rows"),
            "{}",
            calls[0].1
        );
        let sent = |name: &str| {
            calls[0]
                .2
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        assert_eq!(sent("x-erpx-context-company").as_deref(), Some("co1"));
        assert_eq!(sent("x-erpx-workspace-branch").as_deref(), Some("bkk"));
        assert_eq!(sent("x-erpx-workspace-department"), None);
    }

    #[test]
    fn ec_http_listing_lookup_denies_bad_id_missing_context_forbidden_and_foreign_row() {
        let rec = StRec::new(200, &ec_rows_body(serde_json::json!([ec_listing_row()])));
        let port = st_http(rec.clone());
        assert!(matches!(
            run(port.ecommerce_listing("bad/id")),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let bare_rec = StRec::new(200, &ec_rows_body(serde_json::json!([ec_listing_row()])));
        let bare = HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            bare_rec.clone(),
        );
        assert!(matches!(
            run(bare.ecommerce_listing("lst-1")),
            Err(SalesError::Invalid(_))
        ));
        assert!(bare_rec.calls().is_empty());
        let denied = st_http(StRec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
        ));
        assert_eq!(
            run(denied.ecommerce_listing("lst-1")),
            Err(SalesError::Forbidden)
        );
        let mut foreign = ec_listing_row();
        foreign["company_id"] = Value::String("co2".to_owned());
        let stale = st_http(StRec::new(
            200,
            &ec_rows_body(serde_json::json!([foreign])),
        ));
        assert_eq!(
            run(stale.ecommerce_listing("lst-1")),
            Err(SalesError::Unavailable(
                "malformed ecommerce listing".to_owned()
            ))
        );
    }

    fn ec_checkout_row() -> Value {
        serde_json::json!({
            "id": "checkout-1",
            "cart_id": "cart-1",
            "cart_version": 2,
            "sales_order_id": "order-ecommerce-order-cart-1",
            "sales_order_version": 3,
            "status": "submitted",
            "created_by": "user-1",
            "version": 1,
            "created_at": 10,
            "updated_at": 20,
            "channel_id": "chan-1",
            "party_id": "party-1",
            "warehouse_id": "wh-1",
            "branch_id": "bkk",
            "department_id": null,
            "number": "SO-1",
            "order_state": "submitted"
        })
    }

    fn ec_checkout_body(row: Value) -> String {
        serde_json::json!({"checkout": row}).to_string()
    }

    #[test]
    fn ec_checkout_parses_scoped_row_and_rejects_foreign_stale_and_other_id() {
        let bad = SalesError::Unavailable("malformed ecommerce checkout".to_owned());
        let got = ec_checkout_of(&ec_checkout_body(ec_checkout_row()), "checkout-1", Some("bkk"), None)
            .expect("checkout");
        assert_eq!(got.cart_id, "cart-1");
        assert_eq!(got.sales_order_id, "order-ecommerce-order-cart-1");
        assert_eq!(got.status, "submitted");
        assert_eq!(got.number, "SO-1");
        assert_eq!(got.order_state, "submitted");
        assert_eq!(got.branch_id, "bkk");
        assert_eq!(got.department_id, None);
        assert_eq!(got.version, 1);
        assert_eq!(
            ec_checkout_of(&ec_checkout_body(ec_checkout_row()), "checkout-1", Some("other"), None),
            Err(bad.clone())
        );
        assert_eq!(
            ec_checkout_of(
                &ec_checkout_body(ec_checkout_row()),
                "checkout-1",
                Some("bkk"),
                Some("sales")
            ),
            Err(bad.clone())
        );
        assert_eq!(
            ec_checkout_of(&ec_checkout_body(ec_checkout_row()), "checkout-9", Some("bkk"), None),
            Err(SalesError::Unavailable(
                "ecommerce checkout id mismatch".to_owned()
            ))
        );
        let mut extra = ec_checkout_row();
        extra["company_id"] = Value::String("co1".to_owned());
        assert_eq!(
            ec_checkout_of(&ec_checkout_body(extra), "checkout-1", Some("bkk"), None),
            Err(bad.clone())
        );
        let mut nested = ec_checkout_row();
        nested["status"] = serde_json::json!({"leak": true});
        assert_eq!(
            ec_checkout_of(&ec_checkout_body(nested), "checkout-1", Some("bkk"), None),
            Err(bad.clone())
        );
        let mut drifted = ec_checkout_row();
        drifted["status"] = Value::String("unknown".to_owned());
        assert_eq!(
            ec_checkout_of(&ec_checkout_body(drifted), "checkout-1", Some("bkk"), None),
            Err(bad.clone())
        );
        let mut stale = ec_checkout_row();
        stale["updated_at"] = serde_json::json!(5);
        assert_eq!(
            ec_checkout_of(&ec_checkout_body(stale), "checkout-1", Some("bkk"), None),
            Err(bad)
        );
        assert_eq!(
            ec_checkout_of("{\"data\":{}}", "checkout-1", Some("bkk"), None),
            Err(SalesError::Unavailable(
                "malformed ecommerce checkout".to_owned()
            ))
        );
    }

    #[test]
    fn ec_submit_cart_posts_checkout_then_checks_persisted_order_and_cart() {
        let mut scope = ec_scope();
        scope["branchId"] = "branch-42".into();
        scope["departmentSlug"] = "shop".into();
        scope["departmentId"] = "dept-12".into();
        let mut open = ec_cart_row();
        open["branchId"] = "branch-42".into();
        open["departmentId"] = "dept-12".into();
        let cart = ec_cart_of(&open, "cart-1", Some("co1"), Some("branch-42"), Some("dept-12"), None)
            .expect("cart");
        let context = Context::new("co1", "asg1", 7, 3, Some("bkk".into()), Some("shop".into()))
            .expect("workspace");
        let receipt = serde_json::json!({
            "data": {"id": "ecommerce-checkout-cart-1", "status": "submitted", "version": 1},
            "context": scope
        });
        let valid = receipt.to_string();
        let foreign = serde_json::json!({"context":{"companyId":"co2","userId":"user-1"}}).to_string();
        for (status, response, lost, creator, verified) in [
            ("checked_out", valid.as_str(), false, "user-1", true),
            ("checked_out", "{", false, "user-1", true),
            ("checked_out", "{}", false, "user-1", true),
            ("checked_out", "", true, "user-1", true),
            ("checked_out", "", true, "user-2", false),
            ("checked_out", foreign.as_str(), false, "user-1", false),
            ("open", valid.as_str(), false, "user-1", false),
        ] {
            let mut checkout = ec_checkout_row();
            checkout["id"] = "ecommerce-checkout-cart-1".into();
            checkout["created_by"] = creator.into();
            checkout["branch_id"] = "branch-42".into();
            checkout["department_id"] = "dept-12".into();
            let mut saved = open.clone();
            saved["version"] = 3.into();
            saved["status"] = status.into();
            let detail = serde_json::json!({"context": scope, "data": {
                "checkout": checkout,
                "order": {"order": {
                    "id": "order-ecommerce-order-cart-1", "company_id": "co1",
                    "branch_id": "branch-42", "department_id": "dept-12", "party_id": "party-1",
                    "warehouse_id": "wh-1", "currency": "THB", "kind": "sales",
                    "state": "submitted", "number": "SO-1", "version": 3, "created_by": creator,
                    "order_date": "2026-01-02", "due_date": "2026-01-09"
                }}
            }});
            let mut rec = StRec::new(200, response);
            rec.lost_post = lost;
            rec.first_cart = Some(serde_json::json!({"data": open, "context": scope}).to_string());
            rec.reads = vec![
                ("/ecommerce?id=ecommerce-checkout-cart-1".into(), detail.to_string()),
                ("/ecommerce/carts/cart-1".into(), serde_json::json!({"data": saved, "context": scope}).to_string()),
            ];
            let port = st_http(rec.clone()).with_context(context.clone()).with_context_user("user-1");
            let result = run(port.submit_ecommerce_cart(&cart, "2026-01-02", "2026-01-09"));
            let calls = rec.calls();
            assert_eq!(calls[0].0, "GET");
            assert!(calls[0].1.ends_with("/ecommerce/carts/cart-1"));
            let calls = &calls[1..];
            assert_eq!(calls.len(), if status == "open" || response == foreign.as_str() { 2 } else { 3 });
            assert_eq!(calls[1].0, "GET");
            assert!(calls[1].1.ends_with("/ecommerce/carts/cart-1"));
            assert!(calls[1..].iter().all(|call| call.0 == "GET"));
            assert!(calls[0].1.ends_with("/api/v1/holdings/acme/ecommerce"));
            assert!(calls.iter().all(|call| call.2.iter().any(|(name, value)| {
                name == "x-erpx-context-company" && value == "co1"
            })));
            let key = erpx_client::wire::command_key(
                "ecommerce.checkout",
                &["acme", "co1", "asg1", "user-1", "cart-1", "2", "2026-01-02", "2026-01-09"],
            );
            assert!(calls[0].2.iter().any(|(name, value)| name == "idempotency-key" && value == &key));
            let body = calls[0].0.strip_prefix("POST ").expect("post");
            assert_eq!(serde_json::from_str::<Value>(body).expect("body"), serde_json::json!({
                "entity": "checkout", "cartId": "cart-1", "expectedVersion": 2,
                "orderDate": "2026-01-02", "dueDate": "2026-01-09"
            }));
            if verified {
                let (cart, checkout) = result.expect("verified");
                assert_eq!(checkout.number, "SO-1");
                let refreshed = run(port.checked_out_cart_order(&cart)).expect("refresh");
                assert_eq!(refreshed, checkout);
                assert_eq!(rec.calls().last().expect("read").0, "GET");
                let other = st_http(rec.clone()).with_context(context.clone()).with_context_user("other");
                assert!(run(other.checked_out_cart_order(&cart)).is_err());
                assert_eq!(rec.calls().iter().filter(|call| call.0.starts_with("POST")).count(), 1);
            } else {
                assert!(result.is_err());
            }
        }
    }

    #[test]
    fn ec_submit_cart_denies_foreign_scope_bad_dates_and_revoked_access() {
        let mut cart = ec_cart_of(&ec_cart_row(), "cart-1", Some("co1"), Some("bkk"), None, None)
            .expect("cart");
        let rec = StRec::new(403, "{}");
        let unstamped = st_http(rec.clone());
        assert_eq!(run(unstamped.submit_ecommerce_cart(&cart, "2026-01-02", "2026-01-09")), Err(SalesError::Forbidden));
        let port = unstamped.with_context_user("user-1");
        assert!(run(port.submit_ecommerce_cart(&cart, "2026-01-09", "2026-01-02")).is_err());
        cart.company_id = "co2".into();
        assert_eq!(run(port.submit_ecommerce_cart(&cart, "2026-01-02", "2026-01-09")), Err(SalesError::Forbidden));
        assert!(rec.calls().is_empty());
        cart.company_id = "co1".into();
        assert_eq!(run(port.submit_ecommerce_cart(&cart, "2026-01-02", "2026-01-09")), Err(SalesError::Forbidden));
        assert_eq!(rec.calls().len(), 1);
        assert_eq!(rec.calls()[0].0, "GET");
        let mut revoked = StRec::new(403, "{}");
        revoked.first_cart = Some(serde_json::json!({"data": ec_cart_row(), "context": ec_scope()}).to_string());
        let port = st_http(revoked.clone()).with_context_user("user-1");
        assert_eq!(run(port.submit_ecommerce_cart(&cart, "2026-01-02", "2026-01-09")), Err(SalesError::Forbidden));
        let calls = revoked.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[1].0.starts_with("POST "));
    }

    #[test]
    fn ec_http_checkout_gets_scoped_detail_with_current_context() {
        let rec = StRec::new(200, &ec_checkout_body(ec_checkout_row()));
        let port = st_http(rec.clone());
        let got = run(port.ecommerce_checkout("checkout-1"))
            .expect("checkout")
            .expect("match");
        assert_eq!(got.id, "checkout-1");
        assert_eq!(got.sales_order_id, "order-ecommerce-order-cart-1");
        assert_eq!(got.order_state, "submitted");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/ecommerce/checkouts/checkout-1"),
            "{}",
            calls[0].1
        );
        let sent = |name: &str| {
            calls[0]
                .2
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        assert_eq!(sent("x-erpx-context-company").as_deref(), Some("co1"));
        assert_eq!(sent("x-erpx-workspace-branch").as_deref(), Some("bkk"));
        assert_eq!(sent("x-erpx-workspace-department"), None);
    }

    #[test]
    fn ec_http_checkout_denies_bad_id_missing_context_forbidden_and_foreign_row() {
        let rec = StRec::new(200, "{}");
        let port = st_http(rec.clone());
        assert!(matches!(
            run(port.ecommerce_checkout("bad/id")),
            Err(SalesError::Invalid(_))
        ));
        for dotted in [".", "..", "../checkout-1", " checkout-1", "checkout-1 "] {
            assert!(
                matches!(
                    run(port.ecommerce_checkout(dotted)),
                    Err(SalesError::Invalid(_))
                ),
                "{dotted:?}"
            );
        }
        assert!(matches!(
            run(port.ecommerce_checkout(&"\u{1f600}".repeat(101))),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let bare_rec = StRec::new(200, "{}");
        let bare = HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            bare_rec.clone(),
        );
        assert!(matches!(
            run(bare.ecommerce_checkout("checkout-1")),
            Err(SalesError::Invalid(_))
        ));
        assert!(bare_rec.calls().is_empty());
        let denied = st_http(StRec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
        ));
        assert_eq!(
            run(denied.ecommerce_checkout("checkout-1")),
            Err(SalesError::Forbidden)
        );
        let missing = st_http(StRec::new(
            404,
            r#"{"error":{"code":"CHECKOUT_NOT_FOUND","message":"Checkout not found."}}"#,
        ));
        assert_eq!(run(missing.ecommerce_checkout("checkout-9")), Ok(None));
        let unmounted = st_http(StRec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ));
        assert_eq!(
            run(unmounted.ecommerce_checkout("checkout-1")),
            Err(SalesError::NotFound)
        );
        let mut foreign = ec_checkout_row();
        foreign["branch_id"] = Value::String("other".to_owned());
        let stale = st_http(StRec::new(200, &ec_checkout_body(foreign)));
        assert_eq!(
            run(stale.ecommerce_checkout("checkout-1")),
            Err(SalesError::Unavailable(
                "malformed ecommerce checkout".to_owned()
            ))
        );
        let mut other = ec_checkout_row();
        other["id"] = Value::String("checkout-9".to_owned());
        let wrong = st_http(StRec::new(200, &ec_checkout_body(other)));
        assert_eq!(
            run(wrong.ecommerce_checkout("checkout-1")),
            Err(SalesError::Unavailable(
                "ecommerce checkout id mismatch".to_owned()
            ))
        );
    }

    #[test]
    fn facts_not_found_code_is_none_and_mismatch_is_unavailable() {
        let missing = StRec::new(
            404,
            r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this company."}}"#,
        );
        let port = st_http(missing);
        assert_eq!(run(port.invoice_facts("inv-9")).expect("missing"), None);
        let mut row = invoice_row();
        row["id"] = Value::String("other".to_owned());
        let wrong = StRec::new(200, &serde_json::json!({"data": row}).to_string());
        let port = st_http(wrong);
        assert!(matches!(
            run(port.invoice_facts("inv-1")),
            Err(SalesError::Unavailable(_))
        ));
        let mut short = invoice_row();
        short
            .as_object_mut()
            .expect("row")
            .remove("outstanding_minor");
        let incomplete = StRec::new(200, &serde_json::json!({"data": short}).to_string());
        let port = st_http(incomplete);
        assert!(matches!(
            run(port.invoice_facts("inv-1")),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn facts_empty_id_is_invalid_without_transport() {
        let rec = StRec::new(200, "{}");
        let port = st_http(rec.clone());
        assert!(matches!(
            run(port.invoice_facts("")),
            Err(SalesError::Invalid(_))
        ));
        assert!(matches!(
            run(port.invoice_facts("a/b")),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn settle_posts_exact_body_with_idempotency_key() {
        let rec = StRec::new(
            200,
            r#"{"data":{"id":"order-1","paymentId":"payment-settle-key-1","outstandingMinor":0}}"#,
        );
        let port = st_http(rec.clone());
        let receipt =
            run(port.settle_invoice("inv-1", &settle_in(), "settle-key-1")).expect("receipt");
        assert_eq!(
            receipt,
            StReceipt {
                id: "order-1".to_owned(),
                payment_id: "payment-settle-key-1".to_owned(),
                outstanding_minor: 0,
            }
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].1.ends_with("/commerce/invoices/inv-1/settle"),
            "{}",
            calls[0].1
        );
        assert!(
            calls[0]
                .2
                .iter()
                .any(|(name, value)| name.eq_ignore_ascii_case("idempotency-key")
                    && value == "settle-key-1"),
            "{:?}",
            calls[0].2
        );
        let sent: Value = serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post"))
            .expect("body json");
        assert_eq!(
            sent,
            serde_json::json!({
                "bankAccountId": "bank-1",
                "attachmentSetIds": ["set-1", "set-2"],
                "expectedVersion": 2,
                "date": "2026-12-02",
                "amount": "25.50",
                "reference": "PAY-1"
            })
        );
    }

    #[test]
    fn settle_rejects_bad_inputs_without_transport() {
        let mut cases: Vec<StSettleIn> = Vec::new();
        let mut zero = settle_in();
        zero.amount_minor = 0;
        cases.push(zero);
        let mut short_ref = settle_in();
        short_ref.reference = "x".to_owned();
        cases.push(short_ref);
        let mut bad_date = settle_in();
        bad_date.date = "2026-02-31".to_owned();
        cases.push(bad_date);
        let mut bad_version = settle_in();
        bad_version.expected_version = 0;
        cases.push(bad_version);
        let mut many = settle_in();
        many.attachment_set_ids = (0..11).map(|index| format!("set-{index}")).collect();
        cases.push(many);
        let mut dup = settle_in();
        dup.attachment_set_ids = vec!["set-1".to_owned(), " set-1 ".to_owned()];
        cases.push(dup);
        for case in &cases {
            let rec = StRec::new(200, "{}");
            let port = st_http(rec.clone());
            assert!(
                matches!(
                    run(port.settle_invoice("inv-1", case, "settle-key-1")),
                    Err(SalesError::Invalid(_))
                ),
                "{case:?}"
            );
            assert!(rec.calls().is_empty(), "{case:?}");
        }
        let rec = StRec::new(200, "{}");
        let port = st_http(rec.clone());
        assert!(matches!(
            run(port.settle_invoice("inv-1", &settle_in(), "short")),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn settle_receipt_shape_is_strict() {
        let extra = StRec::new(
            200,
            r#"{"data":{"id":"inv-1","paymentId":"payment-1","outstandingMinor":0,"extra":1}}"#,
        );
        let port = st_http(extra);
        assert!(matches!(
            run(port.settle_invoice("inv-1", &settle_in(), "settle-key-1")),
            Err(SalesError::Unavailable(_))
        ));
        let negative = StRec::new(
            200,
            r#"{"data":{"id":"inv-1","paymentId":"payment-1","outstandingMinor":-5}}"#,
        );
        let port = st_http(negative);
        assert!(matches!(
            run(port.settle_invoice("inv-1", &settle_in(), "settle-key-1")),
            Err(SalesError::Unavailable(_))
        ));
        let wrong_payment = StRec::new(
            200,
            r#"{"data":{"id":"inv-1","paymentId":"payment-other-1","outstandingMinor":0}}"#,
        );
        let port = st_http(wrong_payment);
        assert!(matches!(
            run(port.settle_invoice("inv-1", &settle_in(), "settle-key-1")),
            Err(SalesError::Unavailable(_))
        ));
        let empty_payment = StRec::new(
            200,
            r#"{"data":{"id":"inv-1","paymentId":"","outstandingMinor":2550}}"#,
        );
        let port = st_http(empty_payment);
        let receipt = run(port.settle_invoice("inv-1", &settle_in(), "settle-key-1"))
            .expect("empty payment id is the retained replay shape");
        assert_eq!(receipt.payment_id, "");
        assert_eq!(receipt.outstanding_minor, 2550);
    }

    #[test]
    fn default_source_reports_settlement_unavailable() {
        struct Stub;

        impl SalesPort for Stub {
            fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
        }

        assert!(matches!(
            run(Stub.invoice_facts("inv-1")),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.settle_invoice("inv-1", &settle_in(), "settle-key-1")),
            Err(SalesError::Unavailable(_))
        ));
    }
}

#[cfg(test)]
mod rt_lines_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct RlRec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: Arc<Option<(u16, String)>>,
    }

    impl RlRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new(Some((status, body.to_owned()))),
            }
        }

        fn down() -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new(None),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for RlRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            match self.reply.as_ref().as_ref() {
                Some((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                None => Err("transport down".to_owned()),
            }
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used by return lines".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by return lines".to_owned())
        }
    }

    fn rl_http(rec: RlRec) -> HttpSalesPort<RlRec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-record".to_owned(), "stale-1".to_owned()),
                ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-2".to_owned()),
                ("x-erpx-context-module".to_owned(), "stale-module".to_owned()),
                ("x-erpx-context-proof".to_owned(), "stale-proof".to_owned()),
            ],
            rec,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn header_values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    fn line_row() -> Value {
        serde_json::json!({
            "id": "fline-1",
            "fulfillment_id": "ful-1",
            "order_line_id": "oline-1",
            "quantity_milli": 2000,
            "value_minor": 2550,
            "subtotal_minor": 2400,
            "tax_minor": 150,
            "product_id": "prod-1",
            "item_type": "stock",
            "description": "Widget",
            "sku": "SKU-1",
            "returned_milli": 500
        })
    }

    #[test]
    fn lines_shape_headers_and_parse() {
        let mut service = line_row();
        service["id"] = Value::String("fline-2".to_owned());
        service["item_type"] = Value::String("service".to_owned());
        service["returned_milli"] = Value::from(2000);
        let body = serde_json::json!({"data": [line_row(), service]}).to_string();
        let rec = RlRec::new(200, &body);
        let port = rl_http(rec.clone());
        let lines = run(port.return_lines("order-1")).expect("lines");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].id, "fline-1");
        assert_eq!(lines[0].fulfillment_id, "ful-1");
        assert_eq!(lines[0].order_line_id, "oline-1");
        assert_eq!(lines[0].quantity_milli, 2000);
        assert_eq!(lines[0].returned_milli, 500);
        assert_eq!(lines[0].value_minor, 2550);
        assert_eq!(lines[0].sku, "SKU-1");
        assert_eq!(lines[1].item_type, "service");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/return-lines"
        );
        assert_eq!(
            header_values(&calls[0].2, "x-erpx-context-record"),
            vec!["order-1"]
        );
        assert_eq!(
            header_values(&calls[0].2, "x-erpx-context-company"),
            vec!["co1"]
        );
        for name in [
            "x-erpx-context-module",
            "x-erpx-context-proof",
            "x-erpx-context-role",
        ] {
            assert!(header_values(&calls[0].2, name).is_empty(), "{name}");
        }
    }

    #[test]
    fn lines_validation_stays_local() {
        let rec = RlRec::new(200, r#"{"data":[]}"#);
        let port = rl_http(rec.clone());
        for bad in ["", " ", "bad id", "bad/id", "bad\\id"] {
            assert!(
                matches!(run(port.return_lines(bad)), Err(SalesError::Invalid(_))),
                "order {bad:?} must stay local"
            );
        }
        assert!(rec.calls().is_empty(), "invalid orders must not send");
        let bare = HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec.clone(),
        );
        assert!(matches!(
            run(bare.return_lines("order-1")),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty(), "missing company must not send");
    }

    #[test]
    fn lines_malformed_bodies_are_unavailable() {
        let mut missing_sku = line_row();
        missing_sku.as_object_mut().expect("row").remove("sku");
        let mut negative = line_row();
        negative["quantity_milli"] = Value::from(-1);
        let mut text_qty = line_row();
        text_qty["returned_milli"] = Value::String("500".to_owned());
        let mut long_sku = line_row();
        long_sku["sku"] = Value::String("s".repeat(65));
        let mut extra = line_row();
        extra["extra"] = Value::from(1);
        let bodies = [
            serde_json::json!({"data": [missing_sku]}).to_string(),
            serde_json::json!({"data": [negative]}).to_string(),
            serde_json::json!({"data": [text_qty]}).to_string(),
            serde_json::json!({"data": [long_sku]}).to_string(),
            serde_json::json!({"data": [extra]}).to_string(),
            r#"{"data":{"id":"fline-1"}}"#.to_owned(),
            r#"{}"#.to_owned(),
        ];
        for body in bodies {
            let rec = RlRec::new(200, &body);
            let port = rl_http(rec.clone());
            assert!(
                matches!(
                    run(port.return_lines("order-1")),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
    }

    #[test]
    fn lines_cap_and_empty_and_errors() {
        let many = serde_json::json!({"data": vec![line_row(); 501]}).to_string();
        let rec = RlRec::new(200, &many);
        let port = rl_http(rec.clone());
        assert!(matches!(
            run(port.return_lines("order-1")),
            Err(SalesError::Unavailable(_))
        ));
        let rec = RlRec::new(200, r#"{"data":[]}"#);
        let port = rl_http(rec.clone());
        assert!(run(port.return_lines("order-1")).expect("empty").is_empty());
        let rec = RlRec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        );
        let port = rl_http(rec.clone());
        assert!(matches!(
            run(port.return_lines("order-1")),
            Err(SalesError::NotFound)
        ));
        let rec = RlRec::new(500, r#"{"error":{"code":"INTERNAL","message":"boom"}}"#);
        let port = rl_http(rec.clone());
        assert!(matches!(
            run(port.return_lines("order-1")),
            Err(SalesError::Unavailable(_))
        ));
        let port = rl_http(RlRec::down());
        assert!(matches!(
            run(port.return_lines("order-1")),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn default_source_reports_return_lines_unavailable() {
        struct Stub;

        impl SalesPort for Stub {
            fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
        }

        assert!(matches!(
            run(Stub.return_lines("order-1")),
            Err(SalesError::Unavailable(_))
        ));
    }
}

#[cfg(test)]
mod cu_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct CuRec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        reply: Arc<Option<(u16, String)>>,
    }

    impl CuRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new(Some((status, body.to_owned()))),
            }
        }

        fn down() -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new(None),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for CuRec {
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
            match self.reply.as_ref().as_ref() {
                Some((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                None => Err("transport down".to_owned()),
            }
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
            match self.reply.as_ref().as_ref() {
                Some((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                None => Err("transport down".to_owned()),
            }
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by customers".to_owned())
        }
    }

    fn http(rec: CuRec) -> HttpSalesPort<CuRec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
    }

    fn customer_row() -> Value {
        serde_json::json!({
            "id": "party-1",
            "company_id": "co1",
            "kind": "customer",
            "code": "CUS-1",
            "name": "Buyer One",
            "currency": "THB",
            "status": "active",
            "version": 3,
            "payment_terms_days": 45,
            "credit_limit_minor": 250000,
            "notification_email": "buyer@example.test",
            "notification_consent": "granted",
            "person_id": null,
        })
    }

    fn overview_body() -> String {
        serde_json::json!({
            "data": {
                "orders": [],
                "products": [],
                "parties": [
                    customer_row(),
                    {"id": "party-9", "kind": "supplier", "code": "SUP-9", "name": "Vn"},
                    {"id": "party-2", "company_id": "co1", "kind": "customer", "code": "CUS-2", "name": "Beta", "currency": "THB", "status": "blocked", "version": 1},
                ],
                "warehouses": [],
                "stock": [],
                "moves": [],
                "nodes": [],
                "currency": "THB",
                "priceLists": [],
                "priceListItems": [],
            }
        })
        .to_string()
    }

    fn create_in() -> CuInput {
        CuInput {
            code: "CUS-9".to_owned(),
            name: "New Buyer".to_owned(),
            payment_terms_days: 30,
            credit_limit_minor: 100050,
            status: "active".to_owned(),
            notification_email: "new@example.test".to_owned(),
            notification_consent: "unknown".to_owned(),
            expected_version: None,
        }
    }

    fn revise_in() -> CuInput {
        CuInput {
            expected_version: Some(3),
            ..create_in()
        }
    }

    #[test]
    fn cu_http_workspace_shape_and_parse() {
        let rec = CuRec::new(200, &overview_body());
        let port = http(rec.clone());
        let view = run(port.customer_workspace()).expect("workspace");
        assert_eq!(view.currency, "THB");
        assert_eq!(view.customers.len(), 2);
        let first = &view.customers[0];
        assert_eq!(first.id, "party-1");
        assert_eq!(first.code, "CUS-1");
        assert_eq!(first.version, 3);
        assert_eq!(first.payment_terms_days, 45);
        assert_eq!(first.credit_limit_minor, 250000);
        assert_eq!(first.notification_email, "buyer@example.test");
        assert_eq!(first.notification_consent, "granted");
        let second = &view.customers[1];
        assert_eq!(second.status, "blocked");
        assert_eq!(second.payment_terms_days, 30);
        assert_eq!(second.credit_limit_minor, 0);
        assert_eq!(second.notification_email, "");
        assert_eq!(second.notification_consent, "unknown");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0].1.ends_with("/api/v1/holdings/acme/commerce"),
            "{}",
            calls[0].1
        );
    }

    #[test]
    fn cu_http_workspace_malformed_and_denied() {
        let mut bad_currency = customer_row();
        bad_currency["currency"] = Value::String("USD".into());
        let mut bad_status = customer_row();
        bad_status["status"] = Value::String("gone".into());
        let bodies = [
            serde_json::json!({"data": {"currency": "thb", "parties": []}}).to_string(),
            serde_json::json!({"data": {"currency": "THB", "parties": [bad_currency]}}).to_string(),
            serde_json::json!({"data": {"currency": "THB", "parties": [bad_status]}}).to_string(),
            serde_json::json!({"data": {"currency": "THB", "parties": [customer_row(), customer_row()]}}).to_string(),
            serde_json::json!({"currency": "THB", "parties": []}).to_string(),
        ];
        for body in bodies {
            let rec = CuRec::new(200, &body);
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.customer_workspace()),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let denied = CuRec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        );
        let port = http(denied);
        assert!(matches!(
            run(port.customer_workspace()),
            Err(SalesError::Forbidden)
        ));
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.customer_workspace()),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn cu_http_workspace_company_person_scope() {
        let context = Context::new("co1", "asg1", 7, 3, None, None).expect("valid context");
        let port = http(CuRec::new(200, &overview_body())).with_context(context);
        assert_eq!(
            run(port.customer_workspace()).expect("scoped").customers.len(),
            2
        );
        let mut alien = customer_row();
        alien["company_id"] = Value::String("co9".into());
        let body =
            serde_json::json!({"data": {"currency": "THB", "parties": [alien]}}).to_string();
        let context = Context::new("co1", "asg1", 7, 3, None, None).expect("valid context");
        let port = http(CuRec::new(200, &body)).with_context(context);
        assert!(matches!(
            run(port.customer_workspace()),
            Err(SalesError::Unavailable(_))
        ));
        let mut person = customer_row();
        person["person_id"] = Value::String("person-1".into());
        let body =
            serde_json::json!({"data": {"currency": "THB", "parties": [person]}}).to_string();
        let port = http(CuRec::new(200, &body));
        assert!(matches!(
            run(port.customer_workspace()),
            Err(SalesError::Unavailable(_))
        ));
        let mut unscoped_row = customer_row();
        unscoped_row
            .as_object_mut()
            .expect("row")
            .remove("company_id");
        let body =
            serde_json::json!({"data": {"currency": "THB", "parties": [unscoped_row]}}).to_string();
        let port = http(CuRec::new(200, &body));
        assert!(matches!(
            run(port.customer_workspace()),
            Err(SalesError::Unavailable(_))
        ));
    }

    fn timeline_body() -> String {
        serde_json::json!({
            "data": {
                "customer": {"id": "party-1", "name": "Buyer One", "code": "CUS-1"},
                "items": [
                    {
                        "id": "order:order-1",
                        "source_id": "order-1",
                        "source_type": "order",
                        "title": "ใบสั่งขาย SO-1",
                        "status": "confirmed",
                        "version": 2,
                        "at": 1735689600000_i64,
                        "href": "/commerce/orders/order-1",
                    },
                    {
                        "id": "support:ticket-9",
                        "source_id": "ticket-9",
                        "source_type": "support",
                        "title": "Support case T-9",
                        "status": "open",
                        "version": 1,
                        "at": 1735689500000_i64,
                        "href": "/support/tickets/ticket-9",
                    },
                ],
                "hasMore": true,
                "nextCursor": "next-page-cursor",
                "coverage": ["Sales quotations/orders", "Support case history"],
                "limitations": "Internal staff projection.",
            },
            "context": {"company": "company-1"},
        })
        .to_string()
    }

    fn tl_variant(mutate: impl Fn(&mut Value)) -> String {
        let mut root: Value = serde_json::from_str(&timeline_body()).expect("fixture");
        mutate(&mut root);
        root.to_string()
    }

    #[test]
    fn href_next_targets_stay_same_origin() {
        let mut root: Value = serde_json::from_str(&timeline_body()).expect("fixture");
        root["data"]["items"][0]["href"] = Value::String("/\\evil.example/phish".to_owned());
        assert!(tl_of(&root["data"], "party-1").is_err());
        let row = |href: &str| {
            serde_json::json!({
                "id": "followup-1",
                "type": "customer_followup",
                "title": "Call buyer",
                "detail": "Confirm delivery",
                "href": href,
                "status": "open",
                "queue": "todo",
                "updatedAt": 1,
            })
        };
        assert!(td_item_of(&row("/customer-followups/followup-1")).is_some());
        for href in ["//evil.example/phish", "/\\evil.example/phish"] {
            assert!(td_item_of(&row(href)).is_none(), "{href}");
        }
    }

    #[test]
    fn cu_http_timeline_shape_and_cursor() {
        let rec = CuRec::new(200, &timeline_body());
        let port = http(rec.clone());
        let page = run(port.customer_timeline("party-1", None)).expect("timeline");
        assert_eq!(page.customer.id, "party-1");
        assert_eq!(page.customer.name, "Buyer One");
        assert_eq!(page.customer.code, "CUS-1");
        assert_eq!(page.items.len(), 2);
        let first = &page.items[0];
        assert_eq!(first.id, "order:order-1");
        assert_eq!(first.source_id, "order-1");
        assert_eq!(first.source_type, "order");
        assert_eq!(first.title, "ใบสั่งขาย SO-1");
        assert_eq!(first.status, "confirmed");
        assert_eq!(first.version, 2);
        assert_eq!(first.at, 1735689600000);
        assert_eq!(first.href, "/commerce/orders/order-1");
        assert_eq!(page.items[1].source_type, "support");
        assert!(page.has_more);
        assert_eq!(page.next_cursor.as_deref(), Some("next-page-cursor"));
        assert_eq!(
            page.coverage,
            vec![
                "Sales quotations/orders".to_owned(),
                "Support case history".to_owned()
            ]
        );
        assert_eq!(page.limitations, "Internal staff projection.");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customers/party-1/timeline"),
            "{}",
            calls[0].1
        );
        let rec = CuRec::new(200, &timeline_body());
        let port = http(rec.clone());
        run(port.customer_timeline("party-1", Some("a/b%c+d e"))).expect("timeline cursor");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].1.ends_with(
                "/api/v1/holdings/acme/customers/party-1/timeline?cursor=a%2Fb%25c%2Bd%20e"
            ),
            "{}",
            calls[0].1
        );
    }

    #[test]
    fn cu_http_timeline_malformed_and_denied() {
        let bodies = vec![
            tl_variant(|root| {
                root["data"]["customer"]["id"] = Value::String("party-2".into());
            }),
            tl_variant(|root| {
                root["data"]["nextCursor"] = Value::Null;
            }),
            tl_variant(|root| {
                root["data"]["hasMore"] = Value::Bool(false);
            }),
            tl_variant(|root| {
                root["data"]["items"][0]["source_type"] = Value::String("support".into());
            }),
            tl_variant(|root| {
                root["data"]["items"][0]["href"] =
                    Value::String("//evil.example/orders/order-1".into());
            }),
            tl_variant(|root| {
                root["data"]["items"][0]["href"] =
                    Value::String("https://evil.example/orders/order-1".into());
            }),
            tl_variant(|root| {
                let first = root["data"]["items"][0].clone();
                root["data"]["items"][1] = first;
            }),
            tl_variant(|root| {
                root["data"]["customer"]["currency"] = Value::String("THB".into());
            }),
            tl_variant(|root| {
                root["data"]["items"][0]["title"] = Value::String("ก".repeat(501));
            }),
            tl_variant(|root| {
                root["data"]["items"][0]["version"] = serde_json::json!(0);
            }),
            tl_variant(|root| {
                root["data"]["limitations"] = Value::String(String::new());
            }),
            r#"{"context":{"company":"company-1"}}"#.to_owned(),
        ];
        for body in bodies {
            let rec = CuRec::new(200, &body);
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.customer_timeline("party-1", None)),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let denied = [
            (403_u16, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"CUSTOMER_TIMELINE_DENIED","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.customer_timeline("party-1", None)),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let rec = CuRec::new(
            409,
            r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#,
        );
        let port = http(rec);
        assert!(matches!(
            run(port.customer_timeline("party-1", None)),
            Err(SalesError::Conflict(_))
        ));
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.customer_timeline("party-1", None)),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn cu_http_timeline_boundary_stays_local() {
        let rec = CuRec::new(200, &timeline_body());
        let port = http(rec.clone());
        let long = "x".repeat(1001);
        let long_thai = "ก".repeat(1001);
        let cases: Vec<(&str, Option<&str>)> = vec![
            ("", None),
            ("party 1", None),
            ("party/1", None),
            ("party\\1", None),
            ("..", None),
            ("party-1", Some("")),
            ("party-1", Some(long.as_str())),
            ("party-1", Some(long_thai.as_str())),
            ("party-1", Some("a\nb")),
        ];
        for (id, cursor) in cases {
            assert!(
                matches!(
                    run(port.customer_timeline(id, cursor)),
                    Err(SalesError::Invalid(_))
                ),
                "id {id:?} cursor {cursor:?} must stay local"
            );
        }
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn cu_http_create_shape_and_receipt() {
        let rec = CuRec::new(
            200,
            r#"{"data":{"id":"parties-sales-customer-new-v0-nonce1","version":1}}"#,
        );
        let port = http(rec.clone());
        let receipt = run(port.save_customer(None, &create_in(), "sales-customer-new-v0-nonce1"))
            .expect("create");
        assert_eq!(receipt.id, "parties-sales-customer-new-v0-nonce1");
        assert_eq!(receipt.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/commerce/parties"), "{}", calls[0].1);
        assert!(
            calls[0]
                .2
                .iter()
                .any(|(name, value)| name == "idempotency-key"
                    && value == "sales-customer-new-v0-nonce1")
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({
                "kind": "customer",
                "code": "CUS-9",
                "name": "New Buyer",
                "paymentTermsDays": 30,
                "creditLimit": "1000.50",
                "status": "active",
                "notificationEmail": "new@example.test",
                "notificationConsent": "unknown",
            })
        );
    }

    #[test]
    fn cu_http_create_accepts_owner_valid_long_key() {
        let key = format!("sales-customer-{}-v0-nonce1", "p".repeat(90));
        assert!(key.len() > 100 && key.len() <= 180, "{}", key.len());
        let want_id = format!("parties-{key}");
        let body = format!(r#"{{"data":{{"id":"{want_id}","version":1}}}}"#);
        let rec = CuRec::new(200, &body);
        let port = http(rec.clone());
        let receipt = run(port.save_customer(None, &create_in(), &key)).expect("create long key");
        assert_eq!(receipt.id, want_id);
        assert_eq!(receipt.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0]
                .2
                .iter()
                .any(|(name, value)| name == "idempotency-key" && value == &key)
        );
        let over = "a".repeat(181);
        let rec = CuRec::new(200, &body);
        let port = http(rec.clone());
        assert!(matches!(
            run(port.save_customer(None, &create_in(), &over)),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn cu_http_revise_shape_and_receipt() {
        let rec = CuRec::new(200, r#"{"data":{"id":"party-1","version":4}}"#);
        let port = http(rec.clone());
        let receipt = run(port.save_customer(
            Some("party-1"),
            &revise_in(),
            "sales-customer-party-1-v3-nonce2",
        ))
        .expect("revise");
        assert_eq!(receipt.id, "party-1");
        assert_eq!(receipt.version, 4);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].1.ends_with("/commerce/parties/party-1"),
            "{}",
            calls[0].1
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(sent["expectedVersion"], 3);
        assert_eq!(sent["kind"], "customer");
    }

    #[test]
    fn cu_validation_stays_local() {
        let rec = CuRec::new(200, r#"{"data":{"id":"unused","version":1}}"#);
        let port = http(rec.clone());
        let mut bad_code = create_in();
        bad_code.code = "C".to_owned();
        let mut bad_terms = create_in();
        bad_terms.payment_terms_days = 366;
        let mut bad_credit = create_in();
        bad_credit.credit_limit_minor = -1;
        let mut bad_status = create_in();
        bad_status.status = "gone".to_owned();
        let mut bad_email = create_in();
        bad_email.notification_email = "nope".to_owned();
        let mut bad_consent = create_in();
        bad_consent.notification_consent = "yes".to_owned();
        let cases: Vec<(Option<&str>, CuInput, &str)> = vec![
            (None, bad_code, "sales-customer-new-v0-nonce1"),
            (None, bad_terms, "sales-customer-new-v0-nonce1"),
            (None, bad_credit, "sales-customer-new-v0-nonce1"),
            (None, bad_status, "sales-customer-new-v0-nonce1"),
            (None, bad_email, "sales-customer-new-v0-nonce1"),
            (None, bad_consent, "sales-customer-new-v0-nonce1"),
            (None, revise_in(), "sales-customer-new-v0-nonce1"),
            (
                Some("party-1"),
                create_in(),
                "sales-customer-party-1-v0-nonce1",
            ),
            (
                Some("party 1"),
                revise_in(),
                "sales-customer-party-1-v3-nonce1",
            ),
            (None, create_in(), ""),
        ];
        for (id, input, key) in cases {
            assert!(
                matches!(
                    run(port.save_customer(id, &input, key)),
                    Err(SalesError::Invalid(_))
                ),
                "input {input:?} key {key} must stay local"
            );
        }
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn cu_receipt_mismatch_and_denied_fail_closed() {
        let bodies = [
            r#"{"data":{"id":"parties-other","version":1}}"#,
            r#"{"data":{"id":"parties-sales-customer-new-v0-nonce1","version":2}}"#,
            r#"{"data":{"id":"parties-sales-customer-new-v0-nonce1","version":1,"extra":true}}"#,
        ];
        for body in bodies {
            let rec = CuRec::new(200, body);
            let port = http(rec);
            assert!(matches!(
                run(port.save_customer(None, &create_in(), "sales-customer-new-v0-nonce1")),
                Err(SalesError::Unavailable(_))
            ));
        }
        for status in [403_u16, 409, 500] {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"X","message":"denied or changed"}}"#,
            );
            let port = http(rec);
            let result =
                run(port.save_customer(None, &create_in(), "sales-customer-new-v0-nonce1"));
            match status {
                403 => assert!(matches!(result, Err(SalesError::Forbidden))),
                409 => assert!(matches!(result, Err(SalesError::Conflict(_)))),
                _ => assert!(matches!(result, Err(SalesError::Unavailable(_)))),
            }
        }
    }

    fn dup_body() -> String {
        serde_json::json!({
            "data": {
                "row": {
                    "id": "dup-1",
                    "company_id": "co1",
                    "left_customer_id": "party-1",
                    "right_customer_id": "party-2",
                    "left_name": "Buyer One",
                    "right_name": "Buyer Uno",
                    "left_code": "CUS-1",
                    "right_code": "",
                    "left_tax_registration": "0105556000000",
                    "right_tax_registration": null,
                    "left_status": "active",
                    "right_status": "active",
                    "left_merged_into_id": null,
                    "right_merged_into_id": null,
                    "status": "pending",
                    "canonical_customer_id": null,
                    "evidence": "Same phone and tax id",
                    "created_by": "user-1",
                    "reviewed_by": null,
                    "version": 2,
                    "created_at": 1735689600000_i64,
                    "updated_at": 1735689700000_i64,
                    "actor_eligible": true,
                    "canReview": true,
                    "canReopen": false,
                    "canMerge": false,
                },
                "history": [
                    {
                        "id": "dup-event-1",
                        "version": 1,
                        "action": "request",
                        "actor_id": "user-1",
                        "reason": "Possible duplicate customers",
                        "canonical_customer_id": null,
                        "created_at": 1735689600000_i64,
                    },
                ],
            },
            "context": {"company": "co1"},
        })
        .to_string()
    }

    fn dup_variant(mutate: impl Fn(&mut Value)) -> String {
        let mut root: Value = serde_json::from_str(&dup_body()).expect("fixture");
        mutate(&mut root);
        root.to_string()
    }

    #[test]
    fn cu_http_duplicate_detail_shape_and_identity() {
        let rec = CuRec::new(200, &dup_body());
        let port = http(rec.clone());
        let detail = run(port.customer_duplicate_detail("dup-1")).expect("detail");
        let detail = detail.expect("present");
        assert_eq!(detail.row.id, "dup-1");
        assert_eq!(detail.row.company_id, "co1");
        assert_eq!(detail.row.left_customer_id, "party-1");
        assert_eq!(detail.row.right_customer_id, "party-2");
        assert_eq!(detail.row.right_code, "");
        assert_eq!(detail.row.left_tax_registration.as_deref(), Some("0105556000000"));
        assert_eq!(detail.row.right_tax_registration, None);
        assert_eq!(detail.row.status, "pending");
        assert_eq!(detail.row.canonical_customer_id, None);
        assert_eq!(detail.row.version, 2);
        assert!(detail.row.can_review && !detail.row.can_merge && !detail.row.can_reopen);
        assert_eq!(detail.history.len(), 1);
        assert_eq!(detail.history[0].id, "dup-event-1");
        assert_eq!(detail.history[0].action, "request");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-duplicates?id=dup-1"),
            "{}",
            calls[0].1
        );
        let rec = CuRec::new(200, &dup_body());
        let port = http(rec.clone());
        let context = Context::new("co1", "asg1", 7, 3, None, None).expect("valid context");
        let port = port.with_context(context);
        assert!(run(port.customer_duplicate_detail("dup-1")).expect("scoped").is_some());
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn cu_http_duplicate_malformed_and_denied() {
        let bodies = vec![
            dup_variant(|root| {
                root["data"]["row"]["id"] = Value::String("dup-2".into());
            }),
            dup_variant(|root| {
                root["data"]["row"]["company_id"] = Value::String("co9".into());
                root["data"]["row"]["id"] = Value::String("dup-1".into());
            }),
            dup_variant(|root| {
                root["data"]["row"]["canonical_customer_id"] =
                    Value::String("party-1".into());
            }),
            dup_variant(|root| {
                root["data"]["row"]["status"] = Value::String("gone".into());
            }),
            dup_variant(|root| {
                root["data"]["row"]["evidence"] = Value::String("ab".into());
            }),
            dup_variant(|root| {
                root["data"]["row"]["canReview"] = Value::Bool(false);
                root["data"]["row"]["status"] = Value::String("merged".into());
                root["data"]["row"]["canonical_customer_id"] =
                    Value::String("party-3".into());
            }),
            dup_variant(|root| {
                root["data"]["history"][0]["version"] = serde_json::json!(0);
            }),
            dup_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("history");
            }),
        ];
        for body in bodies {
            let rec = CuRec::new(200, &body);
            let port = http(rec.clone());
            let context = Context::new("co1", "asg1", 7, 3, None, None).expect("valid context");
            let port = port.with_context(context);
            assert!(
                matches!(
                    run(port.customer_duplicate_detail("dup-1")),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let rec = CuRec::new(
            404,
            r#"{"error":{"code":"CUSTOMER_DUPLICATE_NOT_FOUND","message":"missing"}}"#,
        );
        let port = http(rec);
        assert!(matches!(
            run(port.customer_duplicate_detail("dup-1")),
            Ok(None)
        ));
        let denied = [
            (401_u16, SalesError::Unauthorized),
            (403, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"OTHER_NOT_FOUND","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.customer_duplicate_detail("dup-1")),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.customer_duplicate_detail("dup-1")),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn cu_http_duplicate_boundary_stays_local() {
        let rec = CuRec::new(200, &dup_body());
        let port = http(rec.clone());
        let long = "x".repeat(201);
        for id in ["", ".", "..", "dup 1", "dup/1", "dup\\1", "dup\n1", long.as_str()] {
            assert!(
                matches!(
                    run(port.customer_duplicate_detail(id)),
                    Err(SalesError::Invalid(_))
                ),
                "id {id:?} must stay local"
            );
        }
        assert!(rec.calls().is_empty());
    }

    fn dup_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "rows": [
                    {
                        "id": "dup-1",
                        "company_id": "co1",
                        "left_customer_id": "party-1",
                        "right_customer_id": "party-2",
                        "left_name": "Buyer One",
                        "right_name": "Buyer Uno",
                        "left_code": "CUS-1",
                        "right_code": "",
                        "left_tax_registration": "0105556000000",
                        "right_tax_registration": null,
                        "left_status": "active",
                        "right_status": "active",
                        "left_merged_into_id": null,
                        "right_merged_into_id": null,
                        "status": "pending",
                        "canonical_customer_id": null,
                        "evidence": "Same phone and tax id",
                        "created_by": "user-1",
                        "reviewed_by": null,
                        "version": 2,
                        "created_at": 1735689600000_i64,
                        "updated_at": 1735689700000_i64,
                        "actor_eligible": true,
                        "canReview": true,
                        "canReopen": false,
                        "canMerge": false,
                    },
                    {
                        "id": "dup-2",
                        "company_id": "co1",
                        "left_customer_id": "party-3",
                        "right_customer_id": "party-4",
                        "left_name": "Seller One",
                        "right_name": "Seller Uno",
                        "left_code": "SEL-1",
                        "right_code": "",
                        "left_tax_registration": null,
                        "right_tax_registration": null,
                        "left_status": "active",
                        "right_status": "blocked",
                        "left_merged_into_id": null,
                        "right_merged_into_id": null,
                        "status": "distinct",
                        "canonical_customer_id": null,
                        "evidence": "Different tax ids",
                        "created_by": "user-2",
                        "reviewed_by": null,
                        "version": 1,
                        "created_at": 1735689600000_i64,
                        "updated_at": 1735689700000_i64,
                        "actor_eligible": false,
                        "canReview": false,
                        "canReopen": false,
                        "canMerge": false,
                    },
                ],
                "customers": [
                    {
                        "id": "party-1",
                        "name": "Buyer One",
                        "code": "CUS-1",
                        "tax_registration": "0105556000000",
                        "version": 1,
                    },
                    {
                        "id": "party-2",
                        "name": "Buyer Two",
                        "code": "",
                        "tax_registration": null,
                        "version": 2,
                    },
                    {
                        "id": "party-3",
                        "name": "Seller One",
                        "code": "SEL-1",
                        "tax_registration": null,
                        "version": 1,
                    },
                ],
                "canCreate": true,
            },
            "context": {"company": "co1"},
        })
        .to_string()
    }

    fn dup_workspace_variant(mutate: impl Fn(&mut Value)) -> String {
        let mut root: Value = serde_json::from_str(&dup_workspace_body()).expect("fixture");
        mutate(&mut root);
        root.to_string()
    }

    #[test]
    fn cu_http_duplicate_workspace_shape_and_identity() {
        let rec = CuRec::new(200, &dup_workspace_body());
        let port = http(rec.clone());
        let view = run(port.customer_duplicate_workspace()).expect("workspace");
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.rows[0].id, "dup-1");
        assert_eq!(view.rows[0].company_id, "co1");
        assert_eq!(view.rows[0].left_name, "Buyer One");
        assert_eq!(view.rows[0].right_name, "Buyer Uno");
        assert_eq!(view.rows[0].status, "pending");
        assert_eq!(view.rows[0].version, 2);
        assert!(view.rows[0].can_review && view.rows[0].actor_eligible);
        assert_eq!(view.rows[1].id, "dup-2");
        assert_eq!(view.rows[1].status, "distinct");
        assert!(!view.rows[1].can_review && !view.rows[1].can_merge);
        assert!(view.can_create);
        assert_eq!(view.customers.len(), 3);
        assert_eq!(view.customers[0].id, "party-1");
        assert_eq!(view.customers[0].name, "Buyer One");
        assert_eq!(view.customers[0].code, "CUS-1");
        assert_eq!(view.customers[0].tax_registration.as_deref(), Some("0105556000000"));
        assert_eq!(view.customers[0].version, 1);
        assert_eq!(view.customers[1].id, "party-2");
        assert!(view.customers[1].code.is_empty());
        assert_eq!(view.customers[1].tax_registration, None);
        assert_eq!(view.customers[1].version, 2);
        assert_eq!(view.customers[2].id, "party-3");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-duplicates"),
            "{}",
            calls[0].1
        );
        let rec = CuRec::new(200, &dup_workspace_body());
        let port = http(rec.clone());
        let context = Context::new("co1", "asg1", 7, 3, None, None).expect("valid context");
        let port = port.with_context(context);
        assert_eq!(
            run(port.customer_duplicate_workspace())
                .expect("scoped")
                .rows
                .len(),
            2
        );
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn cu_http_duplicate_workspace_malformed_and_denied() {
        let bodies = vec![
            dup_workspace_variant(|root| {
                root["data"]["rows"][0]["company_id"] = Value::String("co9".into());
            }),
            dup_workspace_variant(|root| {
                root["data"]["rows"][1]["id"] = Value::String("dup-1".into());
            }),
            dup_workspace_variant(|root| {
                root["data"]["rows"][0]["status"] = Value::String("gone".into());
            }),
            dup_workspace_variant(|root| {
                root["data"]["rows"][0]["evidence"] = Value::String("ab".into());
            }),
            dup_workspace_variant(|root| {
                root["data"]["rows"][1]["canReview"] = Value::Bool(true);
            }),
            dup_workspace_variant(|root| {
                root["data"]["rows"][0]["canMerge"] = Value::Bool(true);
            }),
            dup_workspace_variant(|root| {
                root["data"]["rows"][0]["left_customer_id"] = Value::String("party-2".into());
            }),
            dup_workspace_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("canCreate");
            }),
            dup_workspace_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("rows");
            }),
            dup_workspace_variant(|root| {
                root["data"]["customers"][1]["id"] = Value::String("party-1".into());
            }),
            dup_workspace_variant(|root| {
                root["data"]["customers"][0]["version"] = serde_json::json!(0);
            }),
            dup_workspace_variant(|root| {
                root["data"]["customers"][0]["name"] = Value::String(String::new());
            }),
            dup_workspace_variant(|root| {
                root["data"]["customers"][0]["id"] = Value::String("party 1".into());
            }),
            dup_workspace_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("customers");
            }),
        ];
        for body in bodies {
            let rec = CuRec::new(200, &body);
            let port = http(rec.clone());
            let context = Context::new("co1", "asg1", 7, 3, None, None).expect("valid context");
            let port = port.with_context(context);
            assert!(
                matches!(
                    run(port.customer_duplicate_workspace()),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let denied = [
            (401_u16, SalesError::Unauthorized),
            (403, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"OTHER_NOT_FOUND","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.customer_duplicate_workspace()),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.customer_duplicate_workspace()),
            Err(SalesError::Unavailable(_))
        ));
    }

    fn dup_create_input() -> CuDupCreateInput {
        CuDupCreateInput {
            left_customer_id: "party-2".to_owned(),
            right_customer_id: "party-1".to_owned(),
            evidence: "  Same phone and tax id  ".to_owned(),
        }
    }

    fn dup_create_body() -> String {
        serde_json::json!({
            "data": {
                "id": "customer-duplicate-dup-create-0001",
                "status": "pending",
                "version": 1,
            },
            "context": {"company": "co1"},
        })
        .to_string()
    }

    fn dup_create_variant(mutate: impl Fn(&mut Value)) -> String {
        let mut root: Value = serde_json::from_str(&dup_create_body()).expect("fixture");
        mutate(&mut root);
        root.to_string()
    }

    #[test]
    fn cu_http_duplicate_create_sends_pair_without_id_and_binds_receipt() {
        let rec = CuRec::new(200, &dup_create_body());
        let port = http(rec.clone());
        let receipt = run(
            port.create_customer_duplicate(&dup_create_input(), "dup-create-0001"),
        )
        .expect("create");
        assert_eq!(receipt.id, "customer-duplicate-dup-create-0001");
        assert_eq!(receipt.status, "pending");
        assert_eq!(receipt.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-duplicates"),
            "{}",
            calls[0].1
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "dup-create-0001"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "content-type" && value == "application/json"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(sent.get("id"), None, "{sent}");
        assert_eq!(
            sent.get("leftCustomerId").and_then(Value::as_str),
            Some("party-2")
        );
        assert_eq!(
            sent.get("rightCustomerId").and_then(Value::as_str),
            Some("party-1")
        );
        assert_eq!(
            sent.get("evidence").and_then(Value::as_str),
            Some("Same phone and tax id")
        );
        assert_eq!(sent.as_object().expect("object").len(), 3);
    }

    #[test]
    fn cu_http_duplicate_create_malformed_denied_and_invalid() {
        let bad_inputs = vec![
            CuDupCreateInput {
                left_customer_id: "party-1".to_owned(),
                right_customer_id: "party-1".to_owned(),
                evidence: "Same phone and tax id".to_owned(),
            },
            CuDupCreateInput {
                evidence: "ab".to_owned(),
                ..dup_create_input()
            },
            CuDupCreateInput {
                evidence: "bad\u{1}evidence".to_owned(),
                ..dup_create_input()
            },
            CuDupCreateInput {
                left_customer_id: "party 1".to_owned(),
                ..dup_create_input()
            },
        ];
        for input in bad_inputs {
            let rec = CuRec::new(200, &dup_create_body());
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.create_customer_duplicate(&input, "dup-create-0001")),
                    Err(SalesError::Invalid(_))
                ),
                "{input:?} must be invalid before transport"
            );
            assert!(rec.calls().is_empty());
        }
        let rec = CuRec::new(200, &dup_create_body());
        let port = http(rec.clone());
        assert!(matches!(
            run(port.create_customer_duplicate(&dup_create_input(), "short")),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let bodies = vec![
            dup_create_variant(|root| {
                root["data"]["id"] = Value::String("customer-duplicate-other-0001".into());
            }),
            dup_create_variant(|root| {
                root["data"]["status"] = Value::String("duplicate".into());
            }),
            dup_create_variant(|root| {
                root["data"]["version"] = serde_json::json!(2);
            }),
            dup_create_variant(|root| {
                root["data"]["canonicalCustomerId"] = Value::String("party-1".into());
            }),
            dup_create_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("status");
            }),
        ];
        for body in bodies {
            let rec = CuRec::new(200, &body);
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.create_customer_duplicate(&dup_create_input(), "dup-create-0001")),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let denied = [
            (401_u16, SalesError::Unauthorized),
            (403, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"OTHER_NOT_FOUND","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.create_customer_duplicate(&dup_create_input(), "dup-create-0001")),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let rec = CuRec::new(
            409,
            r#"{"error":{"code":"CUSTOMER_DUPLICATE_IDEMPOTENCY_CONFLICT","message":"key reused"}}"#,
        );
        let port = http(rec);
        assert!(matches!(
            run(port.create_customer_duplicate(&dup_create_input(), "dup-create-0001")),
            Err(SalesError::Conflict(_))
        ));
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.create_customer_duplicate(&dup_create_input(), "dup-create-0001")),
            Err(SalesError::Unavailable(_))
        ));
    }

    fn dup_resolve_input() -> CuDupResolveInput {
        CuDupResolveInput {
            review_id: "dup-1".to_owned(),
            action: "duplicate".to_owned(),
            expected_version: 2,
            canonical_customer_id: Some("party-1".to_owned()),
            reason: "  Same tax registration and address  ".to_owned(),
        }
    }

    fn dup_resolve_body() -> String {
        serde_json::json!({
            "data": {
                "id": "dup-1",
                "status": "duplicate",
                "version": 3,
            },
            "context": {"company": "co1"},
        })
        .to_string()
    }

    fn dup_resolve_variant(mutate: impl Fn(&mut Value)) -> String {
        let mut root: Value = serde_json::from_str(&dup_resolve_body()).expect("fixture");
        mutate(&mut root);
        root.to_string()
    }

    #[test]
    fn cu_http_duplicate_resolve_sends_decision_and_binds_receipt() {
        let rec = CuRec::new(200, &dup_resolve_body());
        let port = http(rec.clone());
        let receipt = run(
            port.resolve_customer_duplicate(&dup_resolve_input(), "dup-resolve-0001"),
        )
        .expect("resolve duplicate");
        assert_eq!(receipt.id, "dup-1");
        assert_eq!(receipt.status, "duplicate");
        assert_eq!(receipt.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-duplicates"),
            "{}",
            calls[0].1
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "dup-resolve-0001"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "content-type" && value == "application/json"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(sent.get("id").and_then(Value::as_str), Some("dup-1"));
        assert_eq!(sent.get("action").and_then(Value::as_str), Some("duplicate"));
        assert_eq!(sent.get("expectedVersion").and_then(Value::as_i64), Some(2));
        assert_eq!(
            sent.get("canonicalCustomerId").and_then(Value::as_str),
            Some("party-1")
        );
        assert_eq!(
            sent.get("reason").and_then(Value::as_str),
            Some("Same tax registration and address")
        );
        assert_eq!(sent.as_object().expect("object").len(), 5);
        let distinct_body = serde_json::json!({
            "data": {
                "id": "dup-1",
                "status": "distinct",
                "version": 3,
            },
            "context": {"company": "co1"},
        })
        .to_string();
        let rec = CuRec::new(200, &distinct_body);
        let port = http(rec.clone());
        let distinct = CuDupResolveInput {
            canonical_customer_id: None,
            action: "distinct".to_owned(),
            reason: "  Different tax registrations  ".to_owned(),
            ..dup_resolve_input()
        };
        let receipt = run(port.resolve_customer_duplicate(&distinct, "dup-resolve-0001"))
            .expect("resolve distinct");
        assert_eq!(receipt.id, "dup-1");
        assert_eq!(receipt.status, "distinct");
        assert_eq!(receipt.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(sent.get("action").and_then(Value::as_str), Some("distinct"));
        assert_eq!(sent.get("canonicalCustomerId"), None, "{sent}");
        assert_eq!(
            sent.get("reason").and_then(Value::as_str),
            Some("Different tax registrations")
        );
        assert_eq!(sent.as_object().expect("object").len(), 4);
    }

    #[test]
    fn cu_http_duplicate_resolve_malformed_denied_and_invalid() {
        let bad_inputs = vec![
            CuDupResolveInput {
                action: "merge".to_owned(),
                ..dup_resolve_input()
            },
            CuDupResolveInput {
                action: "reopen".to_owned(),
                canonical_customer_id: None,
                ..dup_resolve_input()
            },
            CuDupResolveInput {
                canonical_customer_id: None,
                ..dup_resolve_input()
            },
            CuDupResolveInput {
                canonical_customer_id: Some("party 1".to_owned()),
                ..dup_resolve_input()
            },
            CuDupResolveInput {
                action: "distinct".to_owned(),
                ..dup_resolve_input()
            },
            CuDupResolveInput {
                expected_version: 0,
                ..dup_resolve_input()
            },
            CuDupResolveInput {
                reason: "ab".to_owned(),
                ..dup_resolve_input()
            },
            CuDupResolveInput {
                reason: "bad\u{1}reason".to_owned(),
                ..dup_resolve_input()
            },
            CuDupResolveInput {
                review_id: "dup 1".to_owned(),
                ..dup_resolve_input()
            },
            CuDupResolveInput {
                review_id: "..".to_owned(),
                ..dup_resolve_input()
            },
        ];
        for input in bad_inputs {
            let rec = CuRec::new(200, &dup_resolve_body());
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.resolve_customer_duplicate(&input, "dup-resolve-0001")),
                    Err(SalesError::Invalid(_))
                ),
                "{input:?} must be invalid before transport"
            );
            assert!(rec.calls().is_empty());
        }
        let rec = CuRec::new(200, &dup_resolve_body());
        let port = http(rec.clone());
        assert!(matches!(
            run(port.resolve_customer_duplicate(&dup_resolve_input(), "short")),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let bodies = vec![
            dup_resolve_variant(|root| {
                root["data"]["id"] = Value::String("dup-9".into());
            }),
            dup_resolve_variant(|root| {
                root["data"]["status"] = Value::String("distinct".into());
            }),
            dup_resolve_variant(|root| {
                root["data"]["version"] = serde_json::json!(2);
            }),
            dup_resolve_variant(|root| {
                root["data"]["version"] = serde_json::json!(4);
            }),
            dup_resolve_variant(|root| {
                root["data"]["canonicalCustomerId"] = Value::String("party-1".into());
            }),
            dup_resolve_variant(|root| {
                root["data"]["mergedCustomerId"] = Value::String("party-2".into());
            }),
            dup_resolve_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("status");
            }),
        ];
        for body in bodies {
            let rec = CuRec::new(200, &body);
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.resolve_customer_duplicate(&dup_resolve_input(), "dup-resolve-0001")),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let denied = [
            (401_u16, SalesError::Unauthorized),
            (403, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"OTHER_NOT_FOUND","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.resolve_customer_duplicate(&dup_resolve_input(), "dup-resolve-0001")),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let rec = CuRec::new(
            409,
            r#"{"error":{"code":"CUSTOMER_DUPLICATE_CHANGED","message":"changed"}}"#,
        );
        let port = http(rec);
        assert!(matches!(
            run(port.resolve_customer_duplicate(&dup_resolve_input(), "dup-resolve-0001")),
            Err(SalesError::Conflict(_))
        ));
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.resolve_customer_duplicate(&dup_resolve_input(), "dup-resolve-0001")),
            Err(SalesError::Unavailable(_))
        ));
    }

    fn ax_body() -> String {
        serde_json::json!({
            "data": {
                "binding": {
                    "id": "ax-1",
                    "company_id": "co1",
                    "order_id": "ord-1",
                    "customer_id": "party-1",
                    "email": "buyer@example.com",
                    "expires_at": 1893456000000_i64,
                    "status": "approved",
                    "reason": "Customer needs portal access",
                    "created_by": "user-1",
                    "approved_by": Value::Null,
                    "reviewed_at": Value::Null,
                    "version": 3,
                    "created_at": 1735689600000_i64,
                    "updated_at": 1735689700000_i64,
                    "number": "CAB-1",
                    "order_state": "fulfilled",
                    "branch_id": Value::Null,
                    "department_id": Value::Null,
                    "reviewers": 1,
                    "canReview": false,
                    "canReject": false,
                    "canRevoke": true,
                    "canInvite": false,
                },
                "events": [
                    {
                        "version": 1,
                        "action": "request",
                        "actor_id": "user-1",
                        "reason": "Customer needs portal access",
                        "created_at": 1735689600000_i64,
                    },
                    {
                        "version": 2,
                        "action": "approved",
                        "actor_id": "user-1",
                        "reason": "verified identity",
                        "created_at": 1735689650000_i64,
                    },
                ],
                "reads": [
                    {
                        "binding_version": 2,
                        "user_id": "user-2",
                        "read_at": 1735689700000_i64,
                        "projection_version": "p1",
                    },
                ],
            },
            "context": {"company": "co1"},
        })
        .to_string()
    }

    fn ax_variant(mutate: impl Fn(&mut Value)) -> String {
        let mut root: Value = serde_json::from_str(&ax_body()).expect("fixture");
        mutate(&mut root);
        root.to_string()
    }

    #[test]
    fn cu_ax_http_detail_shape_and_identity() {
        let rec = CuRec::new(200, &ax_body());
        let port = http(rec.clone());
        let detail = run(port.customer_access_detail("ax-1")).expect("detail");
        let detail = detail.expect("present");
        assert_eq!(detail.row.id, "ax-1");
        assert_eq!(detail.row.number, "CAB-1");
        assert_eq!(detail.row.status, "approved");
        assert_eq!(detail.row.customer_id, "party-1");
        assert_eq!(detail.row.email, "buyer@example.com");
        assert_eq!(detail.row.version, 3);
        assert!(detail.row.can_revoke);
        assert_eq!(detail.events.len(), 2);
        assert_eq!(detail.events[1].action, "approved");
        assert_eq!(detail.events[1].reason, "verified identity");
        assert_eq!(detail.reads.len(), 1);
        assert_eq!(detail.reads[0].binding_version, 2);
        assert_eq!(detail.reads[0].user_id, "user-2");
        assert_eq!(detail.reads[0].projection_version, "p1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-access/ax-1/detail-history"),
            "{}",
            calls[0].1
        );
    }

    #[test]
    fn cu_ax_http_malformed_and_denied() {
        let bodies = vec![
            ax_variant(|root| {
                root["data"]["binding"]["id"] = Value::String("ax-2".into());
            }),
            ax_variant(|root| {
                root["data"]["binding"]["status"] = Value::String("gone".into());
            }),
            ax_variant(|root| {
                root["data"]["binding"]["email"] = Value::String("Buyer@Example.com".into());
            }),
            ax_variant(|root| {
                root["data"]["binding"]["email"] = Value::String("nope".into());
            }),
            ax_variant(|root| {
                root["data"]["events"][0]["version"] = serde_json::json!(0);
            }),
            ax_variant(|root| {
                root["data"]["events"][1]["version"] = serde_json::json!(1);
            }),
            ax_variant(|root| {
                root["data"]["events"][0]["reason"] = Value::String("ab".into());
            }),
            ax_variant(|root| {
                root["data"]["reads"][0]["binding_version"] = serde_json::json!(0);
            }),
            ax_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("reads");
            }),
            ax_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("binding");
            }),
            ax_variant(|root| {
                root["data"]["binding"]
                    .as_object_mut()
                    .expect("binding")
                    .remove("company_id");
            }),
            ax_variant(|root| {
                root["data"]["binding"]["company_id"] = Value::String("co 9".into());
            }),
        ];
        for body in bodies {
            let rec = CuRec::new(200, &body);
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.customer_access_detail("ax-1")),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let rec = CuRec::new(
            404,
            r#"{"error":{"code":"CUSTOMER_ACCESS_NOT_FOUND","message":"missing"}}"#,
        );
        let port = http(rec);
        assert!(matches!(
            run(port.customer_access_detail("ax-1")),
            Ok(None)
        ));
        let denied = [
            (401_u16, SalesError::Unauthorized),
            (403, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"OTHER_NOT_FOUND","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.customer_access_detail("ax-1")),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.customer_access_detail("ax-1")),
            Err(SalesError::Unavailable(_))
        ));
        let foreign = ax_variant(|root| {
            root["data"]["binding"]["company_id"] = Value::String("co9".into());
        });
        let scoped = Context::new("co1", "as1", 3, 1, None, None).expect("valid context");
        let port = http(CuRec::new(200, &foreign)).with_context(scoped.clone());
        assert!(
            matches!(
                run(port.customer_access_detail("ax-1")),
                Err(SalesError::Unavailable(_))
            ),
            "foreign company binding must be unavailable"
        );
        let port = http(CuRec::new(200, &ax_body())).with_context(scoped);
        assert!(
            matches!(
                run(port.customer_access_detail("ax-1")),
                Ok(Some(_))
            ),
            "matching company binding must be present"
        );
    }

    #[test]
    fn cu_ax_http_boundary_stays_local() {
        let rec = CuRec::new(200, &ax_body());
        let port = http(rec.clone());
        let long = "x".repeat(201);
        for id in ["", ".", "..", "ax 1", "ax/1", "ax\\1", "ax\n1", long.as_str()] {
            assert!(
                matches!(
                    run(port.customer_access_detail(id)),
                    Err(SalesError::Invalid(_))
                ),
                "id {id:?} must stay local"
            );
        }
        assert!(rec.calls().is_empty());
    }

    fn ix_body() -> String {
        serde_json::json!({
            "data": {
                "rows": [
                    {
                        "id": "ix-1",
                        "company_id": "co1",
                        "customer_id": "party-1",
                        "customer_name": "Ada Trading",
                        "customer_code": "C-100",
                        "current_customer_version": 2,
                        "expected_customer_version": 2,
                        "previous_json": {"name": "Ada Tradin"},
                        "proposed_json": {"name": "Ada Trading"},
                        "status": "pending",
                        "evidence": "Signed amendment",
                        "created_by": "user-1",
                        "reviewed_by": null,
                        "version": 2,
                        "created_at": 1735689600000_i64,
                        "updated_at": 1735689700000_i64,
                        "actor_eligible": true,
                        "canReview": true,
                        "canResubmit": false,
                    },
                    {
                        "id": "ix-2",
                        "company_id": "co1",
                        "customer_id": "party-2",
                        "customer_name": "Beta Co",
                        "customer_code": "C-200",
                        "current_customer_version": 1,
                        "expected_customer_version": 1,
                        "previous_json": {"name": "Beta Co"},
                        "proposed_json": {"name": "Beta Company"},
                        "status": "rejected",
                        "evidence": "Registry extract",
                        "created_by": "user-1",
                        "reviewed_by": "user-2",
                        "version": 3,
                        "created_at": 1735689600000_i64,
                        "updated_at": 1735689800000_i64,
                        "actor_eligible": false,
                        "canReview": false,
                        "canResubmit": true,
                    },
                ],
                "customers": [],
                "canCreate": true,
            },
            "context": {"company": "co1"},
        })
        .to_string()
    }

    fn ix_variant(mutate: impl Fn(&mut Value)) -> String {
        let mut root: Value = serde_json::from_str(&ix_body()).expect("fixture");
        mutate(&mut root);
        root.to_string()
    }

    #[test]
    fn cu_ix_http_workspace_shape_and_identity() {
        let rec = CuRec::new(200, &ix_body());
        let port = http(rec.clone());
        let view = run(port.customer_identity_workspace()).expect("workspace");
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.rows[0].id, "ix-1");
        assert_eq!(view.rows[0].customer_id, "party-1");
        assert_eq!(view.rows[0].customer_name, "Ada Trading");
        assert_eq!(view.rows[0].customer_code, "C-100");
        assert_eq!(view.rows[0].status, "pending");
        assert_eq!(view.rows[0].evidence, "Signed amendment");
        assert_eq!(view.rows[0].version, 2);
        assert_eq!(view.rows[0].created_at, 1735689600000_i64);
        assert!(view.rows[0].can_review && !view.rows[0].can_resubmit);
        assert_eq!(view.rows[1].status, "rejected");
        assert!(!view.rows[1].can_review && view.rows[1].can_resubmit);
        assert!(view.can_create);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-identity"),
            "{}",
            calls[0].1
        );
        let rec = CuRec::new(200, &ix_body());
        let port = http(rec.clone());
        let context = Context::new("co1", "asg1", 7, 3, None, None).expect("valid context");
        let port = port.with_context(context);
        assert_eq!(
            run(port.customer_identity_workspace())
                .expect("scoped")
                .rows
                .len(),
            2
        );
        assert_eq!(rec.calls().len(), 1);
    }

    fn rev_body() -> String {
        "{\"data\":{\"reviews\":[{\"kind\":\"identity\",\"count\":2},{\"kind\":\"duplicates\",\"count\":0},{\"kind\":\"access\",\"count\":5}]}}".to_owned()
    }

    fn rev_variant(mutate: impl Fn(&mut Value)) -> String {
        let mut root: Value = serde_json::from_str(&rev_body()).expect("fixture");
        mutate(&mut root);
        root.to_string()
    }

    #[test]
    fn cu_http_review_counts_shape_and_identity() {
        let rec = CuRec::new(200, &rev_body());
        let port = http(rec.clone());
        let counts = run(port.customer_review_counts()).expect("counts");
        assert_eq!(counts.identity, 2);
        assert_eq!(counts.duplicates, 0);
        assert_eq!(counts.access, 5);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-reviews/counts"),
            "{}",
            calls[0].1
        );
    }

    #[test]
    fn cu_http_review_counts_malformed_and_denied() {
        let bodies = vec![
            rev_variant(|root| {
                root["data"]["reviews"]
                    .as_array_mut()
                    .expect("rows")
                    .swap(0, 1);
            }),
            rev_variant(|root| {
                root["data"]["reviews"]
                    .as_array_mut()
                    .expect("rows")
                    .pop();
            }),
            rev_variant(|root| {
                root["data"]["reviews"][0]["count"] = Value::from(-1);
            }),
            rev_variant(|root| {
                root["data"]["reviews"][1]["count"] = Value::String("0".into());
            }),
            rev_variant(|root| {
                root["data"]["reviews"][2]
                    .as_object_mut()
                    .expect("row")
                    .insert("extra".into(), Value::from(1));
            }),
            rev_variant(|root| {
                root["data"]
                    .as_object_mut()
                    .expect("data")
                    .remove("reviews");
            }),
        ];
        for body in bodies {
            let rec = CuRec::new(200, &body);
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.customer_review_counts()),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let denied = [
            (401_u16, SalesError::Unauthorized),
            (403, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"OTHER_NOT_FOUND","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.customer_review_counts()),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.customer_review_counts()),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn cu_ix_http_malformed_and_denied() {
        let bodies = vec![
            ix_variant(|root| {
                root["data"]["rows"][0]["company_id"] = Value::String("co9".into());
            }),
            ix_variant(|root| {
                root["data"]["rows"][1]["id"] = Value::String("ix-1".into());
            }),
            ix_variant(|root| {
                root["data"]["rows"][0]["status"] = Value::String("gone".into());
            }),
            ix_variant(|root| {
                root["data"]["rows"][0]["evidence"] = Value::String("ab".into());
            }),
            ix_variant(|root| {
                root["data"]["rows"][1]["canReview"] = Value::Bool(true);
            }),
            ix_variant(|root| {
                root["data"]["rows"][0]["canResubmit"] = Value::Bool(true);
            }),
            ix_variant(|root| {
                root["data"]["rows"][0]["customer_name"] = Value::String(String::new());
            }),
            ix_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("canCreate");
            }),
            ix_variant(|root| {
                root["data"].as_object_mut().expect("data").remove("rows");
            }),
        ];
        for body in bodies {
            let rec = CuRec::new(200, &body);
            let port = http(rec.clone());
            let context = Context::new("co1", "asg1", 7, 3, None, None).expect("valid context");
            let port = port.with_context(context);
            assert!(
                matches!(
                    run(port.customer_identity_workspace()),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let denied = [
            (401_u16, SalesError::Unauthorized),
            (403, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"OTHER_NOT_FOUND","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.customer_identity_workspace()),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.customer_identity_workspace()),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn cu_ix_http_decide_posts_exact_body_and_receipt() {
        let rec = CuRec::new(
            200,
            r#"{"data":{"id":"ix-1","status":"applied","version":3}}"#,
        );
        let port = http(rec.clone());
        let receipt = run(port.customer_identity_decide(
            "ix-1",
            "apply",
            2,
            "  Registry evidence verified  ",
            "sales-customer-identity-decide-ix-1-apply-v2-nonce1",
        ))
        .expect("apply decide");
        assert_eq!(receipt.id, "ix-1");
        assert_eq!(receipt.status, "applied");
        assert_eq!(receipt.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-identity"),
            "{}",
            calls[0].1
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({
                "id": "ix-1",
                "action": "apply",
                "expectedVersion": 2,
                "reason": "Registry evidence verified",
            })
        );
        assert!(calls[0].2.iter().any(|(name, value)| {
            name == "idempotency-key"
                && value == "sales-customer-identity-decide-ix-1-apply-v2-nonce1"
        }));
        let rec = CuRec::new(
            200,
            r#"{"data":{"id":"ix-1","status":"rejected","version":3}}"#,
        );
        let port = http(rec);
        let receipt = run(port.customer_identity_decide(
            "ix-1",
            "reject",
            2,
            "Evidence does not support the change",
            "sales-customer-identity-decide-ix-1-reject-v2-nonce1",
        ))
        .expect("reject decide");
        assert_eq!(receipt.status, "rejected");
        assert_eq!(receipt.version, 3);
    }

    #[test]
    fn cu_ix_http_decide_malformed_denied_and_local() {
        let key = "sales-customer-identity-decide-ix-1-apply-v2-nonce1";
        for body in [
            r#"{"data":{"id":"ix-9","status":"applied","version":3}}"#,
            r#"{"data":{"id":"ix-1","status":"rejected","version":3}}"#,
            r#"{"data":{"id":"ix-1","status":"applied","version":2}}"#,
            r#"{"data":{"id":"ix-1","status":"applied","version":3,"extra":true}}"#,
            r#"{"data":{"id":"ix-1","status":"applied"}}"#,
        ] {
            let rec = CuRec::new(200, body);
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.customer_identity_decide(
                        "ix-1",
                        "apply",
                        2,
                        "Registry evidence verified",
                        key,
                    )),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let denied = [
            (401_u16, SalesError::Unauthorized),
            (403, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"OTHER_NOT_FOUND","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.customer_identity_decide(
                    "ix-1",
                    "apply",
                    2,
                    "Registry evidence verified",
                    key,
                )),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let rec = CuRec::new(
            200,
            r#"{"data":{"id":"ix-1","status":"applied","version":3}}"#,
        );
        let port = http(rec.clone());
        for (id, action, version, reason, at) in [
            ("", "apply", 2, "Registry evidence verified", key),
            ("ix 1", "apply", 2, "Registry evidence verified", key),
            ("ix/1", "apply", 2, "Registry evidence verified", key),
            ("ix-1", "approve", 2, "Registry evidence verified", key),
            ("ix-1", "resubmit", 2, "Registry evidence verified", key),
            ("ix-1", "apply", 0, "Registry evidence verified", key),
            ("ix-1", "apply", 2, "no", key),
            ("ix-1", "apply", 2, "Registry evidence verified", ""),
            ("ix-1", "apply", 2, "Registry evidence verified", "bad key"),
        ] {
            assert!(
                matches!(
                    run(port.customer_identity_decide(id, action, version, reason, at)),
                    Err(SalesError::Invalid(_))
                ),
                "{id} {action} {version} {reason:?} {at:?} must stay local"
            );
        }
        assert!(rec.calls().is_empty());
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.customer_identity_decide(
                "ix-1",
                "apply",
                2,
                "Registry evidence verified",
                key,
            )),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn cu_ax_http_revoke_posts_exact_body_and_receipt() {
        let rec = CuRec::new(
            200,
            r#"{"data":{"id":"ax-1","status":"revoked","version":4}}"#,
        );
        let port = http(rec.clone());
        let receipt = run(port.customer_access_revoke(
            "ax-1",
            3,
            "  Invitation must no longer be usable  ",
            "sales-customer-access-revoke-ax-1-v3-nonce1",
        ))
        .expect("revoke access");
        assert_eq!(receipt.id, "ax-1");
        assert_eq!(receipt.status, "revoked");
        assert_eq!(receipt.version, 4);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-access/ax-1"),
            "{}",
            calls[0].1
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({
                "action": "revoke",
                "expectedVersion": 3,
                "reason": "Invitation must no longer be usable",
            })
        );
        assert!(calls[0].2.iter().any(|(name, value)| {
            name == "idempotency-key"
                && value == "sales-customer-access-revoke-ax-1-v3-nonce1"
        }));
    }

    #[test]
    fn cu_ax_http_revoke_malformed_denied_and_local() {
        let key = "sales-customer-access-revoke-ax-1-v3-nonce1";
        for body in [
            r#"{"data":{"id":"ax-9","status":"revoked","version":4}}"#,
            r#"{"data":{"id":"ax-1","status":"approved","version":4}}"#,
            r#"{"data":{"id":"ax-1","status":"revoked","version":3}}"#,
            r#"{"data":{"id":"ax-1","status":"revoked","version":4,"extra":true}}"#,
            r#"{"data":{"id":"ax-1","status":"revoked"}}"#,
        ] {
            let rec = CuRec::new(200, body);
            let port = http(rec.clone());
            assert!(
                matches!(
                    run(port.customer_access_revoke(
                        "ax-1",
                        3,
                        "Invitation must no longer be usable",
                        key,
                    )),
                    Err(SalesError::Unavailable(_))
                ),
                "body {body} must be unavailable"
            );
            assert_eq!(rec.calls().len(), 1);
        }
        let denied = [
            (401_u16, SalesError::Unauthorized),
            (403, SalesError::Forbidden),
            (404, SalesError::NotFound),
        ];
        for (status, want) in denied {
            let rec = CuRec::new(
                status,
                r#"{"error":{"code":"OTHER_NOT_FOUND","message":"denied"}}"#,
            );
            let port = http(rec);
            assert_eq!(
                run(port.customer_access_revoke(
                    "ax-1",
                    3,
                    "Invitation must no longer be usable",
                    key,
                )),
                Err(want),
                "status {status} must fail closed"
            );
        }
        let rec = CuRec::new(
            200,
            r#"{"data":{"id":"ax-1","status":"revoked","version":4}}"#,
        );
        let port = http(rec.clone());
        for (id, version, reason, at) in [
            ("", 3, "Invitation must no longer be usable", key),
            ("ax 1", 3, "Invitation must no longer be usable", key),
            ("ax/1", 3, "Invitation must no longer be usable", key),
            ("ax-1", 0, "Invitation must no longer be usable", key),
            ("ax-1", 3, "no", key),
            ("ax-1", 3, "Invitation must no longer be usable", ""),
            ("ax-1", 3, "Invitation must no longer be usable", "bad key"),
        ] {
            assert!(
                matches!(
                    run(port.customer_access_revoke(id, version, reason, at)),
                    Err(SalesError::Invalid(_))
                ),
                "{id} {version} {reason:?} {at:?} must stay local"
            );
        }
        assert!(rec.calls().is_empty());
        let port = http(CuRec::down());
        assert!(matches!(
            run(port.customer_access_revoke(
                "ax-1",
                3,
                "Invitation must no longer be usable",
                key,
            )),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn cu_default_port_is_unavailable() {
        struct Stub;

        impl SalesPort for Stub {
            fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
        }

        assert!(matches!(
            run(Stub.customer_workspace()),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.save_customer(None, &create_in(), "sales-customer-new-v0-nonce1")),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.customer_timeline("party-1", None)),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.customer_duplicate_detail("dup-1")),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.customer_duplicate_workspace()),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.create_customer_duplicate(
                &CuDupCreateInput {
                    left_customer_id: "party-1".to_owned(),
                    right_customer_id: "party-2".to_owned(),
                    evidence: "Same phone and tax id".to_owned(),
                },
                "dup-create-0001",
            )),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.resolve_customer_duplicate(
                &CuDupResolveInput {
                    review_id: "dup-1".to_owned(),
                    action: "distinct".to_owned(),
                    expected_version: 2,
                    canonical_customer_id: None,
                    reason: "Different tax registrations".to_owned(),
                },
                "dup-resolve-0001",
            )),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.customer_access_detail("ax-1")),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.customer_identity_workspace()),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.customer_review_counts()),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.customer_access_revoke(
                "ax-1",
                3,
                "Invitation must no longer be usable",
                "sales-customer-access-revoke-ax-1-v3-nonce1",
            )),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.customer_identity_decide(
                "ix-1",
                "apply",
                2,
                "Registry evidence verified",
                "sales-customer-identity-decide-ix-1-apply-v2-nonce1",
            )),
            Err(SalesError::Unavailable(_))
        ));
    }
}

#[cfg(test)]
mod is_master_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone)]
    struct Rec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        reply: Arc<Option<(u16, String)>>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new(Some((status, body.to_owned()))),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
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
            match self.reply.as_ref().as_ref() {
                Some((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                None => Err("transport down".to_owned()),
            }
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
            match self.reply.as_ref().as_ref() {
                Some((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                None => Err("transport down".to_owned()),
            }
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by initial masters".to_owned())
        }
    }

    fn http(rec: Rec) -> HttpSalesPort<Rec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
    }

    fn warehouse_in() -> IsWarehouseIn {
        IsWarehouseIn {
            code: "WH1".to_owned(),
            name: "Main Warehouse".to_owned(),
            branch_id: "branch-1".to_owned(),
        }
    }

    fn product_in() -> IsProductIn {
        IsProductIn {
            sku: "AB-1".to_owned(),
            name: "Widget".to_owned(),
            unit: "each".to_owned(),
            tracking_mode: "lot".to_owned(),
            price_minor: 1250,
            tax_bps: 700,
        }
    }

    #[test]
    fn is_master_create_warehouse_shape_and_receipt() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"warehouses-sales-initial-warehouse-nonce1","version":1}}"#,
        );
        let port = http(rec.clone());
        let receipt = run(
            port.create_initial_warehouse(&warehouse_in(), "sales-initial-warehouse-nonce1"),
        )
        .expect("create warehouse");
        assert_eq!(receipt.id, "warehouses-sales-initial-warehouse-nonce1");
        assert_eq!(receipt.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0].1.ends_with("/commerce/warehouses"),
            "{}",
            calls[0].1
        );
        assert!(calls[0].2.iter().any(|(name, value)| {
            name == "idempotency-key" && value == "sales-initial-warehouse-nonce1"
        }));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({
                "code": "WH1",
                "name": "Main Warehouse",
                "branchId": "branch-1",
                "status": "active",
            })
        );
    }

    #[test]
    fn is_master_create_product_shape_and_receipt() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"products-sales-initial-product-nonce1","version":1}}"#,
        );
        let port = http(rec.clone());
        let receipt =
            run(port.create_initial_product(&product_in(), "sales-initial-product-nonce1"))
                .expect("create product");
        assert_eq!(receipt.id, "products-sales-initial-product-nonce1");
        assert_eq!(receipt.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/commerce/products"), "{}", calls[0].1);
        assert!(calls[0].2.iter().any(|(name, value)| {
            name == "idempotency-key" && value == "sales-initial-product-nonce1"
        }));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({
                "itemType": "stock",
                "sku": "AB-1",
                "name": "Widget",
                "unit": "each",
                "trackingMode": "lot",
                "price": "12.50",
                "taxBps": 700,
                "status": "active",
            })
        );
    }

    #[test]
    fn is_master_validation_stays_local() {
        let rec = Rec::new(200, r#"{"data":{"id":"unused","version":1}}"#);
        let port = http(rec.clone());
        let mut bad_code = warehouse_in();
        bad_code.code = "W".to_owned();
        let mut no_branch = warehouse_in();
        no_branch.branch_id = String::new();
        let mut bad_sku = product_in();
        bad_sku.sku = "A".to_owned();
        let mut bad_unit = product_in();
        bad_unit.unit = String::new();
        let mut bad_tracking = product_in();
        bad_tracking.tracking_mode = "batch".to_owned();
        let mut bad_price = product_in();
        bad_price.price_minor = -1;
        let mut bad_tax = product_in();
        bad_tax.tax_bps = 10001;
        for input in [bad_code, no_branch] {
            assert!(matches!(
                run(port.create_initial_warehouse(&input, "sales-initial-warehouse-nonce1")),
                Err(SalesError::Invalid(_))
            ));
        }
        for input in [bad_sku, bad_unit, bad_tracking, bad_price, bad_tax] {
            assert!(matches!(
                run(port.create_initial_product(&input, "sales-initial-product-nonce1")),
                Err(SalesError::Invalid(_))
            ));
        }
        assert!(matches!(
            run(port.create_initial_product(&product_in(), "short")),
            Err(SalesError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn is_master_receipt_mismatch_and_denied_fail_closed() {
        let bodies = [
            r#"{"data":{"id":"warehouses-other","version":1}}"#,
            r#"{"data":{"id":"warehouses-sales-initial-warehouse-nonce1","version":2}}"#,
            r#"{"data":{"id":"warehouses-sales-initial-warehouse-nonce1","version":1,"extra":true}}"#,
        ];
        for body in bodies {
            let rec = Rec::new(200, body);
            let port = http(rec);
            assert!(matches!(
                run(port.create_initial_warehouse(
                    &warehouse_in(),
                    "sales-initial-warehouse-nonce1"
                )),
                Err(SalesError::Unavailable(_))
            ));
        }
        let denied = Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        );
        let port = http(denied);
        assert!(matches!(
            run(port.create_initial_product(&product_in(), "sales-initial-product-nonce1")),
            Err(SalesError::Forbidden)
        ));
    }

    #[test]
    fn is_master_default_port_is_unavailable() {
        struct Stub;

        impl SalesPort for Stub {
            fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
            fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
                Box::pin(async move { Err(SalesError::Unavailable("stub".into())) })
            }
        }

        assert!(matches!(
            run(Stub.create_initial_warehouse(&warehouse_in(), "sales-initial-warehouse-nonce1")),
            Err(SalesError::Unavailable(_))
        ));
        assert!(matches!(
            run(Stub.create_initial_product(&product_in(), "sales-initial-product-nonce1")),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn is_record_unavailable_view_passes_and_mismatch_is_none() {
        let empty = r##"{"data":{"companyId":"co1","available":false,"currency":null,"documentCurrency":null,"contextKey":null,"unavailableReason":"stock-authority-required","canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"goodsConfigured":false,"varianceAccountAvailable":false,"postingPeriodAvailable":false},"warehouses":[],"branches":[],"products":[],"record":null}}"##;
        let port = http(Rec::new(200, empty));
        let view = run(port.initial_record("cnt-1"))
            .expect("unavailable view")
            .expect("unavailable view present");
        assert!(!view.available);
        assert!(view.record.is_none());
        assert_eq!(
            view.unavailable_reason.as_deref(),
            Some("stock-authority-required")
        );
        let record_body = r##"{"data":{"companyId":"co1","available":true,"currency":"THB","documentCurrency":"THB","contextKey":null,"unavailableReason":null,"canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"goodsConfigured":true,"varianceAccountAvailable":true,"postingPeriodAvailable":true},"warehouses":[],"branches":[],"products":[],"record":{"sourceKind":"initial-physical-stock-count","id":"cnt-1","number":"CNT-1","status":"draft","version":1,"countDate":"2026-01-15","reason":"Opening stock count","warehouseId":"wh-1","warehouseName":"Main warehouse","productId":"prod-1","sku":"SKU-1","productName":"Widget","unit":"each","trackingMode":"none","countedQuantity":"12.500","countedValue":"125.00","unitCost":"10.00","lots":[{"lotCode":"LOT-1","serialNumber":null,"manufacturedDate":null,"expiryDate":null,"countedQuantity":"12.500","unitCost":"10.00"}],"journalId":null,"canSubmit":true,"canApprove":false,"canPost":false,"canReject":false,"canCancel":true,"decisions":[{"action":"created","reason":null,"actorName":"Nok","createdAt":1768435200000}]}}}"##;
        let port = http(Rec::new(200, record_body));
        assert_eq!(
            run(port.initial_record("cnt-1"))
                .expect("matching record")
                .expect("matching record present")
                .record
                .expect("record")
                .id,
            "cnt-1"
        );
        let port = http(Rec::new(200, record_body));
        assert!(run(port.initial_record("cnt-9"))
            .expect("foreign record")
            .is_none());
        let ready = format!(
            r#"{{"data":{{"companyId":"co1","available":true,"currency":"THB","documentCurrency":"THB","contextKey":"{}","unavailableReason":null,"canPrepare":true,"canCreateWarehouse":true,"canCreateProduct":true,"selection":{{"warehouseId":"wh-1","productId":"prod-1","countDate":"2026-01-15"}},"readiness":{{"goodsConfigured":true,"varianceAccountAvailable":true,"postingPeriodAvailable":true}},"warehouses":[{{"id":"wh-1","name":"Main warehouse","branchId":"br-1"}}],"branches":[{{"id":"br-1","name":"Bangkok"}}],"products":[{{"id":"prod-1","sku":"SKU-1","name":"Widget","unit":"each","trackingMode":"none"}}],"record":null}}}}"#,
            "a".repeat(64)
        );
        let port = http(Rec::new(200, &ready));
        assert!(run(port.initial_record("cnt-1"))
            .expect("recordless view")
            .is_none());
    }
}

#[cfg(test)]
mod ps_scope_tests {
    use super::*;
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    struct PsRec(u16, String);

    impl Transport for PsRec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.0,
                body: self.1.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.0,
                body: self.1.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used".to_owned())
        }
    }

    fn port(rec: PsRec, scoped: bool) -> HttpSalesPort<PsRec> {
        let made = HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        );
        if scoped {
            made.with_context(
                Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
        } else {
            made
        }
    }

    fn ctx() -> String {
        "a".repeat(64)
    }

    fn gd_in() -> GdIn {
        GdIn {
            context_key: ctx(),
            reason: "Initial goods posting setup".to_owned(),
            chart_id: "chart-1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "acc-1".to_owned(),
            payable_account_id: "acc-2".to_owned(),
            revenue_account_id: "acc-3".to_owned(),
            inventory_account_id: "acc-4".to_owned(),
            clearing_account_id: "acc-5".to_owned(),
            cogs_account_id: "acc-6".to_owned(),
            input_tax_account_id: "acc-7".to_owned(),
            output_tax_account_id: "acc-8".to_owned(),
            cash_account_id: "acc-9".to_owned(),
            expected_sales_defaults: None,
        }
    }

    #[test]
    fn ps_view_requires_company_scope() {
        let body = format!(
            r#"{{"data":{{"companyId":"co1","available":true,"contextKey":"{}","unavailableReason":null,"canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"canPrepareDefaults":true,"charts":[],"accounts":[],"periods":[],"rates":[],"defaults":[]}}}}"#,
            ctx()
        );
        let unscoped = port(PsRec(200, body.clone()), false);
        assert!(matches!(
            run(unscoped.posting_view()),
            Err(SalesError::Unavailable(_))
        ));
        let scoped = port(PsRec(200, body), true);
        assert_eq!(
            run(scoped.posting_view()).expect("scoped view").company_id,
            "co1"
        );
    }

    #[test]
    fn gd_view_requires_company_scope() {
        let body = format!(
            r#"{{"data":{{"companyId":"co1","available":true,"configured":false,"version":0,"canConfigure":true,"contextKey":"{}","configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unavailableReason":null}}}}"#,
            ctx()
        );
        let unscoped = port(PsRec(200, body.clone()), false);
        assert!(matches!(
            run(unscoped.goods_posting_view()),
            Err(SalesError::Unavailable(_))
        ));
        let scoped = port(PsRec(200, body), true);
        assert_eq!(
            run(scoped.goods_posting_view())
                .expect("scoped goods view")
                .company_id,
            "co1"
        );
    }

    #[test]
    fn gd_receipt_requires_company_scope() {
        let body = r#"{"data":{"id":"co1","status":"configured","version":1}}"#.to_owned();
        let key = "sales-goods-setup-co1-v1-abcdef0123456789";
        let unscoped = port(PsRec(200, body.clone()), false);
        assert!(matches!(
            run(unscoped.init_goods_posting(&gd_in(), key)),
            Err(SalesError::Unavailable(_))
        ));
        let scoped = port(PsRec(200, body), true);
        assert_eq!(
            run(scoped.init_goods_posting(&gd_in(), key))
                .expect("scoped receipt")
                .id,
            "co1"
        );
    }

    #[test]
    fn en_login_anonymous_form_without_workspace() {
        let got =
            en_record(EnRoute::Login, Some("sales"), None, false, true, false).expect("login");
        assert_eq!(got.outcome, EnOutcome::SignInForm);
        assert!(!got.signed_in);
        assert_eq!(got.company, None);
        assert_eq!(got.route.path(), "/login");
        assert_eq!(en_route("/login"), Some(EnRoute::Login));
    }

    #[test]
    fn en_login_directory_failure_keeps_local_form() {
        let got =
            en_record(EnRoute::Login, Some("sales"), None, false, false, true).expect("login");
        assert_eq!(got.outcome, EnOutcome::SignInForm);
        assert!(!got.directory);
        let shown =
            en_record(EnRoute::Login, Some("sales"), None, true, false, false).expect("login");
        assert!(shown.directory);
    }

    #[test]
    fn en_product_entry_signed_in_opens_tenant_workspace() {
        let held =
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        let got = en_record(
            EnRoute::ProductEntry,
            Some("sales"),
            Some(&held),
            false,
            false,
            false,
        )
        .expect("entry");
        assert_eq!(got.outcome, EnOutcome::Workspace);
        assert_eq!(got.company.as_deref(), Some("co1"));
        assert_eq!(en_route("/product-entry"), Some(EnRoute::ProductEntry));
    }

    #[test]
    fn en_product_entry_anonymous_and_bad_host_denied() {
        let anon = en_record(EnRoute::ProductEntry, Some("sales"), None, false, false, false)
            .expect("anon");
        assert_eq!(anon.outcome, EnOutcome::SignInRedirect);
        assert_eq!(
            en_record(EnRoute::ProductEntry, Some("account"), None, false, false, false)
                .expect("host")
                .outcome,
            EnOutcome::NotFound
        );
        assert_eq!(
            en_record(EnRoute::ProductEntry, None, None, false, false, false)
                .expect("host")
                .outcome,
            EnOutcome::NotFound
        );
    }

    #[test]
    fn en_product_entry_failure_is_error_not_workspace() {
        assert!(matches!(
            en_record(EnRoute::ProductEntry, Some("sales"), None, false, false, true),
            Err(SalesError::Unavailable(_))
        ));
    }
}

#[cfg(test)]
mod mkc_tests {
    use super::*;

    fn candidate() -> Value {
        serde_json::json!({
            "id": "cand-1",
            "contact_name": "Ada Lovelace",
            "contact_detail": "ada@example.test",
            "form_name": "Spring form",
            "status": "pending",
            "crm_lead_id": null,
            "version": 1
        })
    }

    #[test]
    fn mkc_detail_parses_candidate_and_history() {
        let data = serde_json::json!({
            "candidate": candidate(),
            "history": [{
                "id": "ev-1",
                "version": 1,
                "event_type": "form_submit",
                "channel": "web",
                "evidence": "form version 1"
            }]
        });
        let detail = mkc_detail_of(&data, "cand-1").expect("detail");
        assert_eq!(detail.candidate.contact_name, "Ada Lovelace");
        assert_eq!(detail.candidate.form_name, "Spring form");
        assert_eq!(detail.candidate.crm_lead_id, None);
        assert_eq!(detail.history.len(), 1);
        assert_eq!(detail.history[0].event_type, "form_submit");
    }

    #[test]
    fn mkc_detail_denies_id_mismatch_and_bad_status() {
        let data = serde_json::json!({"candidate": candidate(), "history": []});
        assert!(matches!(
            mkc_detail_of(&data, "cand-2"),
            Err(SalesError::Unavailable(_))
        ));
        let mut bad = candidate();
        bad["status"] = Value::String("archived".into());
        let data = serde_json::json!({"candidate": bad, "history": []});
        assert!(matches!(
            mkc_detail_of(&data, "cand-1"),
            Err(SalesError::Unavailable(_))
        ));
    }

    #[test]
    fn mkc_detail_keeps_crm_link_when_present() {
        let mut row = candidate();
        row["crm_lead_id"] = Value::String("lead-9".into());
        row["status"] = Value::String("handed_off".into());
        let data = serde_json::json!({"candidate": row, "history": []});
        let detail = mkc_detail_of(&data, "cand-1").expect("detail");
        assert_eq!(detail.candidate.crm_lead_id.as_deref(), Some("lead-9"));
        assert_eq!(detail.candidate.status, "handed_off");
    }

    #[test]
    fn mkc_id_rules_match_record_scope() {
        assert!(mkc_id_ok("cand-1"));
        for bad in ["", " cand-1", "cand-1 ", "cand/1", "cand\\1", "cand%31", "cand 1"] {
            assert!(!mkc_id_ok(bad), "{bad:?}");
        }
        assert!(!mkc_id_ok(&"x".repeat(201)));
    }
}

#[cfg(test)]
mod rep_scope_tests {
    use super::*;

    fn root(from: &str, to: &str, branch: Option<&str>, owner: Option<&str>) -> Value {
        let access = serde_json::json!({
            "crm": true, "marketing": false, "hotel": false,
            "salesRevenue": true, "hotelRevenue": false, "costs": false,
            "revision": "rev-1",
        });
        let mut filters = serde_json::json!({"from": from, "to": to});
        if let Some(branch) = branch {
            filters["branchId"] = Value::String(branch.to_owned());
        }
        if let Some(owner) = owner {
            filters["ownerId"] = Value::String(owner.to_owned());
        }
        serde_json::json!({
            "data": {
                "filters": filters,
                "access": access.clone(),
                "metrics": [], "definitions": [], "transitions": [],
                "lossReasons": [], "outcomes": [],
            },
            "options": {
                "branches": [], "properties": [], "campaigns": [],
                "owners": [], "access": access,
            },
            "context": {},
        })
    }

    fn filters() -> RepFilters {
        RepFilters {
            from: Some("2026-01-01".to_owned()),
            to: Some("2026-01-31".to_owned()),
            branch_id: Some("br1".to_owned()),
            property_id: None,
            campaign_id: None,
            owner_id: Some("u1".to_owned()),
        }
    }

    #[test]
    fn rep_view_accepts_echo_matching_request() {
        let view = rep_view_of(&root("2026-01-01", "2026-01-31", Some("br1"), Some("u1")), &filters())
            .expect("matching echo");
        assert_eq!(view.branch_id.as_deref(), Some("br1"));
        assert_eq!(view.owner_id.as_deref(), Some("u1"));
    }

    #[test]
    fn rep_view_rejects_stale_echo_after_filter_switch() {
        for stale in [
            root("2026-01-01", "2026-01-31", Some("br2"), Some("u1")),
            root("2026-02-01", "2026-01-31", Some("br1"), Some("u1")),
            root("2026-01-01", "2026-02-28", Some("br1"), Some("u1")),
            root("2026-01-01", "2026-01-31", Some("br1"), Some("u2")),
            root("2026-01-01", "2026-01-31", None, Some("u1")),
        ] {
            assert_eq!(
                rep_view_of(&stale, &filters()).expect_err("stale echo must fail"),
                SalesError::Unavailable("sales report filter mismatch".to_owned())
            );
        }
    }

    #[test]
    fn rep_view_rejects_echo_when_filter_unrequested() {
        let mut want = filters();
        want.branch_id = None;
        want.owner_id = None;
        assert_eq!(
            rep_view_of(&root("2026-01-01", "2026-01-31", Some("br1"), Some("u1")), &want)
                .expect_err("unrequested echo must fail"),
            SalesError::Unavailable("sales report filter mismatch".to_owned())
        );
    }

    #[test]
    fn rep_view_matches_property_and_campaign_echoes() {
        let mut want = filters();
        want.property_id = Some("p1".to_owned());
        want.campaign_id = Some("c1".to_owned());
        let mut matching = root("2026-01-01", "2026-01-31", Some("br1"), Some("u1"));
        matching["data"]["filters"]["propertyId"] = Value::String("p1".to_owned());
        matching["data"]["filters"]["campaignId"] = Value::String("c1".to_owned());
        let view = rep_view_of(&matching, &want).expect("matching property/campaign echo");
        assert_eq!(view.property_id.as_deref(), Some("p1"));
        assert_eq!(view.campaign_id.as_deref(), Some("c1"));
        let mut stale = matching;
        stale["data"]["filters"]["campaignId"] = Value::String("c2".to_owned());
        assert_eq!(
            rep_view_of(&stale, &want).expect_err("stale campaign echo must fail"),
            SalesError::Unavailable("sales report filter mismatch".to_owned())
        );
    }
}
