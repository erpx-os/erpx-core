use std::collections::BTreeSet;
use std::fmt;

use erpx_client::wire::{data_envelope, error_fields, escape, text_of, valid_command_key};
use erpx_client::{Context, ContextIdentity, Transport, slug};
use serde_json::{Value, json};

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_TEXT: usize = 1_048_576;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QualityError {
    Invalid(String),
    NotFound(String),
    Denied(String),
    Conflict(String),
    RateLimited(String),
    Unavailable(String),
    Unknown(String),
}

impl QualityError {
    pub fn retryable(&self) -> bool {
        matches!(self, QualityError::Unavailable(_))
    }

    pub fn load_retryable(&self) -> bool {
        matches!(
            self,
            QualityError::Unavailable(_) | QualityError::Conflict(_) | QualityError::RateLimited(_)
        )
    }

    pub fn message(&self) -> &str {
        match self {
            QualityError::Invalid(message)
            | QualityError::NotFound(message)
            | QualityError::Denied(message)
            | QualityError::Conflict(message)
            | QualityError::RateLimited(message)
            | QualityError::Unavailable(message)
            | QualityError::Unknown(message) => message,
        }
    }
}

impl fmt::Display for QualityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for QualityError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub base_url: String,
    pub holding_slug: String,
    pub origin: Option<String>,
}

impl Config {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            holding_slug: holding_slug.into(),
            origin: None,
        }
    }

    pub fn with_origin(mut self, origin: impl Into<String>) -> Self {
        self.origin = Some(origin.into());
        self
    }

    fn base(&self) -> String {
        self.base_url.trim_end_matches('/').to_owned()
    }

    fn checked(&self, for_write: bool) -> Result<(), QualityError> {
        if !valid_slug(&self.holding_slug) {
            return Err(QualityError::Invalid(
                "Use a valid holding link.".into(),
            ));
        }
        let base = self.base();
        if !base.is_empty() && !valid_origin(&base) {
            return Err(QualityError::Invalid(
                "Quality service address is invalid.".into(),
            ));
        }
        if for_write {
            match self.origin.as_deref() {
                Some(origin) if valid_origin(origin) => {}
                _ => {
                    return Err(QualityError::Invalid(
                        "Quality origin is unavailable. Reload the page, then try again.".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn host_header(&self) -> Option<String> {
        if let Some(origin) = self.origin.as_deref()
            && let Some(authority) = authority_of(origin)
        {
            return Some(authority.to_owned());
        }
        authority_of(&self.base()).map(|authority| authority.to_owned())
    }
}

fn scalars(value: &str) -> usize {
    value.chars().count()
}

pub fn valid_slug(value: &str) -> bool {
    slug(value)
}

pub fn valid_id(value: &str) -> bool {
    value != "." && value != ".."
        && !value.is_empty()
        && scalars(value) <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

pub(crate) fn is_loopback_http(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some(bracket) = authority.strip_prefix('[') {
        bracket.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn authority_of(origin: &str) -> Option<&str> {
    let authority = origin.strip_prefix("https://").or_else(|| {
        origin
            .strip_prefix("http://")
            .filter(|_| is_loopback_http(origin))
    })?;
    let authority = authority.split('/').next()?;
    (!authority.is_empty()).then_some(authority)
}

fn valid_origin(origin: &str) -> bool {
    let Some(authority) = authority_of(origin) else {
        return false;
    };
    if origin.contains(['?', '#', '@'])
        || origin
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        || authority.len() > 253
        || authority.starts_with(['-', '.', ':', ']'])
        || (!authority.starts_with('[') && authority.ends_with(['-', '.', ':', ']']))
        || (authority.starts_with('[') && !authority.ends_with(']') && !authority.contains("]:"))
    {
        return false;
    }
    authority.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b':' | b'[' | b']')
    })
}

fn bounded_text(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    if !(min..=max).contains(&scalars(trimmed)) || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed.to_owned())
}

pub fn is_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if value.chars().count() != 10 || bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let year = value[..4].parse::<i32>().unwrap_or(0);
    let month = value[5..7].parse::<u32>().unwrap_or(0);
    let day = value[8..].parse::<u32>().unwrap_or(0);
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    day <= days
}

pub fn is_measured_value(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut at = 0;
    if bytes.first() == Some(&b'-') {
        at = 1;
    }
    let integer_start = at;
    while at < bytes.len() && bytes[at].is_ascii_digit() {
        at += 1;
    }
    if !(1..=12).contains(&(at - integer_start)) {
        return false;
    }
    if at == bytes.len() {
        return true;
    }
    if bytes[at] != b'.' {
        return false;
    }
    at += 1;
    let fraction_start = at;
    while at < bytes.len() && bytes[at].is_ascii_digit() {
        at += 1;
    }
    at == bytes.len() && (1..=6).contains(&(at - fraction_start))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub can_inspect: bool,
    pub can_release: bool,
    pub can_cancel: bool,
    pub can_review_cancellation: bool,
    pub can_disposition: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    pub id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub lot_id: Option<String>,
    pub product_name: String,
    pub product_unit: String,
    pub tracking_mode: String,
    pub warehouse_name: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub expiry_date: Option<String>,
    pub reason: String,
    pub due_date: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub last_inspector: Option<String>,
    pub last_result: Option<String>,
    pub spec_id: Option<String>,
    pub spec_version: Option<i64>,
    pub quantity_scope: String,
    pub held_quantity_milli: Option<i64>,
    pub eligible_count: i64,
    pub decision: Decision,
    pub next_action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stock {
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub version: i64,
    pub product_name: String,
    pub tracking_mode: String,
    pub warehouse_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lot {
    pub id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub balance_version: i64,
    pub product_name: String,
    pub warehouse_name: String,
    pub tracking_mode: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub expiry_date: Option<String>,
    pub quality_held: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    pub id: String,
    pub sku: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Specification {
    pub id: String,
    pub product_id: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub sku: String,
    pub product_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metric {
    pub id: String,
    pub spec_id: Option<String>,
    pub code: String,
    pub label: String,
    pub unit: String,
    pub minimum: Option<String>,
    pub maximum: Option<String>,
    pub ordinal: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub holds: Vec<Hold>,
    pub stock: Vec<Stock>,
    pub lots: Vec<Lot>,
    pub products: Vec<Product>,
    pub specifications: Vec<Specification>,
    pub spec_metrics: Vec<Metric>,
    pub can_hold: bool,
    pub can_manage_specs: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inspection {
    pub id: String,
    pub hold_id: String,
    pub reviewed_version: i64,
    pub result: String,
    pub evidence: String,
    pub inspected_by: String,
    pub created_at: i64,
    pub spec_id: Option<String>,
    pub spec_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Measurement {
    pub id: String,
    pub inspection_id: String,
    pub metric_id: String,
    pub code: String,
    pub label: String,
    pub unit: String,
    pub minimum: Option<String>,
    pub maximum: Option<String>,
    pub measured_value: String,
    pub passed: bool,
    pub ordinal: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub hold: Hold,
    pub inspections: Vec<Inspection>,
    pub measurements: Vec<Measurement>,
    pub spec_metrics: Vec<Metric>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectionReceipt {
    pub id: String,
    pub status: String,
    pub result: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelReceipt {
    pub id: String,
    pub hold_id: String,
    pub cancellation_id: String,
    pub status: String,
    pub version: i64,
}

pub fn cancel_target(action: &str) -> Option<&'static str> {
    match action {
        "request" => Some("cancel_pending"),
        "approve" => Some("cancelled"),
        "reject" => Some("held"),
        _ => None,
    }
}

fn measured_number(value: &str) -> Option<f64> {
    if value.is_empty() || value.chars().count() > 32 {
        return None;
    }
    let number = value.parse::<f64>().ok()?;
    number.is_finite().then_some(number)
}

pub fn measurement_passed(metric: &Metric, value: &str) -> bool {
    let Some(measured) = measured_number(value) else {
        return false;
    };
    metric
        .minimum
        .as_deref()
        .is_none_or(|bound| measured_number(bound).is_some_and(|minimum| measured >= minimum))
        && metric
            .maximum
            .as_deref()
            .is_none_or(|bound| measured_number(bound).is_some_and(|maximum| measured <= maximum))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasurementInput {
    pub metric_id: String,
    pub value: String,
}

pub fn derived_result(metrics: &[Metric], measurements: &[MeasurementInput]) -> Option<&'static str> {
    if metrics.is_empty() {
        return None;
    }
    let mut seen = BTreeSet::new();
    for measurement in measurements {
        if !seen.insert(measurement.metric_id.as_str()) {
            return None;
        }
    }
    if seen.len() != metrics.len() {
        return None;
    }
    let mut passed = true;
    for metric in metrics {
        let Some(measurement) = measurements
            .iter()
            .find(|measurement| measurement.metric_id == metric.id)
        else {
            return None;
        };
        if !measurement_passed(metric, &measurement.value) {
            passed = false;
        }
    }
    Some(if passed { "pass" } else { "fail" })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Version,
    Evidence,
    Result,
    Measurements,
    Reason,
    Action,
    CancelReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectionInput {
    pub expected_version: i64,
    pub evidence: String,
    pub result: Option<String>,
    pub measurements: Vec<MeasurementInput>,
}

impl InspectionInput {
    fn check(&self) -> Result<(), (Field, QualityError)> {
        let invalid = |field: Field, message: &str| (field, QualityError::Invalid(message.to_owned()));
        if !(1..=MAX_SAFE).contains(&self.expected_version) {
            return Err(invalid(
                Field::Version,
                "Refresh the quality hold before inspecting.",
            ));
        }
        if bounded_text(&self.evidence, 3, 2000).is_none() {
            return Err(invalid(
                Field::Evidence,
                "Describe the inspection evidence between 3 and 2000 characters.",
            ));
        }
        match &self.result {
            None => {}
            Some(value) if value == "pass" || value == "fail" => {}
            Some(_) => {
                return Err(invalid(
                    Field::Result,
                    "Choose pass or fail for a hold without a structured specification.",
                ));
            }
        }
        if self.measurements.len() > 100 {
            return Err(invalid(
                Field::Measurements,
                "Record at most one hundred measurements.",
            ));
        }
        let mut seen = BTreeSet::new();
        for measurement in &self.measurements {
            if measurement.metric_id.is_empty()
                || scalars(&measurement.metric_id) > 200
                || !is_measured_value(&measurement.value)
                || !seen.insert(measurement.metric_id.clone())
            {
                return Err(invalid(
                    Field::Measurements,
                    "Record one valid value for every measurement in the held specification.",
                ));
            }
        }
        Ok(())
    }

    pub fn invalid_field(&self) -> Option<Field> {
        self.check().err().map(|(field, _)| field)
    }

    pub fn normalized(&self) -> Result<Self, QualityError> {
        self.check().map_err(|(_, error)| error)?;
        Ok(Self {
            expected_version: self.expected_version,
            evidence: bounded_text(&self.evidence, 3, 2000).unwrap_or_default(),
            result: self.result.clone(),
            measurements: self.measurements.clone(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInput {
    pub expected_version: i64,
    pub reason: String,
}

impl ReleaseInput {
    fn check(&self) -> Result<(), (Field, QualityError)> {
        if !(1..=MAX_SAFE).contains(&self.expected_version) {
            return Err((
                Field::Version,
                QualityError::Invalid("Refresh the quality hold before releasing.".into()),
            ));
        }
        if bounded_text(&self.reason, 3, 2000).is_none() {
            return Err((
                Field::Reason,
                QualityError::Invalid(
                    "Enter a release reason between 3 and 2000 characters.".into(),
                ),
            ));
        }
        Ok(())
    }

    pub fn invalid_field(&self) -> Option<Field> {
        self.check().err().map(|(field, _)| field)
    }

    pub fn normalized(&self) -> Result<Self, QualityError> {
        self.check().map_err(|(_, error)| error)?;
        Ok(Self {
            expected_version: self.expected_version,
            reason: bounded_text(&self.reason, 3, 2000).unwrap_or_default(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

impl CancelInput {
    fn check(&self) -> Result<(), (Field, QualityError)> {
        if !(1..=MAX_SAFE).contains(&self.expected_version) {
            return Err((
                Field::Version,
                QualityError::Invalid(
                    "Refresh the quality hold before cancelling.".into(),
                ),
            ));
        }
        if cancel_target(&self.action).is_none() {
            return Err((
                Field::Action,
                QualityError::Invalid("Choose a cancellation action.".into()),
            ));
        }
        if bounded_text(&self.reason, 3, 2000).is_none() {
            return Err((
                Field::CancelReason,
                QualityError::Invalid(
                    "Enter a cancellation reason between 3 and 2000 characters.".into(),
                ),
            ));
        }
        Ok(())
    }

    pub fn invalid_field(&self) -> Option<Field> {
        self.check().err().map(|(field, _)| field)
    }

    pub fn normalized(&self) -> Result<Self, QualityError> {
        self.check().map_err(|(_, error)| error)?;
        Ok(Self {
            expected_version: self.expected_version,
            action: self.action.clone(),
            reason: bounded_text(&self.reason, 3, 2000).unwrap_or_default(),
        })
    }
}

pub trait QualityPort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn workspace(&self, config: &Config) -> Result<Workspace, QualityError>;
    fn detail(&self, config: &Config, hold_id: &str) -> Result<Detail, QualityError>;
    fn inspect(
        &self,
        config: &Config,
        hold_id: &str,
        input: &InspectionInput,
        key: &str,
    ) -> Result<InspectionReceipt, QualityError>;
    fn release(
        &self,
        config: &Config,
        hold_id: &str,
        input: &ReleaseInput,
        key: &str,
    ) -> Result<ReleaseReceipt, QualityError>;
    fn cancel(
        &self,
        config: &Config,
        hold_id: &str,
        input: &CancelInput,
        key: &str,
    ) -> Result<CancelReceipt, QualityError>;
}

const STALE_HEADERS: [&str; 15] = [
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-branch-id",
    "x-erpx-context-department-id",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-context-permissions",
    "x-erpx-context-actor",
    "x-erpx-requested-company",
    "x-erpx-context-holding",
    "x-erpx-context-session",
    "x-erpx-context-expires-at",
];

pub struct HttpQualityPort<T: Transport> {
    transport: T,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
}

impl<T: Transport> HttpQualityPort<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            headers: Vec::new(),
            context: None,
            context_user: None,
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.headers = headers;
        self
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        self.context_user = (!user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch)))
            .then_some(user_id);
        self
    }

    fn url(&self, config: &Config, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/quality{}",
            config.base(),
            escape(&config.holding_slug),
            suffix
        )
    }

    fn company_id(&self) -> Option<&str> {
        self.context.as_ref().map(|context| context.company())
    }

    fn effective_headers(&self) -> Vec<(String, String)> {
        let reserved = [
            "accept",
            "cache-control",
            "host",
            "origin",
            "content-type",
            "idempotency-key",
        ];
        let mut out = erpx_client::legal_wire::scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            !reserved
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
                && !STALE_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
        });
        out
    }

    fn send_headers(
        &self,
        config: &Config,
        for_write: bool,
        key: Option<&str>,
    ) -> Vec<(String, String)> {
        let mut out = self.effective_headers();
        out.push(("accept".to_owned(), "application/json".to_owned()));
        out.push(("cache-control".to_owned(), "no-cache".to_owned()));
        if let Some(host) = config.host_header() {
            out.push(("host".to_owned(), host));
        }
        if for_write {
            if let Some(origin) = &config.origin {
                out.push(("origin".to_owned(), origin.clone()));
            }
            out.push(("content-type".to_owned(), "application/json".to_owned()));
            if let Some(key) = key {
                out.push(("idempotency-key".to_owned(), key.to_owned()));
            }
        }
        out
    }

    fn detail_body(&self, config: &Config, hold_id: &str) -> Result<String, QualityError> {
        config.checked(false)?;
        if !valid_id(hold_id) {
            return Err(QualityError::Invalid(
                "Use a current quality hold.".into(),
            ));
        }
        let reply = self
            .transport
            .get(
                &self.url(config, &format!("/{hold_id}")),
                &self.send_headers(config, false, None),
            )
            .map_err(|_| unavailable("Quality service is unavailable."))?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        Ok(reply.body)
    }

    fn detail_at(&self, config: &Config, hold_id: &str) -> Result<Detail, QualityError> {
        let body = self.detail_body(config, hold_id)?;
        let detail = parse_detail(&body, self.company_id())?;
        if detail.hold.id != hold_id {
            return Err(bad());
        }
        Ok(detail)
    }

    fn detail_at_with_cancellations(
        &self,
        config: &Config,
        hold_id: &str,
    ) -> Result<(Detail, Vec<CancellationRow>), QualityError> {
        let body = self.detail_body(config, hold_id)?;
        let detail = parse_detail(&body, self.company_id())?;
        if detail.hold.id != hold_id {
            return Err(bad());
        }
        let data = data_of(&body)?;
        let cancellations: Vec<CancellationRow> = rows(&data, "cancellations")?
            .iter()
            .map(parse_cancellation_row)
            .collect::<Result<Vec<_>, _>>()?;
        let mut ids = BTreeSet::new();
        if cancellations
            .iter()
            .any(|row| row.hold_id != detail.hold.id || !ids.insert(row.id.as_str()))
        {
            return Err(bad());
        }
        Ok((detail, cancellations))
    }

    fn inspect_readback(
        &self,
        config: &Config,
        hold_id: &str,
        input: &InspectionInput,
        key: &str,
    ) -> Result<InspectionReceipt, QualityError> {
        let detail = match self.detail_at(config, hold_id) {
            Ok(detail) => detail,
            Err(_) => return Err(unknown()),
        };
        let inspection_id = format!("inspection-{key}");
        let Some(inspection) = detail
            .inspections
            .iter()
            .find(|row| row.id == inspection_id)
        else {
            if detail.hold.version == input.expected_version {
                return Err(unavailable("Quality service is unavailable."));
            }
            return Err(unknown());
        };
        let want_status = match inspection.result.as_str() {
            "pass" => "awaiting_release",
            "fail" => "held",
            _ => return Err(unknown()),
        };
        if input.expected_version.checked_add(1) != Some(detail.hold.version)
            || inspection.hold_id != hold_id
            || inspection.reviewed_version != input.expected_version
            || inspection.evidence != input.evidence
            || detail.hold.status != want_status
            || detail.hold.last_result.as_deref() != Some(inspection.result.as_str())
        {
            return Err(unknown());
        }
        match &input.result {
            Some(want) if want != &inspection.result => return Err(unknown()),
            Some(_) => {}
            None => {
                let measurements: Vec<MeasurementInput> = detail
                    .measurements
                    .iter()
                    .filter(|row| row.inspection_id == inspection_id)
                    .map(|row| MeasurementInput {
                        metric_id: row.metric_id.clone(),
                        value: row.measured_value.clone(),
                    })
                    .collect();
                if !derived_result(&detail.spec_metrics, &measurements)
                    .is_some_and(|want| want == inspection.result)
                {
                    return Err(unknown());
                }
            }
        }
        Ok(InspectionReceipt {
            id: detail.hold.id,
            status: detail.hold.status,
            result: inspection.result.clone(),
            version: detail.hold.version,
        })
    }

    fn release_readback(
        &self,
        config: &Config,
        hold_id: &str,
        input: &ReleaseInput,
    ) -> Result<ReleaseReceipt, QualityError> {
        let detail = match self.detail_at(config, hold_id) {
            Ok(detail) => detail,
            Err(_) => return Err(unknown()),
        };
        if input.expected_version.checked_add(1) == Some(detail.hold.version)
            && detail.hold.status == "released"
        {
            return Ok(ReleaseReceipt {
                id: detail.hold.id,
                status: detail.hold.status,
                version: detail.hold.version,
            });
        }
        if detail.hold.version == input.expected_version && detail.hold.status != "released" {
            return Err(unavailable("Quality service is unavailable."));
        }
        Err(unknown())
    }

    fn cancel_readback(
        &self,
        config: &Config,
        hold_id: &str,
        input: &CancelInput,
        key: &str,
    ) -> Result<CancelReceipt, QualityError> {
        let (detail, cancellations) = match self.detail_at_with_cancellations(config, hold_id) {
            Ok(found) => found,
            Err(_) => return Err(unknown()),
        };
        let target = cancel_target(&input.action).ok_or_else(unknown)?;
        if detail.hold.version == input.expected_version {
            return Err(unavailable("Quality service is unavailable."));
        }
        let landed = input.expected_version.checked_add(1);
        if landed != Some(detail.hold.version)
            || detail.hold.status != target
            || detail.hold.last_result.is_some()
        {
            return Err(unknown());
        }
        let Some(row) = cancellations.iter().find(|row| {
            row.id.strip_prefix("quality-cancel-") == Some(key)
                && row.hold_id == hold_id
                && Some(row.version) == landed
                && row.action == input.action
                && row.reason == input.reason
        }) else {
            return Err(unknown());
        };
        Ok(CancelReceipt {
            id: detail.hold.id.clone(),
            hold_id: detail.hold.id,
            cancellation_id: row.id.clone(),
            status: detail.hold.status,
            version: detail.hold.version,
        })
    }
}

fn unavailable(message: &str) -> QualityError {
    QualityError::Unavailable(message.to_owned())
}

fn map_status(status: u16, body: &str) -> QualityError {
    let (_, message) = error_fields(body);
    let text = message.unwrap_or_else(|| format!("http {status}"));
    match status {
        404 => QualityError::NotFound(text),
        401 | 403 => QualityError::Denied(text),
        409 => QualityError::Conflict(text),
        429 => QualityError::RateLimited(text),
        400 | 413 | 415 | 422 => QualityError::Invalid(text),
        _ => unavailable(&text),
    }
}

fn data_of(body: &str) -> Result<Value, QualityError> {
    data_envelope(body).map_err(|_| unavailable("invalid quality response"))
}

fn bad() -> QualityError {
    unavailable("invalid quality response")
}

fn unknown() -> QualityError {
    QualityError::Unknown(
        "The quality change may have been recorded. Reload the hold before trying again.".into(),
    )
}

fn req_text(row: &Value, key: &str, max: usize) -> Result<String, QualityError> {
    let text = text_of(row, key).ok_or_else(bad)?;
    if scalars(text) > MAX_TEXT || scalars(text) > max {
        return Err(bad());
    }
    Ok(text.to_owned())
}

fn opt_text(row: &Value, key: &str, max: usize) -> Result<Option<String>, QualityError> {
    match row.get(key) {
        Some(Value::Null) | None => Ok(None),
        Some(Value::String(text)) if scalars(text) <= max => Ok(Some(text.clone())),
        _ => Err(bad()),
    }
}

fn req_id(row: &Value, key: &str) -> Result<String, QualityError> {
    let text = req_text(row, key, 200)?;
    if !valid_id(&text) {
        return Err(bad());
    }
    Ok(text)
}

fn opt_id(row: &Value, key: &str) -> Result<Option<String>, QualityError> {
    match opt_text(row, key, 200)? {
        None => Ok(None),
        Some(text) if valid_id(&text) => Ok(Some(text)),
        Some(_) => Err(bad()),
    }
}

fn req_num(row: &Value, key: &str, min: i64) -> Result<i64, QualityError> {
    let value = row
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(bad)?;
    if !(min..=MAX_SAFE).contains(&value) {
        return Err(bad());
    }
    Ok(value)
}

fn opt_num(row: &Value, key: &str, min: i64) -> Result<Option<i64>, QualityError> {
    match row.get(key) {
        Some(Value::Null) | None => Ok(None),
        Some(value) => {
            let number = value.as_i64().ok_or_else(bad)?;
            if !(min..=MAX_SAFE).contains(&number) {
                return Err(bad());
            }
            Ok(Some(number))
        }
    }
}

fn req_bool(row: &Value, key: &str) -> Result<bool, QualityError> {
    row.get(key).and_then(Value::as_bool).ok_or_else(bad)
}

fn rows<'a>(data: &'a Value, key: &str) -> Result<&'a Vec<Value>, QualityError> {
    data.get(key).and_then(Value::as_array).ok_or_else(bad)
}

fn hold_status(value: &str) -> bool {
    matches!(
        value,
        "held"
            | "awaiting_release"
            | "released"
            | "cancel_pending"
            | "cancelled"
            | "disposition_pending"
            | "disposed"
    )
}

fn parse_decision(row: &Value) -> Result<Decision, QualityError> {
    let decision = row.get("decision").ok_or_else(bad)?;
    Ok(Decision {
        can_inspect: req_bool(decision, "canInspect")?,
        can_release: req_bool(decision, "canRelease")?,
        can_cancel: req_bool(decision, "canCancel")?,
        can_review_cancellation: req_bool(decision, "canReviewCancellation")?,
        can_disposition: req_bool(decision, "canDisposition")?,
    })
}

fn parse_hold(row: &Value, company: Option<&str>) -> Result<Hold, QualityError> {
    let company_id = req_id(row, "companyId")?;
    if company.is_some_and(|wanted| wanted != company_id) {
        return Err(bad());
    }
    let status = req_text(row, "status", 40)?;
    if !hold_status(&status) {
        return Err(bad());
    }
    let last_result = opt_text(row, "lastResult", 10)?;
    if last_result
        .as_deref()
        .is_some_and(|value| value != "pass" && value != "fail")
    {
        return Err(bad());
    }
    let due_date = req_text(row, "dueDate", 10)?;
    if !is_iso_date(&due_date) {
        return Err(bad());
    }
    Ok(Hold {
        id: req_id(row, "id")?,
        warehouse_id: req_id(row, "warehouseId")?,
        product_id: req_id(row, "productId")?,
        lot_id: opt_id(row, "lotId")?,
        product_name: req_text(row, "productName", 2000)?,
        product_unit: req_text(row, "productUnit", 40)?,
        tracking_mode: req_text(row, "trackingMode", 40)?,
        warehouse_name: req_text(row, "warehouseName", 2000)?,
        lot_code: opt_text(row, "lotCode", 200)?,
        serial_number: opt_text(row, "serialNumber", 200)?,
        expiry_date: opt_text(row, "expiryDate", 10)?,
        reason: req_text(row, "reason", 2000)?,
        due_date,
        status,
        version: req_num(row, "version", 1)?,
        created_by: req_id(row, "createdBy")?,
        last_inspector: opt_id(row, "lastInspector")?,
        last_result,
        spec_id: opt_id(row, "specId")?,
        spec_version: opt_num(row, "specVersion", 1)?,
        quantity_scope: req_text(row, "quantityScope", 40)?,
        held_quantity_milli: opt_num(row, "heldQuantityMilli", 0)?,
        eligible_count: req_num(row, "eligibleCount", 0)?,
        decision: parse_decision(row)?,
        next_action: req_text(row, "nextAction", 200)?,
    })
}

fn parse_metric(row: &Value) -> Result<Metric, QualityError> {
    Ok(Metric {
        id: req_id(row, "id")?,
        spec_id: opt_id(row, "specId")?,
        code: req_text(row, "code", 40)?,
        label: req_text(row, "label", 120)?,
        unit: req_text(row, "unit", 40)?,
        minimum: opt_text(row, "minimum", 32)?,
        maximum: opt_text(row, "maximum", 32)?,
        ordinal: req_num(row, "ordinal", 0)?,
    })
}

fn parse_stock(row: &Value) -> Result<Stock, QualityError> {
    Ok(Stock {
        warehouse_id: req_id(row, "warehouseId")?,
        product_id: req_id(row, "productId")?,
        quantity_milli: req_num(row, "quantityMilli", 0)?,
        version: req_num(row, "version", 1)?,
        product_name: req_text(row, "productName", 2000)?,
        tracking_mode: req_text(row, "trackingMode", 40)?,
        warehouse_name: req_text(row, "warehouseName", 2000)?,
    })
}

fn parse_lot(row: &Value) -> Result<Lot, QualityError> {
    Ok(Lot {
        id: req_id(row, "id")?,
        warehouse_id: req_id(row, "warehouseId")?,
        product_id: req_id(row, "productId")?,
        quantity_milli: req_num(row, "quantityMilli", 0)?,
        balance_version: req_num(row, "balanceVersion", 1)?,
        product_name: req_text(row, "productName", 2000)?,
        warehouse_name: req_text(row, "warehouseName", 2000)?,
        tracking_mode: req_text(row, "trackingMode", 40)?,
        lot_code: opt_text(row, "lotCode", 200)?,
        serial_number: opt_text(row, "serialNumber", 200)?,
        expiry_date: opt_text(row, "expiryDate", 10)?,
        quality_held: req_bool(row, "qualityHeld")?,
    })
}

fn parse_product(row: &Value) -> Result<Product, QualityError> {
    Ok(Product {
        id: req_id(row, "id")?,
        sku: req_text(row, "sku", 200)?,
        name: req_text(row, "name", 2000)?,
    })
}

fn parse_specification(row: &Value) -> Result<Specification, QualityError> {
    let status = req_text(row, "status", 20)?;
    if !matches!(status.as_str(), "draft" | "active" | "superseded" | "cancelled") {
        return Err(bad());
    }
    Ok(Specification {
        id: req_id(row, "id")?,
        product_id: req_id(row, "productId")?,
        name: req_text(row, "name", 160)?,
        status,
        version: req_num(row, "version", 1)?,
        sku: req_text(row, "sku", 200)?,
        product_name: req_text(row, "productName", 2000)?,
    })
}

fn parse_inspection(row: &Value) -> Result<Inspection, QualityError> {
    let result = req_text(row, "result", 10)?;
    if result != "pass" && result != "fail" {
        return Err(bad());
    }
    Ok(Inspection {
        id: req_id(row, "id")?,
        hold_id: req_id(row, "holdId")?,
        reviewed_version: req_num(row, "reviewedVersion", 1)?,
        result,
        evidence: req_text(row, "evidence", 2000)?,
        inspected_by: req_id(row, "inspectedBy")?,
        created_at: req_num(row, "createdAt", 0)?,
        spec_id: opt_id(row, "specId")?,
        spec_version: opt_num(row, "specVersion", 1)?,
    })
}

fn parse_measurement(row: &Value) -> Result<Measurement, QualityError> {
    Ok(Measurement {
        id: req_id(row, "id")?,
        inspection_id: req_id(row, "inspectionId")?,
        metric_id: req_id(row, "metricId")?,
        code: req_text(row, "code", 40)?,
        label: req_text(row, "label", 120)?,
        unit: req_text(row, "unit", 40)?,
        minimum: opt_text(row, "minimum", 32)?,
        maximum: opt_text(row, "maximum", 32)?,
        measured_value: req_text(row, "measuredValue", 32)?,
        passed: req_bool(row, "passed")?,
        ordinal: req_num(row, "ordinal", 0)?,
    })
}

fn parse_workspace(body: &str, company: Option<&str>) -> Result<Workspace, QualityError> {
    let data = data_of(body)?;
    Ok(Workspace {
        holds: rows(&data, "holds")?
            .iter()
            .map(|row| parse_hold(row, company))
            .collect::<Result<Vec<_>, _>>()?,
        stock: rows(&data, "stock")?
            .iter()
            .map(parse_stock)
            .collect::<Result<Vec<_>, _>>()?,
        lots: rows(&data, "lots")?
            .iter()
            .map(parse_lot)
            .collect::<Result<Vec<_>, _>>()?,
        products: rows(&data, "products")?
            .iter()
            .map(parse_product)
            .collect::<Result<Vec<_>, _>>()?,
        specifications: rows(&data, "specifications")?
            .iter()
            .map(parse_specification)
            .collect::<Result<Vec<_>, _>>()?,
        spec_metrics: rows(&data, "specMetrics")?
            .iter()
            .map(parse_metric)
            .collect::<Result<Vec<_>, _>>()?,
        can_hold: req_bool(&data, "canHold")?,
        can_manage_specs: req_bool(&data, "canManageSpecs")?,
    })
}

struct CancellationRow {
    id: String,
    hold_id: String,
    version: i64,
    action: String,
    reason: String,
}

fn parse_cancellation_row(row: &Value) -> Result<CancellationRow, QualityError> {
    Ok(CancellationRow {
        id: req_id(row, "id")?,
        hold_id: req_id(row, "holdId")?,
        version: req_num(row, "version", 1)?,
        action: req_text(row, "action", 20)?,
        reason: req_text(row, "reason", 2000)?,
    })
}

fn parse_detail(body: &str, company: Option<&str>) -> Result<Detail, QualityError> {
    let data = data_of(body)?;
    let hold_row = data.get("hold").ok_or_else(bad)?;
    let hold = parse_hold(hold_row, company)?;
    let inspections: Vec<Inspection> = rows(&data, "inspections")?
        .iter()
        .map(parse_inspection)
        .collect::<Result<Vec<_>, _>>()?;
    let mut inspection_ids = BTreeSet::new();
    if inspections.iter().any(|row| {
        row.hold_id != hold.id || !inspection_ids.insert(row.id.as_str())
    }) {
        return Err(bad());
    }
    let spec_metrics: Vec<Metric> = rows(&data, "specMetrics")?
        .iter()
        .map(parse_metric)
        .collect::<Result<Vec<_>, _>>()?;
    let spec_ok = match hold.spec_id.as_deref() {
        Some(spec_id) => spec_metrics
            .iter()
            .all(|metric| metric.spec_id.as_deref() == Some(spec_id)),
        None => spec_metrics.is_empty(),
    };
    let mut metric_ids = BTreeSet::new();
    if !spec_ok
        || spec_metrics
            .iter()
            .any(|metric| !metric_ids.insert(metric.id.as_str()))
    {
        return Err(bad());
    }
    let measurements: Vec<Measurement> = rows(&data, "measurements")?
        .iter()
        .map(parse_measurement)
        .collect::<Result<Vec<_>, _>>()?;
    let mut measurement_ids = BTreeSet::new();
    if measurements.iter().any(|row| {
        !inspection_ids.contains(row.inspection_id.as_str())
            || !metric_ids.contains(row.metric_id.as_str())
            || !measurement_ids.insert(row.id.as_str())
    }) {
        return Err(bad());
    }
    Ok(Detail {
        hold,
        inspections,
        measurements,
        spec_metrics,
    })
}

fn parse_inspection_receipt(
    body: &str,
    hold_id: &str,
    expected_version: i64,
    want_result: Option<&str>,
) -> Result<InspectionReceipt, QualityError> {
    let data = data_of(body)?;
    let id = req_id(&data, "id")?;
    let status = req_text(&data, "status", 40)?;
    let result = req_text(&data, "result", 10)?;
    let version = req_num(&data, "version", 1)?;
    let want_status = match result.as_str() {
        "pass" => "awaiting_release",
        "fail" => "held",
        _ => return Err(bad()),
    };
    if id != hold_id
        || status != want_status
        || want_result.is_some_and(|want| want != result)
        || expected_version.checked_add(1) != Some(version)
    {
        return Err(bad());
    }
    Ok(InspectionReceipt {
        id,
        status,
        result,
        version,
    })
}

fn parse_release_receipt(
    body: &str,
    hold_id: &str,
    expected_version: i64,
) -> Result<ReleaseReceipt, QualityError> {
    let data = data_of(body)?;
    let id = req_id(&data, "id")?;
    let status = req_text(&data, "status", 40)?;
    let version = req_num(&data, "version", 1)?;
    if id != hold_id
        || status != "released"
        || expected_version.checked_add(1) != Some(version)
    {
        return Err(bad());
    }
    Ok(ReleaseReceipt {
        id,
        status,
        version,
    })
}

fn parse_cancel_receipt(
    body: &str,
    hold_id: &str,
    expected_version: i64,
    action: &str,
) -> Result<CancelReceipt, QualityError> {
    let data = data_of(body)?;
    let id = req_id(&data, "id")?;
    let receipt_hold = req_id(&data, "holdId")?;
    let cancellation_id = req_id(&data, "cancellationId")?;
    let status = req_text(&data, "status", 40)?;
    let version = req_num(&data, "version", 1)?;
    if id != hold_id
        || receipt_hold != hold_id
        || cancel_target(action) != Some(status.as_str())
        || expected_version.checked_add(1) != Some(version)
    {
        return Err(bad());
    }
    Ok(CancelReceipt {
        id,
        hold_id: receipt_hold,
        cancellation_id,
        status,
        version,
    })
}

impl<T: Transport + Send + Sync> QualityPort for HttpQualityPort<T> {
    fn scope_stamp(&self) -> String {
        ContextIdentity::stamp_with_selector(
            &ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref()),
            &self.effective_headers(),
        )
    }

    fn workspace(&self, config: &Config) -> Result<Workspace, QualityError> {
        config.checked(false)?;
        let reply = self
            .transport
            .get(&self.url(config, ""), &self.send_headers(config, false, None))
            .map_err(|_| unavailable("Quality service is unavailable."))?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        parse_workspace(&reply.body, self.company_id())
    }

    fn detail(&self, config: &Config, hold_id: &str) -> Result<Detail, QualityError> {
        self.detail_at(config, hold_id)
    }

    fn inspect(
        &self,
        config: &Config,
        hold_id: &str,
        input: &InspectionInput,
        key: &str,
    ) -> Result<InspectionReceipt, QualityError> {
        config.checked(true)?;
        if !valid_id(hold_id) {
            return Err(QualityError::Invalid(
                "Use a current quality hold.".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(QualityError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        let input = input.normalized()?;
        let mut body = json!({
            "expectedVersion": input.expected_version,
            "evidence": input.evidence,
            "measurements": input
                .measurements
                .iter()
                .map(|measurement| json!({
                    "metricId": measurement.metric_id,
                    "value": measurement.value,
                }))
                .collect::<Vec<_>>(),
        });
        if let Some(result) = &input.result {
            body["result"] = json!(result);
        }
        let reply = self
            .transport
            .post(
                &self.url(config, &format!("/{hold_id}/inspect")),
                &self.send_headers(config, true, Some(key)),
                &body.to_string(),
            )
            .map_err(|_| unavailable("Quality service is unavailable."))?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        match parse_inspection_receipt(
            &reply.body,
            hold_id,
            input.expected_version,
            input.result.as_deref(),
        ) {
            Ok(receipt) => Ok(receipt),
            Err(_) => self.inspect_readback(config, hold_id, &input, key),
        }
    }

    fn release(
        &self,
        config: &Config,
        hold_id: &str,
        input: &ReleaseInput,
        key: &str,
    ) -> Result<ReleaseReceipt, QualityError> {
        config.checked(true)?;
        if !valid_id(hold_id) {
            return Err(QualityError::Invalid(
                "Use a current quality hold.".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(QualityError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        let input = input.normalized()?;
        let body = json!({
            "expectedVersion": input.expected_version,
            "reason": input.reason,
        });
        let reply = self
            .transport
            .post(
                &self.url(config, &format!("/{hold_id}/release")),
                &self.send_headers(config, true, Some(key)),
                &body.to_string(),
            )
            .map_err(|_| unavailable("Quality service is unavailable."))?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        match parse_release_receipt(&reply.body, hold_id, input.expected_version) {
            Ok(receipt) => Ok(receipt),
            Err(_) => self.release_readback(config, hold_id, &input),
        }
    }

    fn cancel(
        &self,
        config: &Config,
        hold_id: &str,
        input: &CancelInput,
        key: &str,
    ) -> Result<CancelReceipt, QualityError> {
        config.checked(true)?;
        if !valid_id(hold_id) {
            return Err(QualityError::Invalid(
                "Use a current quality hold.".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(QualityError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        let input = input.normalized()?;
        let body = json!({
            "expectedVersion": input.expected_version,
            "action": input.action,
            "reason": input.reason,
        });
        let reply = self
            .transport
            .post(
                &self.url(config, &format!("/{hold_id}/cancel")),
                &self.send_headers(config, true, Some(key)),
                &body.to_string(),
            )
            .map_err(|_| unavailable("Quality service is unavailable."))?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        match parse_cancel_receipt(
            &reply.body,
            hold_id,
            input.expected_version,
            &input.action,
        ) {
            Ok(receipt) => Ok(receipt),
            Err(_) => self.cancel_readback(config, hold_id, &input, key),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use erpx_client::{Transport, TransportResponse};
    use serde_json::{Value, json};

    use super::{
        CancelInput, Config, Field, HttpQualityPort, InspectionInput, MeasurementInput,
        QualityError, QualityPort, ReleaseInput, cancel_target, derived_result, is_iso_date,
        is_measured_value, measurement_passed, valid_origin,
    };

    #[derive(Clone, Debug)]
    struct Call {
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: String,
    }

    struct RecInner {
        calls: Mutex<Vec<Call>>,
        replies: Mutex<VecDeque<Result<(u16, String), String>>>,
    }

    #[derive(Clone)]
    struct Rec {
        inner: Arc<RecInner>,
    }

    impl Rec {
        fn new(replies: Vec<Result<(u16, String), String>>) -> Self {
            Self {
                inner: Arc::new(RecInner {
                    calls: Mutex::new(Vec::new()),
                    replies: Mutex::new(replies.into_iter().collect()),
                }),
            }
        }

        fn calls(&self) -> Vec<Call> {
            self.inner.calls.lock().unwrap().clone()
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.inner.calls.lock().unwrap().push(Call {
                method: method.to_owned(),
                url: url.to_owned(),
                headers: headers.to_vec(),
                body: body.to_owned(),
            });
            self.inner
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .map(|reply| reply.map(|(status, body)| TransportResponse { status, body }))
                .unwrap_or_else(|| Err("no scripted reply".to_owned()))
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.next("GET", url, headers, "")
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("POST", url, headers, body)
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("PATCH", url, headers, body)
        }
    }

    fn config() -> Config {
        Config::new("https://acme.example.test", "acme")
            .with_origin("https://acme.example.test")
    }

    fn header<'a>(call: &'a Call, name: &str) -> Option<&'a str> {
        call.headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn hold_json(can_inspect: bool, can_release: bool) -> Value {
        json!({
            "id": "hold-1",
            "companyId": "co-1",
            "branchId": "br-1",
            "warehouseId": "wh-1",
            "productId": "prod-1",
            "lotId": "lot-1",
            "reason": "Supplier damage reported",
            "dueDate": "2026-12-20",
            "status": "held",
            "createdBy": "user-1",
            "lastInspector": null,
            "lastResult": null,
            "releasedBy": null,
            "releaseReason": null,
            "releasedAt": null,
            "version": 3,
            "createdAt": 100,
            "updatedAt": 100,
            "specId": "spec-1",
            "specVersion": 2,
            "quantityScope": "lot",
            "heldQuantityMilli": 12500,
            "sourceType": null,
            "sourceId": null,
            "cancelRequestedBy": null,
            "cancelReason": null,
            "cancelledBy": null,
            "cancelledAt": null,
            "dispositionKind": null,
            "dispositionReason": null,
            "dispositionRequestedBy": null,
            "dispositionCountId": null,
            "dispositionQuantityMilli": null,
            "disposedBy": null,
            "disposedAt": null,
            "inspectionCount": 0,
            "productName": "Widget",
            "productUnit": "pcs",
            "trackingMode": "lot",
            "warehouseName": "Main warehouse",
            "lotCode": "LOT-9",
            "serialNumber": null,
            "expiryDate": "2027-01-31",
            "eligibleCount": 2,
            "decision": {
                "canInspect": can_inspect,
                "canRelease": can_release,
                "canCancel": true,
                "canReviewCancellation": false,
                "canDisposition": false
            },
            "nextAction": "Record an independent inspection"
        })
    }

    fn metric_json() -> Value {
        json!({
            "id": "metric-1",
            "specId": "spec-1",
            "code": "temp",
            "label": "Temperature",
            "unit": "C",
            "minimum": "2.5",
            "maximum": "8",
            "ordinal": 1
        })
    }

    fn workspace_body() -> String {
        json!({"data": {
            "holds": [hold_json(true, false)],
            "stock": [{
                "warehouseId": "wh-1", "productId": "prod-1", "quantityMilli": 50000,
                "version": 7, "productName": "Widget", "trackingMode": "lot",
                "warehouseName": "Main warehouse"
            }],
            "lots": [{
                "id": "lot-1", "warehouseId": "wh-1", "productId": "prod-1",
                "quantityMilli": 12500, "balanceVersion": 4, "productName": "Widget",
                "warehouseName": "Main warehouse", "trackingMode": "lot",
                "lotCode": "LOT-9", "serialNumber": null, "expiryDate": "2027-01-31",
                "qualityHeld": true
            }],
            "products": [{"id": "prod-1", "sku": "WDG-1", "name": "Widget"}],
            "specifications": [{
                "id": "spec-1", "productId": "prod-1", "name": "Cold chain check",
                "status": "active", "version": 2, "sku": "WDG-1", "productName": "Widget"
            }],
            "specMetrics": [metric_json()],
            "canHold": true,
            "canManageSpecs": false
        }})
        .to_string()
    }

    fn detail_body() -> String {
        json!({"data": {
            "hold": hold_json(true, false),
            "inspections": [{
                "id": "insp-0", "holdId": "hold-1", "reviewedVersion": 2,
                "result": "fail", "evidence": "Previous check failed",
                "inspectedBy": "user-2", "createdAt": 90, "specId": "spec-1",
                "specVersion": 2
            }],
            "measurements": [{
                "id": "meas-0", "inspectionId": "insp-0", "metricId": "metric-1",
                "code": "temp", "label": "Temperature", "unit": "C",
                "minimum": "2.5", "maximum": "8", "measuredValue": "9.5",
                "passed": false, "ordinal": 1
            }],
            "specMetrics": [metric_json()],
            "cancellations": [],
            "dispositions": [],
            "alerts": []
        }})
        .to_string()
    }

    fn err_body(code: &str, message: &str) -> String {
        json!({"error": {"code": code, "message": message}}).to_string()
    }

    fn inspection_input() -> InspectionInput {
        InspectionInput {
            expected_version: 3,
            evidence: "  Temperature recorded at intake  ".into(),
            result: None,
            measurements: vec![MeasurementInput {
                metric_id: "metric-1".into(),
                value: "5.0".into(),
            }],
        }
    }

    #[test]
    fn workspace_parses_holds_stock_and_decisions() {
        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let port = HttpQualityPort::new(rec.clone());
        let workspace = port.workspace(&config()).unwrap();
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "GET");
        assert_eq!(
            calls[0].url,
            "https://acme.example.test/api/v1/holdings/acme/quality"
        );
        assert_eq!(header(&calls[0], "host"), Some("acme.example.test"));
        assert_eq!(workspace.holds.len(), 1);
        let hold = &workspace.holds[0];
        assert_eq!(hold.id, "hold-1");
        assert_eq!(hold.product_name, "Widget");
        assert_eq!(hold.version, 3);
        assert_eq!(hold.held_quantity_milli, Some(12500));
        assert!(hold.decision.can_inspect);
        assert!(!hold.decision.can_release);
        assert!(hold.decision.can_cancel);
        assert_eq!(workspace.stock.len(), 1);
        assert_eq!(workspace.stock[0].quantity_milli, 50000);
        assert_eq!(workspace.lots.len(), 1);
        assert!(workspace.lots[0].quality_held);
        assert_eq!(workspace.products[0].sku, "WDG-1");
        assert_eq!(workspace.specifications[0].status, "active");
        assert_eq!(workspace.spec_metrics[0].minimum.as_deref(), Some("2.5"));
        assert!(workspace.can_hold);
        assert!(!workspace.can_manage_specs);
    }

    #[test]
    fn http_loopback_base_reaches_transport_and_remote_http_rejected() {
        assert!(valid_origin("http://127.0.0.1:3100"));
        assert!(valid_origin("http://[::1]:3100"));
        assert!(!valid_origin("http://acme.example.test"));
        assert!(!valid_origin("http://127.0.0.1.evil.test:3100"));
        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let port = HttpQualityPort::new(rec.clone());
        let loopback = Config::new("http://127.0.0.1:3100", "acme");
        port.workspace(&loopback).unwrap();
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].url,
            "http://127.0.0.1:3100/api/v1/holdings/acme/quality"
        );
        assert_eq!(header(&calls[0], "host"), Some("127.0.0.1:3100"));
        let denied_rec = Rec::new(vec![]);
        let denied = HttpQualityPort::new(denied_rec.clone());
        let remote = Config::new("http://acme.example.test", "acme");
        assert!(matches!(
            denied.workspace(&remote),
            Err(QualityError::Invalid(_))
        ));
        assert!(denied_rec.calls().is_empty());
    }

    #[test]
    fn workspace_denied_and_unavailable_mapping() {
        let denied_rec = Rec::new(vec![Ok((
            403,
            err_body("QUALITY_ACCESS_CHANGED", "Choose a current authorized Quality assignment."),
        ))]);
        let denied = HttpQualityPort::new(denied_rec)
            .workspace(&config())
            .unwrap_err();
        assert!(matches!(denied, QualityError::Denied(_)), "{denied:?}");
        assert!(!denied.retryable());
        assert!(!denied.load_retryable());

        let down_rec = Rec::new(vec![Ok((
            503,
            err_body("UNAVAILABLE", "Quality service is unavailable."),
        ))]);
        let down = HttpQualityPort::new(down_rec)
            .workspace(&config())
            .unwrap_err();
        assert!(matches!(down, QualityError::Unavailable(_)), "{down:?}");
        assert!(down.load_retryable());

        let conflict_rec = Rec::new(vec![Ok((
            409,
            err_body("CONFLICT", "The Quality hold changed."),
        ))]);
        let conflict = HttpQualityPort::new(conflict_rec)
            .workspace(&config())
            .unwrap_err();
        assert!(matches!(conflict, QualityError::Conflict(_)), "{conflict:?}");
        assert!(conflict.load_retryable());
        assert!(!conflict.retryable());
    }

    #[test]
    fn detail_parses_inspections_measurements_and_metrics() {
        let rec = Rec::new(vec![Ok((200, detail_body()))]);
        let port = HttpQualityPort::new(rec.clone());
        let detail = port.detail(&config(), "hold-1").unwrap();
        let calls = rec.calls();
        assert_eq!(
            calls[0].url,
            "https://acme.example.test/api/v1/holdings/acme/quality/hold-1"
        );
        assert_eq!(detail.hold.id, "hold-1");
        assert_eq!(detail.inspections.len(), 1);
        assert_eq!(detail.inspections[0].result, "fail");
        assert_eq!(detail.inspections[0].reviewed_version, 2);
        assert_eq!(detail.measurements.len(), 1);
        assert_eq!(detail.measurements[0].measured_value, "9.5");
        assert!(!detail.measurements[0].passed);
        assert_eq!(detail.spec_metrics.len(), 1);
        assert_eq!(detail.spec_metrics[0].code, "temp");
    }

    #[test]
    fn detail_rejects_mismatched_hold_id() {
        let mut body: Value = serde_json::from_str(&detail_body()).unwrap();
        body["data"]["hold"]["id"] = json!("hold-2");
        let rec = Rec::new(vec![Ok((200, body.to_string()))]);
        let error = HttpQualityPort::new(rec)
            .detail(&config(), "hold-1")
            .unwrap_err();
        assert!(matches!(error, QualityError::Unavailable(_)), "{error:?}");
    }

    #[test]
    fn detail_rejects_records_bound_to_another_hold_or_spec() {
        let mut alien_inspection: Value = serde_json::from_str(&detail_body()).unwrap();
        alien_inspection["data"]["inspections"][0]["holdId"] = json!("hold-2");
        let mut alien_metric: Value = serde_json::from_str(&detail_body()).unwrap();
        alien_metric["data"]["specMetrics"][0]["specId"] = json!("spec-2");
        let mut orphan_metric: Value = serde_json::from_str(&detail_body()).unwrap();
        orphan_metric["data"]["hold"]["specId"] = Value::Null;
        orphan_metric["data"]["hold"]["specVersion"] = Value::Null;
        let mut alien_measurement: Value = serde_json::from_str(&detail_body()).unwrap();
        alien_measurement["data"]["measurements"][0]["inspectionId"] = json!("insp-9");
        let mut alien_measurement_metric: Value =
            serde_json::from_str(&detail_body()).unwrap();
        alien_measurement_metric["data"]["measurements"][0]["metricId"] = json!("metric-9");
        for body in [
            alien_inspection,
            alien_metric,
            orphan_metric,
            alien_measurement,
            alien_measurement_metric,
        ] {
            let rec = Rec::new(vec![Ok((200, body.to_string()))]);
            let error = HttpQualityPort::new(rec)
                .detail(&config(), "hold-1")
                .unwrap_err();
            assert!(matches!(error, QualityError::Unavailable(_)), "{error:?}");
        }
    }

    #[test]
    fn hold_from_other_company_is_rejected_after_switch() {
        fn context(company: &str) -> erpx_client::Context {
            erpx_client::Context::new(company, "asg-1", 7, 3, Some("bkk".to_owned()), None)
                .expect("context")
        }
        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let error = HttpQualityPort::new(rec.clone())
            .with_context(context("co-2"))
            .workspace(&config())
            .unwrap_err();
        assert!(matches!(error, QualityError::Unavailable(_)), "{error:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co-2"));
        let rec = Rec::new(vec![Ok((200, detail_body()))]);
        let error = HttpQualityPort::new(rec)
            .with_context(context("co-2"))
            .detail(&config(), "hold-1")
            .unwrap_err();
        assert!(matches!(error, QualityError::Unavailable(_)), "{error:?}");
        let rec = Rec::new(vec![Ok((200, detail_body()))]);
        let detail = HttpQualityPort::new(rec)
            .with_context(context("co-1"))
            .detail(&config(), "hold-1")
            .expect("detail");
        assert_eq!(detail.hold.id, "hold-1");
        let mut body: Value = serde_json::from_str(&workspace_body()).unwrap();
        body["data"]["holds"][0].as_object_mut().unwrap().remove("companyId");
        let rec = Rec::new(vec![Ok((200, body.to_string()))]);
        let error = HttpQualityPort::new(rec)
            .workspace(&config())
            .unwrap_err();
        assert!(matches!(error, QualityError::Unavailable(_)), "{error:?}");
    }

    #[test]
    fn inspect_posts_measurements_without_result_and_with_key() {
        let rec = Rec::new(vec![Ok((
            200,
            json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 4}})
                .to_string(),
        ))]);
        let port = HttpQualityPort::new(rec.clone());
        let receipt = port
            .inspect(&config(), "hold-1", &inspection_input(), "quality-inspect-key-1")
            .unwrap();
        assert_eq!(receipt.id, "hold-1");
        assert_eq!(receipt.status, "awaiting_release");
        assert_eq!(receipt.result, "pass");
        assert_eq!(receipt.version, 4);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(
            calls[0].url,
            "https://acme.example.test/api/v1/holdings/acme/quality/hold-1/inspect"
        );
        assert_eq!(
            header(&calls[0], "idempotency-key"),
            Some("quality-inspect-key-1")
        );
        assert_eq!(header(&calls[0], "origin"), Some("https://acme.example.test"));
        assert_eq!(header(&calls[0], "content-type"), Some("application/json"));
        let sent: Value = serde_json::from_str(&calls[0].body).unwrap();
        assert_eq!(sent["expectedVersion"], 3);
        assert_eq!(sent["evidence"], "Temperature recorded at intake");
        assert!(sent.get("result").is_none(), "{sent}");
        assert_eq!(sent["measurements"][0]["metricId"], "metric-1");
        assert_eq!(sent["measurements"][0]["value"], "5.0");
    }

    #[test]
    fn inspect_posts_explicit_result_for_unspec_hold() {
        let rec = Rec::new(vec![Ok((
            200,
            json!({"data": {"id": "hold-1", "status": "held", "result": "fail", "version": 4}})
                .to_string(),
        ))]);
        let port = HttpQualityPort::new(rec.clone());
        let input = InspectionInput {
            expected_version: 3,
            evidence: "Visual inspection evidence".into(),
            result: Some("fail".into()),
            measurements: vec![],
        };
        let receipt = port
            .inspect(&config(), "hold-1", &input, "quality-inspect-key-2")
            .unwrap();
        assert_eq!(receipt.result, "fail");
        let sent: Value = serde_json::from_str(&rec.calls()[0].body).unwrap();
        assert_eq!(sent["result"], "fail");
        assert_eq!(sent["measurements"], json!([]));
    }

    #[test]
    fn inspect_validation_blocks_before_transport() {
        let cases: Vec<(InspectionInput, Field)> = vec![
            (
                InspectionInput {
                    evidence: "no".into(),
                    ..inspection_input()
                },
                Field::Evidence,
            ),
            (
                InspectionInput {
                    expected_version: 0,
                    ..inspection_input()
                },
                Field::Version,
            ),
            (
                InspectionInput {
                    result: Some("maybe".into()),
                    ..inspection_input()
                },
                Field::Result,
            ),
            (
                InspectionInput {
                    measurements: vec![MeasurementInput {
                        metric_id: "metric-1".into(),
                        value: "1e3".into(),
                    }],
                    ..inspection_input()
                },
                Field::Measurements,
            ),
            (
                InspectionInput {
                    measurements: vec![
                        MeasurementInput {
                            metric_id: "metric-1".into(),
                            value: "5".into(),
                        },
                        MeasurementInput {
                            metric_id: "metric-1".into(),
                            value: "6".into(),
                        },
                    ],
                    ..inspection_input()
                },
                Field::Measurements,
            ),
        ];
        for (input, field) in cases {
            assert_eq!(input.invalid_field(), Some(field));
            let rec = Rec::new(vec![]);
            let error = HttpQualityPort::new(rec.clone())
                .inspect(&config(), "hold-1", &input, "quality-inspect-key-1")
                .unwrap_err();
            assert!(matches!(error, QualityError::Invalid(_)), "{error:?}");
            assert_eq!(rec.calls().len(), 0);
        }
    }

    #[test]
    fn release_posts_reason_and_parses_receipt() {
        let rec = Rec::new(vec![Ok((
            200,
            json!({"data": {"id": "hold-1", "status": "released", "version": 5}}).to_string(),
        ))]);
        let port = HttpQualityPort::new(rec.clone());
        let input = ReleaseInput {
            expected_version: 4,
            reason: "  Passed inspection, release approved  ".into(),
        };
        let receipt = port
            .release(&config(), "hold-1", &input, "quality-release-key-1")
            .unwrap();
        assert_eq!(receipt.status, "released");
        assert_eq!(receipt.version, 5);
        let calls = rec.calls();
        assert_eq!(
            calls[0].url,
            "https://acme.example.test/api/v1/holdings/acme/quality/hold-1/release"
        );
        assert_eq!(
            header(&calls[0], "idempotency-key"),
            Some("quality-release-key-1")
        );
        let sent: Value = serde_json::from_str(&calls[0].body).unwrap();
        assert_eq!(sent["expectedVersion"], 4);
        assert_eq!(sent["reason"], "Passed inspection, release approved");
    }

    #[test]
    fn release_validation_and_bad_key_block_transport() {
        let short_rec = Rec::new(vec![]);
        let short = ReleaseInput {
            expected_version: 4,
            reason: "no".into(),
        };
        assert_eq!(short.invalid_field(), Some(Field::Reason));
        let error = HttpQualityPort::new(short_rec.clone())
            .release(&config(), "hold-1", &short, "quality-release-key-1")
            .unwrap_err();
        assert!(matches!(error, QualityError::Invalid(_)), "{error:?}");
        assert_eq!(short_rec.calls().len(), 0);

        let key_rec = Rec::new(vec![]);
        let valid = ReleaseInput {
            expected_version: 4,
            reason: "Passed inspection, release approved".into(),
        };
        let error = HttpQualityPort::new(key_rec.clone())
            .release(&config(), "hold-1", &valid, "bad key")
            .unwrap_err();
        assert!(matches!(error, QualityError::Invalid(_)), "{error:?}");
        assert_eq!(key_rec.calls().len(), 0);
    }

    #[test]
    fn cancel_posts_action_and_reason_and_parses_receipt() {
        for (action, status) in [
            ("request", "cancel_pending"),
            ("approve", "cancelled"),
            ("reject", "held"),
        ] {
            assert_eq!(cancel_target(action), Some(status));
            let rec = Rec::new(vec![Ok((
                200,
                json!({"data": {"id": "hold-1", "holdId": "hold-1", "cancellationId": "quality-cancel-key-1", "status": status, "version": 5}})
                    .to_string(),
            ))]);
            let port = HttpQualityPort::new(rec.clone());
            let input = CancelInput {
                expected_version: 4,
                action: action.into(),
                reason: "  Hold created in error  ".into(),
            };
            let receipt = port
                .cancel(&config(), "hold-1", &input, "quality-cancel-key-1")
                .unwrap();
            assert_eq!(receipt.hold_id, "hold-1");
            assert_eq!(receipt.cancellation_id, "quality-cancel-key-1");
            assert_eq!(receipt.status, status);
            assert_eq!(receipt.version, 5);
            let calls = rec.calls();
            assert_eq!(
                calls[0].url,
                "https://acme.example.test/api/v1/holdings/acme/quality/hold-1/cancel"
            );
            assert_eq!(
                header(&calls[0], "idempotency-key"),
                Some("quality-cancel-key-1")
            );
            let sent: Value = serde_json::from_str(&calls[0].body).unwrap();
            assert_eq!(sent["expectedVersion"], 4);
            assert_eq!(sent["action"], action);
            assert_eq!(sent["reason"], "Hold created in error");
        }
        assert_eq!(cancel_target("bogus"), None);
    }

    #[test]
    fn cancel_validation_and_bad_key_block_transport() {
        let short_rec = Rec::new(vec![]);
        let short = CancelInput {
            expected_version: 4,
            action: "request".into(),
            reason: "no".into(),
        };
        assert_eq!(short.invalid_field(), Some(Field::CancelReason));
        let error = HttpQualityPort::new(short_rec.clone())
            .cancel(&config(), "hold-1", &short, "quality-cancel-key-1")
            .unwrap_err();
        assert!(matches!(error, QualityError::Invalid(_)), "{error:?}");
        assert_eq!(short_rec.calls().len(), 0);

        let action_rec = Rec::new(vec![]);
        let bad_action = CancelInput {
            expected_version: 4,
            action: "sideways".into(),
            reason: "Hold created in error".into(),
        };
        assert_eq!(bad_action.invalid_field(), Some(Field::Action));
        let error = HttpQualityPort::new(action_rec.clone())
            .cancel(&config(), "hold-1", &bad_action, "quality-cancel-key-1")
            .unwrap_err();
        assert!(matches!(error, QualityError::Invalid(_)), "{error:?}");
        assert_eq!(action_rec.calls().len(), 0);

        let key_rec = Rec::new(vec![]);
        let valid = CancelInput {
            expected_version: 4,
            action: "request".into(),
            reason: "Hold created in error".into(),
        };
        let error = HttpQualityPort::new(key_rec.clone())
            .cancel(&config(), "hold-1", &valid, "bad key")
            .unwrap_err();
        assert!(matches!(error, QualityError::Invalid(_)), "{error:?}");
        assert_eq!(key_rec.calls().len(), 0);
    }

    #[test]
    fn cancel_receipt_mismatch_is_unknown_not_recorded() {
        let input = CancelInput {
            expected_version: 4,
            action: "request".into(),
            reason: "Hold created in error".into(),
        };
        let cases = [
            json!({"data": {"id": "hold-2", "holdId": "hold-1", "cancellationId": "quality-cancel-key-1", "status": "cancel_pending", "version": 5}}),
            json!({"data": {"id": "hold-1", "holdId": "hold-2", "cancellationId": "quality-cancel-key-1", "status": "cancel_pending", "version": 5}}),
            json!({"data": {"id": "hold-1", "holdId": "hold-1", "cancellationId": "quality-cancel-key-1", "status": "held", "version": 5}}),
            json!({"data": {"id": "hold-1", "holdId": "hold-1", "cancellationId": "quality-cancel-key-1", "status": "cancel_pending", "version": 4}}),
            json!({"data": {"id": "hold-1", "holdId": "hold-1", "status": "cancel_pending", "version": 5}}),
            json!({"data": {"id": "hold-1", "holdId": "hold-1", "cancellationId": "quality-cancel-key-1", "status": "cancel_pending", "version": "5"}}),
            json!({"data": null}),
        ];
        for body in cases {
            let rec = Rec::new(vec![Ok((200, body.to_string()))]);
            let error = HttpQualityPort::new(rec.clone())
                .cancel(&config(), "hold-1", &input, "quality-cancel-key-1")
                .unwrap_err();
            assert!(matches!(error, QualityError::Unknown(_)), "{error:?}");
            assert!(!error.retryable(), "{error:?}");
            assert!(!error.load_retryable(), "{error:?}");
            let calls = rec.calls();
            assert_eq!(calls.len(), 2);
            assert_eq!(
                header(&calls[0], "idempotency-key"),
                Some("quality-cancel-key-1")
            );
            assert_eq!(calls[1].method, "GET");
            assert_eq!(
                calls[1].url,
                "https://acme.example.test/api/v1/holdings/acme/quality/hold-1"
            );
            assert_eq!(header(&calls[1], "idempotency-key"), None);
        }
    }

    #[test]
    fn inspect_receipt_mismatch_is_unknown_not_recorded() {
        let explicit = InspectionInput {
            expected_version: 3,
            evidence: "Visual inspection evidence".into(),
            result: Some("fail".into()),
            measurements: vec![],
        };
        let cases: Vec<(Value, InspectionInput)> = vec![
            (
                json!({"data": {"id": "hold-2", "status": "awaiting_release", "result": "pass", "version": 4}}),
                inspection_input(),
            ),
            (
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 3}}),
                inspection_input(),
            ),
            (
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 5}}),
                inspection_input(),
            ),
            (
                json!({"data": {"id": "hold-1", "status": "held", "result": "pass", "version": 4}}),
                inspection_input(),
            ),
            (
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 4}}),
                explicit,
            ),
            (
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "version": 4}}),
                inspection_input(),
            ),
            (
                json!({"data": {"id": "hold-1", "result": "pass", "version": 4}}),
                inspection_input(),
            ),
            (
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass"}}),
                inspection_input(),
            ),
            (
                json!({"data": {"status": "awaiting_release", "result": "pass", "version": 4}}),
                inspection_input(),
            ),
            (json!({"data": null}), inspection_input()),
            (
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 4.0}}),
                inspection_input(),
            ),
            (
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": "4"}}),
                inspection_input(),
            ),
        ];
        for (body, input) in cases {
            let rec = Rec::new(vec![Ok((200, body.to_string()))]);
            let error = HttpQualityPort::new(rec.clone())
                .inspect(&config(), "hold-1", &input, "quality-inspect-key-1")
                .unwrap_err();
            assert!(matches!(error, QualityError::Unknown(_)), "{error:?}");
            assert!(!error.retryable(), "{error:?}");
            assert!(!error.load_retryable(), "{error:?}");
            let calls = rec.calls();
            assert_eq!(calls.len(), 2);
            assert_eq!(
                header(&calls[0], "idempotency-key"),
                Some("quality-inspect-key-1")
            );
            assert_eq!(calls[1].method, "GET");
            assert_eq!(
                calls[1].url,
                "https://acme.example.test/api/v1/holdings/acme/quality/hold-1"
            );
            assert_eq!(header(&calls[1], "idempotency-key"), None);
        }
    }

    #[test]
    fn release_receipt_mismatch_is_unknown_not_recorded() {
        let input = ReleaseInput {
            expected_version: 4,
            reason: "Passed inspection, release approved".into(),
        };
        let cases = [
            json!({"data": {"id": "hold-2", "status": "released", "version": 5}}),
            json!({"data": {"id": "hold-1", "status": "held", "version": 5}}),
            json!({"data": {"id": "hold-1", "status": "released", "version": 4}}),
            json!({"data": {"id": "hold-1", "status": "released", "version": 6}}),
            json!({"data": {"id": "hold-1", "status": "released"}}),
            json!({"data": {"id": "hold-1", "version": 5}}),
            json!({"data": {"status": "released", "version": 5}}),
            json!({"data": null}),
            json!({"data": {"id": "hold-1", "status": "released", "version": "5"}}),
        ];
        for body in cases {
            let rec = Rec::new(vec![Ok((200, body.to_string()))]);
            let error = HttpQualityPort::new(rec.clone())
                .release(&config(), "hold-1", &input, "quality-release-key-1")
                .unwrap_err();
            assert!(matches!(error, QualityError::Unknown(_)), "{error:?}");
            assert!(!error.retryable(), "{error:?}");
            assert!(!error.load_retryable(), "{error:?}");
            let calls = rec.calls();
            assert_eq!(calls.len(), 2);
            assert_eq!(
                header(&calls[0], "idempotency-key"),
                Some("quality-release-key-1")
            );
            assert_eq!(calls[1].method, "GET");
            assert_eq!(
                calls[1].url,
                "https://acme.example.test/api/v1/holdings/acme/quality/hold-1"
            );
            assert_eq!(header(&calls[1], "idempotency-key"), None);
        }
    }

    fn landed_inspect_detail() -> String {
        let mut body: Value = serde_json::from_str(&detail_body()).unwrap();
        let hold = &mut body["data"]["hold"];
        hold["version"] = json!(4);
        hold["status"] = json!("awaiting_release");
        hold["lastResult"] = json!("pass");
        body["data"]["inspections"] = json!([{
            "id": "inspection-quality-inspect-key-1",
            "holdId": "hold-1",
            "reviewedVersion": 3,
            "result": "pass",
            "evidence": "Temperature recorded at intake",
            "inspectedBy": "user-2",
            "createdAt": 110,
            "specId": "spec-1",
            "specVersion": 2
        }]);
        body["data"]["measurements"] = json!([{
            "id": "meas-1",
            "inspectionId": "inspection-quality-inspect-key-1",
            "metricId": "metric-1",
            "code": "temp",
            "label": "Temperature",
            "unit": "C",
            "minimum": "2.5",
            "maximum": "8",
            "measuredValue": "5.0",
            "passed": true,
            "ordinal": 1
        }]);
        body.to_string()
    }

    #[test]
    fn inspect_ack_bad_receipt_readback_confirms_landed_write() {
        let rec = Rec::new(vec![
            Ok((
                200,
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 99}})
                    .to_string(),
            )),
            Ok((200, landed_inspect_detail())),
        ]);
        let receipt = HttpQualityPort::new(rec.clone())
            .inspect(&config(), "hold-1", &inspection_input(), "quality-inspect-key-1")
            .unwrap();
        assert_eq!(receipt.id, "hold-1");
        assert_eq!(receipt.status, "awaiting_release");
        assert_eq!(receipt.result, "pass");
        assert_eq!(receipt.version, 4);
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
        assert_eq!(calls[1].method, "GET");
        assert_eq!(
            calls[1].url,
            "https://acme.example.test/api/v1/holdings/acme/quality/hold-1"
        );
        assert_eq!(header(&calls[1], "idempotency-key"), None);
    }

    #[test]
    fn inspect_ack_readback_foreign_inspection_is_unknown() {
        let mut body: Value = serde_json::from_str(&landed_inspect_detail()).unwrap();
        body["data"]["inspections"][0]["id"] = json!("inspection-other-key");
        body["data"]["measurements"][0]["inspectionId"] = json!("inspection-other-key");
        let rec = Rec::new(vec![
            Ok((
                200,
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 99}})
                    .to_string(),
            )),
            Ok((200, body.to_string())),
        ]);
        let error = HttpQualityPort::new(rec.clone())
            .inspect(&config(), "hold-1", &inspection_input(), "quality-inspect-key-1")
            .unwrap_err();
        assert!(matches!(error, QualityError::Unknown(_)), "{error:?}");
        assert!(!error.retryable(), "{error:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
    }

    #[test]
    fn inspect_ack_readback_not_landed_is_retryable() {
        let rec = Rec::new(vec![
            Ok((
                200,
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 99}})
                    .to_string(),
            )),
            Ok((200, detail_body())),
        ]);
        let error = HttpQualityPort::new(rec.clone())
            .inspect(&config(), "hold-1", &inspection_input(), "quality-inspect-key-1")
            .unwrap_err();
        assert!(matches!(error, QualityError::Unavailable(_)), "{error:?}");
        assert!(error.retryable(), "{error:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
    }

    fn landed_release_detail() -> String {
        let mut body: Value = serde_json::from_str(&detail_body()).unwrap();
        body["data"]["hold"]["version"] = json!(5);
        body["data"]["hold"]["status"] = json!("released");
        body.to_string()
    }

    #[test]
    fn release_ack_bad_receipt_readback_confirms_landed_write() {
        let rec = Rec::new(vec![
            Ok((
                200,
                json!({"data": {"id": "hold-1", "status": "released", "version": 99}}).to_string(),
            )),
            Ok((200, landed_release_detail())),
        ]);
        let receipt = HttpQualityPort::new(rec.clone())
            .release(
                &config(),
                "hold-1",
                &ReleaseInput {
                    expected_version: 4,
                    reason: "Passed inspection, release approved".into(),
                },
                "quality-release-key-1",
            )
            .unwrap();
        assert_eq!(receipt.id, "hold-1");
        assert_eq!(receipt.status, "released");
        assert_eq!(receipt.version, 5);
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
        assert_eq!(calls[1].method, "GET");
        assert_eq!(header(&calls[1], "idempotency-key"), None);
    }

    #[test]
    fn release_ack_readback_not_landed_is_retryable() {
        let mut body: Value = serde_json::from_str(&detail_body()).unwrap();
        body["data"]["hold"]["version"] = json!(4);
        body["data"]["hold"]["status"] = json!("awaiting_release");
        let rec = Rec::new(vec![
            Ok((
                200,
                json!({"data": {"id": "hold-1", "status": "released", "version": 99}}).to_string(),
            )),
            Ok((200, body.to_string())),
        ]);
        let error = HttpQualityPort::new(rec.clone())
            .release(
                &config(),
                "hold-1",
                &ReleaseInput {
                    expected_version: 4,
                    reason: "Passed inspection, release approved".into(),
                },
                "quality-release-key-1",
            )
            .unwrap_err();
        assert!(matches!(error, QualityError::Unavailable(_)), "{error:?}");
        assert!(error.retryable(), "{error:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
    }

    fn landed_cancel_detail(status: &str, version: i64) -> String {
        let mut body: Value = serde_json::from_str(&detail_body()).unwrap();
        body["data"]["hold"]["version"] = json!(version);
        body["data"]["hold"]["status"] = json!(status);
        body.to_string()
    }

    fn landed_cancel_detail_with_row(status: &str, action: &str) -> String {
        let mut body: Value = serde_json::from_str(&detail_body()).unwrap();
        body["data"]["hold"]["version"] = json!(5);
        body["data"]["hold"]["status"] = json!(status);
        body["data"]["cancellations"] = json!([{
            "id": "quality-cancel-quality-cancel-key-1",
            "holdId": "hold-1",
            "version": 5,
            "action": action,
            "reason": "Hold created in error",
            "actorId": "user-1",
            "createdAt": 110
        }]);
        body.to_string()
    }

    #[test]
    fn cancel_ack_bad_receipt_readback_confirms_landed_write() {
        for (action, status) in [
            ("request", "cancel_pending"),
            ("approve", "cancelled"),
            ("reject", "held"),
        ] {
            let rec = Rec::new(vec![
                Ok((
                    200,
                    json!({"data": {"id": "hold-1", "holdId": "hold-1", "cancellationId": "quality-cancel-key-1", "status": status, "version": 99}})
                        .to_string(),
                )),
                Ok((200, landed_cancel_detail_with_row(status, action))),
            ]);
            let receipt = HttpQualityPort::new(rec.clone())
                .cancel(
                    &config(),
                    "hold-1",
                    &CancelInput {
                        expected_version: 4,
                        action: action.into(),
                        reason: "Hold created in error".into(),
                    },
                    "quality-cancel-key-1",
                )
                .unwrap();
            assert_eq!(receipt.id, "hold-1");
            assert_eq!(receipt.hold_id, "hold-1");
            assert_eq!(receipt.cancellation_id, "quality-cancel-quality-cancel-key-1");
            assert_eq!(receipt.status, status);
            assert_eq!(receipt.version, 5);
            let calls = rec.calls();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
            assert_eq!(calls[1].method, "GET");
            assert_eq!(header(&calls[1], "idempotency-key"), None);
        }
    }

    #[test]
    fn cancel_ack_readback_without_authoritative_row_is_unknown() {
        let mut missing: Value =
            serde_json::from_str(&landed_cancel_detail("cancel_pending", 5)).unwrap();
        missing["data"]
            .as_object_mut()
            .unwrap()
            .remove("cancellations");
        for detail in [
            landed_cancel_detail("cancel_pending", 5),
            missing.to_string(),
        ] {
            let rec = Rec::new(vec![
                Ok((
                    200,
                    json!({"data": {"id": "hold-1", "holdId": "hold-1", "cancellationId": "quality-cancel-key-1", "status": "cancel_pending", "version": 99}})
                        .to_string(),
                )),
                Ok((200, detail)),
            ]);
            let error = HttpQualityPort::new(rec.clone())
                .cancel(
                    &config(),
                    "hold-1",
                    &CancelInput {
                        expected_version: 4,
                        action: "request".into(),
                        reason: "Hold created in error".into(),
                    },
                    "quality-cancel-key-1",
                )
                .unwrap_err();
            assert!(matches!(error, QualityError::Unknown(_)), "{error:?}");
            assert!(!error.retryable(), "{error:?}");
            let calls = rec.calls();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
            assert_eq!(calls[1].method, "GET");
        }
    }

    #[test]
    fn cancel_ack_readback_mismatched_authoritative_row_is_unknown() {
        let base = landed_cancel_detail_with_row("cancel_pending", "request");
        let mut wrong_id: Value = serde_json::from_str(&base).unwrap();
        wrong_id["data"]["cancellations"][0]["id"] = json!("quality-cancel-other-key");
        let mut wrong_action: Value = serde_json::from_str(&base).unwrap();
        wrong_action["data"]["cancellations"][0]["action"] = json!("approve");
        let mut wrong_reason: Value = serde_json::from_str(&base).unwrap();
        wrong_reason["data"]["cancellations"][0]["reason"] = json!("Another cancellation reason");
        let mut wrong_version: Value = serde_json::from_str(&base).unwrap();
        wrong_version["data"]["cancellations"][0]["version"] = json!(4);
        let mut wrong_hold: Value = serde_json::from_str(&base).unwrap();
        wrong_hold["data"]["cancellations"][0]["holdId"] = json!("hold-2");
        for detail in [wrong_id, wrong_action, wrong_reason, wrong_version, wrong_hold] {
            let rec = Rec::new(vec![
                Ok((
                    200,
                    json!({"data": {"id": "hold-1", "holdId": "hold-1", "cancellationId": "quality-cancel-key-1", "status": "cancel_pending", "version": 99}})
                        .to_string(),
                )),
                Ok((200, detail.to_string())),
            ]);
            let error = HttpQualityPort::new(rec.clone())
                .cancel(
                    &config(),
                    "hold-1",
                    &CancelInput {
                        expected_version: 4,
                        action: "request".into(),
                        reason: "Hold created in error".into(),
                    },
                    "quality-cancel-key-1",
                )
                .unwrap_err();
            assert!(matches!(error, QualityError::Unknown(_)), "{error:?}");
            assert!(!error.retryable(), "{error:?}");
            let calls = rec.calls();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
            assert_eq!(calls[1].method, "GET");
        }
    }

    #[test]
    fn cancel_ack_readback_not_landed_is_retryable() {
        let rec = Rec::new(vec![
            Ok((
                200,
                json!({"data": {"id": "hold-1", "holdId": "hold-1", "cancellationId": "quality-cancel-key-1", "status": "cancel_pending", "version": 99}})
                    .to_string(),
            )),
            Ok((200, landed_cancel_detail("held", 4))),
        ]);
        let error = HttpQualityPort::new(rec.clone())
            .cancel(
                &config(),
                "hold-1",
                &CancelInput {
                    expected_version: 4,
                    action: "request".into(),
                    reason: "Hold created in error".into(),
                },
                "quality-cancel-key-1",
            )
            .unwrap_err();
        assert!(matches!(error, QualityError::Unavailable(_)), "{error:?}");
        assert!(error.retryable(), "{error:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
    }

    #[test]
    fn inspect_ack_readback_other_company_is_unknown() {
        let context = erpx_client::Context::new("co-2", "asg-1", 7, 3, Some("bkk".to_owned()), None)
            .expect("context");
        let rec = Rec::new(vec![
            Ok((
                200,
                json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 99}})
                    .to_string(),
            )),
            Ok((200, landed_inspect_detail())),
        ]);
        let error = HttpQualityPort::new(rec.clone())
            .with_context(context)
            .inspect(&config(), "hold-1", &inspection_input(), "quality-inspect-key-1")
            .unwrap_err();
        assert!(matches!(error, QualityError::Unknown(_)), "{error:?}");
        assert!(!error.retryable(), "{error:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls.iter().filter(|call| call.method == "POST").count(), 1);
        assert_eq!(header(&calls[1], "x-erpx-context-company"), Some("co-2"));
    }

    #[test]
    fn derived_result_covers_pass_fail_incomplete_and_bad_bound() {
        use super::Metric;
        let metric = Metric {
            id: "metric-1".into(),
            spec_id: Some("spec-1".into()),
            code: "temp".into(),
            label: "Temperature".into(),
            unit: "C".into(),
            minimum: Some("2.5".into()),
            maximum: Some("8".into()),
            ordinal: 1,
        };
        let good = vec![MeasurementInput {
            metric_id: "metric-1".into(),
            value: "5".into(),
        }];
        assert_eq!(derived_result(&[metric.clone()], &good), Some("pass"));
        assert!(measurement_passed(&metric, "5"));
        assert!(!measurement_passed(&metric, "8.1"));
        assert!(!measurement_passed(&metric, "2.4"));
        let over = vec![MeasurementInput {
            metric_id: "metric-1".into(),
            value: "9".into(),
        }];
        assert_eq!(derived_result(&[metric.clone()], &over), Some("fail"));
        assert_eq!(derived_result(&[metric.clone()], &[]), None);
        let doubled = vec![
            MeasurementInput {
                metric_id: "metric-1".into(),
                value: "5".into(),
            },
            MeasurementInput {
                metric_id: "metric-1".into(),
                value: "6".into(),
            },
        ];
        assert_eq!(derived_result(&[metric.clone()], &doubled), None);
        assert_eq!(derived_result(&[], &good), None);
        let bad_bound = Metric {
            minimum: Some("not-a-number".into()),
            ..metric
        };
        assert!(!measurement_passed(&bad_bound, "5"));
        assert_eq!(derived_result(&[bad_bound], &good), Some("fail"));
    }

    #[test]
    fn measured_value_matches_server_shape() {
        for good in ["12", "-1.5", "0", "123456789012", "1.123456", "-0.25"] {
            assert!(is_measured_value(good), "{good}");
        }
        for bad in ["", "1.1234567", ".5", "12.", "+1", "1e3", "1234567890123", "-", "1,5"] {
            assert!(!is_measured_value(bad), "{bad}");
        }
    }

    #[test]
    fn iso_date_validates_calendar() {
        assert!(is_iso_date("2024-02-29"));
        assert!(is_iso_date("2026-12-20"));
        assert!(!is_iso_date("2026-02-29"));
        assert!(!is_iso_date("2026-13-01"));
        assert!(!is_iso_date("2026-04-31"));
        assert!(!is_iso_date("2026-1-01"));
        assert!(!is_iso_date("20/12/2026"));
    }

    #[test]
    fn http_context_user_stamp_reaches_workspace_and_inspect_once() {
        fn count(call: &Call, name: &str) -> usize {
            call.headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count()
        }
        fn context() -> erpx_client::Context {
            erpx_client::Context::new("co-1", "asg-1", 7, 3, Some("bkk".to_owned()), None)
                .expect("context")
        }
        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let port = HttpQualityPort::new(rec.clone())
            .with_headers(vec![(
                "x-erpx-context-user".to_owned(),
                "stale-user".to_owned(),
            )])
            .with_context(context())
            .with_context_user("u-1");
        port.workspace(&config()).expect("workspace");
        let calls = rec.calls();
        assert_eq!(count(&calls[0], "x-erpx-context-user"), 1);
        assert_eq!(header(&calls[0], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co-1"));
        assert_eq!(header(&calls[0], "x-erpx-workspace-branch"), Some("bkk"));
        let rec = Rec::new(vec![Ok((
            200,
            json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 4}})
                .to_string(),
        ))]);
        let port = HttpQualityPort::new(rec.clone())
            .with_headers(vec![(
                "x-erpx-context-user".to_owned(),
                "stale-user".to_owned(),
            )])
            .with_context(context())
            .with_context_user("u-1");
        port.inspect(
            &config(),
            "hold-1",
            &inspection_input(),
            "quality-inspect-key-1",
        )
        .expect("inspect");
        let calls = rec.calls();
        assert_eq!(count(&calls[0], "x-erpx-context-user"), 1);
        assert_eq!(header(&calls[0], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co-1"));
        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let port = HttpQualityPort::new(rec.clone())
            .with_headers(vec![(
                "x-erpx-context-user".to_owned(),
                "stale-user".to_owned(),
            )])
            .with_context(context())
            .with_context_user("");
        port.workspace(&config()).expect("workspace");
        let calls = rec.calls();
        assert_eq!(count(&calls[0], "x-erpx-context-user"), 0);
        assert_eq!(header(&calls[0], "x-erpx-context-user"), None);
    }

    #[test]
    fn http_context_user_rejected_replacement_clears_prior_stamp() {
        fn count(call: &Call, name: &str) -> usize {
            call.headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count()
        }
        let context = || {
            erpx_client::Context::new("co-1", "asg-1", 7, 3, Some("bkk".to_owned()), None)
                .expect("context")
        };
        for rejected in ["".to_owned(), "u\u{1}".to_owned(), "ü".to_owned(), "u".repeat(257)] {
            let rec = Rec::new(vec![Ok((200, workspace_body()))]);
            let port = HttpQualityPort::new(rec.clone())
                .with_headers(vec![
                    ("authorization".to_owned(), "Bearer test".to_owned()),
                    (
                        "x-erpx-context-user".to_owned(),
                        "captured-user".to_owned(),
                    ),
                ])
                .with_context(context())
                .with_context_user("u-1")
                .with_context_user(rejected.as_str());
            port.workspace(&config()).expect("workspace");
            let calls = rec.calls();
            assert_eq!(count(&calls[0], "x-erpx-context-user"), 0, "{rejected:?}");
            assert_eq!(header(&calls[0], "x-erpx-context-user"), None);
            assert_eq!(header(&calls[0], "authorization"), Some("Bearer test"));
            assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co-1"));
        }
        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let port = HttpQualityPort::new(rec.clone())
            .with_headers(vec![(
                "x-erpx-context-user".to_owned(),
                "captured-user".to_owned(),
            )])
            .with_context(context())
            .with_context_user("")
            .with_context_user("u-2");
        port.workspace(&config()).expect("workspace");
        let calls = rec.calls();
        assert_eq!(count(&calls[0], "x-erpx-context-user"), 1);
        assert_eq!(header(&calls[0], "x-erpx-context-user"), Some("u-2"));
        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let port = HttpQualityPort::new(rec.clone())
            .with_context_user("u-1")
            .with_context(context())
            .with_headers(vec![("authorization".to_owned(), "Bearer test".to_owned())]);
        port.workspace(&config()).expect("workspace");
        let calls = rec.calls();
        assert_eq!(count(&calls[0], "x-erpx-context-user"), 1);
        assert_eq!(header(&calls[0], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co-1"));
    }

    #[test]
    fn http_stale_identity_headers_never_override_current_scope() {
        fn count(call: &Call, name: &str) -> usize {
            call.headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count()
        }
        let stale = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let priors = || {
            vec![
                stale("authorization", "Bearer test"),
                stale("x-custom", "keep"),
                stale("x-erpx-context-company", "stale-co"),
                stale("X-ERPX-CONTEXT-COMPANY", "stale-co-2"),
                stale("x-erpx-context-assignment", "stale-asg"),
                stale("x-erpx-context-revision", "99"),
                stale("x-erpx-context-assignment-version", "99"),
                stale("x-erpx-workspace-branch", "stale-branch"),
                stale("x-erpx-workspace-department", "stale-dept"),
                stale("x-erpx-context-branch", "stale-branch-2"),
                stale("x-erpx-context-department", "stale-dept-2"),
                stale("x-erpx-context-branch-id", "stale-branch-id"),
                stale("x-erpx-context-department-id", "stale-dept-id"),
                stale("x-erpx-context-module", "stale-module"),
                stale("x-erpx-context-destination", "stale-dest"),
                stale("x-erpx-context-proof", "stale-proof"),
                stale("x-erpx-context-role", "stale-role"),
                stale("x-erpx-context-roles", "stale-roles"),
                stale("x-erpx-context-permissions", "stale-perms"),
                stale("x-erpx-context-actor", "stale-actor"),
                stale("x-erpx-context-record", "stale-record"),
                stale("x-erpx-requested-company", "stale-req-co"),
                stale("x-erpx-context-holding", "stale-holding"),
                stale("x-erpx-context-session", "stale-session"),
                stale("x-erpx-context-expires-at", "99"),
                stale("x-erpx-context-user", "stale-user"),
                stale("host", "stale.example.test"),
                stale("cache-control", "stale-cache"),
                stale("content-type", "text/plain"),
                stale("idempotency-key", "stale-key"),
            ]
        };
        let context = erpx_client::Context::new(
            "co-1",
            "asg-1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("fin".to_owned()),
        )
        .expect("context");
        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let port = HttpQualityPort::new(rec.clone())
            .with_headers(priors())
            .with_context(context)
            .with_context_user("u-1");
        port.workspace(&config()).expect("workspace");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let call = &calls[0];
        assert_eq!(count(call, "authorization"), 1);
        assert_eq!(header(call, "authorization"), Some("Bearer test"));
        assert_eq!(count(call, "x-custom"), 1);
        assert_eq!(header(call, "x-custom"), Some("keep"));
        assert_eq!(count(call, "x-erpx-context-company"), 1);
        assert_eq!(header(call, "x-erpx-context-company"), Some("co-1"));
        assert_eq!(count(call, "x-erpx-context-assignment"), 1);
        assert_eq!(header(call, "x-erpx-context-assignment"), Some("asg-1"));
        assert_eq!(count(call, "x-erpx-context-revision"), 1);
        assert_eq!(header(call, "x-erpx-context-revision"), Some("7"));
        assert_eq!(count(call, "x-erpx-context-assignment-version"), 1);
        assert_eq!(header(call, "x-erpx-context-assignment-version"), Some("3"));
        assert_eq!(count(call, "x-erpx-workspace-branch"), 1);
        assert_eq!(header(call, "x-erpx-workspace-branch"), Some("bkk"));
        assert_eq!(count(call, "x-erpx-workspace-department"), 1);
        assert_eq!(header(call, "x-erpx-workspace-department"), Some("fin"));
        assert_eq!(count(call, "x-erpx-context-user"), 1);
        assert_eq!(header(call, "x-erpx-context-user"), Some("u-1"));
        for name in [
            "x-erpx-context-branch",
            "x-erpx-context-department",
            "x-erpx-context-branch-id",
            "x-erpx-context-department-id",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-permissions",
            "x-erpx-context-actor",
            "x-erpx-context-record",
            "x-erpx-requested-company",
            "x-erpx-context-holding",
            "x-erpx-context-session",
            "x-erpx-context-expires-at",
            "content-type",
            "idempotency-key",
        ] {
            assert_eq!(count(call, name), 0, "{name}");
        }
        assert_eq!(count(call, "host"), 1);
        assert_eq!(header(call, "host"), Some("acme.example.test"));
        assert_eq!(count(call, "cache-control"), 1);
        assert_eq!(header(call, "cache-control"), Some("no-cache"));
        assert_eq!(count(call, "accept"), 1);
        assert_eq!(header(call, "accept"), Some("application/json"));

        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let port = HttpQualityPort::new(rec.clone()).with_headers(priors());
        port.workspace(&config()).expect("workspace");
        let calls = rec.calls();
        let call = &calls[0];
        assert_eq!(header(call, "authorization"), Some("Bearer test"));
        assert_eq!(header(call, "x-custom"), Some("keep"));
        for name in [
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-user",
            "x-erpx-context-role",
            "x-erpx-context-roles",
        ] {
            assert_eq!(count(call, name), 0, "{name}");
        }
    }

    #[test]
    fn http_stale_context_record_never_leaks_on_get_or_post() {
        fn count(call: &Call, name: &str) -> usize {
            call.headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .count()
        }
        fn priors() -> Vec<(String, String)> {
            vec![
                ("authorization".to_owned(), "Bearer test".to_owned()),
                ("x-custom".to_owned(), "keep".to_owned()),
                ("x-erpx-context-record".to_owned(), "stale-1".to_owned()),
                ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-2".to_owned()),
                ("X-ErPx-CoNtExT-ReCoRd".to_owned(), "stale-3".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ]
        }
        fn context() -> erpx_client::Context {
            erpx_client::Context::new("co-1", "asg-1", 7, 3, Some("bkk".to_owned()), None)
                .expect("context")
        }
        fn assert_no_record(call: &Call) {
            assert_eq!(count(call, "x-erpx-context-record"), 0);
            assert_eq!(header(call, "authorization"), Some("Bearer test"));
            assert_eq!(header(call, "x-custom"), Some("keep"));
        }
        let rec = Rec::new(vec![Ok((200, workspace_body()))]);
        let port = HttpQualityPort::new(rec.clone())
            .with_headers(priors())
            .with_context(context())
            .with_context_user("u-1");
        port.workspace(&config()).expect("workspace");
        let calls = rec.calls();
        assert_eq!(calls[0].method, "GET");
        assert_no_record(&calls[0]);
        assert_eq!(count(&calls[0], "x-erpx-context-company"), 1);
        assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co-1"));
        assert_eq!(count(&calls[0], "x-erpx-context-user"), 1);
        assert_eq!(header(&calls[0], "x-erpx-context-user"), Some("u-1"));
        let rec = Rec::new(vec![Ok((200, detail_body()))]);
        let port = HttpQualityPort::new(rec.clone()).with_headers(priors());
        port.detail(&config(), "hold-1").expect("detail");
        let calls = rec.calls();
        assert_eq!(calls[0].method, "GET");
        assert_no_record(&calls[0]);
        assert_eq!(count(&calls[0], "x-erpx-context-company"), 0);
        assert_eq!(count(&calls[0], "x-erpx-context-user"), 0);
        let rec = Rec::new(vec![Ok((
            200,
            json!({"data": {"id": "hold-1", "status": "awaiting_release", "result": "pass", "version": 4}})
                .to_string(),
        ))]);
        let port = HttpQualityPort::new(rec.clone())
            .with_headers(priors())
            .with_context(context())
            .with_context_user("u-1");
        port.inspect(
            &config(),
            "hold-1",
            &inspection_input(),
            "quality-inspect-key-1",
        )
        .expect("inspect");
        let calls = rec.calls();
        assert_eq!(calls[0].method, "POST");
        assert_no_record(&calls[0]);
        assert_eq!(count(&calls[0], "x-erpx-context-company"), 1);
        assert_eq!(header(&calls[0], "x-erpx-context-company"), Some("co-1"));
        assert_eq!(count(&calls[0], "x-erpx-context-user"), 1);
        assert_eq!(header(&calls[0], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(
            header(&calls[0], "idempotency-key"),
            Some("quality-inspect-key-1")
        );
        let rec = Rec::new(vec![Ok((
            200,
            json!({"data": {"id": "hold-1", "status": "released", "version": 5}}).to_string(),
        ))]);
        let port = HttpQualityPort::new(rec.clone()).with_headers(priors());
        port.release(
            &config(),
            "hold-1",
            &ReleaseInput {
                expected_version: 4,
                reason: "Passed inspection, release approved".into(),
            },
            "quality-release-key-1",
        )
        .expect("release");
        let calls = rec.calls();
        assert_eq!(calls[0].method, "POST");
        assert_no_record(&calls[0]);
        assert_eq!(count(&calls[0], "x-erpx-context-company"), 0);
        assert_eq!(count(&calls[0], "x-erpx-context-user"), 0);
    }

    #[test]
    fn scope_stamp_tracks_actor_company_assignment_branch_and_revisions() {
        fn ctx(
            company: &str,
            assignment: &str,
            revision: u64,
            version: u64,
            branch: Option<&str>,
        ) -> erpx_client::Context {
            erpx_client::Context::new(
                company.to_owned(),
                assignment.to_owned(),
                revision,
                version,
                branch.map(str::to_owned),
                None,
            )
            .expect("context")
        }
        fn build(
            context: Option<erpx_client::Context>,
            user: Option<&str>,
        ) -> HttpQualityPort<Rec> {
            let rec = Rec::new(Vec::new());
            let mut port = HttpQualityPort::new(rec);
            if let Some(context) = context {
                port = port.with_context(context);
            }
            if let Some(user) = user {
                port = port.with_context_user(user);
            }
            port
        }
        let base = build(
            Some(ctx("co-1", "asg-1", 7, 3, Some("bkk"))),
            Some("user-1"),
        );
        let same = build(
            Some(ctx("co-1", "asg-1", 7, 3, Some("bkk"))),
            Some("user-1"),
        );
        assert_eq!(base.scope_stamp(), same.scope_stamp());
        assert_eq!(
            base.scope_stamp(),
            "43:4:co-1;5:asg-1;1:7;1:3;3:bkk;-;-;-;0|user-1|0|"
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(ctx("co-2", "asg-1", 7, 3, Some("bkk"))), Some("user-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(ctx("co-1", "asg-2", 7, 3, Some("bkk"))), Some("user-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(ctx("co-1", "asg-1", 8, 3, Some("bkk"))), Some("user-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(ctx("co-1", "asg-1", 7, 4, Some("bkk"))), Some("user-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(ctx("co-1", "asg-1", 7, 3, Some("other"))), Some("user-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(ctx("co-1", "asg-1", 7, 3, Some("bkk"))), Some("user-2")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(Some(ctx("co-1", "asg-1", 7, 3, Some("bkk"))), None).scope_stamp()
        );
        assert_ne!(base.scope_stamp(), build(None, Some("user-1")).scope_stamp());
        assert_ne!(base.scope_stamp(), build(None, None).scope_stamp());
    }

    #[test]
    fn scope_stamp_frames_absent_and_colliding_selectors() {
        fn build(
            headers: Vec<(String, String)>,
            user: Option<&str>,
        ) -> HttpQualityPort<Rec> {
            let mut port = HttpQualityPort::new(Rec::new(Vec::new())).with_headers(headers);
            if let Some(user) = user {
                port = port.with_context_user(user);
            }
            port
        }
        assert_eq!(build(Vec::new(), None).scope_stamp(), "1:||0|");
        assert_eq!(
            build(Vec::new(), Some("user-1")).scope_stamp(),
            "7:|user-1|0|"
        );
        for selector in ["co-a", "", "a|1:b;", "1:a;", "ab", "a"] {
            let port = build(
                vec![(
                    "x-erpx-requested-company".to_owned(),
                    selector.to_owned(),
                )],
                None,
            );
            assert_eq!(port.scope_stamp(), "1:||0|", "{selector:?}");
        }
        assert_eq!(
            build(Vec::new(), Some("x|1|1:a;")).scope_stamp(),
            "9:|x|1|1:a;|0|"
        );
        assert_ne!(
            build(Vec::new(), Some("x|1|1:a;")).scope_stamp(),
            build(Vec::new(), Some("x")).scope_stamp()
        );
        assert_ne!(
            build(Vec::new(), Some("x|1|1:a;")).scope_stamp(),
            build(Vec::new(), None).scope_stamp()
        );
    }
}
