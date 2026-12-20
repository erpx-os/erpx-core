use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use erpx_client::{Context, Transport, TransportResponse};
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
    note_result_of, notes_view_of,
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

pub(crate) const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub(crate) fn scoped_headers(
    headers: &[(String, String)],
    context: Option<&Context>,
    context_user: Option<&str>,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| {
            !CTX_HEADERS
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect();
    if let Some(context) = context {
        out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
        out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
        out.push((
            CTX_HEADERS[2].to_owned(),
            context.revision().to_string(),
        ));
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
    if let Some(user_id) = context_user {
        out.retain(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-context-user"));
        out.push(("x-erpx-context-user".to_owned(), user_id.to_owned()));
    }
    if !out
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
    {
        out.push(("accept".to_owned(), "application/json".to_owned()));
    }
    out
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

    pub fn with_context_user(self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        if !user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch))
        {
            match self.context_user.lock() {
                Ok(mut held) => *held = Some(user_id),
                Err(poisoned) => *poisoned.into_inner() = Some(user_id),
            }
        }
        self
    }

    fn held_context_user(&self) -> Option<String> {
        match self.context_user.lock() {
            Ok(held) => held.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn held_context(&self) -> Option<Context> {
        match self.context.lock() {
            Ok(held) => held.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn install_context(&self, context: Context) {
        match self.context.lock() {
            Ok(mut held) => *held = Some(context),
            Err(poisoned) => *poisoned.into_inner() = Some(context),
        }
        self.bump_generation();
    }

    fn generation(&self) -> u64 {
        match self.generation.lock() {
            Ok(held) => *held,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    fn bump_generation(&self) {
        match self.generation.lock() {
            Ok(mut held) => *held = held.wrapping_add(1),
            Err(poisoned) => {
                let mut held = poisoned.into_inner();
                *held = held.wrapping_add(1);
            }
        }
    }

    fn check_generation(&self, generation: u64) -> Result<(), CustomerError> {
        if self.generation() == generation {
            Ok(())
        } else {
            Err(stale_org_error())
        }
    }

    fn base_headers(&self) -> Vec<(String, String)> {
        scoped_headers(&self.headers, None, None)
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let context = self.held_context();
        let user_id = self.held_context_user();
        scoped_headers(&self.headers, context.as_ref(), user_id.as_deref())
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
        let headers = if scoped {
            self.send_headers()
        } else {
            self.base_headers()
        };
        let reply = self
            .transport
            .get(url, &headers)
            .map_err(CustomerError::Unavailable)?;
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
        let source = if scoped {
            self.send_headers()
        } else {
            self.base_headers()
        };
        let headers = command_headers(source, key);
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(CustomerError::Unavailable)?;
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
        let mut headers = command_headers(self.send_headers(), key);
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("origin"))
        {
            if let Some(origin) = self.booking_origin() {
                headers.push(("origin".to_owned(), origin));
            }
        }
        let reply = self
            .transport
            .post(&self.portal_url(suffix), &headers, body)
            .map_err(CustomerError::Unavailable)?;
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
        let headers = command_headers(self.send_headers(), key);
        let reply = self
            .transport
            .post(&self.portals_url(suffix), &headers, body)
            .map_err(CustomerError::Unavailable)?;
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
        let generation = self.generation();
        let reply = self.post_command("/customer-portal", key, &body)?;
        self.check_generation(generation)?;
        let data = data_of(&reply.body)?;
        portal_outcome_of(&data, &doc.id, "request_support")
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
        .ok_or_else(bad)?;
    let outcome = AckOutcome {
        id: text(&["id"])?,
        binding_id: text(&["bindingId", "binding_id"])?,
        order_id: text(&["orderId", "order_id"])?,
        action: text(&["action"])?,
        status: text(&["status"])?,
        created_at,
    };
    if outcome.binding_id != binding_id || outcome.action != action {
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
    if let Some(company) = selected
        .get("companyId")
        .or_else(|| selected.get("company_id"))
    {
        if company.as_str() != Some(org_id) {
            return Err(bad());
        }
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
    let branch_from = text_of(selected, &["branchSlug", "branch_slug"]);
    let branch = if branch_from.is_empty() {
        text_of(data, &["branchSlug", "branch_slug"])
    } else {
        branch_from
    };
    let department_from = text_of(selected, &["departmentSlug", "department_slug"]);
    let department = if department_from.is_empty() {
        text_of(data, &["departmentSlug", "department_slug"])
    } else {
        department_from
    };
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
            let generation = self.generation();
            let reply = self.get(&suffix)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let suffix = format!(
                "/customers/{}/timeline{}",
                escape(id),
                cursor_suffix(cursor)
            );
            let reply = self.get_opt(&suffix)?;
            self.check_generation(generation)?;
            let Some(reply) = reply else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(timeline_detail_of(&data, id)?))
        })
    }

    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let generation = self.generation();
            let reply = self.get("/customer-portal")?;
            self.check_generation(generation)?;
            let data = data_of(&reply.body)?;
            Ok(DocPage {
                items: docs_of(&data)?,
            })
        })
    }

    fn get_doc<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move {
            self.check(id, "portal document id is required")?;
            let generation = self.generation();
            let reply = self.get_opt("/customer-portal")?;
            self.check_generation(generation)?;
            let Some(reply) = reply else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(docs_of(&data)?.into_iter().find(|doc| doc.id == id))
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
            let body = serde_json::json!({
                "bindingId": doc.id,
                "expectedBindingVersion": doc.binding_version,
                "action": "acknowledge_delivery",
                "note": "",
                "attachmentSetIds": []
            })
            .to_string();
            let generation = self.generation();
            let reply = self.post_command("/customer-portal", key, &body)?;
            self.check_generation(generation)?;
            let data = data_of(&reply.body)?;
            portal_outcome_of(&data, &doc.id, "acknowledge_delivery")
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
            let suffix = format!(
                "/attachments/attachment-sets?targetType=customer_access_binding&targetId={}&purposeKey=customer_support_evidence&componentKind=action&expectedTargetVersion={}",
                escape(&doc.id),
                doc.binding_version
            );
            let generation = self.generation();
            let reply = self.get_portal(&suffix)?;
            self.check_generation(generation)?;
            let data = data_of(&reply.body)?;
            evidence_sets_of(&data)
        })
    }
    fn list_organizations<'a>(&'a self) -> Fut<'a, OrgList> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(CustomerError::Invalid("holding slug is required".into()));
            }
            let generation = self.generation();
            let reply = self.get_unscoped("/field-service/work-roles/companies")?;
            self.check_generation(generation)?;
            let data = data_of(&reply.body)?;
            let active_id = self
                .held_context()
                .map(|context| context.company().to_owned());
            org_list_of(&data, active_id)
        })
    }

    fn active_organization(&self) -> Option<String> {
        self.held_context().map(|context| context.company().to_owned())
    }

    fn scope_stamp(&self) -> String {
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company()).unwrap_or("");
        let assignment = held
            .as_ref()
            .map(|context| context.assignment())
            .unwrap_or("");
        let revision = held
            .as_ref()
            .map(|context| context.revision())
            .unwrap_or(0);
        let version = held
            .as_ref()
            .map(|context| context.assignment_version())
            .unwrap_or(0);
        let branch = held
            .as_ref()
            .and_then(|context| context.branch())
            .unwrap_or("");
        let department = held
            .as_ref()
            .and_then(|context| context.department())
            .unwrap_or("");
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}",
            self.slug,
            company,
            assignment,
            revision,
            version,
            branch,
            department,
            self.generation()
        )
    }

    fn legal_port(&self) -> Option<Arc<dyn LegalPortalPort>> {
        let port = HttpLegalPortalPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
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
            self.headers.clone(),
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
            self.headers.clone(),
            Shared(self.transport.0.clone()),
        );
        Some(Arc::new(port))
    }

    fn attachment_port(&self) -> Option<Arc<dyn AttachmentPort>> {
        let mut port = HttpAttachmentPort::new(
            self.base.clone(),
            self.slug.clone(),
            self.headers.clone(),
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
            let generation = self.generation();
            let reply = self.post_command_unscoped(
                "/field-service/work-roles/preferences",
                key,
                &body,
            )?;
            self.check_generation(generation)?;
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
            let reply = self.get_unscoped("/field-service/work-roles/context")?;
            let data = data_of(&reply.body)?;
            let context = work_context_of(&data, org_id)?;
            self.check_generation(generation)?;
            self.install_context(context);
            Ok(OrgSwitch {
                organization_id: org_id.to_owned(),
            })
        })
    }

    fn list_notes<'a>(&'a self, customer_id: &'a str) -> Fut<'a, NotesView> {
        Box::pin(async move {
            self.check(customer_id, "customer id is required")?;
            let generation = self.generation();
            let suffix = format!("/customer-notes?customerId={}", escape(customer_id));
            let reply = self.get(&suffix)?;
            self.check_generation(generation)?;
            let data = data_of(&reply.body)?;
            notes_view_of(&data, customer_id)
        })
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
            let generation = self.generation();
            let reply = self.post_command("/customer-notes", key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.post_command("/customer-notes", key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.get("/customer-duplicates")?;
            self.check_generation(generation)?;
            let data = data_of(&reply.body)?;
            dup_workspace_of(&data)
        })
    }

    fn get_duplicate<'a>(&'a self, review_id: &'a str) -> Fut<'a, Option<DupDetail>> {
        Box::pin(async move {
            self.check(review_id, "duplicate review id is required")?;
            let generation = self.generation();
            let suffix = format!("/customer-duplicates?id={}", escape(review_id));
            let reply = self.get_opt(&suffix)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.post_command("/customer-duplicates", key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.post_command("/customer-duplicates", key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.get("/customer-identity")?;
            self.check_generation(generation)?;
            let data = data_of(&reply.body)?;
            id_workspace_of(&data)
        })
    }

    fn get_identity<'a>(&'a self, change_id: &'a str) -> Fut<'a, Option<IdDetail>> {
        Box::pin(async move {
            self.check(change_id, "identity review id is required")?;
            let generation = self.generation();
            let suffix = format!("/customer-identity?id={}", escape(change_id));
            let reply = self.get_opt(&suffix)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.post_command("/customer-identity", key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.post_command("/customer-identity", key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.get("/customer-access")?;
            self.check_generation(generation)?;
            let data = data_of(&reply.body)?;
            access_workspace_of(&data)
        })
    }

    fn get_access<'a>(&'a self, binding_id: &'a str) -> Fut<'a, Option<AccessDetail>> {
        Box::pin(async move {
            self.check(binding_id, "access review id is required")?;
            let generation = self.generation();
            let suffix = format!("/customer-access/{}/detail-history", escape(binding_id));
            let reply = self.get_opt(&suffix)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.post_command("/customer-access", key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let suffix = format!("/customer-access/{}", escape(&input.binding_id));
            let reply = self.post_command(&suffix, key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let suffix = format!("/customer-access/{}/invitations", escape(&input.binding_id));
            let reply = self.post_command(&suffix, key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.get_portal("/quick-access")?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.post_portal_command("/quick-access", key, &body)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let suffix = format!("/customer-access/support/threads/{}", escape(&doc.id));
            let reply = self.get_portals(&suffix)?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let suffix = format!(
                "/customer-access/support/{}/acknowledge",
                escape(&input.request_id)
            );
            let reply = self.post_portals_command(&suffix, key, &body)?;
            self.check_generation(generation)?;
            let data = data_of(&reply.body)?;
            thread_ack_of(&data, input)
        })
    }

    fn list_activity<'a>(&'a self, query: &'a ActivityQuery) -> Fut<'a, ActivityPage> {
        Box::pin(async move {
            if let Some(message) = activity_error(query) {
                return Err(CustomerError::Invalid(message));
            }
            let generation = self.generation();
            let reply = self.get(&activity_suffix(query))?;
            self.check_generation(generation)?;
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
            let generation = self.generation();
            let reply = self.get(&metric_suffix(query))?;
            self.check_generation(generation)?;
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
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context(ctx(None, None))
        .with_context_user("");
        futures_block(port.list_customers(None)).expect("customer list passthrough");
        let calls = rec.calls.lock().unwrap();
        assert_eq!(header(&calls[0], "x-erpx-context-user"), Some("stale-user"));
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
}
