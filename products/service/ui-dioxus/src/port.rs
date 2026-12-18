use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_code, error_message, escape};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub issue: String,
    pub site: String,
    pub status: String,
    pub technician: String,
    pub scheduled_at: Option<i64>,
    pub version: i64,
    pub exception_reason: String,
    pub can_work: bool,
    pub can_release_billing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exception {
    pub id: String,
    pub title: String,
    pub issue: String,
    pub status: String,
    pub priority: String,
    pub area: String,
    pub source_id: String,
    pub version: i64,
    pub resolved_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobPage {
    pub items: Vec<Job>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionPage {
    pub items: Vec<Exception>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub id: String,
    pub order_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub consumed_milli: i64,
    pub released_milli: i64,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct JobDetail {
    pub job: Job,
    pub can_use_parts: bool,
    pub can_edit_visit_files: bool,
    pub parts: Vec<Value>,
    pub consumptions: Vec<Value>,
    pub history: Vec<Value>,
    pub stock: Vec<Value>,
    pub lots: Vec<Value>,
    pub billing: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DispatchRoster {
    pub people: Vec<Person>,
    pub can_write: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub id: String,
    pub name: String,
    pub area: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenContext {
    pub policies: Vec<Policy>,
    pub people: Vec<Person>,
    pub can_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchAction {
    Schedule,
    Dispatch,
    Start,
}

impl DispatchAction {
    pub fn wire(self) -> &'static str {
        match self {
            DispatchAction::Schedule => "schedule",
            DispatchAction::Dispatch => "dispatch",
            DispatchAction::Start => "start",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DispatchAction::Schedule => "Schedule visit",
            DispatchAction::Dispatch => "Dispatch technician",
            DispatchAction::Start => "Start visit",
        }
    }

    pub fn allows(self, status: &str) -> bool {
        match self {
            DispatchAction::Schedule => matches!(status, "open" | "scheduled"),
            DispatchAction::Dispatch => status == "scheduled",
            DispatchAction::Start => status == "dispatched",
        }
    }

    pub fn needs_schedule(self) -> bool {
        matches!(self, DispatchAction::Schedule)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExceptionDetail {
    pub exception: Exception,
    pub owner_id: Option<String>,
    pub policy_id: Option<String>,
    pub actor_id: Option<String>,
    pub can_write: bool,
    pub can_review: bool,
    pub history: Vec<Value>,
    pub source: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Support {
    pub id: String,
    pub title: String,
    pub issue: String,
    pub status: String,
    pub source_kind: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SupportDetail {
    pub support: Support,
    pub managed_in_field_service: bool,
    pub history: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    pub id: String,
    pub source_type: String,
    pub source_id: String,
    pub target_type: String,
    pub target_id: String,
    pub relation: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub id: String,
    pub title: String,
    pub status: String,
    pub source_id: String,
    pub source_title: String,
    pub source_href: String,
    pub owner_id: String,
    pub owner_name: Option<String>,
    pub owner_eligible: bool,
    pub due_at: i64,
    pub version: i64,
    pub completion_evidence: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CollabPage {
    pub relations: Vec<Relation>,
    pub cards: Vec<Card>,
    pub people: Vec<Person>,
    pub can_write: bool,
    pub can_review: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollabReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardAct {
    Complete,
    Reassign,
    Cancel,
}

impl CardAct {
    pub const ALL: [CardAct; 3] = [CardAct::Complete, CardAct::Reassign, CardAct::Cancel];

    pub fn wire(self) -> &'static str {
        match self {
            CardAct::Complete => "complete",
            CardAct::Reassign => "reassign",
            CardAct::Cancel => "cancel",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CardAct::Complete => "Complete",
            CardAct::Reassign => "Reassign",
            CardAct::Cancel => "Cancel",
        }
    }

    pub fn receipt_status(self) -> &'static str {
        match self {
            CardAct::Complete => "completed",
            CardAct::Reassign => "open",
            CardAct::Cancel => "cancelled",
        }
    }

    pub fn needs_owner(self) -> bool {
        matches!(self, CardAct::Reassign)
    }

    pub fn needs_evidence(self) -> bool {
        matches!(self, CardAct::Complete)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExceptionAction {
    Acknowledge,
    Start,
    Resolve,
    Approve,
    Reject,
    Close,
    Reopen,
    Assign,
    Prioritize,
    Escalate,
    Cancel,
}

impl ExceptionAction {
    pub const ALL: [ExceptionAction; 11] = [
        ExceptionAction::Acknowledge,
        ExceptionAction::Start,
        ExceptionAction::Resolve,
        ExceptionAction::Approve,
        ExceptionAction::Reject,
        ExceptionAction::Close,
        ExceptionAction::Reopen,
        ExceptionAction::Assign,
        ExceptionAction::Prioritize,
        ExceptionAction::Escalate,
        ExceptionAction::Cancel,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            ExceptionAction::Acknowledge => "acknowledge",
            ExceptionAction::Start => "start",
            ExceptionAction::Resolve => "resolve",
            ExceptionAction::Approve => "approve",
            ExceptionAction::Reject => "reject",
            ExceptionAction::Close => "close",
            ExceptionAction::Reopen => "reopen",
            ExceptionAction::Assign => "assign",
            ExceptionAction::Prioritize => "prioritize",
            ExceptionAction::Escalate => "escalate",
            ExceptionAction::Cancel => "cancel",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ExceptionAction::Acknowledge => "Acknowledge",
            ExceptionAction::Start => "Start work",
            ExceptionAction::Resolve => "Resolve",
            ExceptionAction::Approve => "Approve resolution",
            ExceptionAction::Reject => "Reject resolution",
            ExceptionAction::Close => "Close",
            ExceptionAction::Reopen => "Reopen",
            ExceptionAction::Assign => "Assign owner",
            ExceptionAction::Prioritize => "Set priority",
            ExceptionAction::Escalate => "Escalate",
            ExceptionAction::Cancel => "Cancel",
        }
    }

    pub fn manages(self) -> bool {
        matches!(
            self,
            ExceptionAction::Assign
                | ExceptionAction::Prioritize
                | ExceptionAction::Reject
                | ExceptionAction::Approve
                | ExceptionAction::Reopen
                | ExceptionAction::Cancel
        )
    }

    pub fn allows(self, status: &str) -> bool {
        match self {
            ExceptionAction::Acknowledge => status == "open",
            ExceptionAction::Start => matches!(status, "acknowledged" | "escalated"),
            ExceptionAction::Resolve => matches!(status, "in_progress" | "escalated"),
            ExceptionAction::Approve | ExceptionAction::Reject => status == "awaiting_review",
            ExceptionAction::Close => status == "resolved",
            ExceptionAction::Reopen => status == "closed",
            ExceptionAction::Assign | ExceptionAction::Cancel => {
                matches!(
                    status,
                    "open" | "acknowledged" | "in_progress" | "escalated" | "awaiting_review"
                )
            }
            ExceptionAction::Prioritize => {
                matches!(
                    status,
                    "open" | "acknowledged" | "in_progress" | "escalated"
                )
            }
            ExceptionAction::Escalate => {
                matches!(status, "open" | "acknowledged" | "in_progress")
            }
        }
    }

    pub fn needs_owner(self) -> bool {
        matches!(self, ExceptionAction::Assign | ExceptionAction::Escalate)
    }

    pub fn needs_resolution(self) -> bool {
        matches!(self, ExceptionAction::Resolve)
    }

    pub fn needs_priority(self) -> bool {
        matches!(self, ExceptionAction::Prioritize)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServiceError::Unauthorized => write!(f, "unauthorized"),
            ServiceError::Forbidden => write!(f, "forbidden"),
            ServiceError::NotFound => write!(f, "not found"),
            ServiceError::Conflict(message) => write!(f, "conflict: {message}"),
            ServiceError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ServiceError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for ServiceError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ServiceError>> + Send + 'a>>;

pub trait ServicePort: Send + Sync {
    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage>;
    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>>;
    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage>;
    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>>;

    fn get_job_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JobDetail>>;

    #[allow(clippy::too_many_arguments)]
    fn reserve_part<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _warehouse_id: &'a str,
        _product_id: &'a str,
        _quantity_milli: i64,
        _expires_at: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Reservation> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Parts reservation is not available from this client.".to_owned(),
            ))
        })
    }

    fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster>;

    #[allow(clippy::too_many_arguments)]
    fn visit_action<'a>(
        &'a self,
        _id: &'a str,
        _action: DispatchAction,
        _expected_version: i64,
        _technician_id: Option<&'a str>,
        _scheduled_at: Option<i64>,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Dispatch is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn complete_visit<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _labor_minutes: i64,
        _evidence: &'a str,
        _customer_confirmation: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Visit completion is not available from this client.".to_owned(),
            ))
        })
    }

    fn resume_visit<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Visit resume is not available from this client.".to_owned(),
            ))
        })
    }

    fn report_visit_exception<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Visit exception reporting is not available from this client.".to_owned(),
            ))
        })
    }

    fn release_billing<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Billing release is not available from this client.".to_owned(),
            ))
        })
    }

    fn get_exception_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExceptionDetail>>;

    fn get_support<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SupportDetail>>;

    #[allow(clippy::too_many_arguments)]
    fn exception_action<'a>(
        &'a self,
        _id: &'a str,
        _action: ExceptionAction,
        _expected_version: i64,
        _owner_id: Option<&'a str>,
        _resolution: Option<&'a str>,
        _priority: Option<&'a str>,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Exception> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Exception actions are not available from this client.".to_owned(),
            ))
        })
    }

    fn open_context<'a>(&'a self) -> Fut<'a, OpenContext>;

    #[allow(clippy::too_many_arguments)]
    fn open_exception<'a>(
        &'a self,
        _job_id: &'a str,
        _source_version: i64,
        _policy_id: &'a str,
        _policy_version: i64,
        _title: &'a str,
        _issue: &'a str,
        _priority: &'a str,
        _owner_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Exception> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Opening an exception is not available from this client.".to_owned(),
            ))
        })
    }

    fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage>;

    #[allow(clippy::too_many_arguments)]
    fn create_relation<'a>(
        &'a self,
        _source_type: &'a str,
        _source_id: &'a str,
        _target_type: &'a str,
        _target_id: &'a str,
        _relation: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Linking records is not available from this client.".to_owned(),
            ))
        })
    }

    fn remove_relation<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Removing a link is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_card<'a>(
        &'a self,
        _source_id: &'a str,
        _title: &'a str,
        _owner_id: &'a str,
        _due_at: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Creating an action card is not available from this client.".to_owned(),
            ))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn change_card<'a>(
        &'a self,
        _id: &'a str,
        _action: CardAct,
        _expected_version: i64,
        _owner_id: Option<&'a str>,
        _due_at: Option<i64>,
        _evidence: Option<&'a str>,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            Err(ServiceError::Unavailable(
                "Action card changes are not available from this client.".to_owned(),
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

pub struct HttpServicePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpServicePort<T> {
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
            "{}/api/v1/holdings/{}/field-service{}",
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, ServiceError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, ServiceError> {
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

    fn check_record(&self, id: &str, missing: &str) -> Result<(), ServiceError> {
        if id.is_empty() {
            return Err(ServiceError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(ServiceError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, ServiceError> {
        if self.slug.is_empty() {
            return Err(ServiceError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(|e| FetchError::Transport(e).into_error())?;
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

    fn job_detail_now(&self, id: &str) -> Result<Option<JobDetail>, ServiceError> {
        self.check_record(id, "job id is required")?;
        let suffix = format!("/orders/{}/detail", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["FIELD_SERVICE_ORDER_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        Ok(Some(job_detail_of(&data, id)?))
    }

    fn reservation_now(
        &self,
        id: &str,
        reservation_id: &str,
    ) -> Result<Option<Reservation>, ServiceError> {
        self.check_record(id, "job id is required")?;
        if reservation_id.is_empty() {
            return Err(ServiceError::Invalid("reservation id is required".into()));
        }
        let suffix = format!(
            "/{}/parts-reservations/{}",
            escape(id),
            escape(reservation_id)
        );
        let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND"])? else {
            return Ok(None);
        };
        let row: Value = serde_json::from_str(&reply.body)
            .map_err(|error| ServiceError::Unavailable(error.to_string()))?;
        Ok(Some(
            reservation_of(&row)
                .ok_or_else(|| ServiceError::Unavailable("malformed reservation".into()))?,
        ))
    }

    fn exception_detail_now(&self, id: &str) -> Result<Option<ExceptionDetail>, ServiceError> {
        self.check_record(id, "exception id is required")?;
        let suffix = format!("/operations/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["OPERATIONS_EXCEPTION_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let raw = data
            .get("row")
            .filter(|value| value.is_object())
            .ok_or_else(|| ServiceError::Unavailable("missing row".into()))?;
        array_of(&data, "history")?;
        let source = match data.get("source") {
            Some(value @ Value::Object(_)) => value.clone(),
            _ => return Err(ServiceError::Unavailable("missing source".into())),
        };
        bool_of(&data, "canWrite")?;
        bool_of(&data, "canReview")?;
        let can_write = data
            .get("canWrite")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let can_review = data
            .get("canReview")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let exception = exception_of(raw)
            .ok_or_else(|| ServiceError::Unavailable("malformed exception".into()))?;
        if exception.id != id {
            return Err(ServiceError::Unavailable("exception id mismatch".into()));
        }
        let owner_id = req_text(raw, "owner_id")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| ServiceError::Unavailable("malformed exception".into()))?;
        let policy_id = req_text(raw, "policy_id")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| ServiceError::Unavailable("malformed exception".into()))?;
        let actor_id = data
            .get("actorId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| self.actor_id_now());
        Ok(Some(ExceptionDetail {
            exception,
            owner_id: Some(owner_id),
            policy_id: Some(policy_id),
            actor_id,
            can_write,
            can_review,
            history: rows_of(&data, "history")?,
            source,
        }))
    }

    fn support_now(&self, id: &str) -> Result<Option<SupportDetail>, ServiceError> {
        self.check_record(id, "support ticket id is required")?;
        if id == "."
            || id == ".."
            || id.len() > 256
            || id.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
        {
            return Err(ServiceError::Invalid("support ticket id is invalid".into()));
        }
        let suffix = format!("/support/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["SUPPORT_TICKET_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        Ok(Some(support_detail_of(
            &data,
            id,
            self.context.as_ref().map(|context| context.company()),
        )?))
    }

    fn actor_id_now(&self) -> Option<String> {
        let reply = self.get("/operations").ok()?;
        let data = data_of(&reply.body).ok()?;
        data.get("actorId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    }

    fn open_context_now(&self) -> Result<OpenContext, ServiceError> {
        let reply = self.get("/operations")?;
        let data = data_of(&reply.body)?;
        let policy_rows = data
            .get("policies")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ServiceError::Unavailable("missing policies in Service response".into())
            })?;
        let people_rows = data
            .get("people")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                ServiceError::Unavailable("missing people in Service response".into())
            })?;
        let can_write = data
            .get("canWrite")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                ServiceError::Unavailable("missing canWrite in Service response".into())
            })?;
        let mut policies = Vec::new();
        for row in policy_rows {
            let status = req_text(row, "status")
                .ok_or_else(|| ServiceError::Unavailable("malformed policy row".into()))?;
            if status == "published" {
                policies.push(
                    policy_of(row)
                        .ok_or_else(|| ServiceError::Unavailable("malformed policy row".into()))?,
                );
            }
        }
        let people = people_rows
            .iter()
            .map(|row| {
                person_of(row)
                    .ok_or_else(|| ServiceError::Unavailable("malformed person row".into()))
            })
            .collect::<Result<Vec<Person>, ServiceError>>()?;
        Ok(OpenContext {
            policies,
            people,
            can_write,
        })
    }

    fn collaboration_now(&self) -> Result<CollabPage, ServiceError> {
        let reply = self.get("/collaboration")?;
        let data = data_of(&reply.body)?;
        collab_page_of(&data)
    }
}

fn text4000(reason: &str) -> Option<String> {
    let trimmed = reason.trim();
    if (3..=4000).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn text_len(value: &str, lo: usize, hi: usize) -> Option<String> {
    let trimmed = value.trim();
    if (lo..=hi).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn person_id_ok(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.encode_utf16().count() > 180 {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

#[allow(clippy::too_many_arguments)]
fn exception_body(
    action: ExceptionAction,
    expected_version: i64,
    owner_id: Option<&str>,
    resolution: Option<&str>,
    priority: Option<&str>,
    reason: &str,
) -> Result<String, ServiceError> {
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the exception before continuing.".into(),
        ));
    }
    let Some(reason) = text4000(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    let mut body = serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    if action.needs_owner() {
        let Some(person) = owner_id.and_then(person_id_ok) else {
            return Err(ServiceError::Invalid("Choose a person.".into()));
        };
        let field = if action == ExceptionAction::Assign {
            "ownerId"
        } else {
            "escalationOwnerId"
        };
        body[field] = Value::String(person);
    }
    if action.needs_resolution() {
        let Some(text) = resolution.and_then(text4000) else {
            return Err(ServiceError::Invalid(
                "Describe the resolution in at least 3 characters.".into(),
            ));
        };
        body["resolution"] = Value::String(text);
    }
    if action.needs_priority() {
        let chosen = priority.map(str::trim).unwrap_or_default();
        if !matches!(chosen, "normal" | "high" | "critical") {
            return Err(ServiceError::Invalid("Choose a priority.".into()));
        }
        body["priority"] = Value::String(chosen.to_owned());
    }
    Ok(body.to_string())
}

#[allow(clippy::too_many_arguments)]
fn open_body(
    job_id: &str,
    source_version: i64,
    policy_id: &str,
    policy_version: i64,
    title: &str,
    issue: &str,
    priority: &str,
    owner_id: &str,
) -> Result<String, ServiceError> {
    if job_id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&source_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(policy_id) = person_id_ok(policy_id) else {
        return Err(ServiceError::Invalid("Choose a queue policy.".into()));
    };
    if !(1..=9_007_199_254_740_991).contains(&policy_version) {
        return Err(ServiceError::Invalid(
            "Refresh the queue policy before continuing.".into(),
        ));
    }
    let Some(title) = text_len(title, 3, 160) else {
        return Err(ServiceError::Invalid(
            "Give the exception a title of at least 3 characters.".into(),
        ));
    };
    let Some(issue) = text4000(issue) else {
        return Err(ServiceError::Invalid(
            "Describe the issue in at least 3 characters.".into(),
        ));
    };
    let priority = priority.trim();
    if !matches!(priority, "normal" | "high" | "critical") {
        return Err(ServiceError::Invalid("Choose a priority.".into()));
    }
    let Some(owner_id) = person_id_ok(owner_id) else {
        return Err(ServiceError::Invalid("Choose a person.".into()));
    };
    Ok(serde_json::json!({
        "entity": "exception",
        "source": {"kind": "field_service_order", "id": job_id, "version": source_version},
        "policyId": policy_id,
        "policyVersion": policy_version,
        "title": title,
        "issue": issue,
        "priority": priority,
        "ownerId": owner_id,
    })
    .to_string())
}

const FIELD_SOURCE: &str = "field_service_order";
const SUPPORT_SOURCE: &str = "support_ticket";

#[allow(clippy::too_many_arguments)]
fn relation_create_body(
    source_type: &str,
    source_id: &str,
    target_type: &str,
    target_id: &str,
    relation: &str,
    reason: &str,
) -> Result<String, ServiceError> {
    let source_type = source_type.trim();
    let target_type = target_type.trim();
    if !matches!(source_type, FIELD_SOURCE | SUPPORT_SOURCE)
        || !matches!(target_type, FIELD_SOURCE | SUPPORT_SOURCE)
        || !(source_type == FIELD_SOURCE || target_type == FIELD_SOURCE)
    {
        return Err(ServiceError::Invalid(
            "Relations must include a Field Service order.".into(),
        ));
    }
    let source_id = source_id.trim();
    let target_id = target_id.trim();
    if source_id.is_empty() || target_id.is_empty() {
        return Err(ServiceError::Invalid("Choose both records to link.".into()));
    }
    if source_type == target_type && source_id == target_id {
        return Err(ServiceError::Invalid("Choose two different records.".into()));
    }
    let relation = relation.trim();
    if !matches!(relation, "related" | "blocks" | "depends_on" | "duplicates") {
        return Err(ServiceError::Invalid("Choose how the records relate.".into()));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "entity": "relation",
        "sourceType": source_type,
        "sourceId": source_id,
        "targetType": target_type,
        "targetId": target_id,
        "relation": relation,
        "reason": reason,
    })
    .to_string())
}

fn relation_remove_body(
    id: &str,
    expected_version: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("relation id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the relation before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "entity": "relation",
        "id": id,
        "action": "remove",
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

#[allow(clippy::too_many_arguments)]
fn card_create_body(
    source_id: &str,
    title: &str,
    owner_id: &str,
    due_at: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    let source_id = source_id.trim();
    if source_id.is_empty() {
        return Err(ServiceError::Invalid("Choose a service order.".into()));
    }
    let Some(title) = text_len(title, 3, 160) else {
        return Err(ServiceError::Invalid(
            "Give the action a title of at least 3 characters.".into(),
        ));
    };
    let Some(owner_id) = person_id_ok(owner_id) else {
        return Err(ServiceError::Invalid("Choose an owner.".into()));
    };
    if !(1..=9_007_199_254_740_991).contains(&due_at) {
        return Err(ServiceError::Invalid("Choose a due time.".into()));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "sourceType": FIELD_SOURCE,
        "sourceId": source_id,
        "title": title,
        "ownerId": owner_id,
        "dueAt": due_at,
        "reason": reason,
    })
    .to_string())
}

#[allow(clippy::too_many_arguments)]
fn card_change_body(
    id: &str,
    action: CardAct,
    expected_version: i64,
    owner_id: Option<&str>,
    due_at: Option<i64>,
    evidence: Option<&str>,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("action card id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the action card before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    let mut body = serde_json::json!({
        "id": id,
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    if action.needs_evidence() {
        let Some(text) = evidence.and_then(text4000) else {
            return Err(ServiceError::Invalid(
                "Describe the completion evidence in at least 3 characters.".into(),
            ));
        };
        body["evidence"] = Value::String(text);
    }
    if action.needs_owner() {
        let Some(person) = owner_id.and_then(person_id_ok) else {
            return Err(ServiceError::Invalid("Choose a new owner.".into()));
        };
        let due = due_at.filter(|v| *v >= 1);
        let Some(due) = due.filter(|v| *v <= 9_007_199_254_740_991) else {
            return Err(ServiceError::Invalid("Choose a new due time.".into()));
        };
        body["ownerId"] = Value::String(person);
        body["dueAt"] = Value::from(due);
    }
    Ok(body.to_string())
}

fn scalar_row(row: &Value) -> bool {
    row.as_object().is_some_and(|object| {
        object.values().all(|value| {
            matches!(
                value,
                Value::Null | Value::String(_) | Value::Bool(_) | Value::Number(_)
            )
        })
    })
}

fn href_part(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn relation_of(row: &Value) -> Option<Relation> {
    if !scalar_row(row) {
        return None;
    }
    let id = req_text(row, "id")?;
    let source_type = req_text(row, "source_type")?;
    let target_type = req_text(row, "target_type")?;
    let source_id = req_text(row, "source_id")?;
    let target_id = req_text(row, "target_id")?;
    let relation = req_text(row, "relation")?;
    let status = req_text(row, "status")?;
    let version = req_int(row, "version")?;
    if id.is_empty()
        || source_id.is_empty()
        || target_id.is_empty()
        || !matches!(source_type.as_str(), FIELD_SOURCE | SUPPORT_SOURCE)
        || !matches!(target_type.as_str(), FIELD_SOURCE | SUPPORT_SOURCE)
        || !(source_type == FIELD_SOURCE || target_type == FIELD_SOURCE)
        || !matches!(relation.as_str(), "related" | "blocks" | "depends_on" | "duplicates")
        || status != "active"
        || !(1..=9_007_199_254_740_991).contains(&version)
    {
        return None;
    }
    Some(Relation {
        id,
        source_type,
        source_id,
        target_type,
        target_id,
        relation,
        status,
        version,
    })
}

fn card_of(row: &Value) -> Option<Card> {
    if !scalar_row(row) {
        return None;
    }
    let id = req_text(row, "id")?;
    let source_type = req_text(row, "source_type")?;
    let source_id = req_text(row, "source_id")?;
    let source_title = req_text(row, "source_title")?;
    let source_href = req_text(row, "source_href")?;
    let title = req_text(row, "title")?;
    let status = req_text(row, "status")?;
    let owner_id = req_text(row, "owner_id")?;
    let owner_eligible = req_int(row, "owner_eligible")?;
    let due_at = req_int(row, "due_at")?;
    let version = req_int(row, "version")?;
    if id.is_empty()
        || source_type != FIELD_SOURCE
        || source_id.is_empty()
        || source_href != format!("/field-service/{}", href_part(&source_id))
        || title.is_empty()
        || !matches!(status.as_str(), "open" | "completed" | "cancelled")
        || owner_id.is_empty()
        || !matches!(owner_eligible, 0 | 1)
        || !(1..=9_007_199_254_740_991).contains(&due_at)
        || !(1..=9_007_199_254_740_991).contains(&version)
    {
        return None;
    }
    let owner_name = match row.get("owner_name") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => return None,
    };
    let completion_evidence = match row.get("completion_evidence") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(Value::String(_)) => return None,
        Some(_) => return None,
    };
    if status == "completed" && completion_evidence.is_none() {
        return None;
    }
    Some(Card {
        id,
        title,
        status,
        source_id,
        source_title,
        source_href,
        owner_id,
        owner_name,
        owner_eligible: owner_eligible == 1,
        due_at,
        version,
        completion_evidence,
    })
}

fn collab_page_of(data: &Value) -> Result<CollabPage, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed collaboration workspace".into());
    let text_list = |key: &str| -> Option<Vec<String>> {
        let items = data.get(key)?.as_array()?;
        let mut out = Vec::new();
        for item in items {
            out.push(item.as_str()?.to_owned());
        }
        Some(out)
    };
    if text_list("sourceTypes") != Some(vec![FIELD_SOURCE.to_owned(), SUPPORT_SOURCE.to_owned()])
        || text_list("cardSourceTypes") != Some(vec![FIELD_SOURCE.to_owned()])
        || data.get("fieldOnlyRelations").and_then(Value::as_bool) != Some(true)
    {
        return Err(malformed());
    }
    bool_of(data, "canWrite")?;
    bool_of(data, "canReview")?;
    let can_write = data
        .get("canWrite")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let can_review = data
        .get("canReview")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let relations = data
        .get("relations")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|row| relation_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<Relation>, ServiceError>>()?;
    let cards = data
        .get("cards")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|row| card_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<Card>, ServiceError>>()?;
    let people = data
        .get("people")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|row| person_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<Person>, ServiceError>>()?;
    Ok(CollabPage {
        relations,
        cards,
        people,
        can_write,
        can_review,
    })
}

fn receipt_of(
    body: &str,
    expected_id: &str,
    expected_version: i64,
    expected_status: &str,
) -> Result<CollabReceipt, ServiceError> {
    let data = data_of(body)?;
    let receipt = || {
        ServiceError::Unavailable(
            "Saved, but the collaboration receipt could not be verified. Refresh the list."
                .into(),
        )
    };
    if data.as_object().map(|object| object.len()) != Some(3) {
        return Err(receipt());
    }
    let id = req_text(&data, "id").filter(|value| !value.is_empty()).ok_or_else(receipt)?;
    let version = req_int(&data, "version").ok_or_else(receipt)?;
    let status = req_text(&data, "status").ok_or_else(receipt)?;
    if id != expected_id || version != expected_version || status != expected_status {
        return Err(receipt());
    }
    Ok(CollabReceipt {
        id,
        version,
        status,
    })
}

fn policy_of(row: &Value) -> Option<Policy> {
    let id = req_text(row, "id")?;
    let name = req_text(row, "name")?;
    if id.trim().is_empty() || name.trim().is_empty() {
        return None;
    }
    let version = req_int(row, "version")?;
    if !(1..=9_007_199_254_740_991).contains(&version) {
        return None;
    }
    let kinds = match row.get("source_kinds_json") {
        Some(Value::String(text)) => serde_json::from_str::<Vec<String>>(text).ok()?,
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                out.push(item.as_str()?.to_owned());
            }
            out
        }
        _ => return None,
    };
    if !kinds.iter().any(|kind| kind == "field_service_order") {
        return None;
    }
    Some(Policy {
        id,
        name,
        area: req_text(row, "area").unwrap_or_default(),
        version,
    })
}

fn reason_ok(reason: &str) -> Option<String> {
    let trimmed = reason.trim();
    if (3..=3000).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn visit_body(
    id: &str,
    action: DispatchAction,
    expected_version: i64,
    technician_id: Option<&str>,
    scheduled_at: Option<i64>,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    let mut body = serde_json::json!({
        "id": id,
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    if action.needs_schedule() {
        let Some(technician) = technician_id.map(str::trim).filter(|v| !v.is_empty()) else {
            return Err(ServiceError::Invalid("Choose a technician.".into()));
        };
        let Some(at) = scheduled_at.filter(|v| *v >= 1) else {
            return Err(ServiceError::Invalid("Choose a scheduled time.".into()));
        };
        body["technicianId"] = Value::String(technician.to_owned());
        body["scheduledAt"] = Value::from(at);
    }
    Ok(body.to_string())
}

#[allow(clippy::too_many_arguments)]
fn complete_body(
    id: &str,
    expected_version: i64,
    labor_minutes: i64,
    evidence: &str,
    customer_confirmation: &str,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    if !(0..=9_007_199_254_740_991).contains(&labor_minutes) {
        return Err(ServiceError::Invalid(
            "Enter labor minutes as a whole number of 0 or more.".into(),
        ));
    }
    let Some(evidence) = text4000(evidence) else {
        return Err(ServiceError::Invalid(
            "Describe the evidence captured in at least 3 characters.".into(),
        ));
    };
    let Some(customer_confirmation) = text4000(customer_confirmation) else {
        return Err(ServiceError::Invalid(
            "Record who confirmed the visit in at least 3 characters.".into(),
        ));
    };
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "complete",
        "expectedVersion": expected_version,
        "laborMinutes": labor_minutes,
        "evidence": evidence,
        "customerConfirmation": customer_confirmation,
        "reason": reason,
    })
    .to_string())
}

fn resume_body(id: &str, expected_version: i64, reason: &str) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "resume",
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn billing_release_body(
    id: &str,
    expected_version: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "release-billing",
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

#[allow(clippy::too_many_arguments)]
fn reserve_body(
    id: &str,
    expected_version: i64,
    warehouse_id: &str,
    product_id: &str,
    quantity_milli: i64,
    expires_at: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let warehouse_id = warehouse_id.trim();
    if warehouse_id.is_empty() {
        return Err(ServiceError::Invalid("Choose a spare and warehouse.".into()));
    }
    let product_id = product_id.trim();
    if product_id.is_empty() {
        return Err(ServiceError::Invalid("Choose a spare and warehouse.".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&quantity_milli) {
        return Err(ServiceError::Invalid(
            "Enter a quantity greater than zero.".into(),
        ));
    }
    if expires_at < 1 {
        return Err(ServiceError::Invalid(
            "Choose a reservation expiry in the future.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "reserve-part",
        "expectedVersion": expected_version,
        "warehouseId": warehouse_id,
        "productId": product_id,
        "quantityMilli": quantity_milli,
        "expiresAt": expires_at,
        "reason": reason,
    })
    .to_string())
}

fn reservation_of(row: &Value) -> Option<Reservation> {
    let object = row.as_object()?;
    if object.len() != 8 {
        return None;
    }
    for key in [
        "id",
        "orderId",
        "warehouseId",
        "productId",
        "quantityMilli",
        "consumedMilli",
        "releasedMilli",
        "expiresAt",
    ] {
        if !object.contains_key(key) {
            return None;
        }
    }
    let id = req_text(row, "id")?;
    let order_id = req_text(row, "orderId")?;
    let warehouse_id = req_text(row, "warehouseId")?;
    let product_id = req_text(row, "productId")?;
    if id.is_empty() || order_id.is_empty() || warehouse_id.is_empty() || product_id.is_empty() {
        return None;
    }
    let quantity_milli = req_int(row, "quantityMilli")?;
    let consumed_milli = req_int(row, "consumedMilli")?;
    let released_milli = req_int(row, "releasedMilli")?;
    let expires_at = req_int(row, "expiresAt")?;
    if quantity_milli < 1
        || consumed_milli < 0
        || released_milli < 0
        || consumed_milli.checked_add(released_milli)? > quantity_milli
    {
        return None;
    }
    Some(Reservation {
        id,
        order_id,
        warehouse_id,
        product_id,
        quantity_milli,
        consumed_milli,
        released_milli,
        expires_at,
    })
}

fn visit_exception_body(
    id: &str,
    expected_version: i64,
    reason: &str,
) -> Result<String, ServiceError> {
    if id.is_empty() {
        return Err(ServiceError::Invalid("job id is required".into()));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(ServiceError::Invalid(
            "Refresh the job before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(reason) else {
        return Err(ServiceError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "id": id,
        "action": "exception",
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn rows_of(parent: &Value, key: &str) -> Result<Vec<Value>, ServiceError> {
    parent
        .get(key)
        .and_then(Value::as_array)
        .map(Clone::clone)
        .ok_or_else(|| ServiceError::Unavailable(format!("missing {key}")))
}

fn person_of(row: &Value) -> Option<Person> {
    let id = req_text(row, "id")?;
    let name = req_text(row, "name")?;
    if id.is_empty() {
        return None;
    }
    Some(Person { id, name })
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
    fn into_error(self) -> ServiceError {
        match self {
            FetchError::Transport(message) => ServiceError::Unavailable(message),
            FetchError::Invalid(message) => ServiceError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 => ServiceError::Unauthorized,
                403 => ServiceError::Forbidden,
                404 => ServiceError::NotFound,
                409 => ServiceError::Conflict(message),
                400 | 422 => ServiceError::Invalid(message),
                _ => ServiceError::Unavailable(message),
            },
        }
    }
}

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn opt_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => Some(String::new()),
        _ => None,
    }
}

fn opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::Number(number)) => number.as_i64().map(Some),
        _ => None,
    }
}

fn flag_of(row: &Value, key: &str) -> Option<bool> {
    match row.get(key) {
        Some(Value::Bool(value)) => Some(*value),
        Some(Value::Number(number)) => number.as_i64().and_then(|value| match value {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }),
        Some(Value::Null) | None => Some(false),
        _ => None,
    }
}

fn job_of(row: &Value) -> Option<Job> {
    let id = req_text(row, "id")?;
    let issue = req_text(row, "issue")?;
    if id.is_empty() || issue.is_empty() {
        return None;
    }
    Some(Job {
        id,
        issue,
        site: req_text(row, "site")?,
        status: req_text(row, "status")?,
        technician: req_text(row, "technician_id")?,
        scheduled_at: opt_int(row, "scheduled_at")?,
        version: req_int(row, "version")?,
        exception_reason: opt_text(row, "exception_reason")?,
        can_work: flag_of(row, "can_work")?,
        can_release_billing: flag_of(row, "can_release_billing")?,
    })
}

fn exception_of(row: &Value) -> Option<Exception> {
    let id = req_text(row, "id")?;
    let title = req_text(row, "title")?;
    if id.is_empty() || title.is_empty() {
        return None;
    }
    Some(Exception {
        id,
        title,
        issue: req_text(row, "issue")?,
        status: req_text(row, "status")?,
        priority: req_text(row, "priority")?,
        area: req_text(row, "area")?,
        source_id: req_text(row, "source_id")?,
        version: req_int(row, "version")?,
        resolved_by: match row.get("resolved_by") {
            Some(Value::Null) | None => None,
            Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
            Some(Value::String(_)) => None,
            _ => return None,
        },
    })
}

fn support_detail_of(
    data: &Value,
    id: &str,
    company: Option<&str>,
) -> Result<SupportDetail, ServiceError> {
    let malformed = || ServiceError::Unavailable("malformed support case".into());
    let raw = data
        .get("row")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    array_of(data, "history")?;
    for key in ["canWork", "canManage", "canReport", "canConfirm"] {
        bool_of(data, key)?;
        if data.get(key).and_then(Value::as_bool) != Some(false) {
            return Err(malformed());
        }
    }
    let managed = data
        .get("managedInFieldService")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let row_id = req_text(raw, "id").ok_or_else(malformed)?;
    if row_id != id {
        return Err(ServiceError::Unavailable("support id mismatch".into()));
    }
    let row_company = req_text(raw, "company_id")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if company.is_some_and(|expected| expected != row_company) {
        return Err(ServiceError::Unavailable("support company mismatch".into()));
    }
    let source_kind = req_text(raw, "source_kind").ok_or_else(malformed)?;
    if !matches!(
        source_kind.as_str(),
        "field_service" | "sales_order" | "general" | "pos_sale" | "pms_record" | "asset"
    ) {
        return Err(malformed());
    }
    if managed != (source_kind == "field_service") {
        return Err(malformed());
    }
    let version = req_int(raw, "version").ok_or_else(malformed)?;
    if !(1..=9_007_199_254_740_991).contains(&version) {
        return Err(malformed());
    }
    Ok(SupportDetail {
        support: Support {
            id: row_id,
            title: req_text(raw, "title").ok_or_else(malformed)?,
            issue: req_text(raw, "issue").ok_or_else(malformed)?,
            status: req_text(raw, "status").ok_or_else(malformed)?,
            source_kind,
            version,
        },
        managed_in_field_service: managed,
        history: rows_of(data, "history")?,
    })
}

fn data_of(body: &str) -> Result<Value, ServiceError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ServiceError::Unavailable(error.to_string()))?;
    match root.get("data") {
        Some(value) if value.is_object() => Ok(value.clone()),
        Some(_) => Err(ServiceError::Unavailable("data is not an object".into())),
        None => Err(ServiceError::Unavailable("missing data envelope".into())),
    }
}

fn array_of(parent: &Value, key: &str) -> Result<(), ServiceError> {
    match parent.get(key) {
        Some(Value::Array(_)) => Ok(()),
        _ => Err(ServiceError::Unavailable(format!("missing {key}"))),
    }
}

fn bool_of(parent: &Value, key: &str) -> Result<(), ServiceError> {
    match parent.get(key) {
        Some(Value::Bool(_)) => Ok(()),
        _ => Err(ServiceError::Unavailable(format!("missing {key}"))),
    }
}

fn job_detail_of(data: &Value, id: &str) -> Result<JobDetail, ServiceError> {
    let raw = data
        .get("order")
        .filter(|value| value.is_object())
        .ok_or_else(|| ServiceError::Unavailable("missing order".into()))?;
    let spares = data
        .get("spares")
        .filter(|value| value.is_object())
        .ok_or_else(|| ServiceError::Unavailable("missing spares".into()))?;
    array_of(spares, "stock")?;
    array_of(spares, "lots")?;
    for key in ["parts", "consumptions", "history"] {
        array_of(data, key)?;
    }
    let billing = match data.get("billing") {
        Some(Value::Null) => None,
        Some(value @ Value::Object(_)) => Some(value.clone()),
        _ => return Err(ServiceError::Unavailable("missing billing".into())),
    };
    bool_of(data, "canEditVisitFiles")?;
    let can_edit_visit_files = data
        .get("canEditVisitFiles")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let can_use_parts = flag_of(data, "canUseParts")
        .ok_or_else(|| ServiceError::Unavailable("malformed canUseParts".into()))?;
    let job = job_of(raw).ok_or_else(|| ServiceError::Unavailable("malformed job".into()))?;
    if job.id != id {
        return Err(ServiceError::Unavailable("job id mismatch".into()));
    }
    Ok(JobDetail {
        job,
        can_use_parts,
        can_edit_visit_files,
        parts: rows_of(data, "parts")?,
        consumptions: rows_of(data, "consumptions")?,
        history: rows_of(data, "history")?,
        stock: rows_of(spares, "stock")?,
        lots: rows_of(spares, "lots")?,
        billing,
    })
}

impl<T: Transport + Send + Sync> ServicePort for HttpServicePort<T> {
    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("orders")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing orders in Service response".into())
                })?;
            let items = rows
                .iter()
                .map(|row| {
                    job_of(row).ok_or_else(|| ServiceError::Unavailable("malformed job row".into()))
                })
                .collect::<Result<Vec<Job>, ServiceError>>()?;
            Ok(JobPage { items })
        })
    }

    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>> {
        Box::pin(async move { Ok(self.job_detail_now(id)?.map(|detail| detail.job)) })
    }

    fn get_job_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JobDetail>> {
        Box::pin(async move { self.job_detail_now(id) })
    }

    fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("people")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing people in Service response".into())
                })?;
            let can_write = data
                .get("canWrite")
                .and_then(Value::as_bool)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing canWrite in Service response".into())
                })?;
            let people = rows
                .iter()
                .map(|row| {
                    person_of(row)
                        .ok_or_else(|| ServiceError::Unavailable("malformed person row".into()))
                })
                .collect::<Result<Vec<Person>, ServiceError>>()?;
            Ok(DispatchRoster { people, can_write })
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn visit_action<'a>(
        &'a self,
        id: &'a str,
        action: DispatchAction,
        expected_version: i64,
        technician_id: Option<&'a str>,
        scheduled_at: Option<i64>,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = visit_body(
                id,
                action,
                expected_version,
                technician_id,
                scheduled_at,
                reason,
            )?;
            self.post("", &body, key.trim())?;
            match self.job_detail_now(id)? {
                Some(detail) => Ok(detail.job),
                None => Err(ServiceError::Unavailable(
                    "Saved, but the updated job could not be re-read. Refresh the jobs list."
                        .into(),
                )),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn complete_visit<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        labor_minutes: i64,
        evidence: &'a str,
        customer_confirmation: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = complete_body(
                id,
                expected_version,
                labor_minutes,
                evidence,
                customer_confirmation,
                reason,
            )?;
            self.post("", &body, key.trim())?;
            match self.job_detail_now(id)? {
                Some(detail) => Ok(detail.job),
                None => Err(ServiceError::Unavailable(
                    "Saved, but the updated job could not be re-read. Refresh the jobs list."
                        .into(),
                )),
            }
        })
    }

    fn resume_visit<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = resume_body(id, expected_version, reason)?;
            self.post("", &body, key.trim())?;
            match self.job_detail_now(id)? {
                Some(detail) => Ok(detail.job),
                None => Err(ServiceError::Unavailable(
                    "Saved, but the updated job could not be re-read. Refresh the jobs list."
                        .into(),
                )),
            }
        })
    }

    fn report_visit_exception<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = visit_exception_body(id, expected_version, reason)?;
            self.post("", &body, key.trim())?;
            match self.job_detail_now(id)? {
                Some(detail) => Ok(detail.job),
                None => Err(ServiceError::Unavailable(
                    "Saved, but the updated job could not be re-read. Refresh the jobs list."
                        .into(),
                )),
            }
        })
    }

    fn release_billing<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = billing_release_body(id, expected_version, reason)?;
            self.post("", &body, key.trim())?;
            match self.job_detail_now(id)? {
                Some(detail) => Ok(detail.job),
                None => Err(ServiceError::Unavailable(
                    "Saved, but the updated job could not be re-read. Refresh the jobs list."
                        .into(),
                )),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn reserve_part<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        warehouse_id: &'a str,
        product_id: &'a str,
        quantity_milli: i64,
        expires_at: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Reservation> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = reserve_body(
                id,
                expected_version,
                warehouse_id,
                product_id,
                quantity_milli,
                expires_at,
                reason,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt_err = || {
                ServiceError::Unavailable(
                    "Saved, but the reservation receipt could not be verified. Refresh the job."
                        .into(),
                )
            };
            if data.as_object().map(|object| object.len()) != Some(3)
                || req_text(&data, "id").as_deref() != Some(id)
                || req_text(&data, "status")
                    .filter(|status| !status.is_empty())
                    .is_none()
                || req_int(&data, "version") != Some(expected_version + 1)
            {
                return Err(receipt_err());
            }
            let reservation_id = format!("field-part-{trimmed_key}");
            let saved_err = || {
                ServiceError::Unavailable(
                    "Saved, but the updated job could not be re-read. Refresh the jobs list."
                        .into(),
                )
            };
            let reservation = match self.reservation_now(id, &reservation_id)? {
                Some(found)
                    if found.id == reservation_id
                        && found.order_id == id
                        && found.warehouse_id == warehouse_id.trim()
                        && found.product_id == product_id.trim()
                        && found.quantity_milli == quantity_milli
                        && found.expires_at == expires_at =>
                {
                    found
                }
                _ => return Err(saved_err()),
            };
            match self.job_detail_now(id)? {
                Some(detail)
                    if detail.job.version == expected_version + 1
                        && matches!(detail.job.status.as_str(), "open" | "scheduled") =>
                {
                    Ok(reservation)
                }
                _ => Err(saved_err()),
            }
        })
    }

    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
        Box::pin(async move {
            let reply = self.get("/operations")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("exceptions")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing exceptions in Service response".into())
                })?;
            let items = rows
                .iter()
                .map(|row| {
                    exception_of(row)
                        .ok_or_else(|| ServiceError::Unavailable("malformed exception row".into()))
                })
                .collect::<Result<Vec<Exception>, ServiceError>>()?;
            Ok(ExceptionPage { items })
        })
    }

    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>> {
        Box::pin(async move {
            Ok(self
                .exception_detail_now(id)?
                .map(|detail| detail.exception))
        })
    }

    fn get_exception_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExceptionDetail>> {
        Box::pin(async move { self.exception_detail_now(id) })
    }

    fn get_support<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SupportDetail>> {
        Box::pin(async move { self.support_now(id) })
    }

    #[allow(clippy::too_many_arguments)]
    fn exception_action<'a>(
        &'a self,
        id: &'a str,
        action: ExceptionAction,
        expected_version: i64,
        owner_id: Option<&'a str>,
        resolution: Option<&'a str>,
        priority: Option<&'a str>,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Exception> {
        Box::pin(async move {
            self.check_record(id, "exception id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = exception_body(
                action,
                expected_version,
                owner_id,
                resolution,
                priority,
                reason,
            )?;
            self.post(&format!("/operations/{}", escape(id)), &body, key.trim())?;
            match self.exception_detail_now(id)? {
                Some(detail) => Ok(detail.exception),
                None => Err(ServiceError::Unavailable(
                    "Saved, but the updated exception could not be re-read. Refresh the exceptions list."
                        .into(),
                )),
            }
        })
    }

    fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
        Box::pin(async move { self.open_context_now() })
    }

    #[allow(clippy::too_many_arguments)]
    fn open_exception<'a>(
        &'a self,
        job_id: &'a str,
        source_version: i64,
        policy_id: &'a str,
        policy_version: i64,
        title: &'a str,
        issue: &'a str,
        priority: &'a str,
        owner_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, Exception> {
        Box::pin(async move {
            self.check_record(job_id, "job id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = open_body(
                job_id,
                source_version,
                policy_id,
                policy_version,
                title,
                issue,
                priority,
                owner_id,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("/operations", &body, trimmed_key)?;
            let data = data_of(&reply.body)?;
            let receipt_err = || {
                ServiceError::Unavailable(
                    "Saved, but the exception receipt could not be verified. Refresh the exceptions list."
                        .into(),
                )
            };
            let expected_id = format!("operations-exception-{trimmed_key}");
            let new_id = req_text(&data, "id")
                .filter(|value| !value.is_empty())
                .ok_or_else(|| receipt_err())?;
            if new_id != expected_id
                || req_text(&data, "status").as_deref() != Some("open")
                || req_int(&data, "version") != Some(1)
            {
                return Err(receipt_err());
            }
            match self.exception_detail_now(&new_id)? {
                Some(detail)
                    if detail.exception.id == expected_id
                        && detail.exception.source_id == job_id
                        && detail.exception.title == title.trim()
                        && detail.exception.issue == issue.trim()
                        && detail.exception.priority == priority.trim()
                        && detail.exception.status == "open"
                        && detail.exception.version == 1
                        && detail.owner_id.as_deref() == Some(owner_id.trim())
                        && detail.policy_id.as_deref() == Some(policy_id.trim()) =>
                {
                    Ok(detail.exception)
                }
                _ => Err(ServiceError::Unavailable(
                    "Saved, but the updated exception could not be re-read. Refresh the exceptions list."
                        .into(),
                )),
            }
        })
    }

    fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
        Box::pin(async move { self.collaboration_now() })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_relation<'a>(
        &'a self,
        source_type: &'a str,
        source_id: &'a str,
        target_type: &'a str,
        target_id: &'a str,
        relation: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = relation_create_body(
                source_type,
                source_id,
                target_type,
                target_id,
                relation,
                reason,
            )?;
            let trimmed_key = key.trim();
            let reply = self.post("/collaboration", &body, trimmed_key)?;
            let receipt = receipt_of(
                &reply.body,
                &format!("record-relation-{trimmed_key}"),
                1,
                "active",
            )?;
            let page = self.collaboration_now()?;
            if page.relations.iter().any(|row| row.id == receipt.id) {
                Ok(receipt)
            } else {
                Err(ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ))
            }
        })
    }

    fn remove_relation<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            self.check_record(id, "relation id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = relation_remove_body(id, expected_version, reason)?;
            let reply = self.post("/collaboration", &body, key.trim())?;
            let receipt = receipt_of(&reply.body, id, expected_version + 1, "removed")?;
            let page = self.collaboration_now()?;
            if !page.relations.iter().any(|row| row.id == id) {
                Ok(receipt)
            } else {
                Err(ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ))
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_card<'a>(
        &'a self,
        source_id: &'a str,
        title: &'a str,
        owner_id: &'a str,
        due_at: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = card_create_body(source_id, title, owner_id, due_at, reason)?;
            let trimmed_key = key.trim();
            let reply = self.post("/collaboration", &body, trimmed_key)?;
            let receipt =
                receipt_of(&reply.body, &format!("action-card-{trimmed_key}"), 1, "open")?;
            let page = self.collaboration_now()?;
            if page
                .cards
                .iter()
                .any(|card| card.id == receipt.id && card.status == "open" && card.version == 1)
            {
                Ok(receipt)
            } else {
                Err(ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ))
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn change_card<'a>(
        &'a self,
        id: &'a str,
        action: CardAct,
        expected_version: i64,
        owner_id: Option<&'a str>,
        due_at: Option<i64>,
        evidence: Option<&'a str>,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, CollabReceipt> {
        Box::pin(async move {
            self.check_record(id, "action card id is required")?;
            if key.trim().is_empty() {
                return Err(ServiceError::Invalid("Idempotency key is required.".into()));
            }
            let body = card_change_body(
                id,
                action,
                expected_version,
                owner_id,
                due_at,
                evidence,
                reason,
            )?;
            let reply = self.post("/collaboration", &body, key.trim())?;
            let receipt = receipt_of(
                &reply.body,
                id,
                expected_version + 1,
                action.receipt_status(),
            )?;
            let page = self.collaboration_now()?;
            if page.cards.iter().any(|card| {
                card.id == id
                    && card.version == expected_version + 1
                    && card.status == action.receipt_status()
            }) {
                Ok(receipt)
            } else {
                Err(ServiceError::Unavailable(
                    "Saved, but the updated collaboration list could not be re-read. Refresh the list."
                        .into(),
                ))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct Stub {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        reply: Arc<(u16, String)>,
    }

    impl Stub {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Stub {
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
            let (status, body) = self.reply.as_ref();
            Ok(TransportResponse {
                status: *status,
                body: body.clone(),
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
            let (status, body) = self.reply.as_ref();
            Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            })
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "PATCH".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            let (status, body) = self.reply.as_ref();
            Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            })
        }
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    fn port(stub: Stub) -> HttpServicePort<Stub> {
        HttpServicePort::new("http://127.0.0.1:4100", "acme", vec![], stub)
    }

    #[test]
    fn visit_body_schedule_shape() {
        let body = visit_body(
            "job1",
            DispatchAction::Schedule,
            3,
            Some("tech1"),
            Some(1_700_003_600_000),
            "  Booked visit  ",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "schedule");
        assert_eq!(value["expectedVersion"], 3);
        assert_eq!(value["technicianId"], "tech1");
        assert_eq!(value["scheduledAt"], 1_700_003_600_000_i64);
        assert_eq!(value["reason"], "Booked visit");
        assert!(value.get("entity").is_none());
    }

    #[test]
    fn visit_body_dispatch_omits_schedule_fields() {
        let body =
            visit_body("job1", DispatchAction::Dispatch, 4, None, None, "Ready now").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["action"], "dispatch");
        assert!(value.get("technicianId").is_none());
        assert!(value.get("scheduledAt").is_none());
    }

    #[test]
    fn visit_body_rejects_local_gaps() {
        assert!(matches!(
            visit_body("", DispatchAction::Start, 1, None, None, "Go now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body("job1", DispatchAction::Start, 0, None, None, "Go now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body(
                "job1",
                DispatchAction::Start,
                9_007_199_254_740_992,
                None,
                None,
                "Go now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body("job1", DispatchAction::Start, 1, None, None, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body(
                "job1",
                DispatchAction::Schedule,
                1,
                None,
                Some(5),
                "Book it"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body(
                "job1",
                DispatchAction::Schedule,
                1,
                Some("t1"),
                None,
                "Book it"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_body(
                "job1",
                DispatchAction::Schedule,
                1,
                Some("t1"),
                Some(0),
                "Book it"
            ),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn action_state_gates_match_domain() {
        assert!(DispatchAction::Schedule.allows("open"));
        assert!(DispatchAction::Schedule.allows("scheduled"));
        assert!(!DispatchAction::Schedule.allows("dispatched"));
        assert!(DispatchAction::Dispatch.allows("scheduled"));
        assert!(!DispatchAction::Dispatch.allows("open"));
        assert!(DispatchAction::Start.allows("dispatched"));
        assert!(!DispatchAction::Start.allows("scheduled"));
    }

    #[test]
    fn roster_parses_people_and_can_write() {
        let stub = Stub::new(
            200,
            r#"{"data":{"people":[{"id":"tech1","name":"Tech One","branch_id":"b1"}],"canWrite":true}}"#,
        );
        let roster = run(port(stub.clone()).dispatch_roster()).expect("roster");
        assert!(roster.can_write);
        assert_eq!(
            roster.people,
            vec![Person {
                id: "tech1".to_owned(),
                name: "Tech One".to_owned(),
            }]
        );
        assert_eq!(stub.calls().len(), 1);
        assert_eq!(
            stub.calls()[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/workspace"
        );
    }

    #[test]
    fn roster_malformed_people_fail_closed() {
        let stub = Stub::new(200, r#"{"data":{"people":[{"id":"t1"}],"canWrite":true}}"#);
        let err = run(port(stub).dispatch_roster()).expect_err("must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let stub = Stub::new(200, r#"{"data":{"people":[]}}"#);
        let err = run(port(stub).dispatch_roster()).expect_err("must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn visit_action_posts_then_rereads_job() {
        let stub = Stub::new(
            200,
            r#"{"data":{"order":{"id":"job1","version":4,"status":"dispatched","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}"#,
        );
        let job = run(port(stub.clone()).visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-1",
        ))
        .expect("job");
        assert_eq!(job.status, "dispatched");
        assert_eq!(job.version, 4);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "dispatch");
        assert_eq!(sent["expectedVersion"], 3);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn visit_action_conflict_and_denied_map() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).visit_action(
            "job1",
            DispatchAction::Dispatch,
            3,
            None,
            None,
            "Ready now",
            "key-2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(_)));
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"FIELD_SERVICE_OWNER_REQUIRED","message":"The technician or an eligible reviewer must perform this action."}}"#,
        );
        let err = run(port(stub).visit_action(
            "job1",
            DispatchAction::Start,
            3,
            None,
            None,
            "Begin work",
            "key-3",
        ))
        .expect_err("denied");
        assert_eq!(err, ServiceError::Forbidden);
    }

    #[test]
    fn visit_action_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).visit_action(
            "job1",
            DispatchAction::Schedule,
            3,
            None,
            None,
            "Book it",
            "key-4",
        ))
        .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    fn exception_body_text() -> &'static str {
        r#"{"data":{"row":{"id":"exc1","title":"Missed visit","issue":"No answer","status":"acknowledged","priority":"high","area":"field","source_id":"job1","version":4,"owner_id":"user1","policy_id":"pol1"},"history":[{"action":"acknowledge"}],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false}}"#
    }

    #[test]
    fn exception_body_field_shapes() {
        let body = exception_body(
            ExceptionAction::Assign,
            4,
            Some(" user2 "),
            Some("ignored text"),
            Some("critical"),
            "  Taking this one  ",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["action"], "assign");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["ownerId"], "user2");
        assert_eq!(value["reason"], "Taking this one");
        assert!(value.get("resolution").is_none());
        assert!(value.get("priority").is_none());
        assert!(value.get("escalationOwnerId").is_none());

        let body = exception_body(
            ExceptionAction::Escalate,
            4,
            Some("user9"),
            None,
            None,
            "Needs backup",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["escalationOwnerId"], "user9");
        assert!(value.get("ownerId").is_none());

        let body = exception_body(
            ExceptionAction::Resolve,
            5,
            None,
            Some("  Site visited and fixed  "),
            None,
            "Work finished",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["resolution"], "Site visited and fixed");

        let body = exception_body(
            ExceptionAction::Prioritize,
            2,
            None,
            None,
            Some("critical"),
            "Customer waiting",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["priority"], "critical");

        let body = exception_body(
            ExceptionAction::Acknowledge,
            1,
            None,
            None,
            None,
            "Seen now",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["action"], "acknowledge");
        assert!(value.get("ownerId").is_none());
    }

    #[test]
    fn exception_body_rejects_local_gaps() {
        assert!(matches!(
            exception_body(ExceptionAction::Start, 0, None, None, None, "Begin work"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(ExceptionAction::Start, 1, None, None, None, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(ExceptionAction::Assign, 1, None, None, None, "Take it"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(
                ExceptionAction::Assign,
                1,
                Some(&"x".repeat(181)),
                None,
                None,
                "Take it"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(
                ExceptionAction::Resolve,
                1,
                None,
                Some("no"),
                None,
                "Done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            exception_body(
                ExceptionAction::Prioritize,
                1,
                None,
                None,
                Some("urgent"),
                "Raise it"
            ),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn exception_action_gates_match_domain() {
        assert!(ExceptionAction::Acknowledge.allows("open"));
        assert!(!ExceptionAction::Acknowledge.allows("acknowledged"));
        assert!(ExceptionAction::Start.allows("acknowledged"));
        assert!(ExceptionAction::Start.allows("escalated"));
        assert!(ExceptionAction::Resolve.allows("in_progress"));
        assert!(ExceptionAction::Approve.allows("awaiting_review"));
        assert!(ExceptionAction::Reject.allows("awaiting_review"));
        assert!(ExceptionAction::Close.allows("resolved"));
        assert!(ExceptionAction::Reopen.allows("closed"));
        assert!(ExceptionAction::Assign.allows("awaiting_review"));
        assert!(!ExceptionAction::Assign.allows("resolved"));
        assert!(ExceptionAction::Prioritize.allows("escalated"));
        assert!(!ExceptionAction::Prioritize.allows("awaiting_review"));
        assert!(ExceptionAction::Escalate.allows("open"));
        assert!(!ExceptionAction::Escalate.allows("escalated"));
        assert!(ExceptionAction::Cancel.allows("in_progress"));
        assert!(ExceptionAction::Assign.manages());
        assert!(ExceptionAction::Approve.manages());
        assert!(ExceptionAction::Cancel.manages());
        assert!(!ExceptionAction::Acknowledge.manages());
        assert!(!ExceptionAction::Resolve.manages());
    }

    #[test]
    fn exception_detail_parses_flags_history_source() {
        let stub = Stub::new(200, exception_body_text());
        let detail = run(port(stub.clone()).get_exception_detail("exc1"))
            .expect("detail")
            .expect("some");
        assert!(detail.can_write);
        assert!(!detail.can_review);
        assert_eq!(detail.owner_id.as_deref(), Some("user1"));
        assert_eq!(detail.policy_id.as_deref(), Some("pol1"));
        assert_eq!(detail.history.len(), 1);
        assert_eq!(detail.source["title"], "Compressor fault");
        assert_eq!(detail.exception.status, "acknowledged");
        assert_eq!(stub.calls()[0].0, "GET");
        assert!(stub.calls()[0].1.ends_with("/operations/exc1"));
    }

    #[test]
    fn exception_detail_actor_falls_back_to_operations_list() {
        let stub = StubSeq::new(&[
            (200, exception_body_text()),
            (
                200,
                r#"{"data":{"exceptions":[],"actorId":"user9","canWrite":true,"canReview":false},"context":{}}"#,
            ),
        ]);
        let detail = run(seq_port(stub.clone()).get_exception_detail("exc1"))
            .expect("detail")
            .expect("some");
        assert_eq!(detail.actor_id.as_deref(), Some("user9"));
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[0].1.ends_with("/operations/exc1"));
        assert!(calls[1].1.ends_with("/field-service/operations"));
    }

    #[test]
    fn exception_detail_actor_missing_stays_unknown() {
        let stub = Stub::new(200, exception_body_text());
        let detail = run(port(stub).get_exception_detail("exc1"))
            .expect("detail")
            .expect("some");
        assert_eq!(detail.actor_id, None);
    }

    #[test]
    fn exception_action_posts_then_rereads() {
        let stub = Stub::new(200, exception_body_text());
        let exc = run(port(stub.clone()).exception_action(
            "exc1",
            ExceptionAction::Acknowledge,
            3,
            None,
            None,
            None,
            "Seen now",
            "key-9",
        ))
        .expect("exc");
        assert_eq!(exc.id, "exc1");
        let calls = stub.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/operations/exc1"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-9"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "acknowledge");
        assert_eq!(sent["expectedVersion"], 3);
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1].1.ends_with("/operations/exc1"));
        assert_eq!(calls[2].0, "GET");
        assert!(calls[2].1.ends_with("/field-service/operations"));
    }

    #[test]
    fn exception_action_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"OPERATIONS_STATE_CHANGED","message":"Review the current exception state."}}"#,
        );
        let err = run(port(stub).exception_action(
            "exc1",
            ExceptionAction::Start,
            3,
            None,
            None,
            None,
            "Begin work",
            "key-10",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(_)));
    }

    #[test]
    fn complete_body_field_shapes() {
        let body = complete_body(
            "job1",
            4,
            90,
            "  Photo of repaired compressor  ",
            "  Site manager confirmed by phone  ",
            "  Work finished and tested  ",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "complete");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["laborMinutes"], 90);
        assert_eq!(value["evidence"], "Photo of repaired compressor");
        assert_eq!(
            value["customerConfirmation"],
            "Site manager confirmed by phone"
        );
        assert_eq!(value["reason"], "Work finished and tested");
        assert!(value.get("technicianId").is_none());
        let body = complete_body(
            "job1",
            1,
            0,
            "Evidence noted",
            "Confirmed on site",
            "No labor booked",
        )
        .expect("zero labor body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["laborMinutes"], 0);
    }

    #[test]
    fn complete_body_rejects_local_gaps() {
        assert!(matches!(
            complete_body(
                "",
                1,
                10,
                "Evidence noted",
                "Confirmed on site",
                "Work done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body(
                "job1",
                0,
                10,
                "Evidence noted",
                "Confirmed on site",
                "Work done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body(
                "job1",
                1,
                -1,
                "Evidence noted",
                "Confirmed on site",
                "Work done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body(
                "job1",
                1,
                9_007_199_254_740_992,
                "Evidence noted",
                "Confirmed on site",
                "Work done now"
            ),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body("job1", 1, 10, "no", "Confirmed on site", "Work done now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body("job1", 1, 10, "Evidence noted", "no", "Work done now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            complete_body("job1", 1, 10, "Evidence noted", "Confirmed on site", "no"),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn complete_visit_posts_then_rereads_job() {
        let stub = Stub::new(
            200,
            r#"{"data":{"order":{"id":"job1","version":5,"status":"completed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}"#,
        );
        let job = run(port(stub.clone()).complete_visit(
            "job1",
            4,
            90,
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-complete-1",
        ))
        .expect("job");
        assert_eq!(job.status, "completed");
        assert_eq!(job.version, 5);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-complete-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "complete");
        assert_eq!(sent["laborMinutes"], 90);
        assert_eq!(sent["expectedVersion"], 4);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn complete_visit_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).complete_visit(
            "job1",
            4,
            90,
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-complete-2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(_)));
    }

    #[test]
    fn complete_visit_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).complete_visit(
            "job1",
            4,
            90,
            "no",
            "Site manager confirmed by phone",
            "Work finished and tested",
            "key-complete-3",
        ))
        .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn resume_body_field_shapes() {
        let body = resume_body("job1", 4, "  Access restored  ").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "resume");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["reason"], "Access restored");
        assert!(value.get("technicianId").is_none());
        assert!(value.get("scheduledAt").is_none());
        assert!(value.get("laborMinutes").is_none());
    }

    #[test]
    fn resume_body_rejects_local_gaps() {
        assert!(matches!(
            resume_body("", 1, "Access restored"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            resume_body("job1", 0, "Access restored"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            resume_body("job1", 9_007_199_254_740_992, "Access restored"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            resume_body("job1", 1, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            resume_body("job1", 1, &"x".repeat(3001)),
            Err(ServiceError::Invalid(_))
        ));
        assert!(resume_body("job1", 1, &"x".repeat(3000)).is_ok());
    }

    #[test]
    fn resume_visit_posts_then_rereads_job() {
        let stub = Stub::new(
            200,
            r#"{"data":{"order":{"id":"job1","version":5,"status":"in_visit","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}"#,
        );
        let job =
            run(port(stub.clone()).resume_visit("job1", 4, "Access restored", "key-resume-1"))
                .expect("job");
        assert_eq!(job.status, "in_visit");
        assert_eq!(job.version, 5);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-resume-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "resume");
        assert_eq!(sent["expectedVersion"], 4);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn resume_visit_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).resume_visit("job1", 4, "Access restored", "key-resume-2"))
            .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(_)));
    }

    #[test]
    fn resume_visit_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).resume_visit("job1", 4, "no", "key-resume-3"))
            .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn visit_exception_body_field_shapes() {
        let body = visit_exception_body("job1", 4, "  No access to plant room  ").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "exception");
        assert_eq!(value["expectedVersion"], 4);
        assert_eq!(value["reason"], "No access to plant room");
        assert!(value.get("technicianId").is_none());
        assert!(value.get("scheduledAt").is_none());
        assert!(value.get("laborMinutes").is_none());
        assert!(value.get("evidence").is_none());
    }

    #[test]
    fn visit_exception_body_rejects_local_gaps() {
        assert!(matches!(
            visit_exception_body("", 1, "No access to plant room"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_exception_body("job1", 0, "No access to plant room"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_exception_body("job1", 9_007_199_254_740_992, "No access to plant room"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_exception_body("job1", 1, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            visit_exception_body("job1", 1, &"x".repeat(3001)),
            Err(ServiceError::Invalid(_))
        ));
        assert!(visit_exception_body("job1", 1, &"x".repeat(3000)).is_ok());
    }

    #[test]
    fn visit_exception_posts_then_rereads_job() {
        let stub = Stub::new(
            200,
            r#"{"data":{"order":{"id":"job1","version":5,"status":"exception","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":"No access to plant room"},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null}}"#,
        );
        let job = run(port(stub.clone()).report_visit_exception(
            "job1",
            4,
            "No access to plant room",
            "key-exception-1",
        ))
        .expect("job");
        assert_eq!(job.status, "exception");
        assert_eq!(job.version, 5);
        assert_eq!(job.exception_reason, "No access to plant room");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-exception-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "exception");
        assert_eq!(sent["expectedVersion"], 4);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn visit_exception_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).report_visit_exception(
            "job1",
            4,
            "No access to plant room",
            "key-exception-2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(_)));
    }

    #[test]
    fn visit_exception_denial_maps() {
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"FIELD_SERVICE_OWNER_REQUIRED","message":"The technician or an eligible reviewer must perform this action."}}"#,
        );
        let err = run(port(stub).report_visit_exception(
            "job1",
            4,
            "No access to plant room",
            "key-exception-3",
        ))
        .expect_err("denied");
        assert_eq!(err, ServiceError::Forbidden);
    }

    #[test]
    fn visit_exception_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err =
            run(port(stub.clone()).report_visit_exception("job1", 4, "no", "key-exception-4"))
                .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn billing_release_body_field_shapes() {
        let body = billing_release_body("job1", 5, "  Evidence reviewed and priced  ")
            .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "release-billing");
        assert_eq!(value["expectedVersion"], 5);
        assert_eq!(value["reason"], "Evidence reviewed and priced");
        assert!(value.get("technicianId").is_none());
        assert!(value.get("scheduledAt").is_none());
        assert!(value.get("laborMinutes").is_none());
        assert!(value.get("evidence").is_none());
    }

    #[test]
    fn billing_release_body_rejects_local_gaps() {
        assert!(matches!(
            billing_release_body("", 1, "Evidence reviewed and priced"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            billing_release_body("job1", 0, "Evidence reviewed and priced"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            billing_release_body("job1", 9_007_199_254_740_992, "Evidence reviewed and priced"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            billing_release_body("job1", 1, "no"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            billing_release_body("job1", 1, &"x".repeat(3001)),
            Err(ServiceError::Invalid(_))
        ));
        assert!(billing_release_body("job1", 1, &"x".repeat(3000)).is_ok());
    }

    #[test]
    fn billing_release_posts_then_rereads_job() {
        let stub = Stub::new(
            200,
            r#"{"data":{"order":{"id":"job1","version":6,"status":"billed","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":1},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":{"id":"field-billing-k1","amount_minor":1500}}}"#,
        );
        let job = run(port(stub.clone()).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-1",
        ))
        .expect("job");
        assert_eq!(job.status, "billed");
        assert_eq!(job.version, 6);
        assert!(job.can_release_billing);
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "key-billing-1"));
        assert!(!calls[0]
            .2
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("origin")));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "release-billing");
        assert_eq!(sent["expectedVersion"], 5);
        assert_eq!(calls[1].0, "GET");
    }

    #[test]
    fn billing_release_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"FIELD_SERVICE_STATE_CHANGED","message":"Refresh the service order before continuing."}}"#,
        );
        let err = run(port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(_)));
    }

    #[test]
    fn billing_release_independence_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"INDEPENDENT_BILLING_RELEASE_REQUIRED","message":"A different eligible reviewer must release billing."}}"#,
        );
        let err = run(port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-3",
        ))
        .expect_err("independence conflict");
        assert!(matches!(err, ServiceError::Conflict(_)));
    }

    #[test]
    fn billing_release_denial_maps() {
        let stub = Stub::new(
            403,
            r#"{"error":{"code":"FIELD_SERVICE_OWNER_REQUIRED","message":"The technician or an eligible reviewer must perform this action."}}"#,
        );
        let err = run(port(stub).release_billing(
            "job1",
            5,
            "Evidence reviewed and priced",
            "key-billing-4",
        ))
        .expect_err("denied");
        assert_eq!(err, ServiceError::Forbidden);
    }

    #[test]
    fn billing_release_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).release_billing("job1", 5, "no", "key-billing-5"))
            .expect_err("invalid");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[derive(Clone)]
    struct StubSeq {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        replies: Arc<Mutex<std::collections::VecDeque<(u16, String)>>>,
    }

    impl StubSeq {
        fn new(replies: &[(u16, &str)]) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(
                    replies
                        .iter()
                        .map(|(status, body)| (*status, (*body).to_owned()))
                        .collect(),
                )),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }

        fn next(&self) -> TransportResponse {
            let found = self
                .replies
                .lock()
                .expect("reply lock")
                .pop_front()
                .unwrap_or((500, "{}".to_owned()));
            TransportResponse {
                status: found.0,
                body: found.1,
            }
        }
    }

    impl Transport for StubSeq {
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
            Ok(self.next())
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
            Ok(self.next())
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "PATCH".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(self.next())
        }
    }

    fn seq_port(stub: StubSeq) -> HttpServicePort<StubSeq> {
        HttpServicePort::new("http://127.0.0.1:4100", "acme", vec![], stub)
    }

    fn open_detail_text() -> &'static str {
        r#"{"data":{"row":{"id":"operations-exception-k1","title":"Site locked","issue":"Gate locked on arrival","status":"open","priority":"high","area":"field","source_id":"job1","version":1,"owner_id":"user1","policy_id":"pol1"},"history":[],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false,"actorId":"user1"}}"#
    }

    #[test]
    fn open_context_parses_published_policies_people_and_can_write() {
        let stub = Stub::new(
            200,
            r#"{"data":{"exceptions":[],"policies":[{"id":"pol1","name":"Field response","area":"field","version":2,"status":"published","source_kinds_json":"[\"field_service_order\"]"},{"id":"pol2","name":"Draft rule","area":"field","version":1,"status":"draft","source_kinds_json":"[\"field_service_order\"]"}],"people":[{"id":"user1","name":"User One"}],"actorId":"user1","canWrite":true,"canReview":false,"summary":{},"work":[]}}"#,
        );
        let ctx = run(port(stub).open_context()).expect("context");
        assert!(ctx.can_write);
        assert_eq!(ctx.policies.len(), 1);
        assert_eq!(ctx.policies[0].id, "pol1");
        assert_eq!(ctx.policies[0].name, "Field response");
        assert_eq!(ctx.policies[0].area, "field");
        assert_eq!(ctx.policies[0].version, 2);
        assert_eq!(ctx.people.len(), 1);
        assert_eq!(ctx.people[0].id, "user1");
    }

    #[test]
    fn open_context_malformed_published_policy_fails_closed() {
        let stub = Stub::new(
            200,
            r#"{"data":{"exceptions":[],"policies":[{"id":"pol1","name":"Field response","area":"field","status":"published","source_kinds_json":"[\"field_service_order\"]"}],"people":[],"canWrite":true}}"#,
        );
        let err = run(port(stub).open_context()).expect_err("malformed");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        let stub = Stub::new(
            200,
            r#"{"data":{"exceptions":[],"policies":[{"id":"pol1","name":"Field response","area":"field","version":1,"status":"published","source_kinds_json":"not json"}],"people":[],"canWrite":true}}"#,
        );
        let err = run(port(stub).open_context()).expect_err("malformed kinds");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn open_exception_posts_root_then_rereads() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"operations-exception-k1","status":"open","version":1}}"#,
            ),
            (200, open_detail_text()),
        ]);
        let exc = run(seq_port(stub.clone()).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k1",
        ))
        .expect("exception");
        assert_eq!(exc.id, "operations-exception-k1");
        assert_eq!(exc.status, "open");
        assert_eq!(exc.version, 1);
        assert_eq!(exc.source_id, "job1");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/operations"
        );
        assert!(calls[0]
            .2
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("idempotency-key") && v == "k1"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["entity"], "exception");
        assert!(sent.get("id").is_none());
        assert_eq!(sent["source"]["kind"], "field_service_order");
        assert_eq!(sent["source"]["id"], "job1");
        assert_eq!(sent["source"]["version"], 3);
        assert_eq!(sent["policyId"], "pol1");
        assert_eq!(sent["policyVersion"], 2);
        assert_eq!(sent["title"], "Site locked");
        assert_eq!(sent["issue"], "Gate locked on arrival");
        assert_eq!(sent["priority"], "high");
        assert_eq!(sent["ownerId"], "user1");
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1]
            .1
            .ends_with("/field-service/operations/operations-exception-k1"));
    }

    #[test]
    fn open_exception_conflict_maps() {
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"OPERATIONS_POLICY_UNAVAILABLE","message":"Choose a published policy that permits this source kind."}}"#,
        );
        let err = run(port(stub).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k2",
        ))
        .expect_err("conflict");
        assert!(matches!(err, ServiceError::Conflict(_)));
    }

    #[test]
    fn open_exception_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "no",
            "Gate locked on arrival",
            "high",
            "user1",
            "k3",
        ))
        .expect_err("invalid title");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
        let stub = Stub::new(200, "{}");
        let err = run(port(stub.clone()).open_exception(
            "job1",
            0,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k4",
        ))
        .expect_err("invalid version");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    #[test]
    fn open_exception_rejects_foreign_source() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"operations-exception-k1","status":"open","version":1}}"#,
            ),
            (
                200,
                r#"{"data":{"row":{"id":"operations-exception-k1","title":"Site locked","issue":"Gate locked","status":"open","priority":"high","area":"field","source_id":"job9","version":1,"owner_id":"user1","policy_id":"pol1"},"history":[],"source":{"kind":"field_service_order","id":"job9","title":"Other fault","status":"open","version":1},"canWrite":true,"canReview":false}}"#,
            ),
        ]);
        let err = run(seq_port(stub).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k5",
        ))
        .expect_err("foreign source");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn open_exception_rejects_receipt_id_not_bound_to_key() {
        let stub = Stub::new(
            200,
            r#"{"data":{"id":"operations-exception-other","status":"open","version":1}}"#,
        );
        let err = run(port(stub.clone()).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k9",
        ))
        .expect_err("unbound receipt id");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn open_exception_rejects_reread_title_mismatch() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"operations-exception-k1","status":"open","version":1}}"#,
            ),
            (
                200,
                r#"{"data":{"row":{"id":"operations-exception-k1","title":"Other title","issue":"Gate locked on arrival","status":"open","priority":"high","area":"field","source_id":"job1","version":1,"owner_id":"user1","policy_id":"pol1"},"history":[],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false}}"#,
            ),
        ]);
        let err = run(seq_port(stub).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k1",
        ))
        .expect_err("mismatched reread title");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn open_exception_rejects_reread_policy_and_owner_mismatch() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"operations-exception-k1","status":"open","version":1}}"#,
            ),
            (
                200,
                r#"{"data":{"row":{"id":"operations-exception-k1","title":"Site locked","issue":"Gate locked on arrival","status":"open","priority":"high","area":"field","source_id":"job1","version":1,"owner_id":"user9","policy_id":"pol9"},"history":[],"source":{"kind":"field_service_order","id":"job1","title":"Compressor fault","status":"open","version":3},"canWrite":true,"canReview":false}}"#,
            ),
        ]);
        let err = run(seq_port(stub).open_exception(
            "job1",
            3,
            "pol1",
            2,
            "Site locked",
            "Gate locked on arrival",
            "high",
            "user1",
            "k1",
        ))
        .expect_err("mismatched reread policy owner");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    fn reserve_detail_text(version: i64, can_use_parts: bool) -> String {
        format!(
            r#"{{"data":{{"order":{{"id":"job1","version":{version},"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":1700003600000,"exception_reason":null,"can_work":1,"can_release_billing":0}},"spares":{{"stock":[],"lots":[]}},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"canUseParts":{can_use_parts},"billing":null}},"context":{{}}}}"#
        )
    }

    #[test]
    fn reserve_body_field_shapes() {
        let body = reserve_body(
            "job1",
            3,
            " wh1 ",
            " p1 ",
            2500,
            1_800_000_000_000,
            "  Needed for repair  ",
        )
        .expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["id"], "job1");
        assert_eq!(value["action"], "reserve-part");
        assert_eq!(value["expectedVersion"], 3);
        assert_eq!(value["warehouseId"], "wh1");
        assert_eq!(value["productId"], "p1");
        assert_eq!(value["quantityMilli"], 2500);
        assert_eq!(value["expiresAt"], 1_800_000_000_000_i64);
        assert_eq!(value["reason"], "Needed for repair");
        assert_eq!(value.as_object().map(|object| object.len()), Some(8));
    }

    #[test]
    fn reserve_body_rejects_local_gaps() {
        assert!(matches!(
            reserve_body("", 1, "wh1", "p1", 1000, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 0, "wh1", "p1", 1000, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "  ", "p1", 1000, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "wh1", "", 1000, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "wh1", "p1", 0, 10, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "wh1", "p1", 1000, 0, "Needed"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            reserve_body("job1", 1, "wh1", "p1", 1000, 10, "no"),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn reservation_of_requires_exact_eight_fields() {
        let row: Value = serde_json::from_str(
            r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":0,"releasedMilli":500,"expiresAt":1800000000000}"#,
        )
        .expect("json");
        let found = reservation_of(&row).expect("reservation");
        assert_eq!(found.id, "field-part-k1");
        assert_eq!(found.quantity_milli, 2500);
        let extra: Value = serde_json::from_str(
            r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":0,"releasedMilli":0,"expiresAt":1800000000000,"extra":1}"#,
        )
        .expect("json");
        assert!(reservation_of(&extra).is_none());
        let over: Value = serde_json::from_str(
            r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":100,"consumedMilli":60,"releasedMilli":50,"expiresAt":1800000000000}"#,
        )
        .expect("json");
        assert!(reservation_of(&over).is_none());
    }

    #[test]
    fn reserve_part_posts_verifies_receipt_and_reads_back() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"open","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":0,"releasedMilli":0,"expiresAt":1800000000000}"#,
            ),
            (200, &reserve_detail_text(4, true)),
        ]);
        let reservation = run(seq_port(stub.clone()).reserve_part(
            "job1",
            3,
            "wh1",
            "p1",
            2500,
            1_800_000_000_000,
            "Needed for repair",
            "k1",
        ))
        .expect("reservation");
        assert_eq!(reservation.id, "field-part-k1");
        assert_eq!(reservation.order_id, "job1");
        assert_eq!(reservation.quantity_milli, 2500);
        let calls = stub.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "reserve-part");
        assert_eq!(sent["quantityMilli"], 2500);
        assert_eq!(
            calls[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/job1/parts-reservations/field-part-k1"
        );
        assert_eq!(
            calls[2].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/orders/job1/detail"
        );
    }

    #[test]
    fn reserve_part_rejects_receipt_mismatch_without_readback() {
        let stub = StubSeq::new(&[(
            200,
            r#"{"data":{"id":"job1","status":"open","version":9},"context":{}}"#,
        )]);
        let err = run(seq_port(stub.clone()).reserve_part(
            "job1",
            3,
            "wh1",
            "p1",
            2500,
            1_800_000_000_000,
            "Needed for repair",
            "k1",
        ))
        .expect_err("receipt mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 1);
    }

    #[test]
    fn reserve_part_rejects_readback_mismatch() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"open","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p9","quantityMilli":2500,"consumedMilli":0,"releasedMilli":0,"expiresAt":1800000000000}"#,
            ),
        ]);
        let err = run(seq_port(stub).reserve_part(
            "job1",
            3,
            "wh1",
            "p1",
            2500,
            1_800_000_000_000,
            "Needed for repair",
            "k1",
        ))
        .expect_err("readback mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn reserve_part_rejects_detail_version_mismatch() {
        let stub = StubSeq::new(&[
            (
                200,
                r#"{"data":{"id":"job1","status":"open","version":4},"context":{}}"#,
            ),
            (
                200,
                r#"{"id":"field-part-k1","orderId":"job1","warehouseId":"wh1","productId":"p1","quantityMilli":2500,"consumedMilli":0,"releasedMilli":0,"expiresAt":1800000000000}"#,
            ),
            (200, &reserve_detail_text(3, true)),
        ]);
        let err = run(seq_port(stub).reserve_part(
            "job1",
            3,
            "wh1",
            "p1",
            2500,
            1_800_000_000_000,
            "Needed for repair",
            "k1",
        ))
        .expect_err("detail mismatch");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn job_detail_parses_can_use_parts_fail_closed() {
        let allowed = Stub::new(200, &reserve_detail_text(2, true));
        let detail = run(port(allowed).get_job_detail("job1"))
            .expect("detail")
            .expect("some detail");
        assert!(detail.can_use_parts);
        let denied = Stub::new(200, &reserve_detail_text(2, false));
        let detail = run(port(denied).get_job_detail("job1"))
            .expect("detail")
            .expect("some detail");
        assert!(!detail.can_use_parts);
        let legacy = r#"{"data":{"order":{"id":"job1","version":2,"status":"open","technician_id":"tech1","issue":"Compressor fault","site":"Plant 2","scheduled_at":null,"exception_reason":null,"can_work":1,"can_release_billing":0},"spares":{"stock":[],"lots":[]},"parts":[],"consumptions":[],"history":[],"canEditVisitFiles":false,"billing":null},"context":{}}"#;
        let detail = run(port(Stub::new(200, legacy)).get_job_detail("job1"))
            .expect("detail")
            .expect("some detail");
        assert!(!detail.can_use_parts);
    }

    fn support_body(
        id: &str,
        company: &str,
        source_kind: &str,
        managed: bool,
        version: i64,
        can_work: bool,
    ) -> String {
        format!(
            "{{\"data\":{{\"row\":{{\"id\":\"{id}\",\"company_id\":\"{company}\",\"source_kind\":\"{source_kind}\",\"title\":\"Gate locked\",\"issue\":\"Gate locked on arrival\",\"status\":\"open\",\"version\":{version}}},\"history\":[{{\"event\":\"opened\"}}],\"managedInFieldService\":{managed},\"canWork\":{can_work},\"canManage\":false,\"canReport\":false,\"canConfirm\":false}},\"context\":{{}}}}"
        )
    }

    fn support_port(stub: Stub) -> HttpServicePort<Stub> {
        port(stub).with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    #[test]
    fn support_reads_managed_case_via_exact_url() {
        let stub = Stub::new(200, &support_body("t1", "co1", "field_service", true, 2, false));
        let detail = run(support_port(stub.clone()).get_support("t1"))
            .expect("support read")
            .expect("some support");
        assert_eq!(detail.support.id, "t1");
        assert_eq!(detail.support.title, "Gate locked");
        assert_eq!(detail.support.source_kind, "field_service");
        assert_eq!(detail.support.version, 2);
        assert!(detail.managed_in_field_service);
        assert_eq!(detail.history.len(), 1);
        let calls = stub.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/support/t1"
        );
    }

    #[test]
    fn support_reads_unmanaged_case() {
        let stub = Stub::new(200, &support_body("t2", "co1", "general", false, 1, false));
        let detail = run(support_port(stub).get_support("t2"))
            .expect("support read")
            .expect("some support");
        assert!(!detail.managed_in_field_service);
        assert_eq!(detail.support.source_kind, "general");
    }

    #[test]
    fn support_rejects_foreign_and_writable_payloads() {
        let cases = [
            support_body("other", "co1", "field_service", true, 1, false),
            support_body("t1", "co2", "field_service", true, 1, false),
            support_body("t1", "co1", "field_service", false, 1, false),
            support_body("t1", "co1", "mystery", false, 1, false),
            support_body("t1", "co1", "general", false, 0, false),
            support_body("t1", "co1", "general", false, 1, true),
        ];
        for body in cases {
            let err = run(support_port(Stub::new(200, &body)).get_support("t1"))
                .expect_err("payload must fail");
            assert!(matches!(err, ServiceError::Unavailable(_)));
        }
        let missing_history = "{\"data\":{\"row\":{\"id\":\"t1\",\"company_id\":\"co1\",\"source_kind\":\"general\",\"title\":\"Gate locked\",\"issue\":\"Gate locked\",\"status\":\"open\",\"version\":1},\"managedInFieldService\":false,\"canWork\":false,\"canManage\":false,\"canReport\":false,\"canConfirm\":false},\"context\":{}}";
        let err = run(support_port(Stub::new(200, missing_history)).get_support("t1"))
            .expect_err("missing history must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
    }

    #[test]
    fn support_not_found_code_is_none_and_generic_404_fails() {
        let stub = Stub::new(
            404,
            r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
        );
        assert_eq!(run(support_port(stub).get_support("t9")).expect("missing read"), None);
        let stub = Stub::new(404, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#);
        let err = run(support_port(stub).get_support("t9")).expect_err("generic 404 must fail");
        assert_eq!(err, ServiceError::NotFound);
    }

    #[test]
    fn support_local_id_validation_skips_network() {
        let stub = Stub::new(200, &support_body("t1", "co1", "general", false, 1, false));
        let client = support_port(stub.clone());
        for bad in ["", ".", "..", "a\u{1}b"] {
            let err = run(client.get_support(bad)).expect_err("bad id must fail");
            assert!(matches!(err, ServiceError::Invalid(_)));
        }
        let long = "x".repeat(257);
        let err = run(client.get_support(&long)).expect_err("long id must fail");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }

    fn collab_relation(id: &str, version: i64) -> String {
        format!(
            r#"{{"id":"{id}","company_id":"co1","branch_id":null,"department_id":null,"source_type":"field_service_order","source_id":"job1","source_version":3,"target_type":"support_ticket","target_id":"t1","target_version":2,"relation":"related","status":"active","reason":"Linked for follow-up","created_by":"user1","removed_by":null,"removed_at":null,"version":{version},"created_at":1700000000000,"updated_at":1700000000000}}"#
        )
    }

    fn collab_card(id: &str, status: &str, version: i64, evidence: Option<&str>) -> String {
        let evidence = match evidence {
            Some(text) => format!("\"{text}\""),
            None => "null".to_owned(),
        };
        format!(
            r#"{{"id":"{id}","company_id":"co1","branch_id":"bkk","department_id":null,"source_type":"field_service_order","source_id":"job1","source_version":3,"title":"Confirm site access","owner_id":"user1","owner_name":"User One","due_at":1800000000000,"status":"{status}","completion_evidence":{evidence},"created_by":"user2","version":{version},"created_at":1700000000000,"updated_at":1700000000000,"owner_eligible":1,"source_title":"Compressor fault","source_href":"/field-service/job1"}}"#
        )
    }

    fn collab_body(relations: &str, cards: &str) -> String {
        format!(
            r#"{{"data":{{"relations":[{relations}],"cards":[{cards}],"people":[{{"id":"user1","name":"User One"}}],"sourceTypes":["field_service_order","support_ticket"],"fieldOnlyRelations":true,"cardSourceTypes":["field_service_order"],"work":[],"canWrite":true,"canReview":true}},"context":{{}}}}"#
        )
    }

    #[test]
    fn collab_bodies_match_wire() {
        let created = relation_create_body(
            "field_service_order",
            " job1 ",
            "support_ticket",
            "t1",
            "blocks",
            "  Blocks the visit  ",
        )
        .expect("relation body");
        let value: Value = serde_json::from_str(&created).expect("json");
        assert_eq!(value["entity"], "relation");
        assert_eq!(value["sourceType"], "field_service_order");
        assert_eq!(value["sourceId"], "job1");
        assert_eq!(value["targetType"], "support_ticket");
        assert_eq!(value["targetId"], "t1");
        assert_eq!(value["relation"], "blocks");
        assert_eq!(value["reason"], "Blocks the visit");
        let removed =
            relation_remove_body("rel1", 2, "Dup link").expect("remove body");
        let value: Value = serde_json::from_str(&removed).expect("json");
        assert_eq!(value["entity"], "relation");
        assert_eq!(value["id"], "rel1");
        assert_eq!(value["action"], "remove");
        assert_eq!(value["expectedVersion"], 2);
        let card = card_create_body("job1", " Confirm access ", "user1", 1_800_000_000_000, "Site contact")
            .expect("card body");
        let value: Value = serde_json::from_str(&card).expect("json");
        assert_eq!(value["sourceType"], "field_service_order");
        assert_eq!(value["title"], "Confirm access");
        assert_eq!(value["dueAt"], 1_800_000_000_000_i64);
        assert!(value.get("entity").is_none());
        let done = card_change_body(
            "card1",
            CardAct::Complete,
            2,
            None,
            None,
            Some("Gate code shared"),
            "Access confirmed",
        )
        .expect("complete body");
        let value: Value = serde_json::from_str(&done).expect("json");
        assert_eq!(value["action"], "complete");
        assert_eq!(value["evidence"], "Gate code shared");
        assert!(value.get("ownerId").is_none());
        let moved = card_change_body(
            "card1",
            CardAct::Reassign,
            2,
            Some("user2"),
            Some(1_800_000_000_000),
            None,
            "Owner away",
        )
        .expect("reassign body");
        let value: Value = serde_json::from_str(&moved).expect("json");
        assert_eq!(value["action"], "reassign");
        assert_eq!(value["ownerId"], "user2");
        assert_eq!(value["dueAt"], 1_800_000_000_000_i64);
        assert!(value.get("evidence").is_none());
    }

    #[test]
    fn collab_bodies_reject_local_gaps() {
        for result in [
            relation_create_body("support_ticket", "t1", "support_ticket", "t2", "related", "Link them"),
            relation_create_body("field_service_order", "job1", "field_service_order", "job1", "related", "Link them"),
            relation_create_body("field_service_order", "job1", "support_ticket", "t1", "owns", "Link them"),
            relation_create_body("field_service_order", "", "support_ticket", "t1", "related", "Link them"),
            relation_create_body("field_service_order", "job1", "support_ticket", "t1", "related", "no"),
            relation_remove_body("", 1, "Removed link"),
            relation_remove_body("rel1", 0, "Removed link"),
            card_create_body("", "Confirm access", "user1", 5, "Site contact"),
            card_create_body("job1", "no", "user1", 5, "Site contact"),
            card_create_body("job1", "Confirm access", "", 5, "Site contact"),
            card_create_body("job1", "Confirm access", "user1", 0, "Site contact"),
        ] {
            assert!(matches!(result, Err(ServiceError::Invalid(_))));
        }
        assert!(matches!(
            card_change_body("card1", CardAct::Complete, 1, None, None, None, "Done now"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            card_change_body("card1", CardAct::Reassign, 1, None, Some(5), None, "Owner away"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            card_change_body("card1", CardAct::Reassign, 1, Some("user2"), None, None, "Owner away"),
            Err(ServiceError::Invalid(_))
        ));
        assert!(matches!(
            card_change_body("card1", CardAct::Cancel, 0, None, None, None, "No longer needed"),
            Err(ServiceError::Invalid(_))
        ));
    }

    #[test]
    fn collab_list_parses_workspace() {
        let body = collab_body(
            &collab_relation("rel1", 1),
            &collab_card("card1", "completed", 3, Some("Photos taken")),
        );
        let stub = Stub::new(200, &body);
        let page = run(port(stub.clone()).list_collaboration()).expect("page");
        assert!(page.can_write);
        assert!(page.can_review);
        assert_eq!(page.relations.len(), 1);
        assert_eq!(page.relations[0].relation, "related");
        assert_eq!(page.cards.len(), 1);
        assert!(page.cards[0].owner_eligible);
        assert_eq!(page.cards[0].owner_name.as_deref(), Some("User One"));
        assert_eq!(
            page.cards[0].completion_evidence.as_deref(),
            Some("Photos taken")
        );
        assert_eq!(page.people.len(), 1);
        assert_eq!(stub.calls().len(), 1);
        assert_eq!(stub.calls()[0].0, "GET");
        assert!(stub.calls()[0].1.ends_with("/field-service/collaboration"));
    }

    #[test]
    fn collab_list_malformed_fails_closed() {
        let good = collab_body(&collab_relation("rel1", 1), &collab_card("card1", "open", 1, None));
        let cases = [
            good.replace("\"fieldOnlyRelations\":true", "\"fieldOnlyRelations\":false"),
            good.replace(
                "\"sourceTypes\":[\"field_service_order\",\"support_ticket\"]",
                "\"sourceTypes\":[\"support_ticket\",\"field_service_order\"]",
            ),
            collab_body(
                &collab_relation("rel1", 1).replace("\"status\":\"active\"", "\"status\":\"removed\""),
                "",
            ),
            collab_body(
                "",
                &collab_card("card1", "open", 1, None)
                    .replace("/field-service/job1", "/holdings/acme/field-service/job1"),
            ),
            collab_body("", &collab_card("card1", "completed", 2, None)),
            collab_body(
                "",
                &collab_card("card1", "open", 1, None).replace("\"owner_eligible\":1", "\"owner_eligible\":2"),
            ),
            collab_body(
                &collab_relation("rel1", 1).replace("\"reason\":\"Linked for follow-up\"", "\"reason\":{\"text\":\"x\"}"),
                "",
            ),
        ];
        for body in cases {
            let err = run(port(Stub::new(200, &body)).list_collaboration())
                .expect_err("malformed collaboration must fail");
            assert!(
                matches!(err, ServiceError::Unavailable(_)),
                "{body} gave {err:?}"
            );
        }
    }

    #[test]
    fn collab_create_relation_posts_verifies_and_rereads() {
        let receipt = r#"{"data":{"id":"record-relation-k-rel-1","version":1,"status":"active"},"context":{}}"#;
        let page = collab_body(&collab_relation("record-relation-k-rel-1", 1), "");
        let stub = StubSeq::new(&[(200, receipt), (200, &page)]);
        let got = run(seq_port(stub.clone()).create_relation(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "Linked for follow-up",
            "k-rel-1",
        ))
        .expect("receipt");
        assert_eq!(got.id, "record-relation-k-rel-1");
        assert_eq!(got.version, 1);
        assert_eq!(got.status, "active");
        let calls = stub.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/field-service/collaboration"));
        assert_eq!(calls[1].0, "GET");
        let sent: Value = serde_json::from_str(&calls[0].3).expect("posted json");
        assert_eq!(sent["entity"], "relation");
        assert_eq!(sent["sourceId"], "job1");
    }

    #[test]
    fn collab_create_card_and_change_verify_receipts() {
        let receipt = r#"{"data":{"id":"action-card-k-card-1","version":1,"status":"open"},"context":{}}"#;
        let page = collab_body("", &collab_card("action-card-k-card-1", "open", 1, None));
        let stub = StubSeq::new(&[(200, receipt), (200, &page)]);
        let got = run(seq_port(stub.clone()).create_card(
            "job1",
            "Confirm site access",
            "user1",
            1_800_000_000_000,
            "Site contact needed",
            "k-card-1",
        ))
        .expect("receipt");
        assert_eq!(got.status, "open");
        assert_eq!(stub.calls().len(), 2);
        let done_receipt = r#"{"data":{"id":"card1","version":3,"status":"completed"},"context":{}}"#;
        let done_page = collab_body("", &collab_card("card1", "completed", 3, Some("Gate code shared")));
        let stub = StubSeq::new(&[(200, done_receipt), (200, &done_page)]);
        let got = run(seq_port(stub.clone()).change_card(
            "card1",
            CardAct::Complete,
            2,
            None,
            None,
            Some("Gate code shared"),
            "Access confirmed",
            "k-done-1",
        ))
        .expect("receipt");
        assert_eq!(got.version, 3);
        assert_eq!(got.status, "completed");
        let moved_receipt = r#"{"data":{"id":"card1","version":3,"status":"open"},"context":{}}"#;
        let moved_page = collab_body("", &collab_card("card1", "open", 3, None));
        let stub = StubSeq::new(&[(200, moved_receipt), (200, &moved_page)]);
        let got = run(seq_port(stub.clone()).change_card(
            "card1",
            CardAct::Reassign,
            2,
            Some("user2"),
            Some(1_800_000_000_000),
            None,
            "Owner away",
            "k-move-1",
        ))
        .expect("receipt");
        assert_eq!(got.status, "open");
    }

    #[test]
    fn collab_remove_relation_rereads_absent() {
        let receipt = r#"{"data":{"id":"rel1","version":2,"status":"removed"},"context":{}}"#;
        let page = collab_body("", "");
        let stub = StubSeq::new(&[(200, receipt), (200, &page)]);
        let got = run(seq_port(stub.clone()).remove_relation("rel1", 1, "Duplicate link", "k-rm-1"))
            .expect("receipt");
        assert_eq!(got.status, "removed");
        assert_eq!(stub.calls().len(), 2);
        let sent: Value = serde_json::from_str(&stub.calls()[0].3).expect("posted json");
        assert_eq!(sent["action"], "remove");
        assert_eq!(sent["expectedVersion"], 1);
    }

    #[test]
    fn collab_receipt_mismatch_and_conflict_map() {
        let foreign = r#"{"data":{"id":"record-relation-other","version":1,"status":"active"},"context":{}}"#;
        let stub = StubSeq::new(&[(200, foreign)]);
        let err = run(seq_port(stub.clone()).create_relation(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "Linked for follow-up",
            "k-rel-2",
        ))
        .expect_err("foreign receipt must fail");
        assert!(matches!(err, ServiceError::Unavailable(_)));
        assert_eq!(stub.calls().len(), 1);
        let stub = Stub::new(
            409,
            r#"{"error":{"code":"COLLABORATION_SOURCE_CHANGED","message":"Refresh the collaboration record."}}"#,
        );
        let err = run(port(stub).remove_relation("rel1", 1, "Duplicate link", "k-rm-2"))
            .expect_err("conflict must map");
        assert_eq!(
            err,
            ServiceError::Conflict("Refresh the collaboration record.".to_owned())
        );
    }

    #[test]
    fn collab_local_validation_skips_network() {
        let stub = Stub::new(200, "{}");
        let client = port(stub.clone());
        let err = run(client.create_card("job1", "Confirm access", "user1", 5, "Site contact", ""))
            .expect_err("empty key must fail");
        assert!(matches!(err, ServiceError::Invalid(_)));
        let err = run(client.change_card("card1", CardAct::Complete, 1, None, None, Some("Gate code"), "no", "k1"))
            .expect_err("short reason must fail");
        assert!(matches!(err, ServiceError::Invalid(_)));
        assert!(stub.calls().is_empty());
    }
}
