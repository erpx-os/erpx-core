use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{command_key as shared_command_key, error_message, escape, valid_command_key};
use erpx_client::{Transport, TransportResponse};
use serde_json::Value;

pub const TIMELINE_PAGE_LIMIT: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngagementError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Denied(String),
    Conflict(String),
}

impl fmt::Display for EngagementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized => write!(f, "unauthorized"),
            Self::NotFound => write!(f, "not found"),
            Self::Unavailable(message) => write!(f, "unavailable: {message}"),
            Self::Invalid(message) => write!(f, "invalid request: {message}"),
            Self::Denied(message) => write!(f, "denied: {message}"),
            Self::Conflict(message) => write!(f, "conflict: {message}"),
        }
    }
}

impl std::error::Error for EngagementError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, EngagementError>> + Send + 'a>>;

#[derive(Clone, Debug, PartialEq)]
pub struct EngagementEvent {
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
pub struct EngagementRoi {
    pub finance_posted_revenue_minor: Option<i64>,
    pub linked_cost_minor: Option<i64>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimelinePage {
    pub candidate_id: String,
    pub candidate_status: String,
    pub candidate_version: i64,
    pub items: Vec<EngagementEvent>,
    pub next_cursor_version: Option<i64>,
    pub roi: Option<EngagementRoi>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordEngagement {
    pub expected_version: i64,
    pub event_type: String,
    pub channel: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngagementReceipt {
    pub id: String,
    pub version: i64,
}

pub trait MarketingEngagementPort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn get_timeline<'a>(
        &'a self,
        candidate_id: &'a str,
        limit: usize,
        cursor_version: Option<i64>,
    ) -> Fut<'a, TimelinePage>;
    fn record_engagement<'a>(
        &'a self,
        candidate_id: &'a str,
        input: &'a RecordEngagement,
    ) -> Fut<'a, EngagementReceipt>;
}

pub struct HttpMarketingEngagementPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<erpx_client::Context>,
    transport: T,
}

impl<T: Transport> HttpMarketingEngagementPort<T> {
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

    pub fn with_context(mut self, context: erpx_client::Context) -> Self {
        self.context = Some(context);
        self
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/marketing{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        erpx_client::legal_wire::scoped_headers(
            &self.headers,
            self.context.as_ref(),
            None,
        )
    }

    fn engagement_key(&self, candidate_id: &str, input: &RecordEngagement) -> String {
        let version = input.expected_version.to_string();
        let company = self.context.as_ref().map_or("", |context| context.company());
        let assignment = self
            .context
            .as_ref()
            .map_or("", |context| context.assignment());
        let branch = self
            .context
            .as_ref()
            .and_then(|context| context.branch())
            .unwrap_or("");
        let department = self
            .context
            .as_ref()
            .and_then(|context| context.department())
            .unwrap_or("");
        shared_command_key(
            "marketing-engagement",
            &[
                &self.slug,
                company,
                assignment,
                branch,
                department,
                candidate_id,
                &version,
                &input.event_type,
                &input.channel,
                &input.reason,
            ],
        )
    }

    fn capture_key(&self, input: &CaptureCandidate) -> String {
        let company = self.context.as_ref().map_or("", |context| context.company());
        let assignment = self
            .context
            .as_ref()
            .map_or("", |context| context.assignment());
        let branch = self
            .context
            .as_ref()
            .and_then(|context| context.branch())
            .unwrap_or("");
        let department = self
            .context
            .as_ref()
            .and_then(|context| context.department())
            .unwrap_or("");
        let form_version = input.form_version.to_string();
        let mut parts: Vec<String> = vec![
            self.slug.clone(),
            company.to_owned(),
            assignment.to_owned(),
            branch.to_owned(),
            department.to_owned(),
            input.form_id.clone(),
            form_version,
            input.branch_id.clone(),
            input.contact_name.clone(),
            input.contact_detail.clone(),
            input.consent_evidence.clone(),
        ];
        attribution_parts(&input.attribution, &mut parts);
        parts.push(input.brief.clone());
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        shared_command_key("marketing-candidate", &refs)
    }

    fn reply_error(status: u16, body: &str) -> EngagementError {
        let message =
            error_message(body).unwrap_or_else(|| format!("http {status}"));
        match status {
            401 => EngagementError::Unauthorized,
            403 => EngagementError::Denied(message),
            404 => EngagementError::NotFound,
            409 => EngagementError::Conflict(message),
            400 | 422 => EngagementError::Invalid(message),
            _ => EngagementError::Unavailable(message),
        }
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, EngagementError> {
        if self.slug.is_empty() {
            return Err(EngagementError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(EngagementError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(reply)
        } else {
            Err(Self::reply_error(reply.status, &reply.body))
        }
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, EngagementError> {
        if self.slug.is_empty() {
            return Err(EngagementError::Invalid("holding slug is required".into()));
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
            .map_err(EngagementError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(reply)
        } else {
            Err(Self::reply_error(reply.status, &reply.body))
        }
    }
}

fn bad() -> EngagementError {
    EngagementError::Unavailable("malformed engagement timeline response".into())
}

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn int_of(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|key| {
        row.get(*key)
            .and_then(Value::as_i64)
            .or_else(|| row.get(*key).and_then(Value::as_str).and_then(|value| value.trim().parse::<i64>().ok()))
    })
}

fn opt_minor_of(row: &Value, keys: &[&str]) -> Result<Option<i64>, EngagementError> {
    for key in keys {
        if let Some(value) = row.get(*key) {
            if value.is_null() {
                return Ok(None);
            }
            return match value.as_i64() {
                Some(amount) if amount >= 0 => Ok(Some(amount)),
                _ => Err(bad()),
            };
        }
    }
    Err(bad())
}

fn roi_of(data: &Value) -> Result<Option<EngagementRoi>, EngagementError> {
    let Some(value) = data.get("roi") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    if !value.is_object() {
        return Err(bad());
    }
    let currency = match value.get("currency") {
        Some(Value::String(code))
            if !code.is_empty()
                && code.chars().count() <= 8
                && code.chars().all(|character| character.is_ascii_alphabetic()) =>
        {
            code.clone()
        }
        _ => return Err(bad()),
    };
    let finance_posted_revenue_minor = opt_minor_of(
        value,
        &["financePostedRevenueMinor", "finance_posted_revenue_minor"],
    )?;
    let linked_cost_minor =
        opt_minor_of(value, &["linkedCostMinor", "linked_cost_minor"])?;
    if finance_posted_revenue_minor.is_none() && linked_cost_minor.is_none() {
        return Err(bad());
    }
    Ok(Some(EngagementRoi {
        finance_posted_revenue_minor,
        linked_cost_minor,
        currency,
    }))
}

pub fn roi_basis_points(roi: &EngagementRoi) -> Option<i64> {
    let revenue = roi.finance_posted_revenue_minor?;
    let cost = roi.linked_cost_minor?;
    if cost <= 0 {
        return None;
    }
    let basis = (i128::from(revenue) - i128::from(cost)) * 10_000 / i128::from(cost);
    i64::try_from(basis).ok()
}

fn minor_text(amount: i64, currency: &str) -> String {
    if currency.is_empty() {
        format!("{amount} minor units")
    } else {
        format!("{amount} minor units {currency}")
    }
}

fn percent_text(basis_points: i64) -> String {
    let sign = if basis_points < 0 { "-" } else { "" };
    let magnitude = basis_points.unsigned_abs();
    format!("{sign}{}.{:02}%", magnitude / 100, magnitude % 100)
}

pub fn engagement_roi_lines(roi: Option<&EngagementRoi>) -> Vec<String> {
    let Some(roi) = roi else {
        return vec![
            "ROI readback is absent for this candidate — no finance-posted revenue or explicitly linked cost has been reported. Absent is not zero.".to_owned(),
        ];
    };
    let revenue = match roi.finance_posted_revenue_minor {
        Some(amount) => format!(
            "Finance-posted revenue: {} (finance posted)",
            minor_text(amount, &roi.currency)
        ),
        None => "Finance-posted revenue: not reported yet (absent, not zero)".to_owned(),
    };
    let cost = match roi.linked_cost_minor {
        Some(amount) => format!(
            "Explicitly linked cost: {}",
            minor_text(amount, &roi.currency)
        ),
        None => "Explicitly linked cost: not reported yet (absent, not zero)".to_owned(),
    };
    let result = match roi_basis_points(roi) {
        Some(basis) => format!("ROI: {} basis points ({})", basis, percent_text(basis)),
        None => {
            "ROI: not calculable yet — requires both finance-posted revenue and a non-zero explicitly linked cost.".to_owned()
        }
    };
    vec![revenue, cost, result]
}

fn data_of(body: &str) -> Result<Value, EngagementError> {
    let root: Value = serde_json::from_str(body).map_err(|error| EngagementError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| EngagementError::Unavailable("missing data envelope".into()))
}

fn event_of(row: &Value) -> Option<EngagementEvent> {
    let id = text_of(row, &["id"]);
    let candidate_id = text_of(row, &["candidate_id", "candidateId"]);
    let event_type = text_of(row, &["event_type", "eventType"]);
    let channel = text_of(row, &["channel"]);
    let evidence = text_of(row, &["evidence"]);
    let actor_id = text_of(row, &["actor_id", "actorId"]);
    if id.is_empty() || candidate_id.is_empty() || actor_id.is_empty() {
        return None;
    }
    Some(EngagementEvent {
        id,
        candidate_id,
        version: int_of(row, &["version"])?,
        event_type,
        channel,
        evidence,
        actor_id,
        created_at: int_of(row, &["created_at", "createdAt"])?,
    })
}

pub fn timeline_page_of(body: &str, candidate_id: &str) -> Result<TimelinePage, EngagementError> {
    let data = data_of(body)?;
    if text_of(&data, &["candidateId", "candidate_id"]) != candidate_id {
        return Err(bad());
    }
    let candidate_version = int_of(&data, &["candidateVersion", "candidate_version"]).ok_or_else(bad)?;
    if candidate_version < 1 {
        return Err(bad());
    }
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > TIMELINE_PAGE_LIMIT {
        return Err(bad());
    }
    let mut seen = BTreeSet::new();
    let mut previous: Option<i64> = None;
    let mut items = Vec::new();
    for row in rows {
        let event = event_of(row).ok_or_else(bad)?;
        if event.candidate_id != candidate_id
            || event.version < 1
            || event.event_type.trim().chars().count() < 2
            || event.channel.trim().chars().count() < 2
            || event.evidence.trim().chars().count() < 3
            || !seen.insert(event.version)
            || previous.is_some_and(|held| event.version >= held)
        {
            return Err(bad());
        }
        previous = Some(event.version);
        items.push(event);
    }
    let next_cursor_version = int_of(&data, &["nextCursorVersion", "next_cursor_version"]);
    if let Some(cursor) = next_cursor_version {
        if cursor < 1 || items.last().is_none_or(|event| cursor != event.version) {
            return Err(bad());
        }
    }
    Ok(TimelinePage {
        candidate_id: candidate_id.to_owned(),
        candidate_status: text_of(&data, &["candidateStatus", "candidate_status"]),
        candidate_version,
        items,
        next_cursor_version,
        roi: roi_of(&data)?,
    })
}

pub fn append_timeline(existing: &[EngagementEvent], page: &TimelinePage) -> Vec<EngagementEvent> {
    let mut seen: BTreeSet<i64> = existing.iter().map(|event| event.version).collect();
    let mut out = existing.to_vec();
    for event in &page.items {
        if seen.insert(event.version) {
            out.push(event.clone());
        }
    }
    out
}

fn trimmed_valid(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    let count = trimmed.chars().count();
    if (min..=max).contains(&count) && !value.contains('\0') {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

pub fn build_record_engagement(
    expected_version: i64,
    event_type: &str,
    channel: &str,
    reason: &str,
) -> Result<RecordEngagement, EngagementError> {
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(EngagementError::Invalid(
            "reload the candidate before recording engagement".into(),
        ));
    }
    let event_type = trimmed_valid(event_type, 2, 80).ok_or_else(|| {
        EngagementError::Invalid("event type needs 2 to 80 characters".into())
    })?;
    let channel = trimmed_valid(channel, 2, 80).ok_or_else(|| {
        EngagementError::Invalid("channel needs 2 to 80 characters".into())
    })?;
    let reason = trimmed_valid(reason, 3, 3000).ok_or_else(|| {
        EngagementError::Invalid("evidence needs 3 to 3000 characters".into())
    })?;
    Ok(RecordEngagement {
        expected_version,
        event_type,
        channel,
        reason,
    })
}

pub fn record_engagement_key(candidate_id: &str, input: &RecordEngagement) -> String {
    shared_command_key(
        "marketing-engagement",
        &[
            candidate_id,
            &input.expected_version.to_string(),
            &input.event_type,
            &input.channel,
            &input.reason,
        ],
    )
}

pub fn engagement_title(event: &EngagementEvent) -> String {
    event.event_type.clone()
}

pub fn engagement_meta(event: &EngagementEvent) -> String {
    format!(
        "{} · revision {} · {}",
        event.channel, event.version, event.created_at
    )
}

impl<T: Transport + Send + Sync> MarketingEngagementPort for HttpMarketingEngagementPort<T> {
    fn scope_stamp(&self) -> String {
        let mut stamp = String::new();
        stamp.push_str(&self.slug.len().to_string());
        stamp.push(':');
        stamp.push_str(&self.slug);
        stamp.push(';');
        for (name, value) in &self.headers {
            stamp.push_str(&name.len().to_string());
            stamp.push(':');
            stamp.push_str(name);
            stamp.push_str(&value.len().to_string());
            stamp.push(':');
            stamp.push_str(value);
            stamp.push(';');
        }
        stamp.push_str(&erpx_client::ContextIdentity::stamp_of(&self.context));
        stamp
    }

    fn get_timeline<'a>(
        &'a self,
        candidate_id: &'a str,
        limit: usize,
        cursor_version: Option<i64>,
    ) -> Fut<'a, TimelinePage> {
        Box::pin(async move {
            if !valid_candidate_id(candidate_id)
                || !(1..=TIMELINE_PAGE_LIMIT).contains(&limit)
                || cursor_version
                    .is_some_and(|version| !(1..=9_007_199_254_740_991).contains(&version))
            {
                return Err(EngagementError::Invalid(
                    "review the engagement timeline request".into(),
                ));
            }
            let mut suffix = format!("/leads/{}/engagement-timeline?limit={limit}", escape(candidate_id));
            if let Some(cursor) = cursor_version {
                suffix.push_str(&format!("&cursorVersion={cursor}"));
            }
            let reply = self.get(&suffix)?;
            timeline_page_of(&reply.body, candidate_id)
        })
    }

    fn record_engagement<'a>(
        &'a self,
        candidate_id: &'a str,
        input: &'a RecordEngagement,
    ) -> Fut<'a, EngagementReceipt> {
        Box::pin(async move {
            if !valid_candidate_id(candidate_id) {
                return Err(EngagementError::Invalid(
                    "review the engagement timeline request".into(),
                ));
            }
            let built = build_record_engagement(
                input.expected_version,
                &input.event_type,
                &input.channel,
                &input.reason,
            )?;
            let key = self.engagement_key(candidate_id, &built);
            if !valid_command_key(&key) {
                return Err(EngagementError::Unavailable(
                    "a secure reference could not be created".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": built.expected_version,
                "eventType": built.event_type,
                "channel": built.channel,
                "reason": built.reason,
            })
            .to_string();
            let suffix = format!("/leads/{}/engagements", escape(candidate_id));
            let reply = self.post(&suffix, &body, &key)?;
            let data = data_of(&reply.body)?;
            let receipt = EngagementReceipt {
                id: text_of(&data, &["id"]),
                version: int_of(&data, &["version"]).unwrap_or(0),
            };
            if receipt.id != candidate_id || receipt.version != built.expected_version + 1 {
                return Err(bad());
            }
            Ok(receipt)
        })
    }
}

pub const CANDIDATE_PAGE_LIMIT: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct CaptureCandidate {
    pub form_id: String,
    pub form_version: i64,
    pub branch_id: String,
    pub contact_name: String,
    pub contact_detail: String,
    pub consent_evidence: String,
    pub attribution: BTreeMap<String, String>,
    pub brief: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CandidateRow {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub form_id: String,
    pub form_version: i64,
    pub form_name: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub contact_name: String,
    pub contact_detail: String,
    pub consent_evidence: String,
    pub attribution: BTreeMap<String, String>,
    pub brief: String,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub crm_lead_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub trait MarketingLeadCandidatePort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn list_candidates<'a>(&'a self) -> Fut<'a, Vec<CandidateRow>>;

    fn capture_candidate<'a>(
        &'a self,
        input: &'a CaptureCandidate,
    ) -> Fut<'a, CandidateReceipt>;
}

fn valid_candidate_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
}

fn valid_attribution(attribution: &BTreeMap<String, String>) -> bool {
    attribution.len() <= 50
        && attribution.iter().all(|(key, value)| {
            !key.is_empty()
                && key.chars().count() <= 200
                && value.chars().count() <= 300
                && !key.chars().any(char::is_control)
                && !value.chars().any(char::is_control)
        })
}

pub fn build_capture_candidate(
    form_id: &str,
    form_version: i64,
    branch_id: &str,
    contact_name: &str,
    contact_detail: &str,
    consent_evidence: &str,
    attribution: &BTreeMap<String, String>,
    brief: &str,
) -> Result<CaptureCandidate, EngagementError> {
    if !valid_candidate_id(form_id) || !valid_candidate_id(branch_id) {
        return Err(EngagementError::Invalid(
            "form and branch are required".into(),
        ));
    }
    if !(1..=9_007_199_254_740_991).contains(&form_version) {
        return Err(EngagementError::Invalid(
            "form version needs to be at least 1".into(),
        ));
    }
    if !valid_attribution(attribution) {
        return Err(EngagementError::Invalid(
            "review the attribution entries".into(),
        ));
    }
    Ok(CaptureCandidate {
        form_id: form_id.to_owned(),
        form_version,
        branch_id: branch_id.to_owned(),
        contact_name: trimmed_valid(contact_name, 2, 160).ok_or_else(|| {
            EngagementError::Invalid("contact name needs 2 to 160 characters".into())
        })?,
        contact_detail: trimmed_valid(contact_detail, 3, 3000).ok_or_else(|| {
            EngagementError::Invalid("contact detail needs 3 to 3000 characters".into())
        })?,
        consent_evidence: trimmed_valid(consent_evidence, 3, 3000).ok_or_else(|| {
            EngagementError::Invalid("consent evidence needs 3 to 3000 characters".into())
        })?,
        attribution: attribution.clone(),
        brief: trimmed_valid(brief, 3, 3000).ok_or_else(|| {
            EngagementError::Invalid("brief needs 3 to 3000 characters".into())
        })?,
    })
}

fn attribution_parts(attribution: &BTreeMap<String, String>, parts: &mut Vec<String>) {
    for (key, value) in attribution {
        parts.push(key.clone());
        parts.push(value.clone());
    }
}

pub fn capture_candidate_key(input: &CaptureCandidate) -> String {
    let form_version = input.form_version.to_string();
    let mut parts: Vec<String> = vec![
        input.form_id.clone(),
        form_version,
        input.branch_id.clone(),
        input.contact_name.clone(),
        input.contact_detail.clone(),
        input.consent_evidence.clone(),
    ];
    attribution_parts(&input.attribution, &mut parts);
    parts.push(input.brief.clone());
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    shared_command_key("marketing-candidate", &refs)
}

fn candidate_row_of(row: &Value) -> Result<CandidateRow, EngagementError> {
    let id = text_of(row, &["id"]);
    let status = text_of(row, &["status"]);
    let form_id = text_of(row, &["form_id", "formId"]);
    let form_name = text_of(row, &["form_name", "formName"]);
    let branch_id = text_of(row, &["branch_id", "branchId"]);
    let contact_name = text_of(row, &["contact_name", "contactName"]);
    let contact_detail = text_of(row, &["contact_detail", "contactDetail"]);
    let consent_evidence = text_of(row, &["consent_evidence", "consentEvidence"]);
    let brief = text_of(row, &["brief"]);
    let created_by = text_of(row, &["created_by", "createdBy"]);
    let attribution_json = text_of(row, &["attribution_json", "attributionJson"]);
    let attribution: BTreeMap<String, String> = if attribution_json.is_empty() {
        BTreeMap::new()
    } else {
        serde_json::from_str(&attribution_json).map_err(|_| bad())?
    };
    let version = int_of(row, &["version"]).ok_or_else(bad)?;
    let form_version = int_of(row, &["form_version", "formVersion"]).ok_or_else(bad)?;
    let created_at = int_of(row, &["created_at", "createdAt"]).ok_or_else(bad)?;
    let updated_at = int_of(row, &["updated_at", "updatedAt"]).ok_or_else(bad)?;
    if !valid_candidate_id(&id)
        || !matches!(status.as_str(), "pending" | "handed_off" | "rejected")
        || version < 1
        || form_version < 1
        || !valid_candidate_id(&form_id)
        || !valid_candidate_id(&branch_id)
        || form_name.trim().chars().count() < 2
        || contact_name.trim().chars().count() < 2
        || contact_detail.trim().chars().count() < 3
        || consent_evidence.trim().chars().count() < 3
        || brief.trim().chars().count() < 3
        || !valid_candidate_id(&created_by)
        || created_by.trim().is_empty()
        || created_at < 0
        || updated_at < created_at
        || !valid_attribution(&attribution)
    {
        return Err(bad());
    }
    let optional_id = |keys: &[&str]| -> Result<Option<String>, EngagementError> {
        match row.get(keys[0]).or_else(|| keys.get(1).and_then(|key| row.get(*key))) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => match value.as_str() {
                Some(text) if valid_candidate_id(text) => Ok(Some(text.to_owned())),
                _ => Err(bad()),
            },
        }
    };
    Ok(CandidateRow {
        id,
        status,
        version,
        form_id,
        form_version,
        form_name,
        branch_id,
        department_id: optional_id(&["department_id", "departmentId"])?,
        contact_name,
        contact_detail,
        consent_evidence,
        attribution,
        brief,
        created_by,
        created_at,
        updated_at,
        crm_lead_id: optional_id(&["crm_lead_id", "crmLeadId"])?,
    })
}

pub fn independent_creator(actor_id: Option<&str>, created_by: &str) -> bool {
    let Some(actor) = actor_id else {
        return false;
    };
    let actor = actor.trim();
    let creator = created_by.trim();
    !actor.is_empty()
        && !creator.is_empty()
        && valid_candidate_id(actor)
        && valid_candidate_id(creator)
        && actor != creator
}

pub fn candidate_review_ready(
    row: &CandidateRow,
    actor_id: Option<&str>,
) -> Result<(), EngagementError> {
    if !independent_creator(actor_id, &row.created_by) {
        return Err(EngagementError::Denied(
            "A different reviewer must hand this candidate to CRM.".to_owned(),
        ));
    }
    Ok(())
}

pub fn candidates_of(body: &str) -> Result<Vec<CandidateRow>, EngagementError> {
    let data = data_of(body)?;
    let rows = data
        .get("candidates")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > CANDIDATE_PAGE_LIMIT {
        return Err(bad());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for row in rows {
        let candidate = candidate_row_of(row)?;
        if !seen.insert(candidate.id.clone()) {
            return Err(bad());
        }
        out.push(candidate);
    }
    Ok(out)
}

pub fn candidate_receipt_of(body: &str) -> Result<CandidateReceipt, EngagementError> {
    let data = data_of(body)?;
    let receipt = CandidateReceipt {
        id: text_of(&data, &["id"]),
        status: text_of(&data, &["status"]),
        version: int_of(&data, &["version"]).unwrap_or(0),
    };
    if !valid_candidate_id(&receipt.id) || receipt.status != "pending" || receipt.version != 1 {
        return Err(bad());
    }
    Ok(receipt)
}

impl<T: Transport + Send + Sync> MarketingLeadCandidatePort for HttpMarketingEngagementPort<T> {
    fn scope_stamp(&self) -> String {
        <Self as MarketingEngagementPort>::scope_stamp(self)
    }

    fn list_candidates<'a>(&'a self) -> Fut<'a, Vec<CandidateRow>> {
        Box::pin(async move {
            let reply = self.get("")?;
            candidates_of(&reply.body)
        })
    }

    fn capture_candidate<'a>(
        &'a self,
        input: &'a CaptureCandidate,
    ) -> Fut<'a, CandidateReceipt> {
        Box::pin(async move {
            let built = build_capture_candidate(
                &input.form_id,
                input.form_version,
                &input.branch_id,
                &input.contact_name,
                &input.contact_detail,
                &input.consent_evidence,
                &input.attribution,
                &input.brief,
            )?;
            let key = self.capture_key(&built);
            if !valid_command_key(&key) {
                return Err(EngagementError::Unavailable(
                    "a secure reference could not be created".into(),
                ));
            }
            let body = serde_json::json!({
                "formId": built.form_id,
                "formVersion": built.form_version,
                "branchId": built.branch_id,
                "contactName": built.contact_name,
                "contactDetail": built.contact_detail,
                "consentEvidence": built.consent_evidence,
                "attribution": built.attribution,
                "brief": built.brief,
            })
            .to_string();
            let reply = self.post("/leads", &body, &key)?;
            candidate_receipt_of(&reply.body)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkCampaignCost {
    pub campaign_id: String,
    pub journal_line_id: String,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignCostReceipt {
    pub id: String,
    pub version: i64,
}

pub trait MarketingCampaignCostPort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn link_campaign_cost<'a>(
        &'a self,
        input: &'a LinkCampaignCost,
    ) -> Fut<'a, CampaignCostReceipt>;
}

pub fn build_link_campaign_cost(
    campaign_id: &str,
    journal_line_id: &str,
    evidence: &str,
) -> Result<LinkCampaignCost, EngagementError> {
    if !valid_candidate_id(campaign_id) || !valid_candidate_id(journal_line_id) {
        return Err(EngagementError::Invalid(
            "campaign and journal line are required".into(),
        ));
    }
    Ok(LinkCampaignCost {
        campaign_id: campaign_id.to_owned(),
        journal_line_id: journal_line_id.to_owned(),
        evidence: trimmed_valid(evidence, 3, 2000).ok_or_else(|| {
            EngagementError::Invalid("evidence needs 3 to 2000 characters".into())
        })?,
    })
}

pub fn campaign_cost_receipt_of(
    body: &str,
    key: &str,
) -> Result<CampaignCostReceipt, EngagementError> {
    let data = data_of(body)?;
    let object = data.as_object().ok_or_else(bad)?;
    let receipt = CampaignCostReceipt {
        id: text_of(&data, &["id"]),
        version: int_of(&data, &["version"]).unwrap_or(0),
    };
    if object.len() != 2 || receipt.id != format!("campaign-cost-{key}") || receipt.version != 1 {
        return Err(bad());
    }
    Ok(receipt)
}

impl<T: Transport> HttpMarketingEngagementPort<T> {
    fn cost_link_key(&self, input: &LinkCampaignCost) -> Result<String, EngagementError> {
        let context = self.context.as_ref().ok_or_else(|| {
            EngagementError::Invalid("company context is required".into())
        })?;
        let company = context.company();
        if company.trim().is_empty() {
            return Err(EngagementError::Invalid(
                "company context is required".into(),
            ));
        }
        let assignment = context.assignment();
        let branch = context.branch().unwrap_or("");
        let department = context.department().unwrap_or("");
        Ok(shared_command_key(
            "marketing-campaign-cost-link",
            &[
                &self.slug,
                company,
                assignment,
                branch,
                department,
                &input.campaign_id,
                &input.journal_line_id,
                &input.evidence,
            ],
        ))
    }
}

impl<T: Transport + Send + Sync> MarketingCampaignCostPort for HttpMarketingEngagementPort<T> {
    fn scope_stamp(&self) -> String {
        <Self as MarketingEngagementPort>::scope_stamp(self)
    }

    fn link_campaign_cost<'a>(
        &'a self,
        input: &'a LinkCampaignCost,
    ) -> Fut<'a, CampaignCostReceipt> {
        Box::pin(async move {
            let built = build_link_campaign_cost(
                &input.campaign_id,
                &input.journal_line_id,
                &input.evidence,
            )?;
            let key = self.cost_link_key(&built)?;
            if !valid_command_key(&key) {
                return Err(EngagementError::Unavailable(
                    "a secure reference could not be created".into(),
                ));
            }
            let body = serde_json::json!({
                "entity": "campaign",
                "action": "link-cost",
                "campaignId": built.campaign_id,
                "journalLineId": built.journal_line_id,
                "evidence": built.evidence,
            })
            .to_string();
            let reply = self.post("", &body, &key)?;
            campaign_cost_receipt_of(&reply.body, &key)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateCampaign {
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignReceipt {
    pub id: String,
    pub version: i64,
    pub code: String,
    pub name: String,
}

pub trait MarketingCampaignCreatePort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn create_campaign<'a>(&'a self, input: &'a CreateCampaign) -> Fut<'a, CampaignReceipt>;
}

pub fn build_create_campaign(
    code: &str,
    name: &str,
) -> Result<CreateCampaign, EngagementError> {
    let code = code.trim();
    if code.chars().count() < 2
        || code.chars().count() > 60
        || !code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return Err(EngagementError::Invalid(
            "campaign code needs 2 to 60 letters, digits, dashes or underscores".into(),
        ));
    }
    let name = trimmed_valid(name, 2, 160).ok_or_else(|| {
        EngagementError::Invalid("campaign name needs 2 to 160 characters".into())
    })?;
    Ok(CreateCampaign {
        code: code.to_owned(),
        name,
    })
}

pub fn campaign_receipt_of(
    body: &str,
    key: &str,
    code: &str,
    name: &str,
) -> Result<CampaignReceipt, EngagementError> {
    let data = data_of(body)?;
    let object = data.as_object().ok_or_else(bad)?;
    let receipt = CampaignReceipt {
        id: text_of(&data, &["id"]),
        version: int_of(&data, &["version"]).unwrap_or(0),
        code: text_of(&data, &["code"]),
        name: text_of(&data, &["name"]),
    };
    let status_clear = matches!(object.get("status"), Some(Value::String(value)) if value.is_empty());
    let lead_clear = matches!(object.get("crmLeadId"), Some(Value::Null));
    if object.len() != 6
        || receipt.id != format!("campaign-{key}")
        || receipt.version != 1
        || receipt.code != code
        || receipt.name != name
        || !status_clear
        || !lead_clear
    {
        return Err(bad());
    }
    Ok(receipt)
}

impl<T: Transport> HttpMarketingEngagementPort<T> {
    fn campaign_create_key(&self, input: &CreateCampaign) -> Result<String, EngagementError> {
        let context = self.context.as_ref().ok_or_else(|| {
            EngagementError::Invalid("company context is required".into())
        })?;
        let company = context.company();
        if company.trim().is_empty() {
            return Err(EngagementError::Invalid(
                "company context is required".into(),
            ));
        }
        let assignment = context.assignment();
        let branch = context.branch().unwrap_or("");
        let department = context.department().unwrap_or("");
        Ok(shared_command_key(
            "marketing-campaign-create",
            &[
                &self.slug,
                company,
                assignment,
                branch,
                department,
                &input.code,
                &input.name,
            ],
        ))
    }
}

impl<T: Transport + Send + Sync> MarketingCampaignCreatePort for HttpMarketingEngagementPort<T> {
    fn scope_stamp(&self) -> String {
        <Self as MarketingEngagementPort>::scope_stamp(self)
    }

    fn create_campaign<'a>(&'a self, input: &'a CreateCampaign) -> Fut<'a, CampaignReceipt> {
        Box::pin(async move {
            let built = build_create_campaign(&input.code, &input.name)?;
            let key = self.campaign_create_key(&built)?;
            if !valid_command_key(&key) {
                return Err(EngagementError::Unavailable(
                    "a secure reference could not be created".into(),
                ));
            }
            let body = serde_json::json!({
                "entity": "campaign",
                "action": "create",
                "code": built.code,
                "name": built.name,
            })
            .to_string();
            let reply = self.post("/campaigns", &body, &key)?;
            campaign_receipt_of(&reply.body, &key, &built.code, &built.name)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffCandidate {
    pub expected_version: i64,
    pub reason: String,
    pub due_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub crm_lead_id: String,
}

pub trait MarketingCandidateHandoffPort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn handoff_candidate<'a>(
        &'a self,
        candidate_id: &'a str,
        input: &'a HandoffCandidate,
    ) -> Fut<'a, HandoffReceipt>;
}

fn valid_due_date(value: &str) -> bool {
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

pub fn build_handoff_candidate(
    expected_version: i64,
    reason: &str,
    due_date: Option<&str>,
) -> Result<HandoffCandidate, EngagementError> {
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(EngagementError::Invalid(
            "reload the candidate before CRM handoff".into(),
        ));
    }
    let reason = trimmed_valid(reason, 3, 3000).ok_or_else(|| {
        EngagementError::Invalid("consent review reason needs 3 to 3000 characters".into())
    })?;
    let due_date = match due_date {
        None => None,
        Some(value) if valid_due_date(value) => Some(value.to_owned()),
        Some(_) => {
            return Err(EngagementError::Invalid(
                "use a valid CRM follow-up date".into(),
            ))
        }
    };
    Ok(HandoffCandidate {
        expected_version,
        reason,
        due_date,
    })
}

pub fn handoff_receipt_of(
    body: &str,
    candidate_id: &str,
    expected_version: i64,
    key: &str,
) -> Result<HandoffReceipt, EngagementError> {
    let data = data_of(body)?;
    let object = data.as_object().ok_or_else(bad)?;
    let receipt = HandoffReceipt {
        id: text_of(&data, &["id"]),
        status: text_of(&data, &["status"]),
        version: int_of(&data, &["version"]).unwrap_or(0),
        crm_lead_id: text_of(&data, &["crmLeadId", "crm_lead_id"]),
    };
    let code_clear = matches!(object.get("code"), Some(Value::Null));
    let name_clear = matches!(object.get("name"), Some(Value::Null));
    if object.len() != 6
        || receipt.id != candidate_id
        || receipt.status != "handed_off"
        || receipt.version != expected_version + 1
        || receipt.crm_lead_id != format!("lead-{key}-crm")
        || !code_clear
        || !name_clear
    {
        return Err(bad());
    }
    Ok(receipt)
}

impl<T: Transport> HttpMarketingEngagementPort<T> {
    fn handoff_key(
        &self,
        candidate_id: &str,
        input: &HandoffCandidate,
    ) -> Result<String, EngagementError> {
        let context = self.context.as_ref().ok_or_else(|| {
            EngagementError::Invalid("company context is required".into())
        })?;
        let company = context.company();
        if company.trim().is_empty() {
            return Err(EngagementError::Invalid(
                "company context is required".into(),
            ));
        }
        let assignment = context.assignment();
        let branch = context.branch().unwrap_or("");
        let department = context.department().unwrap_or("");
        let version = input.expected_version.to_string();
        Ok(shared_command_key(
            "marketing-candidate-handoff",
            &[
                &self.slug,
                company,
                assignment,
                branch,
                department,
                candidate_id,
                &version,
                &input.reason,
                input.due_date.as_deref().unwrap_or(""),
            ],
        ))
    }
}

impl<T: Transport + Send + Sync> MarketingCandidateHandoffPort for HttpMarketingEngagementPort<T> {
    fn scope_stamp(&self) -> String {
        <Self as MarketingEngagementPort>::scope_stamp(self)
    }

    fn handoff_candidate<'a>(
        &'a self,
        candidate_id: &'a str,
        input: &'a HandoffCandidate,
    ) -> Fut<'a, HandoffReceipt> {
        Box::pin(async move {
            if !valid_candidate_id(candidate_id) {
                return Err(EngagementError::Invalid(
                    "review the candidate handoff request".into(),
                ));
            }
            let built = build_handoff_candidate(
                input.expected_version,
                &input.reason,
                input.due_date.as_deref(),
            )?;
            let key = self.handoff_key(candidate_id, &built)?;
            if !valid_command_key(&key) {
                return Err(EngagementError::Unavailable(
                    "a secure reference could not be created".into(),
                ));
            }
            let mut body = serde_json::json!({
                "entity": "candidate",
                "id": candidate_id,
                "action": "handoff",
                "expectedVersion": built.expected_version,
                "reason": built.reason,
            });
            if let Some(due_date) = &built.due_date {
                body.as_object_mut()
                    .expect("handoff body object")
                    .insert("dueDate".to_owned(), Value::String(due_date.clone()));
            }
            let reply = self.post("", &body.to_string(), &key)?;
            handoff_receipt_of(&reply.body, candidate_id, built.expected_version, &key)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMELINE_BODY: &str = r##"{"data":{"candidateId":"cand-1","candidateVersion":3,"candidateStatus":"pending","items":[{"id":"e2","candidateId":"cand-1","version":2,"eventType":"call","channel":"phone","evidence":"left voicemail","actorId":"u1","createdAt":20},{"id":"e1","candidateId":"cand-1","version":1,"eventType":"form","channel":"web","evidence":"submitted form","actorId":"u1","createdAt":10}],"nextCursorVersion":1}}"##;

    #[test]
    fn timeline_page_readback_allows_descending_persisted_page() {
        let page = timeline_page_of(TIMELINE_BODY, "cand-1").expect("timeline page");
        assert_eq!(page.candidate_id, "cand-1");
        assert_eq!(page.candidate_version, 3);
        assert_eq!(page.candidate_status, "pending");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].version, 2);
        assert_eq!(page.items[1].version, 1);
        assert_eq!(page.next_cursor_version, Some(1));
    }

    #[test]
    fn timeline_page_readback_blocks_error_and_malformed_bodies() {
        let blocked = [
            r#"{"error":{"code":"REPORT_ACCESS_REQUIRED","message":"denied"}}"#.to_owned(),
            TIMELINE_BODY.replace("\"candidateId\":\"cand-1\"", "\"candidateId\":\"cand-9\""),
            TIMELINE_BODY.replace("\"createdAt\":20", "\"createdAt\":10").replace(
                "\"version\":2",
                "\"version\":1",
            ),
            TIMELINE_BODY.replace("\"candidateVersion\":3", "\"candidateVersion\":0"),
        ];
        for body in blocked.iter() {
            assert!(
                timeline_page_of(body, "cand-1").is_err(),
                "blocked body must not read back: {body}"
            );
        }
    }

    #[test]
    fn record_engagement_build_blocks_stale_version_and_short_evidence() {
        assert!(matches!(
            build_record_engagement(0, "call", "phone", "left voicemail"),
            Err(EngagementError::Invalid(_))
        ));
        assert!(matches!(
            build_record_engagement(3, "call", "phone", "hi"),
            Err(EngagementError::Invalid(_))
        ));
        let built = build_record_engagement(3, "call", "phone", "left voicemail").expect("record");
        assert_eq!(built.expected_version, 3);
        let key = record_engagement_key("cand-1", &built);
        assert!(valid_command_key(&key), "idempotency key must be valid: {key}");
        assert_eq!(key, record_engagement_key("cand-1", &built));
    }

    fn page_body(extra: &str) -> String {
        format!(
            "{{\"data\":{{\"candidateId\":\"cand-1\",\"candidateStatus\":\"pending\",\"candidateVersion\":3,\"items\":[]{extra}}}}}"
        )
    }

    #[test]
    fn absent_roi_is_not_zero() {
        let page = timeline_page_of(&page_body(""), "cand-1").unwrap();
        assert_eq!(page.roi, None);
        let lines = engagement_roi_lines(page.roi.as_ref());
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("absent"));
        assert!(lines[0].contains("Absent is not zero"));
    }

    #[test]
    fn null_roi_is_absent() {
        let page = timeline_page_of(&page_body(",\"roi\":null"), "cand-1").unwrap();
        assert_eq!(page.roi, None);
    }

    #[test]
    fn zero_revenue_and_cost_are_actual_zero_not_absent() {
        let page = timeline_page_of(
            &page_body(",\"roi\":{\"financePostedRevenueMinor\":0,\"linkedCostMinor\":0,\"currency\":\"THB\"}"),
            "cand-1",
        )
        .unwrap();
        let roi = page.roi.as_ref().unwrap();
        assert_eq!(roi.finance_posted_revenue_minor, Some(0));
        assert_eq!(roi.linked_cost_minor, Some(0));
        assert_eq!(roi_basis_points(roi), None);
        let lines = engagement_roi_lines(Some(roi));
        assert!(lines[0].contains("0 minor units THB"));
        assert!(!lines[0].contains("not reported"));
        assert!(lines[1].contains("0 minor units THB"));
        assert!(lines[2].contains("not calculable"));
    }

    #[test]
    fn posted_revenue_and_linked_cost_yield_roi() {
        let page = timeline_page_of(
            &page_body(",\"roi\":{\"financePostedRevenueMinor\":150000,\"linkedCostMinor\":50000,\"currency\":\"THB\"}"),
            "cand-1",
        )
        .unwrap();
        let roi = page.roi.as_ref().unwrap();
        assert_eq!(roi_basis_points(roi), Some(20_000));
        let lines = engagement_roi_lines(Some(roi));
        assert!(lines[0].contains("150000 minor units THB"));
        assert!(lines[1].contains("50000 minor units THB"));
        assert!(lines[2].contains("20000 basis points (200.00%)"));
    }

    #[test]
    fn partial_roi_distinguishes_missing_component() {
        let page = timeline_page_of(
            &page_body(",\"roi\":{\"financePostedRevenueMinor\":150000,\"linkedCostMinor\":null,\"currency\":\"THB\"}"),
            "cand-1",
        )
        .unwrap();
        let roi = page.roi.as_ref().unwrap();
        assert_eq!(roi.finance_posted_revenue_minor, Some(150000));
        assert_eq!(roi.linked_cost_minor, None);
        assert_eq!(roi_basis_points(roi), None);
        let lines = engagement_roi_lines(Some(roi));
        assert!(lines[0].contains("150000 minor units THB"));
        assert!(lines[1].contains("not reported yet (absent, not zero)"));
        assert!(lines[2].contains("not calculable"));
    }

    #[test]
    fn linked_cost_only_roi_matches_rust_shape() {
        let page = timeline_page_of(
            &page_body(",\"roi\":{\"financePostedRevenueMinor\":null,\"linkedCostMinor\":50000,\"currency\":\"THB\"}"),
            "cand-1",
        )
        .unwrap();
        let roi = page.roi.as_ref().unwrap();
        assert_eq!(roi.finance_posted_revenue_minor, None);
        assert_eq!(roi.linked_cost_minor, Some(50000));
        assert_eq!(roi.currency, "THB");
        assert_eq!(roi_basis_points(roi), None);
    }

    fn capture_attribution() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("campaignId".to_owned(), "camp-1".to_owned()),
            ("source".to_owned(), "form".to_owned()),
        ])
    }

    #[test]
    fn capture_build_blocks_invalid_fields_and_keys_stably() {
        let empty = BTreeMap::new();
        assert!(matches!(
            build_capture_candidate("", 1, "br1", "Som Chai", "som@test.example", "consented on call", &empty, "wants a quote"),
            Err(EngagementError::Invalid(_))
        ));
        assert!(matches!(
            build_capture_candidate("form-1", 0, "br1", "Som Chai", "som@test.example", "consented on call", &empty, "wants a quote"),
            Err(EngagementError::Invalid(_))
        ));
        assert!(matches!(
            build_capture_candidate("form-1", 2, "br1", "S", "som@test.example", "consented on call", &empty, "wants a quote"),
            Err(EngagementError::Invalid(_))
        ));
        let mut long = BTreeMap::new();
        long.insert("source".to_owned(), "x".repeat(301));
        assert!(matches!(
            build_capture_candidate("form-1", 2, "br1", "Som Chai", "som@test.example", "consented on call", &long, "wants a quote"),
            Err(EngagementError::Invalid(_))
        ));
        let built = build_capture_candidate(
            "form-1",
            2,
            "br1",
            "Som Chai",
            "som@test.example",
            "consented on call",
            &capture_attribution(),
            "wants a quote",
        )
        .expect("capture");
        let key = capture_candidate_key(&built);
        assert!(valid_command_key(&key), "idempotency key must be valid: {key}");
        assert_eq!(key, capture_candidate_key(&built));
        let edited = build_capture_candidate(
            "form-1",
            2,
            "br1",
            "Som Chai",
            "som@test.example",
            "consented on call",
            &capture_attribution(),
            "wants a different quote",
        )
        .expect("capture");
        assert_ne!(key, capture_candidate_key(&edited));
    }

    const CANDIDATES_BODY: &str = r##"{"data":{"candidates":[{"id":"cand-1","company_id":"co1","branch_id":"br1","department_id":null,"form_id":"form-1","form_version":2,"form_name":"Quote form","contact_name":"Som Chai","contact_detail":"som@test.example","consent_evidence":"consented on call","attribution_json":"{\"campaignId\":\"camp-1\",\"source\":\"form\"}","brief":"wants a quote","status":"pending","crm_lead_id":null,"created_by":"creator-1","version":1,"created_at":10,"updated_at":10}]}}"##;

    #[test]
    fn candidates_of_parses_workspace_rows_and_preserves_attribution() {
        let rows = candidates_of(CANDIDATES_BODY).expect("candidates");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "cand-1");
        assert_eq!(rows[0].status, "pending");
        assert_eq!(rows[0].form_name, "Quote form");
        assert_eq!(rows[0].attribution.get("campaignId").map(String::as_str), Some("camp-1"));
        assert_eq!(rows[0].attribution.get("source").map(String::as_str), Some("form"));
        assert_eq!(rows[0].crm_lead_id, None);
        assert_eq!(rows[0].created_by, "creator-1");
        let camel = CANDIDATES_BODY.replace("\"created_by\":\"creator-1\"", "\"createdBy\":\"creator-1\"");
        assert_eq!(candidates_of(&camel).expect("camel creator")[0].created_by, "creator-1");
    }

    #[test]
    fn candidate_review_fails_closed_for_self_and_unknown_creator() {
        let rows = candidates_of(CANDIDATES_BODY).expect("candidates");
        let row = &rows[0];
        assert!(matches!(
            candidate_review_ready(row, Some("creator-1")),
            Err(EngagementError::Denied(_))
        ));
        assert!(candidate_review_ready(row, Some("reviewer-1")).is_ok());
        assert!(matches!(
            candidate_review_ready(row, Some(" creator-1 ")),
            Err(EngagementError::Denied(_))
        ));
        assert!(candidate_review_ready(row, Some(" reviewer-1 ")).is_ok());
        let mut padded_creator = row.clone();
        padded_creator.created_by = " creator-1 ".to_owned();
        assert!(matches!(
            candidate_review_ready(&padded_creator, Some("creator-1")),
            Err(EngagementError::Denied(_))
        ));
        assert!(!independent_creator(Some("creator-1"), " creator-1 "));
        assert!(independent_creator(Some(" reviewer-1 "), "creator-1"));
        assert!(!independent_creator(None, "creator-1"));
        assert!(!independent_creator(Some("reviewer-1"), "  "));
        for actor in [None, Some(""), Some("  ")] {
            assert!(
                matches!(candidate_review_ready(row, actor), Err(EngagementError::Denied(_))),
                "actor {actor:?}"
            );
        }
        let mut unknown = row.clone();
        unknown.created_by.clear();
        assert!(matches!(
            candidate_review_ready(&unknown, Some("reviewer-1")),
            Err(EngagementError::Denied(_))
        ));
        for body in [
            CANDIDATES_BODY.replace("\"created_by\":\"creator-1\",", ""),
            CANDIDATES_BODY.replace("\"creator-1\"", "\"\""),
            CANDIDATES_BODY.replace("\"creator-1\"", "null"),
            CANDIDATES_BODY.replace("\"creator-1\"", "42"),
        ] {
            assert!(candidates_of(&body).is_err(), "unknown creator body: {body}");
        }
    }

    #[test]
    fn candidates_of_fails_closed_on_malformed_rows() {
        for body in [
            r#"{"data":{"candidates":[{"id":"cand-1"}]}}"#.to_owned(),
            CANDIDATES_BODY.replace("\"status\":\"pending\"", "\"status\":\"unknown\""),
            CANDIDATES_BODY.replace("\"version\":1", "\"version\":0"),
            CANDIDATES_BODY.replace("\"attribution_json\":\"{\\\"campaignId\\\":\\\"camp-1\\\",\\\"source\\\":\\\"form\\\"}\"", "\"attribution_json\":\"not-json\""),
            r#"{"error":{"code":"REPORT_ACCESS_REQUIRED","message":"denied"}}"#.to_owned(),
        ] {
            assert!(candidates_of(&body).is_err(), "blocked body: {body}");
        }
    }

    #[test]
    fn candidate_receipt_requires_pending_version_one() {
        let receipt = candidate_receipt_of(r#"{"data":{"id":"marketing-candidate-k1","status":"pending","version":1}}"#).expect("receipt");
        assert_eq!(receipt.id, "marketing-candidate-k1");
        assert_eq!(receipt.status, "pending");
        assert_eq!(receipt.version, 1);
        assert!(candidate_receipt_of(r#"{"data":{"id":"x","status":"handed_off","version":2}}"#).is_err());
        assert!(candidate_receipt_of(r#"{"data":{"id":"","status":"pending","version":1}}"#).is_err());
    }

    struct HeaderTransport;

    impl Transport for HeaderTransport {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn post(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn patch(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    fn header_values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    #[test]
    fn send_headers_stamp_work_context_and_replace_stale_headers() {
        let context = erpx_client::Context::new(
            "co-1",
            "as-7",
            42,
            3,
            Some("main".to_owned()),
            Some("sales".to_owned()),
        )
        .expect("context");
        let stale = vec![
            ("cookie".to_owned(), "session=1".to_owned()),
            ("x-erpx-context-company".to_owned(), "co-old".to_owned()),
            ("x-erpx-context-assignment".to_owned(), "as-old".to_owned()),
            ("x-erpx-context-revision".to_owned(), "1".to_owned()),
            ("x-erpx-context-assignment-version".to_owned(), "1".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "old-branch".to_owned()),
        ];
        let port = HttpMarketingEngagementPort::new("http://127.0.0.1:3100", "acme", stale.clone(), HeaderTransport)
            .with_context(context);
        let sent = port.send_headers();
        assert_eq!(header_values(&sent, "cookie"), vec!["session=1"]);
        assert_eq!(header_values(&sent, "x-erpx-context-company"), vec!["co-1"]);
        assert_eq!(header_values(&sent, "x-erpx-context-assignment"), vec!["as-7"]);
        assert_eq!(header_values(&sent, "x-erpx-context-revision"), vec!["42"]);
        assert_eq!(
            header_values(&sent, "x-erpx-context-assignment-version"),
            vec!["3"]
        );
        assert_eq!(header_values(&sent, "x-erpx-workspace-branch"), vec!["main"]);
        assert_eq!(header_values(&sent, "x-erpx-workspace-department"), vec!["sales"]);
        let bare = HttpMarketingEngagementPort::new("http://127.0.0.1:3100", "acme", stale, HeaderTransport);
        assert!(header_values(&bare.send_headers(), "x-erpx-context-revision").is_empty());
        assert_ne!(
            MarketingEngagementPort::scope_stamp(&port),
            MarketingEngagementPort::scope_stamp(&bare)
        );
    }

    fn scoped_engagement_port(
        slug: &str,
        company: &str,
        revision: u64,
    ) -> HttpMarketingEngagementPort<HeaderTransport> {
        let context = erpx_client::Context::new(
            company,
            "as-7",
            revision,
            3,
            Some("main".to_owned()),
            Some("sales".to_owned()),
        )
        .expect("context");
        HttpMarketingEngagementPort::new(
            "http://127.0.0.1:3100",
            slug,
            Vec::new(),
            HeaderTransport,
        )
        .with_context(context)
    }

    #[test]
    fn engagement_key_is_stable_for_held_retry_in_same_scope() {
        let port = scoped_engagement_port("acme", "co-1", 42);
        let held = build_record_engagement(3, "call", "phone", "left voicemail").expect("held");
        let first = port.engagement_key("cand-1", &held);
        let resent = build_record_engagement(3, "call", "phone", "left voicemail").expect("resent");
        assert!(valid_command_key(&first), "key must be valid: {first}");
        assert_eq!(first, port.engagement_key("cand-1", &resent));
        let refreshed = scoped_engagement_port("acme", "co-1", 43);
        assert_eq!(first, refreshed.engagement_key("cand-1", &held));
    }

    #[test]
    fn engagement_key_changes_with_scope_and_version() {
        let port = scoped_engagement_port("acme", "co-1", 42);
        let held = build_record_engagement(3, "call", "phone", "left voicemail").expect("held");
        let key = port.engagement_key("cand-1", &held);
        let other_company = scoped_engagement_port("acme", "co-2", 42);
        assert_ne!(key, other_company.engagement_key("cand-1", &held));
        let other_slug = scoped_engagement_port("northstar", "co-1", 42);
        assert_ne!(key, other_slug.engagement_key("cand-1", &held));
        let next = build_record_engagement(4, "call", "phone", "left voicemail").expect("next");
        assert_ne!(key, port.engagement_key("cand-1", &next));
        assert_ne!(key, port.engagement_key("cand-2", &held));
    }

    #[test]
    fn capture_key_is_stable_in_scope_and_changes_with_scope() {
        let empty = BTreeMap::new();
        let built = build_capture_candidate(
            "form-1",
            2,
            "br1",
            "Som Chai",
            "som@test.example",
            "consented on call",
            &empty,
            "wants a quote",
        )
        .expect("capture");
        let port = scoped_engagement_port("acme", "co-1", 42);
        let first = port.capture_key(&built);
        assert!(valid_command_key(&first), "key must be valid: {first}");
        assert_eq!(first, port.capture_key(&built));
        let refreshed = scoped_engagement_port("acme", "co-1", 43);
        assert_eq!(first, refreshed.capture_key(&built));
        let other_company = scoped_engagement_port("acme", "co-2", 42);
        assert_ne!(first, other_company.capture_key(&built));
        let other_slug = scoped_engagement_port("northstar", "co-1", 42);
        assert_ne!(first, other_slug.capture_key(&built));
    }

    #[test]
    fn capture_key_separates_attribution_keys_and_values() {
        let build = |attribution: BTreeMap<String, String>| {
            build_capture_candidate(
                "form-1",
                2,
                "br1",
                "Som Chai",
                "som@test.example",
                "consented on call",
                &attribution,
                "wants a quote",
            )
            .expect("capture")
        };
        let joined_pair = build(BTreeMap::from([(
            "source".to_owned(),
            "form;campaignId=camp-1".to_owned(),
        )]));
        let split_pair = build(BTreeMap::from([
            ("source".to_owned(), "form".to_owned()),
            ("campaignId".to_owned(), "camp-1".to_owned()),
        ]));
        let equals_key = build(BTreeMap::from([("a=b".to_owned(), "c".to_owned())]));
        let equals_value = build(BTreeMap::from([("a".to_owned(), "b=c".to_owned())]));
        let port = scoped_engagement_port("acme", "co-1", 42);
        for (left, right) in [(&joined_pair, &split_pair), (&equals_key, &equals_value)] {
            assert_ne!(capture_candidate_key(left), capture_candidate_key(right));
            assert_ne!(port.capture_key(left), port.capture_key(right));
        }
        assert_eq!(capture_candidate_key(&joined_pair), capture_candidate_key(&build(BTreeMap::from([("source".to_owned(), "form;campaignId=camp-1".to_owned())]))));
    }

    #[test]
    fn negative_or_malformed_roi_fails_closed() {
        for extra in [
            ",\"roi\":{\"financePostedRevenueMinor\":-1}",
            ",\"roi\":{\"linkedCostMinor\":\"50000\"}",
            ",\"roi\":\"reported\"",
            ",\"roi\":{\"financePostedRevenueMinor\":1.5}",
            ",\"roi\":{\"financePostedRevenueMinor\":null,\"linkedCostMinor\":null,\"currency\":\"THB\"}",
            ",\"roi\":{}",
            ",\"roi\":{\"financePostedRevenueMinor\":150000}",
            ",\"roi\":{\"linkedCostMinor\":50000,\"currency\":\"THB\"}",
            ",\"roi\":{\"financePostedRevenueMinor\":null,\"linkedCostMinor\":50000}",
            ",\"roi\":{\"financePostedRevenueMinor\":null,\"linkedCostMinor\":50000,\"currency\":\"\"}",
            ",\"roi\":{\"financePostedRevenueMinor\":null,\"linkedCostMinor\":50000,\"currency\":null}",
            ",\"roi\":{\"financePostedRevenueMinor\":null,\"linkedCostMinor\":50000,\"currency\":\"THB1\"}",
            ",\"roi\":{\"financePostedRevenueMinor\":null,\"linkedCostMinor\":50000,\"currency\":\" THB\"}",
            ",\"roi\":{\"financePostedRevenueMinor\":null,\"linkedCostMinor\":50000,\"currency\":\"THB \"}",
            ",\"roi\":{\"financePostedRevenueMinor\":null,\"linkedCostMinor\":50000,\"currency\":\"ABCDEFGHI\"}",
        ] {
            assert!(
                timeline_page_of(&page_body(extra), "cand-1").is_err(),
                "{extra}"
            );
        }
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

    struct EngagementServer {
        version: std::sync::Mutex<i64>,
        rows: std::sync::Mutex<Vec<Value>>,
        posts: std::sync::Mutex<Vec<(String, Vec<(String, String)>, String)>>,
        gets: std::sync::Mutex<Vec<String>>,
    }

    impl EngagementServer {
        fn seeded() -> Self {
            Self {
                version: std::sync::Mutex::new(1),
                rows: std::sync::Mutex::new(vec![serde_json::json!({
                    "id": "submission-1",
                    "candidate_id": "candidate-1",
                    "version": 1,
                    "event_type": "form_submit",
                    "channel": "web",
                    "evidence": "evidence",
                    "actor_id": "owner",
                    "created_at": 100
                })]),
                posts: std::sync::Mutex::new(Vec::new()),
                gets: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn timeline_body(&self) -> String {
            serde_json::json!({
                "data": {
                    "candidateId": "candidate-1",
                    "candidateStatus": "pending",
                    "candidateVersion": *self.version.lock().expect("version lock"),
                    "items": self.rows.lock().expect("rows lock").clone(),
                    "nextCursorVersion": Value::Null
                }
            })
            .to_string()
        }
    }

    impl Transport for EngagementServer {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.gets.lock().expect("gets lock").push(url.to_owned());
            Ok(TransportResponse {
                status: 200,
                body: self.timeline_body(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.posts
                .lock()
                .expect("posts lock")
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            let command: Value = serde_json::from_str(body).expect("command body");
            let expected = command["expectedVersion"].as_i64().expect("expected version");
            let mut version = self.version.lock().expect("version lock");
            if expected != *version {
                return Ok(TransportResponse {
                    status: 409,
                    body: r#"{"error":{"code":"MARKETING_CANDIDATE_CHANGED","message":"The lead candidate changed. Reload and retry."}}"#
                        .to_owned(),
                });
            }
            *version += 1;
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .expect("idempotency key");
            self.rows.lock().expect("rows lock").insert(
                0,
                serde_json::json!({
                    "id": format!("marketing-engagement-{key}"),
                    "candidate_id": "candidate-1",
                    "version": *version,
                    "event_type": command["eventType"].clone(),
                    "channel": command["channel"].clone(),
                    "evidence": command["reason"].clone(),
                    "actor_id": "owner",
                    "created_at": 1_800_000_000_000_i64
                }),
            );
            Ok(TransportResponse {
                status: 200,
                body: serde_json::json!({
                    "data": {
                        "id": "candidate-1",
                        "status": "pending",
                        "version": *version,
                        "crmLeadId": Value::Null,
                        "code": Value::Null,
                        "name": Value::Null
                    }
                })
                .to_string(),
            })
        }

        fn patch(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    #[test]
    fn engagement_create_history_and_stale_denied_round_trip() {
        let port = HttpMarketingEngagementPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            EngagementServer::seeded(),
        );
        let built = build_record_engagement(1, "email_open", "email", "Reviewed current candidate")
            .expect("record");
        let receipt = run(port.record_engagement("candidate-1", &built)).expect("create");
        assert_eq!(
            receipt,
            EngagementReceipt {
                id: "candidate-1".to_owned(),
                version: 2
            }
        );
        let posts = port.transport.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 1);
        let (url, headers, body) = &posts[0];
        assert_eq!(
            url,
            "http://127.0.0.1:3100/api/v1/holdings/acme/marketing/leads/candidate-1/engagements"
        );
        assert_eq!(
            header_values(headers, "idempotency-key"),
            vec![port.engagement_key("candidate-1", &built).as_str()]
        );
        assert_eq!(
            header_values(headers, "content-type"),
            vec!["application/json"]
        );
        assert_eq!(
            serde_json::from_str::<Value>(body).expect("sent body"),
            serde_json::json!({
                "expectedVersion": 1,
                "eventType": "email_open",
                "channel": "email",
                "reason": "Reviewed current candidate"
            })
        );
        drop(posts);
        let page = run(port.get_timeline("candidate-1", 50, None)).expect("history");
        assert_eq!(
            port.transport.gets.lock().expect("gets lock").clone(),
            vec!["http://127.0.0.1:3100/api/v1/holdings/acme/marketing/leads/candidate-1/engagement-timeline?limit=50".to_owned()]
        );
        assert_eq!(page.candidate_status, "pending");
        assert_eq!(page.candidate_version, 2);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].version, 2);
        assert_eq!(page.items[0].event_type, "email_open");
        assert_eq!(page.items[0].channel, "email");
        assert_eq!(page.items[0].evidence, "Reviewed current candidate");
        assert_eq!(page.items[0].actor_id, "owner");
        assert_eq!(page.items[0].created_at, 1_800_000_000_000);
        assert_eq!(page.items[1].version, 1);
        assert_eq!(page.items[1].event_type, "form_submit");
        let stale = run(port.record_engagement("candidate-1", &built)).expect_err("stale denied");
        assert_eq!(
            stale,
            EngagementError::Conflict("The lead candidate changed. Reload and retry.".to_owned())
        );
        assert_eq!(port.transport.posts.lock().expect("posts lock").len(), 2);
        let after = run(port.get_timeline("candidate-1", 50, None)).expect("history after stale");
        assert_eq!(after.candidate_version, 2);
        assert_eq!(after.items.len(), 2);
        assert_eq!(after.items[0].version, 2);
        assert_eq!(after.items[0].evidence, "Reviewed current candidate");
    }

    #[test]
    fn link_cost_build_blocks_invalid_fields_and_keys_stably() {
        assert!(matches!(
            build_link_campaign_cost("", "journal-1", "Spring spend evidence"),
            Err(EngagementError::Invalid(_))
        ));
        assert!(matches!(
            build_link_campaign_cost("camp-1", "", "Spring spend evidence"),
            Err(EngagementError::Invalid(_))
        ));
        assert!(matches!(
            build_link_campaign_cost("camp-1", "journal-1", " no "),
            Err(EngagementError::Invalid(_))
        ));
        assert!(matches!(
            build_link_campaign_cost("camp-1", "journal-1", &"x".repeat(2001)),
            Err(EngagementError::Invalid(_))
        ));
        let built = build_link_campaign_cost("camp-1", "journal-1", "  Spring spend evidence  ")
            .expect("link build");
        assert_eq!(built.evidence, "Spring spend evidence");
        let port = scoped_engagement_port("acme", "co-1", 42);
        let first = port.cost_link_key(&built).expect("scoped cost link key");
        assert!(valid_command_key(&first), "scoped key must be valid: {first}");
        assert_eq!(first, port.cost_link_key(&built).expect("scoped cost link key"));
        let refreshed = scoped_engagement_port("acme", "co-1", 43);
        assert_eq!(
            first,
            refreshed.cost_link_key(&built).expect("refreshed cost link key")
        );
        let other_company = scoped_engagement_port("acme", "co-2", 42);
        assert_ne!(
            first,
            other_company
                .cost_link_key(&built)
                .expect("other company cost link key")
        );
        let other_slug = scoped_engagement_port("northstar", "co-1", 42);
        assert_ne!(
            first,
            other_slug
                .cost_link_key(&built)
                .expect("other slug cost link key")
        );
        let edited = build_link_campaign_cost("camp-1", "journal-2", "Spring spend evidence")
            .expect("edited link");
        assert_ne!(
            first,
            port.cost_link_key(&edited).expect("edited cost link key")
        );
        let bare = HttpMarketingEngagementPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            HeaderTransport,
        );
        assert!(matches!(
            bare.cost_link_key(&built),
            Err(EngagementError::Invalid(_))
        ));
    }

    #[test]
    fn campaign_cost_receipt_requires_exact_persisted_id_and_version_one() {
        let receipt = campaign_cost_receipt_of(
            r#"{"data":{"id":"campaign-cost-key-1","version":1}}"#,
            "key-1",
        )
        .expect("receipt");
        assert_eq!(receipt.id, "campaign-cost-key-1");
        assert_eq!(receipt.version, 1);
        for body in [
            r#"{"data":{"id":"campaign-cost-other","version":1}}"#.to_owned(),
            r#"{"data":{"id":"campaign-cost-key-1","version":2}}"#.to_owned(),
            r#"{"data":{"id":"campaign-cost-key-1","version":1,"extra":true}}"#.to_owned(),
            r#"{"error":{"code":"MARKETING_CAMPAIGN_NOT_FOUND","message":"missing"}}"#.to_owned(),
        ] {
            assert!(
                campaign_cost_receipt_of(&body, "key-1").is_err(),
                "blocked body must not read back: {body}"
            );
        }
    }

    struct CostLinkServer {
        posts: std::sync::Mutex<Vec<(String, Vec<(String, String)>, String)>>,
    }

    impl Transport for CostLinkServer {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.posts
                .lock()
                .expect("posts lock")
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .expect("idempotency key");
            Ok(TransportResponse {
                status: 200,
                body: serde_json::json!({
                    "data": {
                        "id": format!("campaign-cost-{key}"),
                        "version": 1
                    }
                })
                .to_string(),
            })
        }

        fn patch(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    #[test]
    fn link_campaign_cost_posts_exact_route_body_and_verified_receipt() {
        let context = erpx_client::Context::new(
            "co-1",
            "as-7",
            42,
            3,
            Some("main".to_owned()),
            Some("sales".to_owned()),
        )
        .expect("context");
        let port = HttpMarketingEngagementPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            CostLinkServer {
                posts: std::sync::Mutex::new(Vec::new()),
            },
        )
        .with_context(context);
        let built = build_link_campaign_cost("camp-1", "journal-1", "  Spring spend evidence  ")
            .expect("link build");
        let receipt = run(port.link_campaign_cost(&built)).expect("link cost");
        let key = port.cost_link_key(&built).expect("scoped cost link key");
        assert_eq!(
            receipt,
            CampaignCostReceipt {
                id: format!("campaign-cost-{key}"),
                version: 1
            }
        );
        let posts = port.transport.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 1);
        let (url, headers, body) = &posts[0];
        assert_eq!(
            url,
            "http://127.0.0.1:3100/api/v1/holdings/acme/marketing"
        );
        assert_eq!(
            header_values(headers, "idempotency-key"),
            vec![key.as_str()]
        );
        assert_eq!(
            serde_json::from_str::<Value>(body).expect("sent body"),
            serde_json::json!({
                "entity": "campaign",
                "action": "link-cost",
                "campaignId": "camp-1",
                "journalLineId": "journal-1",
                "evidence": "Spring spend evidence"
            })
        );
        drop(posts);
        let replayed = run(port.link_campaign_cost(&built)).expect("replayed link cost");
        assert_eq!(replayed, receipt);
        let posts = port.transport.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 2);
        assert_eq!(header_values(&posts[1].1, "idempotency-key"), vec![key.as_str()]);
    }

    #[test]
    fn link_campaign_cost_without_company_context_fails_closed_without_posting() {
        let port = HttpMarketingEngagementPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            CostLinkServer {
                posts: std::sync::Mutex::new(Vec::new()),
            },
        );
        let built = build_link_campaign_cost("camp-1", "journal-1", "Spring spend evidence")
            .expect("link build");
        assert!(matches!(
            run(port.link_campaign_cost(&built)),
            Err(EngagementError::Invalid(_))
        ));
        assert!(port.transport.posts.lock().expect("posts lock").is_empty());
    }

    #[test]
    fn campaign_create_build_blocks_invalid_code_and_name_and_keys_stably() {
        for (code, name) in [
            ("", "Spring campaign"),
            ("S", "Spring campaign"),
            ("SPRING 26", "Spring campaign"),
            ("SPRING.26", "Spring campaign"),
            ("éPRING", "Spring campaign"),
            ("SPRING26", "x"),
            ("SPRING26", " n "),
        ] {
            assert!(
                matches!(
                    build_create_campaign(code, name),
                    Err(EngagementError::Invalid(_))
                ),
                "blocked campaign must not build: {code:?} {name:?}"
            );
        }
        assert!(build_create_campaign(&"x".repeat(61), "Spring campaign").is_err());
        assert!(build_create_campaign("SPRING26", &"x".repeat(161)).is_err());
        assert_eq!(
            build_create_campaign("SPRING26", " no ").expect("trimmed two-char name build").name,
            "no"
        );
        let built =
            build_create_campaign("  SPRING26  ", "  Spring campaign  ").expect("campaign build");
        assert_eq!(
            built,
            CreateCampaign {
                code: "SPRING26".to_owned(),
                name: "Spring campaign".to_owned(),
            }
        );
        let port = scoped_engagement_port("acme", "co-1", 42);
        let first = port.campaign_create_key(&built).expect("scoped campaign key");
        assert!(valid_command_key(&first), "scoped key must be valid: {first}");
        assert_eq!(first, port.campaign_create_key(&built).expect("scoped campaign key"));
        let refreshed = scoped_engagement_port("acme", "co-1", 43);
        assert_eq!(
            first,
            refreshed.campaign_create_key(&built).expect("refreshed campaign key")
        );
        let other_company = scoped_engagement_port("acme", "co-2", 42);
        assert_ne!(
            first,
            other_company.campaign_create_key(&built).expect("other company key")
        );
        let bare = HttpMarketingEngagementPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            HeaderTransport,
        );
        assert!(matches!(
            bare.campaign_create_key(&built),
            Err(EngagementError::Invalid(_))
        ));
    }

    #[test]
    fn campaign_receipt_requires_exact_persisted_readback() {
        let body = r#"{"data":{"id":"campaign-key-1","status":"","version":1,"crmLeadId":null,"code":"SPRING26","name":"Spring campaign"}}"#;
        let receipt = campaign_receipt_of(body, "key-1", "SPRING26", "Spring campaign")
            .expect("receipt");
        assert_eq!(
            receipt,
            CampaignReceipt {
                id: "campaign-key-1".to_owned(),
                version: 1,
                code: "SPRING26".to_owned(),
                name: "Spring campaign".to_owned(),
            }
        );
        for blocked in [
            body.replace("campaign-key-1", "campaign-other"),
            body.replace("\"version\":1", "\"version\":2"),
            body.replace("\"code\":\"SPRING26\"", "\"code\":\"OTHER\""),
            body.replace("\"name\":\"Spring campaign\"", "\"name\":\"Other\""),
            body.replace("\"status\":\"\"", "\"status\":\"active\""),
            body.replace("\"crmLeadId\":null", "\"crmLeadId\":\"lead-1\""),
            body.replace("\"name\":\"Spring campaign\"", "\"name\":\"Spring campaign\",\"extra\":true"),
            r#"{"error":{"code":"MARKETING_CAMPAIGN_INPUT_INVALID","message":"invalid"}}"#
                .to_owned(),
        ] {
            assert!(
                campaign_receipt_of(&blocked, "key-1", "SPRING26", "Spring campaign").is_err(),
                "blocked body must not read back: {blocked}"
            );
        }
    }

    struct CampaignCreateServer {
        posts: std::sync::Mutex<Vec<(String, Vec<(String, String)>, String)>>,
    }

    impl Transport for CampaignCreateServer {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.posts
                .lock()
                .expect("posts lock")
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .expect("idempotency key");
            let sent: Value = serde_json::from_str(body).expect("sent body");
            Ok(TransportResponse {
                status: 200,
                body: serde_json::json!({
                    "data": {
                        "id": format!("campaign-{key}"),
                        "status": "",
                        "version": 1,
                        "crmLeadId": Value::Null,
                        "code": sent["code"],
                        "name": sent["name"]
                    }
                })
                .to_string(),
            })
        }

        fn patch(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    #[test]
    fn create_campaign_posts_exact_route_body_and_verified_receipt() {
        let context = erpx_client::Context::new(
            "co-1",
            "as-7",
            42,
            3,
            Some("main".to_owned()),
            Some("sales".to_owned()),
        )
        .expect("context");
        let port = HttpMarketingEngagementPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            CampaignCreateServer {
                posts: std::sync::Mutex::new(Vec::new()),
            },
        )
        .with_context(context);
        let built = build_create_campaign("  SPRING26  ", "  Spring campaign  ")
            .expect("campaign build");
        let receipt = run(port.create_campaign(&built)).expect("create campaign");
        let key = port.campaign_create_key(&built).expect("scoped campaign key");
        assert_eq!(
            receipt,
            CampaignReceipt {
                id: format!("campaign-{key}"),
                version: 1,
                code: "SPRING26".to_owned(),
                name: "Spring campaign".to_owned(),
            }
        );
        let posts = port.transport.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 1);
        let (url, headers, body) = &posts[0];
        assert_eq!(
            url,
            "http://127.0.0.1:3100/api/v1/holdings/acme/marketing/campaigns"
        );
        assert_eq!(header_values(headers, "idempotency-key"), vec![key.as_str()]);
        assert_eq!(
            serde_json::from_str::<Value>(body).expect("sent body"),
            serde_json::json!({
                "entity": "campaign",
                "action": "create",
                "code": "SPRING26",
                "name": "Spring campaign"
            })
        );
        drop(posts);
        let replayed = run(port.create_campaign(&built)).expect("replayed create campaign");
        assert_eq!(replayed, receipt);
        let posts = port.transport.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 2);
        assert_eq!(header_values(&posts[1].1, "idempotency-key"), vec![key.as_str()]);
    }

    #[test]
    fn create_campaign_without_company_context_fails_closed_without_posting() {
        let port = HttpMarketingEngagementPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            CampaignCreateServer {
                posts: std::sync::Mutex::new(Vec::new()),
            },
        );
        let built =
            build_create_campaign("SPRING26", "Spring campaign").expect("campaign build");
        assert!(matches!(
            run(port.create_campaign(&built)),
            Err(EngagementError::Invalid(_))
        ));
        assert!(port.transport.posts.lock().expect("posts lock").is_empty());
    }

    #[test]
    fn handoff_build_blocks_stale_short_and_bad_date_and_keys_stably() {
        for (version, reason, due) in [
            (0, "Consent reviewed", Some("2028-02-29")),
            (1, " no ", Some("2028-02-29")),
            (1, "Consent reviewed", Some("2026-02-29")),
            (1, "Consent reviewed", Some("2026-13-01")),
            (1, "Consent reviewed", Some("2026-3-01")),
            (1, "Consent reviewed", Some("")),
        ] {
            assert!(
                matches!(
                    build_handoff_candidate(version, reason, due),
                    Err(EngagementError::Invalid(_))
                ),
                "blocked handoff build: {version} {due:?}"
            );
        }
        let built = build_handoff_candidate(1, "  Consent reviewed  ", Some("2028-02-29"))
            .expect("handoff build");
        assert_eq!(built.reason, "Consent reviewed");
        assert_eq!(built.due_date.as_deref(), Some("2028-02-29"));
        let port = scoped_engagement_port("acme", "co-1", 42);
        let first = port.handoff_key("cand-1", &built).expect("scoped handoff key");
        assert!(valid_command_key(&first), "scoped key must be valid: {first}");
        assert_eq!(first, port.handoff_key("cand-1", &built).expect("handoff key"));
        let refreshed = scoped_engagement_port("acme", "co-1", 43);
        assert_eq!(first, refreshed.handoff_key("cand-1", &built).expect("refreshed key"));
        let other_company = scoped_engagement_port("acme", "co-2", 42);
        assert_ne!(first, other_company.handoff_key("cand-1", &built).expect("other company key"));
        let other_slug = scoped_engagement_port("northstar", "co-1", 42);
        assert_ne!(first, other_slug.handoff_key("cand-1", &built).expect("other slug key"));
        let no_date = build_handoff_candidate(1, "Consent reviewed", None).expect("no date build");
        assert_ne!(first, port.handoff_key("cand-1", &no_date).expect("no date key"));
        let bare = HttpMarketingEngagementPort::new("http://127.0.0.1:3100", "acme", Vec::new(), HeaderTransport);
        assert!(matches!(bare.handoff_key("cand-1", &built), Err(EngagementError::Invalid(_))));
    }

    #[test]
    fn handoff_receipt_requires_handed_off_readback_with_crm_lead() {
        let receipt = handoff_receipt_of(
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-k1-crm","code":null,"name":null}}"#,
            "cand-1",
            1,
            "k1",
        )
        .expect("receipt");
        assert_eq!(receipt.id, "cand-1");
        assert_eq!(receipt.status, "handed_off");
        assert_eq!(receipt.version, 2);
        assert_eq!(receipt.crm_lead_id, "lead-k1-crm");
        for body in [
            r#"{"data":{"id":"cand-9","status":"handed_off","version":2,"crmLeadId":"lead-k1-crm","code":null,"name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"pending","version":2,"crmLeadId":"lead-k1-crm","code":null,"name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":1,"crmLeadId":"lead-k1-crm","code":null,"name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":null,"code":null,"name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"","code":null,"name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-k1-crm","code":"X","name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-9","code":null,"name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-k2-crm","code":null,"name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-k1","code":null,"name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-k1-crm","name":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-k1-crm","code":null}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-k1-crm","code":null,"name":"X"}}"#.to_owned(),
            r#"{"data":{"id":"cand-1","status":"handed_off","version":2,"crmLeadId":"lead-k1-crm","code":null,"name":null,"extra":1}}"#.to_owned(),
            r#"{"error":{"code":"CONFLICT","message":"changed"}}"#.to_owned(),
        ] {
            assert!(handoff_receipt_of(&body, "cand-1", 1, "k1").is_err(), "blocked body: {body}");
        }
    }

    struct HandoffServer {
        posts: std::sync::Mutex<Vec<(String, Vec<(String, String)>, String)>>,
    }

    impl Transport for HandoffServer {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn post(&self, url: &str, headers: &[(String, String)], body: &str) -> Result<TransportResponse, String> {
            self.posts.lock().expect("posts lock").push((url.to_owned(), headers.to_vec(), body.to_owned()));
            let command: Value = serde_json::from_str(body).expect("command body");
            let candidate_id = command["id"].as_str().expect("candidate id").to_owned();
            let expected = command["expectedVersion"].as_i64().expect("expected version");
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.as_str())
                .expect("idempotency key");
            Ok(TransportResponse {
                status: 200,
                body: serde_json::json!({
                    "data": {
                        "id": candidate_id,
                        "status": "handed_off",
                        "version": expected + 1,
                        "crmLeadId": format!("lead-{key}-crm"),
                        "code": Value::Null,
                        "name": Value::Null
                    }
                })
                .to_string(),
            })
        }

        fn patch(&self, _url: &str, _headers: &[(String, String)], _body: &str) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    fn scoped_handoff_port(transport: HandoffServer) -> HttpMarketingEngagementPort<HandoffServer> {
        let context = erpx_client::Context::new("co-1", "as-7", 42, 3, Some("main".to_owned()), Some("sales".to_owned())).expect("context");
        HttpMarketingEngagementPort::new("http://127.0.0.1:3100", "acme", Vec::new(), transport).with_context(context)
    }

    #[test]
    fn handoff_posts_exact_route_body_and_verified_receipt() {
        let port = scoped_handoff_port(HandoffServer { posts: std::sync::Mutex::new(Vec::new()) });
        let built = build_handoff_candidate(1, "Consent reviewed", Some("2028-02-29")).expect("handoff build");
        let receipt = run(port.handoff_candidate("cand-1", &built)).expect("handoff");
        let key = port.handoff_key("cand-1", &built).expect("scoped handoff key");
        assert_eq!(receipt, HandoffReceipt { id: "cand-1".to_owned(), status: "handed_off".to_owned(), version: 2, crm_lead_id: format!("lead-{key}-crm") });
        let posts = port.transport.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 1);
        let (url, headers, body) = &posts[0];
        assert_eq!(url, "http://127.0.0.1:3100/api/v1/holdings/acme/marketing");
        assert_eq!(header_values(headers, "idempotency-key"), vec![key.as_str()]);
        assert_eq!(header_values(headers, "content-type"), vec!["application/json"]);
        assert_eq!(
            serde_json::from_str::<Value>(body).expect("sent body"),
            serde_json::json!({"entity": "candidate", "id": "cand-1", "action": "handoff", "expectedVersion": 1, "reason": "Consent reviewed", "dueDate": "2028-02-29"})
        );
        drop(posts);
        let replayed = run(port.handoff_candidate("cand-1", &built)).expect("replayed handoff");
        assert_eq!(replayed, receipt);
        let posts = port.transport.posts.lock().expect("posts lock");
        assert_eq!(posts.len(), 2);
        assert_eq!(header_values(&posts[1].1, "idempotency-key"), vec![key.as_str()]);
    }

    #[test]
    fn handoff_without_date_omits_due_date_and_without_context_fails_closed() {
        let port = scoped_handoff_port(HandoffServer { posts: std::sync::Mutex::new(Vec::new()) });
        let built = build_handoff_candidate(3, "Consent reviewed", None).expect("handoff build");
        let receipt = run(port.handoff_candidate("cand-1", &built)).expect("handoff");
        assert_eq!(receipt.version, 4);
        let posts = port.transport.posts.lock().expect("posts lock");
        let body: Value = serde_json::from_str(&posts[0].2).expect("sent body");
        assert!(body.get("dueDate").is_none(), "dueDate must be omitted when absent: {body}");
        drop(posts);
        let bare = HttpMarketingEngagementPort::new("http://127.0.0.1:3100", "acme", Vec::new(), HandoffServer { posts: std::sync::Mutex::new(Vec::new()) });
        assert!(matches!(run(bare.handoff_candidate("cand-1", &built)), Err(EngagementError::Invalid(_))));
        assert!(bare.transport.posts.lock().expect("posts lock").is_empty());
    }

}
