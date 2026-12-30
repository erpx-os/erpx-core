use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use erpx_client::wire::{cursor_suffix, error_message, escape, valid_command_key};
use serde_json::Value;

use crate::access::{
    AccessChangeInput, AccessDetail, AccessReceipt, AccessRequestInput, AccessWorkspace,
    InvitationReceipt, InviteInput, access_action_status, access_change_body, access_detail_of,
    access_receipt_of, access_request_body, access_workspace_of, bad_access_receipt,
    invitation_receipt_of, invite_body,
};
use crate::activity::{
    ActivityMetric, ActivityMetricQuery, ActivityPage, ActivityQuery, activity_error,
    activity_metric_of, activity_page_of, activity_suffix, metric_error, metric_suffix,
};
use crate::attachments::{AttachmentPort, BytesTransport, HttpAttachmentPort};
use crate::booking::{BookingPort, HttpBookingPort};
use crate::duplicates::{
    DupChangeInput, DupDetail, DupReceipt, DupRequestInput, DupWorkspace, bad_receipt,
    dup_action_status, dup_change_body, dup_detail_of, dup_receipt_of, dup_request_body,
    dup_workspace_of,
};
use crate::forms::{HttpPublicFormPort, PublicFormPort};
use crate::identity::{
    IdChangeInput, IdDetail, IdReceipt, IdRequestInput, IdWorkspace, bad_receipt_id,
    id_action_status, id_change_body, id_detail_of, id_receipt_of, id_request_body,
    id_workspace_of,
};
use crate::legal_portal::{HttpLegalPortalPort, LegalPortalPort};
use crate::notes::{
    NoteChangeInput, NoteCreateInput, NoteResult, NotesView, change_note_body, create_note_body,
    note_result_of, notes_view_for_order_of, notes_view_of,
};
use crate::portal_enroll::{HttpPortalEnrollPort, PortalEnrollPort};
use crate::quick_access::{QuickAccess, bad_quick, quick_access_of, save_body};
use crate::support_threads::{
    SupportThread, ThreadAckInput, ThreadAckOutcome, ack_thread_body, thread_ack_of, threads_of,
};
use crate::tickets::{HttpTicketPort, TicketPort};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineItem {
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
pub struct Fulfillment {
    pub number: String,
    pub created_at: i64,
    pub recorded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRefund {
    pub number: String,
    pub amount_minor: i64,
    pub outstanding_minor: i64,
    pub currency: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub id: String,
    pub number: String,
    pub kind: String,
    pub state: String,
    pub due_date: String,
    pub currency: String,
    pub shared_files: usize,
    pub binding_version: i64,
    pub order_id: String,
    pub fulfillments: Vec<Fulfillment>,
    pub pending_refunds: Vec<PendingRefund>,
    pub actions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerPage {
    pub items: Vec<Customer>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelinePage {
    pub customer: Customer,
    pub items: Vec<TimelineItem>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineDetail {
    pub customer: Customer,
    pub items: Vec<TimelineItem>,
    pub has_more: bool,
    pub coverage: Vec<String>,
    pub limitations: String,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocPage {
    pub items: Vec<Doc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CustomerProfile {
    pub followups: Vec<TimelineItem>,
    pub open_orders: Vec<TimelineItem>,
    pub support_restricted: bool,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextFollowup {
    pub id: String,
    pub due_date: String,
    pub action: String,
    pub order_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesSummary {
    pub customer: Customer,
    pub next_followup: Option<NextFollowup>,
    pub open_orders: i64,
    pub open_opportunities: Option<i64>,
    pub open_support: Option<i64>,
}

pub type PortalOutcome = AckOutcome;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AckOutcome {
    pub id: String,
    pub binding_id: String,
    pub order_id: String,
    pub action: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportEvidenceLink {
    pub id: String,
    pub filename: String,
    pub source_state: String,
    pub link_state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportEvidenceSet {
    pub id: String,
    pub component_ref: String,
    pub expected_target_version: i64,
    pub required_count: i64,
    pub state: String,
    pub links: Vec<SupportEvidenceLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgChoice {
    pub id: String,
    pub slug: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgList {
    pub items: Vec<OrgChoice>,
    pub active_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgSwitch {
    pub organization_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomerError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict(String),
}

impl fmt::Display for CustomerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CustomerError::Unauthorized => write!(f, "unauthorized"),
            CustomerError::NotFound => write!(f, "not found"),
            CustomerError::Unavailable(message) => write!(f, "unavailable: {message}"),
            CustomerError::Invalid(message) => write!(f, "invalid request: {message}"),
            CustomerError::Conflict(message) => write!(f, "conflict: {message}"),
        }
    }
}

impl std::error::Error for CustomerError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, CustomerError>> + Send + 'a>>;

pub trait CustomerPort: Send + Sync {
    fn list_customers<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, CustomerPage>;
    fn get_customer<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TimelinePage>>;
    fn get_customer_page<'a>(
        &'a self,
        id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>>;
    fn sales_summary<'a>(&'a self, customer_id: &'a str) -> Fut<'a, SalesSummary> {
        let _ = customer_id;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer sales summary is not available for this account.".into(),
            ))
        })
    }
    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage>;
    fn get_doc<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>>;
    fn acknowledge_delivery<'a>(&'a self, doc: &'a Doc, key: &'a str) -> Fut<'a, AckOutcome> {
        let _ = (doc, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Delivery acknowledgement is not available for this document.".into(),
            ))
        })
    }
    fn request_support<'a>(
        &'a self,
        doc: &'a Doc,
        note: &'a str,
        key: &'a str,
    ) -> Fut<'a, PortalOutcome> {
        let _ = (doc, note, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Support requests are not available for this document.".into(),
            ))
        })
    }
    fn request_cancellation<'a>(
        &'a self,
        doc: &'a Doc,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PortalOutcome> {
        let _ = (doc, reason, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Cancellation requests are not available for this document.".into(),
            ))
        })
    }
    fn list_support_evidence<'a>(&'a self, doc: &'a Doc) -> Fut<'a, Vec<SupportEvidenceSet>> {
        let _ = doc;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Support file sets are not available for this document.".into(),
            ))
        })
    }
    fn request_support_evidence<'a>(
        &'a self,
        doc: &'a Doc,
        note: &'a str,
        sets: &'a [String],
        key: &'a str,
    ) -> Fut<'a, PortalOutcome> {
        Box::pin(async move {
            if sets.is_empty() {
                self.request_support(doc, note, key).await
            } else {
                Err(CustomerError::Invalid(
                    "Support requests with file sets are not available for this document."
                        .into(),
                ))
            }
        })
    }
    fn list_support_threads<'a>(&'a self, doc: &'a Doc) -> Fut<'a, Vec<SupportThread>> {
        let _ = doc;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Support threads are not available for this document.".into(),
            ))
        })
    }
    fn acknowledge_support_thread<'a>(
        &'a self,
        input: &'a ThreadAckInput,
        key: &'a str,
    ) -> Fut<'a, ThreadAckOutcome> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Support threads are not available for this document.".into(),
            ))
        })
    }
    fn list_organizations<'a>(&'a self) -> Fut<'a, OrgList> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Organization switching is not available for this account.".into(),
            ))
        })
    }
    fn active_organization(&self) -> Option<String> {
        None
    }
    fn scope_stamp(&self) -> String {
        self.active_organization().unwrap_or_default()
    }
    fn legal_port(&self) -> Option<Arc<dyn LegalPortalPort>> {
        None
    }
    fn ticket_port(&self) -> Option<Arc<dyn TicketPort>> {
        None
    }
    fn booking_port(&self) -> Option<Arc<dyn BookingPort>> {
        None
    }
    fn form_port(&self) -> Option<Arc<dyn PublicFormPort>> {
        None
    }
    fn portal_enroll_port(&self) -> Option<Arc<dyn PortalEnrollPort>> {
        None
    }
    fn attachment_port(&self) -> Option<Arc<dyn AttachmentPort>> {
        None
    }
    fn switch_organization<'a>(&'a self, org_id: &'a str, key: &'a str) -> Fut<'a, OrgSwitch> {
        let _ = (org_id, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Organization switching is not available for this account.".into(),
            ))
        })
    }
    fn list_notes<'a>(&'a self, customer_id: &'a str) -> Fut<'a, NotesView> {
        let _ = customer_id;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Contact notes are not available for this account.".into(),
            ))
        })
    }
    fn list_notes_for_order<'a>(&'a self, order_id: &'a str) -> Fut<'a, NotesView> {
        let _ = order_id;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Contact notes are not available for this account.".into(),
            ))
        })
    }
    fn create_note<'a>(
        &'a self,
        input: &'a NoteCreateInput,
        key: &'a str,
    ) -> Fut<'a, NoteResult> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Contact notes are not available for this account.".into(),
            ))
        })
    }
    fn change_note<'a>(
        &'a self,
        input: &'a NoteChangeInput,
        key: &'a str,
    ) -> Fut<'a, NoteResult> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Contact notes are not available for this account.".into(),
            ))
        })
    }
    fn list_duplicates<'a>(&'a self) -> Fut<'a, DupWorkspace> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer duplicate reviews are not available for this account.".into(),
            ))
        })
    }
    fn get_duplicate<'a>(&'a self, review_id: &'a str) -> Fut<'a, Option<DupDetail>> {
        let _ = review_id;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer duplicate reviews are not available for this account.".into(),
            ))
        })
    }
    fn request_duplicate<'a>(
        &'a self,
        input: &'a DupRequestInput,
        key: &'a str,
    ) -> Fut<'a, DupReceipt> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer duplicate reviews are not available for this account.".into(),
            ))
        })
    }
    fn change_duplicate<'a>(
        &'a self,
        input: &'a DupChangeInput,
        key: &'a str,
    ) -> Fut<'a, DupReceipt> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer duplicate reviews are not available for this account.".into(),
            ))
        })
    }
    fn list_identity<'a>(&'a self) -> Fut<'a, IdWorkspace> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer identity reviews are not available for this account.".into(),
            ))
        })
    }
    fn get_identity<'a>(&'a self, change_id: &'a str) -> Fut<'a, Option<IdDetail>> {
        let _ = change_id;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer identity reviews are not available for this account.".into(),
            ))
        })
    }
    fn request_identity<'a>(
        &'a self,
        input: &'a IdRequestInput,
        key: &'a str,
    ) -> Fut<'a, IdReceipt> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer identity reviews are not available for this account.".into(),
            ))
        })
    }
    fn change_identity<'a>(
        &'a self,
        input: &'a IdChangeInput,
        key: &'a str,
    ) -> Fut<'a, IdReceipt> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer identity reviews are not available for this account.".into(),
            ))
        })
    }
    fn list_access<'a>(&'a self) -> Fut<'a, AccessWorkspace> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer access reviews are not available for this account.".into(),
            ))
        })
    }
    fn get_access<'a>(&'a self, binding_id: &'a str) -> Fut<'a, Option<AccessDetail>> {
        let _ = binding_id;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer access reviews are not available for this account.".into(),
            ))
        })
    }
    fn request_access<'a>(
        &'a self,
        input: &'a AccessRequestInput,
        key: &'a str,
    ) -> Fut<'a, AccessReceipt> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer access reviews are not available for this account.".into(),
            ))
        })
    }
    fn change_access<'a>(
        &'a self,
        input: &'a AccessChangeInput,
        key: &'a str,
    ) -> Fut<'a, AccessReceipt> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer access reviews are not available for this account.".into(),
            ))
        })
    }
    fn issue_invitation<'a>(
        &'a self,
        input: &'a InviteInput,
        key: &'a str,
    ) -> Fut<'a, InvitationReceipt> {
        let _ = (input, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer access reviews are not available for this account.".into(),
            ))
        })
    }
    fn list_quick_access<'a>(&'a self) -> Fut<'a, QuickAccess> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Quick access is not available for this account.".into(),
            ))
        })
    }
    fn save_quick_access<'a>(
        &'a self,
        pins: &'a [String],
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, QuickAccess> {
        let _ = (pins, expected_version, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Quick access is not available for this account.".into(),
            ))
        })
    }
    fn list_activity<'a>(&'a self, query: &'a ActivityQuery) -> Fut<'a, ActivityPage> {
        let _ = query;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer activity is not available for this account.".into(),
            ))
        })
    }
    fn activity_metric<'a>(
        &'a self,
        query: &'a ActivityMetricQuery,
    ) -> Fut<'a, ActivityMetric> {
        let _ = query;
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Customer activity is not available for this account.".into(),
            ))
        })
    }
}

pub(crate) const CTX_HEADERS: [&str; 7] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-context-user",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub(crate) fn scoped_headers(
    headers: &[(String, String)],
    context: Option<&Context>,
    context_user: Option<&str>,
) -> Vec<(String, String)> {
    erpx_client::legal_wire::scoped_headers(headers, context, context_user)
}

pub(crate) fn command_headers(
    source: Vec<(String, String)>,
    key: &str,
) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut seen_origin = false;
    for (name, value) in source {
        if name.eq_ignore_ascii_case("content-type") {
            continue;
        }
        if name.eq_ignore_ascii_case("origin") {
            if seen_origin {
                continue;
            }
            seen_origin = true;
        }
        headers.push((name, value));
    }
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
    headers.push(("idempotency-key".to_owned(), key.to_owned()));
    headers
}

pub struct Shared<T>(Arc<T>);

impl<T: Transport> Transport for Shared<T> {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.0.get(url, headers)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.0.post(url, headers, body)
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.0.patch(url, headers, body)
    }
}

pub struct HttpCustomerPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Arc<Mutex<Option<Context>>>,
    context_user: Arc<Mutex<Option<String>>>,
    generation: Arc<Mutex<u64>>,
    sent: Arc<Mutex<Vec<(String, String, String)>>>,
    org_ack: Arc<Mutex<Option<(String, String, (u64, Option<Context>, Option<String>))>>>,
    doc_scope: Arc<Mutex<HashMap<(String, i64), (u64, Option<Context>, Option<String>)>>>,
    transport: Shared<T>,
    upload_transport: Option<Arc<dyn BytesTransport>>,
}

impl<T: Transport> HttpCustomerPort<T> {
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
            context: Arc::new(Mutex::new(None)),
            context_user: Arc::new(Mutex::new(None)),
            generation: Arc::new(Mutex::new(0)),
            sent: Arc::new(Mutex::new(Vec::new())),
            org_ack: Arc::new(Mutex::new(None)),
            doc_scope: Arc::new(Mutex::new(HashMap::new())),
            transport: Shared(Arc::new(transport)),
            upload_transport: None,
        }
    }

    pub fn with_upload_transport(mut self, transport: Arc<dyn BytesTransport>) -> Self {
        self.upload_transport = Some(transport);
        self
    }

    pub fn with_context(self, context: Context) -> Self {
        self.install_context(context);
        self
    }

}

impl<T: Transport + Send + Sync> HttpCustomerPort<T> {
    pub fn list_notes_for_order<'a>(&'a self, order_id: &'a str) -> Fut<'a, NotesView> {
        Box::pin(async move {
            self.check(order_id, "order id is required")?;
            let stamp = self.capture_stamp();
            let suffix = format!("/customer-notes?orderId={}", escape(order_id));
            let reply = self.get(&suffix)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            notes_view_for_order_of(&data, order_id)
        })
    }
}

impl<T: Transport> HttpCustomerPort<T> {
    pub fn with_context_user(self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        let valid = !user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch));
        {
            let mut generation = match self.generation.lock() {
                Ok(held) => held,
                Err(poisoned) => poisoned.into_inner(),
            };
            let mut held = match self.context_user.lock() {
                Ok(held) => held,
                Err(poisoned) => poisoned.into_inner(),
            };
            if valid {
                if held.as_deref() != Some(user_id.as_str()) {
                    *held = Some(user_id);
                    *generation = generation.wrapping_add(1);
                    self.clear_sent();
                }
            } else if held.is_some() {
                *held = None;
                *generation = generation.wrapping_add(1);
                self.clear_sent();
            }
        }
        self
    }

    fn held_context(&self) -> Option<Context> {
        match self.context.lock() {
            Ok(held) => held.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn install_context(&self, context: Context) {
        let mut generation = match self.generation.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let mut held = match self.context.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        *held = Some(context);
        *generation = generation.wrapping_add(1);
        self.clear_sent();
    }

    fn capture_stamp(&self) -> (u64, Option<Context>, Option<String>) {
        let generation = match self.generation.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let user = match self.context_user.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let context = match self.context.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        (*generation, context.clone(), user.clone())
    }

    fn check_stamp(
        &self,
        stamp: &(u64, Option<Context>, Option<String>),
    ) -> Result<(), CustomerError> {
        let generation = match self.generation.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let user = match self.context_user.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let context = match self.context.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        if *generation == stamp.0 && *context == stamp.1 && *user == stamp.2 {
            Ok(())
        } else {
            Err(stale_org_error())
        }
    }

    fn stamp_headers(
        &self,
        scoped: bool,
    ) -> ((u64, Option<Context>, Option<String>), Vec<(String, String)>) {
        let generation = match self.generation.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let user = match self.context_user.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let context = match self.context.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let headers = if scoped {
            scoped_headers(&self.headers, context.as_ref(), user.as_deref())
        } else {
            scoped_headers(&self.headers, None, None)
        };
        ((*generation, context.clone(), user.clone()), headers)
    }

    fn install_context_if_unchanged(
        &self,
        context: Context,
        stamp: &(u64, Option<Context>, Option<String>),
    ) -> Result<(), CustomerError> {
        let mut generation = match self.generation.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let user = match self.context_user.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let mut held = match self.context.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        if *generation != stamp.0 || *user != stamp.2 || *held != stamp.1 {
            return Err(stale_org_error());
        }
        *held = Some(context);
        *generation = generation.wrapping_add(1);
        self.clear_sent();
        Ok(())
    }

    fn clear_sent(&self) {
        let mut held = match self.sent.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        held.clear();
        let mut ack = match self.org_ack.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        *ack = None;
    }

    fn org_ack_for(&self, key: &str, org_id: &str) -> bool {
        let held = match self.org_ack.lock() {
            Ok(held) => held.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        matches!(
            held,
            Some((seen_key, seen_org, stamp))
                if seen_key == key && seen_org == org_id && stamp == self.capture_stamp()
        )
    }

    fn record_org_ack(
        &self,
        key: &str,
        org_id: &str,
        stamp: &(u64, Option<Context>, Option<String>),
    ) {
        let mut held = match self.org_ack.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        *held = Some((key.to_owned(), org_id.to_owned(), stamp.clone()));
    }

    fn record_doc_scope(
        &self,
        doc: &Doc,
        stamp: &(u64, Option<Context>, Option<String>),
    ) {
        let mut held = match self.doc_scope.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        held.insert((doc.id.clone(), doc.binding_version), stamp.clone());
    }

    fn check_doc_scope(&self, doc: &Doc) -> Result<(), CustomerError> {
        let recorded = {
            let held = match self.doc_scope.lock() {
                Ok(held) => held,
                Err(poisoned) => poisoned.into_inner(),
            };
            held.get(&(doc.id.clone(), doc.binding_version)).cloned()
        };
        let Some(recorded) = recorded else {
            return Ok(());
        };
        if recorded == self.capture_stamp() {
            Ok(())
        } else {
            Err(stale_org_error())
        }
    }

    fn base_headers(&self) -> Vec<(String, String)> {
        scoped_headers(&self.headers, None, None)
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn portal_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/customer-portal/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn portals_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/portals/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn booking_origin(&self) -> Option<String> {
        let mut origins: Vec<String> = Vec::new();
        for (name, value) in &self.headers {
            if name.eq_ignore_ascii_case("origin")
                && !value.trim().is_empty()
                && !origins.contains(value)
            {
                origins.push(value.clone());
            }
        }
        if origins.len() > 1 {
            return None;
        }
        if let Some(origin) = origins.into_iter().next() {
            return Some(origin);
        }
        let base = self.base.trim_end_matches('/');
        if let Some(rest) = base.strip_prefix("https://") {
            if !rest.is_empty() && !rest.contains(['/', '?', '#', '@']) {
                return Some(base.to_owned());
            }
            if let Some(authority) = rest.split('/').next().filter(|a| !a.is_empty()) {
                return Some(format!("https://{authority}"));
            }
        }
        let mut hosts: Vec<String> = Vec::new();
        for (name, value) in &self.headers {
            if name.eq_ignore_ascii_case("host")
                && !value.trim().is_empty()
                && !hosts.contains(value)
            {
                hosts.push(value.clone());
            }
        }
        if hosts.len() == 1 && self.base.starts_with("https://") {
            return Some(format!("https://{}", hosts[0]));
        }
        None
    }

    fn check(&self, id: &str, message: &str) -> Result<(), CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        if id.is_empty() {
            return Err(CustomerError::Invalid(message.into()));
        }
        Ok(())
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, CustomerError> {
        self.get_with(suffix, true)
    }

    fn get_unscoped(&self, suffix: &str) -> Result<TransportResponse, CustomerError> {
        self.get_with(suffix, false)
    }

    fn get_with(&self, suffix: &str, scoped: bool) -> Result<TransportResponse, CustomerError> {
        let url = self.url(suffix);
        self.get_url(&url, scoped)
    }

    fn get_portal(&self, suffix: &str) -> Result<TransportResponse, CustomerError> {
        let url = self.portal_url(suffix);
        self.get_url(&url, true)
    }

    fn get_portals(&self, suffix: &str) -> Result<TransportResponse, CustomerError> {
        let url = self.portals_url(suffix);
        self.get_url(&url, true)
    }

    fn get_url(&self, url: &str, scoped: bool) -> Result<TransportResponse, CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        let (stamp, headers) = self.stamp_headers(scoped);
        let reply = self.transport.get(url, &headers);
        self.check_stamp(&stamp)?;
        let reply = reply.map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, CustomerError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(CustomerError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn post_command(
        &self,
        suffix: &str,
        key: &str,
        body: &str,
    ) -> Result<TransportResponse, CustomerError> {
        self.post_command_with(suffix, key, body, true)
    }

    fn post_command_unscoped(
        &self,
        suffix: &str,
        key: &str,
        body: &str,
    ) -> Result<TransportResponse, CustomerError> {
        self.post_command_with(suffix, key, body, false)
    }

    fn record_command(&self, url: &str, key: &str, body: &str) -> Result<(), CustomerError> {
        let mut sent = match self.sent.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some((_, seen_url, seen_body)) =
            sent.iter().find(|(seen, _, _)| seen.as_str() == key)
        {
            return if seen_url == url && seen_body == body {
                Ok(())
            } else {
                Err(CustomerError::Conflict(
                    "idempotency key reused with a different request".into(),
                ))
            };
        }
        sent.push((key.to_owned(), url.to_owned(), body.to_owned()));
        Ok(())
    }

    fn post_command_with(
        &self,
        suffix: &str,
        key: &str,
        body: &str,
        scoped: bool,
    ) -> Result<TransportResponse, CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        let url = self.url(suffix);
        self.record_command(&url, key, body)?;
        let (stamp, source) = self.stamp_headers(scoped);
        let headers = command_headers(source, key);
        let reply = self.transport.post(&url, &headers, body);
        self.check_stamp(&stamp)?;
        let reply = reply.map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post_portal_command(
        &self,
        suffix: &str,
        key: &str,
        body: &str,
    ) -> Result<TransportResponse, CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        let (stamp, source) = self.stamp_headers(true);
        let mut headers = command_headers(source, key);
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("origin"))
        {
            if let Some(origin) = self.booking_origin() {
                headers.push(("origin".to_owned(), origin));
            }
        }
        let url = self.portal_url(suffix);
        self.record_command(&url, key, body)?;
        let reply = self.transport.post(&url, &headers, body);
        self.check_stamp(&stamp)?;
        let reply = reply.map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post_portals_command(
        &self,
        suffix: &str,
        key: &str,
        body: &str,
    ) -> Result<TransportResponse, CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        let (stamp, source) = self.stamp_headers(true);
        let headers = command_headers(source, key);
        let url = self.portals_url(suffix);
        self.record_command(&url, key, body)?;
        let reply = self.transport.post(&url, &headers, body);
        self.check_stamp(&stamp)?;
        let reply = reply.map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn request_support_with(
        &self,
        doc: &Doc,
        note: &str,
        sets: &[String],
        key: &str,
    ) -> Result<PortalOutcome, CustomerError> {
        self.check(&doc.id, "portal document id is required")?;
        if doc.binding_version < 1 {
            return Err(CustomerError::Invalid(
                "Document access version is missing. Refresh the document, then try again."
                    .into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(CustomerError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        self.check_doc_scope(doc)?;
        let note = note.trim();
        if note.is_empty() {
            return Err(CustomerError::Invalid(
                "Write a short note describing the help you need.".into(),
            ));
        }
        if note.chars().count() > 500 || note.chars().any(char::is_control) {
            return Err(CustomerError::Invalid(
                "Record a note of at most 500 characters.".into(),
            ));
        }
        if sets.len() > 20 {
            return Err(CustomerError::Invalid(
                "Choose at most 20 available attachments.".into(),
            ));
        }
        let mut seen: Vec<&String> = Vec::new();
        for set in sets {
            if set.is_empty()
                || set.len() > 180
                || set.chars().any(char::is_control)
                || seen.contains(&set)
            {
                return Err(CustomerError::Invalid(
                    "Choose available file sets to attach.".into(),
                ));
            }
            seen.push(set);
        }
        let body = serde_json::json!({
            "bindingId": doc.id,
            "expectedBindingVersion": doc.binding_version,
            "action": "request_support",
            "note": note,
            "attachmentSetIds": sets
        })
        .to_string();
        let stamp = self.capture_stamp();
        let reply = self.post_command("/customer-portal", key, &body)?;
        self.check_stamp(&stamp)?;
        let data = data_of(&reply.body)?;
        portal_outcome_of(&data, &doc.id, &doc.order_id, "request_support")
    }

    fn cancellation_with(
        &self,
        doc: &Doc,
        reason: &str,
        key: &str,
    ) -> Result<PortalOutcome, CustomerError> {
        self.check(&doc.id, "portal document id is required")?;
        if doc.binding_version < 1 {
            return Err(CustomerError::Invalid(
                "Document access version is missing. Refresh the document, then try again."
                    .into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(CustomerError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        self.check_doc_scope(doc)?;
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(CustomerError::Invalid(
                "Record the reason you are requesting cancellation.".into(),
            ));
        }
        if reason.chars().count() > 500 || reason.chars().any(char::is_control) {
            return Err(CustomerError::Invalid(
                "Record a note of at most 500 characters.".into(),
            ));
        }
        let body = serde_json::json!({
            "bindingId": doc.id,
            "expectedBindingVersion": doc.binding_version,
            "action": "request_cancellation",
            "note": reason,
            "attachmentSetIds": []
        })
        .to_string();
        let stamp = self.capture_stamp();
        let reply = self.post_command("/customer-portal", key, &body)?;
        self.check_stamp(&stamp)?;
        let data = data_of(&reply.body)?;
        portal_outcome_of(&data, &doc.id, &doc.order_id, "request_cancellation")
    }
}

pub fn stale_org_error() -> CustomerError {
    CustomerError::Unavailable(
        "organization changed while loading; refresh to load current organization records".into(),
    )
}

pub(crate) fn map_status(status: u16, body: &str) -> CustomerError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => CustomerError::Unauthorized,
        404 => CustomerError::NotFound,
        409 => CustomerError::Conflict(message),
        400 | 422 => CustomerError::Invalid(message),
        _ => CustomerError::Unavailable(message),
    }
}

fn portal_outcome_of(
    data: &Value,
    binding_id: &str,
    order_id: &str,
    action: &str,
) -> Result<AckOutcome, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid portal acknowledgement".into());
    let text = |keys: &[&str]| -> Result<String, CustomerError> {
        let value = text_of(data, keys);
        if value.is_empty() {
            Err(bad())
        } else {
            Ok(value)
        }
    };
    let created_at = data
        .get("createdAt")
        .or_else(|| data.get("created_at"))
        .and_then(Value::as_i64)
        .filter(|value| (0..=MAX_SAFE).contains(value))
        .ok_or_else(bad)?;
    let outcome = AckOutcome {
        id: text(&["id"])?,
        binding_id: text(&["bindingId", "binding_id"])?,
        order_id: text(&["orderId", "order_id"])?,
        action: text(&["action"])?,
        status: text(&["status"])?,
        created_at,
    };
    if outcome.binding_id != binding_id
        || outcome.action != action
        || outcome.status != "recorded"
        || (!order_id.is_empty() && outcome.order_id != order_id)
    {
        return Err(bad());
    }
    Ok(outcome)
}

fn evidence_sets_of(data: &Value) -> Result<Vec<SupportEvidenceSet>, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid support evidence sets".into());
    let rows = match data.as_array() {
        Some(rows) => rows.clone(),
        None => data
            .get("sets")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(bad)?,
    };
    let mut sets = Vec::new();
    for row in &rows {
        let id = text_of(row, &["id"]);
        let state = text_of(row, &["state"]);
        let component_ref = match row.get("componentRef") {
            Some(Value::String(value)) => value.clone(),
            Some(Value::Null) | None => String::new(),
            Some(_) => return Err(bad()),
        };
        let expected_target_version = row
            .get("expectedTargetVersion")
            .or_else(|| row.get("expected_target_version"))
            .and_then(Value::as_i64)
            .ok_or_else(bad)?;
        let required_count = row
            .get("requiredCount")
            .or_else(|| row.get("required_count"))
            .and_then(Value::as_i64)
            .filter(|value| *value >= 0)
            .ok_or_else(bad)?;
        let link_rows = row.get("links").and_then(Value::as_array).ok_or_else(bad)?;
        if id.is_empty()
            || id.len() > 180
            || id.chars().any(char::is_control)
            || state.is_empty()
            || sets
                .iter()
                .any(|seen: &SupportEvidenceSet| seen.id == id)
        {
            return Err(bad());
        }
        let mut links = Vec::new();
        for link in link_rows {
            let link_id = text_of(link, &["id"]);
            let filename = text_of(link, &["filename"]);
            let link_state = text_of(link, &["linkState", "link_state"]);
            let source_state = match link
                .get("sourceState")
                .or_else(|| link.get("source_state"))
            {
                Some(Value::String(value)) => value.clone(),
                Some(Value::Null) | None => String::new(),
                Some(_) => return Err(bad()),
            };
            if link_id.is_empty()
                || link_id.len() > 180
                || link_id.chars().any(char::is_control)
                || filename.is_empty()
                || filename.chars().any(char::is_control)
                || link_state.is_empty()
                || links
                    .iter()
                    .any(|seen: &SupportEvidenceLink| seen.id == link_id)
            {
                return Err(bad());
            }
            links.push(SupportEvidenceLink {
                id: link_id,
                filename,
                source_state,
                link_state,
            });
        }
        sets.push(SupportEvidenceSet {
            id,
            component_ref,
            expected_target_version,
            required_count,
            state,
            links,
        });
    }
    Ok(sets)
}

fn org_list_of(data: &Value, active_id: Option<String>) -> Result<OrgList, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid organization list".into());
    let rows = data
        .get("companies")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    let mut items = Vec::new();
    for row in rows {
        let id = text_of(row, &["id"]);
        let slug = text_of(row, &["slug"]);
        if id.is_empty()
            || slug.is_empty()
            || id.len() > 256
            || slug.len() > 128
            || id.chars().any(char::is_control)
            || slug
                .chars()
                .any(|ch: char| ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\'))
            || items
                .iter()
                .any(|seen: &OrgChoice| seen.id == id || seen.slug == slug)
        {
            return Err(bad());
        }
        items.push(OrgChoice {
            id,
            slug,
            name: text_of(row, &["name"]),
        });
    }
    Ok(OrgList { items, active_id })
}

fn work_context_of(data: &Value, org_id: &str) -> Result<Context, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid organization switch".into());
    if data.get("valid").and_then(Value::as_bool) != Some(true) {
        return Err(bad());
    }
    if text_of(data, &["companyId", "company_id"]) != org_id {
        return Err(bad());
    }
    let selection = data.get("selection").ok_or_else(bad)?;
    let assignment = text_of(selection, &["assignmentId", "assignment_id"]);
    if assignment.is_empty() {
        return Err(bad());
    }
    let options = data
        .get("options")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if options.is_empty() {
        return Err(bad());
    }
    let selected = options
        .iter()
        .find(|option| text_of(option, &["id"]) == assignment)
        .ok_or_else(bad)?;
    if text_of(selected, &["companyId", "company_id"]) != org_id {
        return Err(bad());
    }
    let revision = selection
        .get("revision")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 0)
        .ok_or_else(bad)?;
    let version = selection
        .get("assignmentVersion")
        .or_else(|| selection.get("assignment_version"))
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(bad)?;
    if selected.get("version").and_then(Value::as_i64) != Some(version) {
        return Err(bad());
    }
    let branch = text_of(selected, &["branchSlug", "branch_slug"]);
    let department = text_of(selected, &["departmentSlug", "department_slug"]);
    Context::new(
        org_id.to_owned(),
        assignment,
        revision as u64,
        version as u64,
        (!branch.is_empty()).then_some(branch),
        (!department.is_empty()).then_some(department),
    )
    .ok_or_else(bad)
}

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_PAGE_ROWS: usize = 1000;

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

fn bounded_text(value: &str, min: usize, max: usize) -> bool {
    let count = value.chars().count();
    (min..=max).contains(&count) && !value.chars().any(char::is_control)
}

fn req_text(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn req_int(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| row.get(*key))
        .and_then(Value::as_i64)
}

fn customer_of(row: &Value) -> Option<Customer> {
    let customer = Customer {
        id: req_text(row, &["id"])?,
        name: req_text(row, &["name"])?,
        code: req_text(row, &["code"])?,
    };
    (valid_id(&customer.id)
        && bounded_text(&customer.name, 1, 300)
        && bounded_text(&customer.code, 0, 200))
        .then_some(customer)
}

fn item_of(row: &Value) -> Option<TimelineItem> {
    let item = TimelineItem {
        id: req_text(row, &["id"])?,
        source_id: req_text(row, &["source_id", "sourceId"])?,
        source_type: req_text(row, &["source_type", "sourceType"])?,
        title: req_text(row, &["title"])?,
        status: req_text(row, &["status"])?,
        version: req_int(row, &["version"])?,
        at: req_int(row, &["at"])?,
        href: req_text(row, &["href"])?,
    };
    (valid_id(&item.id)
        && bounded_text(&item.source_id, 1, 200)
        && bounded_text(&item.source_type, 1, 64)
        && bounded_text(&item.title, 1, 500)
        && bounded_text(&item.status, 1, 64)
        && (1..=MAX_SAFE).contains(&item.version)
        && (0..=MAX_SAFE).contains(&item.at)
        && bounded_text(&item.href, 0, 1024)
        && !item.href.chars().any(char::is_whitespace))
        .then_some(item)
}

fn actions_of(row: &Value) -> Option<Vec<String>> {
    match row.get("actions") {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(entries)) => {
            if entries.len() > 100 {
                return None;
            }
            let mut actions = Vec::new();
            for entry in entries {
                let action = if let Some(action) = entry.as_str() {
                    action.to_owned()
                } else if let Some(action) = entry.get("action").and_then(Value::as_str) {
                    action.to_owned()
                } else {
                    return None;
                };
                if !bounded_text(&action, 1, 200) || actions.contains(&action) {
                    return None;
                }
                actions.push(action);
            }
            Some(actions)
        }
        Some(_) => None,
    }
}

fn fulfillments_of(row: &Value) -> Option<Vec<Fulfillment>> {
    match row.get("fulfillments") {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(entries)) => {
            if entries.len() > 100 {
                return None;
            }
            let mut fulfillments = Vec::new();
            for entry in entries {
                let number = req_text(entry, &["number"])?;
                let created_at = req_int(entry, &["created_at", "createdAt"])?;
                let recorded = entry.get("recorded")?.as_bool()?;
                let fulfillment = Fulfillment {
                    number,
                    created_at,
                    recorded,
                };
                if !bounded_text(&fulfillment.number, 1, 300)
                    || !(0..=MAX_SAFE).contains(&fulfillment.created_at)
                    || fulfillments
                        .iter()
                        .any(|seen: &Fulfillment| seen.number == fulfillment.number)
                {
                    return None;
                }
                fulfillments.push(fulfillment);
            }
            Some(fulfillments)
        }
        Some(_) => None,
    }
}

fn refunds_of(row: &Value) -> Option<Vec<PendingRefund>> {
    match row.get("pending_refunds").or_else(|| row.get("pendingRefunds")) {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(entries)) => {
            if entries.len() > 100 {
                return None;
            }
            let mut refunds = Vec::new();
            for entry in entries {
                let refund = PendingRefund {
                    number: req_text(entry, &["number"])?,
                    amount_minor: req_int(entry, &["amount_minor", "amountMinor"])?,
                    outstanding_minor: req_int(
                        entry,
                        &["outstanding_minor", "outstandingMinor"],
                    )?,
                    currency: req_text(entry, &["currency"])?,
                    status: req_text(entry, &["status"])?,
                    created_at: req_int(entry, &["created_at", "createdAt"])?,
                };
                if !bounded_text(&refund.number, 1, 300)
                    || !(1..=MAX_SAFE).contains(&refund.amount_minor)
                    || !(1..=MAX_SAFE).contains(&refund.outstanding_minor)
                    || refund.outstanding_minor > refund.amount_minor
                    || !bounded_text(&refund.currency, 1, 8)
                    || !matches!(refund.status.as_str(), "pending" | "approved")
                    || !(0..=MAX_SAFE).contains(&refund.created_at)
                    || refunds
                        .iter()
                        .any(|seen: &PendingRefund| seen.number == refund.number)
                {
                    return None;
                }
                refunds.push(refund);
            }
            Some(refunds)
        }
        Some(_) => None,
    }
}

fn doc_of(row: &Value) -> Option<Doc> {
    let id = req_text(row, &["binding_id", "bindingId", "id"])?;
    if !valid_id(&id) {
        return None;
    }
    let shared_files = match row.get("shared_files").or_else(|| row.get("sharedFiles")) {
        None | Some(Value::Null) => 0,
        Some(Value::Array(files)) => {
            if files.len() > 1000 {
                return None;
            }
            files.len()
        }
        Some(_) => return None,
    };
    let order_id = match row.get("order_id").or_else(|| row.get("orderId")) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(_) => return None,
    };
    let doc = Doc {
        id,
        number: req_text(row, &["number"])?,
        kind: req_text(row, &["kind"])?,
        state: req_text(row, &["state", "status"])?,
        due_date: req_text(row, &["due_date", "dueDate"])?,
        currency: req_text(row, &["currency"])?,
        shared_files,
        binding_version: req_int(row, &["binding_version", "bindingVersion"])?,
        order_id,
        fulfillments: fulfillments_of(row)?,
        pending_refunds: refunds_of(row)?,
        actions: actions_of(row)?,
    };
    (bounded_text(&doc.number, 1, 200)
        && bounded_text(&doc.kind, 1, 100)
        && bounded_text(&doc.state, 1, 100)
        && bounded_text(&doc.due_date, 0, 32)
        && bounded_text(&doc.currency, 1, 16)
        && (1..=MAX_SAFE).contains(&doc.binding_version)
        && bounded_text(&doc.order_id, 0, 200))
        .then_some(doc)
}

fn rows_of<'a>(data: &'a Value, message: &str) -> Result<Vec<&'a Value>, CustomerError> {
    data.get("items")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_PAGE_ROWS)
        .map(|rows| rows.iter().collect())
        .ok_or_else(|| CustomerError::Unavailable(message.into()))
}

fn page_cursor_of(data: &Value, bad: &dyn Fn() -> CustomerError) -> Result<(bool, Option<String>), CustomerError> {
    let has_more = data
        .get("hasMore")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let next_cursor = match data.get("nextCursor") {
        Some(Value::String(cursor)) if bounded_text(cursor, 1, 1024) => Some(cursor.clone()),
        Some(Value::Null) => None,
        _ => return Err(bad()),
    };
    if has_more != next_cursor.is_some() {
        return Err(bad());
    }
    Ok((has_more, next_cursor))
}

fn b64v(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some((byte - b'A') as u32),
        b'a'..=b'z' => Some((byte - b'a' + 26) as u32),
        b'0'..=b'9' => Some((byte - b'0' + 52) as u32),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

fn cur_bytes(value: &str) -> Option<Vec<u8>> {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut i = 0;
    while i < bytes.len() {
        let rem = bytes.len() - i;
        let n = (b64v(bytes[i])? << 18)
            | (b64v(*bytes.get(i + 1)?)? << 12)
            | ((if rem > 2 { b64v(*bytes.get(i + 2)?)? } else { 0 }) << 6)
            | (if rem > 3 { b64v(*bytes.get(i + 3)?)? } else { 0 });
        out.push((n >> 16) as u8);
        if rem > 2 {
            out.push((n >> 8) as u8);
        }
        if rem > 3 {
            out.push(n as u8);
        }
        i += 4;
    }
    Some(out)
}

fn cur_ok(cursor: &str, customer_id: &str, last: &TimelineItem) -> bool {
    if !(1..=1000).contains(&cursor.chars().count()) {
        return false;
    }
    let Some(bytes) = cur_bytes(cursor) else {
        return false;
    };
    let Ok(wire) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    let Some(obj) = wire.as_object() else {
        return false;
    };
    if obj.len() != 3 {
        return false;
    }
    let Some(scope) = obj.get("scope").and_then(Value::as_str) else {
        return false;
    };
    let Some(at) = obj.get("at").and_then(Value::as_i64) else {
        return false;
    };
    let Some(id) = obj.get("id").and_then(Value::as_str) else {
        return false;
    };
    if at != last.at || id != last.id {
        return false;
    }
    let Ok(tuple) = serde_json::from_str::<Value>(scope) else {
        return false;
    };
    let Some(parts) = tuple.as_array() else {
        return false;
    };
    if parts.len() != 4 {
        return false;
    }
    let scoped = |v: &Value| {
        v.is_null() || v.as_str().is_some_and(|s| bounded_text(s, 1, 200))
    };
    parts[0].as_str().is_some_and(|s| bounded_text(s, 1, 200))
        && scoped(&parts[1])
        && scoped(&parts[2])
        && parts[3].as_str() == Some(customer_id)
}

fn timeline_detail_of(data: &Value, customer_id: &str) -> Result<TimelineDetail, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid customer timeline".into());
    let customer = data
        .get("customer")
        .and_then(customer_of)
        .filter(|parsed| parsed.id == customer_id)
        .ok_or_else(bad)?;
    let mut items = Vec::new();
    for row in rows_of(data, "invalid customer timeline")? {
        let item = item_of(row).ok_or_else(bad)?;
        if items.iter().any(|seen: &TimelineItem| seen.id == item.id) {
            return Err(bad());
        }
        items.push(item);
    }
    let (has_more, next_cursor) = page_cursor_of(data, &bad)?;
    if has_more {
        let cursor = next_cursor.as_deref().ok_or_else(bad)?;
        let last = items.last().ok_or_else(bad)?;
        if !cur_ok(cursor, customer_id, last) {
            return Err(bad());
        }
    }
    let coverage_rows = data
        .get("coverage")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad)?;
    let mut coverage = Vec::new();
    for entry in coverage_rows {
        let text = entry.as_str().ok_or_else(bad)?;
        if !bounded_text(text, 1, 200) || coverage.iter().any(|seen: &String| seen == text) {
            return Err(bad());
        }
        coverage.push(text.to_owned());
    }
    let limitations = data
        .get("limitations")
        .and_then(Value::as_str)
        .filter(|text| bounded_text(text, 0, 2000))
        .ok_or_else(bad)?
        .to_owned();
    Ok(TimelineDetail {
        customer,
        items,
        has_more,
        coverage,
        limitations,
        next_cursor,
    })
}

pub fn customer_profile_of(detail: &TimelineDetail) -> CustomerProfile {
    let covered = |name: &str| detail.coverage.iter().any(|entry| entry == name);
    let by_type = |source_type: &str| {
        detail
            .items
            .iter()
            .filter(|item| item.source_type == source_type)
            .cloned()
            .collect::<Vec<TimelineItem>>()
    };
    CustomerProfile {
        followups: by_type("followup"),
        open_orders: by_type("order")
            .into_iter()
            .filter(|item| {
                !matches!(
                    item.status.as_str(),
                    "fulfilled" | "converted" | "cancelled"
                )
            })
            .collect(),
        support_restricted: !covered("Support case history"),
        complete: !detail.has_more,
    }
}

fn opt_count_of(row: &Value, keys: &[&str]) -> Option<Option<i64>> {
    let value = keys.iter().find_map(|key| row.get(*key))?;
    match value {
        Value::Null => Some(None),
        _ => value
            .as_i64()
            .filter(|count| (0..=1_000_000_000).contains(count))
            .map(Some),
    }
}

fn next_followup_of(row: &Value) -> Option<Option<NextFollowup>> {
    let value = row.get("nextFollowup").or_else(|| row.get("next_followup"))?;
    match value {
        Value::Null => Some(None),
        Value::Object(_) => {
            let followup = NextFollowup {
                id: req_text(value, &["id"])?,
                due_date: req_text(value, &["due_date", "dueDate"])?,
                action: req_text(value, &["action"])?,
                order_id: req_text(value, &["order_id", "orderId"])?,
            };
            (valid_id(&followup.id)
                && valid_id(&followup.order_id)
                && bounded_text(&followup.due_date, 1, 64)
                && bounded_text(&followup.action, 1, 500))
            .then_some(followup)
            .map(Some)
        }
        _ => None,
    }
}

pub fn sales_summary_of(data: &Value, customer_id: &str) -> Result<SalesSummary, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid customer sales summary".into());
    let customer = data
        .get("customer")
        .and_then(customer_of)
        .filter(|parsed| parsed.id == customer_id)
        .ok_or_else(bad)?;
    let open_orders = req_int(data, &["openOrders", "open_orders"])
        .filter(|count| (0..=1_000_000_000).contains(count))
        .ok_or_else(bad)?;
    Ok(SalesSummary {
        customer,
        next_followup: next_followup_of(data).ok_or_else(bad)?,
        open_orders,
        open_opportunities: opt_count_of(data, &["openOpportunities", "open_opportunities"])
            .ok_or_else(bad)?,
        open_support: opt_count_of(data, &["openSupport", "open_support"]).ok_or_else(bad)?,
    })
}

fn docs_of(data: &Value) -> Result<Vec<Doc>, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid customer portal projection".into());
    let mut docs = Vec::new();
    for row in rows_of(data, "invalid customer portal projection")? {
        let doc = doc_of(row).ok_or_else(bad)?;
        if docs.iter().any(|seen: &Doc| seen.id == doc.id) {
            return Err(bad());
        }
        docs.push(doc);
    }
    Ok(docs)
}

pub(crate) fn data_of(body: &str) -> Result<Value, CustomerError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| CustomerError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| CustomerError::Unavailable("missing data envelope".into()))
}

impl<T: Transport + Send + Sync + 'static> CustomerPort for HttpCustomerPort<T> {
    fn list_customers<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
        Box::pin(async move {
            let suffix = format!("/customers{}", cursor_suffix(cursor));
            let stamp = self.capture_stamp();
            let reply = self.get(&suffix)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let bad = || CustomerError::Unavailable("invalid customer directory".into());
            let mut items = Vec::new();
            for row in rows_of(&data, "invalid customer directory")? {
                let customer = customer_of(row).ok_or_else(bad)?;
                if items.iter().any(|seen: &Customer| seen.id == customer.id) {
                    return Err(bad());
                }
                items.push(customer);
            }
            let (_, next_cursor) = page_cursor_of(&data, &bad)?;
            Ok(CustomerPage { items, next_cursor })
        })
    }

    fn get_customer<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TimelinePage>> {
        Box::pin(async move {
            Ok(self
                .get_customer_page(id, None)
                .await?
                .map(|detail| TimelinePage {
                    customer: detail.customer,
                    items: detail.items,
                    next_cursor: detail.next_cursor,
                }))
        })
    }

    fn get_customer_page<'a>(
        &'a self,
        id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>> {
        Box::pin(async move {
            self.check(id, "customer id is required")?;
            let stamp = self.capture_stamp();
            let suffix = format!(
                "/customers/{}/timeline{}",
                escape(id),
                cursor_suffix(cursor)
            );
            let reply = self.get_opt(&suffix)?;
            self.check_stamp(&stamp)?;
            let Some(reply) = reply else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(timeline_detail_of(&data, id)?))
        })
    }

    fn sales_summary<'a>(&'a self, customer_id: &'a str) -> Fut<'a, SalesSummary> {
        Box::pin(async move {
            self.check(customer_id, "customer id is required")?;
            let stamp = self.capture_stamp();
            let suffix = format!("/customers/{}/sales-summary", escape(customer_id));
            let reply = self.get(&suffix)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            sales_summary_of(&data, customer_id)
        })
    }

    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let stamp = self.capture_stamp();
            let reply = self.get("/customer-portal")?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let items = docs_of(&data)?;
            for doc in &items {
                self.record_doc_scope(doc, &stamp);
            }
            Ok(DocPage { items })
        })
    }

    fn get_doc<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move {
            self.check(id, "portal document id is required")?;
            let stamp = self.capture_stamp();
            let reply = self.get_opt("/customer-portal")?;
            self.check_stamp(&stamp)?;
            let Some(reply) = reply else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let docs = docs_of(&data)?;
            for doc in &docs {
                self.record_doc_scope(doc, &stamp);
            }
            Ok(docs.into_iter().find(|doc| doc.id == id))
        })
    }

    fn acknowledge_delivery<'a>(&'a self, doc: &'a Doc, key: &'a str) -> Fut<'a, AckOutcome> {
        Box::pin(async move {
            self.check(&doc.id, "portal document id is required")?;
            if doc.binding_version < 1 {
                return Err(CustomerError::Invalid(
                    "Document access version is missing. Refresh the document, then try again."
                        .into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            self.check_doc_scope(doc)?;
            let body = serde_json::json!({
                "bindingId": doc.id,
                "expectedBindingVersion": doc.binding_version,
                "action": "acknowledge_delivery",
                "note": "",
                "attachmentSetIds": []
            })
            .to_string();
            let stamp = self.capture_stamp();
            let reply = self.post_command("/customer-portal", key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            portal_outcome_of(&data, &doc.id, &doc.order_id, "acknowledge_delivery")
        })
    }

    fn request_support<'a>(
        &'a self,
        doc: &'a Doc,
        note: &'a str,
        key: &'a str,
    ) -> Fut<'a, PortalOutcome> {
        Box::pin(async move { self.request_support_with(doc, note, &[], key) })
    }

    fn request_cancellation<'a>(
        &'a self,
        doc: &'a Doc,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PortalOutcome> {
        Box::pin(async move { self.cancellation_with(doc, reason, key) })
    }

    fn request_support_evidence<'a>(
        &'a self,
        doc: &'a Doc,
        note: &'a str,
        sets: &'a [String],
        key: &'a str,
    ) -> Fut<'a, PortalOutcome> {
        Box::pin(async move { self.request_support_with(doc, note, sets, key) })
    }

    fn list_support_evidence<'a>(&'a self, doc: &'a Doc) -> Fut<'a, Vec<SupportEvidenceSet>> {
        Box::pin(async move {
            self.check(&doc.id, "portal document id is required")?;
            if doc.binding_version < 1 {
                return Err(CustomerError::Invalid(
                    "Document access version is missing. Refresh the document, then try again."
                        .into(),
                ));
            }
            self.check_doc_scope(doc)?;
            let suffix = format!(
                "/attachments/attachment-sets?targetType=customer_access_binding&targetId={}&purposeKey=customer_support_evidence&componentKind=action&expectedTargetVersion={}",
                escape(&doc.id),
                doc.binding_version
            );
            let stamp = self.capture_stamp();
            let reply = self.get_portal(&suffix)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            evidence_sets_of(&data)
        })
    }
    fn list_organizations<'a>(&'a self) -> Fut<'a, OrgList> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(CustomerError::Invalid("holding slug is required".into()));
            }
            let stamp = self.capture_stamp();
            let reply = self.get_unscoped("/field-service/work-roles/companies")?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let active_id = stamp
                .1
                .as_ref()
                .map(|context| context.company().to_owned());
            org_list_of(&data, active_id)
        })
    }

    fn active_organization(&self) -> Option<String> {
        self.held_context().map(|context| context.company().to_owned())
    }

    fn scope_stamp(&self) -> String {
        let (generation, held, user) = self.capture_stamp();
        let base = format!(
            "{}:{};{}|{}",
            self.slug.len(),
            self.slug,
            ContextIdentity::stamp_of(&held),
            generation
        );
        let headers = scoped_headers(&self.headers, held.as_ref(), user.as_deref());
        ContextIdentity::stamp_with_selector(&base, &headers)
    }

    fn legal_port(&self) -> Option<Arc<dyn LegalPortalPort>> {
        let port = HttpLegalPortalPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.base_headers(),
            Shared(self.transport.0.clone()),
        )
        .with_live(
            self.context.clone(),
            self.generation.clone(),
            self.context_user.clone(),
        );
        Some(Arc::new(port))
    }

    fn ticket_port(&self) -> Option<Arc<dyn TicketPort>> {
        let port = HttpTicketPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.base_headers(),
            Shared(self.transport.0.clone()),
        )
        .with_live(
            self.context.clone(),
            self.generation.clone(),
            self.context_user.clone(),
        );
        Some(Arc::new(port))
    }

    fn booking_port(&self) -> Option<Arc<dyn BookingPort>> {
        let origin = self.booking_origin()?;
        let base = if self.base.is_empty() {
            origin.clone()
        } else {
            self.base.clone()
        };
        let headers = self
            .base_headers()
            .into_iter()
            .filter(|(name, _)| {
                !name.eq_ignore_ascii_case("cookie") && !name.eq_ignore_ascii_case("authorization")
            })
            .collect();
        let port = HttpBookingPort::new(
            base,
            self.slug.clone(),
            origin,
            headers,
            Shared(self.transport.0.clone()),
        )
        .ok()?;
        Some(Arc::new(port))
    }

    fn form_port(&self) -> Option<Arc<dyn PublicFormPort>> {
        Some(Arc::new(HttpPublicFormPort::new(Shared(
            self.transport.0.clone(),
        ))))
    }

    fn portal_enroll_port(&self) -> Option<Arc<dyn PortalEnrollPort>> {
        let port = HttpPortalEnrollPort::new(
            self.base.clone(),
            self.base_headers(),
            Shared(self.transport.0.clone()),
        );
        Some(Arc::new(port))
    }

    fn attachment_port(&self) -> Option<Arc<dyn AttachmentPort>> {
        let mut port = HttpAttachmentPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.base_headers(),
            Shared(self.transport.0.clone()),
        )
        .with_live(
            self.context.clone(),
            self.generation.clone(),
            self.context_user.clone(),
        );
        if let Some(upload) = &self.upload_transport {
            port = port.with_upload_transport(upload.clone());
        }
        Some(Arc::new(port))
    }

    fn switch_organization<'a>(&'a self, org_id: &'a str, key: &'a str) -> Fut<'a, OrgSwitch> {
        Box::pin(async move {
            self.check(org_id, "organization id is required")?;
            if org_id.len() > 128 {
                return Err(CustomerError::Invalid(
                    "organization id is required".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = serde_json::json!({ "companyId": org_id }).to_string();
            let stamp = self.capture_stamp();
            if !self.org_ack_for(key, org_id) {
                let reply = self.post_command_unscoped(
                    "/field-service/work-roles/preferences",
                    key,
                    &body,
                )?;
                self.check_stamp(&stamp)?;
                let data = data_of(&reply.body)?;
                let saved = data
                    .get("company")
                    .and_then(|company| company.get("companyId"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if saved != org_id {
                    return Err(CustomerError::Unavailable(
                        "invalid organization switch".into(),
                    ));
                }
                self.record_org_ack(key, org_id, &stamp);
            }
            let reply = self.get_unscoped("/field-service/work-roles/context")?;
            let data = data_of(&reply.body)?;
            let context = work_context_of(&data, org_id)?;
            self.install_context_if_unchanged(context, &stamp)?;
            Ok(OrgSwitch {
                organization_id: org_id.to_owned(),
            })
        })
    }

    fn list_notes<'a>(&'a self, customer_id: &'a str) -> Fut<'a, NotesView> {
        Box::pin(async move {
            self.check(customer_id, "customer id is required")?;
            let stamp = self.capture_stamp();
            let suffix = format!("/customer-notes?customerId={}", escape(customer_id));
            let reply = self.get(&suffix)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            notes_view_of(&data, customer_id)
        })
    }

    fn list_notes_for_order<'a>(&'a self, order_id: &'a str) -> Fut<'a, NotesView> {
        HttpCustomerPort::list_notes_for_order(self, order_id)
    }

    fn create_note<'a>(
        &'a self,
        input: &'a NoteCreateInput,
        key: &'a str,
    ) -> Fut<'a, NoteResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = create_note_body(input)?;
            let stamp = self.capture_stamp();
            let reply = self.post_command("/customer-notes", key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let result = note_result_of(&data)?;
            if result.version != 1 {
                return Err(CustomerError::Unavailable(
                    "invalid contact note result".into(),
                ));
            }
            Ok(result)
        })
    }

    fn change_note<'a>(
        &'a self,
        input: &'a NoteChangeInput,
        key: &'a str,
    ) -> Fut<'a, NoteResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = change_note_body(input)?;
            let stamp = self.capture_stamp();
            let reply = self.post_command("/customer-notes", key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let result = note_result_of(&data)?;
            if result.id != input.id || result.version != input.expected_version + 1 {
                return Err(CustomerError::Unavailable(
                    "invalid contact note result".into(),
                ));
            }
            Ok(result)
        })
    }

    fn list_duplicates<'a>(&'a self) -> Fut<'a, DupWorkspace> {
        Box::pin(async move {
            let stamp = self.capture_stamp();
            let reply = self.get("/customer-duplicates")?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            dup_workspace_of(&data)
        })
    }

    fn get_duplicate<'a>(&'a self, review_id: &'a str) -> Fut<'a, Option<DupDetail>> {
        Box::pin(async move {
            self.check(review_id, "duplicate review id is required")?;
            let stamp = self.capture_stamp();
            let suffix = format!("/customer-duplicates?id={}", escape(review_id));
            let reply = self.get_opt(&suffix)?;
            self.check_stamp(&stamp)?;
            match reply {
                None => Ok(None),
                Some(reply) => {
                    let data = data_of(&reply.body)?;
                    Ok(Some(dup_detail_of(&data, review_id)?))
                }
            }
        })
    }

    fn request_duplicate<'a>(
        &'a self,
        input: &'a DupRequestInput,
        key: &'a str,
    ) -> Fut<'a, DupReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = dup_request_body(input)?;
            let stamp = self.capture_stamp();
            let reply = self.post_command("/customer-duplicates", key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let receipt = dup_receipt_of(&data)?;
            if receipt.status != "pending"
                || receipt.id != format!("customer-duplicate-{key}")
            {
                return Err(bad_receipt());
            }
            Ok(receipt)
        })
    }

    fn change_duplicate<'a>(
        &'a self,
        input: &'a DupChangeInput,
        key: &'a str,
    ) -> Fut<'a, DupReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = dup_change_body(input)?;
            let stamp = self.capture_stamp();
            let reply = self.post_command("/customer-duplicates", key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let receipt = dup_receipt_of(&data)?;
            let status_ok = dup_action_status(&input.action) == Some(receipt.status.as_str());
            let merge_ok = input.action != "merge"
                || (receipt.canonical_customer_id.is_some()
                    && receipt.merged_customer_id.is_some());
            if receipt.id != input.id
                || !status_ok
                || !merge_ok
                || receipt.version != input.expected_version + 1
            {
                return Err(bad_receipt());
            }
            Ok(receipt)
        })
    }

    fn list_identity<'a>(&'a self) -> Fut<'a, IdWorkspace> {
        Box::pin(async move {
            let stamp = self.capture_stamp();
            let reply = self.get("/customer-identity")?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            id_workspace_of(&data)
        })
    }

    fn get_identity<'a>(&'a self, change_id: &'a str) -> Fut<'a, Option<IdDetail>> {
        Box::pin(async move {
            self.check(change_id, "identity review id is required")?;
            let stamp = self.capture_stamp();
            let suffix = format!("/customer-identity?id={}", escape(change_id));
            let reply = self.get_opt(&suffix)?;
            self.check_stamp(&stamp)?;
            match reply {
                None => Ok(None),
                Some(reply) => {
                    let data = data_of(&reply.body)?;
                    Ok(Some(id_detail_of(&data, change_id)?))
                }
            }
        })
    }

    fn request_identity<'a>(
        &'a self,
        input: &'a IdRequestInput,
        key: &'a str,
    ) -> Fut<'a, IdReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = id_request_body(input)?;
            let stamp = self.capture_stamp();
            let reply = self.post_command("/customer-identity", key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let receipt = id_receipt_of(&data)?;
            if receipt.status != "pending"
                || receipt.version != 1
                || receipt.id != format!("customer-identity-{key}")
            {
                return Err(bad_receipt_id());
            }
            Ok(receipt)
        })
    }

    fn change_identity<'a>(
        &'a self,
        input: &'a IdChangeInput,
        key: &'a str,
    ) -> Fut<'a, IdReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = id_change_body(input)?;
            let stamp = self.capture_stamp();
            let reply = self.post_command("/customer-identity", key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let receipt = id_receipt_of(&data)?;
            let status_ok = id_action_status(&input.action) == Some(receipt.status.as_str());
            if receipt.id != input.id
                || !status_ok
                || receipt.version != input.expected_version + 1
            {
                return Err(bad_receipt_id());
            }
            Ok(receipt)
        })
    }

    fn list_access<'a>(&'a self) -> Fut<'a, AccessWorkspace> {
        Box::pin(async move {
            let stamp = self.capture_stamp();
            let reply = self.get("/customer-access")?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            access_workspace_of(&data)
        })
    }

    fn get_access<'a>(&'a self, binding_id: &'a str) -> Fut<'a, Option<AccessDetail>> {
        Box::pin(async move {
            self.check(binding_id, "access review id is required")?;
            let stamp = self.capture_stamp();
            let suffix = format!("/customer-access/{}/detail-history", escape(binding_id));
            let reply = self.get_opt(&suffix)?;
            self.check_stamp(&stamp)?;
            match reply {
                None => Ok(None),
                Some(reply) => {
                    let data = data_of(&reply.body)?;
                    Ok(Some(access_detail_of(&data, binding_id)?))
                }
            }
        })
    }

    fn request_access<'a>(
        &'a self,
        input: &'a AccessRequestInput,
        key: &'a str,
    ) -> Fut<'a, AccessReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = access_request_body(input)?;
            let stamp = self.capture_stamp();
            let reply = self.post_command("/customer-access", key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let receipt = access_receipt_of(&data)?;
            if receipt.status != "pending"
                || receipt.version != 1
                || receipt.id != format!("customer-access-{key}")
            {
                return Err(bad_access_receipt());
            }
            Ok(receipt)
        })
    }

    fn change_access<'a>(
        &'a self,
        input: &'a AccessChangeInput,
        key: &'a str,
    ) -> Fut<'a, AccessReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = access_change_body(input)?;
            let stamp = self.capture_stamp();
            let suffix = format!("/customer-access/{}", escape(&input.binding_id));
            let reply = self.post_command(&suffix, key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let receipt = access_receipt_of(&data)?;
            let status_ok = access_action_status(&input.action) == Some(receipt.status.as_str());
            if receipt.id != input.binding_id
                || !status_ok
                || receipt.version != input.expected_version + 1
            {
                return Err(bad_access_receipt());
            }
            Ok(receipt)
        })
    }

    fn issue_invitation<'a>(
        &'a self,
        input: &'a InviteInput,
        key: &'a str,
    ) -> Fut<'a, InvitationReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = invite_body(input)?;
            let stamp = self.capture_stamp();
            let suffix = format!("/customer-access/{}/invitations", escape(&input.binding_id));
            let reply = self.post_command(&suffix, key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let receipt = invitation_receipt_of(&data)?;
            if receipt.id != input.binding_id
                || receipt.binding_id != input.binding_id
                || receipt.state != "queued"
                || receipt.version != input.expected_version
            {
                return Err(bad_access_receipt());
            }
            Ok(receipt)
        })
    }

    fn list_quick_access<'a>(&'a self) -> Fut<'a, QuickAccess> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(CustomerError::Invalid("holding slug is required".into()));
            }
            let stamp = self.capture_stamp();
            let reply = self.get_portal("/quick-access")?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            quick_access_of(&data)
        })
    }

    fn save_quick_access<'a>(
        &'a self,
        pins: &'a [String],
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, QuickAccess> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(CustomerError::Invalid("holding slug is required".into()));
            }
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = save_body(pins, expected_version)?;
            if self.booking_origin().is_none() && !self.base.is_empty() {
                return Err(CustomerError::Invalid(
                    "Quick access needs the application origin. Reload the page, then try again."
                        .into(),
                ));
            }
            let stamp = self.capture_stamp();
            let reply = self.post_portal_command("/quick-access", key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            let saved = quick_access_of(&data)?;
            if saved.pinned_ids.as_slice() != pins || saved.version <= expected_version {
                return Err(bad_quick());
            }
            Ok(saved)
        })
    }

    fn list_support_threads<'a>(&'a self, doc: &'a Doc) -> Fut<'a, Vec<SupportThread>> {
        Box::pin(async move {
            self.check(&doc.id, "portal document id is required")?;
            self.check_doc_scope(doc)?;
            let stamp = self.capture_stamp();
            let suffix = format!("/customer-access/support/threads/{}", escape(&doc.id));
            let reply = self.get_portals(&suffix)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            threads_of(&data)
        })
    }

    fn acknowledge_support_thread<'a>(
        &'a self,
        input: &'a ThreadAckInput,
        key: &'a str,
    ) -> Fut<'a, ThreadAckOutcome> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = ack_thread_body(input)?;
            let stamp = self.capture_stamp();
            let suffix = format!(
                "/customer-access/support/{}/acknowledge",
                escape(&input.request_id)
            );
            let reply = self.post_portals_command(&suffix, key, &body)?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            thread_ack_of(&data, input)
        })
    }

    fn list_activity<'a>(&'a self, query: &'a ActivityQuery) -> Fut<'a, ActivityPage> {
        Box::pin(async move {
            if let Some(message) = activity_error(query) {
                return Err(CustomerError::Invalid(message));
            }
            let stamp = self.capture_stamp();
            let reply = self.get(&activity_suffix(query))?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            activity_page_of(&data, query.limit)
        })
    }

    fn activity_metric<'a>(
        &'a self,
        query: &'a ActivityMetricQuery,
    ) -> Fut<'a, ActivityMetric> {
        Box::pin(async move {
            if let Some(message) = metric_error(query) {
                return Err(CustomerError::Invalid(message));
            }
            let stamp = self.capture_stamp();
            let reply = self.get(&metric_suffix(query))?;
            self.check_stamp(&stamp)?;
            let data = data_of(&reply.body)?;
            activity_metric_of(&data, &query.breakdown)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Stub;

    impl Transport for Stub {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    #[derive(Clone, Default)]
    struct Rec {
        calls: Arc<Mutex<Vec<Vec<(String, String)>>>>,
    }

    impl Transport for Rec {
        fn get(
            &self,
            _url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push(headers.to_vec());
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":[]}".to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    fn futures_block<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll};
        let waker = std::task::Waker::noop().clone();
        let mut context = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn ctx(branch: Option<&str>, department: Option<&str>) -> Context {
        Context::new(
            "co1",
            "asg1",
            7,
            3,
            branch.map(str::to_owned),
            department.map(str::to_owned),
        )
        .expect("context")
    }

    fn port() -> HttpCustomerPort<Stub> {
        HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Stub)
    }

    #[test]
    fn with_context_keeps_shared_arcs() {
        let port = port();
        let context = port.context.clone();
        let generation = port.generation.clone();
        let port = port.with_context(ctx(Some("bkk"), None));
        assert!(Arc::ptr_eq(&context, &port.context));
        assert!(Arc::ptr_eq(&generation, &port.generation));
        assert_eq!(port.active_organization().as_deref(), Some("co1"));
    }

    #[test]
    fn legal_port_shares_live_context_stamps() {
        let rec = Rec::default();
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx(None, None));
        let legal = port.legal_port().expect("legal port");
        futures_block(legal.list_shares()).unwrap();
        {
            let calls = rec.calls.lock().unwrap();
            assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co1"));
            assert_eq!(header(&calls[0], "x-erpx-context-assignment"), Some("asg1"));
            assert_eq!(header(&calls[0], "x-erpx-context-revision"), Some("7"));
            assert_eq!(
                header(&calls[0], "x-erpx-context-assignment-version"),
                Some("3")
            );
        }
        port.install_context(Context::new("co2", "asg2", 8, 4, None, None).expect("context"));
        futures_block(legal.list_shares()).unwrap();
        let calls = rec.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(header(&calls[1], "x-erpx-context-company"), Some("co2"));
        assert_eq!(header(&calls[1], "x-erpx-context-assignment"), Some("asg2"));
        assert_eq!(header(&calls[1], "x-erpx-context-revision"), Some("8"));
        assert_eq!(
            header(&calls[1], "x-erpx-context-assignment-version"),
            Some("4")
        );
    }

    #[derive(Clone, Default)]
    struct StampRec {
        calls: Arc<Mutex<Vec<Vec<(String, String)>>>>,
    }

    impl Transport for StampRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push(headers.to_vec());
            let body = if url.contains("/customers") {
                "{\"data\":{\"items\":[],\"hasMore\":false,\"nextCursor\":null}}"
            } else {
                "{\"data\":[]}"
            };
            Ok(TransportResponse {
                status: 200,
                body: body.to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    #[test]
    fn http_context_user_stamp_reaches_customers_and_legal_once() {
        let rec = StampRec::default();
        let port = HttpCustomerPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(ctx(None, None))
        .with_context_user("u-1");
        futures_block(port.list_customers(None)).expect("customer list");
        {
            let calls = rec.calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(
                calls[0]
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                    .count(),
                1
            );
            assert_eq!(header(&calls[0], "x-erpx-context-user"), Some("u-1"));
            assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co1"));
        }
        let legal = port.legal_port().expect("legal port");
        futures_block(legal.list_shares()).expect("legal shares");
        {
            let calls = rec.calls.lock().unwrap();
            assert_eq!(calls.len(), 2);
            assert_eq!(
                calls[1]
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                    .count(),
                1
            );
            assert_eq!(header(&calls[1], "x-erpx-context-user"), Some("u-1"));
            assert_eq!(header(&calls[1], "x-erpx-context-company"), Some("co1"));
        }
        let rec = StampRec::default();
        let port = HttpCustomerPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "stale-branch".to_owned(),
                ),
                (
                    "x-erpx-workspace-department".to_owned(),
                    "stale-dept".to_owned(),
                ),
                ("authorization".to_owned(), "Bearer kept".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(ctx(None, None))
        .with_context_user("");
        futures_block(port.list_customers(None)).expect("customer list stale stripped");
        let calls = rec.calls.lock().unwrap();
        assert_eq!(header(&calls[0], "x-erpx-context-user"), None);
        assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&calls[0], "x-erpx-workspace-branch"), None);
        assert_eq!(header(&calls[0], "x-erpx-workspace-department"), None);
        assert_eq!(header(&calls[0], "authorization"), Some("Bearer kept"));
        drop(calls);
        let stale = vec![
            ("X-ERPX-Context-User".to_owned(), "stale-1".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-2".to_owned()),
        ];
        let denied = scoped_headers(&stale, None, None);
        assert_eq!(header(&denied, "x-erpx-context-user"), None);
        let explicit = scoped_headers(&stale, None, Some("u-1"));
        assert_eq!(
            explicit
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            1
        );
        assert_eq!(header(&explicit, "x-erpx-context-user"), Some("u-1"));
        assert!(
            CTX_HEADERS
                .iter()
                .any(|name| name.eq_ignore_ascii_case("x-erpx-context-user"))
        );
    }

    #[derive(Clone, Default)]
    struct WireRec {
        gets: Arc<Mutex<Vec<Vec<(String, String)>>>>,
        posts: Arc<Mutex<Vec<Vec<(String, String)>>>>,
    }

    impl Transport for WireRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.gets.lock().unwrap().push(headers.to_vec());
            let body = if url.contains("/customers") {
                "{\"data\":{\"items\":[],\"hasMore\":false,\"nextCursor\":null}}"
            } else {
                "{\"data\":[]}"
            };
            Ok(TransportResponse {
                status: 200,
                body: body.to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.posts.lock().unwrap().push(headers.to_vec());
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    #[test]
    fn stale_record_header_never_reaches_wire_on_get_or_post() {
        let rec = WireRec::default();
        let port = HttpCustomerPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("X-ERPX-Context-Record".to_owned(), "stale-1".to_owned()),
                ("x-erpx-context-record".to_owned(), "stale-2".to_owned()),
                ("authorization".to_owned(), "Bearer kept".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(ctx(None, None))
        .with_context_user("u-1");
        futures_block(port.list_customers(None)).expect("scoped get");
        port.get_unscoped("/customers").expect("unscoped get");
        port.post_command("/customers", "key-1", "{}")
            .expect("scoped post");
        port.post_command_unscoped("/customers", "key-2", "{}")
            .expect("unscoped post");
        port.post_portal_command("/support", "key-3", "{}")
            .expect("portal post");
        let gets = rec.gets.lock().unwrap();
        let posts = rec.posts.lock().unwrap();
        assert_eq!(gets.len(), 2);
        assert_eq!(posts.len(), 3);
        for sent in gets.iter().chain(posts.iter()) {
            assert_eq!(
                sent.iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-record"))
                    .count(),
                0
            );
            assert_eq!(header(sent, "authorization"), Some("Bearer kept"));
        }
        assert_eq!(header(&gets[0], "x-erpx-context-company"), Some("co1"));
        assert_eq!(
            gets[0]
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            1
        );
        assert_eq!(header(&gets[0], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(header(&gets[1], "x-erpx-context-company"), None);
        assert_eq!(header(&gets[1], "x-erpx-context-user"), None);
        assert_eq!(header(&posts[0], "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&posts[0], "idempotency-key"), Some("key-1"));
        assert_eq!(header(&posts[1], "x-erpx-context-company"), None);
        assert_eq!(header(&posts[1], "x-erpx-context-user"), None);
        assert_eq!(header(&posts[2], "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&posts[2], "idempotency-key"), Some("key-3"));
        drop(gets);
        drop(posts);
        let mut fresh = port.stamp_headers(true).1;
        fresh.push(("x-erpx-context-record".to_owned(), "fresh".to_owned()));
        assert_eq!(
            fresh
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-record"))
                .count(),
            1
        );
        assert_eq!(header(&fresh, "x-erpx-context-record"), Some("fresh"));
    }

    struct Flaky {
        posts: Arc<Mutex<Vec<(String, String, String)>>>,
        calls: Arc<Mutex<u32>>,
    }

    impl Transport for Flaky {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let mut calls = self.calls.lock().unwrap();
            *calls += 1;
            let first = *calls == 1;
            drop(calls);
            self.posts.lock().unwrap().push((
                url.to_owned(),
                header(headers, "idempotency-key")
                    .unwrap_or_default()
                    .to_owned(),
                body.to_owned(),
            ));
            if first {
                Err("connection refused".to_owned())
            } else {
                Ok(TransportResponse {
                    status: 200,
                    body: "{}".to_owned(),
                })
            }
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    #[test]
    fn same_key_retry_replays_identical_payload_only() {
        let flaky = Flaky {
            posts: Arc::new(Mutex::new(Vec::new())),
            calls: Arc::new(Mutex::new(0)),
        };
        let posts = flaky.posts.clone();
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), flaky);
        let clash = || {
            CustomerError::Conflict("idempotency key reused with a different request".to_owned())
        };
        assert_eq!(
            port.post_command("/customer-notes", "retry-key-0001", "{\"a\":1}")
                .err(),
            Some(CustomerError::Unavailable("connection refused".to_owned()))
        );
        assert!(port
            .post_command("/customer-notes", "retry-key-0001", "{\"a\":1}")
            .is_ok());
        assert_eq!(
            port.post_command("/customer-notes", "retry-key-0001", "{\"a\":2}")
                .err(),
            Some(clash())
        );
        assert_eq!(
            port.post_command("/elsewhere", "retry-key-0001", "{\"a\":1}")
                .err(),
            Some(clash())
        );
        assert!(port
            .post_command("/customer-notes", "retry-key-0002", "{\"a\":2}")
            .is_ok());
        let seen = posts.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0], seen[1]);
        assert_eq!(
            seen[0].0,
            "http://127.0.0.1:4100/api/v1/holdings/acme/customer-notes"
        );
        assert_eq!(seen[0].1, "retry-key-0001");
        assert_eq!(seen[0].2, "{\"a\":1}");
        assert_eq!(seen[2].1, "retry-key-0002");
        assert_eq!(seen[2].2, "{\"a\":2}");
    }

    #[test]
    fn stamp_tracks_branch_and_department() {
        let port = port().with_context(ctx(Some("bkk"), None));
        let first = port.scope_stamp();
        port.install_context(ctx(Some("cnx"), None));
        let second = port.scope_stamp();
        assert_ne!(first, second);
        port.install_context(ctx(Some("cnx"), Some("support")));
        let third = port.scope_stamp();
        assert_ne!(second, third);
    }

    #[test]
    fn plain_requested_company_changes_scope_stamp() {
        fn plain(selector: Option<&str>) -> HttpCustomerPort<Stub> {
            let mut headers =
                vec![("authorization".to_owned(), "Bearer secret-token".to_owned())];
            if let Some(value) = selector {
                headers.push(("x-erpx-requested-company".to_owned(), value.to_owned()));
            }
            HttpCustomerPort::new("http://127.0.0.1:4100", "acme", headers, Stub)
        }
        let missing = plain(None).scope_stamp();
        let first = plain(Some("co-a")).scope_stamp();
        let second = plain(Some("co-b")).scope_stamp();
        assert_eq!(missing, "9:4:acme;|0|0|");
        assert_eq!(first, "9:4:acme;|0|1|4:co-a;");
        assert_ne!(missing, first);
        assert_ne!(first, second);
        assert_ne!(missing, plain(Some("")).scope_stamp());
        assert!(!first.contains("secret-token"));
        fn multi(values: &[&str]) -> HttpCustomerPort<Stub> {
            let headers = values
                .iter()
                .map(|value| ("x-erpx-requested-company".to_owned(), (*value).to_owned()))
                .collect();
            HttpCustomerPort::new("http://127.0.0.1:4100", "acme", headers, Stub)
        }
        assert_ne!(multi(&["a", "b"]).scope_stamp(), multi(&["a;1:b"]).scope_stamp());
        assert_ne!(
            multi(&["ab", "c"]).scope_stamp(),
            multi(&["a", "bc"]).scope_stamp()
        );
        assert_ne!(
            multi(&["a|1:b;"]).scope_stamp(),
            multi(&["a"]).scope_stamp()
        );
        assert_ne!(
            multi(&["a", "b"]).scope_stamp(),
            multi(&["b", "a"]).scope_stamp()
        );
        let slug_mimic = HttpCustomerPort::new(
            "http://127.0.0.1:4100",
            "x|1|1:a;",
            Vec::new(),
            Stub,
        )
        .scope_stamp();
        let selector_a = HttpCustomerPort::new(
            "http://127.0.0.1:4100",
            "x",
            vec![("x-erpx-requested-company".to_owned(), "a".to_owned())],
            Stub,
        )
        .scope_stamp();
        assert_ne!(slug_mimic, selector_a);
        let with_ctx = |selector: Option<&str>| plain(selector).with_context(ctx(None, None));
        assert!(with_ctx(None).scope_stamp().ends_with("|0|"));
        assert_ne!(
            with_ctx(None).scope_stamp(),
            with_ctx(Some("co-a")).scope_stamp()
        );
        assert_ne!(
            with_ctx(Some("co-a")).scope_stamp(),
            with_ctx(Some("co-b")).scope_stamp()
        );
    }

    #[test]
    fn user_change_same_context_changes_scope_stamp() {
        let port = port()
            .with_context(ctx(Some("bkk"), Some("support")))
            .with_context_user("usr-alpha-9f27");
        let first = port.scope_stamp();
        let port = port.with_context_user("usr-beta-3c81");
        let second = port.scope_stamp();
        assert_ne!(first, second);
        assert!(!first.contains("usr-alpha-9f27"));
        assert!(!second.contains("usr-beta-3c81"));
        let port = port.with_context_user("usr-beta-3c81");
        assert_eq!(second, port.scope_stamp());
    }

    #[test]
    fn with_context_user_rejected_replacement_clears_prior_actor() {
        let long = "x".repeat(257);
        for invalid in ["", "bad\u{1}user", long.as_str()] {
            let rec = StampRec::default();
            let port = HttpCustomerPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![
                    ("authorization".to_owned(), "Bearer kept".to_owned()),
                    ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ],
                rec.clone(),
            )
            .with_context(ctx(None, None))
            .with_context_user("u-current");
            let before = port.scope_stamp();
            let port = port.with_context_user(invalid);
            assert_ne!(before, port.scope_stamp());
            futures_block(port.list_customers(None)).expect("cleared actor list");
            let calls = rec.calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(
                calls[0]
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                    .count(),
                0
            );
            assert_eq!(header(&calls[0], "authorization"), Some("Bearer kept"));
            assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co1"));
            drop(calls);
            let cleared = port.scope_stamp();
            let port = port.with_context_user(invalid);
            assert_eq!(cleared, port.scope_stamp());
            let port = port.with_context_user("u-next");
            let headers = port.stamp_headers(true).1;
            assert_eq!(header(&headers, "x-erpx-context-user"), Some("u-next"));
            let port = port.with_context(ctx(Some("bkk"), None));
            let headers = port.stamp_headers(true).1;
            assert_eq!(header(&headers, "x-erpx-context-user"), Some("u-next"));
            assert_eq!(header(&headers, "x-erpx-workspace-branch"), Some("bkk"));
        }
    }

    struct UserSwap {
        context_user: Arc<Mutex<Option<String>>>,
        swapped: Option<String>,
        swap: bool,
    }

    impl UserSwap {
        fn trip(&self) {
            if self.swap {
                *self.context_user.lock().unwrap() = self.swapped.clone();
            }
        }
    }

    impl Transport for UserSwap {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.trip();
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"items\":[{\"id\":\"c1\",\"name\":\"Ada\",\"code\":\"A1\"}],\"hasMore\":false,\"nextCursor\":null}}".to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.trip();
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.trip();
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    fn user_swap_port(swapped: Option<String>, swap: bool) -> HttpCustomerPort<UserSwap> {
        let shared = Arc::new(Mutex::new(Some("usr-old-7d2e".to_owned())));
        let stub = UserSwap {
            context_user: shared.clone(),
            swapped,
            swap,
        };
        let mut port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), stub)
            .with_context(ctx(None, None));
        port.context_user = shared;
        port
    }

    #[test]
    fn user_swap_mid_flight_discards_without_leaking_ids() {
        let port = user_swap_port(Some("usr-new-51ab".to_owned()), false);
        futures_block(port.list_customers(None)).expect("same user list");
        let port = user_swap_port(Some("usr-new-51ab".to_owned()), true);
        let error = futures_block(port.list_customers(None)).expect_err("stale user list");
        assert_eq!(error, stale_org_error());
        let text = error.to_string();
        assert!(!text.contains("usr-old-7d2e"));
        assert!(!text.contains("usr-new-51ab"));
        let port = user_swap_port(None, true);
        let error = futures_block(port.list_customers(None)).expect_err("revoked user list");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("usr-old-7d2e"));
    }

    struct Swap {
        context: Arc<Mutex<Option<Context>>>,
        swapped: Context,
        swap: bool,
        get_body: String,
        post_body: String,
    }

    impl Swap {
        fn trip(&self) {
            if self.swap {
                *self.context.lock().unwrap() = Some(self.swapped.clone());
            }
        }
    }

    impl Transport for Swap {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.trip();
            Ok(TransportResponse {
                status: 200,
                body: self.get_body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.trip();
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
            self.trip();
            Ok(TransportResponse {
                status: 200,
                body: self.post_body.clone(),
            })
        }
    }

    fn swap_port(get_body: &str, post_body: &str, swap: bool) -> HttpCustomerPort<Swap> {
        let shared = Arc::new(Mutex::new(Some(ctx(None, None))));
        let stub = Swap {
            context: shared.clone(),
            swapped: Context::new("co3", "asg3", 11, 5, None, None).expect("context"),
            swap,
            get_body: get_body.to_owned(),
            post_body: post_body.to_owned(),
        };
        let mut port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), stub);
        port.context = shared;
        port
    }

    #[test]
    fn context_swap_mid_flight_discards_workspace_and_detail() {
        let port = swap_port(
            "{\"data\":{\"items\":[{\"id\":\"c1\",\"name\":\"Ada\",\"code\":\"A1\"}],\"hasMore\":false,\"nextCursor\":null}}",
            "{}",
            true,
        );
        assert_eq!(
            futures_block(port.list_customers(None)),
            Err(stale_org_error())
        );
        let port = swap_port(
            "{\"data\":{\"customer\":{\"id\":\"c1\",\"name\":\"Ada\",\"code\":\"A1\"},\"items\":[],\"hasMore\":false,\"nextCursor\":null,\"coverage\":[],\"limitations\":\"\"}}",
            "{}",
            true,
        );
        assert_eq!(
            futures_block(port.get_customer_page("c1", None)),
            Err(stale_org_error())
        );
    }

    #[test]
    fn context_swap_mid_flight_discards_detail_getters() {
        let port = swap_port("{\"data\":{}}", "{}", true);
        assert_eq!(
            futures_block(port.get_duplicate("dup-1")),
            Err(stale_org_error())
        );
        let port = swap_port("{\"data\":{}}", "{}", true);
        assert_eq!(
            futures_block(port.get_identity("chg-1")),
            Err(stale_org_error())
        );
        let port = swap_port("{\"data\":{}}", "{}", true);
        assert_eq!(
            futures_block(port.get_access("bind-1")),
            Err(stale_org_error())
        );
    }

    fn swap_port_with(initial: Context, swapped: Context, swap: bool) -> HttpCustomerPort<Swap> {
        let shared = Arc::new(Mutex::new(Some(initial)));
        let stub = Swap {
            context: shared.clone(),
            swapped,
            swap,
            get_body: "{\"data\":{\"items\":[{\"id\":\"c1\",\"name\":\"Ada\",\"code\":\"A1\"}],\"hasMore\":false,\"nextCursor\":null}}".to_owned(),
            post_body: "{}".to_owned(),
        };
        let mut port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), stub);
        port.context = shared;
        port
    }

    #[test]
    fn branch_or_role_swap_mid_flight_discards_read() {
        let held = ctx(Some("bkk"), None);
        for swapped in [
            ctx(Some("cnx"), None),
            ctx(Some("bkk"), Some("support")),
            Context::new("co1", "asg9", 7, 3, Some("bkk".to_owned()), None).expect("context"),
            Context::new("co1", "asg1", 8, 3, Some("bkk".to_owned()), None).expect("context"),
        ] {
            let port = swap_port_with(held.clone(), swapped, true);
            assert_eq!(
                futures_block(port.list_customers(None)),
                Err(stale_org_error())
            );
        }
        let port = swap_port_with(held.clone(), held, false);
        let page = futures_block(port.list_customers(None)).expect("same scope customers");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "c1");
    }

    fn enc(bytes: &[u8]) -> String {
        const A: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = ((chunk[0] as u32) << 16)
                | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8)
                | chunk.get(2).copied().unwrap_or(0) as u32;
            out.push(A[((n >> 18) & 63) as usize] as char);
            out.push(A[((n >> 12) & 63) as usize] as char);
            if chunk.len() > 1 {
                out.push(A[((n >> 6) & 63) as usize] as char);
            }
            if chunk.len() > 2 {
                out.push(A[(n & 63) as usize] as char);
            }
        }
        out
    }

    #[test]
    fn timeline_cursor_must_match_scope_and_last_item() {
        let bad = || CustomerError::Unavailable("invalid customer timeline".into());
        let item = "{\"id\":\"order:source-1\",\"source_id\":\"source-1\",\"source_type\":\"order\",\"title\":\"Ordered\",\"status\":\"open\",\"version\":1,\"at\":5,\"href\":\"/commerce/orders/source-1\"}";
        let page = |cursor: &str, items: &str| {
            serde_json::from_str(&format!(
                "{{\"customer\":{{\"id\":\"c1\",\"name\":\"Ada\",\"code\":\"A1\"}},\"items\":{items},\"hasMore\":true,\"nextCursor\":\"{cursor}\",\"coverage\":[],\"limitations\":\"\"}}"
            ))
            .expect("page")
        };
        let wire = |value: serde_json::Value| enc(value.to_string().as_bytes());
        let scope1 = "[\"co1\",null,null,\"c1\"]";
        let good = wire(serde_json::json!({"scope": scope1, "at": 5, "id": "order:source-1"}));
        let one = format!("[{item}]");
        let parsed = timeline_detail_of(&page(&good, &one), "c1").expect("valid cursor");
        assert!(parsed.has_more);
        assert_eq!(parsed.next_cursor.as_deref(), Some(good.as_str()));
        for cursor in [
            "not!base64".to_owned(),
            format!("{good}="),
            wire(serde_json::json!({"scope": "[\"co1\",null,null,\"c2\"]", "at": 5, "id": "order:source-1"})),
            wire(serde_json::json!({"scope": scope1, "at": 6, "id": "order:source-1"})),
            wire(serde_json::json!({"scope": scope1, "at": 5, "id": "order:other"})),
            wire(serde_json::json!({"scope": scope1, "at": 5, "id": "order:source-1", "x": 1})),
            wire(serde_json::json!({"scope": scope1, "at": -1, "id": "order:source-1"})),
        ] {
            assert_eq!(timeline_detail_of(&page(&cursor, &one), "c1"), Err(bad()));
        }
        assert_eq!(timeline_detail_of(&page(&good, "[]"), "c1"), Err(bad()));
    }

    fn profile_item(id: &str, source_type: &str, status: &str, href: &str) -> TimelineItem {
        TimelineItem {
            id: id.to_owned(),
            source_id: id.split(':').nth(1).unwrap_or(id).to_owned(),
            source_type: source_type.to_owned(),
            title: id.to_owned(),
            status: status.to_owned(),
            version: 1,
            at: 5,
            href: href.to_owned(),
        }
    }

    fn profile_detail(items: Vec<TimelineItem>, coverage: Vec<&str>, has_more: bool) -> TimelineDetail {
        TimelineDetail {
            customer: Customer {
                id: "c1".to_owned(),
                name: "Ada".to_owned(),
                code: "A1".to_owned(),
            },
            items,
            has_more,
            coverage: coverage.into_iter().map(str::to_owned).collect(),
            limitations: String::new(),
            next_cursor: None,
        }
    }

    #[test]
    fn customer_profile_derives_working_sections_from_detail_only() {
        let detail = profile_detail(
            vec![
                profile_item("followup:f1", "followup", "Call back", "/customer-followups/f1"),
                profile_item("order:o1", "order", "confirmed", "/commerce/orders/o1"),
                profile_item("order:o2", "order", "fulfilled", "/commerce/orders/o2"),
                profile_item("crm:l1", "crm", "discovery", "/crm/l1"),
                profile_item("support:t1", "support", "open", "/support/t1"),
            ],
            vec!["Support case history"],
            false,
        );
        let profile = customer_profile_of(&detail);
        assert_eq!(profile.followups.len(), 1);
        assert_eq!(profile.followups[0].href, "/customer-followups/f1");
        assert_eq!(profile.open_orders.len(), 1);
        assert_eq!(profile.open_orders[0].source_id, "o1");
        assert_eq!(profile.open_orders[0].href, "/commerce/orders/o1");
        assert!(!profile.support_restricted);
        assert!(profile.complete);
    }

    #[test]
    fn customer_profile_marks_support_restricted_and_partial() {
        let detail = profile_detail(
            vec![profile_item("order:o1", "order", "draft", "/commerce/orders/o1")],
            vec![],
            true,
        );
        let profile = customer_profile_of(&detail);
        assert!(profile.support_restricted);
        assert!(!profile.complete);
        assert_eq!(profile.open_orders.len(), 1);
        assert_eq!(profile.followups.len(), 0);
    }

    fn summary_data() -> Value {
        serde_json::json!({
            "customer": {"id": "c1", "name": "Ada", "code": "A1"},
            "nextFollowup": {"id": "f1", "dueDate": "2026-01-05", "action": "Call", "orderId": "o1"},
            "openOrders": 2,
            "openOpportunities": null,
            "openSupport": 1
        })
    }

    #[test]
    fn sales_summary_preserves_null_restricted_counts() {
        let summary = sales_summary_of(&summary_data(), "c1").expect("summary");
        assert_eq!(summary.customer.id, "c1");
        assert_eq!(summary.open_orders, 2);
        assert_eq!(summary.open_opportunities, None);
        assert_eq!(summary.open_support, Some(1));
        let followup = summary.next_followup.expect("followup");
        assert_eq!(followup.due_date, "2026-01-05");
        assert_eq!(followup.order_id, "o1");
    }

    #[test]
    fn sales_summary_rejects_missing_or_invalid_server_fields() {
        let bad = || CustomerError::Unavailable("invalid customer sales summary".into());
        let mut missing = summary_data();
        missing.as_object_mut().expect("object").remove("openSupport");
        assert_eq!(sales_summary_of(&missing, "c1"), Err(bad()));
        let mut negative = summary_data();
        negative["openOrders"] = serde_json::json!(-1);
        assert_eq!(sales_summary_of(&negative, "c1"), Err(bad()));
        let mut wrong = summary_data();
        wrong["customer"]["id"] = serde_json::json!("c2");
        assert_eq!(sales_summary_of(&wrong, "c1"), Err(bad()));
    }

    #[test]
    fn http_sales_summary_reads_server_summary() {
        let body = format!("{{\"data\":{}}}", summary_data());
        let port = reply_swap_port(false, 200, &body, None);
        let summary = futures_block(port.sales_summary("c1")).expect("summary");
        assert_eq!(summary.open_orders, 2);
        assert_eq!(summary.open_opportunities, None);
        assert_eq!(summary.open_support, Some(1));
    }

    #[test]
    fn sales_summary_accepts_canonical_space_unicode_and_percent_ids() {
        for id in ["c 1", "ลูกค้า ๑", "c%1", "100% ค้า", "a%20b"] {
            let mut data = summary_data();
            data["customer"]["id"] = serde_json::json!(id);
            data["nextFollowup"]["id"] = serde_json::json!("f ๑%1");
            data["nextFollowup"]["orderId"] = serde_json::json!("o ๑%1");
            let summary = sales_summary_of(&data, id).expect("summary");
            assert_eq!(summary.customer.id, id);
            let followup = summary.next_followup.expect("followup");
            assert_eq!(followup.id, "f ๑%1");
            assert_eq!(followup.order_id, "o ๑%1");
        }
    }

    #[test]
    fn sales_summary_rejects_encoded_form_of_canonical_id() {
        let bad = || CustomerError::Unavailable("invalid customer sales summary".into());
        let mut spaced = summary_data();
        spaced["customer"]["id"] = serde_json::json!("a b");
        assert_eq!(sales_summary_of(&spaced, "a%20b"), Err(bad()));
        let mut encoded = summary_data();
        encoded["customer"]["id"] = serde_json::json!("a%20b");
        assert_eq!(sales_summary_of(&encoded, "a b"), Err(bad()));
    }

    struct UrlRec {
        url: Arc<Mutex<Option<String>>>,
        body: String,
    }

    impl Transport for UrlRec {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            *self.url.lock().unwrap() = Some(url.to_owned());
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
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
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
        }
    }

    #[test]
    fn http_sales_summary_escapes_canonical_id_without_decoding() {
        let id = "ลูกค้า ๑ %20";
        let mut data = summary_data();
        data["customer"]["id"] = serde_json::json!(id);
        let seen = Arc::new(Mutex::new(None));
        let stub = UrlRec {
            url: seen.clone(),
            body: format!("{{\"data\":{data}}}"),
        };
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), stub);
        let summary = futures_block(port.sales_summary(id)).expect("summary");
        assert_eq!(summary.customer.id, id);
        let url = seen.lock().unwrap().clone().expect("url");
        assert!(url.ends_with("/sales-summary"), "{url}");
        assert!(!url.contains(' '), "{url}");
        assert!(!url.contains("ลูกค้า"), "{url}");
        assert!(url.contains("%20"), "{url}");
        assert!(url.contains("%25"), "{url}");
    }

    struct Denied;

    impl Transport for Denied {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 403,
                body: "{}".to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 403,
                body: "{}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 403,
                body: "{}".to_owned(),
            })
        }
    }

    #[test]
    fn denied_detail_response_is_not_accepted() {
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Denied);
        assert_eq!(
            futures_block(port.get_duplicate("dup-1")),
            Err(CustomerError::Unauthorized)
        );
        assert_eq!(
            futures_block(port.get_identity("chg-1")),
            Err(CustomerError::Unauthorized)
        );
        assert_eq!(
            futures_block(port.get_access("bind-1")),
            Err(CustomerError::Unauthorized)
        );
    }

    #[test]
    fn context_swap_mid_flight_blocks_stale_switch_install() {
        let get_body = "{\"data\":{\"valid\":true,\"companyId\":\"co2\",\"selection\":{\"assignmentId\":\"asg2\",\"revision\":9,\"assignmentVersion\":4},\"options\":[{\"id\":\"asg2\",\"companyId\":\"co2\",\"version\":4}]}}";
        let post_body = "{\"data\":{\"company\":{\"companyId\":\"co2\"}}}";
        let port = swap_port(get_body, post_body, true);
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Err(stale_org_error())
        );
        assert_eq!(port.active_organization().as_deref(), Some("co3"));
        let port = swap_port(get_body, post_body, false);
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Ok(OrgSwitch {
                organization_id: "co2".to_owned(),
            })
        );
        assert_eq!(port.active_organization().as_deref(), Some("co2"));
    }

    #[test]
    fn switch_rejects_mismatched_receipt_and_ignores_top_level_workspace() {
        let post_body = "{\"data\":{\"company\":{\"companyId\":\"co2\"}}}";
        let bad = CustomerError::Unavailable("invalid organization switch".to_owned());
        let port = swap_port(
            "{\"data\":{\"valid\":true,\"companyId\":\"co2\",\"selection\":{\"assignmentId\":\"asg2\",\"revision\":9,\"assignmentVersion\":4},\"options\":[{\"id\":\"asg2\",\"companyId\":\"co2\",\"version\":9}]}}",
            post_body,
            false,
        );
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Err(bad.clone())
        );
        assert_eq!(port.active_organization().as_deref(), Some("co1"));
        let port = swap_port(
            "{\"data\":{\"valid\":true,\"companyId\":\"co2\",\"selection\":{\"assignmentId\":\"asg2\",\"revision\":9,\"assignmentVersion\":4},\"options\":[{\"id\":\"asg2\",\"companyId\":\"co2\"}]}}",
            post_body,
            false,
        );
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Err(bad.clone())
        );
        assert_eq!(port.active_organization().as_deref(), Some("co1"));
        let port = swap_port(
            "{\"data\":{\"valid\":true,\"companyId\":\"co2\",\"selection\":{\"assignmentId\":\"asg2\",\"revision\":9,\"assignmentVersion\":4},\"options\":[{\"id\":\"asg2\",\"version\":4}]}}",
            post_body,
            false,
        );
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Err(bad)
        );
        assert_eq!(port.active_organization().as_deref(), Some("co1"));
        let port = swap_port(
            "{\"data\":{\"valid\":true,\"companyId\":\"co2\",\"branchSlug\":\"bkk\",\"departmentSlug\":\"ops\",\"selection\":{\"assignmentId\":\"asg2\",\"revision\":9,\"assignmentVersion\":4},\"options\":[{\"id\":\"asg2\",\"companyId\":\"co2\",\"version\":4}]}}",
            post_body,
            false,
        );
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Ok(OrgSwitch {
                organization_id: "co2".to_owned(),
            })
        );
        let held = port.held_context().expect("installed context");
        assert_eq!(held.branch(), None);
        assert_eq!(held.department(), None);
        let port = swap_port(
            "{\"data\":{\"valid\":true,\"companyId\":\"co2\",\"selection\":{\"assignmentId\":\"asg2\",\"revision\":9,\"assignmentVersion\":4},\"options\":[{\"id\":\"asg2\",\"companyId\":\"co2\",\"version\":4,\"branchSlug\":\"cnx\",\"departmentSlug\":\"support\"}]}}",
            post_body,
            false,
        );
        futures_block(port.switch_organization("co2", "org-switch-1")).expect("switch");
        let held = port.held_context().expect("installed context");
        assert_eq!(held.branch(), Some("cnx"));
        assert_eq!(held.department(), Some("support"));
    }

    struct SwitchUserSwap {
        context_user: Arc<Mutex<Option<String>>>,
        swapped: Option<String>,
        swap: bool,
    }

    impl Transport for SwitchUserSwap {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            if self.swap {
                *self.context_user.lock().unwrap() = self.swapped.clone();
            }
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"valid\":true,\"companyId\":\"co2\",\"selection\":{\"assignmentId\":\"asg2\",\"revision\":9,\"assignmentVersion\":4},\"options\":[{\"id\":\"asg2\",\"companyId\":\"co2\",\"version\":4}]}}".to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"company\":{\"companyId\":\"co2\"}}}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    fn switch_user_swap_port(swap: bool) -> HttpCustomerPort<SwitchUserSwap> {
        let shared = Arc::new(Mutex::new(Some("usr-old-7d2e".to_owned())));
        let stub = SwitchUserSwap {
            context_user: shared.clone(),
            swapped: Some("usr-new-51ab".to_owned()),
            swap,
        };
        let mut port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), stub)
            .with_context(ctx(None, None));
        port.context_user = shared;
        port
    }

    #[test]
    fn user_swap_mid_flight_blocks_stale_switch_install() {
        let port = switch_user_swap_port(true);
        let error = futures_block(port.switch_organization("co2", "org-switch-1"))
            .expect_err("stale user switch");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("usr-old-7d2e"));
        assert!(!error.to_string().contains("usr-new-51ab"));
        assert_eq!(port.active_organization().as_deref(), Some("co1"));
        let port = switch_user_swap_port(false);
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Ok(OrgSwitch {
                organization_id: "co2".to_owned(),
            })
        );
        assert_eq!(port.active_organization().as_deref(), Some("co2"));
    }

    struct SwitchReadback {
        posts: Arc<Mutex<u32>>,
        gets: Arc<Mutex<u32>>,
    }

    impl Transport for SwitchReadback {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            let mut gets = self.gets.lock().unwrap();
            *gets += 1;
            if *gets == 1 {
                return Err("readback dial reset".to_owned());
            }
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"valid\":true,\"companyId\":\"co2\",\"selection\":{\"assignmentId\":\"asg2\",\"revision\":9,\"assignmentVersion\":4},\"options\":[{\"id\":\"asg2\",\"companyId\":\"co2\",\"version\":4}]}}".to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            *self.posts.lock().unwrap() += 1;
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"company\":{\"companyId\":\"co2\"}}}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"company\":{\"companyId\":\"co2\"}}}".to_owned(),
            })
        }
    }

    fn switch_readback_port() -> (HttpCustomerPort<SwitchReadback>, Arc<Mutex<u32>>) {
        let posts = Arc::new(Mutex::new(0));
        let stub = SwitchReadback {
            posts: posts.clone(),
            gets: Arc::new(Mutex::new(0)),
        };
        (
            HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), stub)
                .with_context(ctx(None, None)),
            posts,
        )
    }

    #[test]
    fn switch_ack_then_failed_readback_retry_reads_back_without_repost() {
        let (port, posts) = switch_readback_port();
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Err(CustomerError::Unavailable("readback dial reset".to_owned()))
        );
        assert_eq!(port.active_organization().as_deref(), Some("co1"));
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Ok(OrgSwitch {
                organization_id: "co2".to_owned(),
            })
        );
        assert_eq!(*posts.lock().unwrap(), 1);
        assert_eq!(port.active_organization().as_deref(), Some("co2"));
    }

    #[test]
    fn switch_ack_not_reused_across_scope_change() {
        let (port, posts) = switch_readback_port();
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Err(CustomerError::Unavailable("readback dial reset".to_owned()))
        );
        port.install_context(ctx(None, None));
        assert_eq!(
            futures_block(port.switch_organization("co2", "org-switch-1")),
            Ok(OrgSwitch {
                organization_id: "co2".to_owned(),
            })
        );
        assert_eq!(*posts.lock().unwrap(), 2);
    }

    fn reply_doc() -> Doc {
        Doc {
            id: "bind-1".to_owned(),
            number: "DOC-1".to_owned(),
            kind: "invoice".to_owned(),
            state: "open".to_owned(),
            due_date: "2026-01-01".to_owned(),
            currency: "THB".to_owned(),
            shared_files: 0,
            binding_version: 1,
            order_id: String::new(),
            fulfillments: Vec::new(),
            pending_refunds: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn doc_with_fulfillments(fulfillments: serde_json::Value) -> Option<Doc> {
        doc_of(&serde_json::json!({
            "bindingId": "bind-1",
            "number": "DOC-1",
            "kind": "invoice",
            "state": "fulfilled",
            "dueDate": "2026-01-01",
            "currency": "THB",
            "bindingVersion": 1,
            "orderId": "ord-1",
            "fulfillments": fulfillments,
            "actions": []
        }))
    }

    #[test]
    fn doc_parses_scoped_fulfillments_and_defaults_missing_to_empty() {
        use serde_json::json;
        let doc = doc_with_fulfillments(json!([
            {"number": "FUL-1", "createdAt": 1709251200000i64, "recorded": true}
        ]))
        .expect("doc");
        assert_eq!(
            doc.fulfillments,
            vec![Fulfillment {
                number: "FUL-1".to_owned(),
                created_at: 1709251200000,
                recorded: true,
            }]
        );
        let bare = doc_of(&json!({
            "bindingId": "bind-1",
            "number": "DOC-1",
            "kind": "invoice",
            "state": "fulfilled",
            "dueDate": "2026-01-01",
            "currency": "THB",
            "bindingVersion": 1,
            "orderId": "ord-1",
            "actions": []
        }))
        .expect("bare doc");
        assert!(bare.fulfillments.is_empty());
    }

    #[test]
    fn doc_rejects_malformed_fulfillments() {
        use serde_json::json;
        for bad in [
            json!([{"number": "FUL-1", "createdAt": -1, "recorded": true}]),
            json!([{"number": "FUL-1", "createdAt": 1, "recorded": "yes"}]),
            json!([{"number": "FUL-1", "createdAt": 1}]),
            json!([{"number": "", "createdAt": 1, "recorded": true}]),
            json!([
                {"number": "FUL-1", "createdAt": 1, "recorded": true},
                {"number": "FUL-1", "createdAt": 2, "recorded": true}
            ]),
            json!({"number": "FUL-1", "createdAt": 1, "recorded": true}),
            json!(["FUL-1"]),
        ] {
            assert_eq!(doc_with_fulfillments(bad), None);
        }
        let many = (0..101)
            .map(|index| {
                serde_json::json!({
                    "number": format!("FUL-{index}"),
                    "createdAt": 1,
                    "recorded": true
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(doc_with_fulfillments(json!(many)), None);
    }

    fn doc_with_refunds(refunds: serde_json::Value) -> Option<Doc> {
        doc_of(&serde_json::json!({
            "bindingId": "bind-1",
            "number": "DOC-1",
            "kind": "sales",
            "state": "confirmed",
            "dueDate": "2026-01-01",
            "currency": "THB",
            "bindingVersion": 1,
            "orderId": "ord-1",
            "pendingRefunds": refunds,
            "actions": []
        }))
    }

    #[test]
    fn doc_parses_scoped_pending_refunds_and_defaults_missing_to_empty() {
        use serde_json::json;
        let doc = doc_with_refunds(json!([
            {"number": "RET-1", "amountMinor": 10000, "outstandingMinor": 4000, "currency": "THB", "status": "pending", "createdAt": 1709251200000i64}
        ]))
        .expect("doc");
        assert_eq!(
            doc.pending_refunds,
            vec![PendingRefund {
                number: "RET-1".to_owned(),
                amount_minor: 10000,
                outstanding_minor: 4000,
                currency: "THB".to_owned(),
                status: "pending".to_owned(),
                created_at: 1709251200000,
            }]
        );
        let bare = doc_of(&json!({
            "bindingId": "bind-1",
            "number": "DOC-1",
            "kind": "sales",
            "state": "confirmed",
            "dueDate": "2026-01-01",
            "currency": "THB",
            "bindingVersion": 1,
            "orderId": "ord-1",
            "actions": []
        }))
        .expect("bare doc");
        assert!(bare.pending_refunds.is_empty());
    }

    #[test]
    fn doc_rejects_malformed_pending_refunds() {
        use serde_json::json;
        let good = |amount: i64, outstanding: i64| {
            json!([{"number": "RET-1", "amountMinor": amount, "outstandingMinor": outstanding, "currency": "THB", "status": "pending", "createdAt": 1}])
        };
        for bad in [
            good(0, 0),
            good(100, 0),
            good(100, 101),
            json!([{"number": "RET-1", "amountMinor": 100, "outstandingMinor": 50, "currency": "THB", "status": "settled", "createdAt": 1}]),
            json!([{"number": "RET-1", "amountMinor": 100, "outstandingMinor": 50, "currency": "", "status": "pending", "createdAt": 1}]),
            json!([{"number": "RET-1", "amountMinor": 100, "outstandingMinor": 50, "currency": "THB", "status": "pending", "createdAt": -1}]),
            json!([{"number": "", "amountMinor": 100, "outstandingMinor": 50, "currency": "THB", "status": "pending", "createdAt": 1}]),
            json!([
                {"number": "RET-1", "amountMinor": 100, "outstandingMinor": 50, "currency": "THB", "status": "pending", "createdAt": 1},
                {"number": "RET-1", "amountMinor": 200, "outstandingMinor": 50, "currency": "THB", "status": "approved", "createdAt": 2}
            ]),
            json!({"number": "RET-1", "amountMinor": 100, "outstandingMinor": 50, "currency": "THB", "status": "pending", "createdAt": 1}),
            json!(["RET-1"]),
        ] {
            assert_eq!(doc_with_refunds(bad), None);
        }
        let many = (0..101)
            .map(|index| {
                serde_json::json!({
                    "number": format!("RET-{index}"),
                    "amountMinor": 100,
                    "outstandingMinor": 50,
                    "currency": "THB",
                    "status": "pending",
                    "createdAt": 1
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(doc_with_refunds(json!(many)), None);
    }

    struct ReplySwap {
        context: Arc<Mutex<Option<Context>>>,
        swapped: Context,
        swap: bool,
        status: u16,
        body: String,
        transport_error: Option<String>,
    }

    impl ReplySwap {
        fn reply(&self) -> Result<TransportResponse, String> {
            if self.swap {
                *self.context.lock().unwrap() = Some(self.swapped.clone());
            }
            if let Some(error) = &self.transport_error {
                return Err(error.clone());
            }
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    impl Transport for ReplySwap {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.reply()
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.reply()
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.reply()
        }
    }

    fn reply_swap_port(
        swap: bool,
        status: u16,
        body: &str,
        transport_error: Option<&str>,
    ) -> HttpCustomerPort<ReplySwap> {
        let shared = Arc::new(Mutex::new(Some(ctx(None, None))));
        let stub = ReplySwap {
            context: shared.clone(),
            swapped: Context::new("co3", "asg3", 11, 5, None, None).expect("context"),
            swap,
            status,
            body: body.to_owned(),
            transport_error: transport_error.map(str::to_owned),
        };
        let mut port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), stub);
        port.context = shared;
        port
    }

    #[test]
    fn context_swap_mid_flight_discards_generation_only_success() {
        let doc = reply_doc();
        let port = reply_swap_port(false, 200, "{\"data\":[]}", None);
        assert!(futures_block(port.list_support_evidence(&doc))
            .expect("same scope evidence")
            .is_empty());
        let port = reply_swap_port(true, 200, "{\"data\":[]}", None);
        assert_eq!(
            futures_block(port.list_support_evidence(&doc)),
            Err(stale_org_error())
        );
    }

    #[test]
    fn failed_reply_after_context_swap_never_leaks_prior_detail() {
        let doc = reply_doc();
        let port = reply_swap_port(
            true,
            409,
            "{\"error\":{\"message\":\"co1-secret-9911\"}}",
            None,
        );
        let error = futures_block(port.list_support_evidence(&doc))
            .expect_err("swapped failure evidence");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("co1-secret-9911"));
    }

    #[test]
    fn transport_failure_keeps_replay_error_until_scope_swaps() {
        let doc = reply_doc();
        let port = reply_swap_port(false, 200, "{}", Some("dial-reset-9911"));
        assert_eq!(
            futures_block(port.acknowledge_delivery(&doc, "test-key-1")),
            Err(CustomerError::Unavailable("dial-reset-9911".to_owned()))
        );
        let port = reply_swap_port(true, 200, "{}", Some("dial-reset-9911"));
        let error = futures_block(port.acknowledge_delivery(&doc, "test-key-1"))
            .expect_err("swapped transport failure");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("dial-reset-9911"));
    }

    #[derive(Clone, Default)]
    struct SwitchRec {
        posts: Arc<Mutex<Vec<Vec<(String, String)>>>>,
        order_id: String,
    }

    impl Transport for SwitchRec {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            let body = if url.contains("/customer-portal") {
                "{\"data\":{\"items\":[{\"bindingId\":\"bind-1\",\"number\":\"DOC-1\",\"kind\":\"invoice\",\"state\":\"open\",\"dueDate\":\"2026-01-01\",\"currency\":\"THB\",\"bindingVersion\":1,\"orderId\":\"ord-1\",\"actions\":[]}]}}"
            } else {
                "{\"data\":{\"items\":[],\"hasMore\":false,\"nextCursor\":null}}"
            };
            Ok(TransportResponse {
                status: 200,
                body: body.to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.posts.lock().unwrap().push(headers.to_vec());
            let order_id = if self.order_id.is_empty() {
                "ord-1"
            } else {
                self.order_id.as_str()
            };
            Ok(TransportResponse {
                status: 200,
                body: format!(
                    "{{\"data\":{{\"id\":\"ack-1\",\"bindingId\":\"bind-1\",\"orderId\":\"{order_id}\",\"action\":\"acknowledge_delivery\",\"status\":\"recorded\",\"createdAt\":1}}}}"
                ),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    #[test]
    fn account_switch_invalidates_sent_and_stale_doc_binding() {
        let rec = SwitchRec::default();
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx(None, None))
            .with_context_user("usr-old-7d2e");
        let doc = futures_block(port.list_docs())
            .expect("docs old account")
            .items
            .into_iter()
            .next()
            .expect("doc");
        futures_block(port.acknowledge_delivery(&doc, "ack-key-0001"))
            .expect("ack old account");
        {
            let posts = rec.posts.lock().unwrap();
            assert_eq!(posts.len(), 1);
            assert_eq!(header(&posts[0], "x-erpx-context-user"), Some("usr-old-7d2e"));
            assert_eq!(header(&posts[0], "x-erpx-context-company"), Some("co1"));
        }
        port.post_command("/customer-notes", "shared-key-001", "{\"a\":1}")
            .expect("note old account");
        let port = port.with_context_user("usr-new-51ab");
        assert_eq!(
            futures_block(port.acknowledge_delivery(&doc, "ack-key-0002")),
            Err(stale_org_error())
        );
        {
            let posts = rec.posts.lock().unwrap();
            assert_eq!(posts.len(), 2);
        }
        port.post_command("/customer-notes", "shared-key-001", "{\"a\":2}")
            .expect("note new account reuses key slot");
        {
            let posts = rec.posts.lock().unwrap();
            assert_eq!(header(&posts[2], "x-erpx-context-user"), Some("usr-new-51ab"));
        }
        let fresh = futures_block(port.list_docs())
            .expect("docs new account")
            .items
            .into_iter()
            .next()
            .expect("fresh doc");
        futures_block(port.acknowledge_delivery(&fresh, "ack-key-0003"))
            .expect("ack new account");
        port.install_context(Context::new("co2", "asg2", 8, 4, None, None).expect("context"));
        assert_eq!(
            futures_block(port.acknowledge_delivery(&fresh, "ack-key-0004")),
            Err(stale_org_error())
        );
        port.post_command("/customer-notes", "shared-key-001", "{\"a\":3}")
            .expect("note new company reuses key slot");
        let posts = rec.posts.lock().unwrap();
        assert_eq!(posts.len(), 5);
        assert_eq!(header(&posts[3], "x-erpx-context-user"), Some("usr-new-51ab"));
        assert_eq!(header(&posts[4], "x-erpx-context-company"), Some("co2"));
        assert_eq!(header(&posts[4], "x-erpx-context-user"), Some("usr-new-51ab"));
    }

    #[test]
    fn org_round_trip_invalidates_recorded_doc_despite_equal_context() {
        let rec = SwitchRec::default();
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx(None, None))
            .with_context_user("usr-old-7d2e");
        let doc = futures_block(port.list_docs())
            .expect("docs co1")
            .items
            .into_iter()
            .next()
            .expect("doc");
        futures_block(port.acknowledge_delivery(&doc, "ack-key-0001")).expect("ack co1");
        port.install_context(Context::new("co2", "asg2", 8, 4, None, None).expect("context"));
        port.install_context(ctx(None, None));
        assert_eq!(
            futures_block(port.acknowledge_delivery(&doc, "ack-key-0002")),
            Err(stale_org_error())
        );
        assert_eq!(rec.posts.lock().unwrap().len(), 1);
        let fresh = futures_block(port.list_docs())
            .expect("docs co1 again")
            .items
            .into_iter()
            .next()
            .expect("fresh doc");
        futures_block(port.acknowledge_delivery(&fresh, "ack-key-0003")).expect("ack fresh");
        assert_eq!(rec.posts.lock().unwrap().len(), 2);
    }

    #[test]
    fn user_round_trip_invalidates_recorded_doc() {
        let rec = SwitchRec::default();
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx(None, None))
            .with_context_user("usr-old-7d2e");
        let doc = futures_block(port.list_docs())
            .expect("docs old user")
            .items
            .into_iter()
            .next()
            .expect("doc");
        let port = port.with_context_user("usr-new-51ab");
        let port = port.with_context_user("usr-old-7d2e");
        assert_eq!(
            futures_block(port.acknowledge_delivery(&doc, "ack-key-0001")),
            Err(stale_org_error())
        );
        assert_eq!(rec.posts.lock().unwrap().len(), 0);
    }

    #[test]
    fn ack_reply_for_other_order_is_invalid() {
        let rec = SwitchRec {
            order_id: "ord-other".to_owned(),
            ..Default::default()
        };
        let port = HttpCustomerPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec)
            .with_context(ctx(None, None));
        let doc = futures_block(port.list_docs())
            .expect("docs")
            .items
            .into_iter()
            .next()
            .expect("doc");
        assert_eq!(
            futures_block(port.acknowledge_delivery(&doc, "ack-key-0001")),
            Err(CustomerError::Unavailable(
                "invalid portal acknowledgement".to_owned()
            ))
        );
    }

    #[test]
    fn ack_reply_with_unrecorded_status_or_timestamp_is_invalid() {
        let bad = CustomerError::Unavailable("invalid portal acknowledgement".to_owned());
        for (status, created_at) in [("pending", 1), ("failed", 1), ("recorded", -1)] {
            let data = serde_json::json!({
                "id": "ack-1",
                "bindingId": "bind-1",
                "orderId": "ord-1",
                "action": "acknowledge_delivery",
                "status": status,
                "createdAt": created_at
            });
            assert_eq!(
                portal_outcome_of(&data, "bind-1", "ord-1", "acknowledge_delivery"),
                Err(bad.clone())
            );
        }
        let data = serde_json::json!({
            "id": "ack-1",
            "bindingId": "bind-1",
            "orderId": "ord-1",
            "action": "acknowledge_delivery",
            "status": "recorded",
            "createdAt": 1
        });
        assert_eq!(
            portal_outcome_of(&data, "bind-1", "ord-1", "acknowledge_delivery")
                .map(|outcome| outcome.status),
            Ok("recorded".to_owned())
        );
    }
}
