use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineItem {
    pub id: String,
    pub source_id: String,
    pub source_type: String,
    pub title: String,
    pub status: String,
    pub version: i64,
    pub at: i64,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub id: String,
    pub number: String,
    pub kind: String,
    pub state: String,
    pub due_date: String,
    pub currency: String,
    pub shared_files: usize,
    pub binding_version: i64,
    pub order_id: String,
    pub actions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerPage {
    pub items: Vec<Customer>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelinePage {
    pub customer: Customer,
    pub items: Vec<TimelineItem>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineDetail {
    pub customer: Customer,
    pub items: Vec<TimelineItem>,
    pub has_more: bool,
    pub coverage: Vec<String>,
    pub limitations: String,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocPage {
    pub items: Vec<Doc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AckOutcome {
    pub id: String,
    pub binding_id: String,
    pub order_id: String,
    pub action: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomerError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict(String),
}

impl fmt::Display for CustomerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CustomerError::Unauthorized => write!(f, "unauthorized"),
            CustomerError::NotFound => write!(f, "not found"),
            CustomerError::Unavailable(message) => write!(f, "unavailable: {message}"),
            CustomerError::Invalid(message) => write!(f, "invalid request: {message}"),
            CustomerError::Conflict(message) => write!(f, "conflict: {message}"),
        }
    }
}

impl std::error::Error for CustomerError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, CustomerError>> + Send + 'a>>;

pub trait CustomerPort: Send + Sync {
    fn list_customers<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, CustomerPage>;
    fn get_customer<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TimelinePage>>;
    fn get_customer_page<'a>(
        &'a self,
        id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>> {
        Box::pin(async move {
            let _ = cursor;
            Ok(self.get_customer(id).await?.map(|page| TimelineDetail {
                customer: page.customer,
                items: page.items,
                has_more: page.next_cursor.is_some(),
                coverage: Vec::new(),
                limitations: String::new(),
                next_cursor: page.next_cursor,
            }))
        })
    }
    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage>;
    fn get_doc<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>>;
    fn acknowledge_delivery<'a>(&'a self, doc: &'a Doc, key: &'a str) -> Fut<'a, AckOutcome> {
        let _ = (doc, key);
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Delivery acknowledgement is not available for this document.".into(),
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

pub struct HttpCustomerPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpCustomerPort<T> {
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

    fn check(&self, id: &str, message: &str) -> Result<(), CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        if id.is_empty() {
            return Err(CustomerError::Invalid(message.into()));
        }
        Ok(())
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, CustomerError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(CustomerError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn post_command(
        &self,
        suffix: &str,
        key: &str,
        body: &str,
    ) -> Result<TransportResponse, CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        let mut headers: Vec<(String, String)> = Vec::new();
        let mut seen_origin = false;
        for (name, value) in self.send_headers() {
            if name.eq_ignore_ascii_case("content-type") {
                continue;
            }
            if name.eq_ignore_ascii_case("origin") {
                if seen_origin {
                    continue;
                }
                seen_origin = true;
            }
            headers.push((name, value));
        }
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_command_status(reply.status, &reply.body))
    }
}

fn map_status(status: u16, body: &str) -> CustomerError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => CustomerError::Unauthorized,
        404 => CustomerError::NotFound,
        400 | 422 => CustomerError::Invalid(message),
        _ => CustomerError::Unavailable(message),
    }
}

fn map_command_status(status: u16, body: &str) -> CustomerError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => CustomerError::Unauthorized,
        404 => CustomerError::NotFound,
        409 => CustomerError::Conflict(message),
        400 | 422 => CustomerError::Invalid(message),
        _ => CustomerError::Unavailable(message),
    }
}

fn valid_ack_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

fn ack_outcome_of(data: &Value, binding_id: &str) -> Result<AckOutcome, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid portal acknowledgement".into());
    let text = |keys: &[&str]| -> Result<String, CustomerError> {
        let value = text_of(data, keys);
        if value.is_empty() {
            Err(bad())
        } else {
            Ok(value)
        }
    };
    let created_at = data
        .get("createdAt")
        .or_else(|| data.get("created_at"))
        .and_then(Value::as_i64)
        .ok_or_else(bad)?;
    let outcome = AckOutcome {
        id: text(&["id"])?,
        binding_id: text(&["bindingId", "binding_id"])?,
        order_id: text(&["orderId", "order_id"])?,
        action: text(&["action"])?,
        status: text(&["status"])?,
        created_at,
    };
    if outcome.binding_id != binding_id || outcome.action != "acknowledge_delivery" {
        return Err(bad());
    }
    Ok(outcome)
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

fn customer_of(row: &Value) -> Option<Customer> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Customer {
        id,
        name: text_of(row, &["name"]),
        code: text_of(row, &["code"]),
    })
}

fn item_of(row: &Value) -> Option<TimelineItem> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(TimelineItem {
        id,
        source_id: text_of(row, &["source_id", "sourceId"]),
        source_type: text_of(row, &["source_type", "sourceType"]),
        title: text_of(row, &["title"]),
        status: text_of(row, &["status"]),
        version: num_of(row, &["version"]),
        at: num_of(row, &["at"]),
        href: text_of(row, &["href"]),
    })
}

fn actions_of(row: &Value) -> Option<Vec<String>> {
    match row.get("actions") {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(entries)) => {
            let mut actions = Vec::new();
            for entry in entries {
                if let Some(action) = entry.as_str() {
                    actions.push(action.to_owned());
                } else if let Some(action) = entry.get("action").and_then(Value::as_str) {
                    actions.push(action.to_owned());
                } else {
                    return None;
                }
            }
            Some(actions)
        }
        Some(_) => None,
    }
}

fn doc_of(row: &Value) -> Option<Doc> {
    let id = text_of(row, &["binding_id", "bindingId", "id"]);
    if id.is_empty() {
        return None;
    }
    let shared_files = row
        .get("shared_files")
        .or_else(|| row.get("sharedFiles"))
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    Some(Doc {
        id,
        number: text_of(row, &["number"]),
        kind: text_of(row, &["kind"]),
        state: text_of(row, &["state", "status"]),
        due_date: text_of(row, &["due_date", "dueDate"]),
        currency: text_of(row, &["currency"]),
        shared_files,
        binding_version: num_of(row, &["binding_version", "bindingVersion"]),
        order_id: text_of(row, &["order_id", "orderId"]),
        actions: actions_of(row)?,
    })
}

fn rows_of<'a>(data: &'a Value, message: &str) -> Result<Vec<&'a Value>, CustomerError> {
    data.get("items")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .ok_or_else(|| CustomerError::Unavailable(message.into()))
}

fn timeline_detail_of(data: &Value) -> Result<TimelineDetail, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid customer timeline".into());
    let customer = data.get("customer").and_then(customer_of).ok_or_else(bad)?;
    let mut items = Vec::new();
    for row in rows_of(data, "invalid customer timeline")? {
        items.push(item_of(row).ok_or_else(bad)?);
    }
    let has_more = data
        .get("hasMore")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let next_cursor = match data.get("nextCursor") {
        Some(Value::String(cursor)) => Some(cursor.clone()),
        Some(Value::Null) => None,
        _ => return Err(bad()),
    };
    if has_more && next_cursor.is_none() {
        return Err(bad());
    }
    let mut coverage = Vec::new();
    for entry in data
        .get("coverage")
        .and_then(Value::as_array)
        .ok_or_else(bad)?
    {
        coverage.push(entry.as_str().ok_or_else(bad)?.to_owned());
    }
    let limitations = data
        .get("limitations")
        .and_then(Value::as_str)
        .ok_or_else(bad)?
        .to_owned();
    Ok(TimelineDetail {
        customer,
        items,
        has_more,
        coverage,
        limitations,
        next_cursor,
    })
}

fn docs_of(data: &Value) -> Result<Vec<Doc>, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid customer portal projection".into());
    let mut docs = Vec::new();
    for row in rows_of(data, "invalid customer portal projection")? {
        docs.push(doc_of(row).ok_or_else(bad)?);
    }
    Ok(docs)
}

fn data_of(body: &str) -> Result<Value, CustomerError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| CustomerError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| CustomerError::Unavailable("missing data envelope".into()))
}

fn cursor_suffix(cursor: Option<&str>) -> String {
    match cursor {
        Some(cursor) if !cursor.is_empty() => format!("?cursor={}", escape(cursor)),
        _ => String::new(),
    }
}

impl<T: Transport + Send + Sync> CustomerPort for HttpCustomerPort<T> {
    fn list_customers<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
        Box::pin(async move {
            let suffix = format!("/customers{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let bad = || CustomerError::Unavailable("invalid customer directory".into());
            let mut items = Vec::new();
            for row in rows_of(&data, "invalid customer directory")? {
                items.push(customer_of(row).ok_or_else(bad)?);
            }
            Ok(CustomerPage {
                items,
                next_cursor: data
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn get_customer<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TimelinePage>> {
        Box::pin(async move {
            Ok(self
                .get_customer_page(id, None)
                .await?
                .map(|detail| TimelinePage {
                    customer: detail.customer,
                    items: detail.items,
                    next_cursor: detail.next_cursor,
                }))
        })
    }

    fn get_customer_page<'a>(
        &'a self,
        id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>> {
        Box::pin(async move {
            self.check(id, "customer id is required")?;
            let suffix = format!(
                "/customers/{}/timeline{}",
                escape(id),
                cursor_suffix(cursor)
            );
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(timeline_detail_of(&data)?))
        })
    }

    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
        Box::pin(async move {
            let reply = self.get("/customer-portal")?;
            let data = data_of(&reply.body)?;
            Ok(DocPage {
                items: docs_of(&data)?,
            })
        })
    }

    fn get_doc<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move {
            self.check(id, "portal document id is required")?;
            let Some(reply) = self.get_opt("/customer-portal")? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(docs_of(&data)?.into_iter().find(|doc| doc.id == id))
        })
    }

    fn acknowledge_delivery<'a>(&'a self, doc: &'a Doc, key: &'a str) -> Fut<'a, AckOutcome> {
        Box::pin(async move {
            self.check(&doc.id, "portal document id is required")?;
            if doc.binding_version < 1 {
                return Err(CustomerError::Invalid(
                    "Document access version is missing. Refresh the document, then try again."
                        .into(),
                ));
            }
            if !valid_ack_key(key) {
                return Err(CustomerError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = serde_json::json!({
                "bindingId": doc.id,
                "expectedBindingVersion": doc.binding_version,
                "action": "acknowledge_delivery",
                "note": "",
                "attachmentSetIds": []
            })
            .to_string();
            let reply = self.post_command("/customer-portal", key, &body)?;
            let data = data_of(&reply.body)?;
            ack_outcome_of(&data, &doc.id)
        })
    }
}
