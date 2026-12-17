use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub id: String,
    pub title: String,
    pub issue: String,
    pub status: String,
    pub due_date: String,
    pub owner_id: String,
    pub owner_name: String,
    pub customer_name: String,
    pub order_number: String,
    pub resolution: String,
    pub source_kind: String,
    pub version: i64,
    pub managed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incident {
    pub id: String,
    pub title: String,
    pub impact: String,
    pub severity: String,
    pub status: String,
    pub owner_id: String,
    pub due_date: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketPage {
    pub items: Vec<Ticket>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentPage {
    pub items: Vec<Incident>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderSource {
    pub id: String,
    pub number: String,
    pub version: i64,
    pub customer_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketWorkspace {
    pub items: Vec<Ticket>,
    pub can_create: bool,
    pub can_create_order: bool,
    pub sources: Vec<OrderSource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactNote {
    pub id: String,
    pub version: i64,
    pub channel: String,
    pub occurred_at: i64,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketHistoryEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub status: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketDetail {
    pub ticket: Ticket,
    pub can_work: bool,
    pub can_manage: bool,
    pub can_report: bool,
    pub can_confirm: bool,
    pub can_reopen: bool,
    pub recipients: Vec<Recipient>,
    pub notes: Vec<ContactNote>,
    pub history: Vec<TicketHistoryEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentTicketSource {
    pub id: String,
    pub title: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentWorkspace {
    pub items: Vec<Incident>,
    pub tickets: Vec<IncidentTicketSource>,
    pub can_manage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentLink {
    pub id: String,
    pub title: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentCandidate {
    pub id: String,
    pub title: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentHistoryEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentDetail {
    pub incident: Incident,
    pub root_cause: String,
    pub mitigation: String,
    pub mitigated_by: String,
    pub links: Vec<IncidentLink>,
    pub recipients: Vec<Recipient>,
    pub candidates: Vec<IncidentCandidate>,
    pub history: Vec<IncidentHistoryEvent>,
    pub can_manage: bool,
    pub can_work: bool,
    pub can_review: bool,
    pub can_reopen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateIncident {
    pub ticket_id: String,
    pub ticket_version: i64,
    pub title: String,
    pub impact: String,
    pub severity: String,
    pub owner_id: String,
    pub due_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IncidentChangeInput {
    Start {
        expected_version: i64,
        reason: String,
    },
    Update {
        expected_version: i64,
        reason: String,
    },
    Mitigate {
        expected_version: i64,
        reason: String,
        root_cause: String,
        mitigation: String,
    },
    Reject {
        expected_version: i64,
        reason: String,
    },
    Close {
        expected_version: i64,
        reason: String,
    },
    Reopen {
        expected_version: i64,
        reason: String,
    },
    Cancel {
        expected_version: i64,
        reason: String,
    },
    Reassign {
        expected_version: i64,
        reason: String,
        owner_id: String,
        due_date: String,
    },
    Link {
        expected_version: i64,
        reason: String,
        ticket_id: String,
        ticket_version: i64,
    },
    Unlink {
        expected_version: i64,
        reason: String,
        ticket_id: String,
    },
}

impl IncidentChangeInput {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Start { .. } => "start",
            Self::Update { .. } => "update",
            Self::Mitigate { .. } => "mitigate",
            Self::Reject { .. } => "reject",
            Self::Close { .. } => "close",
            Self::Reopen { .. } => "reopen",
            Self::Cancel { .. } => "cancel",
            Self::Reassign { .. } => "reassign",
            Self::Link { .. } => "link",
            Self::Unlink { .. } => "unlink",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Start {
                expected_version, ..
            }
            | Self::Update {
                expected_version, ..
            }
            | Self::Mitigate {
                expected_version, ..
            }
            | Self::Reject {
                expected_version, ..
            }
            | Self::Close {
                expected_version, ..
            }
            | Self::Reopen {
                expected_version, ..
            }
            | Self::Cancel {
                expected_version, ..
            }
            | Self::Reassign {
                expected_version, ..
            }
            | Self::Link {
                expected_version, ..
            }
            | Self::Unlink {
                expected_version, ..
            } => *expected_version,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Start { reason, .. }
            | Self::Update { reason, .. }
            | Self::Mitigate { reason, .. }
            | Self::Reject { reason, .. }
            | Self::Close { reason, .. }
            | Self::Reopen { reason, .. }
            | Self::Cancel { reason, .. }
            | Self::Reassign { reason, .. }
            | Self::Link { reason, .. }
            | Self::Unlink { reason, .. } => reason,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateTicket {
    General {
        title: String,
        issue: String,
    },
    Order {
        order_id: String,
        source_version: i64,
        title: String,
        issue: String,
        owner_id: String,
        due_date: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TicketChangeInput {
    Start {
        expected_version: i64,
        reason: String,
    },
    WaitCustomer {
        expected_version: i64,
        reason: String,
    },
    Resume {
        expected_version: i64,
        reason: String,
    },
    Resolve {
        expected_version: i64,
        reason: String,
    },
    RejectResolution {
        expected_version: i64,
        reason: String,
    },
    Reopen {
        expected_version: i64,
        reason: String,
    },
    Cancel {
        expected_version: i64,
        reason: String,
    },
    Triage {
        expected_version: i64,
        reason: String,
        owner_id: String,
        due_date: String,
    },
    Reassign {
        expected_version: i64,
        reason: String,
        owner_id: String,
        due_date: String,
    },
    Confirm {
        expected_version: i64,
        reason: String,
        note_id: String,
        note_version: i64,
    },
    ConfirmGeneral {
        expected_version: i64,
        reason: String,
    },
    EditReport {
        expected_version: i64,
        title: String,
        issue: String,
        reason: String,
    },
    WithdrawReport {
        expected_version: i64,
        reason: String,
    },
    AddInformation {
        expected_version: i64,
        reason: String,
    },
}

impl TicketChangeInput {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Start { .. } => "start",
            Self::WaitCustomer { .. } => "wait-customer",
            Self::Resume { .. } => "resume",
            Self::Resolve { .. } => "resolve",
            Self::RejectResolution { .. } => "reject-resolution",
            Self::Reopen { .. } => "reopen",
            Self::Cancel { .. } => "cancel",
            Self::Triage { .. } => "triage",
            Self::Reassign { .. } => "reassign",
            Self::Confirm { .. } => "confirm",
            Self::ConfirmGeneral { .. } => "confirm-general",
            Self::EditReport { .. } => "edit-report",
            Self::WithdrawReport { .. } => "withdraw-report",
            Self::AddInformation { .. } => "add-information",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Start {
                expected_version, ..
            }
            | Self::WaitCustomer {
                expected_version, ..
            }
            | Self::Resume {
                expected_version, ..
            }
            | Self::Resolve {
                expected_version, ..
            }
            | Self::RejectResolution {
                expected_version, ..
            }
            | Self::Reopen {
                expected_version, ..
            }
            | Self::Cancel {
                expected_version, ..
            }
            | Self::Triage {
                expected_version, ..
            }
            | Self::Reassign {
                expected_version, ..
            }
            | Self::Confirm {
                expected_version, ..
            }
            | Self::ConfirmGeneral {
                expected_version, ..
            }
            | Self::EditReport {
                expected_version, ..
            }
            | Self::WithdrawReport {
                expected_version, ..
            }
            | Self::AddInformation {
                expected_version, ..
            } => *expected_version,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Start { reason, .. }
            | Self::WaitCustomer { reason, .. }
            | Self::Resume { reason, .. }
            | Self::Resolve { reason, .. }
            | Self::RejectResolution { reason, .. }
            | Self::Reopen { reason, .. }
            | Self::Cancel { reason, .. }
            | Self::Triage { reason, .. }
            | Self::Reassign { reason, .. }
            | Self::Confirm { reason, .. }
            | Self::ConfirmGeneral { reason, .. }
            | Self::EditReport { reason, .. }
            | Self::WithdrawReport { reason, .. }
            | Self::AddInformation { reason, .. } => reason,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupportError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Denied(String),
    Conflict(String),
}

impl fmt::Display for SupportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SupportError::Unauthorized => write!(f, "unauthorized"),
            SupportError::NotFound => write!(f, "not found"),
            SupportError::Unavailable(message) => write!(f, "unavailable: {message}"),
            SupportError::Invalid(message) => write!(f, "invalid request: {message}"),
            SupportError::Denied(message) => write!(f, "denied: {message}"),
            SupportError::Conflict(message) => write!(f, "conflict: {message}"),
        }
    }
}

impl std::error::Error for SupportError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, SupportError>> + Send + 'a>>;

pub trait SupportPort: Send + Sync {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage>;
    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>>;
    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage>;
    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>>;
    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        Box::pin(async move {
            let page = self.list_tickets().await?;
            Ok(TicketWorkspace {
                items: page.items,
                can_create: false,
                can_create_order: false,
                sources: Vec::new(),
            })
        })
    }
    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        Box::pin(async move {
            let Some(ticket) = self.get_ticket(id).await? else {
                return Ok(None);
            };
            Ok(Some(TicketDetail {
                ticket,
                can_work: false,
                can_manage: false,
                can_report: false,
                can_confirm: false,
                can_reopen: false,
                recipients: Vec::new(),
                notes: Vec::new(),
                history: Vec::new(),
            }))
        })
    }
    fn list_order_recipients<'a>(&'a self, _order_id: &'a str) -> Fut<'a, Vec<Recipient>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "order recipients are unavailable in this port".into(),
            ))
        })
    }
    fn create_ticket<'a>(&'a self, _input: &'a CreateTicket) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "ticket creation is unavailable in this port".into(),
            ))
        })
    }
    fn create_ticket_with_key<'a>(
        &'a self,
        _input: &'a CreateTicket,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !key_ok(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "ticket creation with a held key is unavailable in this port".into(),
            ))
        })
    }
    fn change_ticket<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a TicketChangeInput,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "ticket changes are unavailable in this port".into(),
            ))
        })
    }
    fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
        Box::pin(async move {
            let page = self.list_incidents().await?;
            Ok(IncidentWorkspace {
                items: page.items,
                tickets: Vec::new(),
                can_manage: false,
            })
        })
    }
    fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        Box::pin(async move {
            let Some(incident) = self.get_incident(id).await? else {
                return Ok(None);
            };
            Ok(Some(IncidentDetail {
                incident,
                root_cause: String::new(),
                mitigation: String::new(),
                mitigated_by: String::new(),
                links: Vec::new(),
                recipients: Vec::new(),
                candidates: Vec::new(),
                history: Vec::new(),
                can_manage: false,
                can_work: false,
                can_review: false,
                can_reopen: false,
            }))
        })
    }
    fn create_incident<'a>(&'a self, _input: &'a CreateIncident) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "incident creation is unavailable in this port".into(),
            ))
        })
    }
    fn create_incident_with_key<'a>(
        &'a self,
        _input: &'a CreateIncident,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !key_ok(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "incident creation with a held key is unavailable in this port".into(),
            ))
        })
    }
    fn change_incident<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a IncidentChangeInput,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "incident changes are unavailable in this port".into(),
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

pub struct HttpSupportPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpSupportPort<T> {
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
            "{}/api/v1/holdings/{}/support{}",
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
            message: error_message(&reply.body)
                .unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, SupportError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, SupportError> {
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
        key: &str,
    ) -> Result<TransportResponse, SupportError> {
        if self.slug.is_empty() {
            return Err(SupportError::Invalid("holding slug is required".into()));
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
            .map_err(SupportError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let message =
            error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status));
        Err(match reply.status {
            401 => SupportError::Unauthorized,
            403 => SupportError::Denied(message),
            404 => SupportError::NotFound,
            409 => SupportError::Conflict(message),
            400 | 422 => SupportError::Invalid(message),
            _ => SupportError::Unavailable(message),
        })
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
    fn into_error(self) -> SupportError {
        match self {
            FetchError::Transport(message) => SupportError::Unavailable(message),
            FetchError::Invalid(message) => SupportError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => SupportError::Unauthorized,
                404 => SupportError::NotFound,
                400 | 422 => SupportError::Invalid(message),
                _ => SupportError::Unavailable(message),
            },
        }
    }
}

fn error_message(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("message")?
        .as_str()
        .map(str::to_owned)
}

fn error_code(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("code")?
        .as_str()
        .map(str::to_owned)
}

fn escape(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn malformed(kind: &str) -> SupportError {
    SupportError::Unavailable(format!("malformed {kind} row in Support response"))
}

fn req_text(row: &Value, key: &str, kind: &str) -> Result<String, SupportError> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| malformed(kind))
}

fn opt_text(row: &Value, key: &str, kind: &str) -> Result<String, SupportError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(malformed(kind)),
    }
}

fn req_num(row: &Value, key: &str, kind: &str) -> Result<i64, SupportError> {
    row.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed(kind))
}

fn ticket_of(row: &Value) -> Result<Ticket, SupportError> {
    let id = req_text(row, "id", "ticket")?;
    if id.is_empty() {
        return Err(malformed("ticket"));
    }
    let source_kind = req_text(row, "source_kind", "ticket")?;
    Ok(Ticket {
        id,
        title: req_text(row, "title", "ticket")?,
        issue: opt_text(row, "issue", "ticket")?,
        status: req_text(row, "status", "ticket")?,
        due_date: opt_text(row, "due_date", "ticket")?,
        owner_id: opt_text(row, "owner_id", "ticket")?,
        owner_name: opt_text(row, "owner_name", "ticket")?,
        customer_name: opt_text(row, "customer_name", "ticket")?,
        order_number: opt_text(row, "order_number", "ticket")?,
        resolution: opt_text(row, "resolution", "ticket")?,
        managed: source_kind == "field_service",
        source_kind,
        version: req_num(row, "version", "ticket")?,
    })
}

fn incident_of(row: &Value) -> Result<Incident, SupportError> {
    let id = req_text(row, "id", "incident")?;
    if id.is_empty() {
        return Err(malformed("incident"));
    }
    Ok(Incident {
        id,
        title: req_text(row, "title", "incident")?,
        impact: req_text(row, "impact", "incident")?,
        severity: req_text(row, "severity", "incident")?,
        status: req_text(row, "status", "incident")?,
        owner_id: req_text(row, "owner_id", "incident")?,
        due_date: req_text(row, "due_date", "incident")?,
        version: req_num(row, "version", "incident")?,
    })
}

fn data_of(body: &str) -> Result<Value, SupportError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SupportError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| SupportError::Unavailable("missing data envelope".into()))
}

fn items_of(data: &Value) -> Result<&Vec<Value>, SupportError> {
    data.get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| SupportError::Unavailable("missing items in Support response".into()))
}

fn row_of<'a>(data: &'a Value, kind: &str) -> Result<&'a Value, SupportError> {
    data.get("row")
        .filter(|value| value.is_object())
        .ok_or_else(|| {
            SupportError::Unavailable(format!("missing {kind} row in Support response"))
        })
}

fn by_id(id: &str) -> String {
    format!("?id={}", escape(id))
}

fn bool_of(row: &Value, key: &str, kind: &str) -> Result<bool, SupportError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(malformed(kind)),
    }
}

fn order_source_of(row: &Value) -> Result<OrderSource, SupportError> {
    let id = req_text(row, "id", "order source")?;
    if id.is_empty() {
        return Err(malformed("order source"));
    }
    Ok(OrderSource {
        id,
        number: req_text(row, "number", "order source")?,
        version: req_num(row, "version", "order source")?,
        customer_name: opt_text(row, "customer_name", "order source")?,
    })
}

fn recipient_of(row: &Value) -> Result<Recipient, SupportError> {
    let id = req_text(row, "id", "recipient")?;
    if id.is_empty() {
        return Err(malformed("recipient"));
    }
    Ok(Recipient {
        id,
        name: req_text(row, "name", "recipient")?,
    })
}

fn note_of(row: &Value) -> Result<ContactNote, SupportError> {
    let id = req_text(row, "id", "contact note")?;
    if id.is_empty() {
        return Err(malformed("contact note"));
    }
    Ok(ContactNote {
        id,
        version: req_num(row, "version", "contact note")?,
        channel: opt_text(row, "channel", "contact note")?,
        occurred_at: row
            .get("occurred_at")
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        body: opt_text(row, "body", "contact note")?,
    })
}

fn history_event_of(row: &Value) -> Result<TicketHistoryEvent, SupportError> {
    Ok(TicketHistoryEvent {
        id: opt_text(row, "id", "ticket history")?,
        version: row
            .get("version")
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        action: opt_text(row, "action", "ticket history")?,
        status: opt_text(row, "status", "ticket history")?,
        reason: opt_text(row, "reason", "ticket history")?,
    })
}

fn result_of(data: &Value) -> Result<TicketResult, SupportError> {
    let id = req_text(data, "id", "ticket result")?;
    if id.is_empty() {
        return Err(malformed("ticket result"));
    }
    Ok(TicketResult {
        id,
        status: req_text(data, "status", "ticket result")?,
        version: req_num(data, "version", "ticket result")?,
    })
}

fn bounded(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.trim().len())
}

fn version_ok(value: i64) -> bool {
    (1..=9_007_199_254_740_991).contains(&value)
}

fn key_ok(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

fn invalid(message: &str) -> SupportError {
    SupportError::Invalid(message.to_owned())
}

fn validate_create(input: &CreateTicket) -> Result<(), SupportError> {
    match input {
        CreateTicket::General { title, issue } => {
            if !bounded(title, 3, 160) {
                return Err(invalid("Use an issue title of at least 3 characters."));
            }
            if !bounded(issue, 3, 4_000) {
                return Err(invalid("Describe the issue in at least 3 characters."));
            }
        }
        CreateTicket::Order {
            order_id,
            source_version,
            title,
            issue,
            owner_id,
            due_date,
        } => {
            if !bounded(order_id, 1, 200) {
                return Err(invalid("Choose a current order source."));
            }
            if !version_ok(*source_version) {
                return Err(invalid("Choose a current order source."));
            }
            if !bounded(title, 3, 160) {
                return Err(invalid("Use an issue title of at least 3 characters."));
            }
            if !bounded(issue, 3, 4_000) {
                return Err(invalid("Describe the issue in at least 3 characters."));
            }
            if !bounded(owner_id, 1, 200) {
                return Err(invalid("Choose an eligible support colleague."));
            }
            if due_date.trim().is_empty() {
                return Err(invalid("Choose a follow-up due date."));
            }
        }
    }
    Ok(())
}

fn validate_change(change: &TicketChangeInput) -> Result<(), SupportError> {
    if !version_ok(change.expected_version()) {
        return Err(invalid("Reload the ticket before recording the change."));
    }
    if !bounded(change.reason(), 3, 4_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    let need_owner_date = |owner_id: &str, due_date: &str| -> Result<(), SupportError> {
        if !bounded(owner_id, 1, 200) {
            return Err(invalid("Choose an eligible support colleague."));
        }
        if due_date.trim().is_empty() {
            return Err(invalid("Choose a follow-up due date."));
        }
        Ok(())
    };
    match change {
        TicketChangeInput::Triage {
            owner_id, due_date, ..
        }
        | TicketChangeInput::Reassign {
            owner_id, due_date, ..
        } => need_owner_date(owner_id, due_date)?,
        TicketChangeInput::Confirm {
            note_id,
            note_version,
            ..
        } => {
            if !bounded(note_id, 1, 200) || !version_ok(*note_version) {
                return Err(invalid("Choose the recorded customer contact evidence."));
            }
        }
        TicketChangeInput::EditReport { title, issue, .. } => {
            if !bounded(title, 3, 160) {
                return Err(invalid("Use an issue title of at least 3 characters."));
            }
            if !bounded(issue, 3, 4_000) {
                return Err(invalid("Describe the issue in at least 3 characters."));
            }
        }
        _ => {}
    }
    Ok(())
}

fn command_key(body: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in body.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("support-{hash:016x}")
}

fn mint_create_key(tag: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("support-{tag}-{nonce}");
    key_ok(&key).then_some(key)
}

fn entropy_unavailable() -> SupportError {
    SupportError::Unavailable(
        "secure request key is unavailable; reload the page, then try again".into(),
    )
}

fn create_body(input: &CreateTicket) -> Result<String, SupportError> {
    validate_create(input)?;
    let value = match input {
        CreateTicket::General { title, issue } => serde_json::json!({
            "kind": "general",
            "title": title.trim(),
            "issue": issue.trim(),
        }),
        CreateTicket::Order {
            order_id,
            source_version,
            title,
            issue,
            owner_id,
            due_date,
        } => serde_json::json!({
            "orderId": order_id.trim(),
            "sourceVersion": source_version,
            "title": title.trim(),
            "issue": issue.trim(),
            "ownerId": owner_id.trim(),
            "dueDate": due_date.trim(),
        }),
    };
    Ok(value.to_string())
}

fn change_body(id: &str, change: &TicketChangeInput) -> Result<String, SupportError> {
    validate_change(change)?;
    let mut value = serde_json::json!({
        "id": id,
        "action": change.action(),
        "expectedVersion": change.expected_version(),
        "reason": change.reason().trim(),
    });
    match change {
        TicketChangeInput::Triage {
            owner_id, due_date, ..
        }
        | TicketChangeInput::Reassign {
            owner_id, due_date, ..
        } => {
            value["ownerId"] = serde_json::json!(owner_id.trim());
            value["dueDate"] = serde_json::json!(due_date.trim());
        }
        TicketChangeInput::Confirm {
            note_id,
            note_version,
            ..
        } => {
            value["noteId"] = serde_json::json!(note_id.trim());
            value["noteVersion"] = serde_json::json!(note_version);
        }
        TicketChangeInput::EditReport { title, issue, .. } => {
            value["title"] = serde_json::json!(title.trim());
            value["issue"] = serde_json::json!(issue.trim());
        }
        _ => {}
    }
    Ok(value.to_string())
}

fn workspace_of(data: &Value) -> Result<TicketWorkspace, SupportError> {
    let rows = items_of(data)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(ticket_of(row)?);
    }
    let mut sources = Vec::new();
    if let Some(rows) = data.get("sources").and_then(Value::as_array) {
        for row in rows {
            sources.push(order_source_of(row)?);
        }
    }
    Ok(TicketWorkspace {
        items,
        can_create: bool_of(data, "canCreate", "ticket workspace")?,
        can_create_order: bool_of(data, "canCreateOrder", "ticket workspace")?,
        sources,
    })
}

fn detail_of(data: &Value) -> Result<TicketDetail, SupportError> {
    let mut ticket = ticket_of(row_of(data, "ticket")?)?;
    ticket.managed = data
        .get("managedInFieldService")
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed("ticket"))?;
    let mut recipients = Vec::new();
    if let Some(rows) = data.get("recipients").and_then(Value::as_array) {
        for row in rows {
            recipients.push(recipient_of(row)?);
        }
    }
    let mut notes = Vec::new();
    if let Some(rows) = data.get("notes").and_then(Value::as_array) {
        for row in rows {
            notes.push(note_of(row)?);
        }
    }
    let history = data
        .get("history")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| history_event_of(row).ok())
                .collect()
        })
        .unwrap_or_default();
    Ok(TicketDetail {
        ticket,
        can_work: bool_of(data, "canWork", "ticket")?,
        can_manage: bool_of(data, "canManage", "ticket")?,
        can_report: bool_of(data, "canReport", "ticket")?,
        can_confirm: bool_of(data, "canConfirm", "ticket")?,
        can_reopen: bool_of(data, "canReopen", "ticket")?,
        recipients,
        notes,
        history,
    })
}

fn incident_source_of(row: &Value) -> Result<IncidentTicketSource, SupportError> {
    let id = req_text(row, "id", "incident ticket")?;
    if id.is_empty() {
        return Err(malformed("incident ticket"));
    }
    Ok(IncidentTicketSource {
        id,
        title: req_text(row, "title", "incident ticket")?,
        version: req_num(row, "version", "incident ticket")?,
        status: opt_text(row, "status", "incident ticket")?,
    })
}

fn incident_link_of(row: &Value) -> Result<IncidentLink, SupportError> {
    let id = req_text(row, "id", "incident link")?;
    if id.is_empty() {
        return Err(malformed("incident link"));
    }
    Ok(IncidentLink {
        id,
        title: req_text(row, "title", "incident link")?,
        status: opt_text(row, "status", "incident link")?,
        version: req_num(row, "version", "incident link")?,
    })
}

fn incident_candidate_of(row: &Value) -> Result<IncidentCandidate, SupportError> {
    let id = req_text(row, "id", "incident candidate")?;
    if id.is_empty() {
        return Err(malformed("incident candidate"));
    }
    Ok(IncidentCandidate {
        id,
        title: req_text(row, "title", "incident candidate")?,
        version: req_num(row, "version", "incident candidate")?,
    })
}

fn incident_history_of(row: &Value) -> Result<IncidentHistoryEvent, SupportError> {
    Ok(IncidentHistoryEvent {
        id: opt_text(row, "id", "incident history")?,
        version: row
            .get("version")
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        action: opt_text(row, "action", "incident history")?,
        reason: opt_text(row, "reason", "incident history")?,
    })
}

fn validate_create_incident(input: &CreateIncident) -> Result<(), SupportError> {
    if !bounded(&input.ticket_id, 1, 200) || !version_ok(input.ticket_version) {
        return Err(invalid("Choose a current customer case."));
    }
    if !bounded(&input.title, 3, 160) {
        return Err(invalid("Use an incident title of at least 3 characters."));
    }
    if !bounded(&input.impact, 3, 4_000) {
        return Err(invalid(
            "Describe the customer impact in at least 3 characters.",
        ));
    }
    if !matches!(
        input.severity.trim(),
        "critical" | "high" | "normal"
    ) {
        return Err(invalid("Choose incident severity."));
    }
    if !bounded(&input.owner_id, 1, 200) {
        return Err(invalid("Choose an eligible incident owner."));
    }
    if input.due_date.trim().is_empty() {
        return Err(invalid("Choose the next update due date."));
    }
    Ok(())
}

fn validate_incident_change(change: &IncidentChangeInput) -> Result<(), SupportError> {
    if !version_ok(change.expected_version()) {
        return Err(invalid("Reload the incident before recording the change."));
    }
    if !bounded(change.reason(), 3, 4_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    match change {
        IncidentChangeInput::Mitigate {
            root_cause,
            mitigation,
            ..
        } => {
            if !bounded(root_cause, 3, 4_000) {
                return Err(invalid(
                    "Describe the root cause in at least 3 characters.",
                ));
            }
            if !bounded(mitigation, 3, 4_000) {
                return Err(invalid(
                    "Describe mitigation evidence in at least 3 characters.",
                ));
            }
        }
        IncidentChangeInput::Reassign {
            owner_id, due_date, ..
        } => {
            if !bounded(owner_id, 1, 200) {
                return Err(invalid("Choose an eligible incident owner."));
            }
            if due_date.trim().is_empty() {
                return Err(invalid("Choose the next update due date."));
            }
        }
        IncidentChangeInput::Link {
            ticket_id,
            ticket_version,
            ..
        } => {
            if !bounded(ticket_id, 1, 200) || !version_ok(*ticket_version) {
                return Err(invalid("Choose a customer case in the same scope."));
            }
        }
        IncidentChangeInput::Unlink { ticket_id, .. } => {
            if !bounded(ticket_id, 1, 200) {
                return Err(invalid("Choose the linked case to unlink."));
            }
        }
        _ => {}
    }
    Ok(())
}

fn create_incident_body(input: &CreateIncident) -> Result<String, SupportError> {
    validate_create_incident(input)?;
    Ok(serde_json::json!({
        "action": "create",
        "ticketId": input.ticket_id.trim(),
        "ticketVersion": input.ticket_version,
        "title": input.title.trim(),
        "impact": input.impact.trim(),
        "severity": input.severity.trim(),
        "ownerId": input.owner_id.trim(),
        "dueDate": input.due_date.trim(),
    })
    .to_string())
}

fn incident_change_body(id: &str, change: &IncidentChangeInput) -> Result<String, SupportError> {
    validate_incident_change(change)?;
    let mut value = serde_json::json!({
        "id": id,
        "action": change.action(),
        "expectedVersion": change.expected_version(),
        "reason": change.reason().trim(),
    });
    match change {
        IncidentChangeInput::Mitigate {
            root_cause,
            mitigation,
            ..
        } => {
            value["rootCause"] = serde_json::json!(root_cause.trim());
            value["mitigation"] = serde_json::json!(mitigation.trim());
        }
        IncidentChangeInput::Reassign {
            owner_id, due_date, ..
        } => {
            value["ownerId"] = serde_json::json!(owner_id.trim());
            value["dueDate"] = serde_json::json!(due_date.trim());
        }
        IncidentChangeInput::Link {
            ticket_id,
            ticket_version,
            ..
        } => {
            value["ticketId"] = serde_json::json!(ticket_id.trim());
            value["ticketVersion"] = serde_json::json!(ticket_version);
        }
        IncidentChangeInput::Unlink { ticket_id, .. } => {
            value["ticketId"] = serde_json::json!(ticket_id.trim());
        }
        _ => {}
    }
    Ok(value.to_string())
}

fn incident_workspace_of(data: &Value) -> Result<IncidentWorkspace, SupportError> {
    let rows = items_of(data)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(incident_of(row)?);
    }
    let mut tickets = Vec::new();
    if let Some(rows) = data.get("tickets").and_then(Value::as_array) {
        for row in rows {
            tickets.push(incident_source_of(row)?);
        }
    }
    Ok(IncidentWorkspace {
        items,
        tickets,
        can_manage: bool_of(data, "canManage", "incident workspace")?,
    })
}

fn incident_detail_of(data: &Value) -> Result<IncidentDetail, SupportError> {
    let row = row_of(data, "incident")?;
    let incident = incident_of(row)?;
    let mut links = Vec::new();
    if let Some(rows) = data.get("links").and_then(Value::as_array) {
        for item in rows {
            links.push(incident_link_of(item)?);
        }
    }
    let mut recipients = Vec::new();
    if let Some(rows) = data.get("recipients").and_then(Value::as_array) {
        for item in rows {
            recipients.push(recipient_of(item)?);
        }
    }
    let mut candidates = Vec::new();
    if let Some(rows) = data.get("candidates").and_then(Value::as_array) {
        for item in rows {
            candidates.push(incident_candidate_of(item)?);
        }
    }
    let history = data
        .get("history")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|item| incident_history_of(item).ok())
                .collect()
        })
        .unwrap_or_default();
    Ok(IncidentDetail {
        incident,
        root_cause: opt_text(row, "root_cause", "incident")?,
        mitigation: opt_text(row, "mitigation", "incident")?,
        mitigated_by: opt_text(row, "mitigated_by", "incident")?,
        links,
        recipients,
        candidates,
        history,
        can_manage: bool_of(data, "canManage", "incident")?,
        can_work: bool_of(data, "canWork", "incident")?,
        can_review: bool_of(data, "canReview", "incident")?,
        can_reopen: bool_of(data, "canReopen", "incident")?,
    })
}

impl<T: Transport + Send + Sync> SupportPort for HttpSupportPort<T> {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        Box::pin(async move {
            let reply = self.get("")?;
            let data = data_of(&reply.body)?;
            let rows = items_of(&data)?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(ticket_of(row)?);
            }
            Ok(TicketPage { items })
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let suffix = by_id(id);
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_TICKET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let mut ticket = ticket_of(row_of(&data, "ticket")?)?;
            ticket.managed = data
                .get("managedInFieldService")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("ticket"))?;
            Ok(Some(ticket))
        })
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        Box::pin(async move {
            let reply = self.get("/incidents")?;
            let data = data_of(&reply.body)?;
            let rows = items_of(&data)?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(incident_of(row)?);
            }
            Ok(IncidentPage { items })
        })
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("incident id is required".into()));
            }
            let suffix = format!("/incidents{}", by_id(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_INCIDENT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(incident_of(row_of(&data, "incident")?)?))
        })
    }

    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        Box::pin(async move {
            let reply = self.get("")?;
            let data = data_of(&reply.body)?;
            workspace_of(&data)
        })
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let suffix = by_id(id);
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_TICKET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(detail_of(&data)?))
        })
    }

    fn list_order_recipients<'a>(&'a self, order_id: &'a str) -> Fut<'a, Vec<Recipient>> {
        Box::pin(async move {
            if order_id.is_empty() {
                return Err(SupportError::Invalid("order id is required".into()));
            }
            let suffix = format!("?order_id={}", escape(order_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| SupportError::Unavailable("missing recipients in Support response".into()))?;
            let mut recipients = Vec::with_capacity(rows.len());
            for row in rows {
                recipients.push(recipient_of(row)?);
            }
            Ok(recipients)
        })
    }

    fn create_ticket<'a>(&'a self, input: &'a CreateTicket) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            let body = create_body(input)?;
            let tag = match input {
                CreateTicket::General { .. } => "ticket",
                CreateTicket::Order { .. } => "order",
            };
            let key = mint_create_key(tag).ok_or_else(entropy_unavailable)?;
            let reply = self.post("", &body, &key)?;
            let data = data_of(&reply.body)?;
            result_of(&data)
        })
    }

    fn create_ticket_with_key<'a>(
        &'a self,
        input: &'a CreateTicket,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !key_ok(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = create_body(input)?;
            let reply = self.post("", &body, key)?;
            let data = data_of(&reply.body)?;
            result_of(&data)
        })
    }

    fn change_ticket<'a>(
        &'a self,
        id: &'a str,
        change: &'a TicketChangeInput,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let body = change_body(id, change)?;
            let key = command_key(&body);
            let reply = self.post("", &body, &key)?;
            let data = data_of(&reply.body)?;
            result_of(&data)
        })
    }

    fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
        Box::pin(async move {
            let reply = self.get("/incidents")?;
            let data = data_of(&reply.body)?;
            incident_workspace_of(&data)
        })
    }

    fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("incident id is required".into()));
            }
            let suffix = format!("/incidents{}", by_id(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_INCIDENT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(incident_detail_of(&data)?))
        })
    }

    fn create_incident<'a>(&'a self, input: &'a CreateIncident) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            let body = create_incident_body(input)?;
            let key = mint_create_key("incident").ok_or_else(entropy_unavailable)?;
            let reply = self.post("/incidents", &body, &key)?;
            let data = data_of(&reply.body)?;
            result_of(&data)
        })
    }

    fn create_incident_with_key<'a>(
        &'a self,
        input: &'a CreateIncident,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !key_ok(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = create_incident_body(input)?;
            let reply = self.post("/incidents", &body, key)?;
            let data = data_of(&reply.body)?;
            result_of(&data)
        })
    }

    fn change_incident<'a>(
        &'a self,
        id: &'a str,
        change: &'a IncidentChangeInput,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("incident id is required".into()));
            }
            let body = incident_change_body(id, change)?;
            let key = command_key(&body);
            let reply = self.post("/incidents", &body, &key)?;
            let data = data_of(&reply.body)?;
            result_of(&data)
        })
    }
}
