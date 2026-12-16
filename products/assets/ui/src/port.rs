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

    fn get(&self, suffix: &str) -> Result<TransportResponse, AssetsError> {
        if self.slug.is_empty() {
            return Err(AssetsError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(AssetsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, AssetsError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(AssetsError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn map_status(status: u16, body: &str) -> AssetsError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => AssetsError::Unauthorized,
        404 => AssetsError::NotFound,
        400 | 422 => AssetsError::Invalid(message),
        _ => AssetsError::Unavailable(message),
    }
}

fn error_message(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("message")?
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

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn minor_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn asset_of(row: &Value) -> Option<Asset> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Asset {
        id,
        code: text_of(row, &["code"]),
        name: text_of(row, &["name"]),
        category: text_of(row, &["category"]),
        cost_minor: minor_of(row, &["cost_minor", "costMinor"]),
        currency: text_of(row, &["currency"]),
        condition: text_of(row, &["condition"]),
        state: text_of(row, &["lifecycle_status", "lifecycleStatus", "status", "state"]),
        placement: text_of(row, &["placement"]),
        custodian: text_of(row, &["custodian_name", "custodianName", "custodian_id", "custodianId"]),
    })
}

fn work_of(row: &Value) -> Option<Work> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Work {
        id,
        title: text_of(row, &["title"]),
        asset_code: text_of(row, &["asset_code", "assetCode"]),
        asset_name: text_of(row, &["asset_name", "assetName"]),
        priority: text_of(row, &["priority"]),
        state: text_of(row, &["status", "state"]),
        owner: text_of(row, &["owner_name", "ownerName", "owner_id", "ownerId"]),
        scheduled_at: row.get("scheduled_at").and_then(Value::as_i64),
    })
}

fn data_of(body: &str) -> Result<Value, AssetsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| AssetsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| AssetsError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

impl<T: Transport + Send + Sync> AssetsPort for HttpAssetsPort<T> {
    fn list_assets<'a>(&'a self) -> Fut<'a, AssetPage> {
        Box::pin(async move {
            let reply = self.get("/assets")?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(asset_of).collect())
                .unwrap_or_default();
            Ok(AssetPage { items })
        })
    }

    fn get_asset<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Asset>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("asset id is required".into()));
            }
            let suffix = format!("/assets?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(asset_of(nested(&data, "asset")))
        })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, WorkPage> {
        Box::pin(async move {
            let reply = self.get("/maintenance")?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(work_of).collect())
                .unwrap_or_default();
            Ok(WorkPage { items })
        })
    }

    fn get_work<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Work>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AssetsError::Invalid("work id is required".into()));
            }
            let suffix = format!("/maintenance?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(work_of(nested(&data, "work")))
        })
    }
}
