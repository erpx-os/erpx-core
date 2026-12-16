use std::fmt;
use std::future::Future;
use std::pin::Pin;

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
