use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub id: String,
    pub name: String,
    pub mode: String,
    pub output_product_id: String,
    pub batch_quantity_milli: i64,
    pub expected_yield_bps: i64,
    pub state: String,
    pub version: i64,
    pub line_count: usize,
    pub operation_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub id: String,
    pub specification_id: String,
    pub specification_version: i64,
    pub demand_quantity_milli: i64,
    pub due_date: String,
    pub capacity_minutes: i64,
    pub state: String,
    pub version: i64,
    pub shortage_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecPage {
    pub items: Vec<Spec>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioPage {
    pub items: Vec<Scenario>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManufacturingError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for ManufacturingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManufacturingError::Unauthorized => write!(f, "unauthorized"),
            ManufacturingError::NotFound => write!(f, "not found"),
            ManufacturingError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ManufacturingError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for ManufacturingError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ManufacturingError>> + Send + 'a>>;

pub trait ManufacturingPort: Send + Sync {
    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage>;
    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>>;
    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage>;
    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpManufacturingPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpManufacturingPort<T> {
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, ManufacturingError> {
        if self.slug.is_empty() {
            return Err(ManufacturingError::Invalid(
                "holding slug is required".into(),
            ));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ManufacturingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), ManufacturingError> {
        if id.is_empty() {
            return Err(ManufacturingError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(ManufacturingError::Invalid(
                "holding slug is required".into(),
            ));
        }
        Ok(())
    }
}

fn map_status(status: u16, body: &str) -> ManufacturingError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => ManufacturingError::Unauthorized,
        404 => ManufacturingError::NotFound,
        400 | 422 => ManufacturingError::Invalid(message),
        _ => ManufacturingError::Unavailable(message),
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

fn num_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn count_of(row: &Value, key: &str) -> usize {
    row.get(key)
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0)
}

fn spec_of(row: &Value) -> Option<Spec> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Spec {
        id,
        name: text_of(row, &["name"]),
        mode: text_of(row, &["mode"]),
        output_product_id: text_of(row, &["output_product_id", "outputProductId"]),
        batch_quantity_milli: num_of(row, &["batch_quantity_milli", "batchQuantityMilli"]),
        expected_yield_bps: num_of(row, &["expected_yield_bps", "expectedYieldBps"]),
        state: text_of(row, &["status", "state"]),
        version: num_of(row, &["version"]),
        line_count: count_of(row, "lines"),
        operation_count: count_of(row, "operations"),
    })
}

fn scenario_of(row: &Value) -> Option<Scenario> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Scenario {
        id,
        specification_id: text_of(row, &["specification_id", "specificationId"]),
        specification_version: num_of(row, &["specification_version", "specificationVersion"]),
        demand_quantity_milli: num_of(row, &["demand_quantity_milli", "demandQuantityMilli"]),
        due_date: text_of(row, &["due_date", "dueDate"]),
        capacity_minutes: num_of(row, &["capacity_minutes", "capacityMinutes"]),
        state: text_of(row, &["status", "state"]),
        version: num_of(row, &["version"]),
        shortage_count: count_of(row, "shortages"),
    })
}

fn data_of(body: &str) -> Result<Value, ManufacturingError> {
    let root: Value = serde_json::from_str(body)
        .map_err(|error| ManufacturingError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ManufacturingError::Unavailable("missing data envelope".into()))
}

impl<T: Transport + Send + Sync> ManufacturingPort for HttpManufacturingPort<T> {
    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
        Box::pin(async move {
            let reply = self.get("/manufacturing/specifications")?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("specifications")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(spec_of).collect())
                .unwrap_or_default();
            Ok(SpecPage { items })
        })
    }

    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>> {
        Box::pin(async move {
            self.check_record(id, "specification id is required")?;
            match self.list_specs().await {
                Ok(page) => Ok(page.items.into_iter().find(|spec| spec.id == id)),
                Err(ManufacturingError::NotFound) => Ok(None),
                Err(error) => Err(error),
            }
        })
    }

    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
        Box::pin(async move {
            let reply = self.get("/planning/workspace")?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("scenarios")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(scenario_of).collect())
                .unwrap_or_default();
            Ok(ScenarioPage { items })
        })
    }

    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>> {
        Box::pin(async move {
            self.check_record(id, "planning scenario id is required")?;
            match self.list_scenarios().await {
                Ok(page) => Ok(page.items.into_iter().find(|scenario| scenario.id == id)),
                Err(ManufacturingError::NotFound) => Ok(None),
                Err(error) => Err(error),
            }
        })
    }
}
