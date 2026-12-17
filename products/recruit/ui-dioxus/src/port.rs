use std::fmt;
use std::future::Future;
use std::pin::Pin;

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
    pub can_review: Option<bool>,
    pub actor_id: Option<String>,
    pub owner_id: Option<String>,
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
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
pub enum RecruitError {
    Unauthorized,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for RecruitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecruitError::Unauthorized => write!(f, "unauthorized"),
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
    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage>;
    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>>;
    fn get_application_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ApplicationDetail>> {
        Box::pin(async move {
            Ok(self
                .get_application(id)
                .await?
                .map(|application| ApplicationDetail {
                    application,
                    requisition_id: None,
                    candidate_email: None,
                    retention_until: None,
                    owner_eligible: None,
                    version: None,
                    can_write: None,
                    proposal_status: None,
                    owners: Vec::new(),
                    proposal: None,
                    can_review: None,
                    actor_id: None,
                    owner_id: None,
                }))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn change_application<'a>(
        &'a self,
        _id: &'a str,
        _action: ApplicationAction,
        _expected_version: i64,
        _reason: &'a str,
        _owner_id: Option<&'a str>,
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
                401 | 403 => RecruitError::Unauthorized,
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

fn error_message(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("message")?
        .as_str()
        .map(str::to_owned)
}

fn error_code(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?.get("code")?.as_str().map(str::to_owned)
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

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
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
            if application_id_of
                .as_deref()
                .is_some_and(|seen| seen != application_id)
            {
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

fn detail_at(row: &Value, data: Option<&Value>) -> Result<ApplicationDetail, RecruitError> {
    let application = application_of(row)
        .ok_or_else(|| RecruitError::Unavailable("malformed application".into()))?;
    let proposal = match data {
        Some(parent) => proposal_of(parent, &application.id)?,
        None => None,
    };
    let proposal_status = proposal.as_ref().map(|seen| seen.status.clone());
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
        can_review: match data {
            Some(parent) => opt_flag(parent, "canReview")?,
            None => None,
        },
        actor_id: match data {
            Some(parent) => opt_text(parent, "actorId")?,
            None => None,
        },
        owner_id: opt_text(row, "owner_id")?,
    })
}

#[cfg(test)]
fn detail_of(row: &Value) -> Result<ApplicationDetail, RecruitError> {
    detail_at(row, None)
}

fn detail_full(data: &Value) -> Result<ApplicationDetail, RecruitError> {
    let raw = data
        .get("application")
        .ok_or_else(|| RecruitError::Unavailable("missing application".into()))?;
    detail_at(raw, Some(data))
}

fn key_ok(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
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
        key: &'a str,
    ) -> Fut<'a, ApplicationReceipt> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            if !key_ok(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = change_body(action, expected_version, reason, owner_id)?;
            let suffix = format!("/applications/{}", escape(id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            receipt_of(&data, id)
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
            if !key_ok(key) {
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
            if !key_ok(key) {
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
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        ApplicationAction, ProposalAction, Recommendation, change_body, detail_full, detail_of,
        key_ok, proposal_body, proposal_change_body, proposal_create_receipt_of,
        proposal_review_receipt_of, receipt_of,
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
        let detail = detail_of(&row).expect("detail");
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
        let detail = detail_of(&row).expect("detail");
        assert_eq!(detail.owner_eligible, Some(false));
        assert_eq!(detail.requisition_id, None);
    }

    #[test]
    fn detail_rejects_malformed_aliases() {
        for row in [
            json!({"id":"a1","job_title":"E","candidate_name":"J","status":"applied","owner_eligible":2}),
            json!({"id":"a1","job_title":"E","candidate_name":"J","status":"applied","candidate_email":7}),
        ] {
            assert!(detail_of(&row).is_err(), "row: {row}");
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
    fn key_bounds_match_owner_contract() {
        assert!(key_ok("rec:app1:3:1"));
        assert!(!key_ok("short"));
        assert!(!key_ok("bad key with spaces"));
        assert!(!key_ok(&"a".repeat(181)));
    }
}
