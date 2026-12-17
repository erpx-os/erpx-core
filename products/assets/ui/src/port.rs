use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub cost_minor: i64,
    pub currency: String,
    pub condition: String,
    pub state: String,
    pub placement: String,
    pub custodian: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    pub id: String,
    pub title: String,
    pub asset_code: String,
    pub asset_name: String,
    pub priority: String,
    pub state: String,
    pub owner: String,
    pub scheduled_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPage {
    pub items: Vec<Asset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkPage {
    pub items: Vec<Work>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceOption {
    pub id: String,
    pub asset_number: String,
    pub name: String,
    pub currency: String,
    pub cost_minor: i64,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetDetailView {
    pub asset: Asset,
    pub version: i64,
    pub custodian_id: String,
    pub can_create: bool,
    pub can_review: bool,
    pub can_link_finance: bool,
    pub finance_asset_id: String,
    pub finance_asset_version: Option<i64>,
    pub finance_options: Vec<FinanceOption>,
    pub people: Vec<PersonOption>,
    pub actor_id: String,
    pub retire_requester: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceRequest {
    pub expected_version: i64,
    pub placement: String,
    pub custodian_id: String,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetireRequest {
    pub expected_version: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetireOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionRequest {
    pub expected_version: i64,
    pub condition: String,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkFinanceRequest {
    pub expected_version: i64,
    pub finance_asset_id: String,
    pub finance_asset_version: i64,
    pub reason: String,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkFinanceOutcome {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetsError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for AssetsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AssetsError::Unauthorized => write!(f, "unauthorized"),
            AssetsError::NotFound => write!(f, "not found"),
            AssetsError::Unavailable(message) => write!(f, "unavailable: {message}"),
            AssetsError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for AssetsError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, AssetsError>> + Send + 'a>>;

pub trait AssetsPort: Send + Sync {
    fn list_assets<'a>(&'a self) -> Fut<'a, AssetPage>;
    fn get_asset<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Asset>>;
    fn list_work<'a>(&'a self) -> Fut<'a, WorkPage>;
    fn get_work<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Work>>;

    fn get_asset_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<AssetDetailView>> {
        let asset = self.get_asset(id);
        Box::pin(async move {
            Ok(asset.await?.map(|asset| AssetDetailView {
                version: 0,
                custodian_id: String::new(),
                can_create: false,
                can_review: false,
                can_link_finance: false,
                finance_asset_id: String::new(),
                finance_asset_version: None,
                finance_options: Vec::new(),
                people: Vec::new(),
                actor_id: String::new(),
                retire_requester: String::new(),
                asset,
            }))
        })
    }

    fn place_asset<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a PlaceRequest,
    ) -> Fut<'a, PlaceOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Custody assignment is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn request_retirement<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a RetireRequest,
    ) -> Fut<'a, RetireOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Retirement requests are unavailable in this view.".to_owned(),
            ))
        })
    }

    fn approve_retirement<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a RetireRequest,
    ) -> Fut<'a, RetireOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Retirement approval is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn record_condition<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a ConditionRequest,
    ) -> Fut<'a, ConditionOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Condition recording is unavailable in this view.".to_owned(),
            ))
        })
    }

    fn link_finance<'a>(
        &'a self,
        _id: &'a str,
        _request: &'a LinkFinanceRequest,
    ) -> Fut<'a, LinkFinanceOutcome> {
        Box::pin(async move {
            Err(AssetsError::Unavailable(
                "Finance linking is unavailable in this view.".to_owned(),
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

pub struct HttpAssetsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpAssetsPort<T> {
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
            "{}/api/v1/holdings/{}{}",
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, AssetsError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn post(
        &self,
        suffix: &str,
        idempotency_key: &str,
        body: &str,
    ) -> Result<TransportResponse, AssetsError> {
        if self.slug.is_empty() {
            return Err(AssetsError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), idempotency_key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(|message| AssetsError::Unavailable(message))?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(command_error(reply.status, &reply.body))
    }

    fn retire_post(
        &self,
        id: &str,
        action: &str,
        request: &RetireRequest,
    ) -> Result<RetireOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid("asset id is required".into()));
        }
        if request.expected_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current asset version.".into(),
            ));
        }
        if request.reason.trim().chars().count() < 3
            || request.reason.trim().chars().count() > 2000
        {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        if !valid_command_key(&request.idempotency_key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        let body = format!(
            "{{\"id\":{},\"action\":{},\"expectedVersion\":{},\"reason\":{}}}",
            quoted(id),
            quoted(action),
            request.expected_version,
            quoted(request.reason.trim()),
        );
        let reply = self.post("/assets", &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        let outcome = RetireOutcome {
            id: req_text(&data, "id", "asset command")?,
            version: req_minor(&data, "version", "asset command")?,
            status: req_text(&data, "status", "asset command")?,
        };
        if outcome.id != id || request.expected_version.checked_add(1) != Some(outcome.version) {
            return Err(AssetsError::Unavailable("asset command receipt mismatch".into()));
        }
        Ok(outcome)
    }

    fn condition_post(
        &self,
        id: &str,
        request: &ConditionRequest,
    ) -> Result<ConditionOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid("asset id is required".into()));
        }
        if request.expected_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current asset version.".into(),
            ));
        }
        if !matches!(request.condition.as_str(), "good" | "degraded" | "unsafe") {
            return Err(AssetsError::Invalid("Choose a condition.".into()));
        }
        if request.reason.trim().chars().count() < 3
            || request.reason.trim().chars().count() > 2000
        {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        if !valid_command_key(&request.idempotency_key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        let body = format!(
            "{{\"id\":{},\"action\":\"condition\",\"expectedVersion\":{},\"condition\":{},\"reason\":{}}}",
            quoted(id),
            request.expected_version,
            quoted(&request.condition),
            quoted(request.reason.trim()),
        );
        let reply = self.post("/assets", &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        let outcome = ConditionOutcome {
            id: req_text(&data, "id", "asset command")?,
            version: req_minor(&data, "version", "asset command")?,
            status: req_text(&data, "status", "asset command")?,
        };
        if outcome.id != id || request.expected_version.checked_add(1) != Some(outcome.version) {
            return Err(AssetsError::Unavailable("asset command receipt mismatch".into()));
        }
        Ok(outcome)
    }

    fn link_post(
        &self,
        id: &str,
        request: &LinkFinanceRequest,
    ) -> Result<LinkFinanceOutcome, AssetsError> {
        if id.is_empty() {
            return Err(AssetsError::Invalid("asset id is required".into()));
        }
        if request.expected_version < 1 {
            return Err(AssetsError::Invalid(
                "Refresh to load the current asset version.".into(),
            ));
        }
        if request.finance_asset_id.trim().is_empty() || request.finance_asset_version < 1 {
            return Err(AssetsError::Invalid("Choose a Finance asset.".into()));
        }
        if request.reason.trim().chars().count() < 3
            || request.reason.trim().chars().count() > 2000
        {
            return Err(AssetsError::Invalid(
                "Enter a reason between 3 and 2000 characters.".into(),
            ));
        }
        if !valid_command_key(&request.idempotency_key) {
            return Err(AssetsError::Invalid(
                "Use a valid command key for this action.".into(),
            ));
        }
        let body = format!(
            "{{\"id\":{},\"action\":\"link-finance\",\"expectedVersion\":{},\"financeAssetId\":{},\"financeAssetVersion\":{},\"reason\":{}}}",
            quoted(id),
            request.expected_version,
            quoted(request.finance_asset_id.trim()),
            request.finance_asset_version,
            quoted(request.reason.trim()),
        );
        let reply = self.post("/assets", &request.idempotency_key, &body)?;
        let data = data_of(&reply.body)?;
        let outcome = LinkFinanceOutcome {
            id: req_text(&data, "id", "asset command")?,
            version: req_minor(&data, "version", "asset command")?,
            status: req_text(&data, "status", "asset command")?,
        };
        if outcome.id != id || request.expected_version.checked_add(1) != Some(outcome.version) {
            return Err(AssetsError::Unavailable("asset command receipt mismatch".into()));
        }
        Ok(outcome)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, AssetsError> {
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
    fn into_error(self) -> AssetsError {
        match self {
            FetchError::Transport(message) => AssetsError::Unavailable(message),
            FetchError::Invalid(message) => AssetsError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => AssetsError::Unauthorized,
                404 => AssetsError::NotFound,
                400 | 422 => AssetsError::Invalid(message),
                _ => AssetsError::Unavailable(message),
            },
        }
    }
}

fn command_error(status: u16, body: &str) -> AssetsError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => AssetsError::Unauthorized,
        404 => AssetsError::NotFound,
        409 => AssetsError::Invalid(format!(
            "{message} Refresh to load the current record, then try again."
        )),
        400 | 422 => AssetsError::Invalid(message),
        _ => AssetsError::Unavailable(message),
    }
}

fn malformed(kind: &str) -> AssetsError {
    AssetsError::Unavailable(format!("malformed {kind} row"))
}

fn req_text(row: &Value, key: &str, kind: &str) -> Result<String, AssetsError> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| malformed(kind))
}

fn opt_text(row: &Value, key: &str, kind: &str) -> Result<String, AssetsError> {
    match row.get(key) {
        Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => Ok(value.clone()),
        _ => Err(malformed(kind)),
    }
}

fn req_minor(row: &Value, key: &str, kind: &str) -> Result<i64, AssetsError> {
    row.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed(kind))
}

fn opt_minor(row: &Value, key: &str, kind: &str) -> Result<Option<i64>, AssetsError> {
    match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .map(Some)
            .ok_or_else(|| malformed(kind)),
        None => Err(malformed(kind)),
    }
}

fn asset_of(row: &Value) -> Result<Asset, AssetsError> {
    let id = req_text(row, "id", "asset")?;
    if id.is_empty() {
        return Err(malformed("asset"));
    }
    Ok(Asset {
        id,
        code: req_text(row, "code", "asset")?,
        name: req_text(row, "name", "asset")?,
        category: req_text(row, "category", "asset")?,
        cost_minor: req_minor(row, "cost_minor", "asset")?,
        currency: req_text(row, "currency", "asset")?,
        condition: req_text(row, "condition", "asset")?,
        state: req_text(row, "lifecycle_status", "asset")?,
        placement: opt_text(row, "placement", "asset")?,
        custodian: opt_text(row, "custodian_name", "asset")?,
    })
}

fn person_of(row: &Value) -> Result<PersonOption, AssetsError> {
    Ok(PersonOption {
        id: req_text(row, "id", "person")?,
        name: req_text(row, "name", "person")?,
    })
}

fn finance_of(row: &Value) -> Result<FinanceOption, AssetsError> {
    let id = req_text(row, "id", "finance asset")?;
    let version = req_minor(row, "version", "finance asset")?;
    if id.is_empty() || version < 1 {
        return Err(malformed("finance asset"));
    }
    Ok(FinanceOption {
        id,
        asset_number: req_text(row, "asset_number", "finance asset")?,
        name: opt_text(row, "name", "finance asset")?,
        currency: req_text(row, "currency", "finance asset")?,
        cost_minor: req_minor(row, "cost_minor", "finance asset")?,
        version,
        status: req_text(row, "status", "finance asset")?,
    })
}

fn retire_requester_of(data: &Value) -> Result<String, AssetsError> {
    match data.get("history") {
        None => Ok(String::new()),
        Some(Value::Array(events)) => {
            let mut requester = String::new();
            for event in events {
                if event.get("action").and_then(Value::as_str) == Some("retire-request") {
                    requester = event
                        .get("actor_id")
                        .and_then(Value::as_str)
                        .ok_or_else(|| malformed("asset"))?
                        .to_owned();
                }
            }
            Ok(requester)
        }
        Some(_) => Err(malformed("asset")),
    }
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn work_of(row: &Value) -> Result<Work, AssetsError> {
    let id = req_text(row, "id", "work")?;
    if id.is_empty() {
        return Err(malformed("work"));
    }
    Ok(Work {
        id,
        title: req_text(row, "title", "work")?,
        asset_code: req_text(row, "asset_code", "work")?,
        asset_name: req_text(row, "asset_name", "work")?,
        priority: req_text(row, "priority", "work")?,
        state: req_text(row, "status", "work")?,
        owner: opt_text(row, "owner_name", "work")?,
        scheduled_at: opt_minor(row, "scheduled_at", "work")?,
    })
}

fn data_of(body: &str) -> Result<Value, AssetsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| AssetsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| AssetsError::Unavailable("missing data envelope".into()))
}

fn rows_of<'a>(data: &'a Value, kind: &str) -> Result<&'a Vec<Value>, AssetsError> {
    data.get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| AssetsError::Unavailable(format!("missing {kind} list")))
}

fn row_of<'a>(data: &'a Value, key: &str, kind: &str) -> Result<&'a Value, AssetsError> {
    data.get(key)
        .filter(|value| value.is_object())
        .ok_or_else(|| AssetsError::Unavailable(format!("missing {kind}")))
}

impl<T: Transport + Send + Sync> AssetsPort for HttpAssetsPort<T> {
    fn list_assets<'a>(&'a self) -> Fut<'a, AssetPage> {
        Box::pin(async move {
            let reply = self.get("/assets")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "asset")?
                .iter()
                .map(asset_of)
                .collect::<Result<Vec<Asset>, AssetsError>>()?;
            Ok(AssetPage { items })
        })
    }

    fn get_asset<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Asset>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("asset id is required".into()));
            }
            let suffix = format!("/assets?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["ASSET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let asset = asset_of(row_of(&data, "asset", "asset")?)?;
            if asset.id != id {
                return Err(AssetsError::Unavailable("asset id mismatch".into()));
            }
            Ok(Some(asset))
        })
    }

    fn get_asset_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<AssetDetailView>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("asset id is required".into()));
            }
            let suffix = format!("/assets?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["ASSET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let asset_row = row_of(&data, "asset", "asset")?;
            let asset = asset_of(asset_row)?;
            if asset.id != id {
                return Err(AssetsError::Unavailable("asset id mismatch".into()));
            }
            let version = req_minor(asset_row, "version", "asset")?;
            if version < 1 {
                return Err(malformed("asset"));
            }
            let can_create = data
                .get("canCreate")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("asset"))?;
            let can_review = asset_row
                .get("can_review")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("asset"))?;
            let can_link_finance = data
                .get("canLinkFinance")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("asset"))?;
            let finance_asset_id = opt_text(asset_row, "finance_asset_id", "asset")?;
            let finance_asset_version = opt_minor(asset_row, "finance_asset_version", "asset")?;
            if finance_asset_version.is_some_and(|value| value < 1) {
                return Err(malformed("asset"));
            }
            let people = data
                .get("people")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing people list".into()))?
                .iter()
                .map(person_of)
                .collect::<Result<Vec<PersonOption>, AssetsError>>()?;
            let finance_options = data
                .get("financeAssets")
                .and_then(Value::as_array)
                .ok_or_else(|| AssetsError::Unavailable("missing finance asset list".into()))?
                .iter()
                .map(finance_of)
                .collect::<Result<Vec<FinanceOption>, AssetsError>>()?;
            let actor_id = match data.get("actorId") {
                Some(Value::String(value)) => value.clone(),
                Some(Value::Null) | None => String::new(),
                Some(_) => return Err(malformed("asset")),
            };
            Ok(Some(AssetDetailView {
                custodian_id: opt_text(asset_row, "custodian_id", "asset")?,
                people,
                can_create,
                can_review,
                can_link_finance,
                finance_asset_id,
                finance_asset_version,
                finance_options,
                version,
                actor_id,
                retire_requester: retire_requester_of(&data)?,
                asset,
            }))
        })
    }

    fn place_asset<'a>(
        &'a self,
        id: &'a str,
        request: &'a PlaceRequest,
    ) -> Fut<'a, PlaceOutcome> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("asset id is required".into()));
            }
            if request.expected_version < 1 {
                return Err(AssetsError::Invalid(
                    "Refresh to load the current asset version.".into(),
                ));
            }
            if request.custodian_id.trim().is_empty() {
                return Err(AssetsError::Invalid("Choose a custodian.".into()));
            }
            if request.placement.trim().chars().count() < 2
                || request.placement.trim().chars().count() > 200
            {
                return Err(AssetsError::Invalid(
                    "Enter a placement between 2 and 200 characters.".into(),
                ));
            }
            if request.reason.trim().chars().count() < 3
                || request.reason.trim().chars().count() > 2000
            {
                return Err(AssetsError::Invalid(
                    "Enter a reason between 3 and 2000 characters.".into(),
                ));
            }
            if !valid_command_key(&request.idempotency_key) {
                return Err(AssetsError::Invalid(
                    "Use a valid command key for this action.".into(),
                ));
            }
            let body = format!(
                "{{\"id\":{},\"action\":\"place\",\"expectedVersion\":{},\"placement\":{},\"custodianId\":{},\"reason\":{}}}",
                quoted(id),
                request.expected_version,
                quoted(request.placement.trim()),
                quoted(request.custodian_id.trim()),
                quoted(request.reason.trim()),
            );
            let reply = self.post("/assets", &request.idempotency_key, &body)?;
            let data = data_of(&reply.body)?;
            let outcome = PlaceOutcome {
                id: req_text(&data, "id", "asset command")?,
                version: req_minor(&data, "version", "asset command")?,
                status: req_text(&data, "status", "asset command")?,
            };
            if outcome.id != id
                || request.expected_version.checked_add(1) != Some(outcome.version)
            {
                return Err(AssetsError::Unavailable("asset command receipt mismatch".into()));
            }
            Ok(outcome)
        })
    }

    fn request_retirement<'a>(
        &'a self,
        id: &'a str,
        request: &'a RetireRequest,
    ) -> Fut<'a, RetireOutcome> {
        Box::pin(async move { self.retire_post(id, "retire-request", request) })
    }

    fn approve_retirement<'a>(
        &'a self,
        id: &'a str,
        request: &'a RetireRequest,
    ) -> Fut<'a, RetireOutcome> {
        Box::pin(async move { self.retire_post(id, "retire-approve", request) })
    }

    fn record_condition<'a>(
        &'a self,
        id: &'a str,
        request: &'a ConditionRequest,
    ) -> Fut<'a, ConditionOutcome> {
        Box::pin(async move { self.condition_post(id, request) })
    }

    fn link_finance<'a>(
        &'a self,
        id: &'a str,
        request: &'a LinkFinanceRequest,
    ) -> Fut<'a, LinkFinanceOutcome> {
        Box::pin(async move { self.link_post(id, request) })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, WorkPage> {
        Box::pin(async move {
            let reply = self.get("/maintenance")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "work")?
                .iter()
                .map(work_of)
                .collect::<Result<Vec<Work>, AssetsError>>()?;
            Ok(WorkPage { items })
        })
    }

    fn get_work<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Work>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("work id is required".into()));
            }
            let suffix = format!("/maintenance?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["MAINTENANCE_WORK_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let work = work_of(row_of(&data, "work", "work")?)?;
            if work.id != id {
                return Err(AssetsError::Unavailable("work id mismatch".into()));
            }
            Ok(Some(work))
        })
    }
}
