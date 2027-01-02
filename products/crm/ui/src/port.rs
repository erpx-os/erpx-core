use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::legal_wire;
use erpx_client::wire::{
    command_key as shared_command_key, cursor_suffix, error_code, error_message, escape,
    valid_command_key,
};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lead {
    pub id: String,
    pub title: String,
    pub contact_name: String,
    pub state: String,
    pub owner_name: String,
    pub customer_name: String,
    pub expected_minor: Option<i64>,
    pub currency: String,
    pub due_date: String,
    pub close_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub id: String,
    pub lead_title: String,
    pub subject: String,
    pub kind: String,
    pub owner_name: String,
    pub due_date: String,
    pub state: String,
    pub outcome: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadPage {
    pub items: Vec<Lead>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityPage {
    pub items: Vec<Activity>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaseEvent {
    pub id: String,
    pub lead_id: String,
    pub opportunity_id: Option<String>,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub snapshot: Value,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedSales {
    pub id: String,
    pub number: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedQuote {
    pub id: String,
    pub number: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opportunity {
    pub lead_id: String,
    pub opportunity_id: Option<String>,
    pub status: String,
    pub stage: String,
    pub lead_version: Option<i64>,
    pub opportunity_version: Option<i64>,
    pub quote_id: Option<String>,
    pub quote_version: Option<i64>,
    pub sales_id: Option<String>,
    pub sales_version: Option<i64>,
    pub reservation_id: Option<String>,
    pub property_id: Option<String>,
    pub expected_minor: Option<i64>,
    pub currency: String,
    pub close_date: String,
    pub linked_sales: Vec<LinkedSales>,
    pub quotes: Vec<LinkedQuote>,
    pub can_act: Option<bool>,
    pub can_manage: Option<bool>,
    pub account_customer_id: Option<String>,
    pub customers: Vec<QualifyCustomer>,
    pub company_currency: String,
    pub owner_id: Option<String>,
    pub recipients: Vec<ActivityRecipient>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpportunityChange {
    pub action: String,
    pub expected_version: i64,
    pub lead_version: i64,
    pub quote_id: Option<String>,
    pub quote_version: Option<i64>,
    pub loss_reason: Option<String>,
    pub sales_id: Option<String>,
    pub sales_version: Option<i64>,
    pub reservation_id: Option<String>,
    pub property_id: Option<String>,
    pub reason: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpportunityReceipt {
    pub id: String,
    pub version: i64,
    pub lead_version: i64,
    pub stage: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QualifyCustomer {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadQualify {
    pub customer_id: String,
    pub expected_value: String,
    pub close_date: String,
    pub expected_version: i64,
    pub reason: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadQualifyReceipt {
    pub id: String,
    pub version: i64,
    pub opportunity_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadReassign {
    pub owner_id: String,
    pub due_date: String,
    pub expected_version: i64,
    pub reason: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadReassignReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadStateChange {
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadStateReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureBranch {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureCampaign {
    pub id: String,
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureContext {
    pub can_create: Option<bool>,
    pub branches: Vec<CaptureBranch>,
    pub campaigns: Vec<CaptureCampaign>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadCreate {
    pub branch_id: String,
    pub title: String,
    pub contact_name: String,
    pub contact_detail: String,
    pub source: String,
    pub source_evidence: Option<String>,
    pub campaign_id: Option<String>,
    pub account_id: Option<String>,
    pub contact_id: Option<String>,
    pub brief: String,
    pub due_date: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadCreateReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityRecipient {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityContext {
    pub lead_id: String,
    pub lead_version: Option<i64>,
    pub status: String,
    pub stage: String,
    pub can_create: bool,
    pub recipients: Vec<ActivityRecipient>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityCreate {
    pub lead_id: String,
    pub expected_version: i64,
    pub activity_type: String,
    pub subject: String,
    pub details: String,
    pub owner_id: String,
    pub due_date: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityChangeContext {
    pub activity_id: String,
    pub version: Option<i64>,
    pub status: String,
    pub can_complete: Option<bool>,
    pub can_change: Option<bool>,
    pub can_manage: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityChange {
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityReassignContext {
    pub activity_id: String,
    pub version: Option<i64>,
    pub status: String,
    pub can_manage: Option<bool>,
    pub owner_id: Option<String>,
    pub due_date: Option<String>,
    pub recipients: Vec<ActivityRecipient>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityReassign {
    pub expected_version: i64,
    pub owner_id: String,
    pub due_date: String,
    pub reason: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityAccount {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub finance_party_id: Option<String>,
    pub review_evidence: Option<String>,
    pub version: Option<i64>,
    pub finance_customer_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityContact {
    pub id: String,
    pub account_id: String,
    pub name: String,
    pub detail: Option<String>,
    pub version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityGuestLink {
    pub id: String,
    pub contact_id: String,
    pub guest_id: String,
    pub property_id: String,
    pub sharing_state: String,
    pub sharing_evidence: Option<String>,
    pub version: Option<i64>,
    pub property_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identities {
    pub accounts: Vec<IdentityAccount>,
    pub contacts: Vec<IdentityContact>,
    pub customers: Vec<QualifyCustomer>,
    pub guest_links: Vec<IdentityGuestLink>,
    pub can_review: Option<bool>,
    pub can_create: Option<bool>,
    pub can_guest_review: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityAccountCreate {
    pub kind: String,
    pub name: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityContactCreate {
    pub account_id: String,
    pub name: String,
    pub detail: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityLinkFinance {
    pub account_id: String,
    pub customer_id: String,
    pub expected_version: i64,
    pub evidence: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityLinkGuest {
    pub contact_id: String,
    pub guest_id: String,
    pub property_id: String,
    pub evidence: String,
    pub sharing_evidence: Option<String>,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityGuestSharing {
    pub link_id: String,
    pub expected_version: i64,
    pub state: String,
    pub evidence: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestStay {
    pub guest_id: String,
    pub reservation_id: String,
    pub reservation_state: Option<String>,
    pub stay_id: Option<String>,
    pub stay_state: Option<String>,
    pub arrival: Option<String>,
    pub departure: Option<String>,
    pub property_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestHistory {
    pub contact_id: String,
    pub contact_name: String,
    pub account_id: String,
    pub stays: Vec<GuestStay>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadGuestCandidate {
    pub id: String,
    pub name: String,
    pub property_id: String,
    pub property_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadGuestContext {
    pub lead_id: String,
    pub contact_id: Option<String>,
    pub can_manage: Option<bool>,
    pub candidates: Vec<LeadGuestCandidate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkEntry {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: Option<bool>,
    pub action_kind: Option<String>,
    pub responsible_queue: String,
    pub next_action: String,
    pub due_at: i64,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarLeadFact {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub status: String,
    pub version: i64,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub owner_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarLeadFactsQuery {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub scope_ids: Vec<String>,
    pub from: String,
    pub to: String,
    pub mode: String,
    pub user_id: String,
    pub person_id: Option<String>,
    pub search: String,
    pub limit: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpportunityCount {
    pub customer_id: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpportunityCountsQuery {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub customer_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenOpportunity {
    pub id: String,
    pub title: String,
    pub due_date: String,
    pub stage: String,
    pub close_date: String,
    pub expected_minor: i64,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenOpportunitiesQuery {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub customer_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentAccountQuery {
    pub target_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub user_id: String,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentOpportunityQuery {
    pub target_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentAccountPolicy {
    pub company_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentOpportunityPolicy {
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub owner_id: String,
    pub version: i64,
    pub owner_eligible: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReportFilters {
    pub from: Option<String>,
    pub to: Option<String>,
    pub branch_id: Option<String>,
    pub property_id: Option<String>,
    pub campaign_id: Option<String>,
    pub owner_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportAccess {
    pub crm: bool,
    pub marketing: bool,
    pub hotel: bool,
    pub sales_revenue: bool,
    pub hotel_revenue: bool,
    pub costs: bool,
    pub revision: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReportValue {
    None,
    Int(i64),
    Float(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportMetric {
    pub id: String,
    pub label: String,
    pub value: ReportValue,
    pub unit: String,
    pub formula: String,
    pub source: String,
    pub drilldown: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportDefinition {
    pub id: String,
    pub unit: String,
    pub formula: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportBreak {
    pub name: String,
    pub count: i64,
    pub lead_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportOutcome {
    pub lead_id: String,
    pub source: String,
    pub source_id: String,
    pub state: String,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportView {
    pub from: String,
    pub to: String,
    pub branch_id: Option<String>,
    pub property_id: Option<String>,
    pub campaign_id: Option<String>,
    pub owner_id: Option<String>,
    pub access: ReportAccess,
    pub metrics: Vec<ReportMetric>,
    pub definitions: Vec<ReportDefinition>,
    pub transitions: Vec<ReportBreak>,
    pub loss_reasons: Vec<ReportBreak>,
    pub outcomes: Vec<ReportOutcome>,
    pub branches: Vec<ReportOption>,
    pub properties: Vec<ReportOption>,
    pub campaigns: Vec<ReportOption>,
    pub owners: Vec<ReportOption>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarketingTouch {
    pub campaign_id: Option<String>,
    pub source: String,
    pub leads: i64,
    pub wins: i64,
    pub cost_minor: Option<i64>,
    pub recognized_minor: i64,
    pub roi: Option<f64>,
    pub roi_reason: Option<String>,
    pub candidate_ids: Vec<String>,
    pub lead_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarketingReportView {
    pub from: String,
    pub to: String,
    pub branch_id: Option<String>,
    pub property_id: Option<String>,
    pub campaign_id: Option<String>,
    pub owner_id: Option<String>,
    pub metrics: Vec<ReportMetric>,
    pub definitions: Vec<ReportDefinition>,
    pub first_touch: Vec<MarketingTouch>,
    pub last_touch: Vec<MarketingTouch>,
    pub unattributed: Option<i64>,
    pub unattributed_candidate_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderReadiness {
    pub id: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub ready: bool,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderReadinessView {
    pub items: Vec<ProviderReadiness>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingAssetCreate {
    pub kind: String,
    pub name: String,
    pub headline: String,
    pub summary: String,
    pub reference: String,
    pub consent_required: bool,
    pub content_asset_id: Option<String>,
    pub content_version: Option<i64>,
    pub media_publication_id: Option<String>,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingAssetReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingCandidate {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub form_id: String,
    pub form_version: i64,
    pub form_name: String,
    pub contact_name: String,
    pub contact_detail: String,
    pub consent_evidence: String,
    pub attribution_json: String,
    pub brief: String,
    pub status: String,
    pub crm_lead_id: Option<String>,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingCandidateEvent {
    pub id: String,
    pub candidate_id: String,
    pub version: i64,
    pub event_type: String,
    pub channel: String,
    pub evidence: String,
    pub actor_id: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingCandidateDetail {
    pub candidate: MarketingCandidate,
    pub history: Vec<MarketingCandidateEvent>,
    pub can_write: Option<bool>,
    pub can_handoff: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateEngagement {
    pub expected_version: i64,
    pub event_type: String,
    pub channel: String,
    pub reason: String,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateHandoff {
    pub expected_version: i64,
    pub reason: String,
    pub due_date: Option<String>,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingCandidateReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub crm_lead_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseControls {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferencePurchases {
    pub marketing: PurchaseControls,
    pub hotel: PurchaseControls,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PurchaseContext {
    pub controls: Option<PurchaseControls>,
    pub references: Option<ReferencePurchases>,
}

impl PurchaseContext {
    pub fn new_work_allowed(&self) -> bool {
        self.controls
            .as_ref()
            .map(|controls| controls.new_work)
            .unwrap_or(true)
    }

    pub fn settle_allowed(&self) -> bool {
        self.controls
            .as_ref()
            .map(|controls| controls.settle_existing)
            .unwrap_or(true)
    }

    pub fn marketing_new_work_allowed(&self) -> bool {
        self.references
            .as_ref()
            .map(|references| references.marketing.new_work)
            .unwrap_or(true)
    }

    pub fn marketing_settle_allowed(&self) -> bool {
        self.references
            .as_ref()
            .map(|references| references.marketing.settle_existing)
            .unwrap_or(true)
    }

    pub fn hotel_new_work_allowed(&self) -> bool {
        self.references
            .as_ref()
            .map(|references| references.hotel.new_work)
            .unwrap_or(true)
    }

    pub fn hotel_settle_allowed(&self) -> bool {
        self.references
            .as_ref()
            .map(|references| references.hotel.settle_existing)
            .unwrap_or(true)
    }
}

fn purchase_controls_of(row: &Value) -> Option<PurchaseControls> {
    if !exact_keys(row, &["newWork", "settleExisting", "history", "revision"]) {
        return None;
    }
    Some(PurchaseControls {
        new_work: row.get("newWork")?.as_bool()?,
        settle_existing: row.get("settleExisting")?.as_bool()?,
        history: row.get("history")?.as_bool()?,
        revision: report_text(row, "revision", 512, true)?,
    })
}

pub fn purchase_context_of(data: &Value) -> Result<PurchaseContext, CrmError> {
    let controls = match data.get("purchase") {
        None | Some(Value::Null) => None,
        Some(row) => Some(purchase_controls_of(row).ok_or_else(|| {
            CrmError::Unavailable("malformed purchase controls in CRM response".into())
        })?),
    };
    let references = match data.get("referencePurchases") {
        None | Some(Value::Null) => None,
        Some(row) => {
            let marketing = row
                .get("marketing")
                .and_then(purchase_controls_of)
                .ok_or_else(|| {
                    CrmError::Unavailable("malformed purchase controls in CRM response".into())
                })?;
            let hotel = row
                .get("hotel")
                .and_then(purchase_controls_of)
                .ok_or_else(|| {
                    CrmError::Unavailable("malformed purchase controls in CRM response".into())
                })?;
            Some(ReferencePurchases { marketing, hotel })
        }
    };
    Ok(PurchaseContext {
        controls,
        references,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrmError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Denied(String),
    Conflict(String),
}

impl fmt::Display for CrmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CrmError::Unauthorized => write!(f, "unauthorized"),
            CrmError::NotFound => write!(f, "not found"),
            CrmError::Unavailable(message) => write!(f, "unavailable: {message}"),
            CrmError::Invalid(message) => write!(f, "invalid request: {message}"),
            CrmError::Denied(message) => write!(f, "denied: {message}"),
            CrmError::Conflict(message) => write!(f, "conflict: {message}"),
        }
    }
}

impl std::error::Error for CrmError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, CrmError>> + Send + 'a>>;

pub trait CrmPort: Send + Sync {
    fn list_leads<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, LeadPage>;
    fn list_leads_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        stage: Option<&'a str>,
    ) -> Fut<'a, LeadPage> {
        let stage_open = match stage {
            None => true,
            Some(value) => value.is_empty(),
        };
        if search.trim().is_empty() && stage_open {
            self.list_leads(cursor)
        } else {
            Box::pin(async move {
                Err(CrmError::Unavailable(
                    "CRM lead search is unavailable in this port".into(),
                ))
            })
        }
    }
    fn get_lead<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Lead>>;
    fn list_activities<'a>(&'a self, lead_id: &'a str) -> Fut<'a, ActivityPage>;
    fn get_activity<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Activity>>;
    fn get_opportunity<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Opportunity>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Opportunity stage is unavailable in this port".into(),
            ))
        })
    }
    fn opportunity_workspace<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<(Opportunity, Option<PurchaseContext>)>> {
        Box::pin(async move {
            let Some(record) = self.get_opportunity(id).await? else {
                return Ok(None);
            };
            let purchase = self.get_opportunity_purchase(id).await?;
            Ok(Some((record, purchase)))
        })
    }
    fn change_opportunity<'a>(
        &'a self,
        _lead_id: &'a str,
        _change: &'a OpportunityChange,
    ) -> Fut<'a, OpportunityReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Opportunity changes are unavailable in this port".into(),
            ))
        })
    }
    fn qualify_lead<'a>(
        &'a self,
        _lead_id: &'a str,
        _qualify: &'a LeadQualify,
    ) -> Fut<'a, LeadQualifyReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Lead qualification is unavailable in this port".into(),
            ))
        })
    }
    fn reassign_lead<'a>(
        &'a self,
        _lead_id: &'a str,
        _reassign: &'a LeadReassign,
    ) -> Fut<'a, LeadReassignReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Lead reassignment is unavailable in this port".into(),
            ))
        })
    }
    fn change_lead_state<'a>(
        &'a self,
        _lead_id: &'a str,
        _change: &'a LeadStateChange,
    ) -> Fut<'a, LeadStateReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Lead state changes are unavailable in this port".into(),
            ))
        })
    }
    fn get_capture_context<'a>(&'a self) -> Fut<'a, CaptureContext> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Lead capture is unavailable in this port".into(),
            ))
        })
    }
    fn create_lead<'a>(&'a self, _create: &'a LeadCreate) -> Fut<'a, LeadCreateReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Lead capture is unavailable in this port".into(),
            ))
        })
    }
    fn get_activity_context<'a>(&'a self, _lead_id: &'a str) -> Fut<'a, Option<ActivityContext>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Activity creation is unavailable in this port".into(),
            ))
        })
    }
    fn create_activity<'a>(
        &'a self,
        _create: &'a ActivityCreate,
    ) -> Fut<'a, ActivityReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Activity creation is unavailable in this port".into(),
            ))
        })
    }
    fn get_activity_change_context<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<ActivityChangeContext>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Activity changes are unavailable in this port".into(),
            ))
        })
    }
    fn change_activity<'a>(
        &'a self,
        _activity_id: &'a str,
        _change: &'a ActivityChange,
    ) -> Fut<'a, ActivityReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Activity changes are unavailable in this port".into(),
            ))
        })
    }
    fn get_activity_reassign_context<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<ActivityReassignContext>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Activity reassignment is unavailable in this port".into(),
            ))
        })
    }
    fn reassign_activity<'a>(
        &'a self,
        _activity_id: &'a str,
        _reassign: &'a ActivityReassign,
    ) -> Fut<'a, ActivityReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Activity reassignment is unavailable in this port".into(),
            ))
        })
    }
    fn get_identities<'a>(&'a self) -> Fut<'a, Identities> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM identities are unavailable in this port".into(),
            ))
        })
    }
    fn create_identity_account<'a>(
        &'a self,
        _create: &'a IdentityAccountCreate,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Identity changes are unavailable in this port".into(),
            ))
        })
    }
    fn create_identity_contact<'a>(
        &'a self,
        _create: &'a IdentityContactCreate,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Identity changes are unavailable in this port".into(),
            ))
        })
    }
    fn link_identity_finance<'a>(
        &'a self,
        _link: &'a IdentityLinkFinance,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Identity changes are unavailable in this port".into(),
            ))
        })
    }
    fn link_identity_guest<'a>(
        &'a self,
        _link: &'a IdentityLinkGuest,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Identity changes are unavailable in this port".into(),
            ))
        })
    }
    fn change_guest_sharing<'a>(
        &'a self,
        _change: &'a IdentityGuestSharing,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Identity changes are unavailable in this port".into(),
            ))
        })
    }
    fn get_guest_history<'a>(&'a self, _contact_id: &'a str) -> Fut<'a, GuestHistory> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM guest history is unavailable in this port".into(),
            ))
        })
    }
    fn get_lead_guest_context<'a>(
        &'a self,
        _lead_id: &'a str,
    ) -> Fut<'a, Option<LeadGuestContext>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Lead guest review is unavailable in this port".into(),
            ))
        })
    }
    fn get_report<'a>(&'a self, _filters: &'a ReportFilters) -> Fut<'a, ReportView> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM reports are unavailable in this port".into(),
            ))
        })
    }
    fn get_marketing_report<'a>(
        &'a self,
        _filters: &'a ReportFilters,
    ) -> Fut<'a, MarketingReportView> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM marketing reports are unavailable in this port".into(),
            ))
        })
    }
    fn get_provider_readiness<'a>(&'a self) -> Fut<'a, ProviderReadinessView> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM provider readiness is unavailable in this port".into(),
            ))
        })
    }
    fn create_marketing_asset<'a>(
        &'a self,
        _create: &'a MarketingAssetCreate,
    ) -> Fut<'a, MarketingAssetReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Marketing asset drafting is unavailable in this port".into(),
            ))
        })
    }
    fn get_marketing_candidate<'a>(
        &'a self,
        _candidate_id: &'a str,
    ) -> Fut<'a, Option<MarketingCandidateDetail>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Marketing lead candidates are unavailable in this port".into(),
            ))
        })
    }
    fn record_candidate_engagement<'a>(
        &'a self,
        _candidate_id: &'a str,
        _engagement: &'a CandidateEngagement,
    ) -> Fut<'a, MarketingCandidateReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Marketing candidate qualification is unavailable in this port".into(),
            ))
        })
    }
    fn handoff_marketing_candidate<'a>(
        &'a self,
        _candidate_id: &'a str,
        _handoff: &'a CandidateHandoff,
    ) -> Fut<'a, MarketingCandidateReceipt> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "Marketing candidate handoff is unavailable in this port".into(),
            ))
        })
    }
    fn get_capture_purchase<'a>(&'a self) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move { Ok(None) })
    }
    fn get_opportunity_purchase<'a>(
        &'a self,
        _lead_id: &'a str,
    ) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move { Ok(None) })
    }
    fn get_activity_purchase<'a>(
        &'a self,
        _lead_id: &'a str,
    ) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move { Ok(None) })
    }
    fn get_activity_change_purchase<'a>(
        &'a self,
        _activity_id: &'a str,
    ) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move { Ok(None) })
    }
    fn get_identities_purchase<'a>(&'a self) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move { Ok(None) })
    }
    fn list_case_events<'a>(&'a self, _lead_id: &'a str) -> Fut<'a, Vec<CaseEvent>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM case history is unavailable in this port".into(),
            ))
        })
    }
    fn list_work<'a>(&'a self) -> Fut<'a, Vec<WorkEntry>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM work queue is unavailable in this port".into(),
            ))
        })
    }
    fn list_activity_work<'a>(&'a self) -> Fut<'a, Vec<WorkEntry>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM activity work is unavailable in this port".into(),
            ))
        })
    }
    fn list_calendar_leads<'a>(
        &'a self,
        _query: &'a CalendarLeadFactsQuery,
    ) -> Fut<'a, Vec<CalendarLeadFact>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM calendar leads are unavailable in this port".into(),
            ))
        })
    }
    fn get_opportunity_counts<'a>(
        &'a self,
        _query: &'a OpportunityCountsQuery,
    ) -> Fut<'a, Vec<OpportunityCount>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM opportunity counts are unavailable in this port".into(),
            ))
        })
    }
    fn get_open_opportunities<'a>(
        &'a self,
        _query: &'a OpenOpportunitiesQuery,
    ) -> Fut<'a, Vec<OpenOpportunity>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM open opportunities are unavailable in this port".into(),
            ))
        })
    }
    fn get_attachment_account_policy<'a>(
        &'a self,
        _query: &'a AttachmentAccountQuery,
    ) -> Fut<'a, Option<AttachmentAccountPolicy>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM attachment policy is unavailable in this port".into(),
            ))
        })
    }
    fn get_attachment_opportunity_policy<'a>(
        &'a self,
        _query: &'a AttachmentOpportunityQuery,
    ) -> Fut<'a, Option<AttachmentOpportunityPolicy>> {
        Box::pin(async move {
            Err(CrmError::Unavailable(
                "CRM attachment policy is unavailable in this port".into(),
            ))
        })
    }
    fn company_id(&self) -> Option<String> {
        None
    }
    fn user_id(&self) -> Option<String> {
        None
    }
    fn scope_ids(&self) -> Vec<String> {
        Vec::new()
    }
}

const DROP_HDRS: [&str; 4] = [
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-requested-company",
];

const CTX_HDRS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpCrmPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    user: Option<String>,
    scopes: Vec<String>,
    transport: T,
}

impl<T: Transport> HttpCrmPort<T> {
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
            user: None,
            scopes: Vec::new(),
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

    pub fn with_user_scope(mut self, user_id: &str, scope_ids: &[String]) -> Self {
        let user_id = user_id.trim();
        if valid_case_event_id(user_id) {
            self.user = Some(user_id.to_owned());
        }
        let mut scopes = Vec::new();
        for scope in scope_ids {
            let scope = scope.trim();
            if valid_case_event_id(scope) {
                scopes.push(scope.to_owned());
            }
        }
        self.scopes = scopes;
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = legal_wire::scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            !DROP_HDRS
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
                && (self.context_user.is_some()
                    || !name.eq_ignore_ascii_case("x-erpx-context-user"))
        });
        out
    }

    fn check_envelope(&self, body: &str) -> Result<(), CrmError> {
        let stale = || CrmError::Unavailable("stale work context in CRM response".into());
        let bad = || CrmError::Unavailable("malformed context in CRM response".into());
        let Ok(root) = serde_json::from_str::<Value>(body) else {
            return Ok(());
        };
        let Some(context) = root.get("context").filter(|value| !value.is_null()) else {
            return Ok(());
        };
        if !context.is_object() {
            return Err(bad());
        }
        if let Some(held) = &self.context {
            match context.get("companyId") {
                None | Some(Value::Null) => {}
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if claimed.as_str() != held.company() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
            match context.get("assignmentId") {
                None | Some(Value::Null) => {}
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if claimed.as_str() != held.assignment() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
            match context.get("assignmentVersion") {
                None | Some(Value::Null) => {}
                Some(value) => match value.as_u64() {
                    Some(claimed) if claimed == held.assignment_version() => {}
                    Some(_) => return Err(stale()),
                    None => return Err(bad()),
                },
            }
            match context.get("revision") {
                None | Some(Value::Null) => {}
                Some(value) => match value.as_u64() {
                    Some(claimed) if claimed == held.revision() => {}
                    Some(_) => return Err(stale()),
                    None => return Err(bad()),
                },
            }
            match context.get("branchSlug") {
                None => {}
                Some(Value::Null) => {
                    if held.branch().is_some() {
                        return Err(stale());
                    }
                }
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if Some(claimed.as_str()) != held.branch() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
            match context.get("departmentSlug") {
                None => {}
                Some(Value::Null) => {
                    if held.department().is_some() {
                        return Err(stale());
                    }
                }
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if Some(claimed.as_str()) != held.department() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
        }
        if let Some(user) = &self.context_user {
            match context.get("userId") {
                None | Some(Value::Null) => {}
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if claimed.as_str() != user.as_str() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
        }
        Ok(())
    }

    fn checked(&self, reply: TransportResponse) -> Result<TransportResponse, CrmError> {
        self.check_envelope(&reply.body)?;
        Ok(reply)
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/crm{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn root_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        self.send_url(&self.url(suffix))
    }

    fn send_root(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        self.send_url(&self.root_url(suffix))
    }

    fn send_url(&self, url: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body)
                .unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, CrmError> {
        self.checked(self.send(suffix).map_err(FetchError::into_error)?)
    }

    fn get_root(&self, suffix: &str) -> Result<TransportResponse, CrmError> {
        self.checked(self.send_root(suffix).map_err(FetchError::into_error)?)
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, CrmError> {
        self.post_to(&self.url(suffix), body, extra)
    }

    fn post_root(
        &self,
        suffix: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, CrmError> {
        self.post_to(&self.root_url(suffix), body, extra)
    }

    fn post_to(
        &self,
        url: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, CrmError> {
        self.post_url(url, body, extra)
    }

    fn post_url(
        &self,
        url: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, CrmError> {
        if self.slug.is_empty() {
            return Err(CrmError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("idempotency-key"));
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.extend(extra.iter().filter(|(name, _)| {
            !name.eq_ignore_ascii_case("x-erpx-context-record")
                && !name.eq_ignore_ascii_case("x-erpx-context-user")
                && !name.eq_ignore_ascii_case("content-type")
                && !DROP_HDRS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
                && !CTX_HDRS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
        }).cloned());
        let reply = self
            .transport
            .post(url, &headers, body)
            .map_err(CrmError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return self.checked(reply);
        }
        let message = error_message(&reply.body)
            .unwrap_or_else(|| format!("http {}", reply.status));
        Err(match reply.status {
            401 => CrmError::Unauthorized,
            403 => CrmError::Denied(message),
            404 => CrmError::NotFound,
            409 => CrmError::Conflict(message),
            400 | 422 => CrmError::Invalid(message),
            _ => CrmError::Unavailable(message),
        })
    }

    fn marketing_candidate_detail(
        &self,
        candidate_id: &str,
    ) -> Result<Option<MarketingCandidateDetail>, CrmError> {
        if candidate_id.is_empty() || candidate_id.chars().count() > 200 {
            return Err(CrmError::Invalid("candidate id is required".into()));
        }
        let suffix = format!("/marketing/leads/{}", escape(candidate_id));
        let reply = match self.get_root(&suffix) {
            Ok(reply) => reply,
            Err(CrmError::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| CrmError::Unavailable(error.to_string()))?;
        marketing_candidate_detail_of(&root).map(Some)
    }

    fn workspace_data(&self, id: &str) -> Result<Option<Value>, CrmError> {
        let suffix = format!("/workspace/{}", escape(id));
        let Some(reply) =
            self.get_opt(&suffix, &["CRM_LEAD_NOT_FOUND", "CRM_SOURCE_NOT_FOUND"])?
        else {
            return Ok(None);
        };
        Ok(Some(data_of(&reply.body)?))
    }

    fn workspace_row(&self, id: &str) -> Result<Option<Value>, CrmError> {
        let Some(data) = self.workspace_data(id)? else {
            return Ok(None);
        };
        let row = data
            .get("row")
            .filter(|value| value.is_object())
            .ok_or_else(|| {
                CrmError::Unavailable("missing lead row in CRM response".into())
            })?;
        Ok(Some(row.clone()))
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, CrmError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(self.checked(reply)?)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn activity_purchase(
        &self,
        lead_id: &str,
        activity_id: Option<&str>,
    ) -> Result<Option<PurchaseContext>, CrmError> {
        let suffix = format!("/activities?leadId={}", escape(lead_id));
        let Some(reply) = self.get_opt(&suffix, &["CRM_LEAD_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let lead = data
            .get("lead")
            .filter(|value| value.is_object())
            .ok_or_else(|| {
                CrmError::Unavailable("malformed activity workspace in CRM response".into())
            })?;
        if text_of(lead, &["id"]) != lead_id {
            return Err(CrmError::Unavailable(
                "malformed activity workspace in CRM response".into(),
            ));
        }
        if let Some(wanted) = activity_id {
            let mut matching = items_of(&data)?
                .iter()
                .filter(|row| row.get("id").and_then(Value::as_str) == Some(wanted));
            if matching.next().is_none() {
                return Err(CrmError::Unavailable(
                    "missing activity in CRM activity response".into(),
                ));
            }
            if matching.next().is_some() {
                return Err(CrmError::Unavailable(
                    "duplicate activity in CRM activity response".into(),
                ));
            }
        }
        Ok(Some(purchase_context_of(&data)?))
    }

    fn activity_row<'v>(
        &self,
        data: &'v Value,
        lead_id: &str,
        id: &str,
        duplicate: &str,
    ) -> Result<Option<&'v Value>, CrmError> {
        let lead = data
            .get("lead")
            .filter(|value| value.is_object())
            .ok_or_else(|| {
                CrmError::Unavailable("malformed activity workspace in CRM response".into())
            })?;
        if text_of(lead, &["id"]) != lead_id {
            return Err(CrmError::Unavailable(
                "malformed activity workspace in CRM response".into(),
            ));
        }
        let mut matching = items_of(data)?
            .iter()
            .filter(|row| row.get("id").and_then(Value::as_str) == Some(id));
        let Some(row) = matching.next() else {
            return Ok(None);
        };
        if matching.next().is_some() {
            return Err(CrmError::Unavailable(duplicate.into()));
        }
        if text_of(row, &["lead_id", "leadId"]) != lead_id {
            return Err(CrmError::Unavailable(
                "mismatched activity lead in CRM response".into(),
            ));
        }
        Ok(Some(row))
    }

    fn collaboration_lead(&self, id: &str) -> Result<Option<String>, CrmError> {
        let suffix = format!("/collaboration-lead?id={}", escape(id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        if data.is_null() {
            return Ok(None);
        }
        if !exact_keys(&data, &["lead_id"]) {
            return Err(CrmError::Unavailable(
                "missing lead_id in CRM collaboration response".into(),
            ));
        }
        let lead_id = text_of(&data, &["lead_id"]);
        if lead_id.is_empty() {
            return Err(CrmError::Unavailable(
                "missing lead_id in CRM collaboration response".into(),
            ));
        }
        Ok(Some(lead_id))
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
    fn into_error(self) -> CrmError {
        match self {
            FetchError::Transport(message) => CrmError::Unavailable(message),
            FetchError::Invalid(message) => CrmError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 => CrmError::Unauthorized,
                403 => CrmError::Denied(message),
                404 => CrmError::NotFound,
                409 => CrmError::Conflict(message),
                400 | 422 => CrmError::Invalid(message),
                _ => CrmError::Unavailable(message),
            },
        }
    }
}

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn opt_text(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn int_of(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|key| {
        row.get(*key).and_then(Value::as_i64).or_else(|| {
            row.get(*key)
                .and_then(Value::as_str)
                .and_then(|value| value.trim().parse::<i64>().ok())
        })
    })
}

fn marketing_candidate_of(row: &Value) -> Result<MarketingCandidate, CrmError> {
    let bad = || CrmError::Unavailable("malformed marketing candidate in response".into());
    let id = text_of(row, &["id"]);
    let status = text_of(row, &["status"]);
    let version = int_of(row, &["version"]).ok_or_else(bad)?;
    if id.is_empty() || id.chars().count() > 200 || version < 1 {
        return Err(bad());
    }
    if !matches!(status.as_str(), "pending" | "handed_off" | "rejected") {
        return Err(bad());
    }
    Ok(MarketingCandidate {
        id,
        company_id: text_of(row, &["company_id", "companyId"]),
        branch_id: text_of(row, &["branch_id", "branchId"]),
        department_id: opt_text(row, &["department_id", "departmentId"]),
        form_id: text_of(row, &["form_id", "formId"]),
        form_version: int_of(row, &["form_version", "formVersion"]).unwrap_or(0),
        form_name: text_of(row, &["form_name", "formName"]),
        contact_name: text_of(row, &["contact_name", "contactName"]),
        contact_detail: text_of(row, &["contact_detail", "contactDetail"]),
        consent_evidence: text_of(row, &["consent_evidence", "consentEvidence"]),
        attribution_json: text_of(row, &["attribution_json", "attributionJson"]),
        brief: text_of(row, &["brief"]),
        status,
        crm_lead_id: opt_text(row, &["crm_lead_id", "crmLeadId"]),
        created_by: text_of(row, &["created_by", "createdBy"]),
        reviewed_by: opt_text(row, &["reviewed_by", "reviewedBy"]),
        version,
        created_at: int_of(row, &["created_at", "createdAt"]).unwrap_or(0),
        updated_at: int_of(row, &["updated_at", "updatedAt"]).unwrap_or(0),
    })
}

fn marketing_candidate_event_of(row: &Value) -> Result<MarketingCandidateEvent, CrmError> {
    let bad = || CrmError::Unavailable("malformed marketing candidate history".into());
    let version = int_of(row, &["version"]).ok_or_else(bad)?;
    if version < 1 {
        return Err(bad());
    }
    Ok(MarketingCandidateEvent {
        id: text_of(row, &["id"]),
        candidate_id: text_of(row, &["candidate_id", "candidateId"]),
        version,
        event_type: text_of(row, &["event_type", "eventType"]),
        channel: text_of(row, &["channel"]),
        evidence: text_of(row, &["evidence"]),
        actor_id: text_of(row, &["actor_id", "actorId"]),
        created_at: int_of(row, &["created_at", "createdAt"]).unwrap_or(0),
    })
}

pub(crate) fn marketing_candidate_detail_of(root: &Value) -> Result<MarketingCandidateDetail, CrmError> {
    let bad = || CrmError::Unavailable("malformed marketing candidate detail".into());
    let data = root.get("data").filter(|value| value.is_object()).unwrap_or(root);
    let row = data.get("candidate").filter(|value| value.is_object()).ok_or_else(bad)?;
    let candidate = marketing_candidate_of(row)?;
    let mut history = Vec::new();
    if let Some(items) = data.get("history").and_then(Value::as_array) {
        if items.len() > 500 {
            return Err(bad());
        }
        for item in items {
            let event = marketing_candidate_event_of(item)?;
            if event.candidate_id != candidate.id {
                return Err(bad());
            }
            history.push(event);
        }
    }
    Ok(MarketingCandidateDetail {
        candidate,
        history,
        can_write: data.get("canWrite").and_then(Value::as_bool),
        can_handoff: data.get("canHandoff").and_then(Value::as_bool),
    })
}

fn marketing_candidate_receipt_of(root: &Value) -> Result<MarketingCandidateReceipt, CrmError> {
    let bad = || CrmError::Unavailable("malformed marketing candidate receipt".into());
    let row = root.get("data").filter(|value| value.is_object()).unwrap_or(root);
    let id = text_of(row, &["id"]);
    let version = int_of(row, &["version"]).ok_or_else(bad)?;
    if id.is_empty() || version < 1 {
        return Err(bad());
    }
    Ok(MarketingCandidateReceipt {
        id,
        status: text_of(row, &["status"]),
        version,
        crm_lead_id: opt_text(row, &["crmLeadId", "crm_lead_id"]),
    })
}

fn valid_candidate_intent(intent: &str) -> bool {
    (8..=64).contains(&intent.len())
        && intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
}

fn valid_candidate_reason(reason: &str) -> bool {
    (3..=3000).contains(&reason.chars().count()) && !reason.contains('\0')
}

fn validate_candidate_engagement(engagement: &CandidateEngagement) -> Result<(), CrmError> {
    if !valid_candidate_intent(&engagement.intent) {
        return Err(CrmError::Invalid("Use a valid qualification intent.".into()));
    }
    if engagement.expected_version < 1 {
        return Err(CrmError::Invalid("Use a positive expected version.".into()));
    }
    let event_type = engagement.event_type.trim();
    if !(2..=80).contains(&event_type.chars().count()) || event_type.contains('\0') {
        return Err(CrmError::Invalid("Use a valid event type.".into()));
    }
    let channel = engagement.channel.trim();
    if !(2..=80).contains(&channel.chars().count()) || channel.contains('\0') {
        return Err(CrmError::Invalid("Use a valid channel.".into()));
    }
    if !valid_candidate_reason(engagement.reason.trim()) {
        return Err(CrmError::Invalid("Use a bounded qualification evidence.".into()));
    }
    Ok(())
}

fn validate_candidate_handoff(handoff: &CandidateHandoff) -> Result<(), CrmError> {
    if !valid_candidate_intent(&handoff.intent) {
        return Err(CrmError::Invalid("Use a valid handoff intent.".into()));
    }
    if handoff.expected_version < 1 {
        return Err(CrmError::Invalid("Use a positive expected version.".into()));
    }
    if !valid_candidate_reason(handoff.reason.trim()) {
        return Err(CrmError::Invalid("Use a bounded handoff evidence.".into()));
    }
    if let Some(due_date) = &handoff.due_date
        && !due_date.trim().is_empty()
        && !valid_activity_date(due_date.trim())
    {
        return Err(CrmError::Invalid("Use a valid follow-up date.".into()));
    }
    Ok(())
}

pub fn candidate_engagement_key(candidate_id: &str, engagement: &CandidateEngagement) -> String {
    let expected = engagement.expected_version.to_string();
    shared_command_key(
        "marketing-candidate-engagement",
        &[
            candidate_id,
            engagement.event_type.trim(),
            engagement.channel.trim(),
            &expected,
            engagement.reason.trim(),
            &engagement.intent,
        ],
    )
}

pub fn candidate_handoff_key(candidate_id: &str, handoff: &CandidateHandoff) -> String {
    let expected = handoff.expected_version.to_string();
    let due_date = handoff.due_date.as_deref().unwrap_or("").trim();
    shared_command_key(
        "marketing-candidate-handoff",
        &[
            candidate_id,
            &expected,
            handoff.reason.trim(),
            due_date,
            &handoff.intent,
        ],
    )
}

pub(crate) fn candidate_engagement_receipt_matches(
    receipt: &MarketingCandidateReceipt,
    candidate_id: &str,
    engagement: &CandidateEngagement,
) -> bool {
    receipt.id == candidate_id
        && receipt.status == "pending"
        && engagement.expected_version.checked_add(1) == Some(receipt.version)
        && receipt.crm_lead_id.is_none()
}

pub(crate) fn candidate_handoff_receipt_matches(
    receipt: &MarketingCandidateReceipt,
    candidate_id: &str,
    handoff: &CandidateHandoff,
) -> bool {
    receipt.id == candidate_id
        && receipt.status == "handed_off"
        && handoff.expected_version.checked_add(1) == Some(receipt.version)
        && receipt
            .crm_lead_id
            .as_deref()
            .is_some_and(|value| !value.is_empty() && value.chars().count() <= 200)
}

pub(crate) fn candidate_handoff_readback_matches(
    receipt: &MarketingCandidateReceipt,
    detail: &MarketingCandidateDetail,
) -> bool {
    detail.candidate.id == receipt.id
        && detail.candidate.version == receipt.version
        && detail.candidate.status == "handed_off"
        && detail.candidate.crm_lead_id.is_some()
        && detail.candidate.crm_lead_id == receipt.crm_lead_id
}

fn opportunity_of(row: &Value) -> Option<Opportunity> {
    let lead_id = row.get("id")?.as_str()?.to_owned();
    Some(Opportunity {
        lead_id,
        opportunity_id: opt_text(row, &["opportunity_id", "opportunityId"]),
        status: text_of(row, &["status", "state"]),
        stage: text_of(row, &["stage"]),
        lead_version: int_of(row, &["version", "leadVersion", "lead_version"]),
        opportunity_version: int_of(
            row,
            &["opportunity_version", "opportunityVersion"],
        ),
        quote_id: opt_text(row, &["quote_id", "quoteId"]),
        quote_version: int_of(row, &["quote_version", "quoteVersion"]),
        sales_id: opt_text(row, &["sales_id", "salesId"]),
        sales_version: int_of(row, &["sales_version", "salesVersion"]),
        reservation_id: opt_text(row, &["reservation_id", "reservationId"]),
        property_id: opt_text(row, &["property_id", "propertyId"]),
        expected_minor: minor_of(row),
        currency: text_of(row, &["currency"]),
        close_date: text_of(row, &["close_date", "closeDate"]),
        linked_sales: Vec::new(),
        quotes: Vec::new(),
        can_act: None,
        can_manage: None,
        account_customer_id: opt_text(row, &["account_customer_id", "accountCustomerId"]),
        customers: Vec::new(),
        company_currency: String::new(),
        owner_id: opt_text(row, &["owner_id", "ownerId"]),
        recipients: Vec::new(),
    })
}

fn linked_sales_of(data: &Value) -> Vec<LinkedSales> {
    data.get("sales")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let id = opt_text(row, &["id"])?;
                    let version = int_of(row, &["version"])?;
                    if version < 1 {
                        return None;
                    }
                    Some(LinkedSales {
                        id,
                        number: text_of(row, &["number"]),
                        version,
                        state: text_of(row, &["state"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn quotes_of(data: &Value) -> Vec<LinkedQuote> {
    data.get("quotes")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let id = opt_text(row, &["id"])?;
                    if !valid_create_id(&id) {
                        return None;
                    }
                    let version = int_of(row, &["version"])?;
                    if version < 1 {
                        return None;
                    }
                    Some(LinkedQuote {
                        id,
                        number: text_of(row, &["number"]),
                        version,
                        state: text_of(row, &["state"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn guest_candidates_of(data: &Value) -> Vec<LeadGuestCandidate> {
    data.get("guestCandidates")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let id = opt_text(row, &["id"])?;
                    let property_id = opt_text(row, &["property_id", "propertyId"])?;
                    if !valid_create_id(&id) || !valid_create_id(&property_id) {
                        return None;
                    }
                    Some(LeadGuestCandidate {
                        id,
                        name: text_of(row, &["name"]),
                        property_id,
                        property_name: text_of(row, &["property_name", "propertyName"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn recipients_of(data: &Value) -> Vec<ActivityRecipient> {
    data.get("recipients")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let id = opt_text(row, &["id"])?;
                    Some(ActivityRecipient {
                        id,
                        name: text_of(row, &["name"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn customers_of(data: &Value) -> Vec<QualifyCustomer> {
    data.get("customers")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let id = opt_text(row, &["id"])?;
                    Some(QualifyCustomer {
                        id,
                        name: text_of(row, &["name"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn identity_account_of(row: &Value) -> Option<IdentityAccount> {
    Some(IdentityAccount {
        id: opt_text(row, &["id"])?,
        kind: text_of(row, &["kind"]),
        name: text_of(row, &["name"]),
        finance_party_id: opt_text(row, &["finance_party_id", "financePartyId"]),
        review_evidence: opt_text(row, &["review_evidence", "reviewEvidence"]),
        version: int_of(row, &["version"]),
        finance_customer_name: opt_text(
            row,
            &["finance_customer_name", "financeCustomerName"],
        ),
    })
}

fn identity_contact_of(row: &Value) -> Option<IdentityContact> {
    Some(IdentityContact {
        id: opt_text(row, &["id"])?,
        account_id: text_of(row, &["account_id", "accountId"]),
        name: text_of(row, &["name"]),
        detail: opt_text(row, &["detail"]),
        version: int_of(row, &["version"]),
    })
}

fn identity_guest_link_of(row: &Value) -> Option<IdentityGuestLink> {
    Some(IdentityGuestLink {
        id: opt_text(row, &["id"])?,
        contact_id: text_of(row, &["contact_id", "contactId"]),
        guest_id: text_of(row, &["guest_id", "guestId"]),
        property_id: text_of(row, &["property_id", "propertyId"]),
        sharing_state: text_of(row, &["sharing_state", "sharingState", "state"]),
        sharing_evidence: opt_text(row, &["sharing_evidence", "sharingEvidence"]),
        version: int_of(row, &["version"]),
        property_name: opt_text(row, &["property_name", "propertyName"]),
    })
}

fn identities_of(data: &Value) -> Result<Identities, CrmError> {
    let accounts = data
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(|| CrmError::Unavailable("missing accounts in CRM response".into()))?;
    let contacts = data
        .get("contacts")
        .and_then(Value::as_array)
        .ok_or_else(|| CrmError::Unavailable("missing contacts in CRM response".into()))?;
    let customers = data
        .get("customers")
        .and_then(Value::as_array)
        .ok_or_else(|| CrmError::Unavailable("missing customers in CRM response".into()))?;
    let guest_links = data
        .get("guestLinks")
        .or_else(|| data.get("guest_links"))
        .and_then(Value::as_array)
        .ok_or_else(|| {
            CrmError::Unavailable("missing guest links in CRM response".into())
        })?;
    Ok(Identities {
        accounts: accounts.iter().filter_map(identity_account_of).collect(),
        contacts: contacts.iter().filter_map(identity_contact_of).collect(),
        customers: customers
            .iter()
            .filter_map(|row| {
                Some(QualifyCustomer {
                    id: opt_text(row, &["id"])?,
                    name: text_of(row, &["name"]),
                })
            })
            .collect(),
        guest_links: guest_links
            .iter()
            .filter_map(identity_guest_link_of)
            .collect(),
        can_review: data.get("canReview").and_then(Value::as_bool),
        can_create: data.get("canCreate").and_then(Value::as_bool),
        can_guest_review: data.get("canGuestReview").and_then(Value::as_bool),
    })
}

fn exact_keys(row: &Value, keys: &[&str]) -> bool {
    row.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    })
}

fn report_text(row: &Value, key: &str, limit: usize, empty_ok: bool) -> Option<String> {
    let text = row.get(key)?.as_str()?;
    if text.chars().count() > limit
        || text.chars().any(char::is_control)
        || (!empty_ok && text.is_empty())
    {
        return None;
    }
    Some(text.to_owned())
}

fn report_access_of(row: &Value) -> Option<ReportAccess> {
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
    Some(ReportAccess {
        crm: row.get("crm")?.as_bool()?,
        marketing: row.get("marketing")?.as_bool()?,
        hotel: row.get("hotel")?.as_bool()?,
        sales_revenue: row.get("salesRevenue")?.as_bool()?,
        hotel_revenue: row.get("hotelRevenue")?.as_bool()?,
        costs: row.get("costs")?.as_bool()?,
        revision: report_text(row, "revision", 512, true)?,
    })
}

fn report_ids_of(row: &Value, key: &str, cap: usize) -> Option<Vec<String>> {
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

fn report_value_of(row: &Value) -> Option<ReportValue> {
    match row.get("value")? {
        Value::Null => Some(ReportValue::None),
        Value::Number(number) => number
            .as_i64()
            .map(ReportValue::Int)
            .or_else(|| {
                number
                    .as_f64()
                    .filter(|value| value.is_finite())
                    .map(ReportValue::Float)
            }),
        _ => None,
    }
}

fn report_metric_of(row: &Value, from: &str, to: &str) -> Option<ReportMetric> {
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
    ) || report_text(row, "from", 10, false).as_deref() != Some(from)
        || report_text(row, "to", 10, false).as_deref() != Some(to)
        || report_text(row, "timezone", 32, false).as_deref() != Some("Asia/Bangkok")
    {
        return None;
    }
    Some(ReportMetric {
        id: report_text(row, "id", 200, false)?,
        label: report_text(row, "label", 512, false)?,
        value: report_value_of(row)?,
        unit: report_text(row, "unit", 64, false)?,
        formula: report_text(row, "formula", 2000, false)?,
        source: report_text(row, "source", 512, false)?,
        drilldown: report_ids_of(row, "drilldown", 10_000)?,
    })
}

fn report_definition_of(row: &Value, from: &str, to: &str) -> Option<ReportDefinition> {
    if !exact_keys(
        row,
        &["id", "unit", "formula", "source", "from", "to", "timezone"],
    ) || report_text(row, "from", 10, false).as_deref() != Some(from)
        || report_text(row, "to", 10, false).as_deref() != Some(to)
        || report_text(row, "timezone", 32, false).as_deref() != Some("Asia/Bangkok")
    {
        return None;
    }
    Some(ReportDefinition {
        id: report_text(row, "id", 200, false)?,
        unit: report_text(row, "unit", 64, false)?,
        formula: report_text(row, "formula", 2000, false)?,
        source: report_text(row, "source", 512, false)?,
    })
}

fn report_break_of(row: &Value, name_key: &str) -> Option<ReportBreak> {
    if !exact_keys(row, &[name_key, "count", "leadIds"]) {
        return None;
    }
    let count = row.get("count")?.as_i64()?;
    if count < 0 {
        return None;
    }
    Some(ReportBreak {
        name: report_text(row, name_key, 512, false)?,
        count,
        lead_ids: report_ids_of(row, "leadIds", 10_000)?,
    })
}

fn report_outcome_of(row: &Value) -> Option<ReportOutcome> {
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
    Some(ReportOutcome {
        lead_id: report_text(row, "leadId", 200, false)?,
        source: report_text(row, "source", 200, true)?,
        source_id: report_text(row, "sourceId", 200, true)?,
        state: report_text(row, "currentSourceState", 512, true)?,
        available: row.get("sourceAvailable")?.as_bool()?,
    })
}

fn report_option_of(row: &Value) -> Option<ReportOption> {
    if !exact_keys(row, &["id", "name"]) {
        return None;
    }
    Some(ReportOption {
        id: report_text(row, "id", 200, false)?,
        name: report_text(row, "name", 512, true)?,
    })
}

fn report_options_of(row: &Value, key: &str) -> Option<Vec<ReportOption>> {
    let rows = row.get(key)?.as_array()?;
    if rows.len() > 5000 {
        return None;
    }
    let mut out = Vec::with_capacity(rows.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for item in rows {
        let option = report_option_of(item)?;
        if !seen.insert(option.id.clone()) {
            return None;
        }
        out.push(option);
    }
    Some(out)
}

fn report_date(value: &Option<String>) -> Result<Option<String>, CrmError> {
    match value {
        None => Ok(None),
        Some(text) => {
            let held = text.trim();
            if held.is_empty() {
                Ok(None)
            } else if valid_activity_date(held) {
                Ok(Some(held.to_owned()))
            } else {
                Err(CrmError::Invalid(
                    "Review the report filters and use valid ISO dates.".into(),
                ))
            }
        }
    }
}

fn report_filter_id(value: &Option<String>) -> Result<Option<String>, CrmError> {
    match value {
        None => Ok(None),
        Some(text) => {
            let held = text.trim();
            if held.is_empty() {
                Ok(None)
            } else if held.chars().count() > 200 || held.chars().any(char::is_control) {
                Err(CrmError::Invalid(
                    "Review the report filters and use valid ISO dates.".into(),
                ))
            } else {
                Ok(Some(held.to_owned()))
            }
        }
    }
}

fn report_normalized(filters: &ReportFilters) -> Result<ReportFilters, CrmError> {
    let wanted = ReportFilters {
        from: report_date(&filters.from)?,
        to: report_date(&filters.to)?,
        branch_id: report_filter_id(&filters.branch_id)?,
        property_id: report_filter_id(&filters.property_id)?,
        campaign_id: report_filter_id(&filters.campaign_id)?,
        owner_id: report_filter_id(&filters.owner_id)?,
    };
    if let (Some(from), Some(to)) = (&wanted.from, &wanted.to) {
        if from > to {
            return Err(CrmError::Invalid(
                "The start date must not follow the end date.".into(),
            ));
        }
    }
    Ok(wanted)
}

fn report_query_of(wanted: &ReportFilters) -> Result<String, CrmError> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(value) = &wanted.from {
        parts.push(format!("from={}", escape(value)));
    }
    if let Some(value) = &wanted.to {
        parts.push(format!("to={}", escape(value)));
    }
    if let Some(value) = &wanted.branch_id {
        parts.push(format!("branchId={}", escape(value)));
    }
    if let Some(value) = &wanted.property_id {
        parts.push(format!("propertyId={}", escape(value)));
    }
    if let Some(value) = &wanted.campaign_id {
        parts.push(format!("campaignId={}", escape(value)));
    }
    if let Some(value) = &wanted.owner_id {
        parts.push(format!("ownerId={}", escape(value)));
    }
    let query = parts.join("&");
    if query.chars().count() > 4096 {
        return Err(CrmError::Invalid(
            "Review the report filters and use valid ISO dates.".into(),
        ));
    }
    Ok(query)
}

fn report_suffix_of(wanted: &ReportFilters) -> Result<String, CrmError> {
    let query = report_query_of(wanted)?;
    if query.is_empty() {
        Ok("/reports/sales-crm".to_owned())
    } else {
        Ok(format!("/reports/sales-crm?{query}"))
    }
}

fn marketing_report_suffix_of(wanted: &ReportFilters) -> Result<String, CrmError> {
    let query = report_query_of(wanted)?;
    if query.is_empty() {
        Ok("/reports/crm-marketing?kind=marketing".to_owned())
    } else if query.chars().count() + "kind=marketing&".len() > 4096 {
        Err(CrmError::Invalid(
            "Review the report filters and use valid ISO dates.".into(),
        ))
    } else {
        Ok(format!("/reports/crm-marketing?kind=marketing&{query}"))
    }
}

fn report_echo_of(
    data: &Value,
    wanted: &ReportFilters,
) -> Option<(
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
)> {
    let filters = data.get("filters")?;
    let filter_object = filters.as_object()?;
    if filter_object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "from" | "to" | "branchId" | "propertyId" | "campaignId" | "ownerId"
        )
    }) || !filter_object.contains_key("from")
        || !filter_object.contains_key("to")
    {
        return None;
    }
    let from = report_text(filters, "from", 10, false)?;
    let to = report_text(filters, "to", 10, false)?;
    if !valid_activity_date(&from) || !valid_activity_date(&to) || from > to {
        return None;
    }
    if let Some(want) = &wanted.from {
        if *want != from {
            return None;
        }
    }
    if let Some(want) = &wanted.to {
        if *want != to {
            return None;
        }
    }
    let echo_id = |key: &str| -> Option<Option<String>> {
        if !filter_object.contains_key(key) {
            return Some(None);
        }
        report_text(filters, key, 200, false).map(Some)
    };
    let branch_id = echo_id("branchId")?;
    let property_id = echo_id("propertyId")?;
    let campaign_id = echo_id("campaignId")?;
    let owner_id = echo_id("ownerId")?;
    if branch_id != wanted.branch_id
        || property_id != wanted.property_id
        || campaign_id != wanted.campaign_id
        || owner_id != wanted.owner_id
    {
        return None;
    }
    Some((from, to, branch_id, property_id, campaign_id, owner_id))
}

fn report_view_of(root: &Value, wanted: &ReportFilters) -> Result<ReportView, CrmError> {
    let bad = || CrmError::Unavailable("malformed CRM report".into());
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
    let (from, to, branch_id, property_id, campaign_id, owner_id) =
        report_echo_of(data, wanted).ok_or_else(bad)?;
    let access = report_access_of(data.get("access").ok_or_else(bad)?).ok_or_else(bad)?;
    let metric_rows = data
        .get("metrics")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut metrics = Vec::with_capacity(metric_rows.len());
    let mut metric_ids: BTreeSet<String> = BTreeSet::new();
    for row in metric_rows {
        let metric = report_metric_of(row, &from, &to).ok_or_else(bad)?;
        if !metric_ids.insert(metric.id.clone()) {
            return Err(bad());
        }
        metrics.push(metric);
    }
    let definition_rows = data
        .get("definitions")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut definitions = Vec::with_capacity(definition_rows.len());
    let mut definition_ids: BTreeSet<String> = BTreeSet::new();
    for row in definition_rows {
        let definition = report_definition_of(row, &from, &to).ok_or_else(bad)?;
        if !definition_ids.insert(definition.id.clone()) {
            return Err(bad());
        }
        definitions.push(definition);
    }
    let break_rows = |key: &str, name_key: &str| -> Result<Vec<ReportBreak>, CrmError> {
        let rows = data
            .get(key)
            .and_then(Value::as_array)
            .filter(|rows| rows.len() <= 1000)
            .ok_or_else(bad)?;
        let mut out = Vec::with_capacity(rows.len());
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for row in rows {
            let item = report_break_of(row, name_key).ok_or_else(bad)?;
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
        outcomes.push(report_outcome_of(row).ok_or_else(bad)?);
    }
    let options = root.get("options").ok_or_else(bad)?;
    if !exact_keys(
        options,
        &["branches", "properties", "campaigns", "owners", "access"],
    ) {
        return Err(bad());
    }
    let options_access =
        report_access_of(options.get("access").ok_or_else(bad)?).ok_or_else(bad)?;
    if options_access != access {
        return Err(bad());
    }
    Ok(ReportView {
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
        branches: report_options_of(options, "branches").ok_or_else(bad)?,
        properties: report_options_of(options, "properties").ok_or_else(bad)?,
        campaigns: report_options_of(options, "campaigns").ok_or_else(bad)?,
        owners: report_options_of(options, "owners").ok_or_else(bad)?,
    })
}

fn marketing_ids_of(value: &Value) -> Option<Vec<String>> {
    let rows = value.as_array()?;
    if rows.len() > 10_000 {
        return None;
    }
    let mut out = Vec::with_capacity(rows.len());
    for item in rows {
        let text = item.as_str()?;
        if !valid_case_event_id(text) {
            return None;
        }
        out.push(text.to_owned());
    }
    Some(out)
}

fn marketing_touch_of(row: &Value) -> Option<MarketingTouch> {
    if !exact_keys(
        row,
        &[
            "campaignId",
            "source",
            "leads",
            "wins",
            "costMinor",
            "recognizedMinor",
            "roi",
            "roiReason",
            "candidateIds",
            "leadIds",
        ],
    ) {
        return None;
    }
    let campaign_id = if row.get("campaignId")?.is_null() {
        None
    } else {
        Some(report_text(row, "campaignId", 200, false)?)
    };
    let cost_minor = if row.get("costMinor")?.is_null() {
        None
    } else {
        Some(row.get("costMinor")?.as_i64()?)
    };
    let roi = if row.get("roi")?.is_null() {
        None
    } else {
        Some(row.get("roi")?.as_f64().filter(|value| value.is_finite())?)
    };
    let roi_reason = if row.get("roiReason")?.is_null() {
        None
    } else {
        Some(report_text(row, "roiReason", 512, false)?)
    };
    let leads = row.get("leads")?.as_i64().filter(|value| *value >= 0)?;
    let wins = row.get("wins")?.as_i64().filter(|value| *value >= 0)?;
    if wins > leads
        || (campaign_id.is_none() && cost_minor.is_some())
        || (campaign_id.is_some() && cost_minor.is_some_and(|value| value > 0)) != roi.is_some()
        || roi.is_some() == roi_reason.is_some()
    {
        return None;
    }
    Some(MarketingTouch {
        campaign_id,
        source: report_text(row, "source", 512, true)?,
        leads,
        wins,
        cost_minor,
        recognized_minor: row.get("recognizedMinor")?.as_i64()?,
        roi,
        roi_reason,
        candidate_ids: report_ids_of(row, "candidateIds", 10_000)?,
        lead_ids: report_ids_of(row, "leadIds", 10_000)?,
    })
}

fn provider_readiness_view_of(root: &Value) -> Result<ProviderReadinessView, CrmError> {
    let bad = || CrmError::Unavailable("malformed CRM provider readiness".into());
    let rows = root
        .get("data")
        .and_then(|data| data.get("providerReadiness"))
        .or_else(|| root.get("providerReadiness"))
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    let mut items = Vec::new();
    for row in rows {
        let text = |key: &str| {
            row.get(key)
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                .map(str::to_owned)
                .ok_or_else(bad)
        };
        let ready = row.get("ready").and_then(Value::as_bool).ok_or_else(bad)?;
        let blockers = row
            .get("blockers")
            .and_then(Value::as_array)
            .ok_or_else(bad)?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .filter(|text| !text.is_empty() && text.chars().count() <= 100)
                    .map(str::to_owned)
                    .ok_or_else(bad)
            })
            .collect::<Result<Vec<_>, _>>()?;
        if ready != blockers.is_empty() {
            return Err(bad());
        }
        items.push(ProviderReadiness {
            id: text("id")?,
            name: text("name")?,
            status: text("status")?,
            version: row.get("version").and_then(Value::as_i64).ok_or_else(bad)?,
            ready,
            blockers,
        });
    }
    Ok(ProviderReadinessView { items })
}

fn marketing_report_view_of(
    root: &Value,
    wanted: &ReportFilters,
) -> Result<MarketingReportView, CrmError> {
    let bad = || CrmError::Unavailable("malformed CRM marketing report".into());
    if !exact_keys(
        root,
        &[
            "filters",
            "metrics",
            "definitions",
            "firstTouch",
            "lastTouch",
            "unattributed",
            "unattributedCandidateIds",
        ],
    ) {
        return Err(bad());
    }
    let (from, to, branch_id, property_id, campaign_id, owner_id) =
        report_echo_of(root, wanted).ok_or_else(bad)?;
    let metric_rows = root
        .get("metrics")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut metrics = Vec::with_capacity(metric_rows.len());
    let mut metric_ids: BTreeSet<String> = BTreeSet::new();
    for row in metric_rows {
        let metric = report_metric_of(row, &from, &to).ok_or_else(bad)?;
        if !metric_ids.insert(metric.id.clone()) {
            return Err(bad());
        }
        metrics.push(metric);
    }
    let definition_rows = root
        .get("definitions")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut definitions = Vec::with_capacity(definition_rows.len());
    let mut definition_ids: BTreeSet<String> = BTreeSet::new();
    for row in definition_rows {
        let definition = report_definition_of(row, &from, &to).ok_or_else(bad)?;
        if !definition_ids.insert(definition.id.clone()) {
            return Err(bad());
        }
        definitions.push(definition);
    }
    let touch_rows = |key: &str| -> Result<Vec<MarketingTouch>, CrmError> {
        let rows = root
            .get(key)
            .and_then(Value::as_array)
            .filter(|rows| rows.len() <= 1000)
            .ok_or_else(bad)?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            out.push(marketing_touch_of(row).ok_or_else(bad)?);
        }
        Ok(out)
    };
    let first_touch = touch_rows("firstTouch")?;
    let last_touch = touch_rows("lastTouch")?;
    let unattributed = match root.get("unattributed").ok_or_else(bad)? {
        Value::Null => None,
        value => Some(
            value
                .as_i64()
                .filter(|count| *count >= 0)
                .ok_or_else(bad)?,
        ),
    };
    let unattributed_candidate_ids = marketing_ids_of(
        root.get("unattributedCandidateIds").ok_or_else(bad)?,
    )
    .ok_or_else(bad)?;
    Ok(MarketingReportView {
        from,
        to,
        branch_id,
        property_id,
        campaign_id,
        owner_id,
        metrics,
        definitions,
        first_touch,
        last_touch,
        unattributed,
        unattributed_candidate_ids,
    })
}

pub const LEAD_SEARCH_LIMIT: usize = 200;

const LEAD_CURSOR_LIMIT: usize = 4_096;

const LEAD_PAGE_LIMIT: usize = 30;

pub fn valid_lead_stage_filter(stage: &str) -> bool {
    matches!(
        stage,
        "open"
            | "qualified"
            | "disqualified"
            | "discovery"
            | "proposal"
            | "negotiation"
            | "won"
            | "lost"
    )
}

fn validate_lead_list(
    search: &str,
    stage: Option<&str>,
    cursor: Option<&str>,
) -> Result<(), CrmError> {
    if search.chars().count() > LEAD_SEARCH_LIMIT || search.chars().any(char::is_control) {
        return Err(CrmError::Invalid(
            "Use at most 200 characters to search leads.".into(),
        ));
    }
    if let Some(stage) = stage {
        if !stage.is_empty() && !valid_lead_stage_filter(stage) {
            return Err(CrmError::Invalid(
                "Choose an available CRM pipeline stage.".into(),
            ));
        }
    }
    if let Some(cursor) = cursor {
        if cursor.is_empty() || cursor.chars().count() > LEAD_CURSOR_LIMIT {
            return Err(CrmError::Invalid(
                "The list page reference is not valid.".into(),
            ));
        }
    }
    Ok(())
}

pub fn valid_expected_value(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || value.chars().count() > 15 {
        return false;
    }
    let mut seen_dot = false;
    let mut int_digits = 0usize;
    let mut frac_digits = 0usize;
    for &byte in bytes {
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

pub fn qualify_key(lead_id: &str, qualify: &LeadQualify) -> String {
    let expected = qualify.expected_version.to_string();
    shared_command_key(
        "crm-lead-qualify",
        &[
            lead_id,
            qualify.customer_id.trim(),
            qualify.expected_value.trim(),
            qualify.close_date.trim(),
            &expected,
            qualify.reason.trim(),
            &qualify.intent,
        ],
    )
}

fn validate_qualify(qualify: &LeadQualify) -> Result<(), CrmError> {
    if !(8..=64).contains(&qualify.intent.len())
        || !qualify
            .intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
    {
        return Err(CrmError::Invalid("Use a valid qualification intent.".into()));
    }
    if qualify.expected_version < 1 {
        return Err(CrmError::Invalid("Use a positive expected version.".into()));
    }
    let customer = qualify.customer_id.trim();
    if customer.is_empty()
        || customer.chars().count() > 200
        || customer.chars().any(char::is_control)
    {
        return Err(CrmError::Invalid("Use a valid customer.".into()));
    }
    if !valid_expected_value(qualify.expected_value.trim()) {
        return Err(CrmError::Invalid("Use a valid expected value.".into()));
    }
    if !valid_activity_date(qualify.close_date.trim()) {
        return Err(CrmError::Invalid("Use a valid close date.".into()));
    }
    let reason_len = qualify.reason.trim().encode_utf16().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(CrmError::Invalid("Use a bounded reason.".into()));
    }
    Ok(())
}

fn qualify_receipt_of(root: &Value) -> Result<LeadQualifyReceipt, CrmError> {
    let row = root
        .get("data")
        .filter(|value| value.is_object())
        .unwrap_or(root);
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CrmError::Unavailable("missing lead id in CRM response".into()))?;
    let version = int_of(row, &["version"]).ok_or_else(|| {
        CrmError::Unavailable("missing lead version in CRM response".into())
    })?;
    let opportunity_id = opt_text(row, &["opportunityId", "opportunity_id"]).ok_or_else(|| {
        CrmError::Unavailable("missing opportunity id in CRM response".into())
    })?;
    Ok(LeadQualifyReceipt {
        id,
        version,
        opportunity_id,
    })
}

pub(crate) fn qualify_receipt_matches(
    receipt: &LeadQualifyReceipt,
    lead_id: &str,
    qualify: &LeadQualify,
) -> bool {
    receipt.id == lead_id
        && qualify.expected_version.checked_add(1) == Some(receipt.version)
        && receipt.opportunity_id == format!("opportunity-{}", qualify_key(lead_id, qualify))
}

pub(crate) fn qualify_readback_matches(
    receipt: &LeadQualifyReceipt,
    lead_id: &str,
    current: &Opportunity,
) -> bool {
    current.lead_id == lead_id
        && current.opportunity_id.as_deref() == Some(receipt.opportunity_id.as_str())
        && current.lead_version == Some(receipt.version)
}

fn expected_minor_of(value: &str) -> Option<i64> {
    if !valid_expected_value(value) {
        return None;
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (value, ""),
    };
    let whole: i64 = whole.parse().ok()?;
    let fraction: i64 = if fraction.is_empty() {
        0
    } else if fraction.len() == 1 {
        fraction.parse::<i64>().ok()? * 10
    } else {
        fraction.parse().ok()?
    };
    whole.checked_mul(100)?.checked_add(fraction)
}

pub(crate) fn qualify_creation_readback_matches(
    receipt: &LeadQualifyReceipt,
    lead_id: &str,
    qualify: &LeadQualify,
    current: &Opportunity,
) -> bool {
    qualify_readback_matches(receipt, lead_id, current)
        && current.status == "qualified"
        && current.stage == "discovery"
        && current.opportunity_version == Some(1)
        && current.account_customer_id.as_deref() == Some(qualify.customer_id.trim())
        && current.expected_minor == expected_minor_of(qualify.expected_value.trim())
        && current.close_date == qualify.close_date.trim()
        && current.quote_id.is_none()
        && current.quote_version.is_none()
        && current.sales_id.is_none()
        && current.sales_version.is_none()
        && current.reservation_id.is_none()
        && current.property_id.is_none()
}

pub fn reassign_key(lead_id: &str, reassign: &LeadReassign) -> String {
    let expected = reassign.expected_version.to_string();
    shared_command_key(
        "crm-lead-reassign",
        &[
            lead_id,
            reassign.owner_id.trim(),
            reassign.due_date.trim(),
            &expected,
            reassign.reason.trim(),
            &reassign.intent,
        ],
    )
}

fn validate_reassign(reassign: &LeadReassign) -> Result<(), CrmError> {
    if !(8..=64).contains(&reassign.intent.len())
        || !reassign
            .intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
    {
        return Err(CrmError::Invalid(
            "Use a valid reassignment intent.".into(),
        ));
    }
    if reassign.expected_version < 1 {
        return Err(CrmError::Invalid("Use a positive expected version.".into()));
    }
    if !valid_create_id(&reassign.owner_id) {
        return Err(CrmError::Invalid("Use a valid owner.".into()));
    }
    if !valid_activity_date(reassign.due_date.trim()) {
        return Err(CrmError::Invalid("Use a valid due date.".into()));
    }
    let reason_len = reassign.reason.trim().encode_utf16().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(CrmError::Invalid("Use a bounded reason.".into()));
    }
    Ok(())
}

fn reassign_receipt_of(root: &Value) -> Result<LeadReassignReceipt, CrmError> {
    let row = root
        .get("data")
        .filter(|value| value.is_object())
        .unwrap_or(root);
    if row
        .get("opportunityId")
        .is_some_and(|value| !value.is_null())
    {
        return Err(CrmError::Unavailable(
            "mismatched lead reassign receipt in CRM response".into(),
        ));
    }
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CrmError::Unavailable("missing lead id in CRM response".into()))?;
    let version = int_of(row, &["version"]).ok_or_else(|| {
        CrmError::Unavailable("missing lead version in CRM response".into())
    })?;
    Ok(LeadReassignReceipt { id, version })
}

pub(crate) fn reassign_receipt_matches(
    receipt: &LeadReassignReceipt,
    lead_id: &str,
    reassign: &LeadReassign,
) -> bool {
    receipt.id == lead_id
        && reassign.expected_version.checked_add(1) == Some(receipt.version)
}

pub fn lead_state_key(lead_id: &str, change: &LeadStateChange) -> String {
    let expected = change.expected_version.to_string();
    shared_command_key(
        "crm-lead-state",
        &[
            lead_id,
            change.action.trim(),
            &expected,
            change.reason.trim(),
            &change.intent,
        ],
    )
}

fn validate_lead_state(change: &LeadStateChange) -> Result<(), CrmError> {
    if !(8..=64).contains(&change.intent.len())
        || !change
            .intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
    {
        return Err(CrmError::Invalid("Use a valid lead state intent.".into()));
    }
    if !matches!(change.action.trim(), "disqualify" | "reopen") {
        return Err(CrmError::Invalid("Choose a supported lead action.".into()));
    }
    if change.expected_version < 1 {
        return Err(CrmError::Invalid("Use a positive expected version.".into()));
    }
    let reason_len = change.reason.trim().encode_utf16().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(CrmError::Invalid("Use a bounded reason.".into()));
    }
    Ok(())
}

fn lead_state_receipt_of(root: &Value) -> Result<LeadStateReceipt, CrmError> {
    let row = root
        .get("data")
        .filter(|value| value.is_object())
        .unwrap_or(root);
    if row
        .get("opportunityId")
        .is_some_and(|value| !value.is_null())
    {
        return Err(CrmError::Unavailable(
            "mismatched lead state receipt in CRM response".into(),
        ));
    }
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CrmError::Unavailable("missing lead id in CRM response".into()))?;
    let version = int_of(row, &["version"]).ok_or_else(|| {
        CrmError::Unavailable("missing lead version in CRM response".into())
    })?;
    Ok(LeadStateReceipt { id, version })
}

pub(crate) fn lead_state_receipt_matches(
    receipt: &LeadStateReceipt,
    lead_id: &str,
    change: &LeadStateChange,
) -> bool {
    receipt.id == lead_id
        && change.expected_version.checked_add(1) == Some(receipt.version)
}

pub fn lead_create_key(create: &LeadCreate) -> String {
    shared_command_key(
        "crm-lead-create",
        &[
            create.branch_id.trim(),
            create.title.trim(),
            create.contact_name.trim(),
            create.contact_detail.trim(),
            create.source.trim(),
            create.source_evidence.as_deref().unwrap_or("").trim(),
            create.campaign_id.as_deref().unwrap_or("").trim(),
            create.account_id.as_deref().unwrap_or("").trim(),
            create.contact_id.as_deref().unwrap_or("").trim(),
            create.brief.trim(),
            create.due_date.trim(),
            &create.intent,
        ],
    )
}

fn text_len(value: &str) -> usize {
    value.trim().encode_utf16().count()
}

fn valid_create_id(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= 200
        && !trimmed.chars().any(char::is_control)
}

fn validate_lead_create(create: &LeadCreate) -> Result<(), CrmError> {
    if !(8..=64).contains(&create.intent.len())
        || !create
            .intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
    {
        return Err(CrmError::Invalid("Use a valid capture intent.".into()));
    }
    if !valid_create_id(&create.branch_id) {
        return Err(CrmError::Invalid("Use a valid branch.".into()));
    }
    if !(3..=160).contains(&text_len(&create.title)) {
        return Err(CrmError::Invalid("Use a bounded lead title.".into()));
    }
    if !(2..=160).contains(&text_len(&create.contact_name)) {
        return Err(CrmError::Invalid("Use a bounded contact name.".into()));
    }
    if !(3..=2_000).contains(&text_len(&create.contact_detail)) {
        return Err(CrmError::Invalid("Use a bounded contact detail.".into()));
    }
    if !(3..=2_000).contains(&text_len(&create.source)) {
        return Err(CrmError::Invalid("Use a bounded source.".into()));
    }
    if !(3..=2_000).contains(&text_len(&create.brief)) {
        return Err(CrmError::Invalid("Use a bounded brief.".into()));
    }
    if !valid_activity_date(create.due_date.trim()) {
        return Err(CrmError::Invalid("Use a valid due date.".into()));
    }
    if let Some(evidence) = &create.source_evidence {
        if !(3..=2_000).contains(&text_len(evidence)) {
            return Err(CrmError::Invalid("Use bounded source evidence.".into()));
        }
    }
    for value in [&create.campaign_id, &create.account_id, &create.contact_id]
        .into_iter()
        .flatten()
    {
        if !valid_create_id(value) {
            return Err(CrmError::Invalid("Use valid linked identifiers.".into()));
        }
    }
    if create.account_id.is_none() && create.contact_id.is_some() {
        return Err(CrmError::Invalid("Select the account for this contact.".into()));
    }
    Ok(())
}

fn lead_create_receipt_of(root: &Value) -> Result<LeadCreateReceipt, CrmError> {
    let row = root
        .get("data")
        .filter(|value| value.is_object())
        .unwrap_or(root);
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CrmError::Unavailable("missing lead id in CRM response".into()))?;
    let version = int_of(row, &["version"]).ok_or_else(|| {
        CrmError::Unavailable("missing lead version in CRM response".into())
    })?;
    Ok(LeadCreateReceipt { id, version })
}

pub(crate) fn lead_create_receipt_matches(
    receipt: &LeadCreateReceipt,
    create: &LeadCreate,
) -> bool {
    receipt.id == format!("lead-{}", lead_create_key(create)) && receipt.version == 1
}

pub fn marketing_asset_key(create: &MarketingAssetCreate) -> String {
    let version = create
        .content_version
        .map(|value| value.to_string())
        .unwrap_or_default();
    shared_command_key(
        "crm-marketing-asset-create",
        &[
            create.kind.trim(),
            create.name.trim(),
            create.headline.trim(),
            create.summary.trim(),
            create.reference.trim(),
            if create.consent_required { "true" } else { "false" },
            create.content_asset_id.as_deref().unwrap_or("").trim(),
            version.trim(),
            create
                .media_publication_id
                .as_deref()
                .unwrap_or("")
                .trim(),
            &create.intent,
        ],
    )
}

fn valid_marketing_ref(value: &Option<String>) -> bool {
    match value {
        None => true,
        Some(text) => (1..=180).contains(&text_len(text)),
    }
}

fn validate_marketing_asset_create(
    create: &MarketingAssetCreate,
) -> Result<(), CrmError> {
    if !(8..=64).contains(&create.intent.len())
        || !create
            .intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
    {
        return Err(CrmError::Invalid("Use a valid drafting intent.".into()));
    }
    let kind = create.kind.trim();
    if !matches!(kind, "form" | "content" | "domain" | "provider") {
        return Err(CrmError::Invalid("Choose a supported asset kind.".into()));
    }
    if !(2..=160).contains(&text_len(&create.name)) {
        return Err(CrmError::Invalid("Use a bounded asset name.".into()));
    }
    if kind == "form" {
        if !(2..=160).contains(&text_len(&create.headline)) {
            return Err(CrmError::Invalid("Use a bounded public headline.".into()));
        }
        if text_len(&create.summary) > 500 {
            return Err(CrmError::Invalid("Use bounded supporting text.".into()));
        }
        if !create.consent_required {
            return Err(
                CrmError::Invalid("Lead capture forms must require consent.".into()),
            );
        }
        if create.content_asset_id.is_some() != create.content_version.is_some() {
            return Err(CrmError::Invalid("Choose an exact content revision.".into()));
        }
        if create.media_publication_id.is_some() && create.content_asset_id.is_none() {
            return Err(
                CrmError::Invalid("Choose the content owner of the public creative.".into()),
            );
        }
        if create.content_version.is_some_and(|value| value < 1) {
            return Err(CrmError::Invalid("Choose an exact content revision.".into()));
        }
        if !valid_marketing_ref(&create.content_asset_id)
            || !valid_marketing_ref(&create.media_publication_id)
        {
            return Err(CrmError::Invalid("Use valid supporting references.".into()));
        }
    } else {
        if !(2..=160).contains(&text_len(&create.reference)) {
            return Err(CrmError::Invalid("Use a bounded evidence reference.".into()));
        }
        if !(3..=500).contains(&text_len(&create.summary)) {
            return Err(CrmError::Invalid("Use a bounded review summary.".into()));
        }
    }
    Ok(())
}

pub fn marketing_asset_body(create: &MarketingAssetCreate) -> Value {
    let (configuration, preview) = if create.kind.trim() == "form" {
        let mut configuration = serde_json::json!({ "consentRequired": true });
        let object = configuration.as_object_mut().expect("asset configuration");
        if let Some(asset_id) = &create.content_asset_id {
            object.insert(
                "contentAssetId".to_owned(),
                Value::String(asset_id.trim().to_owned()),
            );
            if let Some(version) = create.content_version {
                object.insert("contentVersion".to_owned(), Value::from(version));
            }
        }
        if let Some(publication_id) = &create.media_publication_id {
            object.insert(
                "mediaPublicationId".to_owned(),
                Value::String(publication_id.trim().to_owned()),
            );
        }
        (
            configuration,
            serde_json::json!({
                "headline": create.headline.trim(),
                "summary": create.summary.trim(),
            }),
        )
    } else {
        (
            serde_json::json!({ "reference": create.reference.trim() }),
            serde_json::json!({ "summary": create.summary.trim() }),
        )
    };
    serde_json::json!({
        "entity": "asset",
        "action": "create",
        "kind": create.kind.trim(),
        "name": create.name.trim(),
        "configuration": configuration,
        "preview": preview,
    })
}

fn marketing_asset_receipt_of(root: &Value) -> Result<MarketingAssetReceipt, CrmError> {
    let row = root
        .get("data")
        .filter(|value| value.is_object())
        .unwrap_or(root);
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CrmError::Unavailable("missing asset id in CRM response".into()))?;
    let status = row
        .get("status")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            CrmError::Unavailable("missing asset status in CRM response".into())
        })?;
    let version = int_of(row, &["version"]).ok_or_else(|| {
        CrmError::Unavailable("missing asset version in CRM response".into())
    })?;
    Ok(MarketingAssetReceipt { id, status, version })
}

pub(crate) fn marketing_asset_receipt_matches(
    receipt: &MarketingAssetReceipt,
    create: &MarketingAssetCreate,
) -> bool {
    receipt.id == format!("marketing-{}-{}", create.kind.trim(), marketing_asset_key(create))
        && receipt.status == "draft"
        && receipt.version == 1
}

fn capture_context_of(data: &Value) -> Result<CaptureContext, CrmError> {
    let branches = data
        .get("branches")
        .and_then(Value::as_array)
        .ok_or_else(|| CrmError::Unavailable("missing branches in CRM response".into()))?;
    let campaigns = data
        .get("campaigns")
        .and_then(Value::as_array)
        .ok_or_else(|| CrmError::Unavailable("missing campaigns in CRM response".into()))?;
    Ok(CaptureContext {
        can_create: data.get("canCreate").and_then(Value::as_bool),
        branches: branches
            .iter()
            .filter_map(|row| {
                let id = opt_text(row, &["id"])?;
                Some(CaptureBranch {
                    id,
                    name: text_of(row, &["display_name", "displayName", "name"]),
                })
            })
            .collect(),
        campaigns: campaigns
            .iter()
            .filter_map(|row| {
                let id = opt_text(row, &["id"])?;
                Some(CaptureCampaign {
                    id,
                    code: text_of(row, &["code"]),
                    name: text_of(row, &["name"]),
                })
            })
            .collect(),
    })
}

fn canonical_loss(change: &OpportunityChange) -> String {
    match change.loss_reason.as_deref() {
        Some(value) => value.trim().to_owned(),
        None if change.action.trim() == "lose" => "other".to_owned(),
        None => String::new(),
    }
}

pub fn command_key(lead_id: &str, change: &OpportunityChange) -> String {
    let expected = change.expected_version.to_string();
    let lead_version = change.lead_version.to_string();
    let quote_version = change
        .quote_version
        .map(|value| value.to_string())
        .unwrap_or_default();
    let sales_version = change
        .sales_version
        .map(|value| value.to_string())
        .unwrap_or_default();
    let loss_reason = canonical_loss(change);
    shared_command_key(
        "crm-opportunity-change",
        &[
            lead_id,
            change.action.trim(),
            &expected,
            &lead_version,
            change.quote_id.as_deref().unwrap_or("").trim(),
            &quote_version,
            &loss_reason,
            change.sales_id.as_deref().unwrap_or("").trim(),
            &sales_version,
            change.reservation_id.as_deref().unwrap_or("").trim(),
            change.property_id.as_deref().unwrap_or("").trim(),
            change.reason.trim(),
            &change.intent,
        ],
    )
}
fn validate_change(change: &OpportunityChange) -> Result<(), CrmError> {
    if !(8..=64).contains(&change.intent.len())
        || !change
            .intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
    {
        return Err(CrmError::Invalid("Use a valid opportunity intent.".into()));
    }
    if !matches!(
        change.action.as_str(),
        "link-quote" | "negotiate" | "reopen" | "lose" | "win" | "win-pms"
    ) {
        return Err(CrmError::Invalid(
            "Choose a supported opportunity action.".into(),
        ));
    }
    if change.expected_version < 1 || change.lead_version < 1 {
        return Err(CrmError::Invalid("Use positive expected versions.".into()));
    }
    let reason_len = change.reason.trim().encode_utf16().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(CrmError::Invalid("Use a bounded reason.".into()));
    }
    let need_id = |value: &Option<String>| {
        value.as_ref().is_some_and(|text| valid_create_id(text))
    };
    match change.action.as_str() {
        "link-quote" if !need_id(&change.quote_id) || change.quote_version.unwrap_or(0) < 1 => {
            return Err(CrmError::Invalid("Use a valid linked quote.".into()));
        }
        "win" if !need_id(&change.sales_id) || change.sales_version.unwrap_or(0) < 1 => {
            return Err(CrmError::Invalid("Use a valid linked sales order.".into()));
        }
        "win-pms"
            if !need_id(&change.reservation_id) || !need_id(&change.property_id) =>
        {
            return Err(CrmError::Invalid(
                "Use a valid linked reservation and property.".into(),
            ));
        }
        "lose" => {
            let loss = change.loss_reason.as_deref().unwrap_or("other").trim();
            if !matches!(
                loss,
                "price" | "availability" | "competitor" | "timing" | "no_response" | "other"
            ) {
                return Err(CrmError::Invalid(
                    "Choose a supported loss reason.".into(),
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

fn receipt_of(root: &Value) -> Result<OpportunityReceipt, CrmError> {
    let row = root
        .get("data")
        .filter(|value| value.is_object())
        .unwrap_or(root);
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            CrmError::Unavailable("missing opportunity id in CRM response".into())
        })?;
    let version = int_of(row, &["version"]).ok_or_else(|| {
        CrmError::Unavailable("missing opportunity version in CRM response".into())
    })?;
    let lead_version = int_of(row, &["leadVersion", "lead_version"]).ok_or_else(|| {
        CrmError::Unavailable("missing lead version in CRM response".into())
    })?;
    Ok(OpportunityReceipt {
        id,
        version,
        lead_version,
        stage: text_of(row, &["stage"]),
    })
}

pub fn valid_activity_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if bytes
        .iter()
        .enumerate()
        .any(|(index, byte)| index != 4 && index != 7 && !byte.is_ascii_digit())
    {
        return false;
    }
    let year = value[0..4].parse::<u32>().unwrap_or(0);
    let month = value[5..7].parse::<u32>().unwrap_or(0);
    let day = value[8..10].parse::<u32>().unwrap_or(0);
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn validate_activity(create: &ActivityCreate) -> Result<(), CrmError> {
    if !(8..=64).contains(&create.intent.len())
        || !create
            .intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
    {
        return Err(CrmError::Invalid("Use a valid activity intent.".into()));
    }
    if !matches!(
        create.activity_type.as_str(),
        "call" | "email" | "meeting" | "task"
    ) {
        return Err(CrmError::Invalid(
            "Choose a call, email, meeting or task activity.".into(),
        ));
    }
    if create.expected_version < 1
        || create.lead_id.trim().is_empty()
        || create.owner_id.trim().is_empty()
    {
        return Err(CrmError::Invalid("Use a valid lead and owner.".into()));
    }
    let subject_len = create.subject.trim().chars().count();
    if !(3..=200).contains(&subject_len) {
        return Err(CrmError::Invalid("Use a subject of 3 to 200 characters.".into()));
    }
    let details_len = create.details.trim().chars().count();
    if !(3..=2_000).contains(&details_len) {
        return Err(CrmError::Invalid("Use details of 3 to 2,000 characters.".into()));
    }
    if !valid_activity_date(&create.due_date) {
        return Err(CrmError::Invalid("Use a valid due date.".into()));
    }
    Ok(())
}

pub fn activity_key(create: &ActivityCreate) -> String {
    let expected = create.expected_version.to_string();
    shared_command_key(
        "crm-activity-create",
        &[
            &create.lead_id,
            &create.activity_type,
            &expected,
            &create.owner_id,
            &create.due_date,
            create.subject.trim(),
            create.details.trim(),
            &create.intent,
        ],
    )
}
fn activity_context_of(data: &Value) -> Option<ActivityContext> {
    let lead = data.get("lead").filter(|value| value.is_object())?;
    let lead_id = lead.get("id")?.as_str()?.to_owned();
    let recipients = data
        .get("recipients")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let id = opt_text(row, &["id"])?;
                    Some(ActivityRecipient {
                        id,
                        name: text_of(row, &["name"]),
                    })
                })
                .collect::<Vec<ActivityRecipient>>()
        })
        .unwrap_or_default();
    Some(ActivityContext {
        lead_id,
        lead_version: int_of(lead, &["version"]),
        status: text_of(lead, &["status"]),
        stage: text_of(lead, &["stage"]),
        can_create: data.get("canCreate").and_then(Value::as_bool).unwrap_or(false),
        recipients,
    })
}

fn activity_receipt_of(root: &Value) -> Result<ActivityReceipt, CrmError> {
    let row = root
        .get("data")
        .filter(|value| value.is_object())
        .unwrap_or(root);
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            CrmError::Unavailable("missing activity id in CRM response".into())
        })?;
    let version = int_of(row, &["version"]).ok_or_else(|| {
        CrmError::Unavailable("missing activity version in CRM response".into())
    })?;
    Ok(ActivityReceipt {
        id,
        version,
        status: text_of(row, &["status"]),
    })
}

pub(crate) fn opportunity_receipt_matches(
    receipt: &OpportunityReceipt,
    lead_id: &str,
    change: &OpportunityChange,
) -> bool {
    let stage = match change.action.as_str() {
        "link-quote" => "proposal",
        "negotiate" => "negotiation",
        "reopen" => "discovery",
        "win" | "win-pms" => "won",
        "lose" => "lost",
        _ => return false,
    };
    receipt.id == lead_id
        && receipt.stage == stage
        && change.expected_version.checked_add(1) == Some(receipt.version)
        && change.lead_version.checked_add(1) == Some(receipt.lead_version)
}

pub(crate) fn opportunity_readback_matches(
    receipt: &OpportunityReceipt,
    lead_id: &str,
    change: &OpportunityChange,
    current: &Opportunity,
) -> bool {
    let evidence = match change.action.as_str() {
        "win" => {
            let sales_id = change.sales_id.as_deref().map(str::trim);
            sales_id.is_some_and(|value| !value.is_empty())
                && current.sales_id.as_deref().map(str::trim) == sales_id
                && change.sales_version.is_some_and(|value| value >= 1)
                && current.sales_version == change.sales_version
        }
        "win-pms" => {
            let reservation_id = change.reservation_id.as_deref().map(str::trim);
            let property_id = change.property_id.as_deref().map(str::trim);
            reservation_id.is_some_and(|value| !value.is_empty())
                && property_id.is_some_and(|value| !value.is_empty())
                && current.reservation_id.as_deref().map(str::trim) == reservation_id
                && current.property_id.as_deref().map(str::trim) == property_id
        }
        _ => true,
    };
    evidence
        && current.status == "qualified"
        && current.lead_id == lead_id
        && current
            .opportunity_id
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty())
        && current.opportunity_version == Some(receipt.version)
        && current.lead_version == Some(receipt.lead_version)
        && current.stage == receipt.stage
}

pub(crate) fn activity_change_receipt_matches(
    receipt: &ActivityReceipt,
    activity_id: &str,
    change: &ActivityChange,
) -> bool {
    let status = match change.action.as_str() {
        "complete" => "completed",
        "cancel" => "cancelled",
        _ => return false,
    };
    receipt.id == activity_id
        && receipt.status == status
        && change.expected_version.checked_add(1) == Some(receipt.version)
}

pub(crate) fn activity_create_receipt_matches(
    receipt: &ActivityReceipt,
    create: &ActivityCreate,
) -> bool {
    receipt.id == format!("crm-activity-{}", activity_key(create))
        && receipt.version == 1
        && receipt.status == "open"
}

fn validate_activity_change(change: &ActivityChange) -> Result<(), CrmError> {
    if !(8..=64).contains(&change.intent.len())
        || !change
            .intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
    {
        return Err(CrmError::Invalid(
            "Use a valid activity change intent.".into(),
        ));
    }
    if !matches!(change.action.as_str(), "complete" | "cancel") {
        return Err(CrmError::Invalid(
            "Choose a complete or cancel activity action.".into(),
        ));
    }
    if change.expected_version < 1 {
        return Err(CrmError::Invalid("Use a positive expected version.".into()));
    }
    let reason_len = change.reason.trim().chars().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(CrmError::Invalid(
            "Use a reason of 3 to 2,000 characters.".into(),
        ));
    }
    Ok(())
}

pub fn activity_change_key(activity_id: &str, change: &ActivityChange) -> String {
    let expected = change.expected_version.to_string();
    shared_command_key(
        "crm-activity-change",
        &[
            activity_id,
            &change.action,
            &expected,
            change.reason.trim(),
            &change.intent,
        ],
    )
}

fn validate_activity_reassign(reassign: &ActivityReassign) -> Result<(), CrmError> {
    if !(8..=64).contains(&reassign.intent.len())
        || !reassign
            .intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
    {
        return Err(CrmError::Invalid(
            "Use a valid activity reassign intent.".into(),
        ));
    }
    if reassign.expected_version < 1 {
        return Err(CrmError::Invalid("Use a positive expected version.".into()));
    }
    if !valid_case_event_id(reassign.owner_id.trim()) {
        return Err(CrmError::Invalid(
            "Choose an eligible salesperson for this activity.".into(),
        ));
    }
    if !valid_activity_date(reassign.due_date.trim()) {
        return Err(CrmError::Invalid(
            "Choose a valid due date for this activity.".into(),
        ));
    }
    let reason_len = reassign.reason.trim().chars().count();
    if !(3..=2_000).contains(&reason_len) {
        return Err(CrmError::Invalid(
            "Use a reason of 3 to 2,000 characters.".into(),
        ));
    }
    Ok(())
}

pub fn activity_reassign_key(activity_id: &str, reassign: &ActivityReassign) -> String {
    let expected = reassign.expected_version.to_string();
    shared_command_key(
        "crm-activity-reassign",
        &[
            activity_id,
            &expected,
            reassign.owner_id.trim(),
            reassign.due_date.trim(),
            reassign.reason.trim(),
            &reassign.intent,
        ],
    )
}

pub(crate) fn activity_reassign_receipt_matches(
    receipt: &ActivityReceipt,
    activity_id: &str,
    reassign: &ActivityReassign,
) -> bool {
    receipt.id == activity_id
        && receipt.status == "open"
        && reassign.expected_version.checked_add(1) == Some(receipt.version)
}

const MAX_SAFE_VERSION: i64 = 9_007_199_254_740_991;

fn valid_identity_intent(intent: &str) -> bool {
    (8..=64).contains(&intent.len())
        && intent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
}

pub fn identity_account_key(create: &IdentityAccountCreate) -> String {
    shared_command_key(
        "crm-identity-create-account",
        &[create.kind.trim(), create.name.trim(), &create.intent],
    )
}

fn validate_identity_account(create: &IdentityAccountCreate) -> Result<(), CrmError> {
    if !valid_identity_intent(&create.intent) {
        return Err(CrmError::Invalid("Use a valid identity intent.".into()));
    }
    if !matches!(create.kind.trim(), "business" | "individual") {
        return Err(CrmError::Invalid("Choose a business or individual account kind.".into()));
    }
    if !(2..=160).contains(&text_len(&create.name)) {
        return Err(CrmError::Invalid("Use a bounded account name.".into()));
    }
    Ok(())
}

pub(crate) fn identity_account_receipt_matches(
    receipt: &IdentityReceipt,
    create: &IdentityAccountCreate,
) -> bool {
    receipt.id == format!("account-{}", identity_account_key(create)) && receipt.version == 1
}

pub fn identity_contact_key(create: &IdentityContactCreate) -> String {
    shared_command_key(
        "crm-identity-create-contact",
        &[
            create.account_id.trim(),
            create.name.trim(),
            create.detail.trim(),
            &create.intent,
        ],
    )
}

fn validate_identity_contact(create: &IdentityContactCreate) -> Result<(), CrmError> {
    if !valid_identity_intent(&create.intent) {
        return Err(CrmError::Invalid("Use a valid identity intent.".into()));
    }
    if !valid_create_id(&create.account_id) {
        return Err(CrmError::Invalid("Use a valid account.".into()));
    }
    if !(2..=160).contains(&text_len(&create.name)) {
        return Err(CrmError::Invalid("Use a bounded contact name.".into()));
    }
    if !(3..=2_000).contains(&text_len(&create.detail)) {
        return Err(CrmError::Invalid("Use a bounded contact detail.".into()));
    }
    Ok(())
}

pub(crate) fn identity_contact_receipt_matches(
    receipt: &IdentityReceipt,
    create: &IdentityContactCreate,
) -> bool {
    receipt.id == format!("contact-{}", identity_contact_key(create)) && receipt.version == 1
}

pub fn identity_link_finance_key(link: &IdentityLinkFinance) -> String {
    let expected = link.expected_version.to_string();
    shared_command_key(
        "crm-identity-link-finance",
        &[
            link.account_id.trim(),
            link.customer_id.trim(),
            &expected,
            link.evidence.trim(),
            &link.intent,
        ],
    )
}

fn validate_identity_link_finance(link: &IdentityLinkFinance) -> Result<(), CrmError> {
    if !valid_identity_intent(&link.intent) {
        return Err(CrmError::Invalid("Use a valid identity intent.".into()));
    }
    if !valid_create_id(&link.account_id) || !valid_create_id(&link.customer_id) {
        return Err(CrmError::Invalid("Use a bounded Finance customer link.".into()));
    }
    if !(1..=MAX_SAFE_VERSION).contains(&link.expected_version) {
        return Err(CrmError::Invalid("Use a positive expected version.".into()));
    }
    if !(3..=2_000).contains(&link.evidence.trim().chars().count()) {
        return Err(CrmError::Invalid("Use bounded review evidence.".into()));
    }
    Ok(())
}

pub(crate) fn identity_link_finance_receipt_matches(
    receipt: &IdentityReceipt,
    link: &IdentityLinkFinance,
) -> bool {
    receipt.id == link.account_id.trim()
        && link.expected_version.checked_add(1) == Some(receipt.version)
}

pub fn identity_link_guest_key(link: &IdentityLinkGuest) -> String {
    shared_command_key(
        "crm-identity-link-guest",
        &[
            link.contact_id.trim(),
            link.guest_id.trim(),
            link.property_id.trim(),
            link.evidence.trim(),
            link.sharing_evidence.as_deref().unwrap_or("").trim(),
            &link.intent,
        ],
    )
}

fn validate_identity_link_guest(link: &IdentityLinkGuest) -> Result<(), CrmError> {
    if !valid_identity_intent(&link.intent) {
        return Err(CrmError::Invalid("Use a valid identity intent.".into()));
    }
    if !valid_create_id(&link.contact_id)
        || !valid_create_id(&link.guest_id)
        || !valid_create_id(&link.property_id)
    {
        return Err(CrmError::Invalid("Use valid guest link references.".into()));
    }
    if !(3..=2_000).contains(&text_len(&link.evidence)) {
        return Err(CrmError::Invalid("Use bounded review evidence.".into()));
    }
    if let Some(evidence) = &link.sharing_evidence {
        if !(3..=2_000).contains(&text_len(evidence)) {
            return Err(CrmError::Invalid("Use bounded guest authorization evidence.".into()));
        }
    }
    Ok(())
}

pub(crate) fn identity_link_guest_receipt_matches(
    receipt: &IdentityReceipt,
    link: &IdentityLinkGuest,
) -> bool {
    receipt.id == link.contact_id.trim() && receipt.version == 1
}

pub fn guest_sharing_key(change: &IdentityGuestSharing) -> String {
    let expected = change.expected_version.to_string();
    shared_command_key(
        "crm-identity-guest-sharing",
        &[
            change.link_id.trim(),
            &expected,
            change.state.trim(),
            change.evidence.trim(),
            &change.intent,
        ],
    )
}

fn validate_guest_sharing(change: &IdentityGuestSharing) -> Result<(), CrmError> {
    if !valid_identity_intent(&change.intent) {
        return Err(CrmError::Invalid("Use a valid identity intent.".into()));
    }
    if !valid_create_id(&change.link_id) {
        return Err(CrmError::Invalid("Use a valid guest link.".into()));
    }
    if !(1..=MAX_SAFE_VERSION).contains(&change.expected_version) {
        return Err(CrmError::Invalid("Use a positive expected version.".into()));
    }
    if !matches!(change.state.trim(), "granted" | "revoked") {
        return Err(CrmError::Invalid("Choose granted or revoked sharing.".into()));
    }
    if !(3..=2_000).contains(&text_len(&change.evidence)) {
        return Err(CrmError::Invalid("Use bounded sharing evidence.".into()));
    }
    Ok(())
}

pub(crate) fn guest_sharing_receipt_matches(
    receipt: &IdentityReceipt,
    change: &IdentityGuestSharing,
) -> bool {
    receipt.id == change.link_id.trim()
        && change.expected_version.checked_add(1) == Some(receipt.version)
}

fn identity_receipt_of(root: &Value) -> Result<IdentityReceipt, CrmError> {
    let row = root
        .get("data")
        .filter(|value| value.is_object())
        .unwrap_or(root);
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| CrmError::Unavailable("missing identity id in CRM response".into()))?;
    let version = int_of(row, &["version"]).ok_or_else(|| {
        CrmError::Unavailable("missing identity version in CRM response".into())
    })?;
    Ok(IdentityReceipt { id, version })
}

fn activity_change_context_of(row: &Value) -> Option<ActivityChangeContext> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(ActivityChangeContext {
        activity_id: id,
        version: int_of(row, &["version"]),
        status: text_of(row, &["status", "state"]),
        can_complete: row.get("canComplete").and_then(Value::as_bool),
        can_change: row.get("canChange").and_then(Value::as_bool),
        can_manage: row.get("canManage").and_then(Value::as_bool),
    })
}

fn activity_reassign_context_of(
    row: &Value,
    recipients: Vec<ActivityRecipient>,
) -> Option<ActivityReassignContext> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(ActivityReassignContext {
        activity_id: id,
        version: int_of(row, &["version"]),
        status: text_of(row, &["status", "state"]),
        can_manage: row.get("canManage").and_then(Value::as_bool),
        owner_id: opt_text(row, &["owner_id", "ownerId"]),
        due_date: opt_text(row, &["due_date", "dueDate"]),
        recipients,
    })
}

pub fn valid_case_event_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

fn case_event_of(row: &Value, lead_id: &str) -> Option<CaseEvent> {
    if !exact_keys(
        row,
        &[
            "id",
            "lead_id",
            "opportunity_id",
            "version",
            "action",
            "actor_id",
            "reason",
            "snapshot_json",
            "created_at",
        ],
    ) {
        return None;
    }
    let id = row.get("id")?.as_str()?;
    if !valid_case_event_id(id) || row.get("lead_id")?.as_str()? != lead_id {
        return None;
    }
    let opportunity_id = match row.get("opportunity_id")? {
        Value::Null => None,
        Value::String(text) if valid_case_event_id(text) => Some(text.clone()),
        _ => return None,
    };
    let version = row.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    let action = row.get("action")?.as_str()?;
    if action.is_empty() || action.chars().count() > 120 || action.chars().any(char::is_control) {
        return None;
    }
    let actor_id = row.get("actor_id")?.as_str()?;
    if !valid_case_event_id(actor_id) {
        return None;
    }
    let reason = row.get("reason")?.as_str()?;
    if reason.chars().count() > 20_000 || reason.chars().any(char::is_control) {
        return None;
    }
    let created_at = row.get("created_at")?.as_i64()?;
    if created_at < 0 {
        return None;
    }
    Some(CaseEvent {
        id: id.to_owned(),
        lead_id: lead_id.to_owned(),
        opportunity_id,
        version,
        action: action.to_owned(),
        actor_id: actor_id.to_owned(),
        reason: reason.to_owned(),
        snapshot: row.get("snapshot_json")?.clone(),
        created_at,
    })
}

fn case_events_of(data: &Value, lead_id: &str) -> Result<Vec<CaseEvent>, CrmError> {
    let bad = || CrmError::Unavailable("malformed CRM case history in CRM response".into());
    let rows = data.as_array().ok_or_else(bad)?;
    let mut seen = BTreeSet::new();
    let mut previous: Option<(i64, String)> = None;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let event = case_event_of(row, lead_id).ok_or_else(bad)?;
        if !seen.insert(event.id.clone()) {
            return Err(bad());
        }
        let current = (event.created_at, event.id.clone());
        if previous.as_ref().is_some_and(|prev| current >= *prev) {
            return Err(bad());
        }
        previous = Some(current);
        out.push(event);
    }
    Ok(out)
}

pub fn valid_guest_contact_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

fn valid_history_text(value: &str) -> bool {
    value.encode_utf16().count() <= 2_000 && !value.chars().any(char::is_control)
}

fn history_opt_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key)? {
        Value::Null => Some(None),
        Value::String(text) if valid_history_text(text) => Some(Some(text.clone())),
        _ => None,
    }
}

fn guest_stay_of(row: &Value) -> Option<GuestStay> {
    if !exact_keys(
        row,
        &[
            "guest_id",
            "reservation_id",
            "reservation_state",
            "stay_id",
            "stay_state",
            "arrival",
            "departure",
            "property_id",
        ],
    ) {
        return None;
    }
    let guest_id = row.get("guest_id")?.as_str()?;
    let reservation_id = row.get("reservation_id")?.as_str()?;
    let property_id = row.get("property_id")?.as_str()?;
    if !valid_guest_contact_id(guest_id)
        || !valid_guest_contact_id(reservation_id)
        || !valid_guest_contact_id(property_id)
    {
        return None;
    }
    Some(GuestStay {
        guest_id: guest_id.to_owned(),
        reservation_id: reservation_id.to_owned(),
        reservation_state: history_opt_text(row, "reservation_state")?,
        stay_id: history_opt_text(row, "stay_id")?,
        stay_state: history_opt_text(row, "stay_state")?,
        arrival: history_opt_text(row, "arrival")?,
        departure: history_opt_text(row, "departure")?,
        property_id: property_id.to_owned(),
    })
}

fn guest_history_of(data: &Value, contact_id: &str) -> Result<GuestHistory, CrmError> {
    let bad = || CrmError::Unavailable("malformed CRM guest history in CRM response".into());
    if !exact_keys(data, &["contact", "stays", "hasMore"]) {
        return Err(bad());
    }
    let contact = data.get("contact").ok_or_else(bad)?;
    if !exact_keys(contact, &["id", "name", "account_id"]) {
        return Err(bad());
    }
    let id = contact.get("id").and_then(Value::as_str).ok_or_else(bad)?;
    let name = contact.get("name").and_then(Value::as_str).ok_or_else(bad)?;
    let account_id = contact
        .get("account_id")
        .and_then(Value::as_str)
        .ok_or_else(bad)?;
    if id != contact_id
        || !valid_guest_contact_id(id)
        || !valid_guest_contact_id(account_id)
        || !valid_history_text(name)
    {
        return Err(bad());
    }
    let rows = data
        .get("stays")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > 200 {
        return Err(bad());
    }
    let has_more = data
        .get("hasMore")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    if has_more && rows.len() < 200 {
        return Err(bad());
    }
    let mut stays = Vec::with_capacity(rows.len());
    for row in rows {
        stays.push(guest_stay_of(row).ok_or_else(bad)?);
    }
    Ok(GuestHistory {
        contact_id: id.to_owned(),
        contact_name: name.to_owned(),
        account_id: account_id.to_owned(),
        stays,
        has_more,
    })
}

fn work_entry_of(row: &Value) -> Option<WorkEntry> {
    const REQUIRED: [&str; 13] = [
        "id",
        "type",
        "title",
        "detail",
        "href",
        "status",
        "updatedAt",
        "queue",
        "responsibleQueue",
        "nextAction",
        "dueAt",
        "blocker",
        "relationships",
    ];
    const ALLOWED: [&str; 15] = [
        "id",
        "type",
        "title",
        "detail",
        "href",
        "status",
        "updatedAt",
        "queue",
        "canAct",
        "actionKind",
        "responsibleQueue",
        "nextAction",
        "dueAt",
        "blocker",
        "relationships",
    ];
    let object = row.as_object()?;
    if object.len() < REQUIRED.len()
        || object.len() > ALLOWED.len()
        || !REQUIRED.iter().all(|key| object.contains_key(*key))
        || !object.keys().all(|key| ALLOWED.contains(&key.as_str()))
    {
        return None;
    }
    let id = row.get("id")?.as_str()?;
    if !valid_guest_contact_id(id) {
        return None;
    }
    let kind = row.get("type")?.as_str()?;
    if !matches!(kind, "crm_lead" | "crm_activity") {
        return None;
    }
    let title = row.get("title")?.as_str()?;
    let detail = row.get("detail")?.as_str()?;
    if title.is_empty()
        || !valid_history_text(title)
        || !valid_history_text(detail)
    {
        return None;
    }
    let href = row.get("href")?.as_str()?;
    let href_ok = if kind == "crm_lead" {
        href == format!("/crm/{id}").as_str()
    } else if let Some(lead_id) = href
        .strip_prefix("/crm/")
        .and_then(|rest| rest.strip_suffix("#crm-activities"))
    {
        valid_guest_contact_id(lead_id)
            && !lead_id.contains('/')
            && !lead_id.contains('#')
            && !lead_id.contains('?')
    } else {
        false
    };
    if !href_ok || href.chars().any(char::is_control) {
        return None;
    }
    let status = row.get("status")?.as_str()?;
    if status.is_empty()
        || status.encode_utf16().count() > 200
        || !valid_history_text(status)
    {
        return None;
    }
    let updated_at = row.get("updatedAt")?.as_i64()?;
    let due_at = row.get("dueAt")?.as_i64()?;
    if updated_at < 0 || due_at < 0 {
        return None;
    }
    let queue = row.get("queue")?.as_str()?;
    if !matches!(queue, "todo" | "waiting" | "completed") {
        return None;
    }
    let can_act = match row.get("canAct") {
        None => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => return None,
    };
    if kind == "crm_lead" && can_act.is_none() {
        return None;
    }
    let action_kind = match row.get("actionKind") {
        None => None,
        Some(Value::String(value)) if value == "work" => Some(value.clone()),
        Some(_) => return None,
    };
    let responsible_queue = row.get("responsibleQueue")?.as_str()?;
    let next_action = row.get("nextAction")?.as_str()?;
    if responsible_queue.is_empty()
        || next_action.is_empty()
        || !valid_history_text(responsible_queue)
        || !valid_history_text(next_action)
    {
        return None;
    }
    let blocker = match row.get("blocker")? {
        Value::Null => None,
        Value::String(value) if !value.is_empty() && valid_history_text(value) => {
            Some(value.clone())
        }
        _ => return None,
    };
    let items = row.get("relationships")?.as_array()?;
    if items.len() > 4 {
        return None;
    }
    let mut relationships = Vec::with_capacity(items.len());
    let mut seen = BTreeSet::new();
    for item in items {
        let value = item.as_str()?;
        if !matches!(value, "assigned" | "requested" | "team" | "approval")
            || !seen.insert(value.to_owned())
        {
            return None;
        }
        relationships.push(value.to_owned());
    }
    Some(WorkEntry {
        id: id.to_owned(),
        kind: kind.to_owned(),
        title: title.to_owned(),
        detail: detail.to_owned(),
        href: href.to_owned(),
        status: status.to_owned(),
        updated_at,
        queue: queue.to_owned(),
        can_act,
        action_kind,
        responsible_queue: responsible_queue.to_owned(),
        next_action: next_action.to_owned(),
        due_at,
        blocker,
        relationships,
    })
}

fn work_entries_of(body: &str) -> Result<Vec<WorkEntry>, CrmError> {
    let bad = || CrmError::Unavailable("malformed CRM work queue in CRM response".into());
    let root: Value = serde_json::from_str(body).map_err(|_| bad())?;
    let rows = root.as_array().ok_or_else(bad)?;
    if rows.len() > 1000 {
        return Err(bad());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let entry = work_entry_of(row).ok_or_else(bad)?;
        if !seen.insert((entry.kind.clone(), entry.id.clone())) {
            return Err(bad());
        }
        out.push(entry);
    }
    Ok(out)
}

fn activity_work_entry_of(row: &Value) -> Option<WorkEntry> {
    const REQUIRED: [&str; 13] = [
        "id",
        "type",
        "title",
        "detail",
        "href",
        "status",
        "updatedAt",
        "queue",
        "responsibleQueue",
        "nextAction",
        "dueAt",
        "blocker",
        "relationships",
    ];
    const ALLOWED: [&str; 15] = [
        "id",
        "type",
        "title",
        "detail",
        "href",
        "status",
        "updatedAt",
        "queue",
        "canAct",
        "actionKind",
        "responsibleQueue",
        "nextAction",
        "dueAt",
        "blocker",
        "relationships",
    ];
    let object = row.as_object()?;
    if object.len() < REQUIRED.len()
        || object.len() > ALLOWED.len()
        || !REQUIRED.iter().all(|key| object.contains_key(*key))
        || !object.keys().all(|key| ALLOWED.contains(&key.as_str()))
    {
        return None;
    }
    let id = row.get("id")?.as_str()?;
    if !valid_guest_contact_id(id) {
        return None;
    }
    if row.get("type")?.as_str()? != "crm_activity" {
        return None;
    }
    let title = row.get("title")?.as_str()?;
    let detail = row.get("detail")?.as_str()?;
    if title.is_empty() || !valid_history_text(title) || !valid_history_text(detail) {
        return None;
    }
    let href = row.get("href")?.as_str()?;
    let lead_id = href
        .strip_prefix("/crm/")
        .and_then(|rest| rest.strip_suffix("#crm-activities"))?;
    if !valid_guest_contact_id(lead_id)
        || lead_id.contains('/')
        || lead_id.contains('#')
        || lead_id.contains('?')
        || href.chars().any(char::is_control)
    {
        return None;
    }
    let status = row.get("status")?.as_str()?;
    if status.is_empty() || status.chars().count() > 120 || !valid_history_text(status) {
        return None;
    }
    let updated_at = row.get("updatedAt")?.as_i64()?;
    let due_at = row.get("dueAt")?.as_i64()?;
    if updated_at < 0 || due_at < -9_007_199_254_740_991 {
        return None;
    }
    let queue = row.get("queue")?.as_str()?;
    if !matches!(queue, "todo" | "waiting" | "completed") {
        return None;
    }
    let can_act = match row.get("canAct") {
        None => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => return None,
    };
    let action_kind = match row.get("actionKind") {
        None => None,
        Some(Value::String(value)) if value == "work" => Some(value.clone()),
        Some(_) => return None,
    };
    let responsible_queue = row.get("responsibleQueue")?.as_str()?;
    let next_action = row.get("nextAction")?.as_str()?;
    if responsible_queue.is_empty()
        || next_action.is_empty()
        || !valid_history_text(responsible_queue)
        || !valid_history_text(next_action)
    {
        return None;
    }
    let blocker = match row.get("blocker")? {
        Value::Null => None,
        Value::String(value) if !value.is_empty() && valid_history_text(value) => {
            Some(value.clone())
        }
        _ => return None,
    };
    let items = row.get("relationships")?.as_array()?;
    if items.len() > 8 {
        return None;
    }
    let mut relationships = Vec::with_capacity(items.len());
    let mut seen = BTreeSet::new();
    for item in items {
        let value = item.as_str()?;
        if !matches!(value, "assigned" | "requested" | "team") || !seen.insert(value.to_owned())
        {
            return None;
        }
        relationships.push(value.to_owned());
    }
    Some(WorkEntry {
        id: id.to_owned(),
        kind: "crm_activity".to_owned(),
        title: title.to_owned(),
        detail: detail.to_owned(),
        href: href.to_owned(),
        status: status.to_owned(),
        updated_at,
        queue: queue.to_owned(),
        can_act,
        action_kind,
        responsible_queue: responsible_queue.to_owned(),
        next_action: next_action.to_owned(),
        due_at,
        blocker,
        relationships,
    })
}

fn activity_work_entries_of(data: &Value) -> Result<Vec<WorkEntry>, CrmError> {
    let bad = || {
        CrmError::Unavailable("malformed CRM activity work queue in CRM response".into())
    };
    let rows = data.as_array().ok_or_else(bad)?;
    if rows.len() > 5000 {
        return Err(bad());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let entry = activity_work_entry_of(row).ok_or_else(bad)?;
        if !seen.insert(entry.id.clone()) {
            return Err(bad());
        }
        out.push(entry);
    }
    Ok(out)
}

fn calendar_opt_id(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key)? {
        Value::Null => Some(None),
        Value::String(text) if valid_case_event_id(text) => Some(Some(text.clone())),
        _ => None,
    }
}

fn calendar_fact_of(row: &Value) -> Option<CalendarLeadFact> {
    if !exact_keys(
        row,
        &[
            "id",
            "title",
            "due_date",
            "status",
            "version",
            "branch_id",
            "department_id",
            "owner_name",
        ],
    ) {
        return None;
    }
    let id = row.get("id")?.as_str()?;
    let title = row.get("title")?.as_str()?;
    let due_date = row.get("due_date")?.as_str()?;
    let status = row.get("status")?.as_str()?;
    let branch_id = row.get("branch_id")?.as_str()?;
    let version = row.get("version")?.as_i64()?;
    if !valid_case_event_id(id)
        || !valid_history_text(title)
        || !valid_case_event_id(due_date)
        || !valid_case_event_id(status)
        || !valid_case_event_id(branch_id)
        || version < 0
    {
        return None;
    }
    Some(CalendarLeadFact {
        id: id.to_owned(),
        title: title.to_owned(),
        due_date: due_date.to_owned(),
        status: status.to_owned(),
        version,
        branch_id: branch_id.to_owned(),
        department_id: calendar_opt_id(row, "department_id")?,
        owner_name: match row.get("owner_name")? {
            Value::Null => None,
            Value::String(text) if valid_history_text(text) => Some(text.clone()),
            _ => return None,
        },
    })
}

fn calendar_facts_of(body: &str, limit: i64) -> Result<Vec<CalendarLeadFact>, CrmError> {
    let bad = || CrmError::Unavailable("malformed CRM calendar leads in CRM response".into());
    let data = data_of(body)?;
    let rows = data.as_array().ok_or_else(bad)?;
    if rows.len() as i64 > limit {
        return Err(bad());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let fact = calendar_fact_of(row).ok_or_else(bad)?;
        if !seen.insert(fact.id.clone()) {
            return Err(bad());
        }
        out.push(fact);
    }
    Ok(out)
}

fn validate_calendar_query(query: &CalendarLeadFactsQuery) -> Result<(), CrmError> {
    let invalid = || CrmError::Invalid("Use one bounded CRM calendar lead-facts read.".into());
    let scopes = serde_json::to_string(&query.scope_ids).map_err(|_| invalid())?;
    if !valid_case_event_id(&query.company_id)
        || query.branch_id.as_deref().is_some_and(|value| !valid_case_event_id(value))
        || query
            .department_id
            .as_deref()
            .is_some_and(|value| !valid_case_event_id(value))
        || scopes.is_empty()
        || scopes.encode_utf16().count() > 2_048
        || query.scope_ids.len() > 1_024
        || !query.scope_ids.iter().all(|id| valid_case_event_id(id))
        || !valid_case_event_id(&query.from)
        || !valid_case_event_id(&query.to)
        || !matches!(query.mode.as_str(), "mine" | "team")
        || !valid_case_event_id(&query.user_id)
        || query
            .person_id
            .as_deref()
            .is_some_and(|value| !valid_case_event_id(value))
        || !valid_history_text(&query.search)
        || !(0..=1_000_000).contains(&query.limit)
    {
        return Err(invalid());
    }
    Ok(())
}

fn calendar_suffix_of(query: &CalendarLeadFactsQuery) -> Result<String, CrmError> {
    validate_calendar_query(query)?;
    let scopes = serde_json::to_string(&query.scope_ids)
        .map_err(|_| CrmError::Invalid("Use one bounded CRM calendar lead-facts read.".into()))?;
    let mut parts = vec![format!("company={}", escape(&query.company_id))];
    if let Some(value) = &query.branch_id {
        parts.push(format!("branch={}", escape(value)));
    }
    if let Some(value) = &query.department_id {
        parts.push(format!("department={}", escape(value)));
    }
    parts.push(format!("scopes={}", escape(&scopes)));
    parts.push(format!("from={}", escape(&query.from)));
    parts.push(format!("to={}", escape(&query.to)));
    parts.push(format!("mode={}", escape(&query.mode)));
    parts.push(format!("user={}", escape(&query.user_id)));
    if let Some(value) = &query.person_id {
        parts.push(format!("person={}", escape(value)));
    }
    parts.push(format!("search={}", escape(&query.search)));
    parts.push(format!("limit={}", query.limit));
    Ok(format!("/calendar-lead-facts?{}", parts.join("&")))
}

const PROJECTION_CUSTOMERS_LIMIT: usize = 8_192;
const PROJECTION_CUSTOMERS_COUNT_LIMIT: usize = 1_024;
const OPEN_OPPORTUNITIES_LIMIT: usize = 30;

fn projection_invalid() -> CrmError {
    CrmError::Invalid("Use one bounded CRM sales-projection read.".into())
}

fn validate_projection_scope(
    company_id: &str,
    branch_id: &Option<String>,
    department_id: &Option<String>,
) -> Result<(), CrmError> {
    if !valid_case_event_id(company_id)
        || branch_id.as_deref().is_some_and(|value| !valid_case_event_id(value))
        || department_id
            .as_deref()
            .is_some_and(|value| !valid_case_event_id(value))
    {
        return Err(projection_invalid());
    }
    Ok(())
}

fn validate_opportunity_counts(query: &OpportunityCountsQuery) -> Result<(), CrmError> {
    validate_projection_scope(&query.company_id, &query.branch_id, &query.department_id)?;
    let joined = query.customer_ids.join(",");
    if query.customer_ids.is_empty()
        || query.customer_ids.len() > PROJECTION_CUSTOMERS_COUNT_LIMIT
        || joined.encode_utf16().count() > PROJECTION_CUSTOMERS_LIMIT
        || !query
            .customer_ids
            .iter()
            .all(|id| valid_case_event_id(id) && !id.contains(','))
    {
        return Err(projection_invalid());
    }
    Ok(())
}

fn validate_open_opportunities(query: &OpenOpportunitiesQuery) -> Result<(), CrmError> {
    validate_projection_scope(&query.company_id, &query.branch_id, &query.department_id)?;
    if !valid_case_event_id(&query.customer_id) {
        return Err(projection_invalid());
    }
    Ok(())
}

fn projection_scope_parts(
    parts: &mut Vec<String>,
    company_id: &str,
    branch_id: &Option<String>,
    department_id: &Option<String>,
) {
    parts.push(format!("company={}", escape(company_id)));
    if let Some(value) = branch_id {
        parts.push(format!("branch={}", escape(value)));
    }
    if let Some(value) = department_id {
        parts.push(format!("department={}", escape(value)));
    }
}

fn opportunity_counts_suffix(query: &OpportunityCountsQuery) -> Result<String, CrmError> {
    validate_opportunity_counts(query)?;
    let mut parts = Vec::new();
    projection_scope_parts(
        &mut parts,
        &query.company_id,
        &query.branch_id,
        &query.department_id,
    );
    parts.push(format!("customers={}", escape(&query.customer_ids.join(","))));
    Ok(format!(
        "/sales-projection/opportunity-counts?{}",
        parts.join("&")
    ))
}

fn open_opportunities_suffix(query: &OpenOpportunitiesQuery) -> Result<String, CrmError> {
    validate_open_opportunities(query)?;
    let mut parts = Vec::new();
    projection_scope_parts(
        &mut parts,
        &query.company_id,
        &query.branch_id,
        &query.department_id,
    );
    parts.push(format!("customer={}", escape(&query.customer_id)));
    Ok(format!(
        "/sales-projection/open-opportunities?{}",
        parts.join("&")
    ))
}

fn opportunity_count_of(row: &Value) -> Option<OpportunityCount> {
    if !exact_keys(row, &["customer_id", "count"]) {
        return None;
    }
    let customer_id = row.get("customer_id")?.as_str()?;
    let count = row.get("count")?.as_i64()?;
    if !valid_case_event_id(customer_id) || count < 0 {
        return None;
    }
    Some(OpportunityCount {
        customer_id: customer_id.to_owned(),
        count,
    })
}

fn opportunity_counts_of(
    body: &str,
    requested: &[String],
) -> Result<Vec<OpportunityCount>, CrmError> {
    let bad = || CrmError::Unavailable("malformed CRM opportunity counts in CRM response".into());
    let data = data_of(body)?;
    let rows = data.as_array().ok_or_else(bad)?;
    if rows.len() > requested.len() {
        return Err(bad());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let count = opportunity_count_of(row).ok_or_else(bad)?;
        if !requested.iter().any(|id| id == &count.customer_id)
            || !seen.insert(count.customer_id.clone())
        {
            return Err(bad());
        }
        out.push(count);
    }
    Ok(out)
}

fn open_opportunity_of(row: &Value) -> Option<OpenOpportunity> {
    if !exact_keys(
        row,
        &[
            "id",
            "title",
            "due_date",
            "stage",
            "close_date",
            "expected_minor",
            "currency",
        ],
    ) {
        return None;
    }
    let id = row.get("id")?.as_str()?;
    let title = row.get("title")?.as_str()?;
    let due_date = row.get("due_date")?.as_str()?;
    let stage = row.get("stage")?.as_str()?;
    let close_date = row.get("close_date")?.as_str()?;
    let expected_minor = row.get("expected_minor")?.as_i64()?;
    let currency = row.get("currency")?.as_str()?;
    if !valid_case_event_id(id)
        || !valid_history_text(title)
        || !valid_case_event_id(due_date)
        || !valid_case_event_id(stage)
        || !valid_case_event_id(close_date)
        || expected_minor < 0
        || !valid_case_event_id(currency)
    {
        return None;
    }
    Some(OpenOpportunity {
        id: id.to_owned(),
        title: title.to_owned(),
        due_date: due_date.to_owned(),
        stage: stage.to_owned(),
        close_date: close_date.to_owned(),
        expected_minor,
        currency: currency.to_owned(),
    })
}

fn open_opportunities_of(body: &str) -> Result<Vec<OpenOpportunity>, CrmError> {
    let bad =
        || CrmError::Unavailable("malformed CRM open opportunities in CRM response".into());
    let data = data_of(body)?;
    let rows = data.as_array().ok_or_else(bad)?;
    if rows.len() > OPEN_OPPORTUNITIES_LIMIT {
        return Err(bad());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let opportunity = open_opportunity_of(row).ok_or_else(bad)?;
        if !seen.insert(opportunity.id.clone()) {
            return Err(bad());
        }
        out.push(opportunity);
    }
    Ok(out)
}

const ATTACHMENT_QUERY_LIMIT: usize = 2_048;

fn attachment_invalid() -> CrmError {
    CrmError::Invalid("Use one bounded CRM attachment-policy read.".into())
}

fn attachment_bad() -> CrmError {
    CrmError::Unavailable("malformed CRM attachment policy in CRM response".into())
}

fn validate_attachment_account(query: &AttachmentAccountQuery) -> Result<(), CrmError> {
    if !valid_case_event_id(&query.target_id)
        || !valid_case_event_id(&query.company_id)
        || !valid_case_event_id(&query.user_id)
        || query
            .branch_id
            .as_deref()
            .is_some_and(|value| !valid_case_event_id(value))
        || query
            .department_id
            .as_deref()
            .is_some_and(|value| !valid_case_event_id(value))
    {
        return Err(attachment_invalid());
    }
    Ok(())
}

fn validate_attachment_opportunity(query: &AttachmentOpportunityQuery) -> Result<(), CrmError> {
    if !valid_case_event_id(&query.target_id)
        || !valid_case_event_id(&query.company_id)
        || query
            .branch_id
            .as_deref()
            .is_some_and(|value| !valid_case_event_id(value))
        || query
            .department_id
            .as_deref()
            .is_some_and(|value| !valid_case_event_id(value))
    {
        return Err(attachment_invalid());
    }
    Ok(())
}

fn attachment_account_suffix(query: &AttachmentAccountQuery) -> Result<String, CrmError> {
    validate_attachment_account(query)?;
    let mut parts = vec![
        format!("id={}", escape(&query.target_id)),
        format!("company={}", escape(&query.company_id)),
        format!("user={}", escape(&query.user_id)),
    ];
    if let Some(value) = &query.branch_id {
        parts.push(format!("branch={}", escape(value)));
    }
    if let Some(value) = &query.department_id {
        parts.push(format!("department={}", escape(value)));
    }
    let joined = parts.join("&");
    if joined.chars().count() > ATTACHMENT_QUERY_LIMIT {
        return Err(attachment_invalid());
    }
    Ok(format!("/attachment-policy/account?{joined}"))
}

fn attachment_opportunity_suffix(query: &AttachmentOpportunityQuery) -> Result<String, CrmError> {
    validate_attachment_opportunity(query)?;
    let mut parts = vec![
        format!("id={}", escape(&query.target_id)),
        format!("company={}", escape(&query.company_id)),
    ];
    if let Some(value) = &query.branch_id {
        parts.push(format!("branch={}", escape(value)));
    }
    if let Some(value) = &query.department_id {
        parts.push(format!("department={}", escape(value)));
    }
    let joined = parts.join("&");
    if joined.chars().count() > ATTACHMENT_QUERY_LIMIT {
        return Err(attachment_invalid());
    }
    Ok(format!("/attachment-policy/opportunity?{joined}"))
}

fn attachment_account_of(
    data: &Value,
    wanted_company: &str,
) -> Result<Option<AttachmentAccountPolicy>, CrmError> {
    if data.is_null() {
        return Ok(None);
    }
    if !exact_keys(data, &["company_id", "version"]) {
        return Err(attachment_bad());
    }
    let company_id = data
        .get("company_id")
        .and_then(Value::as_str)
        .filter(|value| valid_case_event_id(value));
    let version = data.get("version").and_then(Value::as_i64);
    match (company_id, version) {
        (Some(company_id), Some(version))
            if version >= 0 && company_id == wanted_company =>
        {
            Ok(Some(AttachmentAccountPolicy {
                company_id: company_id.to_owned(),
                version,
            }))
        }
        _ => Err(attachment_bad()),
    }
}

fn attachment_opportunity_of(
    data: &Value,
    wanted_company: &str,
    wanted_branch: Option<&str>,
    wanted_department: Option<&str>,
) -> Result<Option<AttachmentOpportunityPolicy>, CrmError> {
    if data.is_null() {
        return Ok(None);
    }
    if !exact_keys(
        data,
        &[
            "company_id",
            "branch_id",
            "department_id",
            "owner_id",
            "version",
            "owner_eligible",
        ],
    ) {
        return Err(attachment_bad());
    }
    let text = |key: &str| {
        data.get(key)
            .and_then(Value::as_str)
            .filter(|value| valid_case_event_id(value))
            .map(str::to_owned)
    };
    let department_id = match data.get("department_id") {
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) if valid_case_event_id(value) => {
            Some(Some(value.clone()))
        }
        _ => None,
    };
    let version = data.get("version").and_then(Value::as_i64);
    let owner_eligible = data.get("owner_eligible").and_then(Value::as_i64);
    match (
        text("company_id"),
        text("branch_id"),
        department_id,
        text("owner_id"),
        version,
        owner_eligible,
    ) {
        (
            Some(company_id),
            Some(branch_id),
            Some(department_id),
            Some(owner_id),
            Some(version),
            Some(eligible),
        ) if version >= 0
            && matches!(eligible, 0 | 1)
            && company_id == wanted_company
            && wanted_branch.is_none_or(|want| branch_id == want)
            && wanted_department
                .is_none_or(|want| department_id.as_deref() == Some(want)) =>
        {
            Ok(Some(AttachmentOpportunityPolicy {
                company_id,
                branch_id,
                department_id,
                owner_id,
                version,
                owner_eligible: eligible == 1,
            }))
        }
        _ => Err(attachment_bad()),
    }
}

fn minor_of(row: &Value) -> Option<i64> {
    row.get("expected_minor").and_then(Value::as_i64).or_else(|| {
        row.get("expected_minor")
            .and_then(Value::as_str)
            .and_then(|value| value.trim().parse::<i64>().ok())
    })
}

fn lead_of(row: &Value) -> Option<Lead> {
    let id = row.get("id")?.as_str()?.to_owned();
    let stage = text_of(row, &["stage"]);
    let state = if stage.is_empty() {
        text_of(row, &["status", "state"])
    } else {
        stage
    };
    Some(Lead {
        id,
        title: text_of(row, &["title"]),
        contact_name: text_of(row, &["contact_name", "contactName"]),
        state,
        owner_name: text_of(row, &["owner_name", "ownerName"]),
        customer_name: text_of(row, &["customer_name", "customerName"]),
        expected_minor: minor_of(row),
        currency: text_of(row, &["currency"]),
        due_date: text_of(row, &["due_date", "dueDate"]),
        close_date: text_of(row, &["close_date", "closeDate"]),
    })
}

fn activity_of(row: &Value) -> Option<Activity> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Activity {
        id,
        lead_title: text_of(row, &["lead_title"]),
        subject: text_of(row, &["subject"]),
        kind: text_of(row, &["activity_type", "type"]),
        owner_name: text_of(row, &["owner_name", "ownerName"]),
        due_date: text_of(row, &["due_date", "dueDate"]),
        state: text_of(row, &["status", "state"]),
        outcome: text_of(row, &["outcome"]),
    })
}

fn data_of(body: &str) -> Result<Value, CrmError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| CrmError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| CrmError::Unavailable("missing data envelope".into()))
}

fn items_of(data: &Value) -> Result<&Vec<Value>, CrmError> {
    data.get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| CrmError::Unavailable("missing items in CRM response".into()))
}

fn lead_page_of(data: &Value) -> Result<LeadPage, CrmError> {
    let malformed = || CrmError::Unavailable("malformed lead page in CRM response".into());
    let rows = items_of(data)?;
    if rows.len() > LEAD_PAGE_LIMIT {
        return Err(malformed());
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut items = Vec::new();
    for row in rows {
        let lead = lead_of(row)
            .filter(|lead| !lead.id.is_empty())
            .ok_or_else(|| {
                CrmError::Unavailable("malformed lead row in CRM response".into())
            })?;
        if !seen.insert(lead.id.clone()) {
            return Err(CrmError::Unavailable(
                "duplicate lead in CRM response".into(),
            ));
        }
        items.push(lead);
    }
    let next_cursor = match data.get("nextCursor") {
        Some(Value::Null) => None,
        Some(Value::String(cursor))
            if !cursor.is_empty() && cursor.chars().count() <= LEAD_CURSOR_LIMIT =>
        {
            Some(cursor.clone())
        }
        _ => return Err(malformed()),
    };
    let has_more = data
        .get("hasMore")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    if has_more != next_cursor.is_some() {
        return Err(malformed());
    }
    Ok(LeadPage { items, next_cursor })
}

impl<T: Transport + Send + Sync> CrmPort for HttpCrmPort<T> {
    fn list_leads<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, LeadPage> {
        Box::pin(async move {
            let suffix = format!("/leads{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            lead_page_of(&data)
        })
    }

    fn list_leads_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        stage: Option<&'a str>,
    ) -> Fut<'a, LeadPage> {
        Box::pin(async move {
            let search = search.trim();
            validate_lead_list(search, stage, cursor)?;
            let mut parts: Vec<String> = Vec::new();
            if !search.is_empty() {
                parts.push(format!("q={}", escape(search)));
            }
            if let Some(stage) = stage {
                if !stage.is_empty() {
                    parts.push(format!("stage={}", escape(stage)));
                }
            }
            if let Some(cursor) = cursor {
                parts.push(format!("cursor={}", escape(cursor)));
            }
            let suffix = if parts.is_empty() {
                "/leads".to_owned()
            } else {
                format!("/leads?{}", parts.join("&"))
            };
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            lead_page_of(&data)
        })
    }

    fn get_lead<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Lead>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            let Some(row) = self.workspace_row(id)? else {
                return Ok(None);
            };
            match lead_of(&row) {
                Some(lead) if lead.id == id => Ok(Some(lead)),
                _ => Err(CrmError::Unavailable(
                    "malformed lead row in CRM response".into(),
                )),
            }
        })
    }

    fn get_opportunity<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Opportunity>> {
        Box::pin(async move {
            Ok(self.opportunity_workspace(id).await?.map(|(record, _)| record))
        })
    }

    fn opportunity_workspace<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<(Opportunity, Option<PurchaseContext>)>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            let Some(data) = self.workspace_data(id)? else {
                return Ok(None);
            };
            let row = data
                .get("row")
                .filter(|value| value.is_object())
                .cloned()
                .ok_or_else(|| {
                    CrmError::Unavailable("missing lead row in CRM response".into())
                })?;
            match opportunity_of(&row) {
                Some(mut opportunity) if opportunity.lead_id == id => {
                    opportunity.linked_sales = linked_sales_of(&data);
                    opportunity.quotes = quotes_of(&data);
                    opportunity.can_act = data.get("canAct").and_then(Value::as_bool);
                    opportunity.can_manage =
                        data.get("canManage").and_then(Value::as_bool);
                    opportunity.customers = customers_of(&data);
                    opportunity.recipients = recipients_of(&data);
                    opportunity.company_currency =
                        text_of(&data, &["companyCurrency", "company_currency"]);
                    Ok(Some((opportunity, Some(purchase_context_of(&data)?))))
                }
                _ => Err(CrmError::Unavailable(
                    "malformed lead row in CRM response".into(),
                )),
            }
        })
    }

    fn change_opportunity<'a>(
        &'a self,
        lead_id: &'a str,
        change: &'a OpportunityChange,
    ) -> Fut<'a, OpportunityReceipt> {
        Box::pin(async move {
            if lead_id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            validate_change(change)?;
            let trimmed = |value: &Option<String>| {
                value.as_ref().map(|text| text.trim().to_owned())
            };
            let loss_reason = canonical_loss(change);
            let loss_reason = if loss_reason.is_empty() {
                None
            } else {
                Some(loss_reason.as_str())
            };
            let body = serde_json::json!({
                "action": change.action,
                "expectedVersion": change.expected_version,
                "leadVersion": change.lead_version,
                "quoteId": trimmed(&change.quote_id),
                "quoteVersion": change.quote_version,
                "lossReason": loss_reason,
                "salesId": trimmed(&change.sales_id),
                "salesVersion": change.sales_version,
                "reservationId": trimmed(&change.reservation_id),
                "propertyId": trimmed(&change.property_id),
                "reason": change.reason.trim(),
            })
            .to_string();
            let key = command_key(lead_id, change);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let suffix = format!("/leads/{}/opportunity/changes", escape(lead_id));
            let reply = self.post(&suffix, &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = receipt_of(&root)?;
            if !opportunity_receipt_matches(&receipt, lead_id, change) {
                return Err(CrmError::Unavailable(
                    "mismatched opportunity receipt in CRM response".into(),
                ));
            }
            let confirmed = self
                .workspace_data(lead_id)
                .ok()
                .flatten()
                .and_then(|data| data.get("row").and_then(opportunity_of))
                .is_some_and(|current| opportunity_readback_matches(&receipt, lead_id, change, &current));
            if !confirmed {
                return Err(CrmError::Unavailable(
                    "opportunity change outcome is unknown; reload the record before retrying"
                        .into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn qualify_lead<'a>(
        &'a self,
        lead_id: &'a str,
        qualify: &'a LeadQualify,
    ) -> Fut<'a, LeadQualifyReceipt> {
        Box::pin(async move {
            if lead_id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            validate_qualify(qualify)?;
            let body = serde_json::json!({
                "action": "qualify",
                "expectedVersion": qualify.expected_version,
                "customerId": qualify.customer_id.trim(),
                "expectedValue": qualify.expected_value.trim(),
                "closeDate": qualify.close_date.trim(),
                "reason": qualify.reason.trim(),
            })
            .to_string();
            let key = qualify_key(lead_id, qualify);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let suffix = format!("/leads/{}/changes", escape(lead_id));
            let reply = self.post(&suffix, &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = qualify_receipt_of(&root)?;
            if !qualify_receipt_matches(&receipt, lead_id, qualify) {
                return Err(CrmError::Unavailable(
                    "mismatched lead qualify receipt in CRM response".into(),
                ));
            }
            let confirmed = self
                .workspace_data(lead_id)
                .ok()
                .flatten()
                .and_then(|data| data.get("row").and_then(opportunity_of))
                .is_some_and(|current| {
                    qualify_creation_readback_matches(&receipt, lead_id, qualify, &current)
                });
            if !confirmed {
                return Err(CrmError::Unavailable(
                    "lead qualification outcome is unknown; reload the record before retrying"
                        .into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn reassign_lead<'a>(
        &'a self,
        lead_id: &'a str,
        reassign: &'a LeadReassign,
    ) -> Fut<'a, LeadReassignReceipt> {
        Box::pin(async move {
            if lead_id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            validate_reassign(reassign)?;
            let body = serde_json::json!({
                "action": "reassign",
                "expectedVersion": reassign.expected_version,
                "ownerId": reassign.owner_id.trim(),
                "dueDate": reassign.due_date.trim(),
                "reason": reassign.reason.trim(),
            })
            .to_string();
            let key = reassign_key(lead_id, reassign);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let suffix = format!("/leads/{}/changes", escape(lead_id));
            let reply = self.post(&suffix, &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = reassign_receipt_of(&root)?;
            if !reassign_receipt_matches(&receipt, lead_id, reassign) {
                return Err(CrmError::Unavailable(
                    "mismatched lead reassign receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn change_lead_state<'a>(
        &'a self,
        lead_id: &'a str,
        change: &'a LeadStateChange,
    ) -> Fut<'a, LeadStateReceipt> {
        Box::pin(async move {
            if lead_id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            validate_lead_state(change)?;
            let body = serde_json::json!({
                "action": change.action.trim(),
                "expectedVersion": change.expected_version,
                "reason": change.reason.trim(),
            })
            .to_string();
            let key = lead_state_key(lead_id, change);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let suffix = format!("/leads/{}/changes", escape(lead_id));
            let reply = self.post(&suffix, &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = lead_state_receipt_of(&root)?;
            if !lead_state_receipt_matches(&receipt, lead_id, change) {
                return Err(CrmError::Unavailable(
                    "mismatched lead state receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn get_capture_context<'a>(&'a self) -> Fut<'a, CaptureContext> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            capture_context_of(&data)
        })
    }

    fn create_lead<'a>(&'a self, create: &'a LeadCreate) -> Fut<'a, LeadCreateReceipt> {
        Box::pin(async move {
            validate_lead_create(create)?;
            let mut body = serde_json::json!({
                "branchId": create.branch_id.trim(),
                "title": create.title.trim(),
                "contactName": create.contact_name.trim(),
                "contactDetail": create.contact_detail.trim(),
                "source": create.source.trim(),
                "brief": create.brief.trim(),
                "dueDate": create.due_date.trim(),
            });
            let object = body.as_object_mut().expect("lead create body");
            if let Some(evidence) = &create.source_evidence {
                object.insert(
                    "sourceEvidence".to_owned(),
                    Value::String(evidence.trim().to_owned()),
                );
            }
            if let Some(campaign_id) = &create.campaign_id {
                object.insert(
                    "campaignId".to_owned(),
                    Value::String(campaign_id.trim().to_owned()),
                );
            }
            if let Some(account_id) = &create.account_id {
                object.insert(
                    "accountId".to_owned(),
                    Value::String(account_id.trim().to_owned()),
                );
            }
            if let Some(contact_id) = &create.contact_id {
                object.insert(
                    "contactId".to_owned(),
                    Value::String(contact_id.trim().to_owned()),
                );
            }
            let body = body.to_string();
            let key = lead_create_key(create);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let reply = self.post("/leads", &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = lead_create_receipt_of(&root)?;
            if !lead_create_receipt_matches(&receipt, create) {
                return Err(CrmError::Unavailable(
                    "mismatched lead receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn list_activities<'a>(&'a self, lead_id: &'a str) -> Fut<'a, ActivityPage> {
        Box::pin(async move {
            if lead_id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            let suffix = format!("/activities?leadId={}", escape(lead_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let lead = data
                .get("lead")
                .filter(|value| value.is_object())
                .ok_or_else(|| {
                    CrmError::Unavailable("malformed activity workspace in CRM response".into())
                })?;
            let workspace_lead = text_of(lead, &["id"]);
            if workspace_lead != lead_id {
                return Err(CrmError::Unavailable(
                    "malformed activity workspace in CRM response".into(),
                ));
            }
            let mut seen: BTreeSet<String> = BTreeSet::new();
            let mut items = Vec::new();
            for row in items_of(&data)? {
                if text_of(row, &["lead_id", "leadId"]) != workspace_lead {
                    return Err(CrmError::Unavailable(
                        "malformed activity workspace in CRM response".into(),
                    ));
                }
                let Some(activity) = activity_of(row) else {
                    continue;
                };
                if !seen.insert(activity.id.clone()) {
                    return Err(CrmError::Unavailable(
                        "duplicate activity in CRM response".into(),
                    ));
                }
                items.push(activity);
            }
            Ok(ActivityPage { items })
        })
    }

    fn get_activity_context<'a>(&'a self, lead_id: &'a str) -> Fut<'a, Option<ActivityContext>> {
        Box::pin(async move {
            if lead_id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            let suffix = format!("/activities?leadId={}", escape(lead_id));
            let Some(reply) = self.get_opt(&suffix, &["CRM_LEAD_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            match activity_context_of(&data) {
                Some(context) if context.lead_id == lead_id => Ok(Some(context)),
                _ => Err(CrmError::Unavailable(
                    "malformed activity workspace in CRM response".into(),
                )),
            }
        })
    }

    fn create_activity<'a>(&'a self, create: &'a ActivityCreate) -> Fut<'a, ActivityReceipt> {
        Box::pin(async move {
            validate_activity(create)?;
            let body = serde_json::json!({
                "leadId": create.lead_id,
                "expectedVersion": create.expected_version,
                "activityType": create.activity_type,
                "subject": create.subject.trim(),
                "details": create.details.trim(),
                "ownerId": create.owner_id,
                "dueDate": create.due_date,
            })
            .to_string();
            let key = activity_key(create);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let reply = self.post("/activities", &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = activity_receipt_of(&root)?;
            if !activity_create_receipt_matches(&receipt, create) {
                return Err(CrmError::Unavailable(
                    "mismatched activity receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn get_activity_change_context<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<ActivityChangeContext>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(CrmError::Invalid("activity id is required".into()));
            }
            let Some(lead_id) = self.collaboration_lead(id)? else {
                return Ok(None);
            };
            let suffix = format!("/activities?leadId={}", escape(&lead_id));
            let Some(reply) = self.get_opt(&suffix, &["CRM_LEAD_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let Some(row) = self.activity_row(
                &data,
                &lead_id,
                id,
                "duplicate activity in CRM activity response",
            )? else {
                return Err(CrmError::Unavailable(
                    "missing activity in CRM activity response".into(),
                ));
            };
            match activity_change_context_of(row) {
                Some(context) if context.activity_id == id => Ok(Some(context)),
                _ => Err(CrmError::Unavailable(
                    "missing activity in CRM activity response".into(),
                )),
            }
        })
    }

    fn change_activity<'a>(
        &'a self,
        activity_id: &'a str,
        change: &'a ActivityChange,
    ) -> Fut<'a, ActivityReceipt> {
        Box::pin(async move {
            if activity_id.is_empty() {
                return Err(CrmError::Invalid("activity id is required".into()));
            }
            validate_activity_change(change)?;
            let body = serde_json::json!({
                "action": change.action,
                "expectedVersion": change.expected_version,
                "reason": change.reason.trim(),
            })
            .to_string();
            let key = activity_change_key(activity_id, change);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let suffix = format!("/activities/{}/changes", escape(activity_id));
            let reply = self.post(&suffix, &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = activity_receipt_of(&root)?;
            if !activity_change_receipt_matches(&receipt, activity_id, change) {
                return Err(CrmError::Unavailable(
                    "mismatched activity change receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn get_activity_reassign_context<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<ActivityReassignContext>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(CrmError::Invalid("activity id is required".into()));
            }
            let Some(lead_id) = self.collaboration_lead(id)? else {
                return Ok(None);
            };
            let suffix = format!("/activities?leadId={}", escape(&lead_id));
            let Some(reply) = self.get_opt(&suffix, &["CRM_LEAD_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let Some(row) = self.activity_row(
                &data,
                &lead_id,
                id,
                "duplicate activity in CRM activity response",
            )? else {
                return Err(CrmError::Unavailable(
                    "missing activity in CRM activity response".into(),
                ));
            };
            match activity_reassign_context_of(row, recipients_of(&data)) {
                Some(context) if context.activity_id == id => Ok(Some(context)),
                _ => Err(CrmError::Unavailable(
                    "missing activity in CRM activity response".into(),
                )),
            }
        })
    }

    fn reassign_activity<'a>(
        &'a self,
        activity_id: &'a str,
        reassign: &'a ActivityReassign,
    ) -> Fut<'a, ActivityReceipt> {
        Box::pin(async move {
            if activity_id.is_empty() {
                return Err(CrmError::Invalid("activity id is required".into()));
            }
            validate_activity_reassign(reassign)?;
            let body = serde_json::json!({
                "action": "reassign",
                "expectedVersion": reassign.expected_version,
                "ownerId": reassign.owner_id.trim(),
                "dueDate": reassign.due_date.trim(),
                "reason": reassign.reason.trim(),
            })
            .to_string();
            let key = activity_reassign_key(activity_id, reassign);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let suffix = format!("/activities/{}/changes", escape(activity_id));
            let reply = self.post(&suffix, &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = activity_receipt_of(&root)?;
            if !activity_reassign_receipt_matches(&receipt, activity_id, reassign) {
                return Err(CrmError::Unavailable(
                    "mismatched activity reassign receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn get_activity<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Activity>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(CrmError::Invalid("activity id is required".into()));
            }
            let Some(lead_id) = self.collaboration_lead(id)? else {
                return Ok(None);
            };
            let suffix = format!("/activities?leadId={}", escape(&lead_id));
            let Some(reply) = self.get_opt(&suffix, &["CRM_LEAD_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let Some(row) = self.activity_row(
                &data,
                &lead_id,
                id,
                "duplicate activity in CRM response",
            )? else {
                return Ok(None);
            };
            Ok(activity_of(row))
        })
    }

    fn get_identities<'a>(&'a self) -> Fut<'a, Identities> {
        Box::pin(async move {
            let reply = self.get("/identities")?;
            let data = data_of(&reply.body)?;
            identities_of(&data)
        })
    }

    fn create_identity_account<'a>(
        &'a self,
        create: &'a IdentityAccountCreate,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            validate_identity_account(create)?;
            let body = serde_json::json!({
                "action": "create-account",
                "kind": create.kind.trim(),
                "name": create.name.trim(),
            })
            .to_string();
            let key = identity_account_key(create);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let reply = self.post("/identity/changes", &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = identity_receipt_of(&root)?;
            if !identity_account_receipt_matches(&receipt, create) {
                return Err(CrmError::Unavailable(
                    "mismatched identity account receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn create_identity_contact<'a>(
        &'a self,
        create: &'a IdentityContactCreate,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            validate_identity_contact(create)?;
            let body = serde_json::json!({
                "action": "create-contact",
                "accountId": create.account_id.trim(),
                "name": create.name.trim(),
                "detail": create.detail.trim(),
            })
            .to_string();
            let key = identity_contact_key(create);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let reply = self.post("/identity/changes", &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = identity_receipt_of(&root)?;
            if !identity_contact_receipt_matches(&receipt, create) {
                return Err(CrmError::Unavailable(
                    "mismatched identity contact receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn link_identity_finance<'a>(
        &'a self,
        link: &'a IdentityLinkFinance,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            validate_identity_link_finance(link)?;
            let body = serde_json::json!({
                "action": "link-finance",
                "accountId": link.account_id.trim(),
                "customerId": link.customer_id.trim(),
                "expectedVersion": link.expected_version,
                "evidence": link.evidence.trim(),
            })
            .to_string();
            let key = identity_link_finance_key(link);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let reply = self.post("/identity/changes", &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = identity_receipt_of(&root)?;
            if !identity_link_finance_receipt_matches(&receipt, link) {
                return Err(CrmError::Unavailable(
                    "mismatched identity link receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn link_identity_guest<'a>(
        &'a self,
        link: &'a IdentityLinkGuest,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            validate_identity_link_guest(link)?;
            let mut body = serde_json::json!({
                "action": "link-guest",
                "contactId": link.contact_id.trim(),
                "guestId": link.guest_id.trim(),
                "propertyId": link.property_id.trim(),
                "evidence": link.evidence.trim(),
            });
            if let Some(evidence) = &link.sharing_evidence {
                body.as_object_mut()
                    .expect("identity link body")
                    .insert(
                        "sharingEvidence".to_owned(),
                        Value::String(evidence.trim().to_owned()),
                    );
            }
            let body = body.to_string();
            let key = identity_link_guest_key(link);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let reply = self.post("/identity/changes", &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = identity_receipt_of(&root)?;
            if !identity_link_guest_receipt_matches(&receipt, link) {
                return Err(CrmError::Unavailable(
                    "mismatched identity guest link receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn change_guest_sharing<'a>(
        &'a self,
        change: &'a IdentityGuestSharing,
    ) -> Fut<'a, IdentityReceipt> {
        Box::pin(async move {
            validate_guest_sharing(change)?;
            let body = serde_json::json!({
                "action": "guest-sharing",
                "linkId": change.link_id.trim(),
                "expectedVersion": change.expected_version,
                "state": change.state.trim(),
                "evidence": change.evidence.trim(),
            })
            .to_string();
            let key = guest_sharing_key(change);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let reply = self.post("/identity/changes", &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = identity_receipt_of(&root)?;
            if !guest_sharing_receipt_matches(&receipt, change) {
                return Err(CrmError::Unavailable(
                    "mismatched guest sharing receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn get_guest_history<'a>(&'a self, contact_id: &'a str) -> Fut<'a, GuestHistory> {
        Box::pin(async move {
            if !valid_guest_contact_id(contact_id) {
                return Err(CrmError::Invalid("Use a valid contact id.".into()));
            }
            let suffix = format!("?view=guest-history&id={}", escape(contact_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            guest_history_of(&data, contact_id)
        })
    }

    fn get_lead_guest_context<'a>(
        &'a self,
        lead_id: &'a str,
    ) -> Fut<'a, Option<LeadGuestContext>> {
        Box::pin(async move {
            if lead_id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            let Some(data) = self.workspace_data(lead_id)? else {
                return Ok(None);
            };
            let row = data
                .get("row")
                .filter(|value| value.is_object())
                .ok_or_else(|| {
                    CrmError::Unavailable("missing lead row in CRM response".into())
                })?;
            if text_of(row, &["id"]) != lead_id {
                return Err(CrmError::Unavailable(
                    "malformed lead row in CRM response".into(),
                ));
            }
            Ok(Some(LeadGuestContext {
                lead_id: lead_id.to_owned(),
                contact_id: opt_text(row, &["contact_id", "contactId"]),
                can_manage: data.get("canManage").and_then(Value::as_bool),
                candidates: guest_candidates_of(&data),
            }))
        })
    }

    fn get_report<'a>(&'a self, filters: &'a ReportFilters) -> Fut<'a, ReportView> {
        Box::pin(async move {
            let wanted = report_normalized(filters)?;
            let suffix = report_suffix_of(&wanted)?;
            let reply = self.get_root(&suffix)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            report_view_of(&root, &wanted)
        })
    }

    fn get_marketing_report<'a>(
        &'a self,
        filters: &'a ReportFilters,
    ) -> Fut<'a, MarketingReportView> {
        Box::pin(async move {
            let wanted = report_normalized(filters)?;
            let suffix = marketing_report_suffix_of(&wanted)?;
            let reply = self.get_root(&suffix)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            marketing_report_view_of(&root, &wanted)
        })
    }

    fn get_marketing_candidate<'a>(
        &'a self,
        candidate_id: &'a str,
    ) -> Fut<'a, Option<MarketingCandidateDetail>> {
        Box::pin(async move { self.marketing_candidate_detail(candidate_id) })
    }

    fn record_candidate_engagement<'a>(
        &'a self,
        candidate_id: &'a str,
        engagement: &'a CandidateEngagement,
    ) -> Fut<'a, MarketingCandidateReceipt> {
        Box::pin(async move {
            if candidate_id.is_empty() || candidate_id.chars().count() > 200 {
                return Err(CrmError::Invalid("candidate id is required".into()));
            }
            validate_candidate_engagement(engagement)?;
            let body = serde_json::json!({
                "expectedVersion": engagement.expected_version,
                "eventType": engagement.event_type.trim(),
                "channel": engagement.channel.trim(),
                "reason": engagement.reason.trim(),
            })
            .to_string();
            let key = candidate_engagement_key(candidate_id, engagement);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let suffix = format!("/marketing/leads/{}/engagements", escape(candidate_id));
            let reply = self.post_root(&suffix, &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = marketing_candidate_receipt_of(&root)?;
            if !candidate_engagement_receipt_matches(&receipt, candidate_id, engagement) {
                return Err(CrmError::Unavailable(
                    "mismatched marketing candidate engagement receipt in response".into(),
                ));
            }
            let confirmed = self
                .marketing_candidate_detail(candidate_id)
                .ok()
                .flatten()
                .is_some_and(|detail| {
                    detail.candidate.version == receipt.version
                        && detail.candidate.status == "pending"
                        && detail.history.iter().any(|event| {
                            event.version == receipt.version
                                && event.event_type == engagement.event_type.trim()
                                && event.channel == engagement.channel.trim()
                                && event.evidence == engagement.reason.trim()
                        })
                });
            if !confirmed {
                return Err(CrmError::Unavailable(
                    "candidate qualification outcome is unknown; reload the candidate before retrying"
                        .into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn handoff_marketing_candidate<'a>(
        &'a self,
        candidate_id: &'a str,
        handoff: &'a CandidateHandoff,
    ) -> Fut<'a, MarketingCandidateReceipt> {
        Box::pin(async move {
            if candidate_id.is_empty() || candidate_id.chars().count() > 200 {
                return Err(CrmError::Invalid("candidate id is required".into()));
            }
            validate_candidate_handoff(handoff)?;
            let due_date = handoff.due_date.as_deref().unwrap_or("").trim();
            let mut body = serde_json::json!({
                "entity": "candidate",
                "id": candidate_id,
                "action": "handoff",
                "expectedVersion": handoff.expected_version,
                "reason": handoff.reason.trim(),
            });
            if !due_date.is_empty() {
                body["dueDate"] = Value::String(due_date.to_owned());
            }
            let body = body.to_string();
            let key = candidate_handoff_key(candidate_id, handoff);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let reply = self.post_root("/marketing", &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = marketing_candidate_receipt_of(&root)?;
            if !candidate_handoff_receipt_matches(&receipt, candidate_id, handoff) {
                return Err(CrmError::Unavailable(
                    "mismatched marketing candidate handoff receipt in response".into(),
                ));
            }
            let confirmed = self
                .marketing_candidate_detail(candidate_id)
                .ok()
                .flatten()
                .is_some_and(|detail| candidate_handoff_readback_matches(&receipt, &detail));
            if !confirmed {
                return Err(CrmError::Unavailable(
                    "candidate handoff outcome is unknown; reload the candidate before retrying"
                        .into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn get_provider_readiness<'a>(&'a self) -> Fut<'a, ProviderReadinessView> {
        Box::pin(async move {
            let reply = self.get_root("/marketing")?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            provider_readiness_view_of(&root)
        })
    }

    fn create_marketing_asset<'a>(
        &'a self,
        create: &'a MarketingAssetCreate,
    ) -> Fut<'a, MarketingAssetReceipt> {
        Box::pin(async move {
            validate_marketing_asset_create(create)?;
            let body = marketing_asset_body(create).to_string();
            let key = marketing_asset_key(create);
            if !valid_command_key(&key) {
                return Err(CrmError::Invalid("Use a valid idempotency key.".into()));
            }
            let extra = vec![("idempotency-key".to_owned(), key)];
            let reply = self.post_root("/marketing/assets", &body, &extra)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| CrmError::Unavailable(error.to_string()))?;
            let receipt = marketing_asset_receipt_of(&root)?;
            if !marketing_asset_receipt_matches(&receipt, create) {
                return Err(CrmError::Unavailable(
                    "mismatched asset receipt in CRM response".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn get_capture_purchase<'a>(&'a self) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            Ok(Some(purchase_context_of(&data)?))
        })
    }

    fn get_opportunity_purchase<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            let Some(data) = self.workspace_data(id)? else {
                return Ok(None);
            };
            let row = data
                .get("row")
                .filter(|value| value.is_object())
                .ok_or_else(|| {
                    CrmError::Unavailable("missing lead row in CRM response".into())
                })?;
            if text_of(row, &["id"]) != id {
                return Err(CrmError::Unavailable(
                    "malformed lead row in CRM response".into(),
                ));
            }
            Ok(Some(purchase_context_of(&data)?))
        })
    }

    fn get_activity_purchase<'a>(
        &'a self,
        lead_id: &'a str,
    ) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move {
            if lead_id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            self.activity_purchase(lead_id, None)
        })
    }

    fn get_activity_change_purchase<'a>(
        &'a self,
        activity_id: &'a str,
    ) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move {
            if activity_id.is_empty() {
                return Err(CrmError::Invalid("activity id is required".into()));
            }
            let Some(lead_id) = self.collaboration_lead(activity_id)? else {
                return Ok(None);
            };
            self.activity_purchase(&lead_id, Some(activity_id))
        })
    }

    fn get_identities_purchase<'a>(&'a self) -> Fut<'a, Option<PurchaseContext>> {
        Box::pin(async move {
            let reply = self.get("/identities")?;
            let data = data_of(&reply.body)?;
            Ok(Some(purchase_context_of(&data)?))
        })
    }

    fn company_id(&self) -> Option<String> {
        self.context
            .as_ref()
            .map(|context| context.company().to_owned())
    }

    fn user_id(&self) -> Option<String> {
        self.user.clone()
    }

    fn scope_ids(&self) -> Vec<String> {
        self.scopes.clone()
    }

    fn list_case_events<'a>(&'a self, lead_id: &'a str) -> Fut<'a, Vec<CaseEvent>> {
        Box::pin(async move {
            if !valid_case_event_id(lead_id) {
                return Err(CrmError::Invalid("Use a valid lead id.".into()));
            }
            let suffix = format!("/case-events?leadId={}", escape(lead_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            case_events_of(&data, lead_id)
        })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, Vec<WorkEntry>> {
        Box::pin(async move {
            let reply = self.get("/work")?;
            work_entries_of(&reply.body)
        })
    }

    fn list_activity_work<'a>(&'a self) -> Fut<'a, Vec<WorkEntry>> {
        Box::pin(async move {
            let reply = self.get("/activities/work")?;
            let data = data_of(&reply.body)?;
            activity_work_entries_of(&data)
        })
    }

    fn list_calendar_leads<'a>(
        &'a self,
        query: &'a CalendarLeadFactsQuery,
    ) -> Fut<'a, Vec<CalendarLeadFact>> {
        Box::pin(async move {
            let suffix = calendar_suffix_of(query)?;
            let reply = self.get(&suffix)?;
            calendar_facts_of(&reply.body, query.limit)
        })
    }

    fn get_opportunity_counts<'a>(
        &'a self,
        query: &'a OpportunityCountsQuery,
    ) -> Fut<'a, Vec<OpportunityCount>> {
        Box::pin(async move {
            let suffix = opportunity_counts_suffix(query)?;
            let reply = self.get(&suffix)?;
            opportunity_counts_of(&reply.body, &query.customer_ids)
        })
    }

    fn get_open_opportunities<'a>(
        &'a self,
        query: &'a OpenOpportunitiesQuery,
    ) -> Fut<'a, Vec<OpenOpportunity>> {
        Box::pin(async move {
            let suffix = open_opportunities_suffix(query)?;
            let reply = self.get(&suffix)?;
            open_opportunities_of(&reply.body)
        })
    }

    fn get_attachment_account_policy<'a>(
        &'a self,
        query: &'a AttachmentAccountQuery,
    ) -> Fut<'a, Option<AttachmentAccountPolicy>> {
        Box::pin(async move {
            let suffix = attachment_account_suffix(query)?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            attachment_account_of(&data, &query.company_id)
        })
    }

    fn get_attachment_opportunity_policy<'a>(
        &'a self,
        query: &'a AttachmentOpportunityQuery,
    ) -> Fut<'a, Option<AttachmentOpportunityPolicy>> {
        Box::pin(async move {
            let suffix = attachment_opportunity_suffix(query)?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            attachment_opportunity_of(
                &data,
                &query.company_id,
                query.branch_id.as_deref(),
                query.department_id.as_deref(),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::sync::{Arc, Mutex};

    use erpx_client::{Context, Transport, TransportResponse};
    use serde_json::Value;

    use super::{
        ActivityChange, ActivityCreate, ActivityReassign, ActivityReceipt, AttachmentAccountPolicy,
        AttachmentAccountQuery, AttachmentOpportunityPolicy, AttachmentOpportunityQuery,
        CalendarLeadFactsQuery, CrmError, attachment_account_of, attachment_account_suffix,
        attachment_opportunity_of, attachment_opportunity_suffix,
        CrmPort, FetchError, HttpCrmPort, calendar_suffix_of, quotes_of,
        IdentityAccountCreate,
        IdentityContactCreate, IdentityGuestSharing, IdentityLinkFinance, IdentityLinkGuest,
        IdentityReceipt, LeadCreate, LeadCreateReceipt, LeadQualify, LeadQualifyReceipt,
        LeadReassign, LeadReassignReceipt, LeadStateChange, LeadStateReceipt, OpenOpportunitiesQuery,
        OpportunityChange, OpportunityCountsQuery, OpportunityReceipt, open_opportunities_suffix,
        opportunity_counts_suffix, opportunity_of, qualify_creation_readback_matches, qualify_readback_matches,
        activity_change_context_of, activity_change_key, activity_change_receipt_matches,
        activity_reassign_key, activity_reassign_receipt_matches, validate_activity_reassign,
        activity_create_receipt_matches, activity_key, canonical_loss, command_key, guest_sharing_key,
        guest_sharing_receipt_matches, identity_account_key, identity_account_receipt_matches,
        identity_contact_key, identity_contact_receipt_matches, identity_link_finance_key,
        identity_link_finance_receipt_matches, identity_link_guest_key,
        identity_link_guest_receipt_matches, lead_create_key, lead_create_receipt_matches,
        lead_state_key, lead_state_receipt_matches, opportunity_readback_matches,
        opportunity_receipt_matches, qualify_key,
        qualify_receipt_matches, reassign_key, reassign_receipt_matches, valid_command_key,
        case_events_of, valid_case_event_id, valid_expected_value, valid_guest_contact_id,
        validate_activity,
        validate_activity_change, validate_change,
        validate_guest_sharing, validate_lead_state,
        ReportFilters, marketing_report_suffix_of, report_normalized, report_suffix_of,
        validate_identity_account,
        validate_identity_contact, validate_identity_link_finance, validate_identity_link_guest,
        validate_lead_create, validate_lead_list, validate_qualify, validate_reassign,
        PurchaseControls, purchase_context_of,
        MarketingAssetCreate, MarketingAssetReceipt, marketing_asset_body,
        marketing_asset_key, marketing_asset_receipt_matches,
        validate_marketing_asset_create,
        valid_lead_stage_filter, LEAD_SEARCH_LIMIT,
    };

    fn opp(intent: &str) -> OpportunityChange {
        OpportunityChange {
            action: "negotiate".to_owned(),
            expected_version: 1,
            lead_version: 2,
            quote_id: None,
            quote_version: None,
            loss_reason: None,
            sales_id: None,
            sales_version: None,
            reservation_id: None,
            property_id: None,
            reason: "because".to_owned(),
            intent: intent.to_owned(),
        }
    }

    fn act(intent: &str) -> ActivityCreate {
        ActivityCreate {
            lead_id: "lead-1".to_owned(),
            expected_version: 1,
            activity_type: "call".to_owned(),
            subject: "subject".to_owned(),
            details: "details".to_owned(),
            owner_id: "owner-1".to_owned(),
            due_date: "2026-12-31".to_owned(),
            intent: intent.to_owned(),
        }
    }

    #[test]
    fn quotes_parse_only_valid_ids_with_current_versions() {
        let data = serde_json::json!({
            "quotes": [
                {"id": "q1", "number": "QT-1", "version": 3, "state": "approved"},
                {"id": "q2", "number": "QT-2", "version": 0, "state": "approved"},
                {"number": "QT-3", "version": 1},
                {"id": "  ", "number": "QT-4", "version": 1},
                {"id": "q5", "number": "QT-5", "version": "2", "state": "approved"},
            ]
        });
        let quotes = quotes_of(&data);
        assert_eq!(quotes.len(), 2);
        assert_eq!(quotes[0].id, "q1");
        assert_eq!(quotes[0].version, 3);
        assert_eq!(quotes[1].id, "q5");
        assert_eq!(quotes[1].version, 2);
        assert!(quotes_of(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn opp_key_stable_per_intent_and_distinct_for_new_intent() {
        let first = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let replay = first.clone();
        let repeat = opp("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(command_key("lead-1", &first), command_key("lead-1", &replay));
        assert_ne!(
            command_key("lead-1", &first),
            command_key("lead-1", &repeat)
        );
        let key = command_key("lead-1", &first);
        assert!((8..=180).contains(&key.len()));
    }

    #[test]
    fn opp_key_binds_every_body_field() {
        let base = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let key = command_key("lead-1", &base);
        let mut by_action = base.clone();
        by_action.action = "lose".to_owned();
        assert_ne!(command_key("lead-1", &by_action), key);
        let mut by_expected = base.clone();
        by_expected.expected_version = 2;
        assert_ne!(command_key("lead-1", &by_expected), key);
        let mut by_lead_version = base.clone();
        by_lead_version.lead_version = 3;
        assert_ne!(command_key("lead-1", &by_lead_version), key);
        let mut by_quote = base.clone();
        by_quote.quote_id = Some("quote-1".to_owned());
        assert_ne!(command_key("lead-1", &by_quote), key);
        let mut by_quote_version = base.clone();
        by_quote.quote_version = Some(1);
        by_quote_version.quote_version = Some(2);
        assert_ne!(command_key("lead-1", &by_quote_version), key);
        let mut by_loss = base.clone();
        by_loss.loss_reason = Some("price".to_owned());
        assert_ne!(command_key("lead-1", &by_loss), key);
        let mut by_sales = base.clone();
        by_sales.sales_id = Some("sales-1".to_owned());
        assert_ne!(command_key("lead-1", &by_sales), key);
        let mut by_sales_version = base.clone();
        by_sales_version.sales_version = Some(4);
        assert_ne!(command_key("lead-1", &by_sales_version), key);
        let mut by_reservation = base.clone();
        by_reservation.reservation_id = Some("res-1".to_owned());
        assert_ne!(command_key("lead-1", &by_reservation), key);
        let mut by_property = base.clone();
        by_property.property_id = Some("prop-1".to_owned());
        assert_ne!(command_key("lead-1", &by_property), key);
        let mut by_reason = base.clone();
        by_reason.reason = "other reason".to_owned();
        assert_ne!(command_key("lead-1", &by_reason), key);
        let mut padded = base.clone();
        padded.reason = "  because  ".to_owned();
        assert_eq!(command_key("lead-1", &padded), key);
        assert!(valid_command_key(&key));
    }

    #[test]
    fn opp_key_trims_linked_ids_so_padded_replay_matches() {
        let mut win = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        win.action = "win".to_owned();
        win.sales_id = Some("sales-1".to_owned());
        win.sales_version = Some(2);
        let mut padded_win = win.clone();
        padded_win.sales_id = Some("  sales-1  ".to_owned());
        assert_eq!(command_key("lead-1", &padded_win), command_key("lead-1", &win));
        let mut pms = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        pms.action = "win-pms".to_owned();
        pms.reservation_id = Some("res-1".to_owned());
        pms.property_id = Some("prop-1".to_owned());
        let mut padded_pms = pms.clone();
        padded_pms.reservation_id = Some("\tres-1 ".to_owned());
        padded_pms.property_id = Some(" prop-1\n".to_owned());
        assert_eq!(
            command_key("lead-1", &padded_pms),
            command_key("lead-1", &pms)
        );
        let mut quote = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        quote.action = "link-quote".to_owned();
        quote.quote_id = Some("quote-1".to_owned());
        quote.quote_version = Some(1);
        let mut padded_quote = quote.clone();
        padded_quote.quote_id = Some(" quote-1 ".to_owned());
        assert_eq!(
            command_key("lead-1", &padded_quote),
            command_key("lead-1", &quote)
        );
        let mut loss = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        loss.action = "lose".to_owned();
        loss.loss_reason = Some("price".to_owned());
        let mut padded_loss = loss.clone();
        padded_loss.loss_reason = Some(" price ".to_owned());
        assert_eq!(
            command_key("lead-1", &padded_loss),
            command_key("lead-1", &loss)
        );
    }

    #[test]
    fn opp_key_loss_none_matches_owner_other_default() {
        let mut lose_none = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        lose_none.action = "lose".to_owned();
        let mut lose_other = lose_none.clone();
        lose_other.loss_reason = Some("other".to_owned());
        let mut padded_other = lose_none.clone();
        padded_other.loss_reason = Some(" other ".to_owned());
        assert_eq!(
            command_key("lead-1", &lose_none),
            command_key("lead-1", &lose_other)
        );
        assert_eq!(
            command_key("lead-1", &lose_none),
            command_key("lead-1", &padded_other)
        );
        let mut lose_price = lose_none.clone();
        lose_price.loss_reason = Some("price".to_owned());
        assert_ne!(
            command_key("lead-1", &lose_none),
            command_key("lead-1", &lose_price)
        );
        assert_eq!(canonical_loss(&lose_none), "other");
        assert_eq!(canonical_loss(&opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")), "");
    }

    #[test]
    fn validate_change_ids_use_trimmed_server_bounds() {
        let mut win = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        win.action = "win".to_owned();
        win.sales_id = Some(format!("  {}  ", "s".repeat(199)));
        win.sales_version = Some(1);
        assert!(validate_change(&win).is_ok());
        win.sales_id = Some(format!("  {}  ", "s".repeat(201)));
        assert!(validate_change(&win).is_err());
        win.sales_id = Some("sales\u{7f}-1".to_owned());
        assert!(validate_change(&win).is_err());
        let mut pms = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        pms.action = "win-pms".to_owned();
        pms.reservation_id = Some("res\u{1}-1".to_owned());
        pms.property_id = Some("prop-1".to_owned());
        assert!(validate_change(&pms).is_err());
        pms.reservation_id = Some("res-1".to_owned());
        pms.property_id = Some("prop\u{7f}-1".to_owned());
        assert!(validate_change(&pms).is_err());
        pms.property_id = Some("prop-1".to_owned());
        assert!(validate_change(&pms).is_ok());
    }

    #[test]
    fn fetch_error_maps_read_statuses_like_writes() {
        let read = |status: u16| {
            FetchError::Http {
                status,
                code: None,
                message: format!("http {status}"),
            }
            .into_error()
        };
        assert_eq!(read(401), CrmError::Unauthorized);
        assert_eq!(read(403), CrmError::Denied("http 403".to_owned()));
        assert_eq!(read(404), CrmError::NotFound);
        assert_eq!(read(409), CrmError::Conflict("http 409".to_owned()));
        assert_eq!(read(400), CrmError::Invalid("http 400".to_owned()));
        assert_eq!(read(422), CrmError::Invalid("http 422".to_owned()));
        assert_eq!(read(500), CrmError::Unavailable("http 500".to_owned()));
    }

    #[test]
    fn opp_key_hashed_branch_distinguishes_intent() {
        let lead = "l".repeat(200);
        let first = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let repeat = opp("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_ne!(command_key(&lead, &first), command_key(&lead, &repeat));
    }

    #[test]
    fn opp_validate_rejects_bad_intent() {
        assert!(validate_change(&opp("")).is_err());
        assert!(validate_change(&opp("abc")).is_err());
        assert!(validate_change(&opp("bad intent!")).is_err());
        assert!(validate_change(&opp("0123456789abcdef0123456789abcdef")).is_ok());
    }

    #[test]
    fn act_key_stable_per_intent_and_distinct_for_new_intent() {
        let first = act("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let replay = first.clone();
        let repeat = act("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(activity_key(&first), activity_key(&replay));
        assert_ne!(activity_key(&first), activity_key(&repeat));
        assert!(validate_activity(&act("")).is_err());
    }

    #[test]
    fn act_key_hashed_branch_distinguishes_intent() {
        let mut first = act("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        first.subject = "s".repeat(200);
        let mut repeat = act("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        repeat.subject = "s".repeat(200);
        assert_ne!(activity_key(&first), activity_key(&repeat));
    }

    #[test]
    fn opp_key_separator_variants_distinct_and_valid() {
        let first = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_ne!(command_key("lead/1", &first), command_key("lead-1", &first));
        assert!(valid_command_key(&command_key("lead/1", &first)));
    }

    fn acg(intent: &str) -> ActivityChange {
        ActivityChange {
            action: "complete".to_owned(),
            expected_version: 1,
            reason: "reason".to_owned(),
            intent: intent.to_owned(),
        }
    }

    fn acr(intent: &str) -> ActivityReassign {
        ActivityReassign {
            expected_version: 1,
            owner_id: "owner-2".to_owned(),
            due_date: "2027-02-01".to_owned(),
            reason: "reason".to_owned(),
            intent: intent.to_owned(),
        }
    }

    #[test]
    fn acg_key_stable_per_intent_and_distinct_for_new_intent() {
        let first = acg("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let replay = first.clone();
        let repeat = acg("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(
            activity_change_key("act-1", &first),
            activity_change_key("act-1", &replay)
        );
        assert_ne!(
            activity_change_key("act-1", &first),
            activity_change_key("act-1", &repeat)
        );
        let key = activity_change_key("act-1", &first);
        assert!((8..=180).contains(&key.len()));
    }

    #[test]
    fn acg_key_hashed_branch_distinguishes_intent() {
        let mut first = acg("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        first.reason = "r".repeat(200);
        let mut repeat = acg("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        repeat.reason = "r".repeat(200);
        assert_ne!(
            activity_change_key("act-1", &first),
            activity_change_key("act-1", &repeat)
        );
    }

    #[test]
    fn acg_validate_rejects_bad_action_and_intent() {
        let mut reassign = acg("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        reassign.action = "reassign".to_owned();
        assert!(validate_activity_change(&reassign).is_err());
        assert!(validate_activity_change(&acg("")).is_err());
        assert!(validate_activity_change(&acg("abc")).is_err());
        assert!(validate_activity_change(&acg("bad intent!")).is_err());
        assert!(validate_activity_change(&acg(
            "0123456789abcdef0123456789abcdef"
        ))
        .is_ok());
    }

    #[test]
    fn acr_validate_requires_eligible_owner_and_due_date() {
        assert!(validate_activity_reassign(&acr("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        let mut blank = acr("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        blank.owner_id = "  ".to_owned();
        assert!(validate_activity_reassign(&blank).is_err());
        let mut bad_date = acr("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        bad_date.due_date = "2027-02-30".to_owned();
        assert!(validate_activity_reassign(&bad_date).is_err());
        let mut missing_date = acr("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        missing_date.due_date = String::new();
        assert!(validate_activity_reassign(&missing_date).is_err());
    }

    #[test]
    fn acr_key_stable_and_distinct_per_owner() {
        let first = acr("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let replay = first.clone();
        let mut other_owner = acr("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        other_owner.owner_id = "owner-3".to_owned();
        assert_eq!(
            activity_reassign_key("act-1", &first),
            activity_reassign_key("act-1", &replay)
        );
        assert_ne!(
            activity_reassign_key("act-1", &first),
            activity_reassign_key("act-1", &other_owner)
        );
        assert!(valid_command_key(&activity_reassign_key("act-1", &first)));
    }

    #[test]
    fn acr_receipt_matches_open_at_next_version_only() {
        let change = acr("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = ActivityReceipt {
            id: "act-1".to_owned(),
            version: 2,
            status: "open".to_owned(),
        };
        assert!(activity_reassign_receipt_matches(&receipt, "act-1", &change));
        let mut closed = receipt.clone();
        closed.status = "completed".to_owned();
        assert!(!activity_reassign_receipt_matches(&closed, "act-1", &change));
        let mut stale = receipt.clone();
        stale.version = 1;
        assert!(!activity_reassign_receipt_matches(&stale, "act-1", &change));
    }

    #[test]
    fn act_key_separator_variants_distinct_and_valid() {
        let mut first = act("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        first.subject = "a/b".to_owned();
        let mut repeat = act("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        repeat.subject = "a-b".to_owned();
        assert_ne!(activity_key(&first), activity_key(&repeat));
        assert!(valid_command_key(&activity_key(&first)));
    }

    #[test]
    fn change_receipt_matches_only_bound_id_version_and_status() {
        let change = acg("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = ActivityReceipt {
            id: "act-1".to_owned(),
            version: 2,
            status: "completed".to_owned(),
        };
        assert!(activity_change_receipt_matches(&receipt, "act-1", &change));
        assert!(!activity_change_receipt_matches(
            &receipt,
            "act-2",
            &change
        ));
        let mut wrong_version = receipt.clone();
        wrong_version.version = 3;
        assert!(!activity_change_receipt_matches(
            &wrong_version,
            "act-1",
            &change
        ));
        let mut wrong_status = receipt.clone();
        wrong_status.status = "cancelled".to_owned();
        assert!(!activity_change_receipt_matches(
            &wrong_status,
            "act-1",
            &change
        ));
        let mut cancel = change.clone();
        cancel.action = "cancel".to_owned();
        assert!(activity_change_receipt_matches(
            &wrong_status,
            "act-1",
            &cancel
        ));
    }

    #[test]
    fn create_receipt_matches_only_key_derived_id() {
        let create = act("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = ActivityReceipt {
            id: format!("crm-activity-{}", activity_key(&create)),
            version: 1,
            status: "open".to_owned(),
        };
        assert!(activity_create_receipt_matches(&receipt, &create));
        let mut wrong_id = receipt.clone();
        wrong_id.id = "crm-activity-other".to_owned();
        assert!(!activity_create_receipt_matches(&wrong_id, &create));
        let mut wrong_version = receipt.clone();
        wrong_version.version = 2;
        assert!(!activity_create_receipt_matches(
            &wrong_version,
            &create
        ));
    }

    #[test]
    fn opportunity_receipt_matches_only_bound_stage_and_versions() {
        let change = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = OpportunityReceipt {
            id: "lead-1".to_owned(),
            version: 2,
            lead_version: 3,
            stage: "negotiation".to_owned(),
        };
        assert!(opportunity_receipt_matches(&receipt, "lead-1", &change));
        let mut wrong_id = receipt.clone();
        wrong_id.id = "lead-2".to_owned();
        assert!(!opportunity_receipt_matches(&wrong_id, "lead-1", &change));
        let mut wrong_stage = receipt.clone();
        wrong_stage.stage = "won".to_owned();
        assert!(!opportunity_receipt_matches(&wrong_stage, "lead-1", &change));
        let mut wrong_version = receipt.clone();
        wrong_version.version = 3;
        assert!(!opportunity_receipt_matches(&wrong_version, "lead-1", &change));
        let mut wrong_lead = receipt.clone();
        wrong_lead.lead_version = 2;
        assert!(!opportunity_receipt_matches(&wrong_lead, "lead-1", &change));
        let mut reopen = change.clone();
        reopen.action = "reopen".to_owned();
        let mut reopen_receipt = receipt.clone();
        reopen_receipt.stage = "discovery".to_owned();
        assert!(opportunity_receipt_matches(
            &reopen_receipt,
            "lead-1",
            &reopen
        ));
        let mut unknown = change.clone();
        unknown.action = "reassign".to_owned();
        assert!(!opportunity_receipt_matches(&receipt, "lead-1", &unknown));
    }

    #[test]
    fn opportunity_readback_matches_only_the_settled_qualified_row() {
        let mut win = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        win.action = "win".to_owned();
        win.sales_id = Some("sales-1".to_owned());
        win.sales_version = Some(3);
        let receipt = OpportunityReceipt {
            id: "lead-1".to_owned(),
            version: 2,
            lead_version: 3,
            stage: "won".to_owned(),
        };
        let row = |status: &str,
                   stage: &str,
                   sales_id: Option<&str>,
                   sales_version: Option<i64>| {
            opportunity_of(&serde_json::json!({
                "id": "lead-1",
                "status": status,
                "stage": stage,
                "opportunity_id": "opportunity-1",
                "version": 3,
                "opportunity_version": 2,
                "sales_id": sales_id,
                "sales_version": sales_version,
            }))
            .expect("opportunity row")
        };
        let settled = row("qualified", "won", Some("sales-1"), Some(3));
        assert!(opportunity_readback_matches(
            &receipt, "lead-1", &win, &settled
        ));
        let other_sale = row("qualified", "won", Some("sales-2"), Some(3));
        assert!(!opportunity_readback_matches(
            &receipt, "lead-1", &win, &other_sale
        ));
        let stale_sale = row("qualified", "won", Some("sales-1"), Some(4));
        assert!(!opportunity_readback_matches(
            &receipt, "lead-1", &win, &stale_sale
        ));
        let unqualified = row("open", "won", Some("sales-1"), Some(3));
        assert!(!opportunity_readback_matches(
            &receipt, "lead-1", &win, &unqualified
        ));
        let mut lose = opp("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        lose.action = "lose".to_owned();
        let lost_receipt = OpportunityReceipt {
            id: "lead-1".to_owned(),
            version: 2,
            lead_version: 3,
            stage: "lost".to_owned(),
        };
        let lost = row("qualified", "lost", None, None);
        assert!(opportunity_readback_matches(
            &lost_receipt, "lead-1", &lose, &lost
        ));
        let mut pms = opp("cccccccccccccccccccccccccccccccc");
        pms.action = "win-pms".to_owned();
        pms.reservation_id = Some("reservation-1".to_owned());
        pms.property_id = Some("property-1".to_owned());
        let pms_row = |reservation_id: Option<&str>, property_id: Option<&str>| {
            opportunity_of(&serde_json::json!({
                "id": "lead-1",
                "status": "qualified",
                "stage": "won",
                "opportunity_id": "opportunity-1",
                "version": 3,
                "opportunity_version": 2,
                "reservation_id": reservation_id,
                "property_id": property_id,
            }))
            .expect("opportunity row")
        };
        let settled_pms = pms_row(Some("reservation-1"), Some("property-1"));
        assert!(opportunity_readback_matches(
            &receipt, "lead-1", &pms, &settled_pms
        ));
        let wrong_property = pms_row(Some("reservation-1"), Some("property-2"));
        assert!(!opportunity_readback_matches(
            &receipt, "lead-1", &pms, &wrong_property
        ));
        let missing_reservation = pms_row(None, Some("property-1"));
        assert!(!opportunity_readback_matches(
            &receipt, "lead-1", &pms, &missing_reservation
        ));
        let mut unevidenced_win = win.clone();
        unevidenced_win.sales_id = None;
        unevidenced_win.sales_version = None;
        let unevidenced = row("qualified", "won", None, None);
        assert!(!opportunity_readback_matches(
            &receipt, "lead-1", &unevidenced_win, &unevidenced
        ));
    }

    struct OppRec {
        posts: Arc<Mutex<usize>>,
        post_body: String,
        get_reply: Result<(u16, String), String>,
    }

    impl Transport for OppRec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            match &self.get_reply {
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
            *self.posts.lock().expect("posts lock") += 1;
            Ok(TransportResponse {
                status: 200,
                body: self.post_body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    fn opp_http(
        get_reply: Result<(u16, String), String>,
    ) -> (HttpCrmPort<OppRec>, Arc<Mutex<usize>>) {
        let posts = Arc::new(Mutex::new(0));
        let transport = OppRec {
            posts: posts.clone(),
            post_body: r#"{"data":{"id":"lead-1","version":2,"leadVersion":3,"stage":"negotiation"}}"#
                .to_owned(),
            get_reply,
        };
        (
            HttpCrmPort::new("https://host.test", "acme", Vec::new(), transport),
            posts,
        )
    }

    fn opp_readback(opportunity_version: i64) -> String {
        serde_json::json!({
            "data": {"row": {
                "id": "lead-1",
                "status": "qualified",
                "stage": "negotiation",
                "opportunity_id": "opportunity-1",
                "version": 3,
                "opportunity_version": opportunity_version,
            }}
        })
        .to_string()
    }

    #[test]
    fn opp_change_failed_readback_after_ack_is_unknown_without_resubmission() {
        let (port, posts) = opp_http(Ok((500, r#"{"message":"down"}"#.to_owned())));
        let change = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let err = run(port.change_opportunity("lead-1", &change))
            .expect_err("failed readback after ack must not report success");
        assert_eq!(
            err,
            CrmError::Unavailable(
                "opportunity change outcome is unknown; reload the record before retrying"
                    .to_owned()
            )
        );
        assert_eq!(*posts.lock().expect("posts lock"), 1);
    }

    #[test]
    fn opp_change_mismatched_readback_after_ack_is_unknown_without_resubmission() {
        let (port, posts) = opp_http(Ok((200, opp_readback(1))));
        let change = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let err = run(port.change_opportunity("lead-1", &change))
            .expect_err("stale readback after ack must not report success");
        assert!(matches!(err, CrmError::Unavailable(_)));
        assert_eq!(*posts.lock().expect("posts lock"), 1);
    }

    #[test]
    fn opp_change_readback_without_opportunity_id_after_ack_is_unknown_without_resubmission() {
        let body = serde_json::json!({
            "data": {"row": {
                "id": "lead-1",
                "status": "qualified",
                "stage": "negotiation",
                "version": 3,
                "opportunity_version": 2,
            }}
        })
        .to_string();
        let (port, posts) = opp_http(Ok((200, body)));
        let change = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let err = run(port.change_opportunity("lead-1", &change))
            .expect_err("readback without opportunity id must not report success");
        assert!(matches!(err, CrmError::Unavailable(_)));
        assert_eq!(*posts.lock().expect("posts lock"), 1);
    }

    #[test]
    fn opp_change_confirmed_readback_after_ack_returns_receipt() {
        let (port, posts) = opp_http(Ok((200, opp_readback(2))));
        let change = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = run(port.change_opportunity("lead-1", &change)).expect("confirmed change");
        assert_eq!(
            receipt,
            OpportunityReceipt {
                id: "lead-1".to_owned(),
                version: 2,
                lead_version: 3,
                stage: "negotiation".to_owned(),
            }
        );
        assert_eq!(*posts.lock().expect("posts lock"), 1);
    }

    #[test]
    fn change_context_parses_manage_flag() {
        let row = serde_json::json!({
            "id": "act-1",
            "version": 3,
            "status": "open",
            "canComplete": false,
            "canChange": true,
            "canManage": false
        });
        let context = activity_change_context_of(&row).expect("context");
        assert_eq!(context.can_complete, Some(false));
        assert_eq!(context.can_change, Some(true));
        assert_eq!(context.can_manage, Some(false));
    }

    #[test]
    fn act_key_uses_trimmed_subject_and_details_sent_in_body() {
        let trimmed = act("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let mut padded = trimmed.clone();
        padded.subject = "  subject  ".to_owned();
        padded.details = "\tdetails\n".to_owned();
        assert_eq!(activity_key(&padded), activity_key(&trimmed));
        let receipt = ActivityReceipt {
            id: format!("crm-activity-{}", activity_key(&trimmed)),
            version: 1,
            status: "open".to_owned(),
        };
        assert!(activity_create_receipt_matches(&receipt, &padded));
        let mut other = trimmed.clone();
        other.subject = "other subject".to_owned();
        assert_ne!(activity_key(&padded), activity_key(&other));
        let mut other_details = trimmed.clone();
        other_details.details = "other details".to_owned();
        assert_ne!(activity_key(&padded), activity_key(&other_details));
    }

    #[test]
    fn validate_change_counts_ids_in_unicode_scalars_not_bytes() {
        let mut win = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        win.action = "win".to_owned();
        win.sales_id = Some("é".repeat(150));
        win.sales_version = Some(1);
        assert!(validate_change(&win).is_ok());
        win.sales_id = Some("😀".repeat(200));
        assert!(validate_change(&win).is_ok());
        win.sales_id = Some("é".repeat(201));
        assert!(validate_change(&win).is_err());
        let mut pms = opp("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        pms.action = "win-pms".to_owned();
        pms.reservation_id = Some("é".repeat(150));
        pms.property_id = Some("😀".repeat(150));
        assert!(validate_change(&pms).is_ok());
        pms.property_id = Some("😀".repeat(201));
        assert!(validate_change(&pms).is_err());
    }

    fn qual(intent: &str) -> LeadQualify {
        LeadQualify {
            customer_id: "customer-1".to_owned(),
            expected_value: "1000.00".to_owned(),
            close_date: "2026-11-30".to_owned(),
            expected_version: 1,
            reason: "Reviewed customer".to_owned(),
            intent: intent.to_owned(),
        }
    }

    #[test]
    fn qualify_key_stable_per_intent_and_distinct_for_new_intent() {
        let first = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let replay = first.clone();
        let repeat = qual("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(qualify_key("lead-1", &first), qualify_key("lead-1", &replay));
        assert_ne!(qualify_key("lead-1", &first), qualify_key("lead-1", &repeat));
        let key = qualify_key("lead-1", &first);
        assert!((8..=180).contains(&key.len()));
        assert!(valid_command_key(&key));
        let mut padded = first.clone();
        padded.customer_id = "  customer-1  ".to_owned();
        padded.reason = "  Reviewed customer  ".to_owned();
        assert_eq!(qualify_key("lead-1", &padded), key);
    }

    #[test]
    fn qualify_validate_rejects_bad_fields() {
        assert!(validate_qualify(&qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        assert!(validate_qualify(&qual("")).is_err());
        assert!(validate_qualify(&qual("abc")).is_err());
        let mut value = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        value.expected_value = "1.234".to_owned();
        assert!(validate_qualify(&value).is_err());
        let mut date = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        date.close_date = "2026-02-30".to_owned();
        assert!(validate_qualify(&date).is_err());
        let mut version = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        version.expected_version = 0;
        assert!(validate_qualify(&version).is_err());
        let mut customer = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        customer.customer_id = " ".to_owned();
        assert!(validate_qualify(&customer).is_err());
    }

    #[test]
    fn expected_value_matches_server_bounds() {
        assert!(valid_expected_value("0"));
        assert!(valid_expected_value("1000.00"));
        assert!(valid_expected_value("123456789012.99"));
        assert!(!valid_expected_value(""));
        assert!(!valid_expected_value("abc"));
        assert!(!valid_expected_value("1."));
        assert!(!valid_expected_value(".5"));
        assert!(!valid_expected_value("1.234"));
        assert!(!valid_expected_value("1234567890123"));
        assert!(!valid_expected_value("1,000.00"));
        assert!(!valid_expected_value("-1.00"));
    }

    #[test]
    fn qualify_receipt_matches_only_bound_lead_version_and_opportunity() {
        let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = LeadQualifyReceipt {
            id: "lead-1".to_owned(),
            version: 2,
            opportunity_id: format!("opportunity-{}", qualify_key("lead-1", &qualify)),
        };
        assert!(qualify_receipt_matches(&receipt, "lead-1", &qualify));
        assert!(!qualify_receipt_matches(&receipt, "lead-2", &qualify));
        let mut wrong_version = receipt.clone();
        wrong_version.version = 3;
        assert!(!qualify_receipt_matches(&wrong_version, "lead-1", &qualify));
        let mut blank_opportunity = receipt.clone();
        blank_opportunity.opportunity_id = String::new();
        assert!(!qualify_receipt_matches(&blank_opportunity, "lead-1", &qualify));
        let mut wrong_opportunity = receipt.clone();
        wrong_opportunity.opportunity_id =
            format!("opportunity-{}", qualify_key("lead-2", &qualify));
        assert!(!qualify_receipt_matches(
            &wrong_opportunity,
            "lead-1",
            &qualify
        ));
        let mut other_opportunity = receipt.clone();
        other_opportunity.opportunity_id = "opportunity-other".to_owned();
        assert!(!qualify_receipt_matches(
            &other_opportunity,
            "lead-1",
            &qualify
        ));
    }

    #[test]
    fn qualify_readback_matches_only_bound_opportunity_and_next_lead_version() {
        let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = LeadQualifyReceipt {
            id: "lead-1".to_owned(),
            version: 2,
            opportunity_id: format!("opportunity-{}", qualify_key("lead-1", &qualify)),
        };
        let row = |id: &str, opportunity_id: Option<&str>, version: i64| {
            opportunity_of(&serde_json::json!({
                "id": id,
                "status": "qualified",
                "stage": "discovery",
                "opportunity_id": opportunity_id,
                "version": version,
            }))
            .expect("opportunity row")
        };
        let current = row("lead-1", Some(receipt.opportunity_id.as_str()), 2);
        assert!(qualify_readback_matches(&receipt, "lead-1", &current));
        assert!(!qualify_readback_matches(&receipt, "lead-2", &current));
        let foreign = row("lead-1", Some("opportunity-other"), 2);
        assert!(!qualify_readback_matches(&receipt, "lead-1", &foreign));
        let missing = row("lead-1", None, 2);
        assert!(!qualify_readback_matches(&receipt, "lead-1", &missing));
        let stale = row("lead-1", Some(receipt.opportunity_id.as_str()), 1);
        assert!(!qualify_readback_matches(&receipt, "lead-1", &stale));
        let later = row("lead-1", Some(receipt.opportunity_id.as_str()), 3);
        assert!(!qualify_readback_matches(&receipt, "lead-1", &later));
    }

    #[test]
    fn qualify_creation_readback_matches_only_the_created_opportunity() {
        let qualify = qual("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = LeadQualifyReceipt {
            id: "lead-1".to_owned(),
            version: 2,
            opportunity_id: format!("opportunity-{}", qualify_key("lead-1", &qualify)),
        };
        let row = |status: &str,
                   stage: &str,
                   customer: Option<&str>,
                   expected_minor: i64,
                   close_date: &str,
                   opportunity_version: i64| {
            opportunity_of(&serde_json::json!({
                "id": "lead-1",
                "status": status,
                "stage": stage,
                "opportunity_id": receipt.opportunity_id,
                "version": 2,
                "opportunity_version": opportunity_version,
                "account_customer_id": customer,
                "expected_minor": expected_minor,
                "close_date": close_date,
            }))
            .expect("opportunity row")
        };
        let created = row("qualified", "discovery", Some("customer-1"), 100_000, "2026-11-30", 1);
        assert!(qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &created
        ));
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-2", &qualify, &created
        ));
        let open = row("open", "discovery", Some("customer-1"), 100_000, "2026-11-30", 1);
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &open
        ));
        let advanced = row("qualified", "proposal", Some("customer-1"), 100_000, "2026-11-30", 1);
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &advanced
        ));
        let rebased = row("qualified", "discovery", Some("customer-1"), 100_000, "2026-11-30", 2);
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &rebased
        ));
        let unlinked = row("qualified", "discovery", None, 100_000, "2026-11-30", 1);
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &unlinked
        ));
        let other_customer =
            row("qualified", "discovery", Some("customer-2"), 100_000, "2026-11-30", 1);
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &other_customer
        ));
        let other_value =
            row("qualified", "discovery", Some("customer-1"), 100_001, "2026-11-30", 1);
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &other_value
        ));
        let other_close =
            row("qualified", "discovery", Some("customer-1"), 100_000, "2026-12-31", 1);
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &other_close
        ));
        let mut quoted = created.clone();
        quoted.quote_id = Some("quote-1".to_owned());
        quoted.quote_version = Some(1);
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &quoted
        ));
        let mut sold = created.clone();
        sold.sales_id = Some("sales-1".to_owned());
        sold.sales_version = Some(1);
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &sold
        ));
        let mut reserved = created.clone();
        reserved.reservation_id = Some("reservation-1".to_owned());
        reserved.property_id = Some("property-1".to_owned());
        assert!(!qualify_creation_readback_matches(
            &receipt, "lead-1", &qualify, &reserved
        ));
    }

    fn reassign(intent: &str) -> LeadReassign {
        LeadReassign {
            owner_id: "user-2".to_owned(),
            due_date: "2026-03-01".to_owned(),
            expected_version: 2,
            reason: "Owner left the region".to_owned(),
            intent: intent.to_owned(),
        }
    }

    #[test]
    fn reassign_key_stable_per_intent_and_distinct_for_new_intent() {
        let change = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(reassign_key("lead-1", &change), reassign_key("lead-1", &change));
        assert_ne!(
            reassign_key("lead-1", &change),
            reassign_key("lead-1", &reassign("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
        );
        assert!(valid_command_key(&reassign_key("lead-1", &change)));
    }

    #[test]
    fn reassign_validate_mirrors_server_bounds() {
        assert!(validate_reassign(&reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        let mut bad_owner = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        bad_owner.owner_id = "  ".to_owned();
        assert!(validate_reassign(&bad_owner).is_err());
        let mut long_owner = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        long_owner.owner_id = "u".repeat(201);
        assert!(validate_reassign(&long_owner).is_err());
        let mut bad_date = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        bad_date.due_date = "2026-02-30".to_owned();
        assert!(validate_reassign(&bad_date).is_err());
        let mut short_reason = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        short_reason.reason = "no".to_owned();
        assert!(validate_reassign(&short_reason).is_err());
        let mut stale = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        stale.expected_version = 0;
        assert!(validate_reassign(&stale).is_err());
        assert!(validate_reassign(&reassign("short")).is_err());
    }

    #[test]
    fn reassign_receipt_matches_only_bound_lead_at_next_version() {
        let change = reassign("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = LeadReassignReceipt {
            id: "lead-1".to_owned(),
            version: 3,
        };
        assert!(reassign_receipt_matches(&receipt, "lead-1", &change));
        assert!(!reassign_receipt_matches(&receipt, "lead-2", &change));
        let mut wrong_version = receipt.clone();
        wrong_version.version = 2;
        assert!(!reassign_receipt_matches(&wrong_version, "lead-1", &change));
    }

    fn lead_state(action: &str, intent: &str) -> LeadStateChange {
        LeadStateChange {
            action: action.to_owned(),
            expected_version: 2,
            reason: "Customer confirmed no need".to_owned(),
            intent: intent.to_owned(),
        }
    }

    #[test]
    fn lead_state_key_stable_per_intent_and_distinct_for_action_and_new_intent() {
        let change = lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(lead_state_key("lead-1", &change), lead_state_key("lead-1", &change));
        assert_ne!(
            lead_state_key("lead-1", &change),
            lead_state_key("lead-1", &lead_state("disqualify", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
        );
        assert_ne!(
            lead_state_key("lead-1", &change),
            lead_state_key("lead-1", &lead_state("reopen", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"))
        );
        assert!(valid_command_key(&lead_state_key("lead-1", &change)));
    }

    #[test]
    fn lead_state_validate_mirrors_server_bounds() {
        assert!(validate_lead_state(&lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        assert!(validate_lead_state(&lead_state("reopen", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        assert!(validate_lead_state(&lead_state("qualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_err());
        let mut short_reason = lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        short_reason.reason = "no".to_owned();
        assert!(validate_lead_state(&short_reason).is_err());
        let mut long_reason = lead_state("reopen", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        long_reason.reason = "r".repeat(2_001);
        assert!(validate_lead_state(&long_reason).is_err());
        let mut stale = lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        stale.expected_version = 0;
        assert!(validate_lead_state(&stale).is_err());
        assert!(validate_lead_state(&lead_state("disqualify", "short")).is_err());
    }

    #[test]
    fn lead_state_receipt_matches_only_bound_lead_at_next_version() {
        let change = lead_state("disqualify", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = LeadStateReceipt {
            id: "lead-1".to_owned(),
            version: 3,
        };
        assert!(lead_state_receipt_matches(&receipt, "lead-1", &change));
        assert!(!lead_state_receipt_matches(&receipt, "lead-2", &change));
        let mut wrong_version = receipt.clone();
        wrong_version.version = 2;
        assert!(!lead_state_receipt_matches(&wrong_version, "lead-1", &change));
    }

    #[test]
    fn lead_stage_filter_accepts_server_values_only() {
        for stage in [
            "open",
            "qualified",
            "disqualified",
            "discovery",
            "proposal",
            "negotiation",
            "won",
            "lost",
        ] {
            assert!(valid_lead_stage_filter(stage), "{stage}");
        }
        assert!(!valid_lead_stage_filter(""));
        assert!(!valid_lead_stage_filter("bogus"));
        assert!(!valid_lead_stage_filter("Open"));
    }

    #[test]
    fn validate_lead_list_mirrors_server_bounds() {
        assert!(validate_lead_list("", None, None).is_ok());
        assert!(validate_lead_list("acme", Some("discovery"), Some("cur1")).is_ok());
        assert!(validate_lead_list("ก".repeat(LEAD_SEARCH_LIMIT).as_str(), None, None).is_ok());
        assert!(
            validate_lead_list("😀".repeat(LEAD_SEARCH_LIMIT + 1).as_str(), None, None).is_err()
        );
        assert!(validate_lead_list("a\u{1}b", None, None).is_err());
        assert!(validate_lead_list("", Some("bogus"), None).is_err());
        assert!(validate_lead_list("", Some(""), None).is_ok());
        assert!(validate_lead_list("", None, Some("")).is_err());
        assert!(validate_lead_list("", None, Some("x".repeat(4_097).as_str())).is_err());
    }

    fn lead_create(intent: &str) -> LeadCreate {
        LeadCreate {
            branch_id: "branch-1".to_owned(),
            title: "Acme expansion".to_owned(),
            contact_name: "Niran".to_owned(),
            contact_detail: "Call Niran about expansion".to_owned(),
            source: "Referral from partner".to_owned(),
            source_evidence: Some("Partner email reference".to_owned()),
            campaign_id: None,
            account_id: None,
            contact_id: None,
            brief: "Needs Ramadan stock".to_owned(),
            due_date: "2026-12-20".to_owned(),
            intent: intent.to_owned(),
        }
    }

    #[test]
    fn lead_create_key_stable_per_intent_and_distinct_for_new_intent() {
        let create = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(lead_create_key(&create), lead_create_key(&create));
        assert_ne!(
            lead_create_key(&create),
            lead_create_key(&lead_create("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
        );
        assert!(valid_command_key(&lead_create_key(&create)));
    }

    #[test]
    fn lead_create_validate_mirrors_server_bounds() {
        assert!(validate_lead_create(&lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        let mut short_title = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        short_title.title = "ab".to_owned();
        assert!(validate_lead_create(&short_title).is_err());
        let mut long_title = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        long_title.title = "a".repeat(161);
        assert!(validate_lead_create(&long_title).is_err());
        let mut short_name = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        short_name.contact_name = "x".to_owned();
        assert!(validate_lead_create(&short_name).is_err());
        let mut bad_date = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        bad_date.due_date = "2026-02-30".to_owned();
        assert!(validate_lead_create(&bad_date).is_err());
        let mut orphan_contact = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        orphan_contact.contact_id = Some("contact-1".to_owned());
        assert!(validate_lead_create(&orphan_contact).is_err());
        let mut linked = orphan_contact;
        linked.account_id = Some("account-1".to_owned());
        assert!(validate_lead_create(&linked).is_ok());
        assert!(validate_lead_create(&lead_create("short")).is_err());
    }

    #[test]
    fn lead_create_receipt_matches_only_key_derived_id_at_version_one() {
        let create = lead_create("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let receipt = LeadCreateReceipt {
            id: format!("lead-{}", lead_create_key(&create)),
            version: 1,
        };
        assert!(lead_create_receipt_matches(&receipt, &create));
        let mut wrong_id = receipt.clone();
        wrong_id.id = "lead-other".to_owned();
        assert!(!lead_create_receipt_matches(&wrong_id, &create));
        let mut wrong_version = receipt;
        wrong_version.version = 2;
        assert!(!lead_create_receipt_matches(&wrong_version, &create));
    }

    fn id_account(intent: &str) -> IdentityAccountCreate {
        IdentityAccountCreate {
            kind: "business".to_owned(),
            name: "Acme Pty Ltd".to_owned(),
            intent: intent.to_owned(),
        }
    }

    fn id_contact(intent: &str) -> IdentityContactCreate {
        IdentityContactCreate {
            account_id: "account-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            detail: "ada@example.com".to_owned(),
            intent: intent.to_owned(),
        }
    }

    fn id_link(intent: &str) -> IdentityLinkFinance {
        IdentityLinkFinance {
            account_id: "account-1".to_owned(),
            customer_id: "customer-1".to_owned(),
            expected_version: 2,
            evidence: "Reviewed customer".to_owned(),
            intent: intent.to_owned(),
        }
    }

    fn id_guest(intent: &str) -> IdentityLinkGuest {
        IdentityLinkGuest {
            contact_id: "contact-1".to_owned(),
            guest_id: "guest-1".to_owned(),
            property_id: "property-1".to_owned(),
            evidence: "Confirmed stay".to_owned(),
            sharing_evidence: None,
            intent: intent.to_owned(),
        }
    }

    fn id_sharing(intent: &str) -> IdentityGuestSharing {
        IdentityGuestSharing {
            link_id: "guest-link-1".to_owned(),
            expected_version: 3,
            state: "revoked".to_owned(),
            evidence: "Review completed".to_owned(),
            intent: intent.to_owned(),
        }
    }

    #[test]
    fn identity_keys_stable_per_intent_and_distinct_for_new_intent() {
        let account = id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(identity_account_key(&account), identity_account_key(&account));
        assert_ne!(
            identity_account_key(&account),
            identity_account_key(&id_account("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
        );
        assert!(valid_command_key(&identity_account_key(&account)));
        let contact = id_contact("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(identity_contact_key(&contact), identity_contact_key(&contact));
        assert_ne!(
            identity_contact_key(&contact),
            identity_contact_key(&id_contact("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
        );
        let link = id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(identity_link_finance_key(&link), identity_link_finance_key(&link));
        assert_ne!(
            identity_link_finance_key(&link),
            identity_link_finance_key(&id_link("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
        );
        let guest = id_guest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(identity_link_guest_key(&guest), identity_link_guest_key(&guest));
        let mut granted = guest.clone();
        granted.sharing_evidence = Some("Guest consented".to_owned());
        assert_ne!(identity_link_guest_key(&guest), identity_link_guest_key(&granted));
        let sharing = id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(guest_sharing_key(&sharing), guest_sharing_key(&sharing));
        assert_ne!(
            guest_sharing_key(&sharing),
            guest_sharing_key(&id_sharing("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"))
        );
    }

    #[test]
    fn identity_validate_mirrors_server_bounds() {
        assert!(validate_identity_account(&id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        let mut bad_kind = id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        bad_kind.kind = "organization".to_owned();
        assert!(validate_identity_account(&bad_kind).is_err());
        let mut short_name = id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        short_name.name = "A".to_owned();
        assert!(validate_identity_account(&short_name).is_err());
        assert!(validate_identity_account(&id_account("short")).is_err());
        assert!(validate_identity_contact(&id_contact("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        let mut blank_account = id_contact("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        blank_account.account_id = "  ".to_owned();
        assert!(validate_identity_contact(&blank_account).is_err());
        let mut short_detail = id_contact("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        short_detail.detail = "ab".to_owned();
        assert!(validate_identity_contact(&short_detail).is_err());
        assert!(validate_identity_link_finance(&id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        let mut unversioned = id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        unversioned.expected_version = 0;
        assert!(validate_identity_link_finance(&unversioned).is_err());
        let mut huge = id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        huge.expected_version = 9_007_199_254_740_992;
        assert!(validate_identity_link_finance(&huge).is_err());
        let mut short_evidence = id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        short_evidence.evidence = "no".to_owned();
        assert!(validate_identity_link_finance(&short_evidence).is_err());
        assert!(validate_identity_link_guest(&id_guest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        let mut blank_guest = id_guest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        blank_guest.guest_id = String::new();
        assert!(validate_identity_link_guest(&blank_guest).is_err());
        let mut short_sharing = id_guest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        short_sharing.sharing_evidence = Some("no".to_owned());
        assert!(validate_identity_link_guest(&short_sharing).is_err());
        assert!(validate_guest_sharing(&id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_ok());
        let mut bad_state = id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        bad_state.state = "pending".to_owned();
        assert!(validate_guest_sharing(&bad_state).is_err());
        let mut zero_version = id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        zero_version.expected_version = 0;
        assert!(validate_guest_sharing(&zero_version).is_err());
    }

    #[test]
    fn identity_receipts_match_only_bound_id_and_version() {
        let account = id_account("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let account_receipt = IdentityReceipt {
            id: format!("account-{}", identity_account_key(&account)),
            version: 1,
        };
        assert!(identity_account_receipt_matches(&account_receipt, &account));
        let mut wrong = account_receipt.clone();
        wrong.version = 2;
        assert!(!identity_account_receipt_matches(&wrong, &account));
        let contact = id_contact("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let contact_receipt = IdentityReceipt {
            id: format!("contact-{}", identity_contact_key(&contact)),
            version: 1,
        };
        assert!(identity_contact_receipt_matches(&contact_receipt, &contact));
        let mut wrong_contact = contact_receipt.clone();
        wrong_contact.id = "contact-other".to_owned();
        assert!(!identity_contact_receipt_matches(&wrong_contact, &contact));
        let link = id_link("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let link_receipt = IdentityReceipt {
            id: "account-1".to_owned(),
            version: 3,
        };
        assert!(identity_link_finance_receipt_matches(&link_receipt, &link));
        let mut stale = link_receipt.clone();
        stale.version = 2;
        assert!(!identity_link_finance_receipt_matches(&stale, &link));
        let guest = id_guest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let guest_receipt = IdentityReceipt {
            id: "contact-1".to_owned(),
            version: 1,
        };
        assert!(identity_link_guest_receipt_matches(&guest_receipt, &guest));
        let mut wrong_guest = guest_receipt.clone();
        wrong_guest.id = "guest-link-1".to_owned();
        assert!(!identity_link_guest_receipt_matches(&wrong_guest, &guest));
        let sharing = id_sharing("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let sharing_receipt = IdentityReceipt {
            id: "guest-link-1".to_owned(),
            version: 4,
        };
        assert!(guest_sharing_receipt_matches(&sharing_receipt, &sharing));
        let mut wrong_sharing = sharing_receipt.clone();
        wrong_sharing.version = 3;
        assert!(!guest_sharing_receipt_matches(&wrong_sharing, &sharing));
    }

    #[test]
    fn report_normalized_mirrors_server_bounds_and_range() {
        let filters = ReportFilters {
            from: Some(" 2026-01-01 ".to_owned()),
            to: Some("2026-01-31".to_owned()),
            branch_id: Some(" br1 ".to_owned()),
            property_id: Some("  ".to_owned()),
            campaign_id: None,
            owner_id: Some("u1".to_owned()),
        };
        let wanted = report_normalized(&filters).expect("normalized report filters");
        assert_eq!(wanted.from.as_deref(), Some("2026-01-01"));
        assert_eq!(wanted.branch_id.as_deref(), Some("br1"));
        assert_eq!(wanted.property_id, None);
        assert_eq!(
            report_suffix_of(&wanted).expect("report suffix"),
            "/reports/sales-crm?from=2026-01-01&to=2026-01-31&branchId=br1&ownerId=u1"
        );
        assert_eq!(
            report_suffix_of(&ReportFilters::default()).expect("blank report suffix"),
            "/reports/sales-crm"
        );
        let mut reversed = filters.clone();
        reversed.from = Some("2026-02-01".to_owned());
        assert!(report_normalized(&reversed).is_err());
        let mut impossible = filters;
        impossible.to = Some("2026-02-30".to_owned());
        assert!(report_normalized(&impossible).is_err());
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
        let waker = Waker::noop();
        let mut context = TaskContext::from_waker(waker);
        let mut future = Box::pin(future);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("test future must be ready"),
        }
    }

    fn hist_row(id: &str, created_at: i64) -> Value {
        serde_json::json!({
            "id": id,
            "lead_id": "lead-1",
            "opportunity_id": null,
            "version": 1,
            "action": "create",
            "actor_id": "user-1",
            "reason": "",
            "snapshot_json": {"title": "Lead"},
            "created_at": created_at,
        })
    }

    fn hist_http(
        reply: Result<(u16, String), String>,
    ) -> (HttpCrmPort<HistRec>, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let transport = HistRec {
            log: log.clone(),
            reply: Arc::new(reply),
        };
        (
            HttpCrmPort::new("https://host.test", "acme", Vec::new(), transport),
            log,
        )
    }

    struct HistRec {
        log: Arc<Mutex<Vec<String>>>,
        reply: Arc<Result<(u16, String), String>>,
    }

    impl Transport for HistRec {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push(url.to_owned());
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
            Err("unused".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    #[test]
    fn case_event_id_mirrors_server_identifier_bounds() {
        assert!(valid_case_event_id("lead-1"));
        assert!(valid_case_event_id("a b"));
        assert!(!valid_case_event_id(""));
        assert!(valid_case_event_id(&"x".repeat(200)));
        assert!(!valid_case_event_id(&"x".repeat(201)));
        assert!(valid_case_event_id(&"\u{1D11E}".repeat(100)));
        assert!(!valid_case_event_id(&"\u{1D11E}".repeat(101)));
        assert!(!valid_case_event_id("a\u{0001}"));
    }

    #[test]
    fn case_events_parse_descending_rows() {
        let data = serde_json::json!([hist_row("event-2", 20), hist_row("event-1", 10)]);
        let events = case_events_of(&data, "lead-1").expect("case events");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].id, "event-2");
        assert_eq!(events[1].id, "event-1");
        assert_eq!(events[0].snapshot["title"], "Lead");
        let mut with_opp = hist_row("event-3", 30);
        with_opp["opportunity_id"] = Value::String("opp-1".to_owned());
        let events =
            case_events_of(&serde_json::json!([with_opp]), "lead-1").expect("with opportunity");
        assert_eq!(events[0].opportunity_id.as_deref(), Some("opp-1"));
        assert_eq!(
            case_events_of(&serde_json::json!([]), "lead-1")
                .expect("empty")
                .len(),
            0
        );
    }

    #[test]
    fn case_events_reject_malformed_sources() {
        let bad = |data: Value| case_events_of(&data, "lead-1").is_err();
        let mut wrong_lead = hist_row("event-1", 10);
        wrong_lead["lead_id"] = Value::String("other".to_owned());
        assert!(bad(serde_json::json!([wrong_lead])));
        assert!(bad(serde_json::json!([hist_row("event-1", 10), hist_row("event-1", 9)])));
        assert!(bad(serde_json::json!([hist_row("event-1", 10), hist_row("event-2", 20)])));
        assert!(bad(serde_json::json!([hist_row("event-1", 10), hist_row("event-2", 10)])));
        let mut missing = hist_row("event-1", 10);
        missing.as_object_mut().expect("object").remove("reason");
        assert!(bad(serde_json::json!([missing])));
        let mut extra = hist_row("event-1", 10);
        extra["unexpected"] = Value::String("x".to_owned());
        assert!(bad(serde_json::json!([extra])));
        let mut version = hist_row("event-1", 10);
        version["version"] = serde_json::json!(0);
        assert!(bad(serde_json::json!([version])));
        let mut created = hist_row("event-1", 10);
        created["created_at"] = serde_json::json!(-1);
        assert!(bad(serde_json::json!([created])));
        let mut action = hist_row("event-1", 10);
        action["action"] = Value::String(String::new());
        assert!(bad(serde_json::json!([action])));
        let mut long_action = hist_row("event-1", 10);
        long_action["action"] = Value::String("a".repeat(121));
        assert!(bad(serde_json::json!([long_action])));
        let mut reason = hist_row("event-1", 10);
        reason["reason"] = Value::String("a\u{0001}".to_owned());
        assert!(bad(serde_json::json!([reason])));
        let mut long_reason = hist_row("event-1", 10);
        long_reason["reason"] = Value::String("a".repeat(20_001));
        assert!(bad(serde_json::json!([long_reason])));
        let mut opp = hist_row("event-1", 10);
        opp["opportunity_id"] = serde_json::json!(7);
        assert!(bad(serde_json::json!([opp])));
        let mut actor = hist_row("event-1", 10);
        actor["actor_id"] = Value::String(String::new());
        assert!(bad(serde_json::json!([actor])));
        assert!(bad(serde_json::json!({})));
        assert!(bad(serde_json::json!("rows")));
    }

    #[test]
    fn http_case_events_request_shape_and_parse() {
        let body = serde_json::json!({
            "data": [hist_row("event-2", 20), hist_row("event-1", 10)],
            "context": {"companyId": "company"},
        })
        .to_string();
        let (port, log) = hist_http(Ok((200, body)));
        let events = run(port.list_case_events("lead-1")).expect("case events");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].action, "create");
        let seen = log.lock().expect("log lock");
        assert_eq!(
            seen.as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/case-events?leadId=lead-1"]
        );
    }

    #[test]
    fn http_case_events_empty_and_malformed_replies() {
        let (port, _) = hist_http(Ok((200, "{\"data\":[],\"context\":{}}".to_owned())));
        assert_eq!(run(port.list_case_events("lead-1")).expect("empty").len(), 0);
        let (port, _) = hist_http(Ok((200, "{\"data\":[{\"id\":\"x\"}],\"context\":{}}".to_owned())));
        assert!(matches!(
            run(port.list_case_events("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
        let (port, _) = hist_http(Ok((200, "{}".to_owned())));
        assert!(matches!(
            run(port.list_case_events("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
        let (port, _) = hist_http(Ok((200, "not json".to_owned())));
        assert!(matches!(
            run(port.list_case_events("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn http_case_events_validation_never_calls_transport() {
        let (port, log) = hist_http(Ok((200, "{\"data\":[]}".to_owned())));
        for lead_id in ["", "a\u{0001}", &"x".repeat(201)] {
            assert!(matches!(
                run(port.list_case_events(lead_id)),
                Err(CrmError::Invalid(_))
            ));
        }
        assert_eq!(log.lock().expect("log lock").len(), 0);
    }

    #[test]
    fn http_case_events_denied_and_status_map() {
        let denied =
            "{\"error\":{\"code\":\"CRM_PERMISSION_REQUIRED\",\"message\":\"no\"}}".to_owned();
        let (port, _) = hist_http(Ok((403, denied.clone())));
        assert_eq!(
            run(port.list_case_events("lead-1")),
            Err(CrmError::Denied("no".to_owned()))
        );
        let (port, _) = hist_http(Ok((401, denied)));
        assert_eq!(run(port.list_case_events("lead-1")), Err(CrmError::Unauthorized));
        let (port, _) = hist_http(Ok((
            404,
            "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}".to_owned(),
        )));
        assert_eq!(run(port.list_case_events("lead-1")), Err(CrmError::NotFound));
        let (port, _) = hist_http(Ok((
            409,
            "{\"error\":{\"code\":\"WORK_CONTEXT_CHANGED\",\"message\":\"changed\"}}".to_owned(),
        )));
        assert_eq!(
            run(port.list_case_events("lead-1")),
            Err(CrmError::Conflict("changed".to_owned()))
        );
        let (port, _) = hist_http(Err("down".to_owned()));
        assert_eq!(
            run(port.list_case_events("lead-1")),
            Err(CrmError::Unavailable("down".to_owned()))
        );
    }

    fn stay_json(n: usize) -> Value {
        serde_json::json!({
            "guest_id": format!("guest-{n}"),
            "reservation_id": format!("reservation-{n}"),
            "reservation_state": "confirmed",
            "stay_id": format!("stay-{n}"),
            "stay_state": "checked_out",
            "arrival": "2026-11-01",
            "departure": "2026-11-03",
            "property_id": "property-1",
        })
    }

    fn history_body(stays: Vec<Value>, has_more: bool) -> String {
        serde_json::json!({
            "data": {
                "contact": {"id": "contact-1", "name": "Ada Lovelace", "account_id": "account-1"},
                "stays": stays,
                "hasMore": has_more,
            },
            "context": {"companyId": "company"},
        })
        .to_string()
    }

    #[test]
    fn guest_contact_id_mirrors_server_bounds() {
        assert!(valid_guest_contact_id("contact-1"));
        assert!(!valid_guest_contact_id(""));
        assert!(!valid_guest_contact_id("a\u{0001}b"));
        assert!(!valid_guest_contact_id(&"a".repeat(201)));
        assert!(valid_guest_contact_id(&"\u{1F600}".repeat(100)));
        assert!(!valid_guest_contact_id(&"\u{1F600}".repeat(101)));
    }

    #[test]
    fn http_guest_history_request_shape_and_parse() {
        let (port, log) = hist_http(Ok((200, history_body(vec![stay_json(1)], false))));
        let history = run(port.get_guest_history("contact-1")).expect("guest history");
        assert_eq!(history.contact_id, "contact-1");
        assert_eq!(history.contact_name, "Ada Lovelace");
        assert_eq!(history.account_id, "account-1");
        assert!(!history.has_more);
        assert_eq!(history.stays.len(), 1);
        let stay = &history.stays[0];
        assert_eq!(stay.reservation_id, "reservation-1");
        assert_eq!(stay.stay_id.as_deref(), Some("stay-1"));
        assert_eq!(stay.arrival.as_deref(), Some("2026-11-01"));
        assert_eq!(stay.property_id, "property-1");
        let seen = log.lock().expect("log lock");
        assert_eq!(
            seen.as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm?view=guest-history&id=contact-1"]
        );
        let (port, _) = hist_http(Ok((200, history_body(Vec::new(), false))));
        assert_eq!(run(port.get_guest_history("contact-1")).expect("empty").stays.len(), 0);
    }

    #[test]
    fn http_guest_history_has_more_requires_full_page() {
        let full: Vec<Value> = (0..200).map(stay_json).collect();
        let (port, _) = hist_http(Ok((200, history_body(full.clone(), true))));
        let history = run(port.get_guest_history("contact-1")).expect("full page");
        assert_eq!(history.stays.len(), 200);
        assert!(history.has_more);
        let (port, _) = hist_http(Ok((200, history_body(vec![stay_json(1)], true))));
        assert!(matches!(
            run(port.get_guest_history("contact-1")),
            Err(CrmError::Unavailable(_))
        ));
        let mut over = full;
        over.push(stay_json(200));
        let (port, _) = hist_http(Ok((200, history_body(over, true))));
        assert!(matches!(
            run(port.get_guest_history("contact-1")),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn http_guest_history_malformed_replies_are_unavailable() {
        let bad = |data: Value| {
            let body = serde_json::json!({"data": data, "context": {}}).to_string();
            let (port, _) = hist_http(Ok((200, body)));
            matches!(
                run(port.get_guest_history("contact-1")),
                Err(CrmError::Unavailable(_))
            )
        };
        let base = || {
            serde_json::json!({
                "contact": {"id": "contact-1", "name": "Ada Lovelace", "account_id": "account-1"},
                "stays": [stay_json(1)],
                "hasMore": false,
            })
        };
        let mut wrong_contact = base();
        wrong_contact["contact"]["id"] = Value::String("contact-2".to_owned());
        assert!(bad(wrong_contact));
        let mut no_more = base();
        no_more.as_object_mut().expect("object").remove("hasMore");
        assert!(bad(no_more));
        let mut extra = base();
        extra["other"] = Value::Bool(true);
        assert!(bad(extra));
        let mut no_property = base();
        no_property["stays"][0]
            .as_object_mut()
            .expect("stay object")
            .remove("property_id");
        assert!(bad(no_property));
        let mut numeric_arrival = base();
        numeric_arrival["stays"][0]["arrival"] = serde_json::json!(7);
        assert!(bad(numeric_arrival));
        let mut control_name = base();
        control_name["contact"]["name"] = Value::String("Ada\u{0001}".to_owned());
        assert!(bad(control_name));
        let mut extra_contact_key = base();
        extra_contact_key["contact"]["detail"] = Value::String("ada@example.com".to_owned());
        assert!(bad(extra_contact_key));
    }

    #[test]
    fn http_guest_history_validation_never_calls_transport() {
        for id in ["", "a\u{0001}b"] {
            let (port, log) = hist_http(Ok((200, history_body(Vec::new(), false))));
            assert!(matches!(
                run(port.get_guest_history(id)),
                Err(CrmError::Invalid(_))
            ));
            assert!(log.lock().expect("log lock").is_empty());
        }
        let (port, log) = hist_http(Ok((200, history_body(Vec::new(), false))));
        assert!(matches!(
            run(port.get_guest_history(&"a".repeat(201))),
            Err(CrmError::Invalid(_))
        ));
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn http_guest_history_status_map() {
        let denied = |status: u16, code: &str, message: &str| {
            let body = serde_json::json!({"error": {"code": code, "message": message}}).to_string();
            let (port, _) = hist_http(Ok((status, body)));
            run(port.get_guest_history("contact-1"))
        };
        assert_eq!(
            denied(403, "PACKAGE_REQUIRED", "Sales CRM or retained history is required."),
            Err(CrmError::Denied(
                "Sales CRM or retained history is required.".to_owned()
            ))
        );
        assert_eq!(
            denied(403, "CRM_PERMISSION_REQUIRED", "No guest-history access."),
            Err(CrmError::Denied("No guest-history access.".to_owned()))
        );
        assert!(matches!(
            denied(404, "CRM_CONTACT_NOT_FOUND", "Contact not found."),
            Err(CrmError::NotFound)
        ));
        assert!(matches!(
            denied(409, "WORK_CONTEXT_CHANGED", "Context changed."),
            Err(CrmError::Conflict(_))
        ));
        let (port, _) = hist_http(Err("down".to_owned()));
        assert_eq!(
            run(port.get_guest_history("contact-1")),
            Err(CrmError::Unavailable("down".to_owned()))
        );
    }

    #[test]
    fn default_port_guest_history_is_unavailable() {
        assert!(matches!(
            run(BarePort.get_guest_history("contact-1")),
            Err(CrmError::Unavailable(_))
        ));
    }

    struct BarePort;

    impl CrmPort for BarePort {
        fn list_leads<'a>(&'a self, _cursor: Option<&'a str>) -> super::Fut<'a, super::LeadPage> {
            Box::pin(async { Err(CrmError::Unavailable("bare".into())) })
        }

        fn get_lead<'a>(&'a self, _id: &'a str) -> super::Fut<'a, Option<super::Lead>> {
            Box::pin(async { Ok(None) })
        }

        fn list_activities<'a>(
            &'a self,
            _lead_id: &'a str,
        ) -> super::Fut<'a, super::ActivityPage> {
            Box::pin(async { Err(CrmError::Unavailable("bare".into())) })
        }

        fn get_activity<'a>(&'a self, _id: &'a str) -> super::Fut<'a, Option<super::Activity>> {
            Box::pin(async { Ok(None) })
        }
    }

    #[test]
    fn default_port_case_events_is_unavailable() {
        assert!(matches!(
            run(BarePort.list_case_events("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
    }

    fn work_lead_json() -> Value {
        serde_json::json!({
            "id": "lead-1",
            "type": "crm_lead",
            "title": "Lead · Deal",
            "detail": "Brief",
            "href": "/crm/lead-1",
            "status": "open",
            "updatedAt": 100,
            "queue": "todo",
            "canAct": true,
            "responsibleQueue": "Owner Name",
            "nextAction": "Qualify customer needs or record disqualification",
            "dueAt": 42,
            "blocker": null,
            "relationships": ["assigned"],
        })
    }

    fn work_activity_json() -> Value {
        serde_json::json!({
            "id": "act-1",
            "type": "crm_activity",
            "title": "CRM activity · Call",
            "detail": "Discuss",
            "href": "/crm/lead-1#crm-activities",
            "status": "open",
            "updatedAt": 2,
            "queue": "todo",
            "responsibleQueue": "Owner Name",
            "nextAction": "Call",
            "dueAt": 7,
            "blocker": null,
            "relationships": ["assigned"],
        })
    }

    #[test]
    fn http_work_request_shape_and_parse() {
        let body = serde_json::json!([work_lead_json(), work_activity_json()]).to_string();
        let (port, log) = hist_http(Ok((200, body)));
        let entries = run(port.list_work()).expect("work queue");
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/work"]
        );
        assert_eq!(entries.len(), 2);
        let lead = &entries[0];
        assert_eq!(lead.id, "lead-1");
        assert_eq!(lead.kind, "crm_lead");
        assert_eq!(lead.title, "Lead · Deal");
        assert_eq!(lead.href, "/crm/lead-1");
        assert_eq!(lead.queue, "todo");
        assert_eq!(lead.can_act, Some(true));
        assert_eq!(lead.action_kind, None);
        assert_eq!(lead.updated_at, 100);
        assert_eq!(lead.due_at, 42);
        assert_eq!(lead.blocker, None);
        assert_eq!(lead.relationships, ["assigned"]);
        let activity = &entries[1];
        assert_eq!(activity.kind, "crm_activity");
        assert_eq!(activity.href, "/crm/lead-1#crm-activities");
        assert_eq!(activity.can_act, None);
        assert_eq!(activity.action_kind, None);
    }

    #[test]
    fn http_work_empty_queue_and_rewrite_shape_parse() {
        let (port, _) = hist_http(Ok((200, "[]".to_owned())));
        assert_eq!(run(port.list_work()).expect("empty").len(), 0);
        let mut rewritten = work_activity_json();
        rewritten["canAct"] = serde_json::json!(false);
        rewritten["actionKind"] = serde_json::json!("work");
        rewritten["queue"] = serde_json::json!("waiting");
        rewritten["relationships"] = serde_json::json!([]);
        let body = serde_json::json!([rewritten]).to_string();
        let (port, _) = hist_http(Ok((200, body)));
        let entries = run(port.list_work()).expect("rewritten");
        assert_eq!(entries[0].can_act, Some(false));
        assert_eq!(entries[0].action_kind.as_deref(), Some("work"));
        assert!(entries[0].relationships.is_empty());
        let mut blocked = work_lead_json();
        blocked["blocker"] =
            serde_json::json!("Assigned salesperson is no longer eligible; a sales manager must reassign with a reason");
        blocked["relationships"] = serde_json::json!(["requested", "team", "approval"]);
        let body = serde_json::json!([blocked]).to_string();
        let (port, _) = hist_http(Ok((200, body)));
        let entries = run(port.list_work()).expect("blocked");
        assert!(entries[0].blocker.is_some());
        assert_eq!(entries[0].relationships.len(), 3);
    }

    #[test]
    fn http_work_malformed_replies_are_unavailable() {
        let bad = |body: String| {
            let (port, _) = hist_http(Ok((200, body)));
            matches!(run(port.list_work()), Err(CrmError::Unavailable(_)))
        };
        let wrap = |rows: Vec<Value>| serde_json::json!(rows).to_string();
        assert!(bad("{}".to_owned()));
        assert!(bad("not json".to_owned()));
        let mut missing = work_lead_json();
        missing.as_object_mut().expect("object").remove("queue");
        assert!(bad(wrap(vec![missing])));
        let mut extra = work_lead_json();
        extra["unexpected"] = serde_json::json!("x");
        assert!(bad(wrap(vec![extra])));
        let mut kind = work_lead_json();
        kind["type"] = serde_json::json!("crm_other");
        assert!(bad(wrap(vec![kind])));
        let mut queue = work_lead_json();
        queue["queue"] = serde_json::json!("doing");
        assert!(bad(wrap(vec![queue])));
        let mut href = work_lead_json();
        href["href"] = serde_json::json!("/crm/other-1");
        assert!(bad(wrap(vec![href])));
        let mut act_href = work_activity_json();
        act_href["href"] = serde_json::json!("/crm/lead-1");
        assert!(bad(wrap(vec![act_href])));
        let mut no_act = work_lead_json();
        no_act.as_object_mut().expect("object").remove("canAct");
        assert!(bad(wrap(vec![no_act])));
        let mut act_kind = work_activity_json();
        act_kind["actionKind"] = serde_json::json!("act");
        assert!(bad(wrap(vec![act_kind])));
        let mut blocker = work_lead_json();
        blocker["blocker"] = serde_json::json!("");
        assert!(bad(wrap(vec![blocker])));
        let mut rel_unknown = work_lead_json();
        rel_unknown["relationships"] = serde_json::json!(["owner"]);
        assert!(bad(wrap(vec![rel_unknown])));
        let mut rel_dup = work_lead_json();
        rel_dup["relationships"] = serde_json::json!(["team", "team"]);
        assert!(bad(wrap(vec![rel_dup])));
        let mut rel_many = work_lead_json();
        rel_many["relationships"] =
            serde_json::json!(["assigned", "requested", "team", "approval", "team"]);
        assert!(bad(wrap(vec![rel_many])));
        let mut updated = work_lead_json();
        updated["updatedAt"] = serde_json::json!(-1);
        assert!(bad(wrap(vec![updated])));
        let mut due = work_lead_json();
        due["dueAt"] = serde_json::json!(-5);
        assert!(bad(wrap(vec![due])));
        let mut title = work_lead_json();
        title["title"] = serde_json::json!("");
        assert!(bad(wrap(vec![title])));
        assert!(bad(wrap(vec![work_lead_json(), work_lead_json()])));
    }

    #[test]
    fn http_work_over_cap_is_unavailable() {
        let rows: Vec<Value> = (0..1001)
            .map(|index| {
                let mut row = work_lead_json();
                let id = format!("lead-{index}");
                row["id"] = serde_json::json!(id);
                row["href"] = serde_json::json!(format!("/crm/lead-{index}"));
                row
            })
            .collect();
        let body = serde_json::json!(rows).to_string();
        let (port, _) = hist_http(Ok((200, body)));
        assert!(matches!(
            run(port.list_work()),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn http_work_denied_unauthorized_and_transport_map() {
        let error_body = r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#;
        let (port, _) = hist_http(Ok((403, error_body.to_owned())));
        assert!(matches!(run(port.list_work()), Err(CrmError::Denied(_))));
        let (port, _) = hist_http(Ok((401, error_body.to_owned())));
        assert!(matches!(
            run(port.list_work()),
            Err(CrmError::Unauthorized)
        ));
        let (port, _) = hist_http(Err("down".to_owned()));
        assert!(matches!(
            run(port.list_work()),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn default_port_work_is_unavailable() {
        assert!(matches!(
            run(BarePort.list_work()),
            Err(CrmError::Unavailable(_))
        ));
    }

    fn activity_work_body(rows: Vec<Value>) -> String {
        serde_json::json!({ "data": rows, "context": {} }).to_string()
    }

    #[test]
    fn http_activity_work_request_shape_and_parse() {
        let (port, log) = hist_http(Ok((200, activity_work_body(vec![work_activity_json()]))));
        let entries = run(port.list_activity_work()).expect("activity work");
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/activities/work"]
        );
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.id, "act-1");
        assert_eq!(entry.kind, "crm_activity");
        assert_eq!(entry.title, "CRM activity · Call");
        assert_eq!(entry.href, "/crm/lead-1#crm-activities");
        assert_eq!(entry.queue, "todo");
        assert_eq!(entry.status, "open");
        assert_eq!(entry.can_act, None);
        assert_eq!(entry.action_kind, None);
        assert_eq!(entry.updated_at, 2);
        assert_eq!(entry.due_at, 7);
        assert_eq!(entry.blocker, None);
        assert_eq!(entry.relationships, ["assigned"]);
    }

    #[test]
    fn http_activity_work_empty_and_rewritten_flags_parse() {
        let (port, _) = hist_http(Ok((200, activity_work_body(vec![]))));
        assert_eq!(run(port.list_activity_work()).expect("empty").len(), 0);
        let mut rewritten = work_activity_json();
        rewritten["canAct"] = serde_json::json!(false);
        rewritten["actionKind"] = serde_json::json!("work");
        rewritten["queue"] = serde_json::json!("waiting");
        rewritten["dueAt"] = serde_json::json!(-5);
        rewritten["relationships"] = serde_json::json!(["requested", "team"]);
        let (port, _) = hist_http(Ok((200, activity_work_body(vec![rewritten]))));
        let entries = run(port.list_activity_work()).expect("rewritten");
        assert_eq!(entries[0].can_act, Some(false));
        assert_eq!(entries[0].action_kind.as_deref(), Some("work"));
        assert_eq!(entries[0].queue, "waiting");
        assert_eq!(entries[0].due_at, -5);
        assert_eq!(entries[0].relationships, ["requested", "team"]);
    }

    #[test]
    fn http_activity_work_malformed_replies_are_unavailable() {
        let bad = |body: String| {
            let (port, _) = hist_http(Ok((200, body)));
            matches!(
                run(port.list_activity_work()),
                Err(CrmError::Unavailable(_))
            )
        };
        let wrap = |rows: Vec<Value>| activity_work_body(rows);
        assert!(bad(serde_json::json!([work_activity_json()]).to_string()));
        assert!(bad("{\"context\":{}}".to_owned()));
        assert!(bad("{\"data\":{}}".to_owned()));
        assert!(bad("not json".to_owned()));
        let mut missing = work_activity_json();
        missing
            .as_object_mut()
            .expect("object")
            .remove("queue");
        assert!(bad(wrap(vec![missing])));
        let mut extra = work_activity_json();
        extra["unexpected"] = serde_json::json!("x");
        assert!(bad(wrap(vec![extra])));
        let mut kind = work_activity_json();
        kind["type"] = serde_json::json!("crm_lead");
        assert!(bad(wrap(vec![kind])));
        let mut queue = work_activity_json();
        queue["queue"] = serde_json::json!("doing");
        assert!(bad(wrap(vec![queue])));
        let mut href = work_activity_json();
        href["href"] = serde_json::json!("/crm/lead-1");
        assert!(bad(wrap(vec![href])));
        let mut frag = work_activity_json();
        frag["href"] = serde_json::json!("/crm/lead-1#other");
        assert!(bad(wrap(vec![frag])));
        let mut status = work_activity_json();
        status["status"] = serde_json::json!("x".repeat(121));
        assert!(bad(wrap(vec![status])));
        let mut updated = work_activity_json();
        updated["updatedAt"] = serde_json::json!(-1);
        assert!(bad(wrap(vec![updated])));
        let mut due = work_activity_json();
        due["dueAt"] = serde_json::json!(-9_007_199_254_740_992_i64);
        assert!(bad(wrap(vec![due])));
        let mut act_kind = work_activity_json();
        act_kind["actionKind"] = serde_json::json!("act");
        assert!(bad(wrap(vec![act_kind])));
        let mut can_act = work_activity_json();
        can_act["canAct"] = serde_json::json!("yes");
        assert!(bad(wrap(vec![can_act])));
        let mut blocker = work_activity_json();
        blocker["blocker"] = serde_json::json!("");
        assert!(bad(wrap(vec![blocker])));
        let mut rel_unknown = work_activity_json();
        rel_unknown["relationships"] = serde_json::json!(["owner"]);
        assert!(bad(wrap(vec![rel_unknown])));
        let mut rel_approval = work_activity_json();
        rel_approval["relationships"] = serde_json::json!(["approval"]);
        assert!(bad(wrap(vec![rel_approval])));
        let mut rel_dup = work_activity_json();
        rel_dup["relationships"] = serde_json::json!(["team", "team"]);
        assert!(bad(wrap(vec![rel_dup])));
        assert!(bad(wrap(vec![work_activity_json(), work_activity_json()])));
    }

    #[test]
    fn http_activity_work_over_cap_is_unavailable() {
        let rows: Vec<Value> = (0..5001)
            .map(|index| {
                let mut row = work_activity_json();
                row["id"] = serde_json::json!(format!("act-{index}"));
                row
            })
            .collect();
        let (port, _) = hist_http(Ok((200, activity_work_body(rows))));
        assert!(matches!(
            run(port.list_activity_work()),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn http_activity_work_denied_unauthorized_and_transport_map() {
        let error_body = r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#;
        let (port, _) = hist_http(Ok((403, error_body.to_owned())));
        assert!(matches!(
            run(port.list_activity_work()),
            Err(CrmError::Denied(_))
        ));
        let (port, _) = hist_http(Ok((401, error_body.to_owned())));
        assert!(matches!(
            run(port.list_activity_work()),
            Err(CrmError::Unauthorized)
        ));
        let (port, _) = hist_http(Err("down".to_owned()));
        assert!(matches!(
            run(port.list_activity_work()),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn default_port_activity_work_is_unavailable() {
        assert!(matches!(
            run(BarePort.list_activity_work()),
            Err(CrmError::Unavailable(_))
        ));
    }

    fn cal_query() -> CalendarLeadFactsQuery {
        CalendarLeadFactsQuery {
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("dept-1".to_owned()),
            scope_ids: vec!["company-1".to_owned()],
            from: "2026-01-01".to_owned(),
            to: "2026-02-01".to_owned(),
            mode: "team".to_owned(),
            user_id: "user-1".to_owned(),
            person_id: Some("person-1".to_owned()),
            search: "lead".to_owned(),
            limit: 50,
        }
    }

    fn cal_row_json() -> Value {
        serde_json::json!({
            "id": "lead-1",
            "title": "Deal",
            "due_date": "2026-01-15",
            "status": "discovery",
            "version": 3,
            "branch_id": "branch-1",
            "department_id": null,
            "owner_name": "Owner Name",
        })
    }

    fn cal_body(rows: Vec<Value>) -> String {
        serde_json::json!({"data": rows, "context": {"ok": true}}).to_string()
    }

    #[test]
    fn http_calendar_request_shape_and_parse() {
        let mut second = cal_row_json();
        second["id"] = serde_json::json!("lead-2");
        second["title"] = serde_json::json!("Second deal");
        second["department_id"] = serde_json::json!("dept-1");
        second["owner_name"] = Value::Null;
        let (port, log) = hist_http(Ok((200, cal_body(vec![cal_row_json(), second]))));
        let facts = run(port.list_calendar_leads(&cal_query())).expect("calendar leads");
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/calendar-lead-facts?company=company-1&branch=branch-1&department=dept-1&scopes=%5B%22company-1%22%5D&from=2026-01-01&to=2026-02-01&mode=team&user=user-1&person=person-1&search=lead&limit=50"]
        );
        assert_eq!(facts.len(), 2);
        assert_eq!(facts[0].id, "lead-1");
        assert_eq!(facts[0].title, "Deal");
        assert_eq!(facts[0].due_date, "2026-01-15");
        assert_eq!(facts[0].status, "discovery");
        assert_eq!(facts[0].version, 3);
        assert_eq!(facts[0].branch_id, "branch-1");
        assert_eq!(facts[0].department_id, None);
        assert_eq!(facts[0].owner_name.as_deref(), Some("Owner Name"));
        assert_eq!(facts[1].department_id.as_deref(), Some("dept-1"));
        assert_eq!(facts[1].owner_name, None);
    }

    #[test]
    fn http_calendar_minimal_query_omits_optionals() {
        let mut query = cal_query();
        query.branch_id = None;
        query.department_id = None;
        query.person_id = None;
        query.mode = "mine".to_owned();
        query.search = String::new();
        query.limit = 0;
        let (port, log) = hist_http(Ok((200, cal_body(Vec::new()))));
        let facts = run(port.list_calendar_leads(&query)).expect("minimal calendar");
        assert!(facts.is_empty());
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/calendar-lead-facts?company=company-1&scopes=%5B%22company-1%22%5D&from=2026-01-01&to=2026-02-01&mode=mine&user=user-1&search=&limit=0"]
        );
    }

    #[test]
    fn calendar_validate_mirrors_server_bounds() {
        let mut at_ceiling = cal_query();
        at_ceiling.limit = 1_000_000;
        assert!(calendar_suffix_of(&at_ceiling).is_ok());
        let bad = |mutate: &dyn Fn(&mut CalendarLeadFactsQuery)| {
            let mut query = cal_query();
            mutate(&mut query);
            let (port, log) = hist_http(Ok((200, cal_body(Vec::new()))));
            let rejected = matches!(
                run(port.list_calendar_leads(&query)),
                Err(CrmError::Invalid(_))
            );
            assert!(rejected);
            assert!(log.lock().expect("log lock").is_empty());
        };
        bad(&|query| query.company_id = String::new());
        bad(&|query| query.company_id = "x".repeat(201));
        bad(&|query| query.branch_id = Some("a\u{0001}".to_owned()));
        bad(&|query| query.department_id = Some(String::new()));
        bad(&|query| query.scope_ids = vec!["".to_owned()]);
        bad(&|query| query.scope_ids = vec!["a\u{0001}".to_owned()]);
        bad(&|query| query.scope_ids = vec!["s".repeat(60); 40]);
        bad(&|query| query.from = String::new());
        bad(&|query| query.to = "x".repeat(201));
        bad(&|query| query.mode = "all".to_owned());
        bad(&|query| query.user_id = String::new());
        bad(&|query| query.person_id = Some("a\nb".to_owned()));
        bad(&|query| query.search = "x".repeat(2_001));
        bad(&|query| query.limit = -1);
        bad(&|query| query.limit = 1_000_001);
    }

    #[test]
    fn http_calendar_malformed_replies_are_unavailable() {
        let bad = |body: String| {
            let (port, _) = hist_http(Ok((200, body)));
            matches!(
                run(port.list_calendar_leads(&cal_query())),
                Err(CrmError::Unavailable(_))
            )
        };
        assert!(bad("{}".to_owned()));
        assert!(bad("not json".to_owned()));
        assert!(bad(r#"{"data":{},"context":{}}"#.to_owned()));
        let mut missing = cal_row_json();
        missing.as_object_mut().expect("object").remove("status");
        assert!(bad(cal_body(vec![missing])));
        let mut extra = cal_row_json();
        extra["unexpected"] = serde_json::json!("x");
        assert!(bad(cal_body(vec![extra])));
        let mut version = cal_row_json();
        version["version"] = serde_json::json!(-1);
        assert!(bad(cal_body(vec![version])));
        let mut float_version = cal_row_json();
        float_version["version"] = serde_json::json!(1.5);
        assert!(bad(cal_body(vec![float_version])));
        let mut title = cal_row_json();
        title["title"] = serde_json::json!("a\u{0001}b");
        assert!(bad(cal_body(vec![title])));
        let mut dept = cal_row_json();
        dept["department_id"] = serde_json::json!(7);
        assert!(bad(cal_body(vec![dept])));
        let mut owner = cal_row_json();
        owner["owner_name"] = serde_json::json!("x".repeat(2_001));
        assert!(bad(cal_body(vec![owner])));
        assert!(bad(cal_body(vec![cal_row_json(), cal_row_json()])));
    }

    #[test]
    fn http_calendar_over_limit_is_unavailable() {
        let mut query = cal_query();
        query.limit = 1;
        let mut second = cal_row_json();
        second["id"] = serde_json::json!("lead-2");
        let (port, _) = hist_http(Ok((200, cal_body(vec![cal_row_json(), second]))));
        assert!(matches!(
            run(port.list_calendar_leads(&query)),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn http_calendar_denied_unauthorized_invalid_and_transport_map() {
        let error_body = r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#;
        let (port, _) = hist_http(Ok((403, error_body.to_owned())));
        assert!(matches!(
            run(port.list_calendar_leads(&cal_query())),
            Err(CrmError::Denied(_))
        ));
        let (port, _) = hist_http(Ok((401, error_body.to_owned())));
        assert!(matches!(
            run(port.list_calendar_leads(&cal_query())),
            Err(CrmError::Unauthorized)
        ));
        let (port, _) = hist_http(Ok((422, error_body.to_owned())));
        assert!(matches!(
            run(port.list_calendar_leads(&cal_query())),
            Err(CrmError::Invalid(_))
        ));
        let (port, _) = hist_http(Err("down".to_owned()));
        assert!(matches!(
            run(port.list_calendar_leads(&cal_query())),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn default_port_calendar_is_unavailable() {
        assert!(matches!(
            run(BarePort.list_calendar_leads(&cal_query())),
            Err(CrmError::Unavailable(_))
        ));
    }

    fn proj_counts_query() -> OpportunityCountsQuery {
        OpportunityCountsQuery {
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("dept-1".to_owned()),
            customer_ids: vec!["customer-1".to_owned(), "customer-2".to_owned()],
        }
    }

    fn proj_open_query() -> OpenOpportunitiesQuery {
        OpenOpportunitiesQuery {
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            customer_id: "customer-1".to_owned(),
        }
    }

    fn proj_count_row_json() -> Value {
        serde_json::json!({"customer_id": "customer-1", "count": 2})
    }

    fn proj_open_row_json() -> Value {
        serde_json::json!({
            "id": "lead-1",
            "title": "Deal",
            "due_date": "2026-01-15",
            "stage": "discovery",
            "close_date": "2026-02-01",
            "expected_minor": 12500,
            "currency": "THB",
        })
    }

    #[test]
    fn http_opportunity_counts_request_shape_and_parse() {
        let mut second = proj_count_row_json();
        second["customer_id"] = serde_json::json!("customer-2");
        second["count"] = serde_json::json!(0);
        let (port, log) = hist_http(Ok((200, cal_body(vec![proj_count_row_json(), second]))));
        let counts = run(port.get_opportunity_counts(&proj_counts_query())).expect("counts");
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/sales-projection/opportunity-counts?company=company-1&branch=branch-1&department=dept-1&customers=customer-1%2Ccustomer-2"]
        );
        assert_eq!(counts.len(), 2);
        assert_eq!(counts[0].customer_id, "customer-1");
        assert_eq!(counts[0].count, 2);
        assert_eq!(counts[1].customer_id, "customer-2");
        assert_eq!(counts[1].count, 0);
    }

    #[test]
    fn http_open_opportunities_request_shape_and_parse() {
        let (port, log) = hist_http(Ok((200, cal_body(vec![proj_open_row_json()]))));
        let rows = run(port.get_open_opportunities(&proj_open_query())).expect("open");
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/sales-projection/open-opportunities?company=company-1&branch=branch-1&customer=customer-1"]
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "lead-1");
        assert_eq!(rows[0].title, "Deal");
        assert_eq!(rows[0].due_date, "2026-01-15");
        assert_eq!(rows[0].stage, "discovery");
        assert_eq!(rows[0].close_date, "2026-02-01");
        assert_eq!(rows[0].expected_minor, 12_500);
        assert_eq!(rows[0].currency, "THB");
    }

    #[test]
    fn http_projection_minimal_queries_omit_optionals() {
        let mut counts = proj_counts_query();
        counts.branch_id = None;
        counts.department_id = None;
        counts.customer_ids = vec!["customer-1".to_owned()];
        let (port, log) = hist_http(Ok((200, cal_body(Vec::new()))));
        assert!(run(port.get_opportunity_counts(&counts))
            .expect("minimal counts")
            .is_empty());
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/sales-projection/opportunity-counts?company=company-1&customers=customer-1"]
        );
        let mut open = proj_open_query();
        open.branch_id = None;
        let (port, log) = hist_http(Ok((200, cal_body(Vec::new()))));
        assert!(run(port.get_open_opportunities(&open))
            .expect("minimal open")
            .is_empty());
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/sales-projection/open-opportunities?company=company-1&customer=customer-1"]
        );
    }

    #[test]
    fn projection_validate_mirrors_server_bounds() {
        let mut at_ceiling = proj_counts_query();
        at_ceiling.customer_ids = (0..1_024).map(|index| format!("c{index}")).collect();
        assert!(opportunity_counts_suffix(&at_ceiling).is_ok());
        assert!(open_opportunities_suffix(&proj_open_query()).is_ok());
        let bad_counts = |mutate: &dyn Fn(&mut OpportunityCountsQuery)| {
            let mut query = proj_counts_query();
            mutate(&mut query);
            let (port, log) = hist_http(Ok((200, cal_body(Vec::new()))));
            assert!(matches!(
                run(port.get_opportunity_counts(&query)),
                Err(CrmError::Invalid(_))
            ));
            assert!(log.lock().expect("log lock").is_empty());
        };
        bad_counts(&|query| query.company_id = String::new());
        bad_counts(&|query| query.company_id = "x".repeat(201));
        bad_counts(&|query| query.branch_id = Some("a\u{0001}".to_owned()));
        bad_counts(&|query| query.department_id = Some(String::new()));
        bad_counts(&|query| query.customer_ids = Vec::new());
        bad_counts(&|query| query.customer_ids = vec!["a,b".to_owned()]);
        bad_counts(&|query| query.customer_ids = vec!["a\u{0001}".to_owned()]);
        bad_counts(&|query| {
            query.customer_ids = (0..1_025).map(|index| format!("c{index}")).collect();
        });
        bad_counts(&|query| query.customer_ids = vec!["x".repeat(200); 42]);
        let bad_open = |mutate: &dyn Fn(&mut OpenOpportunitiesQuery)| {
            let mut query = proj_open_query();
            mutate(&mut query);
            let (port, log) = hist_http(Ok((200, cal_body(Vec::new()))));
            assert!(matches!(
                run(port.get_open_opportunities(&query)),
                Err(CrmError::Invalid(_))
            ));
            assert!(log.lock().expect("log lock").is_empty());
        };
        bad_open(&|query| query.company_id = String::new());
        bad_open(&|query| query.branch_id = Some("a\nb".to_owned()));
        bad_open(&|query| query.customer_id = String::new());
        bad_open(&|query| query.customer_id = "x".repeat(201));
    }

    #[test]
    fn http_projection_malformed_replies_are_unavailable() {
        let bad_counts = |body: String| {
            let (port, _) = hist_http(Ok((200, body)));
            matches!(
                run(port.get_opportunity_counts(&proj_counts_query())),
                Err(CrmError::Unavailable(_))
            )
        };
        assert!(bad_counts("{}".to_owned()));
        assert!(bad_counts("not json".to_owned()));
        assert!(bad_counts(r#"{"data":{},"context":{}}"#.to_owned()));
        let mut missing = proj_count_row_json();
        missing.as_object_mut().expect("object").remove("count");
        assert!(bad_counts(cal_body(vec![missing])));
        let mut extra = proj_count_row_json();
        extra["unexpected"] = serde_json::json!("x");
        assert!(bad_counts(cal_body(vec![extra])));
        let mut negative = proj_count_row_json();
        negative["count"] = serde_json::json!(-1);
        assert!(bad_counts(cal_body(vec![negative])));
        let mut fractional = proj_count_row_json();
        fractional["count"] = serde_json::json!(1.5);
        assert!(bad_counts(cal_body(vec![fractional])));
        let mut control = proj_count_row_json();
        control["customer_id"] = serde_json::json!("a\u{0001}b");
        assert!(bad_counts(cal_body(vec![control])));
        assert!(bad_counts(cal_body(vec![
            proj_count_row_json(),
            proj_count_row_json()
        ])));
        let mut unrequested = proj_count_row_json();
        unrequested["customer_id"] = serde_json::json!("customer-9");
        assert!(bad_counts(cal_body(vec![unrequested])));
        let bad_open = |body: String| {
            let (port, _) = hist_http(Ok((200, body)));
            matches!(
                run(port.get_open_opportunities(&proj_open_query())),
                Err(CrmError::Unavailable(_))
            )
        };
        assert!(bad_open("{}".to_owned()));
        let mut missing = proj_open_row_json();
        missing.as_object_mut().expect("object").remove("currency");
        assert!(bad_open(cal_body(vec![missing])));
        let mut extra = proj_open_row_json();
        extra["unexpected"] = serde_json::json!("x");
        assert!(bad_open(cal_body(vec![extra])));
        let mut negative = proj_open_row_json();
        negative["expected_minor"] = serde_json::json!(-1);
        assert!(bad_open(cal_body(vec![negative])));
        let mut text_minor = proj_open_row_json();
        text_minor["expected_minor"] = serde_json::json!("12500");
        assert!(bad_open(cal_body(vec![text_minor])));
        let mut title = proj_open_row_json();
        title["title"] = serde_json::json!("x".repeat(2_001));
        assert!(bad_open(cal_body(vec![title])));
        let mut stage = proj_open_row_json();
        stage["stage"] = serde_json::json!("");
        assert!(bad_open(cal_body(vec![stage])));
        assert!(bad_open(cal_body(vec![
            proj_open_row_json(),
            proj_open_row_json()
        ])));
    }

    #[test]
    fn http_projection_over_bounds_are_unavailable() {
        let mut second = proj_count_row_json();
        second["customer_id"] = serde_json::json!("customer-2");
        let mut third = proj_count_row_json();
        third["customer_id"] = serde_json::json!("customer-3");
        let (port, _) = hist_http(Ok((200, cal_body(vec![
            proj_count_row_json(),
            second,
            third,
        ]))));
        assert!(matches!(
            run(port.get_opportunity_counts(&proj_counts_query())),
            Err(CrmError::Unavailable(_))
        ));
        let rows: Vec<Value> = (0..31)
            .map(|index| {
                let mut row = proj_open_row_json();
                row["id"] = serde_json::json!(format!("lead-{index}"));
                row
            })
            .collect();
        let (port, _) = hist_http(Ok((200, cal_body(rows))));
        assert!(matches!(
            run(port.get_open_opportunities(&proj_open_query())),
            Err(CrmError::Unavailable(_))
        ));
        let rows: Vec<Value> = (0..30)
            .map(|index| {
                let mut row = proj_open_row_json();
                row["id"] = serde_json::json!(format!("lead-{index}"));
                row
            })
            .collect();
        let (port, _) = hist_http(Ok((200, cal_body(rows))));
        assert_eq!(
            run(port.get_open_opportunities(&proj_open_query()))
                .expect("thirty rows")
                .len(),
            30
        );
    }

    #[test]
    fn http_projection_denied_unauthorized_invalid_and_transport_map() {
        let error_body = r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#;
        let (port, _) = hist_http(Ok((403, error_body.to_owned())));
        assert!(matches!(
            run(port.get_opportunity_counts(&proj_counts_query())),
            Err(CrmError::Denied(_))
        ));
        let (port, _) = hist_http(Ok((401, error_body.to_owned())));
        assert!(matches!(
            run(port.get_open_opportunities(&proj_open_query())),
            Err(CrmError::Unauthorized)
        ));
        let (port, _) = hist_http(Ok((422, error_body.to_owned())));
        assert!(matches!(
            run(port.get_opportunity_counts(&proj_counts_query())),
            Err(CrmError::Invalid(_))
        ));
        let (port, _) = hist_http(Err("down".to_owned()));
        assert!(matches!(
            run(port.get_open_opportunities(&proj_open_query())),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn default_port_projection_is_unavailable() {
        assert!(matches!(
            run(BarePort.get_opportunity_counts(&proj_counts_query())),
            Err(CrmError::Unavailable(_))
        ));
        assert!(matches!(
            run(BarePort.get_open_opportunities(&proj_open_query())),
            Err(CrmError::Unavailable(_))
        ));
    }

    const MARKETING_BODY: &str = r##"{"filters":{"from":"2026-01-01","to":"2026-01-31","branchId":"br1","ownerId":"u1"},"metrics":[{"id":"received","unit":"count","formula":"Distinct candidates received from a form in the selected dates","source":"marketing_lead_candidates","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Form submissions","value":4,"drilldown":["cand-1","cand-2","cand-3","cand-4"]},{"id":"qualified","unit":"count","formula":"Distinct handed-off CRM leads with a qualification event by the end date","source":"crm_case_events","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Qualified in CRM","value":null,"drilldown":[]}],"definitions":[{"id":"firstTouch","unit":"count / minor THB / ratio","formula":"One distinct handed-off lead assigned to its earliest evidence touch","source":"marketing_touches + crm_opportunities + finance_journals + marketing_campaign_costs","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok"}],"firstTouch":[{"campaignId":"camp-1","source":"form","leads":2,"wins":1,"costMinor":1000,"recognizedMinor":1500,"roi":0.5,"roiReason":null,"candidateIds":["cand-1","cand-2"],"leadIds":["lead-1","lead-2"]}],"lastTouch":[{"campaignId":null,"source":"No evidence","leads":1,"wins":0,"costMinor":null,"recognizedMinor":0,"roi":null,"roiReason":"No campaign touch evidence.","candidateIds":["cand-3"],"leadIds":["lead-3"]}],"unattributed":1,"unattributedCandidateIds":["cand-3"]}"##;

    fn mkt_filters() -> ReportFilters {
        ReportFilters {
            from: Some("2026-01-01".to_owned()),
            to: Some("2026-01-31".to_owned()),
            branch_id: Some("br1".to_owned()),
            property_id: None,
            campaign_id: None,
            owner_id: Some("u1".to_owned()),
        }
    }

    #[test]
    fn http_marketing_report_parse_and_request_shape() {
        let (port, log) = hist_http(Ok((200, MARKETING_BODY.to_owned())));
        let view = run(port.get_marketing_report(&mkt_filters())).expect("marketing report");
        assert_eq!(view.from, "2026-01-01");
        assert_eq!(view.to, "2026-01-31");
        assert_eq!(view.branch_id.as_deref(), Some("br1"));
        assert_eq!(view.property_id, None);
        assert_eq!(view.campaign_id, None);
        assert_eq!(view.owner_id.as_deref(), Some("u1"));
        assert_eq!(view.metrics.len(), 2);
        assert_eq!(view.metrics[0].id, "received");
        assert_eq!(view.metrics[0].value, super::ReportValue::Int(4));
        assert_eq!(view.metrics[1].value, super::ReportValue::None);
        assert_eq!(view.definitions.len(), 1);
        assert_eq!(view.definitions[0].id, "firstTouch");
        assert_eq!(view.first_touch.len(), 1);
        let first = &view.first_touch[0];
        assert_eq!(first.campaign_id.as_deref(), Some("camp-1"));
        assert_eq!(first.source, "form");
        assert_eq!(first.leads, 2);
        assert_eq!(first.wins, 1);
        assert_eq!(first.cost_minor, Some(1000));
        assert_eq!(first.recognized_minor, 1500);
        assert_eq!(first.roi, Some(0.5));
        assert_eq!(first.roi_reason, None);
        assert_eq!(first.candidate_ids, ["cand-1", "cand-2"]);
        assert_eq!(first.lead_ids, ["lead-1", "lead-2"]);
        let last = &view.last_touch[0];
        assert_eq!(last.campaign_id, None);
        assert_eq!(last.cost_minor, None);
        assert_eq!(last.roi, None);
        assert_eq!(
            last.roi_reason.as_deref(),
            Some("No campaign touch evidence.")
        );
        assert_eq!(view.unattributed, Some(1));
        assert_eq!(view.unattributed_candidate_ids, ["cand-3"]);
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0],
            "https://host.test/api/v1/holdings/acme/reports/crm-marketing?kind=marketing&from=2026-01-01&to=2026-01-31&branchId=br1&ownerId=u1"
        );
    }

    #[test]
    fn http_marketing_report_malformed_is_unavailable() {
        let cases = [
            MARKETING_BODY.replace("\"leads\":2", "\"leads\":-1"),
            MARKETING_BODY.replace("\"leads\":2,\"wins\":1", "\"leads\":2,\"wins\":3"),
            MARKETING_BODY.replace("\"costMinor\":1000", "\"costMinor\":null"),
            MARKETING_BODY.replace("\"costMinor\":1000", "\"costMinor\":0"),
            MARKETING_BODY.replace(
                "\"roi\":0.5,\"roiReason\":null",
                "\"roi\":0.5,\"roiReason\":\"Cost unavailable.\"",
            ),
            MARKETING_BODY.replace(
                "\"roi\":null,\"roiReason\":\"No campaign touch evidence.\"",
                "\"roi\":null,\"roiReason\":null",
            ),
            MARKETING_BODY.replace(
                "\"campaignId\":null,\"source\":\"No evidence\",\"leads\":1,\"wins\":0,\"costMinor\":null",
                "\"campaignId\":null,\"source\":\"No evidence\",\"leads\":1,\"wins\":0,\"costMinor\":1000",
            ),
            MARKETING_BODY.replace("\"roi\":0.5", "\"roi\":\"0.5\""),
            MARKETING_BODY.replace("\"unattributed\":1", "\"unattributed\":\"1\""),
            MARKETING_BODY.replace("\"branchId\":\"br1\"", "\"branchId\":\"br9\""),
            MARKETING_BODY.replace("\"id\":\"qualified\"", "\"id\":\"received\""),
            format!("{{\"data\":{MARKETING_BODY}}}"),
        ];
        for body in cases.iter() {
            let (port, _) = hist_http(Ok((200, body.clone())));
            assert!(matches!(
                run(port.get_marketing_report(&mkt_filters())),
                Err(CrmError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn http_marketing_report_zero_cost_without_roi_parses() {
        let body = MARKETING_BODY
            .replace("\"costMinor\":1000", "\"costMinor\":0")
            .replace("\"roi\":0.5", "\"roi\":null")
            .replace(
                "\"roiReason\":null",
                "\"roiReason\":\"Posted campaign cost must be greater than zero.\"",
            );
        let (port, _) = hist_http(Ok((200, body)));
        let view = run(port.get_marketing_report(&mkt_filters())).expect("zero cost report");
        let first = &view.first_touch[0];
        assert_eq!(first.cost_minor, Some(0));
        assert_eq!(first.roi, None);
        assert_eq!(
            first.roi_reason.as_deref(),
            Some("Posted campaign cost must be greater than zero.")
        );
    }

    #[test]
    fn http_marketing_report_denied_and_unauthorized_map() {
        let denied = r#"{"error":{"code":"REPORT_ACCESS_REQUIRED","message":"The original current report authority and purchased history are required."}}"#;
        let (port, _) = hist_http(Ok((403, denied.to_owned())));
        assert_eq!(
            run(port.get_marketing_report(&mkt_filters())).expect_err("denied marketing report"),
            CrmError::Denied(
                "The original current report authority and purchased history are required."
                    .to_owned()
            )
        );
        let (port, _) = hist_http(Ok((401, denied.to_owned())));
        assert!(matches!(
            run(port.get_marketing_report(&mkt_filters())),
            Err(CrmError::Unauthorized)
        ));
        let (port, _) = hist_http(Err("down".to_owned()));
        assert!(matches!(
            run(port.get_marketing_report(&mkt_filters())),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn http_marketing_report_validation_never_calls_transport() {
        let (port, log) = hist_http(Ok((200, MARKETING_BODY.to_owned())));
        let mut reversed = mkt_filters();
        reversed.from = Some("2026-02-01".to_owned());
        assert!(matches!(
            run(port.get_marketing_report(&reversed)),
            Err(CrmError::Invalid(_))
        ));
        let mut long_id = mkt_filters();
        long_id.campaign_id = Some("x".repeat(201));
        assert!(matches!(
            run(port.get_marketing_report(&long_id)),
            Err(CrmError::Invalid(_))
        ));
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn http_marketing_report_blank_filters_send_kind_only() {
        let blank_body = MARKETING_BODY.replace(",\"branchId\":\"br1\",\"ownerId\":\"u1\"", "");
        let (port, log) = hist_http(Ok((200, blank_body)));
        let blank = ReportFilters {
            from: Some("  ".to_owned()),
            to: None,
            branch_id: Some(String::new()),
            property_id: None,
            campaign_id: None,
            owner_id: None,
        };
        let view = run(port.get_marketing_report(&blank)).expect("blank marketing filters");
        assert_eq!(view.branch_id, None);
        assert_eq!(view.owner_id, None);
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(
            calls[0],
            "https://host.test/api/v1/holdings/acme/reports/crm-marketing?kind=marketing"
        );
    }

    #[test]
    fn marketing_suffix_keeps_server_query_bound() {
        assert_eq!(
            marketing_report_suffix_of(&ReportFilters::default()).expect("blank marketing suffix"),
            "/reports/crm-marketing?kind=marketing"
        );
        assert_eq!(
            marketing_report_suffix_of(&mkt_filters()).expect("marketing suffix"),
            "/reports/crm-marketing?kind=marketing&from=2026-01-01&to=2026-01-31&branchId=br1&ownerId=u1"
        );
        let mut near_limit = ReportFilters::default();
        near_limit.branch_id = Some("x".repeat(4085));
        assert!(report_suffix_of(&near_limit).is_ok());
        assert!(matches!(
            marketing_report_suffix_of(&near_limit),
            Err(CrmError::Invalid(_))
        ));
    }

    #[test]
    fn default_port_marketing_report_is_unavailable() {
        assert!(matches!(
            run(BarePort.get_marketing_report(&mkt_filters())),
            Err(CrmError::Unavailable(_))
        ));
    }

    fn mkt_asset_form(intent: &str) -> MarketingAssetCreate {
        MarketingAssetCreate {
            kind: "form".to_owned(),
            name: "Contact form".to_owned(),
            headline: "Talk to us".to_owned(),
            summary: "We reply within a day.".to_owned(),
            reference: String::new(),
            consent_required: true,
            content_asset_id: None,
            content_version: None,
            media_publication_id: None,
            intent: intent.to_owned(),
        }
    }

    #[test]
    fn marketing_asset_key_stable_per_intent_and_distinct_for_new_intent() {
        let first = mkt_asset_form("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let replay = first.clone();
        let repeat = mkt_asset_form("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(marketing_asset_key(&first), marketing_asset_key(&replay));
        assert_ne!(marketing_asset_key(&first), marketing_asset_key(&repeat));
        let key = marketing_asset_key(&first);
        assert!(valid_command_key(&key));
    }

    #[test]
    fn marketing_asset_body_mirrors_owner_draft_shape() {
        let form = mkt_asset_form("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let body = marketing_asset_body(&form);
        assert_eq!(body["entity"], "asset");
        assert_eq!(body["action"], "create");
        assert_eq!(body["kind"], "form");
        assert_eq!(body["configuration"]["consentRequired"], true);
        assert!(body["configuration"].get("contentAssetId").is_none());
        assert_eq!(body["preview"]["headline"], "Talk to us");
        assert_eq!(body["preview"]["summary"], "We reply within a day.");
        let linked = MarketingAssetCreate {
            content_asset_id: Some("content-1".to_owned()),
            content_version: Some(2),
            media_publication_id: Some("pub-9".to_owned()),
            ..mkt_asset_form("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        };
        let body = marketing_asset_body(&linked);
        assert_eq!(body["configuration"]["contentAssetId"], "content-1");
        assert_eq!(body["configuration"]["contentVersion"], 2);
        assert_eq!(body["configuration"]["mediaPublicationId"], "pub-9");
        let profile = MarketingAssetCreate {
            kind: "provider".to_owned(),
            headline: String::new(),
            summary: "Reviewed delivery profile.".to_owned(),
            reference: "vendor-review-7".to_owned(),
            consent_required: false,
            ..mkt_asset_form("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        };
        let body = marketing_asset_body(&profile);
        assert_eq!(body["kind"], "provider");
        assert_eq!(body["configuration"]["reference"], "vendor-review-7");
        assert_eq!(body["preview"]["summary"], "Reviewed delivery profile.");
    }

    #[test]
    fn marketing_asset_validation_mirrors_editor_schema() {
        let form = mkt_asset_form("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert!(validate_marketing_asset_create(&form).is_ok());
        let no_consent = MarketingAssetCreate {
            consent_required: false,
            ..form.clone()
        };
        assert!(matches!(
            validate_marketing_asset_create(&no_consent),
            Err(CrmError::Invalid(_))
        ));
        let media_only = MarketingAssetCreate {
            media_publication_id: Some("pub-9".to_owned()),
            ..form.clone()
        };
        assert!(validate_marketing_asset_create(&media_only).is_err());
        let unpaired = MarketingAssetCreate {
            content_asset_id: Some("content-1".to_owned()),
            ..form.clone()
        };
        assert!(validate_marketing_asset_create(&unpaired).is_err());
        let short_summary = MarketingAssetCreate {
            kind: "domain".to_owned(),
            headline: String::new(),
            summary: "no".to_owned(),
            reference: "dns-review-3".to_owned(),
            consent_required: false,
            ..form.clone()
        };
        assert!(validate_marketing_asset_create(&short_summary).is_err());
    }

    #[test]
    fn marketing_asset_receipt_matches_only_key_derived_draft() {
        let form = mkt_asset_form("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let key = marketing_asset_key(&form);
        let receipt = MarketingAssetReceipt {
            id: format!("marketing-form-{key}"),
            status: "draft".to_owned(),
            version: 1,
        };
        assert!(marketing_asset_receipt_matches(&receipt, &form));
        assert!(!marketing_asset_receipt_matches(
            &MarketingAssetReceipt {
                status: "active".to_owned(),
                ..receipt.clone()
            },
            &form
        ));
        assert!(!marketing_asset_receipt_matches(
            &MarketingAssetReceipt {
                id: "marketing-form-other".to_owned(),
                ..receipt
            },
            &form
        ));
    }

    struct MktAssetRec {
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: Result<(u16, String), String>,
    }

    impl Transport for MktAssetRec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                url.to_owned(),
                body.to_owned(),
                headers.to_vec(),
            ));
            match &self.reply {
                Ok((status, reply_body)) => Ok(TransportResponse {
                    status: *status,
                    body: reply_body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    fn mkt_asset_http(
        reply: Result<(u16, String), String>,
    ) -> (
        HttpCrmPort<MktAssetRec>,
        Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let transport = MktAssetRec {
            calls: calls.clone(),
            reply,
        };
        (
            HttpCrmPort::new("https://host.test", "acme", Vec::new(), transport),
            calls,
        )
    }

    #[test]
    fn http_marketing_asset_create_posts_scoped_draft_and_matches_receipt() {
        let form = mkt_asset_form("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let key = marketing_asset_key(&form);
        let reply_body = format!(
            r#"{{"data":{{"id":"marketing-form-{key}","status":"draft","version":1}}}}"#
        );
        let (port, calls) = mkt_asset_http(Ok((200, reply_body)));
        let receipt = run(port.create_marketing_asset(&form)).expect("asset draft");
        assert_eq!(receipt.id, format!("marketing-form-{key}"));
        assert_eq!(receipt.status, "draft");
        assert_eq!(receipt.version, 1);
        let calls = calls.lock().expect("calls lock").clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "https://host.test/api/v1/holdings/acme/marketing/assets"
        );
        assert_eq!(calls[0].1, marketing_asset_body(&form).to_string());
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == &key));
    }

    #[test]
    fn http_marketing_asset_create_mismatched_receipt_is_unavailable() {
        let form = mkt_asset_form("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let (port, _) = mkt_asset_http(Ok((
            200,
            r#"{"data":{"id":"marketing-form-other","status":"draft","version":1}}"#
                .to_owned(),
        )));
        assert!(matches!(
            run(port.create_marketing_asset(&form)),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn http_marketing_asset_create_validation_never_calls_transport() {
        let (port, calls) = mkt_asset_http(Ok((200, "{}".to_owned())));
        let invalid = MarketingAssetCreate {
            consent_required: false,
            ..mkt_asset_form("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        };
        assert!(matches!(
            run(port.create_marketing_asset(&invalid)),
            Err(CrmError::Invalid(_))
        ));
        assert!(calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn default_port_marketing_asset_create_is_unavailable() {
        assert!(matches!(
            run(BarePort.create_marketing_asset(&mkt_asset_form(
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            ))),
            Err(CrmError::Unavailable(_))
        ));
    }

    fn attach_account_query() -> AttachmentAccountQuery {
        AttachmentAccountQuery {
            target_id: "account-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            user_id: "user-1".to_owned(),
            department_id: Some("dept-1".to_owned()),
        }
    }

    fn attach_opportunity_query() -> AttachmentOpportunityQuery {
        AttachmentOpportunityQuery {
            target_id: "opportunity-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
        }
    }

    #[test]
    fn http_attachment_account_request_shape_and_parse() {
        let body = r#"{"data":{"company_id":"company-1","version":3},"context":{"userId":"user-1"}}"#;
        let (port, log) = hist_http(Ok((200, body.to_owned())));
        let found = run(port.get_attachment_account_policy(&attach_account_query()))
            .expect("attachment account policy");
        assert_eq!(
            found,
            Some(AttachmentAccountPolicy {
                company_id: "company-1".to_owned(),
                version: 3,
            })
        );
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/attachment-policy/account?id=account-1&company=company-1&user=user-1&branch=branch-1&department=dept-1"]
        );
    }

    #[test]
    fn http_attachment_opportunity_request_shape_and_parse() {
        let body = r#"{"data":{"company_id":"company-1","branch_id":"branch-1","department_id":null,"owner_id":"owner-1","version":2,"owner_eligible":1},"context":{}}"#;
        let (port, log) = hist_http(Ok((200, body.to_owned())));
        let found = run(port.get_attachment_opportunity_policy(&attach_opportunity_query()))
            .expect("attachment opportunity policy");
        assert_eq!(
            found,
            Some(AttachmentOpportunityPolicy {
                company_id: "company-1".to_owned(),
                branch_id: "branch-1".to_owned(),
                department_id: None,
                owner_id: "owner-1".to_owned(),
                version: 2,
                owner_eligible: true,
            })
        );
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/attachment-policy/opportunity?id=opportunity-1&company=company-1&branch=branch-1"]
        );
    }

    #[test]
    fn attachment_policy_null_data_is_none() {
        let (port, _) = hist_http(Ok((200, r#"{"data":null,"context":{}}"#.to_owned())));
        assert_eq!(
            run(port.get_attachment_account_policy(&attach_account_query())).expect("null account"),
            None
        );
        let (port, _) = hist_http(Ok((200, r#"{"data":null,"context":{}}"#.to_owned())));
        assert_eq!(
            run(port.get_attachment_opportunity_policy(&attach_opportunity_query()))
                .expect("null opportunity"),
            None
        );
    }

    #[test]
    fn attachment_policy_malformed_is_unavailable() {
        let extra = serde_json::json!({"company_id": "company-1", "version": 1, "extra": true});
        assert!(matches!(
            attachment_account_of(&extra, "company-1"),
            Err(CrmError::Unavailable(_))
        ));
        let negative = serde_json::json!({"company_id": "company-1", "version": -1});
        assert!(matches!(
            attachment_account_of(&negative, "company-1"),
            Err(CrmError::Unavailable(_))
        ));
        let ineligible = serde_json::json!({
            "company_id": "company-1",
            "branch_id": "branch-1",
            "department_id": "dept-1",
            "owner_id": "owner-1",
            "version": 2,
            "owner_eligible": 0,
        });
        assert_eq!(
            attachment_opportunity_of(&ineligible, "company-1", None, None)
                .expect("eligible flag zero"),
            Some(AttachmentOpportunityPolicy {
                company_id: "company-1".to_owned(),
                branch_id: "branch-1".to_owned(),
                department_id: Some("dept-1".to_owned()),
                owner_id: "owner-1".to_owned(),
                version: 2,
                owner_eligible: false,
            })
        );
        let mut bad_eligible = ineligible.clone();
        bad_eligible["owner_eligible"] = serde_json::json!(2);
        assert!(matches!(
            attachment_opportunity_of(&bad_eligible, "company-1", None, None),
            Err(CrmError::Unavailable(_))
        ));
        let mut missing_owner = ineligible.clone();
        missing_owner
            .as_object_mut()
            .expect("object")
            .remove("owner_id");
        assert!(matches!(
            attachment_opportunity_of(&missing_owner, "company-1", None, None),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn attachment_policy_scope_mismatch_is_unavailable() {
        let account = serde_json::json!({"company_id": "company-1", "version": 1});
        assert!(matches!(
            attachment_account_of(&account, "company-2"),
            Err(CrmError::Unavailable(_))
        ));
        assert_eq!(
            attachment_account_of(&account, "company-1").expect("matching company"),
            Some(AttachmentAccountPolicy {
                company_id: "company-1".to_owned(),
                version: 1,
            })
        );
        let opportunity = serde_json::json!({
            "company_id": "company-1",
            "branch_id": "branch-1",
            "department_id": null,
            "owner_id": "owner-1",
            "version": 2,
            "owner_eligible": 1,
        });
        for (company, branch, department) in [
            ("company-2", None, None),
            ("company-1", Some("branch-2"), None),
            ("company-1", None, Some("dept-1")),
            ("company-1", Some("branch-1"), Some("dept-1")),
        ] {
            assert!(matches!(
                attachment_opportunity_of(&opportunity, company, branch, department),
                Err(CrmError::Unavailable(_))
            ));
        }
        assert!(
            attachment_opportunity_of(&opportunity, "company-1", Some("branch-1"), None)
                .expect("matching scope")
                .is_some()
        );
    }

    #[test]
    fn http_attachment_validation_never_calls_transport() {
        let (port, log) = hist_http(Ok((200, r#"{"data":null,"context":{}}"#.to_owned())));
        let mut empty_target = attach_account_query();
        empty_target.target_id = String::new();
        assert!(matches!(
            run(port.get_attachment_account_policy(&empty_target)),
            Err(CrmError::Invalid(_))
        ));
        let mut control_user = attach_account_query();
        control_user.user_id = "user\u{0001}".to_owned();
        assert!(matches!(
            run(port.get_attachment_account_policy(&control_user)),
            Err(CrmError::Invalid(_))
        ));
        let mut long_company = attach_opportunity_query();
        long_company.company_id = "x".repeat(201);
        assert!(matches!(
            run(port.get_attachment_opportunity_policy(&long_company)),
            Err(CrmError::Invalid(_))
        ));
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn attachment_suffix_keeps_server_query_bound() {
        let near = AttachmentAccountQuery {
            target_id: "x".repeat(200),
            company_id: "x".repeat(200),
            branch_id: Some("x".repeat(200)),
            user_id: "x".repeat(200),
            department_id: Some("x".repeat(200)),
        };
        assert!(attachment_account_suffix(&near).is_ok());
        let over = AttachmentAccountQuery {
            target_id: "é".repeat(200),
            company_id: "é".repeat(200),
            branch_id: None,
            user_id: "user-1".to_owned(),
            department_id: None,
        };
        assert!(matches!(
            attachment_account_suffix(&over),
            Err(CrmError::Invalid(_))
        ));
        assert_eq!(
            attachment_opportunity_suffix(&attach_opportunity_query()).expect("opportunity suffix"),
            "/attachment-policy/opportunity?id=opportunity-1&company=company-1&branch=branch-1"
        );
    }

    #[test]
    fn http_attachment_denied_and_unauthorized_map() {
        let denied = r#"{"error":{"code":"CRM_SCOPE_REQUIRED","message":"Choose the current authorized Company workspace."}}"#;
        let (port, _) = hist_http(Ok((403, denied.to_owned())));
        assert_eq!(
            run(port.get_attachment_account_policy(&attach_account_query()))
                .expect_err("denied attachment account"),
            CrmError::Denied("Choose the current authorized Company workspace.".to_owned())
        );
        let (port, _) = hist_http(Ok((401, denied.to_owned())));
        assert!(matches!(
            run(port.get_attachment_opportunity_policy(&attach_opportunity_query())),
            Err(CrmError::Unauthorized)
        ));
        let (port, _) = hist_http(Err("down".to_owned()));
        assert!(matches!(
            run(port.get_attachment_account_policy(&attach_account_query())),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn default_port_attachment_policy_is_unavailable() {
        assert!(matches!(
            run(BarePort.get_attachment_account_policy(&attach_account_query())),
            Err(CrmError::Unavailable(_))
        ));
        assert!(matches!(
            run(BarePort.get_attachment_opportunity_policy(&attach_opportunity_query())),
            Err(CrmError::Unavailable(_))
        ));
    }

    fn guest_ctx_body(candidates: Value, can_manage: bool) -> String {
        serde_json::json!({
            "data": {
                "row": {"id": "lead-1", "contact_id": "contact-1"},
                "canManage": can_manage,
                "guestCandidates": candidates,
            },
            "context": {},
        })
        .to_string()
    }

    #[test]
    fn http_get_lead_guest_context_parse_and_request_shape() {
        let body = guest_ctx_body(
            serde_json::json!([
                {"id": "guest-1", "name": "Ada Lovelace", "property_id": "property-1", "property_name": "Hotel One"},
                {"id": "guest-2", "name": "", "property_id": "property-2", "property_name": ""},
                {"id": "", "property_id": "property-3"},
                {"id": "guest-4"},
                "junk",
            ]),
            true,
        );
        let (port, log) = hist_http(Ok((200, body)));
        let ctx = run(port.get_lead_guest_context("lead-1"))
            .expect("guest context")
            .expect("found");
        assert_eq!(ctx.lead_id, "lead-1");
        assert_eq!(ctx.contact_id.as_deref(), Some("contact-1"));
        assert_eq!(ctx.can_manage, Some(true));
        assert_eq!(ctx.candidates.len(), 2);
        assert_eq!(ctx.candidates[0].id, "guest-1");
        assert_eq!(ctx.candidates[0].name, "Ada Lovelace");
        assert_eq!(ctx.candidates[0].property_id, "property-1");
        assert_eq!(ctx.candidates[0].property_name, "Hotel One");
        assert_eq!(ctx.candidates[1].id, "guest-2");
        assert_eq!(ctx.candidates[1].property_id, "property-2");
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["https://host.test/api/v1/holdings/acme/crm/workspace/lead-1"]
        );
        let (port, _) = hist_http(Ok((200, guest_ctx_body(serde_json::json!([]), false))));
        let ctx = run(port.get_lead_guest_context("lead-1"))
            .expect("denied manager context")
            .expect("found");
        assert_eq!(ctx.can_manage, Some(false));
        assert!(ctx.candidates.is_empty());
        let bare =
            "{\"data\":{\"row\":{\"id\":\"lead-1\"},\"canManage\":true},\"context\":{}}".to_owned();
        let (port, _) = hist_http(Ok((200, bare)));
        let ctx = run(port.get_lead_guest_context("lead-1"))
            .expect("bare context")
            .expect("found");
        assert_eq!(ctx.contact_id, None);
        assert!(ctx.candidates.is_empty());
    }

    #[test]
    fn http_get_lead_guest_context_fail_closed_shapes() {
        let missing = "{\"error\":{\"code\":\"CRM_LEAD_NOT_FOUND\",\"message\":\"gone\"}}".to_owned();
        let (port, _) = hist_http(Ok((404, missing)));
        assert_eq!(run(port.get_lead_guest_context("lead-1")).expect("absent"), None);
        let generic =
            "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}".to_owned();
        let (port, _) = hist_http(Ok((404, generic)));
        assert!(matches!(
            run(port.get_lead_guest_context("lead-1")),
            Err(CrmError::NotFound)
        ));
        let denied = "{\"error\":{\"code\":\"CRM_SCOPE_REQUIRED\",\"message\":\"denied\"}}".to_owned();
        let (port, _) = hist_http(Ok((403, denied.clone())));
        assert_eq!(
            run(port.get_lead_guest_context("lead-1")),
            Err(CrmError::Denied("denied".to_owned()))
        );
        let (port, _) = hist_http(Ok((401, denied)));
        assert_eq!(
            run(port.get_lead_guest_context("lead-1")),
            Err(CrmError::Unauthorized)
        );
        let (port, _) = hist_http(Err("down".to_owned()));
        assert_eq!(
            run(port.get_lead_guest_context("lead-1")),
            Err(CrmError::Unavailable("down".to_owned()))
        );
        let wrong = "{\"data\":{\"row\":{\"id\":\"lead-9\"},\"canManage\":true,\"guestCandidates\":[]},\"context\":{}}"
            .to_owned();
        let (port, _) = hist_http(Ok((200, wrong)));
        assert!(matches!(
            run(port.get_lead_guest_context("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
        let no_row = "{\"data\":{\"canManage\":true},\"context\":{}}".to_owned();
        let (port, _) = hist_http(Ok((200, no_row)));
        assert!(matches!(
            run(port.get_lead_guest_context("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
        let (port, log) = hist_http(Ok((200, guest_ctx_body(serde_json::json!([]), true))));
        assert!(matches!(
            run(port.get_lead_guest_context("")),
            Err(CrmError::Invalid(_))
        ));
        assert_eq!(log.lock().expect("log lock").len(), 0);
    }

    #[test]
    fn default_port_lead_guest_context_is_unavailable() {
        assert!(matches!(
            run(BarePort.get_lead_guest_context("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
    }

    #[test]
    fn purchase_context_absent_allows_every_purpose() {
        let absent = purchase_context_of(&serde_json::json!({})).expect("absent purchase");
        assert!(absent.controls.is_none());
        assert!(absent.references.is_none());
        assert!(absent.new_work_allowed());
        assert!(absent.settle_allowed());
        assert!(absent.marketing_new_work_allowed());
        assert!(absent.hotel_settle_allowed());
        let nulls = purchase_context_of(&serde_json::json!({"purchase": null}))
            .expect("null purchase");
        assert!(nulls.controls.is_none());
    }

    #[test]
    fn purchase_context_parses_controls_and_references() {
        let data = serde_json::json!({
            "purchase": {"newWork": false, "settleExisting": true, "history": true, "revision": "rev-1"},
            "referencePurchases": {
                "marketing": {"newWork": true, "settleExisting": false, "history": true, "revision": "rev-m"},
                "hotel": {"newWork": false, "settleExisting": false, "history": false, "revision": "rev-h"}
            }
        });
        let found = purchase_context_of(&data).expect("purchase context");
        assert_eq!(
            found.controls,
            Some(PurchaseControls {
                new_work: false,
                settle_existing: true,
                history: true,
                revision: "rev-1".to_owned(),
            })
        );
        assert!(!found.new_work_allowed());
        assert!(found.settle_allowed());
        assert!(found.marketing_new_work_allowed());
        assert!(!found.marketing_settle_allowed());
        assert!(!found.hotel_new_work_allowed());
        assert!(!found.hotel_settle_allowed());
        let hotel = found.references.expect("references").hotel;
        assert_eq!(hotel.revision, "rev-h");
        assert!(!hotel.history);
    }

    #[test]
    fn purchase_context_malformed_fails_closed() {
        for bad in [
            serde_json::json!({"purchase": {"newWork": "yes", "settleExisting": true, "history": true, "revision": "r"}}),
            serde_json::json!({"purchase": {"newWork": true, "settleExisting": true, "history": true}}),
            serde_json::json!({"purchase": {"newWork": true, "settleExisting": true, "history": true, "revision": "r", "extra": 1}}),
            serde_json::json!({"referencePurchases": {"marketing": {"newWork": true, "settleExisting": true, "history": true, "revision": "r"}}}),
        ] {
            assert!(
                matches!(purchase_context_of(&bad), Err(CrmError::Unavailable(_))),
                "malformed purchase must fail closed: {bad}"
            );
        }
    }

    #[test]
    fn default_port_purchase_fetches_are_none() {
        assert_eq!(run(BarePort.get_capture_purchase()), Ok(None));
        assert_eq!(run(BarePort.get_opportunity_purchase("lead-1")), Ok(None));
        assert_eq!(run(BarePort.get_activity_purchase("lead-1")), Ok(None));
        assert_eq!(
            run(BarePort.get_activity_change_purchase("act-1")),
            Ok(None)
        );
        assert_eq!(run(BarePort.get_identities_purchase()), Ok(None));
    }

    #[test]
    fn http_opportunity_purchase_scope_mismatch_and_denied_fail_closed() {
        let purchase = serde_json::json!({
            "newWork": false, "settleExisting": true, "history": true, "revision": "rev-1",
        });
        let matching = serde_json::json!({
            "data": {"row": {"id": "lead-1"}, "purchase": purchase},
            "context": {},
        })
        .to_string();
        let (port, _) = hist_http(Ok((200, matching)));
        let found = run(port.get_opportunity_purchase("lead-1"))
            .expect("matching purchase")
            .expect("found");
        assert!(!found.new_work_allowed());
        assert!(found.settle_allowed());
        let mismatched = serde_json::json!({
            "data": {"row": {"id": "lead-9"}, "purchase": purchase},
            "context": {},
        })
        .to_string();
        let (port, _) = hist_http(Ok((200, mismatched)));
        assert!(matches!(
            run(port.get_opportunity_purchase("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
        let no_row = serde_json::json!({
            "data": {"purchase": purchase},
            "context": {},
        })
        .to_string();
        let (port, _) = hist_http(Ok((200, no_row)));
        assert!(matches!(
            run(port.get_opportunity_purchase("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
        let missing = "{\"error\":{\"code\":\"CRM_LEAD_NOT_FOUND\",\"message\":\"gone\"}}".to_owned();
        let (port, _) = hist_http(Ok((404, missing)));
        assert_eq!(
            run(port.get_opportunity_purchase("lead-1")).expect("absent"),
            None
        );
        let denied = "{\"error\":{\"code\":\"CRM_SCOPE_REQUIRED\",\"message\":\"denied\"}}".to_owned();
        let (port, _) = hist_http(Ok((403, denied)));
        assert_eq!(
            run(port.get_opportunity_purchase("lead-1")),
            Err(CrmError::Denied("denied".to_owned()))
        );
    }

    #[test]
    fn http_activity_purchase_scope_mismatch_and_denied_fail_closed() {
        let purchase = serde_json::json!({
            "newWork": false, "settleExisting": true, "history": true, "revision": "rev-1",
        });
        let matching = serde_json::json!({
            "data": {"lead": {"id": "lead-1"}, "purchase": purchase},
            "context": {},
        })
        .to_string();
        let (port, _) = hist_http(Ok((200, matching)));
        let found = run(port.get_activity_purchase("lead-1"))
            .expect("matching purchase")
            .expect("found");
        assert!(!found.new_work_allowed());
        let mismatched = serde_json::json!({
            "data": {"lead": {"id": "lead-9"}, "purchase": purchase},
            "context": {},
        })
        .to_string();
        let (port, _) = hist_http(Ok((200, mismatched)));
        assert!(matches!(
            run(port.get_activity_purchase("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
        let no_lead = serde_json::json!({
            "data": {"purchase": purchase},
            "context": {},
        })
        .to_string();
        let (port, _) = hist_http(Ok((200, no_lead)));
        assert!(matches!(
            run(port.get_activity_purchase("lead-1")),
            Err(CrmError::Unavailable(_))
        ));
        let missing = "{\"error\":{\"code\":\"CRM_LEAD_NOT_FOUND\",\"message\":\"gone\"}}".to_owned();
        let (port, _) = hist_http(Ok((404, missing)));
        assert_eq!(
            run(port.get_activity_purchase("lead-1")).expect("absent"),
            None
        );
        let denied = "{\"error\":{\"code\":\"CRM_SCOPE_REQUIRED\",\"message\":\"denied\"}}".to_owned();
        let (port, _) = hist_http(Ok((403, denied)));
        assert_eq!(
            run(port.get_activity_purchase("lead-1")),
            Err(CrmError::Denied("denied".to_owned()))
        );
    }

    struct CollabRec {
        log: Arc<Mutex<Vec<String>>>,
        collab: (u16, String),
        activities: (u16, String),
    }

    impl Transport for CollabRec {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push(url.to_owned());
            let (status, body) = if url.contains("collaboration-lead") {
                &self.collab
            } else {
                &self.activities
            };
            Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    fn collab_http(
        collab: (u16, String),
        activities: (u16, String),
    ) -> (HttpCrmPort<CollabRec>, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let transport = CollabRec {
            log: log.clone(),
            collab,
            activities,
        };
        (
            HttpCrmPort::new("https://host.test", "acme", Vec::new(), transport),
            log,
        )
    }

    #[test]
    fn http_activity_change_purchase_scope_mismatch_and_denied_fail_closed() {
        let purchase = || {
            serde_json::json!({
                "newWork": false, "settleExisting": true, "history": true, "revision": "rev-1",
            })
        };
        let collab = serde_json::json!({
            "data": {"lead_id": "lead-1"},
            "context": {},
        })
        .to_string();
        let done = serde_json::json!({
            "data": {"lead": {"id": "lead-1"}, "items": [{"id": "act-1"}], "purchase": purchase()},
            "context": {},
        })
        .to_string();
        let (port, log) = collab_http((200, collab.clone()), (200, done.clone()));
        let found = run(port.get_activity_change_purchase("act-1"))
            .expect("matching purchase")
            .expect("found");
        assert!(!found.new_work_allowed());
        assert!(found.settle_allowed());
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].contains("collaboration-lead?id=act-1"));
        assert!(calls[1].contains("activities?leadId=lead-1"));
        let extra = serde_json::json!({
            "data": {"lead_id": "lead-1", "id": "act-9"},
            "context": {},
        })
        .to_string();
        let (port, log) = collab_http((200, extra), (200, done.clone()));
        assert_eq!(
            run(port.get_activity_change_purchase("act-1")),
            Err(CrmError::Unavailable(
                "missing lead_id in CRM collaboration response".to_owned()
            ))
        );
        assert_eq!(log.lock().expect("log lock").len(), 1);
        let lead_mismatch = serde_json::json!({
            "data": {"lead": {"id": "lead-9"}, "items": [{"id": "act-1"}], "purchase": purchase()},
            "context": {},
        })
        .to_string();
        let (port, _) = collab_http((200, collab.clone()), (200, lead_mismatch));
        assert!(matches!(
            run(port.get_activity_change_purchase("act-1")),
            Err(CrmError::Unavailable(_))
        ));
        let act_mismatch = serde_json::json!({
            "data": {"lead": {"id": "lead-1"}, "items": [{"id": "act-9"}], "purchase": purchase()},
            "context": {},
        })
        .to_string();
        let (port, _) = collab_http((200, collab.clone()), (200, act_mismatch));
        assert_eq!(
            run(port.get_activity_change_purchase("act-1")),
            Err(CrmError::Unavailable(
                "missing activity in CRM activity response".to_owned()
            ))
        );
        let (port, log) = collab_http(
            (200, "{\"data\":null,\"context\":{}}".to_owned()),
            (200, done),
        );
        assert_eq!(
            run(port.get_activity_change_purchase("act-1")).expect("absent"),
            None
        );
        assert_eq!(log.lock().expect("log lock").len(), 1);
        let denied =
            "{\"error\":{\"code\":\"CRM_PERMISSION_REQUIRED\",\"message\":\"denied\"}}".to_owned();
        let (port, log) = collab_http((403, denied), (200, "{}".to_owned()));
        assert_eq!(
            run(port.get_activity_change_purchase("act-1")),
            Err(CrmError::Denied("denied".to_owned()))
        );
        assert_eq!(log.lock().expect("log lock").len(), 1);
    }

    #[test]
    fn http_get_activity_by_id_rejects_stale_lead_and_row_lead() {
        let collab = serde_json::json!({
            "data": {"lead_id": "lead-1"},
            "context": {},
        })
        .to_string();
        let workspace = |lead: &str, row_lead: &str| {
            serde_json::json!({
                "data": {
                    "lead": {"id": lead},
                    "items": [{
                        "id": "act-1",
                        "lead_id": row_lead,
                        "activity_type": "call",
                        "subject": "Call",
                        "status": "open",
                        "version": 2,
                        "canComplete": true,
                    }],
                },
                "context": {},
            })
            .to_string()
        };
        let (port, _) = collab_http(
            (200, collab.clone()),
            (200, workspace("lead-1", "lead-1")),
        );
        let found = run(port.get_activity("act-1"))
            .expect("matching workspace")
            .expect("found");
        assert_eq!(found.id, "act-1");
        let (port, _) = collab_http(
            (200, collab.clone()),
            (200, workspace("lead-9", "lead-1")),
        );
        assert_eq!(
            run(port.get_activity("act-1")),
            Err(CrmError::Unavailable(
                "malformed activity workspace in CRM response".to_owned()
            ))
        );
        let (port, _) = collab_http(
            (200, collab.clone()),
            (200, workspace("lead-9", "lead-1")),
        );
        assert_eq!(
            run(port.get_activity_change_context("act-1")),
            Err(CrmError::Unavailable(
                "malformed activity workspace in CRM response".to_owned()
            ))
        );
        let (port, _) = collab_http(
            (200, collab),
            (200, workspace("lead-1", "lead-9")),
        );
        assert_eq!(
            run(port.get_activity("act-1")),
            Err(CrmError::Unavailable(
                "mismatched activity lead in CRM response".to_owned()
            ))
        );
    }

    #[test]
    fn http_list_activities_rejects_stale_workspace_lead() {
        let workspace = |lead: &str| {
            serde_json::json!({
                "data": {
                    "lead": {"id": lead},
                    "items": [{
                        "id": "act-1",
                        "lead_id": lead,
                        "activity_type": "call",
                        "subject": "Call Secret Contact",
                        "status": "open",
                        "version": 1,
                    }],
                },
                "context": {},
            })
            .to_string()
        };
        let (port, _) = hist_http(Ok((200, workspace("lead-1"))));
        let page = run(port.list_activities("lead-1")).expect("matching workspace");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "act-1");
        let (port, _) = hist_http(Ok((200, workspace("lead-9"))));
        let err = run(port.list_activities("lead-1")).expect_err("stale workspace must fail");
        assert_eq!(
            err,
            CrmError::Unavailable("malformed activity workspace in CRM response".to_owned())
        );
        let shown = format!("{err:?}");
        assert!(!shown.contains("Secret"), "{shown}");
        assert!(!shown.contains("lead-9"), "{shown}");
    }

    #[test]
    fn company_id_defaults_to_none_and_http_reads_context() {
        assert_eq!(BarePort.company_id(), None);
        let (plain, _) = hist_http(Ok((200, "{}".to_owned())));
        assert_eq!(plain.company_id(), None);
        let scoped = hist_http(Ok((200, "{}".to_owned())))
            .0
            .with_context(
                Context::new("company-1", "assignment-1", 7, 3, None, None).expect("context"),
            );
        assert_eq!(scoped.company_id(), Some("company-1".to_owned()));
    }

    #[test]
    fn user_scope_defaults_to_none_and_http_builder_fails_closed() {
        assert_eq!(BarePort.user_id(), None);
        assert!(BarePort.scope_ids().is_empty());
        let (plain, _) = hist_http(Ok((200, "{}".to_owned())));
        assert_eq!(plain.user_id(), None);
        assert!(plain.scope_ids().is_empty());
        let scoped = plain.with_user_scope(
            " user-1 ",
            &[" company-1 ".to_owned(), "x\u{1}".to_owned()],
        );
        assert_eq!(scoped.user_id(), Some("user-1".to_owned()));
        assert_eq!(scoped.scope_ids(), vec!["company-1".to_owned()]);
        let (plain, _) = hist_http(Ok((200, "{}".to_owned())));
        let denied = plain.with_user_scope(" ", &[" ".to_owned()]);
        assert_eq!(denied.user_id(), None);
        assert!(denied.scope_ids().is_empty());
    }

    #[derive(Clone)]
    struct HdrRec {
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        body: String,
    }

    impl HdrRec {
        fn new(body: &str) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                body: body.to_owned(),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.calls.lock().expect("hdr log lock").clone()
        }
    }

    impl Transport for HdrRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("hdr log lock").push((
                String::new(),
                url.to_owned(),
                headers.to_vec(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("hdr log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    fn hdr_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn http_context_user_stamp_reaches_work_and_case_events_once() {
        let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context");
        let rec = HdrRec::new("[]");
        let port = HttpCrmPort::new(
            "https://host.test",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(ctx.clone())
        .with_context_user("u-1");
        assert_eq!(port.user_id(), None);
        run(port.list_work()).expect("work list");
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
        assert_eq!(hdr_header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(hdr_header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        let rec = HdrRec::new("{\"data\":[]}");
        let port = HttpCrmPort::new(
            "https://host.test",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec.clone(),
        )
        .with_context(ctx.clone())
        .with_context_user("u-1");
        run(port.list_case_events("lead-1")).expect("case events");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(hdr_header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        let rec = HdrRec::new("[]");
        let port = HttpCrmPort::new(
            "https://host.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context(ctx)
        .with_context_user("");
        run(port.list_work()).expect("work list passthrough");
        let calls = rec.calls();
        assert_eq!(hdr_header(&calls[0].2, "x-erpx-context-user"), None);
    }

    #[test]
    fn http_context_user_rejected_replacement_clears_prior_actor() {
        let ctx = Context::new("co1", "asg1", 7, 3, None, None).expect("context");
        let rec = HdrRec::new("[]");
        let port = HttpCrmPort::new(
            "https://host.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context_user("u-1")
        .with_context(ctx.clone());
        run(port.list_work()).expect("work list preserved");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(hdr_header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        let long = "a".repeat(257);
        for rejected in ["", "bad\u{1}user", "bad\u{7f}user", "üsér", long.as_str()] {
            let rec = HdrRec::new("[]");
            let port = HttpCrmPort::new(
                "https://host.test",
                "acme",
                vec![
                    ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                    ("authorization".to_owned(), "Bearer [REDACTED]".to_owned()),
                ],
                rec.clone(),
            )
            .with_context(ctx.clone())
            .with_context_user("u-1")
            .with_context_user(rejected);
            run(port.list_work()).expect("work list");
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
            assert_eq!(hdr_header(&calls[0].2, "x-erpx-context-user"), None);
            assert_eq!(
                hdr_header(&calls[0].2, "authorization"),
                Some("Bearer [REDACTED]")
            );
            let extra = vec![(
                "x-erpx-context-user".to_owned(),
                "stale-extra".to_owned(),
            )];
            port.post("/leads", "{}", &extra).expect("post");
            let calls = rec.calls();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[1].0, "POST");
            assert_eq!(
                calls[1]
                    .2
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                    .count(),
                0
            );
            assert_eq!(hdr_header(&calls[1].2, "x-erpx-context-user"), None);
            assert_eq!(
                hdr_header(&calls[1].2, "authorization"),
                Some("Bearer [REDACTED]")
            );
        }
    }

    #[test]
    fn http_stale_context_record_never_reaches_transport_on_get_or_post() {
        let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context");
        let stale_base: Vec<(String, String)> = [
            ("x-erpx-context-record", "stale-base"),
            ("X-ERPX-CONTEXT-RECORD", "stale-base-2"),
            ("authorization", "Bearer [REDACTED]"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let count = |sent: &[(String, String)], name: &str| {
            sent.iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .count()
        };
        let rec = HdrRec::new("[]");
        let port = HttpCrmPort::new("https://host.test", "acme", stale_base.clone(), rec.clone())
            .with_context(ctx.clone())
            .with_context_user("u-1");
        run(port.list_work()).expect("work list");
        let sent = rec.calls()[0].2.clone();
        assert_eq!(count(&sent, "x-erpx-context-record"), 0);
        assert_eq!(hdr_header(&sent, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(hdr_header(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(count(&sent, "x-erpx-context-company"), 1);
        let rec = HdrRec::new("{}");
        let port = HttpCrmPort::new("https://host.test", "acme", stale_base, rec.clone())
            .with_context(ctx)
            .with_context_user("u-1");
        let extra: Vec<(String, String)> = [
            ("x-erpx-context-record", "stale-extra"),
            ("X-ERPX-CONTEXT-RECORD", "stale-extra-2"),
            ("x-erpx-context-user", "stale-user"),
            ("x-erpx-context-module", "stale-module"),
            ("idempotency-key", "key-1"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        port.post("/leads", "{}", &extra).expect("post");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        let sent = calls[0].2.clone();
        assert_eq!(count(&sent, "x-erpx-context-record"), 0);
        assert_eq!(hdr_header(&sent, "x-erpx-context-record"), None);
        assert_eq!(hdr_header(&sent, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(hdr_header(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(count(&sent, "x-erpx-context-company"), 1);
        assert_eq!(hdr_header(&sent, "x-erpx-context-module"), None);
        assert_eq!(hdr_header(&sent, "idempotency-key"), Some("key-1"));
        assert_eq!(hdr_header(&sent, "content-type"), Some("application/json"));
        assert_eq!(count(&sent, "content-type"), 1);
        assert_eq!(hdr_header(&sent, "authorization"), Some("Bearer [REDACTED]"));
    }

    #[test]
    fn http_post_extra_scope_headers_never_reach_transport() {
        let ctx = Context::new(
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("dept".to_owned()),
        )
        .expect("context");
        let rec = HdrRec::new("{}");
        let port = HttpCrmPort::new("https://host.test", "acme", Vec::new(), rec.clone())
            .with_context(ctx)
            .with_context_user("u-1");
        let extra: Vec<(String, String)> = [
            ("x-erpx-context-company", "stale-co"),
            ("X-ERPX-CONTEXT-ASSIGNMENT", "stale-asg"),
            ("x-erpx-context-revision", "99"),
            ("x-erpx-context-assignment-version", "99"),
            ("x-erpx-workspace-branch", "stale-branch"),
            ("x-erpx-workspace-department", "stale-dept"),
            ("idempotency-key", "key-1"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        port.post("/leads", "{}", &extra).expect("post");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let sent = calls[0].2.clone();
        let count = |name: &str| {
            sent.iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .count()
        };
        assert_eq!(hdr_header(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(count("x-erpx-context-company"), 1);
        assert_eq!(
            hdr_header(&sent, "x-erpx-context-assignment"),
            Some("asg1")
        );
        assert_eq!(count("x-erpx-context-assignment"), 1);
        assert_eq!(hdr_header(&sent, "x-erpx-context-revision"), Some("7"));
        assert_eq!(count("x-erpx-context-revision"), 1);
        assert_eq!(
            hdr_header(&sent, "x-erpx-context-assignment-version"),
            Some("3")
        );
        assert_eq!(count("x-erpx-context-assignment-version"), 1);
        assert_eq!(hdr_header(&sent, "x-erpx-workspace-branch"), Some("bkk"));
        assert_eq!(count("x-erpx-workspace-branch"), 1);
        assert_eq!(
            hdr_header(&sent, "x-erpx-workspace-department"),
            Some("dept")
        );
        assert_eq!(count("x-erpx-workspace-department"), 1);
        assert_eq!(hdr_header(&sent, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(count("x-erpx-context-user"), 1);
        assert_eq!(hdr_header(&sent, "idempotency-key"), Some("key-1"));
    }

    #[test]
    fn http_stale_authority_headers_never_reach_transport() {
        let stale: Vec<(String, String)> = [
            ("x-erpx-context-company", "stale-co"),
            ("x-erpx-context-assignment", "stale-asg"),
            ("x-erpx-context-revision", "99"),
            ("x-erpx-context-assignment-version", "99"),
            ("x-erpx-workspace-branch", "stale-branch"),
            ("x-erpx-workspace-department", "stale-dept"),
            ("x-erpx-context-module", "stale-module"),
            ("x-erpx-context-destination", "stale-dest"),
            ("x-erpx-context-proof", "stale-proof"),
            ("x-erpx-requested-company", "stale-req"),
            ("x-erpx-context-user", "stale-user"),
            ("X-ERPX-CONTEXT-COMPANY", "stale-co-2"),
            ("authorization", "Bearer token-1"),
            ("host", "acme.jesadakorn.com"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let rec = HdrRec::new("[]");
        let port = HttpCrmPort::new("https://host.test", "acme", stale.clone(), rec.clone());
        run(port.list_work()).expect("work list scoped");
        let sent = rec.calls()[0].2.clone();
        for name in [
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-requested-company",
            "x-erpx-context-user",
        ] {
            assert_eq!(hdr_header(&sent, name), None, "{name}");
        }
        assert_eq!(hdr_header(&sent, "authorization"), Some("Bearer token-1"));
        assert_eq!(hdr_header(&sent, "host"), Some("acme.jesadakorn.com"));
        let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context");
        let rec = HdrRec::new("[]");
        let port = HttpCrmPort::new("https://host.test", "acme", stale, rec.clone())
            .with_context(ctx);
        run(port.list_work()).expect("work list stamped");
        let sent = rec.calls()[0].2.clone();
        let count = |name: &str| {
            sent.iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .count()
        };
        assert_eq!(hdr_header(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(count("x-erpx-context-company"), 1);
        assert_eq!(hdr_header(&sent, "x-erpx-workspace-branch"), Some("bkk"));
        assert_eq!(count("x-erpx-workspace-branch"), 1);
        assert_eq!(hdr_header(&sent, "x-erpx-workspace-department"), None);
        assert_eq!(hdr_header(&sent, "x-erpx-context-user"), None);
        assert_eq!(hdr_header(&sent, "x-erpx-context-module"), None);
        assert_eq!(hdr_header(&sent, "x-erpx-context-proof"), None);
        assert_eq!(hdr_header(&sent, "x-erpx-requested-company"), None);
        assert_eq!(hdr_header(&sent, "authorization"), Some("Bearer token-1"));
    }

    #[test]
    fn http_envelope_context_mismatch_is_unavailable() {
        let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        let page = |context: &str| format!(r#"{{"data":{{"items":[],"nextCursor":null,"hasMore":false}},"context":{context}}}"#);
        let stale = CrmError::Unavailable("stale work context in CRM response".to_owned());
        let bad = CrmError::Unavailable("malformed context in CRM response".to_owned());
        for claimed in [
            r#"{"companyId":"co2"}"#,
            r#"{"companyId":"co1","assignmentId":"asg2"}"#,
            r#"{"companyId":"co1","assignmentVersion":9}"#,
            r#"{"companyId":"co1","revision":8}"#,
            r#"{"companyId":"co1","branchSlug":"cnx"}"#,
            r#"{"companyId":"co1","branchSlug":null}"#,
            r#"{"companyId":"co1","userId":"u-2"}"#,
        ] {
            let (port, _) = hist_http(Ok((200, page(claimed))));
            let port = port.with_context(ctx.clone()).with_context_user("u-1");
            assert_eq!(run(port.list_leads(None)), Err(stale.clone()), "{claimed}");
        }
        let (port, _) = hist_http(Ok((200, page(r#"{"companyId":"co1","revision":"7"}"#))));
        let port = port.with_context(ctx.clone()).with_context_user("u-1");
        assert_eq!(run(port.list_leads(None)), Err(bad), "string revision");
        let (port, _) = hist_http(Ok((
            200,
            page(
                r#"{"companyId":"co1","assignmentId":"asg1","assignmentVersion":3,"revision":7,"branchSlug":"bkk","departmentSlug":null,"userId":"u-1"}"#,
            ),
        )));
        let port = port.with_context(ctx.clone()).with_context_user("u-1");
        run(port.list_leads(None)).expect("matching envelope");
        let (port, _) = hist_http(Ok((200, page(r#"{"companyId":"co2"}"#))));
        run(port.list_leads(None)).expect("no held context skips binding");
        let (port, _) = hist_http(Ok((200, page(r#"{"companyId":"co1"}"#))));
        let port = port.with_context(ctx);
        run(port.list_leads(None)).expect("absent claims skip binding");
    }

    #[test]
    fn http_post_envelope_context_mismatch_is_unavailable() {
        let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        let stale = CrmError::Unavailable("stale work context in CRM response".to_owned());
        let rec = HdrRec::new(r#"{"data":{},"context":{"companyId":"co2"}}"#);
        let port =
            HttpCrmPort::new("https://host.test", "acme", Vec::new(), rec).with_context(ctx.clone());
        assert!(matches!(port.post("/leads", "{}", &[]), Err(e) if e == stale));
        let rec = HdrRec::new(r#"{"data":{},"context":{"companyId":"co1","branchSlug":"bkk"}}"#);
        let port = HttpCrmPort::new("https://host.test", "acme", Vec::new(), rec).with_context(ctx);
        port.post("/leads", "{}", &[]).expect("matching envelope");
    }

    struct CandidateRec {
        log: Arc<Mutex<Vec<String>>>,
        get_body: String,
        post_body: String,
    }

    impl Transport for CandidateRec {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push(format!("GET {url}"));
            Ok(TransportResponse { status: 200, body: self.get_body.clone() })
        }
        fn post(&self, url: &str, headers: &[(String, String)], body: &str) -> Result<TransportResponse, String> {
            let key = headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key")).map(|(_, value)| value.clone()).unwrap_or_default();
            self.log.lock().expect("log lock").push(format!("POST {url} key={key} body={body}"));
            Ok(TransportResponse { status: 200, body: self.post_body.clone() })
        }
        fn patch(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    fn candidate_row(status: &str, version: i64) -> String {
        format!(r#"{{"id":"cand-1","company_id":"co1","branch_id":"br1","department_id":null,"form_id":"form-1","form_version":1,"form_name":"Spring form","contact_name":"Ada","contact_detail":"ada@example.com","consent_evidence":"Signed consent","attribution_json":"{{}}","brief":"Needs follow-up","status":"{status}","crm_lead_id":null,"created_by":"creator-1","reviewed_by":null,"version":{version},"created_at":10,"updated_at":20}}"#)
    }

    fn candidate_detail_body(status: &str, version: i64, crm_lead_id: Option<&str>) -> String {
        let crm = crm_lead_id.map(|value| format!(r#""{value}""#)).unwrap_or_else(|| "null".to_owned());
        let row = candidate_row(status, version).replace(r#""crm_lead_id":null"#, &format!(r#""crm_lead_id":{crm}"#));
        format!(r#"{{"data":{{"candidate":{row},"history":[{{"id":"ev-1","candidate_id":"cand-1","version":{version},"event_type":"call","channel":"phone","evidence":"Called the lead","actor_id":"reviewer-1","created_at":30}}],"canWrite":true,"canHandoff":true}}}}"#)
    }

    #[test]
    fn marketing_candidate_detail_parses_and_rejects_wrong_history() {
        let body = candidate_detail_body("pending", 1, None);
        let root: Value = serde_json::from_str(&body).expect("json");
        let detail = super::marketing_candidate_detail_of(&root).expect("detail");
        assert_eq!(detail.candidate.id, "cand-1");
        assert_eq!(detail.history.len(), 1);
        assert_eq!(detail.can_handoff, Some(true));
        let bad = body.replace(r#""candidate_id":"cand-1""#, r#""candidate_id":"cand-2""#);
        let root: Value = serde_json::from_str(&bad).expect("json");
        assert!(matches!(super::marketing_candidate_detail_of(&root), Err(CrmError::Unavailable(_))));
    }

    #[test]
    fn marketing_candidate_validation_and_keys() {
        let engagement = super::CandidateEngagement {
            expected_version: 1,
            event_type: "call".to_owned(),
            channel: "phone".to_owned(),
            reason: "Called the lead".to_owned(),
            intent: "intent-12345".to_owned(),
        };
        assert!(super::validate_candidate_engagement(&engagement).is_ok());
        let mut short = engagement.clone();
        short.reason = "no".to_owned();
        assert!(matches!(super::validate_candidate_engagement(&short), Err(CrmError::Invalid(_))));
        let handoff = super::CandidateHandoff {
            expected_version: 1,
            reason: "Consent reviewed".to_owned(),
            due_date: Some("2026-13-01".to_owned()),
            intent: "intent-12345".to_owned(),
        };
        assert!(matches!(super::validate_candidate_handoff(&handoff), Err(CrmError::Invalid(_))));
        let key_a = super::candidate_engagement_key("cand-1", &engagement);
        let key_b = super::candidate_engagement_key("cand-1", &engagement);
        assert_eq!(key_a, key_b);
        assert!(valid_command_key(&key_a));
        let receipt = super::MarketingCandidateReceipt {
            id: "cand-1".to_owned(),
            status: "pending".to_owned(),
            version: 2,
            crm_lead_id: None,
        };
        assert!(super::candidate_engagement_receipt_matches(&receipt, "cand-1", &engagement));
        assert!(!super::candidate_engagement_receipt_matches(&receipt, "cand-9", &engagement));
    }

    #[test]
    fn http_marketing_candidate_qualify_reads_back() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let rec = CandidateRec {
            log: log.clone(),
            get_body: candidate_detail_body("pending", 2, None),
            post_body: r#"{"data":{"id":"cand-1","status":"pending","version":2,"crmLeadId":null}}"#.to_owned(),
        };
        let port = HttpCrmPort::new("https://host.test", "acme", Vec::new(), rec);
        let engagement = super::CandidateEngagement {
            expected_version: 1,
            event_type: "call".to_owned(),
            channel: "phone".to_owned(),
            reason: "Called the lead".to_owned(),
            intent: "intent-12345".to_owned(),
        };
        let receipt = run(port.record_candidate_engagement("cand-1", &engagement)).expect("qualify");
        assert_eq!(receipt.version, 2);
        let seen = log.lock().expect("log").clone();
        assert!(seen[0].contains("POST https://host.test/api/v1/holdings/acme/marketing/leads/cand-1/engagements "), "{seen:?}");
        assert!(seen[0].contains(r#""expectedVersion":1"#), "{seen:?}");
        assert!(seen[0].contains(r#""eventType":"call""#), "{seen:?}");
        assert!(seen[0].contains(r#""channel":"phone""#), "{seen:?}");
        assert!(seen[0].contains(r#""reason":"Called the lead""#), "{seen:?}");
        assert!(!seen[0].contains("record-engagement"), "{seen:?}");
        assert!(!seen[0].contains(r#""entity""#), "{seen:?}");
        assert!(seen[0].contains(&format!("key={}", super::candidate_engagement_key("cand-1", &engagement))), "{seen:?}");
        assert!(seen[1].contains("GET https://host.test/api/v1/holdings/acme/marketing/leads/cand-1"), "{seen:?}");
    }

    #[test]
    fn http_marketing_candidate_handoff_reads_back() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let rec = CandidateRec {
            log: log.clone(),
            get_body: candidate_detail_body("handed_off", 2, Some("lead-9")),
            post_body: r#"{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-9"}"#.to_owned(),
        };
        let port = HttpCrmPort::new("https://host.test", "acme", Vec::new(), rec);
        let handoff = super::CandidateHandoff {
            expected_version: 1,
            reason: "Consent reviewed".to_owned(),
            due_date: Some("2026-03-08".to_owned()),
            intent: "intent-12345".to_owned(),
        };
        let receipt = run(port.handoff_marketing_candidate("cand-1", &handoff)).expect("handoff");
        assert_eq!(receipt.crm_lead_id.as_deref(), Some("lead-9"));
        let seen = log.lock().expect("log").clone();
        assert!(seen[0].contains(r#""action":"handoff""#), "{seen:?}");
        assert!(seen[0].contains(r#""dueDate":"2026-03-08""#), "{seen:?}");
    }

    #[test]
    fn candidate_handoff_readback_matches_only_persisted_detail() {
        let receipt = super::MarketingCandidateReceipt {
            id: "cand-1".to_owned(),
            status: "handed_off".to_owned(),
            version: 2,
            crm_lead_id: Some("lead-9".to_owned()),
        };
        let root: Value =
            serde_json::from_str(&candidate_detail_body("handed_off", 2, Some("lead-9")))
                .expect("json");
        let detail = super::marketing_candidate_detail_of(&root).expect("detail");
        assert!(super::candidate_handoff_readback_matches(&receipt, &detail));
        let root: Value =
            serde_json::from_str(&candidate_detail_body("handed_off", 2, Some("lead-2")))
                .expect("json");
        let foreign = super::marketing_candidate_detail_of(&root).expect("detail");
        assert!(!super::candidate_handoff_readback_matches(&receipt, &foreign));
        let root: Value =
            serde_json::from_str(&candidate_detail_body("pending", 2, None)).expect("json");
        let pending = super::marketing_candidate_detail_of(&root).expect("detail");
        assert!(!super::candidate_handoff_readback_matches(&receipt, &pending));
        let root: Value =
            serde_json::from_str(&candidate_detail_body("handed_off", 3, Some("lead-9")))
                .expect("json");
        let stale = super::marketing_candidate_detail_of(&root).expect("detail");
        assert!(!super::candidate_handoff_readback_matches(&receipt, &stale));
    }

    #[test]
    fn http_marketing_candidate_get_and_default_unavailable() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let rec = CandidateRec {
            log: log.clone(),
            get_body: candidate_detail_body("pending", 1, None),
            post_body: String::new(),
        };
        let port = HttpCrmPort::new("https://host.test", "acme", Vec::new(), rec);
        let got = run(port.get_marketing_candidate("cand-1")).expect("get").expect("some");
        assert_eq!(got.candidate.status, "pending");
        assert!(matches!(run(BarePort.get_marketing_candidate("cand-1")), Err(CrmError::Unavailable(_))));
    }

}

#[cfg(test)]
mod provider_readiness_tests {
    use super::*;

    #[test]
    fn provider_readiness_parses_stored_status_and_rejects_inconsistent_rows() {
        let root: Value = serde_json::from_str(
            r#"{"data":{"providerReadiness":[{"id":"provider-1","name":"Mail","status":"active","version":2,"ready":true,"blockers":[]},{"id":"provider-2","name":"Sms","status":"draft","version":1,"ready":false,"blockers":["provider_not_active"]}]}}"#,
        )
        .expect("fixture");
        let view = provider_readiness_view_of(&root).expect("provider readiness");
        assert_eq!(view.items.len(), 2);
        assert!(view.items[0].ready);
        assert_eq!(view.items[1].blockers, vec!["provider_not_active".to_owned()]);
        let bad: Value = serde_json::from_str(
            r#"{"data":{"providerReadiness":[{"id":"p","name":"Mail","status":"active","version":1,"ready":true,"blockers":["provider_not_active"]}]}}"#,
        )
        .expect("fixture");
        assert!(matches!(
            provider_readiness_view_of(&bad),
            Err(CrmError::Unavailable(_))
        ));
        let missing: Value = serde_json::from_str(r#"{"data":{}}"#).expect("fixture");
        assert!(matches!(
            provider_readiness_view_of(&missing),
            Err(CrmError::Unavailable(_))
        ));
    }
}
