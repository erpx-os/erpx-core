use std::fmt;
use std::future::Future;
use std::pin::Pin;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedSales {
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
}

const CTX_HEADERS: [&str; 6] = [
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
            "{}/api/v1/holdings/{}/crm{}",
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, CrmError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn post(
        &self,
        suffix: &str,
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
        headers.extend(extra.iter().cloned());
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(CrmError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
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
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn collaboration_lead(&self, id: &str) -> Result<Option<String>, CrmError> {
        let suffix = format!("/collaboration-lead?id={}", escape(id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        if data.is_null() {
            return Ok(None);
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
                401 | 403 => CrmError::Unauthorized,
                404 => CrmError::NotFound,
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
        && !receipt.opportunity_id.is_empty()
        && receipt.opportunity_id.chars().count() <= 200
        && !receipt.opportunity_id.chars().any(char::is_control)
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

pub fn command_key(lead_id: &str, change: &OpportunityChange) -> String {
    let expected = change.expected_version.to_string();
    let lead_version = change.lead_version.to_string();
    shared_command_key(
        "crm-opportunity-change",
        &[
            lead_id,
            &change.action,
            &expected,
            &lead_version,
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
        value
            .as_ref()
            .map(|text| !text.trim().is_empty() && text.chars().count() <= 200)
            .unwrap_or(false)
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
            let loss = change.loss_reason.as_deref().unwrap_or("other");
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
    receipt.stage == stage
        && change.expected_version.checked_add(1) == Some(receipt.version)
        && change.lead_version.checked_add(1) == Some(receipt.lead_version)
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

impl<T: Transport + Send + Sync> CrmPort for HttpCrmPort<T> {
    fn list_leads<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, LeadPage> {
        Box::pin(async move {
            let suffix = format!("/leads{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = items_of(&data)?
                .iter()
                .filter_map(lead_of)
                .collect();
            Ok(LeadPage {
                items,
                next_cursor: data
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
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
                    opportunity.can_act = data.get("canAct").and_then(Value::as_bool);
                    opportunity.can_manage =
                        data.get("canManage").and_then(Value::as_bool);
                    opportunity.customers = customers_of(&data);
                    opportunity.recipients = recipients_of(&data);
                    opportunity.company_currency =
                        text_of(&data, &["companyCurrency", "company_currency"]);
                    Ok(Some(opportunity))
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
            let body = serde_json::json!({
                "action": change.action,
                "expectedVersion": change.expected_version,
                "leadVersion": change.lead_version,
                "quoteId": change.quote_id,
                "quoteVersion": change.quote_version,
                "lossReason": change.loss_reason,
                "salesId": change.sales_id,
                "salesVersion": change.sales_version,
                "reservationId": change.reservation_id,
                "propertyId": change.property_id,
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
            if !opportunity_receipt_matches(&receipt, change) {
                return Err(CrmError::Unavailable(
                    "mismatched opportunity receipt in CRM response".into(),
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
            let items = items_of(&data)?
                .iter()
                .filter_map(activity_of)
                .collect();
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
            let mut matching = items_of(&data)?
                .iter()
                .filter(|row| row.get("id").and_then(Value::as_str) == Some(id));
            let Some(row) = matching.next() else {
                return Err(CrmError::Unavailable(
                    "missing activity in CRM activity response".into(),
                ));
            };
            if matching.next().is_some() {
                return Err(CrmError::Unavailable(
                    "duplicate activity in CRM activity response".into(),
                ));
            }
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
            let mut matching = items_of(&data)?
                .iter()
                .filter(|row| row.get("id").and_then(Value::as_str) == Some(id));
            let Some(row) = matching.next() else {
                return Ok(None);
            };
            if matching.next().is_some() {
                return Err(CrmError::Unavailable(
                    "duplicate activity in CRM response".into(),
                ));
            }
            Ok(activity_of(row))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ActivityChange, ActivityCreate, ActivityReceipt, LeadCreate, LeadCreateReceipt,
        LeadQualify, LeadQualifyReceipt, LeadReassign, LeadReassignReceipt, OpportunityChange,
        OpportunityReceipt, activity_change_context_of, activity_change_key,
        activity_change_receipt_matches, activity_create_receipt_matches, activity_key,
        command_key, lead_create_key, lead_create_receipt_matches, opportunity_receipt_matches,
        qualify_key, qualify_receipt_matches, reassign_key, reassign_receipt_matches,
        valid_command_key, valid_expected_value, validate_activity, validate_activity_change,
        validate_change, validate_lead_create, validate_qualify, validate_reassign,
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
            id: "opp-1".to_owned(),
            version: 2,
            lead_version: 3,
            stage: "negotiation".to_owned(),
        };
        assert!(opportunity_receipt_matches(&receipt, &change));
        let mut wrong_stage = receipt.clone();
        wrong_stage.stage = "won".to_owned();
        assert!(!opportunity_receipt_matches(&wrong_stage, &change));
        let mut wrong_version = receipt.clone();
        wrong_version.version = 3;
        assert!(!opportunity_receipt_matches(&wrong_version, &change));
        let mut wrong_lead = receipt.clone();
        wrong_lead.lead_version = 2;
        assert!(!opportunity_receipt_matches(&wrong_lead, &change));
        let mut reopen = change.clone();
        reopen.action = "reopen".to_owned();
        let mut reopen_receipt = receipt.clone();
        reopen_receipt.stage = "discovery".to_owned();
        assert!(opportunity_receipt_matches(&reopen_receipt, &reopen));
        let mut unknown = change.clone();
        unknown.action = "reassign".to_owned();
        assert!(!opportunity_receipt_matches(&receipt, &unknown));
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
            opportunity_id: "opportunity-1".to_owned(),
        };
        assert!(qualify_receipt_matches(&receipt, "lead-1", &qualify));
        assert!(!qualify_receipt_matches(&receipt, "lead-2", &qualify));
        let mut wrong_version = receipt.clone();
        wrong_version.version = 3;
        assert!(!qualify_receipt_matches(&wrong_version, "lead-1", &qualify));
        let mut blank_opportunity = receipt.clone();
        blank_opportunity.opportunity_id = String::new();
        assert!(!qualify_receipt_matches(&blank_opportunity, "lead-1", &qualify));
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
}
