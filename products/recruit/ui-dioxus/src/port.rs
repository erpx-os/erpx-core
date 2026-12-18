use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requisition {
    pub id: String,
    pub title: String,
    pub openings: i64,
    pub starts: String,
    pub state: String,
    pub version: i64,
    pub created_by: Option<String>,
    pub can_approve: Option<bool>,
    pub can_reject: Option<bool>,
    pub can_open: Option<bool>,
    pub can_close: Option<bool>,
    pub can_cancel: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionEvent {
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionDetail {
    pub requisition: Requisition,
    pub events: Vec<RequisitionEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Application {
    pub id: String,
    pub title: String,
    pub candidate: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub id: String,
    pub recommendation: String,
    pub score_bps: i64,
    pub evidence: String,
    pub status: String,
    pub submitted_by: Option<String>,
    pub application_id: Option<String>,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recommendation {
    Hire,
    Hold,
    Reject,
}

impl Recommendation {
    pub fn wire(self) -> &'static str {
        match self {
            Recommendation::Hire => "hire",
            Recommendation::Hold => "hold",
            Recommendation::Reject => "reject",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalAction {
    Accept,
    Reject,
}

impl ProposalAction {
    pub fn wire(self) -> &'static str {
        match self {
            ProposalAction::Accept => "accept-proposal",
            ProposalAction::Reject => "reject-proposal",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            ProposalAction::Accept => "accepted",
            ProposalAction::Reject => "rejected",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub application_id: Option<String>,
    pub application_version: i64,
    pub currency: String,
    pub base_amount_minor: i64,
    pub start_date: String,
    pub expires_on: String,
    pub terms: String,
    pub status: String,
    pub created_by: Option<String>,
    pub approved_by: Option<String>,
    pub accepted_evidence: Option<String>,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferAction {
    Approve,
    Send,
    Accept,
    Decline,
    Withdraw,
}

impl OfferAction {
    pub fn wire(self) -> &'static str {
        match self {
            OfferAction::Approve => "approve-offer",
            OfferAction::Send => "send",
            OfferAction::Accept => "accept-offer",
            OfferAction::Decline => "decline",
            OfferAction::Withdraw => "withdraw",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            OfferAction::Approve => "approved",
            OfferAction::Send => "sent",
            OfferAction::Accept => "accepted",
            OfferAction::Decline => "declined",
            OfferAction::Withdraw => "withdrawn",
        }
    }

    pub fn target(self, current: &str) -> Option<&'static str> {
        match self {
            OfferAction::Approve => (current == "draft").then_some("approved"),
            OfferAction::Send => (current == "approved").then_some("sent"),
            OfferAction::Accept => (current == "sent").then_some("accepted"),
            OfferAction::Decline => (current == "sent").then_some("declined"),
            OfferAction::Withdraw => {
                matches!(current, "draft" | "approved" | "sent").then_some("withdrawn")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub handoff_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyAction {
    Hold,
    Release,
    Withdraw,
    Erase,
}

impl PrivacyAction {
    pub fn wire(self) -> &'static str {
        match self {
            PrivacyAction::Hold => "hold",
            PrivacyAction::Release => "release",
            PrivacyAction::Withdraw => "withdraw",
            PrivacyAction::Erase => "erase",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyEvent {
    pub id: String,
    pub action: String,
    pub candidate_version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidatePrivacy {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub retention_until: String,
    pub privacy_hold: bool,
    pub can_hold: Option<bool>,
    pub can_release: Option<bool>,
    pub can_withdraw: Option<bool>,
    pub can_erase: Option<bool>,
    pub history: Vec<PrivacyEvent>,
    pub purchase: Option<PrivacyPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub privacy_hold: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationEvent {
    pub id: String,
    pub application_id: Option<String>,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireHandoff {
    pub id: String,
    pub offer_id: String,
    pub candidate_id: String,
    pub source_offer_version: i64,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireHandoffQueueRow {
    pub id: String,
    pub offer_id: String,
    pub application_id: String,
    pub candidate_id: String,
    pub candidate_version: i64,
    pub offer_version: i64,
    pub currency: String,
    pub base_amount_minor: i64,
    pub start_date: String,
    pub job_title: String,
    pub legal_name: String,
    pub candidate_status: String,
    pub consumed: bool,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireHandoffDetail {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub offer_id: String,
    pub offer_version: i64,
    pub offer_status: String,
    pub source_offer_version: i64,
    pub application_id: String,
    pub candidate_id: String,
    pub candidate_version: i64,
    pub candidate_status: String,
    pub retention_until: String,
    pub legal_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub consent_evidence: String,
    pub accepted_evidence: Option<String>,
    pub currency: String,
    pub base_amount_minor: i64,
    pub start_date: String,
    pub job_title: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationDetail {
    pub application: Application,
    pub requisition_id: Option<String>,
    pub candidate_email: Option<String>,
    pub retention_until: Option<String>,
    pub owner_eligible: Option<bool>,
    pub version: Option<i64>,
    pub can_write: Option<bool>,
    pub proposal_status: Option<String>,
    pub owners: Vec<Owner>,
    pub proposal: Option<Proposal>,
    pub offer: Option<Offer>,
    pub can_review: Option<bool>,
    pub actor_id: Option<String>,
    pub owner_id: Option<String>,
    pub created_by: Option<String>,
    pub history: Vec<ApplicationEvent>,
    pub handoff: Option<HireHandoff>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationAction {
    Interview,
    Select,
    Reject,
    Withdraw,
    Reassign,
}

impl ApplicationAction {
    pub fn wire(self) -> &'static str {
        match self {
            ApplicationAction::Interview => "interview",
            ApplicationAction::Select => "select",
            ApplicationAction::Reject => "reject",
            ApplicationAction::Withdraw => "withdraw",
            ApplicationAction::Reassign => "reassign",
        }
    }

    pub fn target<'a>(self, current: &'a str) -> Option<&'a str> {
        match self {
            ApplicationAction::Interview => Some("interview"),
            ApplicationAction::Select => Some("selected"),
            ApplicationAction::Reject => Some("rejected"),
            ApplicationAction::Withdraw => Some("withdrawn"),
            ApplicationAction::Reassign => {
                known_application_status(current).then_some(current)
            }
        }
    }
}

pub fn known_application_status(status: &str) -> bool {
    matches!(
        status,
        "applied" | "interview" | "selected" | "offered" | "accepted" | "rejected" | "withdrawn"
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequisitionAction {
    Approve,
    Reject,
    Open,
    Close,
    Cancel,
}

impl RequisitionAction {
    pub fn wire(self) -> &'static str {
        match self {
            RequisitionAction::Approve => "approve",
            RequisitionAction::Reject => "reject",
            RequisitionAction::Open => "open",
            RequisitionAction::Close => "close",
            RequisitionAction::Cancel => "cancel",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            RequisitionAction::Approve => "approved",
            RequisitionAction::Reject => "rejected",
            RequisitionAction::Open => "open",
            RequisitionAction::Close => "closed",
            RequisitionAction::Cancel => "cancelled",
        }
    }

    pub fn expected_status(self) -> &'static str {
        match self {
            RequisitionAction::Approve | RequisitionAction::Reject | RequisitionAction::Cancel => {
                "draft"
            }
            RequisitionAction::Open => "approved",
            RequisitionAction::Close => "open",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionPage {
    pub items: Vec<Requisition>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationPage {
    pub items: Vec<Application>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub email: String,
    pub phone: Option<String>,
    pub retention_until: String,
    pub status: String,
    pub version: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub requisitions: Vec<Requisition>,
    pub candidates: Vec<Candidate>,
    pub people: Vec<Owner>,
    pub can_write: Option<bool>,
    pub purchases_present: bool,
    pub candidate_new_work: bool,
    pub application_new_work: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecruitError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for RecruitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecruitError::Unauthorized => write!(f, "unauthorized"),
            RecruitError::Forbidden => write!(f, "forbidden"),
            RecruitError::NotFound => write!(f, "not found"),
            RecruitError::Conflict(message) => write!(f, "conflict: {message}"),
            RecruitError::Unavailable(message) => write!(f, "unavailable: {message}"),
            RecruitError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for RecruitError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, RecruitError>> + Send + 'a>>;

pub trait RecruitPort: Send + Sync {
    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage>;
    fn get_requisition<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Requisition>>;
    fn get_requisition_detail<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<RequisitionDetail>> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Requisition detail is unavailable here.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn create_requisition<'a>(
        &'a self,
        _title: &'a str,
        _openings: i64,
        _starts: &'a str,
        _description: &'a str,
        _key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Requisition creation is unavailable here.".into(),
            ))
        })
    }
    fn change_requisition<'a>(
        &'a self,
        _id: &'a str,
        _action: RequisitionAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Requisition changes are unavailable here.".into(),
            ))
        })
    }
    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage>;
    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>>;
    fn get_application_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ApplicationDetail>>;
    #[allow(clippy::too_many_arguments)]
    fn change_application<'a>(
        &'a self,
        _id: &'a str,
        _action: ApplicationAction,
        _expected_version: i64,
        _reason: &'a str,
        _owner_id: Option<&'a str>,
        _current_status: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ApplicationReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Application changes are unavailable here.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn create_proposal<'a>(
        &'a self,
        _application_id: &'a str,
        _application_version: i64,
        _recommendation: Recommendation,
        _score_bps: i64,
        _evidence: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ProposalReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Interview feedback is unavailable here.".into(),
            ))
        })
    }
    fn change_proposal<'a>(
        &'a self,
        _proposal_id: &'a str,
        _action: ProposalAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ProposalReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Proposal review is unavailable here.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn create_offer<'a>(
        &'a self,
        _application_id: &'a str,
        _application_version: i64,
        _currency: &'a str,
        _base_amount: &'a str,
        _start_date: &'a str,
        _expires_on: &'a str,
        _terms: &'a str,
        _key: &'a str,
    ) -> Fut<'a, OfferReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Offer drafting is unavailable here.".into(),
            ))
        })
    }
    fn change_offer<'a>(
        &'a self,
        _offer_id: &'a str,
        _action: OfferAction,
        _expected_version: i64,
        _reason: &'a str,
        _acceptance_evidence: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, OfferReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Offer changes are unavailable here.".into(),
            ))
        })
    }
    fn get_candidate<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Candidate>> {
        Box::pin(async move {
            check_id(id, "candidate id is required")?;
            let workspace = self.get_workspace().await?;
            Ok(workspace
                .candidates
                .into_iter()
                .find(|candidate| candidate.id == id))
        })
    }
    fn get_candidate_privacy<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<CandidatePrivacy>> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Candidate privacy is unavailable here.".into(),
            ))
        })
    }
    fn change_candidate_privacy<'a>(
        &'a self,
        _id: &'a str,
        _action: PrivacyAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PrivacyReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Candidate privacy changes are unavailable here.".into(),
            ))
        })
    }
    fn get_workspace<'a>(&'a self) -> Fut<'a, Workspace> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Recruit workspace is unavailable here.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn create_candidate<'a>(
        &'a self,
        _legal_name: &'a str,
        _email: &'a str,
        _phone: Option<&'a str>,
        _consent_evidence: &'a str,
        _retention_until: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CandidateReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Candidate creation is unavailable here.".into(),
            ))
        })
    }
    fn create_application<'a>(
        &'a self,
        _requisition_id: &'a str,
        _requisition_version: i64,
        _candidate_id: &'a str,
        _owner_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ApplicationReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Application creation is unavailable here.".into(),
            ))
        })
    }
    fn list_hire_handoffs<'a>(&'a self) -> Fut<'a, Vec<HireHandoffQueueRow>> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Hire handoffs are unavailable here.".into(),
            ))
        })
    }
    fn get_hire_handoff<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<HireHandoffDetail>> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Hire handoffs are unavailable here.".into(),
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

pub struct HttpRecruitPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpRecruitPort<T> {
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
            "{}/api/v1/holdings/{}/talent{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, Fetch> {
        if self.slug.is_empty() {
            return Err(Fetch::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(Fetch::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(Fetch::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, RecruitError> {
        self.send(suffix).map_err(Fetch::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, RecruitError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(Fetch::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, RecruitError> {
        if self.slug.is_empty() {
            return Err(RecruitError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(Fetch::Transport)
            .map_err(Fetch::into_error)?;
        if !(200..300).contains(&reply.status) {
            let status = reply.status;
            return Err(Fetch::Http {
                status,
                code: error_code(&reply.body),
                message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
            }
            .into_error());
        }
        Ok(reply)
    }
}

enum Fetch {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl Fetch {
    fn into_error(self) -> RecruitError {
        match self {
            Fetch::Transport(message) => RecruitError::Unavailable(message),
            Fetch::Invalid(message) => RecruitError::Invalid(message),
            Fetch::Http {
                status, message, ..
            } => match status {
                401 => RecruitError::Unauthorized,
                403 => RecruitError::Forbidden,
                404 => RecruitError::NotFound,
                409 => RecruitError::Conflict(message),
                400 | 422 => RecruitError::Invalid(message),
                _ => RecruitError::Unavailable(message),
            },
        }
    }
}

fn check_id(id: &str, message: &str) -> Result<(), RecruitError> {
    if id.is_empty() {
        return Err(RecruitError::Invalid(message.into()));
    }
    Ok(())
}

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn flag_of(row: &Value, key: &str) -> Option<Option<bool>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Bool(flag)) => Some(Some(*flag)),
        Some(_) => None,
    }
}

fn requisition_of(row: &Value) -> Option<Requisition> {
    let openings = req_int(row, "openings")?;
    let version = req_int(row, "version")?;
    if openings < 1 || version < 1 {
        return None;
    }
    Some(Requisition {
        id: req_text(row, "id")?,
        title: req_text(row, "job_title")?,
        openings,
        starts: req_text(row, "target_start_date")?,
        state: req_text(row, "status")?,
        version,
        created_by: opt_text(row, "created_by").ok()?,
        can_approve: flag_of(row, "canApprove")?,
        can_reject: flag_of(row, "canReject")?,
        can_open: flag_of(row, "canOpen")?,
        can_close: flag_of(row, "canClose")?,
        can_cancel: flag_of(row, "canCancel")?,
    })
}

fn requisition_detail_of(data: &Value, id: &str) -> Result<RequisitionDetail, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed requisition detail".into());
    let raw = data.get("requisition").ok_or_else(malformed)?;
    let requisition = requisition_of(raw).ok_or_else(malformed)?;
    if requisition.id != id {
        return Err(RecruitError::Unavailable("requisition id mismatch".into()));
    }
    let rows = data
        .get("events")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > 500 {
        return Err(malformed());
    }
    let mut events = Vec::with_capacity(rows.len());
    let mut previous = 0;
    for row in rows {
        let version = req_int(row, "version")
            .filter(|seen| *seen >= 1 && *seen <= 1_000_000 && *seen > previous)
            .ok_or_else(malformed)?;
        previous = version;
        let action = req_text(row, "action").ok_or_else(malformed)?;
        if action.trim().is_empty() || action.chars().count() > 200 {
            return Err(malformed());
        }
        let actor_id = req_text(row, "actor_id").ok_or_else(malformed)?;
        let reason = req_text(row, "reason").ok_or_else(malformed)?;
        if reason.trim().is_empty() || reason.chars().count() > 3000 {
            return Err(malformed());
        }
        let status = req_text(row, "status").ok_or_else(malformed)?;
        if status.trim().is_empty() {
            return Err(malformed());
        }
        let created_at = req_int(row, "created_at")
            .filter(|seen| *seen >= 0)
            .ok_or_else(malformed)?;
        events.push(RequisitionEvent {
            version,
            action,
            actor_id,
            reason,
            status,
            created_at,
        });
    }
    Ok(RequisitionDetail {
        requisition,
        events,
    })
}

fn application_of(row: &Value) -> Option<Application> {
    Some(Application {
        id: req_text(row, "id")?,
        title: req_text(row, "job_title")?,
        candidate: req_text(row, "candidate_name")?,
        state: req_text(row, "status")?,
    })
}

fn opt_text(row: &Value, key: &str) -> Result<Option<String>, RecruitError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.is_empty() => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn opt_owner_eligible(row: &Value) -> Result<Option<bool>, RecruitError> {
    match row.get("owner_eligible") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(Value::Number(number)) => match number.as_i64() {
            Some(1) => Ok(Some(true)),
            Some(0) => Ok(Some(false)),
            _ => Err(RecruitError::Unavailable(
                "malformed application detail".into(),
            )),
        },
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn opt_version(row: &Value) -> Result<Option<i64>, RecruitError> {
    match row.get("version") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_i64() {
            Some(version) if version >= 1 => Ok(Some(version)),
            _ => Err(RecruitError::Unavailable(
                "malformed application detail".into(),
            )),
        },
    }
}

fn opt_flag(parent: &Value, key: &str) -> Result<Option<bool>, RecruitError> {
    match parent.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn owners_of(data: &Value) -> Result<Vec<Owner>, RecruitError> {
    match data.get("owners") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(rows)) => rows
            .iter()
            .map(|row| {
                let id = req_text(row, "id")
                    .ok_or_else(|| RecruitError::Unavailable("malformed owner row".into()))?;
                Ok(Owner {
                    name: req_text(row, "name").unwrap_or_else(|| id.clone()),
                    id,
                })
            })
            .collect(),
        Some(_) => Err(RecruitError::Unavailable("malformed owners list".into())),
    }
}

fn proposal_of(data: &Value, application_id: &str) -> Result<Option<Proposal>, RecruitError> {
    match data.get("proposal") {
        None | Some(Value::Null) => Ok(None),
        Some(row @ Value::Object(_)) => {
            let application_id_of = opt_text(row, "application_id")?;
            if application_id_of.as_deref() != Some(application_id) {
                return Err(RecruitError::Unavailable("malformed proposal".into()));
            }
            let recommendation = req_text(row, "recommendation")
                .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?;
            if !matches!(recommendation.as_str(), "hire" | "hold" | "reject") {
                return Err(RecruitError::Unavailable("malformed proposal".into()));
            }
            let score_bps = req_int(row, "score_bps")
                .filter(|score| (0..=10_000).contains(score))
                .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?;
            let version = req_int(row, "version")
                .filter(|version| *version >= 1)
                .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?;
            Ok(Some(Proposal {
                id: req_text(row, "id")
                    .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?,
                recommendation,
                score_bps,
                evidence: req_text(row, "evidence")
                    .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?,
                status: req_text(row, "status")
                    .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?,
                submitted_by: opt_text(row, "submitted_by")?,
                application_id: application_id_of,
                version,
            }))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let Ok(year) = value[..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..].parse::<u32>() else {
        return false;
    };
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

fn offer_of(data: &Value, application_id: &str) -> Result<Option<Offer>, RecruitError> {
    match data.get("offer") {
        None | Some(Value::Null) => Ok(None),
        Some(row @ Value::Object(_)) => {
            let application_id_of = opt_text(row, "application_id")?;
            if application_id_of.as_deref() != Some(application_id) {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            let status = req_text(row, "status")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            if !matches!(
                status.as_str(),
                "draft" | "approved" | "sent" | "accepted" | "declined" | "withdrawn"
            ) {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            let currency = req_text(row, "currency")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            let base_amount_minor = req_int(row, "base_amount_minor")
                .filter(|amount| (0..=9_000_000_000_000_000).contains(amount))
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            let application_version = req_int(row, "application_version")
                .filter(|version| *version >= 1)
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            let version = req_int(row, "version")
                .filter(|version| *version >= 1)
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            let start_date = req_text(row, "start_date")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            let expires_on = req_text(row, "expires_on")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            if !valid_date(&start_date) || !valid_date(&expires_on) || expires_on < start_date {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            let terms = req_text(row, "terms")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            if terms.chars().count() > 3000 {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            Ok(Some(Offer {
                id: req_text(row, "id")
                    .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?,
                application_id: application_id_of,
                application_version,
                currency,
                base_amount_minor,
                start_date,
                expires_on,
                terms,
                status,
                created_by: opt_text(row, "created_by")?,
                approved_by: opt_text(row, "approved_by")?,
                accepted_evidence: opt_text(row, "accepted_evidence")?,
                version,
            }))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn history_of(data: &Value, application_id: &str) -> Result<Vec<ApplicationEvent>, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed application history".into());
    let rows = match data.get("history") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(rows)) => rows,
        Some(_) => return Err(malformed()),
    };
    if rows.len() > 500 {
        return Err(malformed());
    }
    let mut history = Vec::with_capacity(rows.len());
    let mut previous = 0;
    for row in rows {
        if !row.is_object() {
            return Err(malformed());
        }
        let event_application = opt_text(row, "application_id").map_err(|_| malformed())?;
        if event_application
            .as_deref()
            .is_some_and(|seen| seen != application_id)
        {
            return Err(malformed());
        }
        let version = req_int(row, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(malformed)?;
        let action = req_text(row, "action").ok_or_else(malformed)?;
        if !matches!(
            action.as_str(),
            "apply" | "interview" | "select" | "reject" | "withdraw" | "reassign"
        ) {
            return Err(malformed());
        }
        let reason = req_text(row, "reason").ok_or_else(malformed)?;
        if !(3..=3000).contains(&reason.chars().count()) {
            return Err(malformed());
        }
        let status = req_text(row, "status").ok_or_else(malformed)?;
        if !matches!(
            status.as_str(),
            "applied" | "interview" | "selected" | "offered" | "accepted" | "rejected" | "withdrawn"
        ) {
            return Err(malformed());
        }
        let created_at = req_int(row, "created_at")
            .filter(|seen| *seen >= 0)
            .ok_or_else(malformed)?;
        if version <= previous {
            return Err(malformed());
        }
        previous = version;
        history.push(ApplicationEvent {
            id: req_text(row, "id").ok_or_else(malformed)?,
            application_id: event_application,
            version,
            action,
            actor_id: req_text(row, "actor_id").ok_or_else(malformed)?,
            reason,
            status,
            created_at,
        });
    }
    Ok(history)
}

fn handoff_of(data: &Value, offer: Option<&Offer>) -> Result<Option<HireHandoff>, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed hire handoff".into());
    match data.get("handoff") {
        None | Some(Value::Null) => Ok(None),
        Some(row @ Value::Object(_)) => {
            let offer_id = req_text(row, "offer_id").ok_or_else(malformed)?;
            let Some(offer) = offer else {
                return Err(malformed());
            };
            if offer_id != offer.id {
                return Err(malformed());
            }
            let status = req_text(row, "status").ok_or_else(malformed)?;
            if status != "open" {
                return Err(malformed());
            }
            Ok(Some(HireHandoff {
                id: req_text(row, "id").ok_or_else(malformed)?,
                offer_id,
                candidate_id: req_text(row, "candidate_id").ok_or_else(malformed)?,
                source_offer_version: req_int(row, "source_offer_version")
                    .filter(|version| *version >= 1)
                    .ok_or_else(malformed)?,
                status,
                created_at: req_int(row, "created_at")
                    .filter(|seen| *seen >= 0)
                    .ok_or_else(malformed)?,
            }))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn hire_handoff_queue_row_of(row: &Value) -> Option<HireHandoffQueueRow> {
    let candidate_version = req_int(row, "candidate_version")?;
    let offer_version = req_int(row, "offer_version")?;
    let base_amount_minor = req_int(row, "base_amount_minor")?;
    let created_at = req_int(row, "created_at")?;
    let start_date = req_text(row, "start_date")?;
    if candidate_version < 1
        || offer_version < 1
        || base_amount_minor < 0
        || created_at < 0
        || !valid_date(&start_date)
    {
        return None;
    }
    Some(HireHandoffQueueRow {
        id: req_text(row, "id")?,
        offer_id: req_text(row, "offer_id")?,
        application_id: req_text(row, "application_id")?,
        candidate_id: req_text(row, "candidate_id")?,
        candidate_version,
        offer_version,
        currency: offer_currency(&req_text(row, "currency")?)?,
        base_amount_minor,
        start_date,
        job_title: req_text(row, "job_title")?,
        legal_name: req_text(row, "legal_name")?,
        candidate_status: req_text(row, "candidate_status")?,
        consumed: row.get("consumed").and_then(Value::as_bool)?,
        created_at,
    })
}

fn hire_handoff_detail_of(data: &Value, id: &str) -> Result<HireHandoffDetail, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed hire handoff".into());
    let row = data
        .get("handoff")
        .and_then(Value::as_object)
        .ok_or_else(malformed)?;
    let row = Value::Object(row.clone());
    let offer_version = req_int(&row, "offer_version").filter(|v| *v >= 1).ok_or_else(malformed)?;
    let source_offer_version = req_int(&row, "source_offer_version")
        .filter(|v| *v >= 1)
        .ok_or_else(malformed)?;
    let candidate_version = req_int(&row, "candidate_version")
        .filter(|v| *v >= 1)
        .ok_or_else(malformed)?;
    let base_amount_minor = req_int(&row, "base_amount_minor")
        .filter(|v| *v >= 0)
        .ok_or_else(malformed)?;
    let created_at = req_int(&row, "created_at").filter(|v| *v >= 0).ok_or_else(malformed)?;
    let status = req_text(&row, "status").ok_or_else(malformed)?;
    let offer_status = req_text(&row, "offer_status").ok_or_else(malformed)?;
    let email = req_text(&row, "email").ok_or_else(malformed)?;
    let start_date = req_text(&row, "start_date").ok_or_else(malformed)?;
    let retention_until = req_text(&row, "retention_until").ok_or_else(malformed)?;
    let consent_evidence = req_text(&row, "consent_evidence").ok_or_else(malformed)?;
    let accepted_evidence = opt_text(&row, "accepted_evidence").map_err(|_| malformed())?;
    let department_id = opt_text(&row, "department_id").map_err(|_| malformed())?;
    let phone = opt_text(&row, "phone").map_err(|_| malformed())?;
    let detail_id = req_text(&row, "id").ok_or_else(malformed)?;
    if detail_id != id
        || status != "open"
        || offer_status != "accepted"
        || source_offer_version != offer_version
        || !email.contains('@')
        || consent_evidence.trim().is_empty()
        || accepted_evidence
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        || !valid_date(&start_date)
        || !valid_date(&retention_until)
    {
        return Err(malformed());
    }
    Ok(HireHandoffDetail {
        id: detail_id,
        company_id: req_text(&row, "company_id").ok_or_else(malformed)?,
        branch_id: req_text(&row, "branch_id").ok_or_else(malformed)?,
        department_id,
        offer_id: req_text(&row, "offer_id").ok_or_else(malformed)?,
        offer_version,
        offer_status,
        source_offer_version,
        application_id: req_text(&row, "application_id").ok_or_else(malformed)?,
        candidate_id: req_text(&row, "candidate_id").ok_or_else(malformed)?,
        candidate_version,
        candidate_status: req_text(&row, "candidate_status").ok_or_else(malformed)?,
        retention_until,
        legal_name: req_text(&row, "legal_name").ok_or_else(malformed)?,
        email,
        phone,
        consent_evidence,
        accepted_evidence,
        currency: offer_currency(&req_text(&row, "currency").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        base_amount_minor,
        start_date,
        job_title: req_text(&row, "job_title").ok_or_else(malformed)?,
        status,
        created_at,
    })
}

fn detail_at(row: &Value, data: Option<&Value>) -> Result<ApplicationDetail, RecruitError> {
    let application = application_of(row)
        .ok_or_else(|| RecruitError::Unavailable("malformed application".into()))?;
    let proposal = match data {
        Some(parent) => proposal_of(parent, &application.id)?,
        None => None,
    };
    let offer = match data {
        Some(parent) => offer_of(parent, &application.id)?,
        None => None,
    };
    let proposal_status = proposal.as_ref().map(|seen| seen.status.clone());
    let history = match data {
        Some(parent) => history_of(parent, &application.id)?,
        None => Vec::new(),
    };
    let handoff = match data {
        Some(parent) => handoff_of(parent, offer.as_ref())?,
        None => None,
    };
    Ok(ApplicationDetail {
        application,
        requisition_id: opt_text(row, "requisition_id")?,
        candidate_email: opt_text(row, "candidate_email")?,
        retention_until: opt_text(row, "retention_until")?,
        owner_eligible: opt_owner_eligible(row)?,
        version: opt_version(row)?,
        can_write: match data {
            Some(parent) => opt_flag(parent, "canWrite")?,
            None => None,
        },
        proposal_status,
        owners: match data {
            Some(parent) => owners_of(parent)?,
            None => Vec::new(),
        },
        proposal,
        offer,
        can_review: match data {
            Some(parent) => opt_flag(parent, "canReview")?,
            None => None,
        },
        actor_id: match data {
            Some(parent) => opt_text(parent, "actorId")?,
            None => None,
        },
        owner_id: opt_text(row, "owner_id")?,
        created_by: opt_text(row, "created_by")?,
        history,
        handoff,
    })
}

fn detail_full(data: &Value) -> Result<ApplicationDetail, RecruitError> {
    let raw = data
        .get("application")
        .ok_or_else(|| RecruitError::Unavailable("missing application".into()))?;
    detail_at(raw, Some(data))
}

fn change_body(
    action: ApplicationAction,
    expected_version: i64,
    reason: &str,
    owner_id: Option<&str>,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    let owner = owner_id.map(str::trim).filter(|owner| !owner.is_empty());
    if action == ApplicationAction::Reassign {
        if owner.is_none() {
            return Err(RecruitError::Invalid("Choose an owner.".into()));
        }
    } else if owner_id.is_some() {
        return Err(RecruitError::Invalid(
            "An owner is only used when reassigning.".into(),
        ));
    }
    let mut body = serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    if let Some(owner) = owner {
        body["ownerId"] = Value::String(owner.to_owned());
    }
    Ok(body.to_string())
}

fn receipt_of(data: &Value, id: &str) -> Result<ApplicationReceipt, RecruitError> {
    let receipt = ApplicationReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed application receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed application receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed application receipt".into()))?,
    };
    if receipt.id != id {
        return Err(RecruitError::Unavailable("application id mismatch".into()));
    }
    if !known_application_status(&receipt.status) {
        return Err(RecruitError::Unavailable(
            "malformed application receipt".into(),
        ));
    }
    Ok(receipt)
}

fn application_change_receipt_of(
    data: &Value,
    id: &str,
    action: ApplicationAction,
    expected_version: i64,
    current_status: &str,
) -> Result<ApplicationReceipt, RecruitError> {
    let receipt = receipt_of(data, id)?;
    let Some(want) = action.target(current_status) else {
        return Err(RecruitError::Unavailable(
            "malformed application receipt".into(),
        ));
    };
    if receipt.status != want || receipt.version != expected_version.saturating_add(1) {
        return Err(RecruitError::Unavailable(
            "malformed application receipt".into(),
        ));
    }
    Ok(receipt)
}

fn proposal_body(
    application_id: &str,
    application_version: i64,
    recommendation: Recommendation,
    score_bps: i64,
    evidence: &str,
) -> Result<String, RecruitError> {
    if application_id.is_empty() || application_id.chars().count() > 200 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    if application_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    if !(0..=10_000).contains(&score_bps) {
        return Err(RecruitError::Invalid(
            "Give a score between 0 and 10000.".into(),
        ));
    }
    let evidence = evidence.trim();
    if !(3..=3000).contains(&evidence.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give interview evidence of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "applicationId": application_id,
        "applicationVersion": application_version,
        "recommendation": recommendation.wire(),
        "scoreBps": score_bps,
        "evidence": evidence,
    })
    .to_string())
}

fn proposal_change_body(
    action: ProposalAction,
    expected_version: i64,
    reason: &str,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn proposal_receipt_of(data: &Value, id: &str) -> Result<ProposalReceipt, RecruitError> {
    let receipt = ProposalReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed proposal receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed proposal receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed proposal receipt".into()))?,
    };
    if receipt.id != id {
        return Err(RecruitError::Unavailable("proposal id mismatch".into()));
    }
    Ok(receipt)
}

fn proposal_create_receipt_of(data: &Value, key: &str) -> Result<ProposalReceipt, RecruitError> {
    let want = format!("talent-proposal-{key}");
    let receipt = proposal_receipt_of(data, &want)?;
    if receipt.status != "submitted" || receipt.version != 1 {
        return Err(RecruitError::Unavailable(
            "malformed proposal receipt".into(),
        ));
    }
    Ok(receipt)
}

fn proposal_review_receipt_of(
    data: &Value,
    proposal_id: &str,
    action: ProposalAction,
    expected_version: i64,
) -> Result<ProposalReceipt, RecruitError> {
    let receipt = proposal_receipt_of(data, proposal_id)?;
    if receipt.status != action.status() || receipt.version != expected_version.saturating_add(1) {
        return Err(RecruitError::Unavailable(
            "malformed proposal receipt".into(),
        ));
    }
    Ok(receipt)
}

fn offer_currency(text: &str) -> Option<String> {
    let text = text.trim();
    (text.len() == 3 && text.bytes().all(|byte| byte.is_ascii_alphabetic()))
        .then(|| text.to_ascii_uppercase())
}

fn offer_amount_minor(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || text.len() > 32 {
        return None;
    }
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || whole.len() > 18
        || fraction.is_some_and(|seen| {
            seen.is_empty() || seen.len() > 2 || !seen.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let fraction: i64 = match fraction {
        None => 0,
        Some(value) if value.len() == 1 => value.parse::<i64>().ok()? * 10,
        Some(value) => value.parse().ok()?,
    };
    let amount = whole.checked_mul(100)?.checked_add(fraction)?;
    (amount <= 9_000_000_000_000_000).then_some(amount)
}

#[allow(clippy::too_many_arguments)]
fn offer_body(
    application_id: &str,
    application_version: i64,
    currency: &str,
    base_amount: &str,
    start_date: &str,
    expires_on: &str,
    terms: &str,
) -> Result<String, RecruitError> {
    if application_id.is_empty() || application_id.chars().count() > 200 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    if application_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    let currency = offer_currency(currency)
        .ok_or_else(|| RecruitError::Invalid("Give a three-letter currency code.".into()))?;
    let base_amount = base_amount.trim();
    if offer_amount_minor(base_amount).is_none() {
        return Err(RecruitError::Invalid(
            "Give the monthly amount as e.g. 45000.50.".into(),
        ));
    }
    let start_date = start_date.trim();
    let expires_on = expires_on.trim();
    if !valid_date(start_date) || !valid_date(expires_on) {
        return Err(RecruitError::Invalid(
            "Give valid start and expiry dates.".into(),
        ));
    }
    if expires_on < start_date {
        return Err(RecruitError::Invalid(
            "Offer expiry must not precede the start date.".into(),
        ));
    }
    let terms = terms.trim();
    if !(3..=3000).contains(&terms.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give offer terms of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "applicationId": application_id,
        "applicationVersion": application_version,
        "currency": currency,
        "baseAmount": base_amount,
        "startDate": start_date,
        "expiresOn": expires_on,
        "terms": terms,
    })
    .to_string())
}

fn offer_change_body(
    action: OfferAction,
    expected_version: i64,
    reason: &str,
    acceptance_evidence: Option<&str>,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    let evidence = acceptance_evidence
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if action == OfferAction::Accept {
        let Some(evidence) = evidence else {
            return Err(RecruitError::Invalid(
                "Record candidate acceptance evidence.".into(),
            ));
        };
        if !(3..=3000).contains(&evidence.chars().count()) {
            return Err(RecruitError::Invalid(
                "Record candidate acceptance evidence.".into(),
            ));
        }
        return Ok(serde_json::json!({
            "action": action.wire(),
            "expectedVersion": expected_version,
            "reason": reason,
            "acceptanceEvidence": evidence,
        })
        .to_string());
    }
    if evidence.is_some() {
        return Err(RecruitError::Invalid(
            "Acceptance evidence is only used when accepting an offer.".into(),
        ));
    }
    Ok(serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn offer_receipt_of(data: &Value, id: &str) -> Result<OfferReceipt, RecruitError> {
    let handoff_id = opt_text(data, "handoffId")
        .map_err(|_| RecruitError::Unavailable("malformed offer receipt".into()))?;
    let receipt = OfferReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed offer receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed offer receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed offer receipt".into()))?,
        handoff_id,
    };
    if receipt.id != id {
        return Err(RecruitError::Unavailable("offer id mismatch".into()));
    }
    Ok(receipt)
}

fn offer_create_receipt_of(data: &Value, key: &str) -> Result<OfferReceipt, RecruitError> {
    let want = format!("talent-offer-{key}");
    let receipt = offer_receipt_of(data, &want)?;
    if receipt.status != "draft" || receipt.version != 1 || receipt.handoff_id.is_some() {
        return Err(RecruitError::Unavailable("malformed offer receipt".into()));
    }
    Ok(receipt)
}

fn offer_change_receipt_of(
    data: &Value,
    offer_id: &str,
    action: OfferAction,
    expected_version: i64,
) -> Result<OfferReceipt, RecruitError> {
    let receipt = offer_receipt_of(data, offer_id)?;
    let handoff_ok = match action {
        OfferAction::Accept => receipt.handoff_id.is_some(),
        _ => receipt.handoff_id.is_none(),
    };
    if receipt.status != action.status()
        || receipt.version != expected_version.saturating_add(1)
        || !handoff_ok
    {
        return Err(RecruitError::Unavailable("malformed offer receipt".into()));
    }
    Ok(receipt)
}

fn requisition_body(
    title: &str,
    openings: i64,
    starts: &str,
    description: &str,
) -> Result<String, RecruitError> {
    let title = title.trim();
    if !(2..=160).contains(&title.chars().count()) || title.chars().any(char::is_control) {
        return Err(RecruitError::Invalid(
            "Give a job title of at least 2 characters.".into(),
        ));
    }
    if !(1..=1000).contains(&openings) {
        return Err(RecruitError::Invalid(
            "Give between 1 and 1000 openings.".into(),
        ));
    }
    let starts = starts.trim();
    if !valid_date(starts) {
        return Err(RecruitError::Invalid(
            "Give a valid target start date.".into(),
        ));
    }
    let description = description.trim();
    if !(3..=3000).contains(&description.chars().count())
        || description.chars().any(char::is_control)
    {
        return Err(RecruitError::Invalid(
            "Give a description of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "jobTitle": title,
        "openings": openings,
        "targetStartDate": starts,
        "description": description,
    })
    .to_string())
}

fn requisition_receipt_of(data: &Value, id: &str) -> Result<RequisitionReceipt, RecruitError> {
    let receipt = RequisitionReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed requisition receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed requisition receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed requisition receipt".into()))?,
    };
    if receipt.id != id {
        return Err(RecruitError::Unavailable("requisition id mismatch".into()));
    }
    Ok(receipt)
}

fn requisition_create_receipt_of(
    data: &Value,
    key: &str,
) -> Result<RequisitionReceipt, RecruitError> {
    let want = format!("talent-req-{key}");
    let receipt = requisition_receipt_of(data, &want)?;
    if receipt.status != "draft" || receipt.version != 1 {
        return Err(RecruitError::Unavailable(
            "malformed requisition receipt".into(),
        ));
    }
    Ok(receipt)
}

fn requisition_change_body(
    action: RequisitionAction,
    expected_version: i64,
    reason: &str,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the requisition before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn requisition_change_receipt_of(
    data: &Value,
    id: &str,
    action: RequisitionAction,
    expected_version: i64,
) -> Result<RequisitionReceipt, RecruitError> {
    let receipt = requisition_receipt_of(data, id)?;
    if receipt.status != action.status()
        || receipt.version != expected_version.saturating_add(1)
    {
        return Err(RecruitError::Unavailable(
            "malformed requisition receipt".into(),
        ));
    }
    Ok(receipt)
}

fn privacy_event_of(row: &Value) -> Option<PrivacyEvent> {
    let version = req_int(row, "candidateVersion").or_else(|| req_int(row, "candidate_version"))?;
    let created_at = req_int(row, "createdAt").or_else(|| req_int(row, "created_at"))?;
    Some(PrivacyEvent {
        id: req_text(row, "id")?,
        action: req_text(row, "action")?,
        candidate_version: version,
        created_at,
    })
}

fn privacy_purchase_of(data: &Value) -> Result<Option<PrivacyPurchase>, RecruitError> {
    match data.get("purchase") {
        None | Some(Value::Null) => Ok(None),
        Some(row @ Value::Object(_)) => {
            let flag = |key: &str| -> Result<bool, RecruitError> {
                row.get(key)
                    .and_then(Value::as_bool)
                    .ok_or_else(|| RecruitError::Unavailable("malformed candidate privacy".into()))
            };
            Ok(Some(PrivacyPurchase {
                new_work: flag("newWork")?,
                settle_existing: flag("settleExisting")?,
                history: flag("history")?,
                revision: req_text(row, "revision")
                    .ok_or_else(|| RecruitError::Unavailable("malformed candidate privacy".into()))?,
            }))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed candidate privacy".into(),
        )),
    }
}

fn privacy_of(data: &Value, id: &str) -> Result<CandidatePrivacy, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed candidate privacy".into());
    let raw = data
        .get("candidate")
        .ok_or_else(|| RecruitError::Unavailable("missing candidate privacy".into()))?;
    if !raw.is_object() {
        return Err(malformed());
    }
    let status = req_text(raw, "status").ok_or_else(malformed)?;
    if !matches!(status.as_str(), "active" | "withdrawn" | "erased") {
        return Err(malformed());
    }
    let version = req_int(raw, "version")
        .filter(|seen| *seen >= 1)
        .ok_or_else(malformed)?;
    let retention_until = req_text(raw, "retentionUntil").ok_or_else(malformed)?;
    if !valid_date(&retention_until) {
        return Err(malformed());
    }
    let privacy_hold = raw
        .get("privacyHold")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let candidate_id = req_text(raw, "id").ok_or_else(malformed)?;
    if candidate_id != id {
        return Err(RecruitError::Unavailable("candidate id mismatch".into()));
    }
    let (can_hold, can_release, can_withdraw, can_erase) = match data.get("actions") {
        None | Some(Value::Null) => (None, None, None, None),
        Some(acts @ Value::Object(_)) => (
            flag_of(acts, "hold").ok_or_else(malformed)?,
            flag_of(acts, "release").ok_or_else(malformed)?,
            flag_of(acts, "withdraw").ok_or_else(malformed)?,
            flag_of(acts, "erase").ok_or_else(malformed)?,
        ),
        Some(_) => return Err(malformed()),
    };
    let rows = match data.get("history") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows.clone(),
        Some(_) => return Err(malformed()),
    };
    if rows.len() > 500 {
        return Err(malformed());
    }
    let mut history = Vec::with_capacity(rows.len());
    let mut previous = 0;
    for row in &rows {
        let event = privacy_event_of(row).ok_or_else(malformed)?;
        if event.candidate_version <= previous
            || event.created_at < 0
            || !matches!(
                event.action.as_str(),
                "hold" | "release" | "withdraw" | "erase"
            )
        {
            return Err(malformed());
        }
        previous = event.candidate_version;
        history.push(event);
    }
    Ok(CandidatePrivacy {
        id: candidate_id,
        status,
        version,
        retention_until,
        privacy_hold,
        can_hold,
        can_release,
        can_withdraw,
        can_erase,
        history,
        purchase: privacy_purchase_of(data)?,
    })
}

fn privacy_change_body(
    action: PrivacyAction,
    expected_version: i64,
    reason: &str,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the candidate before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(8..=2000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a privacy decision reason of at least 8 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn privacy_receipt_of(
    data: &Value,
    id: &str,
    action: PrivacyAction,
    expected_version: i64,
) -> Result<PrivacyReceipt, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed candidate privacy receipt".into());
    let receipt = PrivacyReceipt {
        id: req_text(data, "id").ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_int(data, "version")
            .filter(|seen| *seen >= 1)
            .ok_or_else(malformed)?,
        privacy_hold: match data.get("privacyHold") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(flag)) => Some(*flag),
            Some(_) => return Err(malformed()),
        },
    };
    let state_ok = match action {
        PrivacyAction::Withdraw => receipt.status == "withdrawn",
        PrivacyAction::Erase => receipt.status == "erased" && receipt.privacy_hold == Some(false),
        PrivacyAction::Hold => {
            receipt.privacy_hold == Some(true)
                && matches!(receipt.status.as_str(), "active" | "withdrawn")
        }
        PrivacyAction::Release => {
            receipt.privacy_hold == Some(false)
                && matches!(receipt.status.as_str(), "active" | "withdrawn")
        }
    };
    if receipt.id != id
        || receipt.version != expected_version.saturating_add(1)
        || receipt.privacy_hold.is_none()
        || !state_ok
    {
        return Err(RecruitError::Unavailable(
            "malformed candidate privacy receipt".into(),
        ));
    }
    Ok(receipt)
}

fn candidate_of(row: &Value) -> Option<Candidate> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "active" | "withdrawn" | "erased") {
        return None;
    }
    let version = req_int(row, "version")?;
    let updated_at = req_int(row, "updated_at")?;
    if version < 1 || updated_at < 0 {
        return None;
    }
    let retention_until = req_text(row, "retention_until")?;
    if !valid_date(&retention_until) {
        return None;
    }
    let phone = match row.get("phone") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => return None,
    };
    Some(Candidate {
        id: req_text(row, "id")?,
        name: req_text(row, "legal_name")?,
        email: req_text(row, "email")?,
        phone,
        retention_until,
        status,
        version,
        updated_at,
    })
}

fn people_of(data: &Value) -> Result<Vec<Owner>, RecruitError> {
    match data.get("people") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(rows)) => rows
            .iter()
            .map(|row| {
                let id = req_text(row, "id")
                    .ok_or_else(|| RecruitError::Unavailable("malformed person row".into()))?;
                Ok(Owner {
                    name: req_text(row, "name").unwrap_or_else(|| id.clone()),
                    id,
                })
            })
            .collect(),
        Some(_) => Err(RecruitError::Unavailable("malformed people list".into())),
    }
}

const PURCHASE_CAPABILITIES: [&str; 4] = [
    "recruit.positions",
    "recruit.candidates",
    "recruit.applications",
    "recruit.offers",
];

fn workspace_of(data: &Value) -> Result<Workspace, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed workspace".into());
    let requisitions = rows_of(data, "requisitions", "requisition")?
        .iter()
        .map(|row| {
            requisition_of(row)
                .ok_or_else(|| RecruitError::Unavailable("malformed requisition row".into()))
        })
        .collect::<Result<Vec<Requisition>, RecruitError>>()?;
    let candidates = rows_of(data, "candidates", "candidate")?
        .iter()
        .map(|row| {
            candidate_of(row)
                .ok_or_else(|| RecruitError::Unavailable("malformed candidate row".into()))
        })
        .collect::<Result<Vec<Candidate>, RecruitError>>()?;
    let people = people_of(data)?;
    let (purchases_present, candidate_new_work, application_new_work) =
        match data.get("purchases") {
            None | Some(Value::Null) => (false, false, false),
            Some(controls @ Value::Object(_)) => {
                for key in controls.as_object().map(|o| o.keys()).into_iter().flatten() {
                    if !PURCHASE_CAPABILITIES.contains(&key.as_str()) {
                        return Err(malformed());
                    }
                }
                let new_work = |capability: &str| -> Result<bool, RecruitError> {
                    match controls.get(capability) {
                        None | Some(Value::Null) => Ok(false),
                        Some(row @ Value::Object(_)) => {
                            let revision = req_text(row, "revision").ok_or_else(malformed)?;
                            if revision.chars().count() > 4096 {
                                return Err(malformed());
                            }
                            for flag in ["newWork", "settleExisting", "history"] {
                                row.get(flag)
                                    .and_then(Value::as_bool)
                                    .ok_or_else(malformed)?;
                            }
                            Ok(row
                                .get("newWork")
                                .and_then(Value::as_bool)
                                .unwrap_or(false))
                        }
                        Some(_) => Err(malformed()),
                    }
                };
                (
                    true,
                    new_work("recruit.candidates")?,
                    new_work("recruit.applications")?,
                )
            }
            Some(_) => return Err(malformed()),
        };
    Ok(Workspace {
        requisitions,
        candidates,
        people,
        can_write: opt_flag(data, "canWrite")?,
        purchases_present,
        candidate_new_work,
        application_new_work,
    })
}

fn valid_email(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 320 || value.chars().any(char::is_control) {
        return false;
    }
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if local.is_empty()
        || local.chars().count() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~.".contains(&byte)
        })
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.chars().count() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
        && labels.last().is_some_and(|label| {
            label.chars().count() >= 2 && label.bytes().all(|byte| byte.is_ascii_alphabetic())
        })
}

#[allow(clippy::too_many_arguments)]
fn candidate_body(
    legal_name: &str,
    email: &str,
    phone: Option<&str>,
    consent_evidence: &str,
    retention_until: &str,
) -> Result<String, RecruitError> {
    let legal_name = legal_name.trim();
    if !(2..=200).contains(&legal_name.chars().count())
        || legal_name.chars().any(char::is_control)
    {
        return Err(RecruitError::Invalid(
            "Give the candidate legal name of at least 2 characters.".into(),
        ));
    }
    let email = email.trim();
    if !valid_email(email) {
        return Err(RecruitError::Invalid(
            "Give a valid candidate email address.".into(),
        ));
    }
    let phone = phone.map(str::trim).filter(|value| !value.is_empty());
    if phone.is_some_and(|value| value.chars().count() > 60) {
        return Err(RecruitError::Invalid(
            "Give a phone number of at most 60 characters.".into(),
        ));
    }
    let consent_evidence = consent_evidence.trim();
    if !(3..=2000).contains(&consent_evidence.chars().count())
        || consent_evidence.chars().any(char::is_control)
    {
        return Err(RecruitError::Invalid(
            "Give consent evidence of at least 3 characters.".into(),
        ));
    }
    let retention_until = retention_until.trim();
    if !valid_date(retention_until) {
        return Err(RecruitError::Invalid(
            "Give a valid retention date.".into(),
        ));
    }
    let mut body = serde_json::json!({
        "legalName": legal_name,
        "email": email,
        "consentEvidence": consent_evidence,
        "retentionUntil": retention_until,
    });
    if let Some(phone) = phone {
        body["phone"] = Value::String(phone.to_owned());
    }
    Ok(body.to_string())
}

fn candidate_receipt_of(data: &Value, key: &str) -> Result<CandidateReceipt, RecruitError> {
    let receipt = CandidateReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed candidate receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed candidate receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed candidate receipt".into()))?,
    };
    if receipt.id != format!("talent-candidate-{key}")
        || receipt.status != "active"
        || receipt.version != 1
    {
        return Err(RecruitError::Unavailable("malformed candidate receipt".into()));
    }
    Ok(receipt)
}

fn application_create_body(
    requisition_id: &str,
    requisition_version: i64,
    candidate_id: &str,
    owner_id: &str,
) -> Result<String, RecruitError> {
    for (value, message) in [
        (requisition_id, "Refresh the requisition before continuing."),
        (candidate_id, "Choose a candidate."),
        (owner_id, "Choose an owner."),
    ] {
        if value.is_empty() || value.chars().count() > 200 {
            return Err(RecruitError::Invalid(message.into()));
        }
    }
    if requisition_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the requisition before continuing.".into(),
        ));
    }
    Ok(serde_json::json!({
        "requisitionId": requisition_id,
        "requisitionVersion": requisition_version,
        "candidateId": candidate_id,
        "ownerId": owner_id,
    })
    .to_string())
}

fn application_create_receipt_of(
    data: &Value,
    key: &str,
) -> Result<ApplicationReceipt, RecruitError> {
    let receipt = receipt_of(data, &format!("talent-application-{key}"))?;
    if receipt.status != "applied" || receipt.version != 1 {
        return Err(RecruitError::Unavailable(
            "malformed application receipt".into(),
        ));
    }
    Ok(receipt)
}

fn data_of(body: &str) -> Result<Value, RecruitError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| RecruitError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| RecruitError::Unavailable("missing data envelope".into()))
}

fn rows_of<'a>(data: &'a Value, key: &str, label: &str) -> Result<&'a Vec<Value>, RecruitError> {
    data.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| RecruitError::Unavailable(format!("missing {label} list")))
}

impl<T: Transport + Send + Sync> RecruitPort for HttpRecruitPort<T> {
    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage> {
        Box::pin(async move {
            let reply = self.get("/requisitions")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "requisitions", "requisition")?
                .iter()
                .map(|row| {
                    requisition_of(row).ok_or_else(|| {
                        RecruitError::Unavailable("malformed requisition row".into())
                    })
                })
                .collect::<Result<Vec<Requisition>, RecruitError>>()?;
            Ok(RequisitionPage { items })
        })
    }

    fn get_requisition<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Requisition>> {
        Box::pin(async move {
            check_id(id, "requisition id is required")?;
            let suffix = format!("/requisitions/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_REQUISITION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("requisition")
                .ok_or_else(|| RecruitError::Unavailable("missing requisition".into()))?;
            let req = requisition_of(raw)
                .ok_or_else(|| RecruitError::Unavailable("malformed requisition".into()))?;
            if req.id != id {
                return Err(RecruitError::Unavailable("requisition id mismatch".into()));
            }
            Ok(Some(req))
        })
    }

    fn get_requisition_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RequisitionDetail>> {
        Box::pin(async move {
            check_id(id, "requisition id is required")?;
            let suffix = format!("/requisitions/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_REQUISITION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(requisition_detail_of(&data, id)?))
        })
    }

    fn create_requisition<'a>(
        &'a self,
        title: &'a str,
        openings: i64,
        starts: &'a str,
        description: &'a str,
        key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = requisition_body(title, openings, starts, description)?;
            let reply = self.post("/requisitions", &body, key)?;
            let data = data_of(&reply.body)?;
            requisition_create_receipt_of(&data, key)
        })
    }

    fn change_requisition<'a>(
        &'a self,
        id: &'a str,
        action: RequisitionAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        Box::pin(async move {
            check_id(id, "requisition id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = requisition_change_body(action, expected_version, reason)?;
            let suffix = format!("/requisitions/{}", escape(id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            requisition_change_receipt_of(&data, id, action, expected_version)
        })
    }

    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "applications", "application")?
                .iter()
                .map(|row| {
                    application_of(row).ok_or_else(|| {
                        RecruitError::Unavailable("malformed application row".into())
                    })
                })
                .collect::<Result<Vec<Application>, RecruitError>>()?;
            Ok(ApplicationPage { items })
        })
    }

    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            let suffix = format!("/applications/{}/detail", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_APPLICATION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("application")
                .ok_or_else(|| RecruitError::Unavailable("missing application".into()))?;
            let app = application_of(raw)
                .ok_or_else(|| RecruitError::Unavailable("malformed application".into()))?;
            if app.id != id {
                return Err(RecruitError::Unavailable("application id mismatch".into()));
            }
            Ok(Some(app))
        })
    }

    fn get_application_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ApplicationDetail>> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            let suffix = format!("/applications/{}/detail", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_APPLICATION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let detail = detail_full(&data)?;
            if detail.application.id != id {
                return Err(RecruitError::Unavailable("application id mismatch".into()));
            }
            Ok(Some(detail))
        })
    }

    fn change_application<'a>(
        &'a self,
        id: &'a str,
        action: ApplicationAction,
        expected_version: i64,
        reason: &'a str,
        owner_id: Option<&'a str>,
        current_status: &'a str,
        key: &'a str,
    ) -> Fut<'a, ApplicationReceipt> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = change_body(action, expected_version, reason, owner_id)?;
            let suffix = format!("/applications/{}", escape(id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            application_change_receipt_of(&data, id, action, expected_version, current_status)
        })
    }

    fn create_proposal<'a>(
        &'a self,
        application_id: &'a str,
        application_version: i64,
        recommendation: Recommendation,
        score_bps: i64,
        evidence: &'a str,
        key: &'a str,
    ) -> Fut<'a, ProposalReceipt> {
        Box::pin(async move {
            check_id(application_id, "application id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = proposal_body(
                application_id,
                application_version,
                recommendation,
                score_bps,
                evidence,
            )?;
            let reply = self.post("/proposals", &body, key)?;
            let data = data_of(&reply.body)?;
            proposal_create_receipt_of(&data, key)
        })
    }

    fn change_proposal<'a>(
        &'a self,
        proposal_id: &'a str,
        action: ProposalAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ProposalReceipt> {
        Box::pin(async move {
            check_id(proposal_id, "proposal id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = proposal_change_body(action, expected_version, reason)?;
            let suffix = format!("/proposals/{}", escape(proposal_id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            proposal_review_receipt_of(&data, proposal_id, action, expected_version)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_offer<'a>(
        &'a self,
        application_id: &'a str,
        application_version: i64,
        currency: &'a str,
        base_amount: &'a str,
        start_date: &'a str,
        expires_on: &'a str,
        terms: &'a str,
        key: &'a str,
    ) -> Fut<'a, OfferReceipt> {
        Box::pin(async move {
            check_id(application_id, "application id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = offer_body(
                application_id,
                application_version,
                currency,
                base_amount,
                start_date,
                expires_on,
                terms,
            )?;
            let reply = self.post("/offers", &body, key)?;
            let data = data_of(&reply.body)?;
            offer_create_receipt_of(&data, key)
        })
    }

    fn change_offer<'a>(
        &'a self,
        offer_id: &'a str,
        action: OfferAction,
        expected_version: i64,
        reason: &'a str,
        acceptance_evidence: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, OfferReceipt> {
        Box::pin(async move {
            check_id(offer_id, "offer id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = offer_change_body(action, expected_version, reason, acceptance_evidence)?;
            let suffix = format!("/offers/{}", escape(offer_id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            offer_change_receipt_of(&data, offer_id, action, expected_version)
        })
    }

    fn get_candidate<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Candidate>> {
        Box::pin(async move {
            check_id(id, "candidate id is required")?;
            let workspace = self.get_workspace().await?;
            Ok(workspace
                .candidates
                .into_iter()
                .find(|candidate| candidate.id == id))
        })
    }

    fn get_candidate_privacy<'a>(&'a self, id: &'a str) -> Fut<'a, Option<CandidatePrivacy>> {
        Box::pin(async move {
            check_id(id, "candidate id is required")?;
            let suffix = format!("/candidates/{}/privacy", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["CANDIDATE_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(privacy_of(&data, id)?))
        })
    }

    fn change_candidate_privacy<'a>(
        &'a self,
        id: &'a str,
        action: PrivacyAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PrivacyReceipt> {
        Box::pin(async move {
            check_id(id, "candidate id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = privacy_change_body(action, expected_version, reason)?;
            let suffix = format!("/candidates/{}/privacy", escape(id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            privacy_receipt_of(&data, id, action, expected_version)
        })
    }

    fn get_workspace<'a>(&'a self) -> Fut<'a, Workspace> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            workspace_of(&data)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_candidate<'a>(
        &'a self,
        legal_name: &'a str,
        email: &'a str,
        phone: Option<&'a str>,
        consent_evidence: &'a str,
        retention_until: &'a str,
        key: &'a str,
    ) -> Fut<'a, CandidateReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = candidate_body(
                legal_name,
                email,
                phone,
                consent_evidence,
                retention_until,
            )?;
            let reply = self.post("/candidates", &body, key)?;
            let data = data_of(&reply.body)?;
            candidate_receipt_of(&data, key)
        })
    }

    fn create_application<'a>(
        &'a self,
        requisition_id: &'a str,
        requisition_version: i64,
        candidate_id: &'a str,
        owner_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, ApplicationReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body =
                application_create_body(requisition_id, requisition_version, candidate_id, owner_id)?;
            let reply = self.post("/applications", &body, key)?;
            let data = data_of(&reply.body)?;
            application_create_receipt_of(&data, key)
        })
    }

    fn list_hire_handoffs<'a>(&'a self) -> Fut<'a, Vec<HireHandoffQueueRow>> {
        Box::pin(async move {
            let reply = self.get("/hire-handoffs")?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(&data, "handoffs", "hire handoff")?;
            rows.iter()
                .map(hire_handoff_queue_row_of)
                .collect::<Option<Vec<HireHandoffQueueRow>>>()
                .ok_or_else(|| {
                    RecruitError::Unavailable("malformed hire handoff queue".into())
                })
        })
    }

    fn get_hire_handoff<'a>(&'a self, id: &'a str) -> Fut<'a, Option<HireHandoffDetail>> {
        Box::pin(async move {
            check_id(id, "hire handoff id is required")?;
            let suffix = format!("/hire-handoffs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["HIRE_HANDOFF_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(hire_handoff_detail_of(&data, id)?))
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        ApplicationAction, OfferAction, PrivacyAction, ProposalAction, Recommendation,
        RecruitError, RequisitionAction, application_create_body, application_create_receipt_of,
        candidate_body, candidate_receipt_of, change_body, detail_full,
        hire_handoff_detail_of, hire_handoff_queue_row_of, offer_body,
        offer_change_body, offer_change_receipt_of, offer_create_receipt_of, privacy_change_body,
        privacy_of, privacy_receipt_of, proposal_body, proposal_change_body,
        proposal_create_receipt_of, proposal_review_receipt_of, application_change_receipt_of,
        receipt_of, requisition_body, requisition_change_body, requisition_change_receipt_of,
        requisition_create_receipt_of, requisition_detail_of, requisition_of, valid_command_key,
        workspace_of,
    };

    #[test]
    fn detail_parses_proven_aliases() {
        let row = json!({
            "id": "app1",
            "job_title": "Engineer",
            "candidate_name": "Jane Doe",
            "status": "interview",
            "requisition_id": "req1",
            "candidate_email": "jane@example.test",
            "retention_until": "2028-01-01",
            "owner_eligible": 1
        });
        let detail = detail_full(&json!({"application": row})).expect("detail");
        assert_eq!(detail.application.id, "app1");
        assert_eq!(detail.requisition_id.as_deref(), Some("req1"));
        assert_eq!(detail.candidate_email.as_deref(), Some("jane@example.test"));
        assert_eq!(detail.retention_until.as_deref(), Some("2028-01-01"));
        assert_eq!(detail.owner_eligible, Some(true));
    }

    #[test]
    fn detail_accepts_bool_and_missing_aliases() {
        let row = json!({
            "id": "app1",
            "job_title": "Engineer",
            "candidate_name": "Jane Doe",
            "status": "applied",
            "owner_eligible": false
        });
        let detail = detail_full(&json!({"application": row})).expect("detail");
        assert_eq!(detail.owner_eligible, Some(false));
        assert_eq!(detail.requisition_id, None);
    }

    #[test]
    fn detail_rejects_malformed_aliases() {
        for row in [
            json!({"id":"a1","job_title":"E","candidate_name":"J","status":"applied","owner_eligible":2}),
            json!({"id":"a1","job_title":"E","candidate_name":"J","status":"applied","candidate_email":7}),
        ] {
            assert!(
                detail_full(&json!({"application": row})).is_err(),
                "row: {row}"
            );
        }
    }

    #[test]
    fn detail_full_parses_write_facts() {
        let data = json!({
            "application": {
                "id": "app1",
                "job_title": "Engineer",
                "candidate_name": "Jane Doe",
                "status": "interview",
                "version": 4,
                "owner_eligible": 0
            },
            "proposal": {
                "id": "talent-proposal-1",
                "application_id": "app1",
                "recommendation": "hire",
                "score_bps": 8750,
                "evidence": "Strong interview evidence",
                "status": "accepted",
                "submitted_by": "user-1",
                "version": 2
            },
            "owners": [{"id": "user-2", "name": "Recruiter"}],
            "canWrite": true
        });
        let detail = detail_full(&data).expect("full detail");
        assert_eq!(detail.version, Some(4));
        assert_eq!(detail.can_write, Some(true));
        assert_eq!(detail.proposal_status.as_deref(), Some("accepted"));
        assert_eq!(detail.owners.len(), 1);
        assert_eq!(detail.owners[0].id, "user-2");
        assert_eq!(detail.owner_eligible, Some(false));
        let proposal = detail.proposal.expect("proposal");
        assert_eq!(proposal.id, "talent-proposal-1");
        assert_eq!(proposal.recommendation, "hire");
        assert_eq!(proposal.score_bps, 8750);
        assert_eq!(proposal.submitted_by.as_deref(), Some("user-1"));
        assert_eq!(proposal.version, 2);
    }

    #[test]
    fn detail_full_fails_closed_on_malformed_write_facts() {
        for data in [
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied","version":0}}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied"}, "canWrite": "yes"}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied"}, "owners": [{"name": "No Id"}]}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied"}, "proposal": "accepted"}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"}, "proposal": {"id":"p1","recommendation":"maybe","score_bps":1,"evidence":"Evidence","status":"submitted","version":1}}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"}, "proposal": {"id":"p1","application_id":"other","recommendation":"hire","score_bps":1,"evidence":"Evidence","status":"submitted","version":1}}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"}, "proposal": {"id":"p1","recommendation":"hire","score_bps":10001,"evidence":"Evidence","status":"submitted","version":1}}),
        ] {
            assert!(detail_full(&data).is_err(), "data: {data}");
        }
    }

    #[test]
    fn change_body_matches_owner_contract() {
        let body: Value = serde_json::from_str(
            &change_body(ApplicationAction::Interview, 3, "  Ready to talk  ", None).expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "interview");
        assert_eq!(body["expectedVersion"], 3);
        assert_eq!(body["reason"], "Ready to talk");
        assert!(body.get("ownerId").is_none());
        let body: Value = serde_json::from_str(
            &change_body(
                ApplicationAction::Reassign,
                3,
                "Owner left the company",
                Some("user-2"),
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "reassign");
        assert_eq!(body["ownerId"], "user-2");
    }

    #[test]
    fn change_body_rejects_invalid_input() {
        assert!(change_body(ApplicationAction::Interview, 0, "Valid reason", None).is_err());
        assert!(change_body(ApplicationAction::Interview, 1, "no", None).is_err());
        assert!(change_body(ApplicationAction::Reassign, 1, "Valid reason", None).is_err());
        assert!(
            change_body(
                ApplicationAction::Withdraw,
                1,
                "Valid reason",
                Some("user-2")
            )
            .is_err()
        );
    }

    #[test]
    fn receipt_parses_and_checks_id() {
        let data = json!({"id": "app1", "status": "interview", "version": 5});
        let receipt = receipt_of(&data, "app1").expect("receipt");
        assert_eq!(receipt.status, "interview");
        assert_eq!(receipt.version, 5);
        assert!(receipt_of(&data, "app2").is_err());
        assert!(
            receipt_of(
                &json!({"id": "app1", "status": "interview", "version": 0}),
                "app1"
            )
            .is_err()
        );
    }

    #[test]
    fn application_change_receipt_binds_version() {
        let data = json!({"id": "app1", "status": "interview", "version": 5});
        let receipt =
            application_change_receipt_of(&data, "app1", ApplicationAction::Interview, 4, "applied")
                .expect("receipt");
        assert_eq!(receipt.version, 5);
        for version in [3, 4, 6] {
            let seen = json!({"id": "app1", "status": "interview", "version": version});
            assert!(
                matches!(
                    application_change_receipt_of(
                        &seen,
                        "app1",
                        ApplicationAction::Interview,
                        4,
                        "applied"
                    ),
                    Err(RecruitError::Unavailable(_))
                ),
                "{version}"
            );
        }
        assert!(
            application_change_receipt_of(&data, "app2", ApplicationAction::Interview, 4, "applied")
                .is_err()
        );
    }

    #[test]
    fn application_change_receipt_binds_target_status() {
        for (action, current, want) in [
            (ApplicationAction::Interview, "applied", "interview"),
            (ApplicationAction::Select, "interview", "selected"),
            (ApplicationAction::Reject, "applied", "rejected"),
            (ApplicationAction::Withdraw, "selected", "withdrawn"),
            (ApplicationAction::Reassign, "applied", "applied"),
            (ApplicationAction::Reassign, "offered", "offered"),
        ] {
            let data = json!({"id": "app1", "status": want, "version": 5});
            let receipt =
                application_change_receipt_of(&data, "app1", action, 4, current).expect("receipt");
            assert_eq!(receipt.status, want, "{action:?} from {current}");
            for stale in ["applied", "interview", "selected", "offered", "accepted", "rejected", "withdrawn"] {
                if stale == want {
                    continue;
                }
                let seen = json!({"id": "app1", "status": stale, "version": 5});
                assert!(
                    application_change_receipt_of(&seen, "app1", action, 4, current).is_err(),
                    "{action:?} from {current} accepted {stale}"
                );
            }
        }
        let unknown_current = json!({"id": "app1", "status": "applied", "version": 5});
        assert!(
            application_change_receipt_of(
                &unknown_current,
                "app1",
                ApplicationAction::Reassign,
                4,
                "mystery"
            )
            .is_err()
        );
    }

    #[test]
    fn receipt_rejects_unknown_status() {
        for status in ["mystery", "pending", "draft", "submitted", ""] {
            let data = json!({"id": "app1", "status": status, "version": 5});
            assert!(receipt_of(&data, "app1").is_err(), "status: {status}");
            assert!(
                application_change_receipt_of(
                    &data,
                    "app1",
                    ApplicationAction::Interview,
                    4,
                    "applied"
                )
                .is_err(),
                "status: {status}"
            );
        }
        for status in ["applied", "interview", "selected", "offered", "accepted", "rejected", "withdrawn"] {
            let data = json!({"id": "app1", "status": status, "version": 5});
            assert!(receipt_of(&data, "app1").is_ok(), "status: {status}");
        }
    }

    #[test]
    fn detail_rejects_proposal_and_offer_without_application_id() {
        assert!(
            detail_full(&json!({
                "application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"},
                "proposal": {"id":"p1","recommendation":"hire","score_bps":1,"evidence":"Evidence","status":"submitted","version":1}
            }))
            .is_err()
        );
        assert!(
            detail_full(&json!({
                "application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"},
                "proposal": {"id":"p1","application_id":null,"recommendation":"hire","score_bps":1,"evidence":"Evidence","status":"submitted","version":1}
            }))
            .is_err()
        );
        assert!(
            detail_full(&json!({
                "application": {"id":"a1","job_title":"E","candidate_name":"J","status":"selected"},
                "offer": {"id":"o1","application_version":1,"currency":"THB","base_amount_minor":100,"start_date":"2026-11-25","expires_on":"2026-12-01","terms":"Twelve-month contract","status":"draft","version":1}
            }))
            .is_err()
        );
        assert!(
            detail_full(&json!({
                "application": {"id":"a1","job_title":"E","candidate_name":"J","status":"selected"},
                "offer": {"id":"o1","application_id":null,"application_version":1,"currency":"THB","base_amount_minor":100,"start_date":"2026-11-25","expires_on":"2026-12-01","terms":"Twelve-month contract","status":"draft","version":1}
            }))
            .is_err()
        );
    }

    #[test]
    fn proposal_bodies_match_owner_contract() {
        let body: Value = serde_json::from_str(
            &proposal_body(
                "app1",
                4,
                Recommendation::Hire,
                8750,
                "  Strong interview evidence  ",
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["applicationId"], "app1");
        assert_eq!(body["applicationVersion"], 4);
        assert_eq!(body["recommendation"], "hire");
        assert_eq!(body["scoreBps"], 8750);
        assert_eq!(body["evidence"], "Strong interview evidence");
        assert!(proposal_body("app1", 0, Recommendation::Hire, 1, "Valid evidence").is_err());
        assert!(proposal_body("app1", 1, Recommendation::Hire, 10001, "Valid evidence").is_err());
        assert!(proposal_body("app1", 1, Recommendation::Hold, 10, "no").is_err());
        let body: Value = serde_json::from_str(
            &proposal_change_body(ProposalAction::Accept, 2, "  Panel agrees  ").expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "accept-proposal");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["reason"], "Panel agrees");
        assert!(proposal_change_body(ProposalAction::Reject, 0, "Valid reason").is_err());
        assert!(proposal_change_body(ProposalAction::Reject, 1, "no").is_err());
    }

    #[test]
    fn proposal_receipts_are_id_checked() {
        let created = proposal_create_receipt_of(
            &json!({"id":"talent-proposal-k1","status":"submitted","version":1}),
            "k1",
        )
        .expect("create receipt");
        assert_eq!(created.version, 1);
        assert!(
            proposal_create_receipt_of(
                &json!({"id":"talent-proposal-other","status":"submitted","version":1}),
                "k1"
            )
            .is_err()
        );
        assert!(
            proposal_create_receipt_of(
                &json!({"id":"talent-proposal-k1","status":"accepted","version":1}),
                "k1"
            )
            .is_err()
        );
        let reviewed = proposal_review_receipt_of(
            &json!({"id":"p1","status":"accepted","version":3}),
            "p1",
            ProposalAction::Accept,
            2,
        )
        .expect("review receipt");
        assert_eq!(reviewed.status, "accepted");
        assert!(
            proposal_review_receipt_of(
                &json!({"id":"p1","status":"accepted","version":2}),
                "p1",
                ProposalAction::Accept,
                2,
            )
            .is_err()
        );
        assert!(
            proposal_review_receipt_of(
                &json!({"id":"p2","status":"accepted","version":3}),
                "p1",
                ProposalAction::Accept,
                2,
            )
            .is_err()
        );
    }

    #[test]
    fn requisition_body_matches_owner_contract() {
        let body = requisition_body(
            "  Service specialist  ",
            2,
            "2026-11-01",
            "  Serve customer cases.  ",
        )
        .expect("valid requisition body");
        let parsed: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(
            parsed,
            json!({
                "jobTitle": "Service specialist",
                "openings": 2,
                "targetStartDate": "2026-11-01",
                "description": "Serve customer cases."
            })
        );
    }

    #[test]
    fn requisition_body_rejects_invalid_input() {
        for (title, openings, starts, description) in [
            ("A", 1, "2026-11-01", "Serve customer cases."),
            (
                "Service specialist",
                0,
                "2026-11-01",
                "Serve customer cases.",
            ),
            (
                "Service specialist",
                1001,
                "2026-11-01",
                "Serve customer cases.",
            ),
            (
                "Service specialist",
                1,
                "2026-02-29",
                "Serve customer cases.",
            ),
            ("Service specialist", 1, "2026-11-01", "No"),
            ("Bad\ttitle", 1, "2026-11-01", "Serve customer cases."),
        ] {
            let error = requisition_body(title, openings, starts, description)
                .expect_err("invalid requisition body");
            assert!(matches!(error, RecruitError::Invalid(_)), "{error}");
        }
    }

    #[test]
    fn requisition_create_receipt_checks_key_status_and_version() {
        let good = json!({"id": "talent-req-k1", "status": "draft", "version": 1});
        let receipt = requisition_create_receipt_of(&good, "k1").expect("receipt");
        assert_eq!(receipt.id, "talent-req-k1");
        assert_eq!(receipt.status, "draft");
        assert_eq!(receipt.version, 1);
        for row in [
            json!({"id": "talent-req-other", "status": "draft", "version": 1}),
            json!({"id": "talent-req-k1", "status": "open", "version": 1}),
            json!({"id": "talent-req-k1", "status": "draft", "version": 2}),
            json!({"id": "talent-req-k1", "status": "draft", "version": 0}),
        ] {
            let error = requisition_create_receipt_of(&row, "k1").expect_err("bad receipt");
            assert!(matches!(error, RecruitError::Unavailable(_)), "{error}");
        }
    }

    #[test]
    fn requisition_change_body_matches_owner_contract() {
        for (action, wire) in [
            (RequisitionAction::Approve, "approve"),
            (RequisitionAction::Reject, "reject"),
            (RequisitionAction::Open, "open"),
            (RequisitionAction::Close, "close"),
            (RequisitionAction::Cancel, "cancel"),
        ] {
            let body: Value = serde_json::from_str(
                &requisition_change_body(action, 3, "  Independent review complete  ")
                    .expect("body"),
            )
            .expect("json");
            assert_eq!(body["action"], wire);
            assert_eq!(body["expectedVersion"], 3);
            assert_eq!(body["reason"], "Independent review complete");
        }
        assert!(requisition_change_body(RequisitionAction::Approve, 0, "Valid reason").is_err());
        assert!(requisition_change_body(RequisitionAction::Approve, 1, "no").is_err());
        assert!(requisition_change_body(RequisitionAction::Approve, 1, "   ").is_err());
    }

    #[test]
    fn requisition_change_receipt_checks_status_and_version() {
        let receipt = requisition_change_receipt_of(
            &json!({"id": "req1", "status": "approved", "version": 3}),
            "req1",
            RequisitionAction::Approve,
            2,
        )
        .expect("receipt");
        assert_eq!(receipt.status, "approved");
        assert_eq!(receipt.version, 3);
        for row in [
            json!({"id": "req2", "status": "approved", "version": 3}),
            json!({"id": "req1", "status": "open", "version": 3}),
            json!({"id": "req1", "status": "approved", "version": 2}),
            json!({"id": "req1", "status": "approved", "version": 4}),
            json!({"id": "req1", "status": "approved", "version": 0}),
        ] {
            let error = requisition_change_receipt_of(&row, "req1", RequisitionAction::Approve, 2)
                .expect_err("bad receipt");
            assert!(matches!(error, RecruitError::Unavailable(_)), "{error}");
        }
    }

    #[test]
    fn requisition_row_parses_gate_facts_and_fails_closed() {
        let row = json!({
            "id": "req1",
            "job_title": "Engineer",
            "openings": 2,
            "target_start_date": "2027-01-15",
            "status": "draft",
            "version": 1,
            "created_by": "user-1",
            "canApprove": true,
            "canReject": true,
            "canOpen": false,
            "canClose": false,
            "canCancel": true
        });
        let req = requisition_of(&row).expect("requisition");
        assert_eq!(req.created_by.as_deref(), Some("user-1"));
        assert_eq!(req.can_approve, Some(true));
        assert_eq!(req.can_reject, Some(true));
        assert_eq!(req.can_open, Some(false));
        assert_eq!(req.can_close, Some(false));
        assert_eq!(req.can_cancel, Some(true));
        let bare = requisition_of(
            &json!({"id":"req1","job_title":"Engineer","openings":2,"target_start_date":"2027-01-15","status":"draft","version":1}),
        )
        .expect("bare requisition");
        assert_eq!(bare.created_by, None);
        assert_eq!(bare.can_approve, None);
        assert_eq!(bare.can_cancel, None);
        for patch in [
            json!({"canApprove": "yes"}),
            json!({"canOpen": 1}),
            json!({"created_by": 7}),
        ] {
            let mut seen = row.clone();
            seen.as_object_mut().expect("object").extend(
                patch
                    .as_object()
                    .expect("object")
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
            assert!(requisition_of(&seen).is_none(), "row: {seen}");
        }
    }

    #[test]
    fn requisition_detail_parses_events_in_order() {
        let data = json!({
            "requisition": {
                "id": "req1",
                "job_title": "Engineer",
                "openings": 2,
                "target_start_date": "2027-01-15",
                "status": "approved",
                "version": 2,
                "created_by": "user-1"
            },
            "events": [
                {"version": 1, "action": "create", "actor_id": "user-1", "reason": "Headcount opened", "status": "draft", "created_at": 10},
                {"version": 2, "action": "approve", "actor_id": "user-2", "reason": "Independent review complete", "status": "approved", "created_at": 20}
            ]
        });
        let detail = requisition_detail_of(&data, "req1").expect("detail");
        assert_eq!(detail.requisition.id, "req1");
        assert_eq!(detail.requisition.version, 2);
        assert_eq!(detail.events.len(), 2);
        assert_eq!(detail.events[0].action, "create");
        assert_eq!(detail.events[0].actor_id, "user-1");
        assert_eq!(detail.events[1].action, "approve");
        assert_eq!(detail.events[1].status, "approved");
        assert_eq!(detail.events[1].created_at, 20);
        let empty = requisition_detail_of(
            &json!({"requisition": data["requisition"], "events": []}),
            "req1",
        )
        .expect("empty events detail");
        assert!(empty.events.is_empty());
    }

    #[test]
    fn requisition_detail_fails_closed_on_malformed_events() {
        let requisition = json!({
            "id": "req1",
            "job_title": "Engineer",
            "openings": 2,
            "target_start_date": "2027-01-15",
            "status": "approved",
            "version": 2
        });
        let event = |patch: Value| {
            let mut row = json!({
                "version": 1,
                "action": "create",
                "actor_id": "user-1",
                "reason": "Headcount opened",
                "status": "draft",
                "created_at": 10
            });
            row.as_object_mut()
                .expect("object")
                .extend(patch.as_object().expect("object").clone());
            row
        };
        let payloads = [
            json!({"requisition": requisition}),
            json!({"requisition": requisition, "events": {}}),
            json!({"requisition": requisition, "events": [event(json!({"version": 0}))]}),
            json!({"requisition": requisition, "events": [event(json!({"version": 1_000_001}))]}),
            json!({"requisition": requisition, "events": [event(json!({})), event(json!({"version": 1}))]}),
            json!({"requisition": requisition, "events": [event(json!({"action": "  "}))]}),
            json!({"requisition": requisition, "events": [event(json!({"action": "a".repeat(201)}))]}),
            json!({"requisition": requisition, "events": [event(json!({"actor_id": ""}))]}),
            json!({"requisition": requisition, "events": [event(json!({"reason": " "}))]}),
            json!({"requisition": requisition, "events": [event(json!({"reason": "a".repeat(3001)}))]}),
            json!({"requisition": requisition, "events": [event(json!({"status": ""}))]}),
            json!({"requisition": requisition, "events": [event(json!({"created_at": -1}))]}),
            json!({"requisition": requisition, "events": [event(json!({"version": "1"}))]}),
        ];
        for payload in payloads {
            let err = requisition_detail_of(&payload, "req1").expect_err("malformed detail");
            assert!(
                matches!(err, RecruitError::Unavailable(_)),
                "payload: {payload}"
            );
        }
        let other = json!({"requisition": requisition, "events": []});
        assert_eq!(
            requisition_detail_of(&other, "req-other").expect_err("id mismatch"),
            RecruitError::Unavailable("requisition id mismatch".into())
        );
    }

    #[test]
    fn key_bounds_match_owner_contract() {
        assert!(valid_command_key("rec:app1:3:1"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("bad key with spaces"));
        assert!(!valid_command_key(&"a".repeat(181)));
    }

    #[test]
    fn detail_full_parses_offer() {
        let data = json!({
            "application": {
                "id": "app1",
                "job_title": "Engineer",
                "candidate_name": "Jane Doe",
                "status": "selected",
                "version": 4,
                "owner_eligible": 1
            },
            "proposal": {
                "id": "talent-proposal-1",
                "application_id": "app1",
                "recommendation": "hire",
                "score_bps": 8750,
                "evidence": "Strong interview evidence",
                "status": "accepted",
                "submitted_by": "user-1",
                "version": 2
            },
            "offer": {
                "id": "talent-offer-1",
                "application_id": "app1",
                "application_version": 4,
                "currency": "THB",
                "base_amount_minor": 4500050,
                "start_date": "2026-11-25",
                "expires_on": "2026-12-01",
                "terms": "Twelve-month contract",
                "status": "draft",
                "created_by": "user-1",
                "approved_by": null,
                "accepted_evidence": null,
                "version": 1
            },
            "canWrite": true,
            "canReview": true,
            "actorId": "user-2"
        });
        let detail = detail_full(&data).expect("full detail");
        let offer = detail.offer.expect("offer");
        assert_eq!(offer.id, "talent-offer-1");
        assert_eq!(offer.application_id.as_deref(), Some("app1"));
        assert_eq!(offer.application_version, 4);
        assert_eq!(offer.currency, "THB");
        assert_eq!(offer.base_amount_minor, 4500050);
        assert_eq!(offer.start_date, "2026-11-25");
        assert_eq!(offer.expires_on, "2026-12-01");
        assert_eq!(offer.terms, "Twelve-month contract");
        assert_eq!(offer.status, "draft");
        assert_eq!(offer.created_by.as_deref(), Some("user-1"));
        assert_eq!(offer.approved_by, None);
        assert_eq!(offer.accepted_evidence, None);
        assert_eq!(offer.version, 1);
    }

    #[test]
    fn detail_full_fails_closed_on_malformed_offer() {
        let app =
            json!({"id":"a1","job_title":"E","candidate_name":"J","status":"selected","version":4});
        let base = json!({
            "id": "talent-offer-1",
            "application_id": "a1",
            "application_version": 4,
            "currency": "THB",
            "base_amount_minor": 100,
            "start_date": "2026-11-25",
            "expires_on": "2026-12-01",
            "terms": "Twelve-month contract",
            "status": "draft",
            "version": 1
        });
        for patch in [
            json!({"application_id": "other"}),
            json!({"status": "pending"}),
            json!({"currency": "TH"}),
            json!({"currency": "T1B"}),
            json!({"base_amount_minor": -1}),
            json!({"application_version": 0}),
            json!({"version": 0}),
            json!({"start_date": "2026-02-30"}),
            json!({"expires_on": "2026-11-01"}),
            json!({"terms": ""}),
        ] {
            let mut offer = base.clone();
            offer.as_object_mut().expect("object").extend(
                patch
                    .as_object()
                    .expect("object")
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
            let data = json!({"application": app, "offer": offer});
            assert!(detail_full(&data).is_err(), "data: {data}");
        }
        let data = json!({"application": app, "offer": "draft"});
        assert!(detail_full(&data).is_err(), "data: {data}");
    }

    #[test]
    fn offer_bodies_match_owner_contract() {
        let body: Value = serde_json::from_str(
            &offer_body(
                "app1",
                4,
                " thb ",
                " 45000.50 ",
                "2026-11-25",
                "2026-12-01",
                "  Twelve-month contract  ",
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["applicationId"], "app1");
        assert_eq!(body["applicationVersion"], 4);
        assert_eq!(body["currency"], "THB");
        assert_eq!(body["baseAmount"], "45000.50");
        assert_eq!(body["startDate"], "2026-11-25");
        assert_eq!(body["expiresOn"], "2026-12-01");
        assert_eq!(body["terms"], "Twelve-month contract");
        assert!(
            offer_body(
                "app1",
                0,
                "THB",
                "1.00",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "TH",
                "1.00",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "T1B",
                "1.00",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "45.005",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "-5",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "90000000000000.01",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "1.00",
                "2026-02-30",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "1.00",
                "2026-12-01",
                "2026-11-25",
                "Valid terms"
            )
            .is_err()
        );
        assert!(offer_body("app1", 1, "THB", "1.00", "2026-11-25", "2026-12-01", "no").is_err());
        let body: Value = serde_json::from_str(
            &offer_change_body(OfferAction::Send, 2, "  Send the approved offer  ", None)
                .expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "send");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["reason"], "Send the approved offer");
        assert!(body.get("acceptanceEvidence").is_none());
        let body: Value = serde_json::from_str(
            &offer_change_body(
                OfferAction::Accept,
                3,
                "Candidate accepted by signed letter",
                Some("  Signed letter received  "),
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "accept-offer");
        assert_eq!(body["acceptanceEvidence"], "Signed letter received");
        assert!(offer_change_body(OfferAction::Accept, 3, "Valid reason", None).is_err());
        assert!(offer_change_body(OfferAction::Accept, 3, "Valid reason", Some("no")).is_err());
        assert!(
            offer_change_body(
                OfferAction::Approve,
                1,
                "Valid reason",
                Some("Some evidence")
            )
            .is_err()
        );
        assert!(offer_change_body(OfferAction::Send, 0, "Valid reason", None).is_err());
        assert!(offer_change_body(OfferAction::Send, 1, "no", None).is_err());
    }

    #[test]
    fn offer_receipts_are_id_checked() {
        let created = offer_create_receipt_of(
            &json!({"id":"talent-offer-k1","status":"draft","version":1}),
            "k1",
        )
        .expect("create receipt");
        assert_eq!(created.version, 1);
        assert_eq!(created.handoff_id, None);
        assert!(
            offer_create_receipt_of(
                &json!({"id":"talent-offer-other","status":"draft","version":1}),
                "k1"
            )
            .is_err()
        );
        assert!(
            offer_create_receipt_of(
                &json!({"id":"talent-offer-k1","status":"approved","version":1}),
                "k1"
            )
            .is_err()
        );
        assert!(
            offer_create_receipt_of(
                &json!({"id":"talent-offer-k1","status":"draft","version":1,"handoffId":"talent-hire-k1"}),
                "k1"
            )
            .is_err()
        );
        let sent = offer_change_receipt_of(
            &json!({"id":"talent-offer-1","status":"sent","version":3}),
            "talent-offer-1",
            OfferAction::Send,
            2,
        )
        .expect("change receipt");
        assert_eq!(sent.status, "sent");
        let accepted = offer_change_receipt_of(
            &json!({"id":"talent-offer-1","status":"accepted","version":4,"handoffId":"talent-hire-k2"}),
            "talent-offer-1",
            OfferAction::Accept,
            3,
        )
        .expect("accept receipt");
        assert_eq!(accepted.handoff_id.as_deref(), Some("talent-hire-k2"));
        assert!(
            offer_change_receipt_of(
                &json!({"id":"talent-offer-1","status":"accepted","version":4}),
                "talent-offer-1",
                OfferAction::Accept,
                3
            )
            .is_err()
        );
        assert!(
            offer_change_receipt_of(
                &json!({"id":"talent-offer-1","status":"sent","version":2}),
                "talent-offer-1",
                OfferAction::Send,
                2
            )
            .is_err()
        );
        assert!(
            offer_change_receipt_of(
                &json!({"id":"talent-offer-2","status":"sent","version":3}),
                "talent-offer-1",
                OfferAction::Send,
                2
            )
            .is_err()
        );
    }

    #[test]
    fn privacy_view_parses_actions_history_and_purchase() {
        let data = json!({
            "candidate": {"id": "cand1", "status": "active", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": true},
            "actions": {"hold": false, "release": true, "withdraw": true, "erase": false},
            "history": [
                {"id": "ev1", "action": "hold", "candidateVersion": 1, "createdAt": 100},
                {"id": "ev2", "action": "withdraw", "candidate_version": 2, "created_at": 200}
            ],
            "purchase": {"newWork": true, "settleExisting": false, "history": true, "revision": "r9"}
        });
        let view = privacy_of(&data, "cand1").expect("privacy view");
        assert_eq!(view.status, "active");
        assert_eq!(view.version, 3);
        assert_eq!(view.retention_until, "2028-01-01");
        assert!(view.privacy_hold);
        assert_eq!(view.can_hold, Some(false));
        assert_eq!(view.can_release, Some(true));
        assert_eq!(view.can_withdraw, Some(true));
        assert_eq!(view.can_erase, Some(false));
        assert_eq!(view.history.len(), 2);
        assert_eq!(view.history[1].action, "withdraw");
        assert_eq!(view.history[1].candidate_version, 2);
        let purchase = view.purchase.expect("purchase");
        assert!(purchase.new_work && purchase.history && !purchase.settle_existing);
        assert_eq!(purchase.revision, "r9");
        let bare = privacy_of(
            &json!({"candidate": {"id": "cand1", "status": "erased", "version": 5, "retentionUntil": "2028-01-01", "privacyHold": false}}),
            "cand1",
        )
        .expect("bare privacy view");
        assert_eq!(bare.can_hold, None);
        assert!(bare.history.is_empty());
        assert_eq!(bare.purchase, None);
    }

    #[test]
    fn privacy_view_fails_closed_on_malformed_payloads() {
        let base = json!({
            "candidate": {"id": "cand1", "status": "active", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": false},
            "actions": {"hold": true, "release": false, "withdraw": true, "erase": false},
            "history": []
        });
        for data in [
            json!({"actions": {}}),
            json!({"candidate": null}),
            json!({"candidate": {"id": "cand1", "status": "pending", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": false}}),
            json!({"candidate": {"id": "cand1", "status": "active", "version": 0, "retentionUntil": "2028-01-01", "privacyHold": false}}),
            json!({"candidate": {"id": "cand1", "status": "active", "version": 3, "retentionUntil": "2028-13-01", "privacyHold": false}}),
            json!({"candidate": {"id": "cand1", "status": "active", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": "no"}}),
            json!({"candidate": {"id": "cand2", "status": "active", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": false}}),
        ] {
            assert!(privacy_of(&data, "cand1").is_err(), "data: {data}");
        }
        let mut patched = base.clone();
        patched["actions"]["hold"] = json!("yes");
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["history"] = json!([{"id": "e1", "action": "hold", "candidateVersion": 2, "createdAt": 1}, {"id": "e2", "action": "release", "candidateVersion": 2, "createdAt": 2}]);
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["history"] = json!([{"id": "e1", "action": "freeze", "candidateVersion": 1, "createdAt": 1}]);
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["history"] = json!([{"id": "e1", "action": "hold", "candidateVersion": 1, "createdAt": -1}]);
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["purchase"] = json!({"newWork": true, "settleExisting": true, "history": true});
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["purchase"] = json!("full");
        assert!(privacy_of(&patched, "cand1").is_err());
    }

    #[test]
    fn privacy_change_body_matches_owner_contract() {
        for (action, wire) in [
            (PrivacyAction::Hold, "hold"),
            (PrivacyAction::Release, "release"),
            (PrivacyAction::Withdraw, "withdraw"),
            (PrivacyAction::Erase, "erase"),
        ] {
            let body: Value =
                serde_json::from_str(&privacy_change_body(action, 3, "  Independent privacy review  ").expect("body"))
                    .expect("json");
            assert_eq!(body["action"], wire);
            assert_eq!(body["expectedVersion"], 3);
            assert_eq!(body["reason"], "Independent privacy review");
        }
        assert!(privacy_change_body(PrivacyAction::Hold, 0, "Independent privacy review").is_err());
        assert!(privacy_change_body(PrivacyAction::Hold, 1, "short").is_err());
        assert!(privacy_change_body(PrivacyAction::Hold, 1, "1234567").is_err());
        assert!(privacy_change_body(PrivacyAction::Erase, 1, &"x".repeat(2001)).is_err());
        assert!(privacy_change_body(PrivacyAction::Erase, 1, &"x".repeat(2000)).is_ok());
    }

    #[test]
    fn privacy_receipt_checks_status_hold_and_version() {
        let held = privacy_receipt_of(
            &json!({"id": "cand1", "status": "withdrawn", "version": 4, "privacyHold": true}),
            "cand1",
            PrivacyAction::Hold,
            3,
        )
        .expect("hold receipt");
        assert_eq!(held.privacy_hold, Some(true));
        let erased = privacy_receipt_of(
            &json!({"id": "cand1", "status": "erased", "version": 4, "privacyHold": false}),
            "cand1",
            PrivacyAction::Erase,
            3,
        )
        .expect("erase receipt");
        assert_eq!(erased.status, "erased");
        for (row, action) in [
            (json!({"id": "cand1", "status": "active", "version": 4, "privacyHold": false}), PrivacyAction::Hold),
            (json!({"id": "cand1", "status": "erased", "version": 4, "privacyHold": true}), PrivacyAction::Release),
            (json!({"id": "cand1", "status": "active", "version": 4, "privacyHold": true}), PrivacyAction::Withdraw),
            (json!({"id": "cand1", "status": "erased", "version": 4, "privacyHold": true}), PrivacyAction::Erase),
            (json!({"id": "cand1", "status": "withdrawn", "version": 4}), PrivacyAction::Withdraw),
            (json!({"id": "cand1", "status": "withdrawn", "version": 3, "privacyHold": true}), PrivacyAction::Withdraw),
            (json!({"id": "cand2", "status": "withdrawn", "version": 4, "privacyHold": true}), PrivacyAction::Withdraw),
            (json!({"id": "cand1", "status": "withdrawn", "version": 4, "privacyHold": "yes"}), PrivacyAction::Withdraw),
        ] {
            assert!(
                matches!(
                    privacy_receipt_of(&row, "cand1", action, 3),
                    Err(RecruitError::Unavailable(_))
                ),
                "row: {row} action: {action:?}"
            );
        }
    }

    #[test]
    fn candidate_body_matches_create_contract() {
        let body = candidate_body(
            "  Jane Doe  ",
            " Jane@Example.Test ",
            Some(" 081-234-5678 "),
            "Consented at the careers fair.",
            "2028-01-01",
        )
        .expect("candidate body");
        let parsed: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(parsed["legalName"], "Jane Doe");
        assert_eq!(parsed["email"], "Jane@Example.Test");
        assert_eq!(parsed["phone"], "081-234-5678");
        assert_eq!(parsed["consentEvidence"], "Consented at the careers fair.");
        assert_eq!(parsed["retentionUntil"], "2028-01-01");
        let bare = candidate_body(
            "Jane Doe",
            "jane@example.test",
            Some("   "),
            "Consented at the careers fair.",
            "2028-01-01",
        )
        .expect("bare candidate body");
        let parsed: Value = serde_json::from_str(&bare).expect("json");
        assert!(parsed.get("phone").is_none());
        let long_phone = "x".repeat(61);
        for (name, email, phone, consent, retention) in [
            ("J", "jane@example.test", None, "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", "jane@example", None, "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", "jane@@example.test", None, "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", ".jane@example.test", None, "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", "jane@example.test", Some(long_phone.as_str()), "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", "jane@example.test", None, "ab", "2028-01-01"),
            ("Jane Doe", "jane@example.test", None, "Consented at the fair.", "2028-02-30"),
        ] {
            assert!(
                matches!(
                    candidate_body(name, email, phone, consent, retention),
                    Err(RecruitError::Invalid(_))
                ),
                "{name} {email} {retention}"
            );
        }
        let receipt = candidate_receipt_of(
            &json!({"id": "talent-candidate-key1", "status": "active", "version": 1}),
            "key1",
        )
        .expect("candidate receipt");
        assert_eq!(receipt.status, "active");
        for row in [
            json!({"id": "talent-candidate-other", "status": "active", "version": 1}),
            json!({"id": "talent-candidate-key1", "status": "withdrawn", "version": 1}),
            json!({"id": "talent-candidate-key1", "status": "active", "version": 2}),
        ] {
            assert!(matches!(
                candidate_receipt_of(&row, "key1"),
                Err(RecruitError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn application_create_body_and_receipt_match_contract() {
        let body = application_create_body("req1", 2, "cand1", "user-1").expect("body");
        let parsed: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(parsed["requisitionId"], "req1");
        assert_eq!(parsed["requisitionVersion"], 2);
        assert_eq!(parsed["candidateId"], "cand1");
        assert_eq!(parsed["ownerId"], "user-1");
        let long_id = "r".repeat(201);
        for (req, version, cand, owner) in [
            ("", 1, "cand1", "user-1"),
            ("req1", 0, "cand1", "user-1"),
            ("req1", 1, "", "user-1"),
            ("req1", 1, "cand1", ""),
            (long_id.as_str(), 1, "cand1", "user-1"),
        ] {
            assert!(
                matches!(
                    application_create_body(req, version, cand, owner),
                    Err(RecruitError::Invalid(_))
                ),
                "{req} {cand} {owner}"
            );
        }
        let receipt = application_create_receipt_of(
            &json!({"id": "talent-application-key1", "status": "applied", "version": 1}),
            "key1",
        )
        .expect("application receipt");
        assert_eq!(receipt.status, "applied");
        for row in [
            json!({"id": "talent-application-other", "status": "applied", "version": 1}),
            json!({"id": "talent-application-key1", "status": "interview", "version": 1}),
            json!({"id": "talent-application-key1", "status": "applied", "version": 2}),
        ] {
            assert!(matches!(
                application_create_receipt_of(&row, "key1"),
                Err(RecruitError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn workspace_parses_lists_write_and_purchases() {
        let data = json!({
            "requisitions": [
                {"id": "req1", "job_title": "Engineer", "openings": 3, "target_start_date": "2027-01-15", "status": "open", "version": 2}
            ],
            "candidates": [
                {"id": "cand1", "legal_name": "Jane Doe", "email": "jane@example.test", "phone": null, "retention_until": "2028-01-01", "status": "active", "version": 1, "updated_at": 5},
                {"id": "cand2", "legal_name": "John Smith", "email": "john@example.test", "phone": "081", "retention_until": "2028-01-01", "status": "withdrawn", "version": 3, "updated_at": 6}
            ],
            "people": [{"id": "user-1", "name": "Recruiter One"}],
            "actorId": "user-1",
            "canReview": true,
            "canWrite": true,
            "purchases": {
                "recruit.candidates": {"newWork": true, "settleExisting": false, "history": true, "revision": "r1"},
                "recruit.applications": {"newWork": false, "settleExisting": true, "history": true, "revision": "r2"}
            }
        });
        let workspace = workspace_of(&data).expect("workspace");
        assert_eq!(workspace.requisitions.len(), 1);
        assert_eq!(workspace.candidates.len(), 2);
        assert_eq!(workspace.candidates[0].name, "Jane Doe");
        assert_eq!(workspace.candidates[0].email, "jane@example.test");
        assert_eq!(workspace.candidates[0].phone, None);
        assert_eq!(workspace.candidates[0].retention_until, "2028-01-01");
        assert_eq!(workspace.candidates[0].updated_at, 5);
        assert_eq!(workspace.candidates[1].status, "withdrawn");
        assert_eq!(workspace.candidates[1].phone.as_deref(), Some("081"));
        assert_eq!(workspace.people.len(), 1);
        assert_eq!(workspace.people[0].name, "Recruiter One");
        assert_eq!(workspace.can_write, Some(true));
        assert!(workspace.purchases_present);
        assert!(workspace.candidate_new_work);
        assert!(!workspace.application_new_work);
        let bare = json!({
            "requisitions": [],
            "candidates": [],
            "people": [],
            "canWrite": false
        });
        let workspace = workspace_of(&bare).expect("bare workspace");
        assert_eq!(workspace.can_write, Some(false));
        assert!(!workspace.purchases_present);
        for bad in [
            json!({"requisitions": [], "candidates": [{"id": "c1", "legal_name": "Jane", "status": "pending", "version": 1}], "people": []}),
            json!({"requisitions": [], "candidates": [], "people": [], "canWrite": "yes"}),
            json!({"requisitions": [], "candidates": [], "people": [], "purchases": {"recruit.unknown": {"newWork": true, "settleExisting": true, "history": true, "revision": "r"}}}),
            json!({"requisitions": [], "candidates": [], "people": [], "purchases": {"recruit.candidates": {"newWork": true}}}),
        ] {
            assert!(
                matches!(workspace_of(&bad), Err(RecruitError::Unavailable(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn hire_handoff_queue_row_parses_owner_facts() {
        let row = json!({
            "id": "hire1", "offer_id": "offer1", "application_id": "app1",
            "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4,
            "currency": "thb", "base_amount_minor": 6500000,
            "start_date": "2027-03-01", "job_title": "Engineer",
            "legal_name": "Jane Doe", "candidate_status": "accepted",
            "consumed": false, "created_at": 42
        });
        let parsed = hire_handoff_queue_row_of(&row).expect("queue row");
        assert_eq!(parsed.id, "hire1");
        assert_eq!(parsed.currency, "THB");
        assert_eq!(parsed.base_amount_minor, 6500000);
        assert!(!parsed.consumed);
        for bad in [
            json!({"id": "hire1", "offer_id": "offer1", "application_id": "app1", "candidate_id": "cand1", "candidate_version": 0, "offer_version": 4, "currency": "THB", "base_amount_minor": 1, "start_date": "2027-03-01", "job_title": "Engineer", "legal_name": "Jane Doe", "candidate_status": "accepted", "consumed": false, "created_at": 42}),
            json!({"id": "hire1", "offer_id": "offer1", "application_id": "app1", "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4, "currency": "THB", "base_amount_minor": -1, "start_date": "2027-03-01", "job_title": "Engineer", "legal_name": "Jane Doe", "candidate_status": "accepted", "consumed": false, "created_at": 42}),
            json!({"id": "hire1", "offer_id": "offer1", "application_id": "app1", "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4, "currency": "THB", "base_amount_minor": 1, "start_date": "2027-13-01", "job_title": "Engineer", "legal_name": "Jane Doe", "candidate_status": "accepted", "consumed": false, "created_at": 42}),
            json!({"id": "hire1", "offer_id": "offer1", "application_id": "app1", "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4, "currency": "THB", "base_amount_minor": 1, "start_date": "2027-03-01", "job_title": "Engineer", "legal_name": "Jane Doe", "candidate_status": "accepted", "consumed": "no", "created_at": 42}),
        ] {
            assert_eq!(hire_handoff_queue_row_of(&bad), None, "{bad}");
        }
    }

    #[test]
    fn hire_handoff_detail_parses_and_fails_closed() {
        let data = json!({"handoff": {
            "id": "hire1", "company_id": "co1", "branch_id": "br1",
            "department_id": null, "offer_id": "offer1", "offer_version": 4,
            "offer_status": "accepted", "source_offer_version": 4,
            "application_id": "app1", "candidate_id": "cand1",
            "candidate_version": 3, "candidate_status": "accepted",
            "retention_until": "2028-03-01", "legal_name": "Jane Doe",
            "email": "jane.doe@example.com", "phone": null,
            "consent_evidence": "consent-form-1",
            "accepted_evidence": "signed-offer-1", "currency": "THB",
            "base_amount_minor": 6500000, "start_date": "2027-03-01",
            "job_title": "Engineer", "status": "open", "created_at": 42
        }});
        let parsed = hire_handoff_detail_of(&data, "hire1").expect("handoff detail");
        assert_eq!(parsed.legal_name, "Jane Doe");
        assert_eq!(parsed.offer_version, 4);
        assert_eq!(parsed.department_id, None);
        let mut mismatch = data.clone();
        mismatch["handoff"]["source_offer_version"] = json!(3);
        assert!(matches!(
            hire_handoff_detail_of(&mismatch, "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
        let mut wrong_id = data.clone();
        wrong_id["handoff"]["id"] = json!("hire2");
        assert!(matches!(
            hire_handoff_detail_of(&wrong_id, "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
        let mut unaccepted = data.clone();
        unaccepted["handoff"]["offer_status"] = json!("approved");
        assert!(matches!(
            hire_handoff_detail_of(&unaccepted, "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
        assert!(matches!(
            hire_handoff_detail_of(&json!({}), "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
    }
}
