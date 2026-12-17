use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_message, escape};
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub read: bool,
    pub write: bool,
    pub review: bool,
    pub role: Option<String>,
}

impl Access {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn can_write(&self) -> bool {
        self.write
    }

    pub fn can_review(&self) -> bool {
        self.review
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecPage {
    pub items: Vec<Spec>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioPage {
    pub items: Vec<Scenario>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecLine {
    pub product_id: String,
    pub quantity: String,
    pub substitution_group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecOp {
    pub resource_id: String,
    pub name: String,
    pub setup_minutes: i64,
    pub run_minutes_per_batch: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateSpec {
    pub name: String,
    pub mode: String,
    pub output_product_id: String,
    pub batch_quantity: String,
    pub expected_yield_bps: i64,
    pub lines: Vec<SpecLine>,
    pub operations: Vec<SpecOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalculateScenario {
    pub warehouse_id: String,
    pub specification_id: String,
    pub specification_version: i64,
    pub demand_quantity: String,
    pub due_date: String,
    pub start_date: Option<String>,
    pub capacity_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalculateCommand {
    pub id: String,
    pub recommendation_id: String,
    pub status: String,
    pub version: i64,
    pub feasible_date: String,
    pub required_minutes: i64,
    pub shortage_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recommendation {
    pub id: String,
    pub scenario_id: String,
    pub scenario_version: i64,
    pub recommended_quantity_milli: i64,
    pub required_minutes: i64,
    pub feasible_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecommendationPage {
    pub items: Vec<Recommendation>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecommendationCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub order_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderEvent {
    pub id: String,
    pub order_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderEventPage {
    pub items: Vec<OrderEvent>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderCommand {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialAllocation {
    pub product_id: String,
    pub lot_id: String,
    pub quantity: String,
    pub balance_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputAllocation {
    pub quantity: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub expiry_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportOrder {
    pub output_quantity: String,
    pub scrap_quantity: String,
    pub labor_cost: String,
    pub overhead_cost: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteOperation {
    pub operation_id: String,
    pub labor_minutes: i64,
    pub machine_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManufacturingError {
    Unauthorized,
    Forbidden,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict(String),
}

impl fmt::Display for ManufacturingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManufacturingError::Unauthorized => write!(f, "unauthorized"),
            ManufacturingError::Forbidden => write!(f, "forbidden"),
            ManufacturingError::NotFound => write!(f, "not found"),
            ManufacturingError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ManufacturingError::Invalid(message) => write!(f, "invalid request: {message}"),
            ManufacturingError::Conflict(message) => write!(f, "conflict: {message}"),
        }
    }
}

impl std::error::Error for ManufacturingError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ManufacturingError>> + Send + 'a>>;

pub trait ManufacturingPort: Send + Sync {
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async { Ok(Access::none()) })
    }

    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage>;
    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>>;
    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage>;
    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>>;

    fn create_spec<'a>(&'a self, _input: &'a CreateSpec, _key: &'a str) -> Fut<'a, SpecCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "specification creation is unavailable here".to_owned(),
            ))
        })
    }

    fn review_spec<'a>(
        &'a self,
        _id: &'a str,
        _action: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, SpecCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "specification review is unavailable here".to_owned(),
            ))
        })
    }

    fn calculate_scenario<'a>(
        &'a self,
        _input: &'a CalculateScenario,
        _key: &'a str,
    ) -> Fut<'a, CalculateCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning scenario calculation is unavailable here".to_owned(),
            ))
        })
    }

    fn cancel_scenario<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ScenarioCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "planning scenario cancellation is unavailable here".to_owned(),
            ))
        })
    }

    fn list_recommendations<'a>(&'a self) -> Fut<'a, RecommendationPage> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "recommendation read is unavailable here".to_owned(),
            ))
        })
    }

    fn list_scenario_recommendations<'a>(
        &'a self,
        _scenario_id: &'a str,
    ) -> Fut<'a, RecommendationPage> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "recommendation read is unavailable here".to_owned(),
            ))
        })
    }

    fn get_recommendation<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Recommendation>> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "recommendation read is unavailable here".to_owned(),
            ))
        })
    }

    fn review_recommendation<'a>(
        &'a self,
        _id: &'a str,
        _action: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, RecommendationCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "recommendation review is unavailable here".to_owned(),
            ))
        })
    }

    fn list_order_events<'a>(&'a self, _order_id: &'a str) -> Fut<'a, OrderEventPage> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "production progress read is unavailable here".to_owned(),
            ))
        })
    }

    fn cancel_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order cancellation is unavailable here".to_owned(),
            ))
        })
    }

    fn scrap_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order scrap is unavailable here".to_owned(),
            ))
        })
    }

    fn reserve_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _expires_at: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order reservation is unavailable here".to_owned(),
            ))
        })
    }

    fn issue_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _allocations: &'a [MaterialAllocation],
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order issue is unavailable here".to_owned(),
            ))
        })
    }

    fn report_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _report: &'a ReportOrder,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order output report is unavailable here".to_owned(),
            ))
        })
    }

    fn pass_qc_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _allocations: &'a [OutputAllocation],
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order QC pass is unavailable here".to_owned(),
            ))
        })
    }

    fn fail_qc_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order QC fail is unavailable here".to_owned(),
            ))
        })
    }

    fn rework_order<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order rework is unavailable here".to_owned(),
            ))
        })
    }

    fn complete_order_operation<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _entry_date: Option<&'a str>,
        _operation: &'a CompleteOperation,
        _key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async {
            Err(ManufacturingError::Invalid(
                "work order operation completion is unavailable here".to_owned(),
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

pub struct HttpManufacturingPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
    seen: std::sync::Mutex<Access>,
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
            seen: std::sync::Mutex::new(Access::none()),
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
            self.store_access(&reply.body);
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post(
        &self,
        suffix: &str,
        key: &str,
        body: &Value,
    ) -> Result<TransportResponse, ManufacturingError> {
        if self.slug.is_empty() {
            return Err(ManufacturingError::Invalid(
                "holding slug is required".into(),
            ));
        }
        check_key(key)?;
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let text = serde_json::to_string(body)
            .map_err(|error| ManufacturingError::Unavailable(error.to_string()))?;
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, &text)
            .map_err(ManufacturingError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            self.store_access(&reply.body);
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn store_access(&self, body: &str) {
        if let Some(found) = access_of_body(body) {
            if let Ok(mut slot) = self.seen.lock() {
                *slot = found;
            }
        }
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

fn check_key(key: &str) -> Result<(), ManufacturingError> {
    let valid = (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte));
    if valid {
        Ok(())
    } else {
        Err(ManufacturingError::Invalid(
            "Use a valid Idempotency-Key for this action.".to_owned(),
        ))
    }
}

fn map_status(status: u16, body: &str) -> ManufacturingError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 => ManufacturingError::Unauthorized,
        403 => ManufacturingError::Forbidden,
        404 => ManufacturingError::NotFound,
        409 => ManufacturingError::Conflict(message),
        400 | 422 => ManufacturingError::Invalid(message),
        _ => ManufacturingError::Unavailable(message),
    }
}

fn text_req(row: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(value) = row.get(*key) {
            return value.as_str().map(str::to_owned);
        }
    }
    None
}

fn num_req(row: &Value, keys: &[&str]) -> Option<i64> {
    for key in keys {
        if let Some(value) = row.get(*key) {
            return value.as_i64();
        }
    }
    None
}

fn count_req(row: &Value, key: &str) -> Option<usize> {
    row.get(key)?.as_array().map(Vec::len)
}

fn spec_of(row: &Value) -> Option<Spec> {
    Some(Spec {
        id: row.get("id")?.as_str()?.to_owned(),
        name: text_req(row, &["name"])?,
        mode: text_req(row, &["mode"])?,
        output_product_id: text_req(row, &["output_product_id", "outputProductId"])?,
        batch_quantity_milli: num_req(row, &["batch_quantity_milli", "batchQuantityMilli"])?,
        expected_yield_bps: num_req(row, &["expected_yield_bps", "expectedYieldBps"])?,
        state: text_req(row, &["status", "state"])?,
        version: num_req(row, &["version"])?,
        line_count: count_req(row, "lines")?,
        operation_count: count_req(row, "operations")?,
    })
}

fn scenario_of(row: &Value) -> Option<Scenario> {
    Some(Scenario {
        id: row.get("id")?.as_str()?.to_owned(),
        specification_id: text_req(row, &["specification_id", "specificationId"])?,
        specification_version: num_req(row, &["specification_version", "specificationVersion"])?,
        demand_quantity_milli: num_req(row, &["demand_quantity_milli", "demandQuantityMilli"])?,
        due_date: text_req(row, &["due_date", "dueDate"])?,
        capacity_minutes: num_req(row, &["capacity_minutes", "capacityMinutes"])?,
        state: text_req(row, &["status", "state"])?,
        version: num_req(row, &["version"])?,
        shortage_count: count_req(row, "shortages")?,
    })
}

fn recommendation_of(row: &Value) -> Option<Recommendation> {
    Some(Recommendation {
        id: row.get("id")?.as_str()?.to_owned(),
        scenario_id: text_req(row, &["scenario_id", "scenarioId"])?,
        scenario_version: num_req(row, &["scenario_version", "scenarioVersion"])?,
        recommended_quantity_milli: num_req(
            row,
            &["recommended_quantity_milli", "recommendedQuantityMilli"],
        )?,
        required_minutes: num_req(row, &["required_minutes", "requiredMinutes"])?,
        feasible_date: text_req(row, &["feasible_date", "feasibleDate"])?,
        state: text_req(row, &["status", "state"])?,
        version: num_req(row, &["version"])?,
    })
}

fn rows_of<'a>(
    value: Option<&'a Value>,
    label: &str,
) -> Result<&'a Vec<Value>, ManufacturingError> {
    value
        .and_then(Value::as_array)
        .ok_or_else(|| ManufacturingError::Unavailable(format!("missing {label} list")))
}

fn specs_of(rows: &[Value]) -> Result<Vec<Spec>, ManufacturingError> {
    rows.iter()
        .map(|row| {
            spec_of(row)
                .ok_or_else(|| ManufacturingError::Unavailable("malformed specification row".to_owned()))
        })
        .collect()
}

fn scenarios_of(rows: &[Value]) -> Result<Vec<Scenario>, ManufacturingError> {
    rows.iter()
        .map(|row| {
            scenario_of(row)
                .ok_or_else(|| ManufacturingError::Unavailable("malformed scenario row".to_owned()))
        })
        .collect()
}

fn recommendations_of(rows: &[Value]) -> Result<Vec<Recommendation>, ManufacturingError> {
    rows.iter()
        .map(|row| {
            recommendation_of(row).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed recommendation row".to_owned())
            })
        })
        .collect()
}

fn one_spec(items: Vec<Spec>, id: &str) -> Result<Option<Spec>, ManufacturingError> {
    if items.len() != 1 {
        return Err(ManufacturingError::Unavailable(
            "malformed specification record".to_owned(),
        ));
    }
    let spec = items.into_iter().next().expect("one item");
    if spec.id != id {
        return Err(ManufacturingError::Unavailable(
            "specification id mismatch".to_owned(),
        ));
    }
    Ok(Some(spec))
}

fn one_scenario(items: Vec<Scenario>, id: &str) -> Result<Option<Scenario>, ManufacturingError> {
    if items.len() != 1 {
        return Err(ManufacturingError::Unavailable(
            "malformed planning scenario record".to_owned(),
        ));
    }
    let scenario = items.into_iter().next().expect("one item");
    if scenario.id != id {
        return Err(ManufacturingError::Unavailable(
            "planning scenario id mismatch".to_owned(),
        ));
    }
    Ok(Some(scenario))
}

fn one_recommendation(
    items: Vec<Recommendation>,
    id: &str,
) -> Result<Option<Recommendation>, ManufacturingError> {
    if items.len() != 1 {
        return Err(ManufacturingError::Unavailable(
            "malformed recommendation record".to_owned(),
        ));
    }
    let recommendation = items.into_iter().next().expect("one item");
    if recommendation.id != id {
        return Err(ManufacturingError::Unavailable(
            "recommendation id mismatch".to_owned(),
        ));
    }
    Ok(Some(recommendation))
}

fn rec_command_of(body: &str) -> Result<RecommendationCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed =
        || ManufacturingError::Unavailable("malformed recommendation command result".to_owned());
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?
        .to_owned();
    let status = data
        .get("status")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?
        .to_owned();
    let version = data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?;
    let order_raw = data
        .get("orderId")
        .or_else(|| data.get("order_id"))
        .ok_or_else(malformed)?;
    let order_id = match order_raw {
        Value::Null => None,
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        _ => return Err(malformed()),
    };
    if (status == "approved") != order_id.is_some() {
        return Err(malformed());
    }
    Ok(RecommendationCommand {
        id,
        status,
        version,
        order_id,
    })
}

fn command_of(body: &str) -> Result<SpecCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed = || ManufacturingError::Unavailable("malformed specification command result".to_owned());
    Ok(SpecCommand {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        status: data
            .get("status")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        version: data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?,
    })
}

fn calculate_of(body: &str) -> Result<CalculateCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed = || ManufacturingError::Unavailable("malformed planning command result".to_owned());
    Ok(CalculateCommand {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        recommendation_id: data
            .get("recommendationId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        status: data
            .get("status")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        version: data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?,
        feasible_date: data
            .get("feasibleDate")
            .and_then(Value::as_str)
            .ok_or_else(malformed)?
            .to_owned(),
        required_minutes: data
            .get("requiredMinutes")
            .and_then(Value::as_i64)
            .ok_or_else(malformed)?,
        shortage_count: data
            .get("shortages")
            .and_then(Value::as_array)
            .map(Vec::len)
            .ok_or_else(malformed)?,
    })
}

fn scenario_command_of(body: &str) -> Result<ScenarioCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed = || ManufacturingError::Unavailable("malformed planning command result".to_owned());
    Ok(ScenarioCommand {
        id: data
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        status: data
            .get("status")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?
            .to_owned(),
        version: data.get("version").and_then(Value::as_i64).ok_or_else(malformed)?,
    })
}

fn order_event_of(row: &Value) -> Option<OrderEvent> {
    Some(OrderEvent {
        id: row.get("id")?.as_str()?.to_owned(),
        order_id: row.get("order_id")?.as_str()?.to_owned(),
        version: row.get("version")?.as_i64()?,
        action: row.get("action")?.as_str()?.to_owned(),
        actor_id: row.get("actor_id")?.as_str()?.to_owned(),
        reason: row.get("reason")?.as_str()?.to_owned(),
        status: row.get("status")?.as_str()?.to_owned(),
        created_at: row.get("created_at")?.as_i64()?,
    })
}

fn order_events_of(rows: &[Value]) -> Result<Vec<OrderEvent>, ManufacturingError> {
    rows.iter()
        .map(|row| {
            order_event_of(row).ok_or_else(|| {
                ManufacturingError::Unavailable("malformed production event row".to_owned())
            })
        })
        .collect()
}

fn order_command_of(body: &str) -> Result<OrderCommand, ManufacturingError> {
    let data = data_of(body)?;
    let malformed =
        || ManufacturingError::Unavailable("malformed work order command result".to_owned());
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?
        .to_owned();
    let status = data
        .get("status")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?
        .to_owned();
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(malformed)?;
    let journal_raw = data.get("journalId").ok_or_else(malformed)?;
    let journal_id = match journal_raw {
        Value::Null => None,
        Value::String(value) if !value.is_empty() => Some(value.clone()),
        _ => return Err(malformed()),
    };
    Ok(OrderCommand {
        id,
        status,
        version,
        journal_id,
    })
}

fn bound_order_command(
    body: &str,
    id: &str,
    expected_version: i64,
    journal_expected: bool,
) -> Result<OrderCommand, ManufacturingError> {
    let command = bound_order_status(body, id, expected_version, "cancelled")?;
    let journal_ok = journal_expected || command.journal_id.is_none();
    if !journal_ok {
        return Err(ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned(),
        ));
    }
    Ok(command)
}

fn bound_order_status(
    body: &str,
    id: &str,
    expected_version: i64,
    status: &str,
) -> Result<OrderCommand, ManufacturingError> {
    let command = order_command_of(body)?;
    let version_ok = expected_version.checked_add(1) == Some(command.version);
    if command.id != id || !version_ok || command.status != status {
        return Err(ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned(),
        ));
    }
    Ok(command)
}

fn order_common(
    id: &str,
    expected_version: i64,
    reason: &str,
    entry_date: Option<&str>,
) -> Result<Option<String>, ManufacturingError> {
    if id.trim().is_empty() || id.len() > 180 {
        return Err(ManufacturingError::Invalid(
            "work order id is required".to_owned(),
        ));
    }
    if expected_version < 1 {
        return Err(ManufacturingError::Invalid(
            "reload the work order before continuing".to_owned(),
        ));
    }
    if !reason_ok(reason) {
        return Err(ManufacturingError::Invalid(
            "give a reason of at least 3 characters".to_owned(),
        ));
    }
    match entry_date {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if valid_entry_date(trimmed) {
                Ok(Some(trimmed.to_owned()))
            } else {
                Err(ManufacturingError::Invalid(
                    "use a valid entry date such as 2026-12-31".to_owned(),
                ))
            }
        }
    }
}

fn valid_entry_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| {
        value[range].bytes().all(|byte| byte.is_ascii_digit())
    };
    if !(digits(0..4) && digits(5..7) && digits(8..10)) {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i64>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<i64>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<i64>() else {
        return false;
    };
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if leap {
                29
            } else {
                28
            }
        }
    };
    (1..=days).contains(&day)
}

fn decimal_ok(text: &str, places: usize, allow_zero: bool) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 30 {
        return false;
    }
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > places
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    allow_zero || trimmed.bytes().any(|byte| (b'1'..=b'9').contains(&byte))
}

fn clean_alloc_id(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 180
        && trimmed
            .chars()
            .all(|ch| !ch.is_control() && !ch.is_whitespace())
}

fn check_material_allocations(
    allocations: &[MaterialAllocation],
) -> Result<(), ManufacturingError> {
    if allocations.len() > 500 {
        return Err(ManufacturingError::Invalid(
            "select at most five hundred material lots".to_owned(),
        ));
    }
    for allocation in allocations {
        if !clean_alloc_id(&allocation.product_id)
            || !clean_alloc_id(&allocation.lot_id)
            || !decimal_ok(&allocation.quantity, 3, false)
            || allocation.balance_version < 1
        {
            return Err(ManufacturingError::Invalid(
                "give each material lot a product, lot, positive quantity and current balance version"
                    .to_owned(),
            ));
        }
    }
    Ok(())
}

fn check_output_allocations(
    allocations: &[OutputAllocation],
) -> Result<(), ManufacturingError> {
    if allocations.len() > 500 {
        return Err(ManufacturingError::Invalid(
            "select at most five hundred output lots".to_owned(),
        ));
    }
    for allocation in allocations {
        let identity_ok = [&allocation.lot_code, &allocation.serial_number]
            .iter()
            .all(|identity| match identity {
                None => true,
                Some(text) => {
                    let trimmed = text.trim();
                    (1..=120).contains(&trimmed.chars().count())
                }
            });
        let expiry_ok = match &allocation.expiry_date {
            None => true,
            Some(text) => valid_entry_date(text.trim()),
        };
        if !decimal_ok(&allocation.quantity, 3, false) || !identity_ok || !expiry_ok {
            return Err(ManufacturingError::Invalid(
                "give each output lot a positive quantity and a valid lot identity and expiry"
                    .to_owned(),
            ));
        }
    }
    Ok(())
}

fn production_body(
    id: &str,
    action: &str,
    expected_version: i64,
    reason: &str,
    entry_date: Option<String>,
) -> Value {
    let mut body = serde_json::json!({
        "entity": "order",
        "id": id,
        "action": action,
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    });
    if let Some(entry) = entry_date {
        body["entryDate"] = Value::String(entry);
    }
    body
}

fn reason_ok(reason: &str) -> bool {
    let trimmed = reason.trim();
    (3..=3000).contains(&trimmed.chars().count())
        && trimmed.len() <= 3000
        && !trimmed.chars().any(char::is_control)
}

fn access_of_body(body: &str) -> Option<Access> {
    let root: Value = serde_json::from_str(body).ok()?;
    let context = root.get("context")?;
    let permissions = context.get("permissions")?.as_array()?;
    let has = |name: &str| permissions.iter().any(|item| item.as_str() == Some(name));
    Some(Access {
        read: has("records.read"),
        write: has("records.write"),
        review: has("records.review"),
        role: context
            .get("role")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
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
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async move {
            Ok(self
                .seen
                .lock()
                .map(|slot| slot.clone())
                .unwrap_or_default())
        })
    }

    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
        Box::pin(async move {
            let reply = self.get("/manufacturing/specifications")?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let items = specs_of(rows_of(data.get("specifications"), "specifications")?)?;
            Ok(SpecPage { items, access })
        })
    }

    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>> {
        Box::pin(async move {
            self.check_record(id, "specification id is required")?;
            let suffix = format!("/manufacturing/specifications?specification={}", escape(id));
            let reply = match self.get(&suffix) {
                Ok(reply) => reply,
                Err(ManufacturingError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let data = data_of(&reply.body)?;
            let items = specs_of(rows_of(data.get("specifications"), "specifications")?)?;
            one_spec(items, id)
        })
    }

    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
        Box::pin(async move {
            let reply = self.get("/planning/workspace")?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let items = scenarios_of(rows_of(data.get("scenarios"), "scenarios")?)?;
            Ok(ScenarioPage { items, access })
        })
    }

    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>> {
        Box::pin(async move {
            self.check_record(id, "planning scenario id is required")?;
            let suffix = format!("/planning/workspace?scenario={}", escape(id));
            let reply = match self.get(&suffix) {
                Ok(reply) => reply,
                Err(ManufacturingError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let data = data_of(&reply.body)?;
            let items = scenarios_of(rows_of(data.get("scenarios"), "scenarios")?)?;
            one_scenario(items, id)
        })
    }

    fn create_spec<'a>(&'a self, input: &'a CreateSpec, key: &'a str) -> Fut<'a, SpecCommand> {
        Box::pin(async move {
            check_key(key)?;
            let lines: Vec<Value> = input
                .lines
                .iter()
                .map(|line| {
                    let mut row = serde_json::json!({
                        "productId": line.product_id,
                        "quantity": line.quantity,
                    });
                    if let Some(group) = &line.substitution_group {
                        row["substitutionGroup"] = Value::String(group.clone());
                    }
                    row
                })
                .collect();
            let operations: Vec<Value> = input
                .operations
                .iter()
                .map(|operation| {
                    serde_json::json!({
                        "resourceId": operation.resource_id,
                        "name": operation.name,
                        "setupMinutes": operation.setup_minutes,
                        "runMinutesPerBatch": operation.run_minutes_per_batch,
                    })
                })
                .collect();
            let body = serde_json::json!({
                "name": input.name,
                "mode": input.mode,
                "outputProductId": input.output_product_id,
                "batchQuantity": input.batch_quantity,
                "expectedYieldBps": input.expected_yield_bps,
                "lines": lines,
                "operations": operations,
            });
            let reply = self.post("/manufacturing/specifications", key, &body)?;
            command_of(&reply.body)
        })
    }

    fn review_spec<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, SpecCommand> {
        Box::pin(async move {
            self.check_record(id, "specification id is required")?;
            check_key(key)?;
            if !matches!(action, "approve" | "reject" | "retire") {
                return Err(ManufacturingError::Invalid(
                    "choose approve, reject or retire".to_owned(),
                ));
            }
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the specification before reviewing".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a review reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "action": action,
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/manufacturing/specifications/{}", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            command_of(&reply.body)
        })
    }

    fn calculate_scenario<'a>(
        &'a self,
        input: &'a CalculateScenario,
        key: &'a str,
    ) -> Fut<'a, CalculateCommand> {
        Box::pin(async move {
            check_key(key)?;
            if input.warehouse_id.trim().is_empty() {
                return Err(ManufacturingError::Invalid(
                    "warehouse id is required".to_owned(),
                ));
            }
            if input.specification_id.trim().is_empty() {
                return Err(ManufacturingError::Invalid(
                    "specification id is required".to_owned(),
                ));
            }
            if input.specification_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the approved specification before calculating".to_owned(),
                ));
            }
            if input.demand_quantity.trim().is_empty() {
                return Err(ManufacturingError::Invalid(
                    "demand quantity is required".to_owned(),
                ));
            }
            if input.due_date.trim().is_empty() {
                return Err(ManufacturingError::Invalid("due date is required".to_owned()));
            }
            if input.capacity_minutes < 0 {
                return Err(ManufacturingError::Invalid(
                    "capacity minutes must be zero or more".to_owned(),
                ));
            }
            let mut body = serde_json::json!({
                "warehouseId": input.warehouse_id,
                "specificationId": input.specification_id,
                "specificationVersion": input.specification_version,
                "demandQuantity": input.demand_quantity,
                "dueDate": input.due_date,
                "capacityMinutes": input.capacity_minutes,
            });
            if let Some(start) = &input.start_date {
                body["startDate"] = Value::String(start.clone());
            }
            let reply = self.post("/planning/scenarios", key, &body)?;
            calculate_of(&reply.body)
        })
    }

    fn cancel_scenario<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ScenarioCommand> {
        Box::pin(async move {
            self.check_record(id, "planning scenario id is required")?;
            check_key(key)?;
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the planning scenario before cancelling".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a cancellation reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "action": "cancel",
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/planning/scenarios/{}", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            scenario_command_of(&reply.body)
        })
    }

    fn list_recommendations<'a>(&'a self) -> Fut<'a, RecommendationPage> {
        Box::pin(async move {
            let reply = self.get("/planning/workspace")?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let items = recommendations_of(rows_of(data.get("recommendations"), "recommendations")?)?;
            Ok(RecommendationPage { items, access })
        })
    }

    fn list_scenario_recommendations<'a>(
        &'a self,
        scenario_id: &'a str,
    ) -> Fut<'a, RecommendationPage> {
        Box::pin(async move {
            self.check_record(scenario_id, "planning scenario id is required")?;
            let suffix = format!("/planning/workspace?scenario={}", escape(scenario_id));
            let reply = self.get(&suffix)?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let items =
                recommendations_of(rows_of(data.get("recommendations"), "recommendations")?)?;
            if items.iter().any(|rec| rec.scenario_id != scenario_id) {
                return Err(ManufacturingError::Unavailable(
                    "recommendation scenario mismatch".to_owned(),
                ));
            }
            Ok(RecommendationPage { items, access })
        })
    }

    fn get_recommendation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Recommendation>> {
        Box::pin(async move {
            self.check_record(id, "recommendation id is required")?;
            let suffix = format!("/planning/workspace?recommendation={}", escape(id));
            let reply = match self.get(&suffix) {
                Ok(reply) => reply,
                Err(ManufacturingError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let data = data_of(&reply.body)?;
            let items =
                recommendations_of(rows_of(data.get("recommendations"), "recommendations")?)?;
            one_recommendation(items, id)
        })
    }

    fn review_recommendation<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RecommendationCommand> {
        Box::pin(async move {
            self.check_record(id, "recommendation id is required")?;
            check_key(key)?;
            if !matches!(action, "approve" | "reject") {
                return Err(ManufacturingError::Invalid(
                    "choose approve or reject".to_owned(),
                ));
            }
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the recommendation before reviewing".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a review reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "action": action,
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/planning/recommendations/{}", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            rec_command_of(&reply.body)
        })
    }

    fn list_order_events<'a>(&'a self, order_id: &'a str) -> Fut<'a, OrderEventPage> {
        Box::pin(async move {
            self.check_record(order_id, "work order id is required")?;
            let suffix = format!("/production/orders/{}/events", escape(order_id));
            let reply = self.get(&suffix)?;
            let access = access_of_body(&reply.body).unwrap_or_default();
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| ManufacturingError::Unavailable("missing events list".to_owned()))?;
            let items = order_events_of(rows)?;
            if items.iter().any(|event| event.order_id != order_id) {
                return Err(ManufacturingError::Unavailable(
                    "production event order mismatch".to_owned(),
                ));
            }
            Ok(OrderEventPage { items, access })
        })
    }

    fn cancel_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.check_record(id, "work order id is required")?;
            check_key(key)?;
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the work order before cancelling".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a cancellation reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/manufacturing/orders/{}/cancel", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            bound_order_command(&reply.body, id, expected_version, false)
        })
    }

    fn scrap_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            self.check_record(id, "work order id is required")?;
            check_key(key)?;
            if expected_version < 1 {
                return Err(ManufacturingError::Invalid(
                    "reload the work order before scrapping".to_owned(),
                ));
            }
            if !reason_ok(reason) {
                return Err(ManufacturingError::Invalid(
                    "give a scrap reason of at least 3 characters".to_owned(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason.trim(),
            });
            let suffix = format!("/manufacturing/orders/{}/scrap", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            bound_order_command(&reply.body, id, expected_version, true)
        })
    }

    fn reserve_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        expires_at: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            if expires_at < 1 {
                return Err(ManufacturingError::Invalid(
                    "give a future reservation expiry".to_owned(),
                ));
            }
            let mut body = production_body(id, "reserve", expected_version, reason, entry);
            body["expiresAt"] = Value::from(expires_at);
            let reply = self.post("/production", key, &body)?;
            bound_order_status(&reply.body, id, expected_version, "reserved")
        })
    }

    fn issue_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [MaterialAllocation],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            check_material_allocations(allocations)?;
            let mut body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason.trim(),
                "materialLotAllocations": allocations
                    .iter()
                    .map(|allocation| {
                        serde_json::json!({
                            "productId": allocation.product_id.trim(),
                            "lotId": allocation.lot_id.trim(),
                            "quantity": allocation.quantity.trim(),
                            "balanceVersion": allocation.balance_version,
                        })
                    })
                    .collect::<Vec<Value>>(),
            });
            if let Some(entry) = entry {
                body["entryDate"] = Value::String(entry);
            }
            let suffix = format!("/manufacturing/orders/{}/issue", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            bound_order_status(&reply.body, id, expected_version, "in_progress")
        })
    }

    fn report_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        report: &'a ReportOrder,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            if !decimal_ok(&report.output_quantity, 3, false)
                || !decimal_ok(&report.scrap_quantity, 3, true)
                || !decimal_ok(&report.labor_cost, 2, true)
                || !decimal_ok(&report.overhead_cost, 2, true)
            {
                return Err(ManufacturingError::Invalid(
                    "report a positive output quantity and valid scrap and costs".to_owned(),
                ));
            }
            let mut body = production_body(id, "report", expected_version, reason, entry);
            body["outputQuantity"] = Value::String(report.output_quantity.trim().to_owned());
            body["scrapQuantity"] = Value::String(report.scrap_quantity.trim().to_owned());
            body["laborCost"] = Value::String(report.labor_cost.trim().to_owned());
            body["overheadCost"] = Value::String(report.overhead_cost.trim().to_owned());
            let reply = self.post("/production", key, &body)?;
            bound_order_status(&reply.body, id, expected_version, "awaiting_qc")
        })
    }

    fn pass_qc_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        allocations: &'a [OutputAllocation],
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            check_output_allocations(allocations)?;
            let mut body = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason.trim(),
                "outputLotAllocations": allocations
                    .iter()
                    .map(|allocation| {
                        let mut row = serde_json::json!({
                            "quantity": allocation.quantity.trim(),
                        });
                        if let Some(lot_code) = &allocation.lot_code {
                            row["lotCode"] = Value::String(lot_code.trim().to_owned());
                        }
                        if let Some(serial) = &allocation.serial_number {
                            row["serialNumber"] = Value::String(serial.trim().to_owned());
                        }
                        if let Some(expiry) = &allocation.expiry_date {
                            row["expiryDate"] = Value::String(expiry.trim().to_owned());
                        }
                        row
                    })
                    .collect::<Vec<Value>>(),
            });
            if let Some(entry) = entry {
                body["entryDate"] = Value::String(entry);
            }
            let suffix = format!("/manufacturing/orders/{}/pass-qc", escape(id));
            let reply = self.post(&suffix, key, &body)?;
            bound_order_status(&reply.body, id, expected_version, "completed")
        })
    }

    fn fail_qc_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            let body = production_body(id, "fail-qc", expected_version, reason, entry);
            let reply = self.post("/production", key, &body)?;
            bound_order_status(&reply.body, id, expected_version, "qc_failed")
        })
    }

    fn rework_order<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            let body = production_body(id, "rework", expected_version, reason, entry);
            let reply = self.post("/production", key, &body)?;
            bound_order_status(&reply.body, id, expected_version, "in_progress")
        })
    }

    fn complete_order_operation<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        entry_date: Option<&'a str>,
        operation: &'a CompleteOperation,
        key: &'a str,
    ) -> Fut<'a, OrderCommand> {
        Box::pin(async move {
            check_key(key)?;
            let entry = order_common(id, expected_version, reason, entry_date)?;
            if !clean_alloc_id(&operation.operation_id)
                || operation.labor_minutes < 0
                || operation.machine_minutes < 0
            {
                return Err(ManufacturingError::Invalid(
                    "give the routing operation and nonnegative labor and machine minutes"
                        .to_owned(),
                ));
            }
            let mut body =
                production_body(id, "complete-operation", expected_version, reason, entry);
            body["operationId"] = Value::String(operation.operation_id.trim().to_owned());
            body["laborMinutes"] = Value::from(operation.labor_minutes);
            body["machineMinutes"] = Value::from(operation.machine_minutes);
            let reply = self.post("/production", key, &body)?;
            bound_order_status(&reply.body, id, expected_version, "in_progress")
        })
    }
}
