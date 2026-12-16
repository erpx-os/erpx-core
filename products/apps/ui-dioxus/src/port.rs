use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Post {
    pub id: String,
    pub kind: String,
    pub author_name: String,
    pub body: String,
    pub audience: String,
    pub comment_count: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub id: String,
    pub title: String,
    pub body: String,
    pub accepted: i64,
    pub delivered: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostPage {
    pub items: Vec<Post>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticePage {
    pub items: Vec<Notice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppsError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for AppsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppsError::Unauthorized => write!(f, "unauthorized"),
            AppsError::NotFound => write!(f, "not found"),
            AppsError::Unavailable(message) => write!(f, "unavailable: {message}"),
            AppsError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for AppsError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, AppsError>> + Send + 'a>>;

pub trait AppsPort: Send + Sync {
    fn list_posts<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, PostPage>;
    fn get_post<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Post>>;
    fn list_notices<'a>(&'a self) -> Fut<'a, NoticePage>;
    fn get_notice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Notice>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpAppsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpAppsPort<T> {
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, AppsError> {
        if self.slug.is_empty() {
            return Err(AppsError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(AppsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, AppsError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(AppsError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn map_status(status: u16, body: &str) -> AppsError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => AppsError::Unauthorized,
        404 => AppsError::NotFound,
        400 | 422 => AppsError::Invalid(message),
        _ => AppsError::Unavailable(message),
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

fn post_of(row: &Value) -> Option<Post> {
    let id = row.get("id")?.as_str()?.to_owned();
    let author_name = {
        let found = text_of(row, &["author_name", "authorName", "author_id", "authorId"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Post {
        id,
        kind: text_of(row, &["kind"]),
        author_name,
        body: text_of(row, &["body"]),
        audience: text_of(row, &["audience"]),
        comment_count: num_of(row, &["comment_count", "commentCount"]),
        created_at: num_of(row, &["created_at", "createdAt"]),
    })
}

fn notice_of(row: &Value) -> Option<Notice> {
    let id = row.get("id")?.as_str()?.to_owned();
    let title = {
        let found = text_of(row, &["title"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Notice {
        id,
        title,
        body: text_of(row, &["body"]),
        accepted: num_of(
            row,
            &["accepted_count", "acceptedCount", "recipient_count", "recipientCount"],
        ),
        delivered: num_of(
            row,
            &["delivered_count", "completedCount", "completed_count"],
        ),
        created_at: num_of(row, &["created_at", "createdAt"]),
    })
}

fn data_of(body: &str) -> Result<Value, AppsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| AppsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| AppsError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

fn cursor_suffix(cursor: Option<&str>) -> String {
    match cursor {
        Some(cursor) if !cursor.is_empty() => format!("?cursor={}", escape(cursor)),
        _ => String::new(),
    }
}

impl<T: Transport + Send + Sync> AppsPort for HttpAppsPort<T> {
    fn list_posts<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, PostPage> {
        Box::pin(async move {
            let suffix = format!("/feed{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(post_of).collect())
                .unwrap_or_default();
            Ok(PostPage {
                items,
                next_cursor: data
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn get_post<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Post>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AppsError::Invalid("post id is required".into()));
            }
            let suffix = format!("/feed/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            if let Some(posts) = data.get("posts").and_then(Value::as_array) {
                return Ok(posts.first().and_then(post_of));
            }
            Ok(post_of(nested(&data, "post")))
        })
    }

    fn list_notices<'a>(&'a self) -> Fut<'a, NoticePage> {
        Box::pin(async move {
            let reply = self.get("/inbox/notices")?;
            let data = data_of(&reply.body)?;
            let rows = match &data {
                Value::Array(rows) => Some(rows),
                _ => data.get("items").and_then(Value::as_array),
            };
            let items = rows
                .map(|rows| rows.iter().filter_map(notice_of).collect())
                .unwrap_or_default();
            Ok(NoticePage { items })
        })
    }

    fn get_notice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Notice>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(AppsError::Invalid("notice id is required".into()));
            }
            let suffix = format!("/inbox/notices/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(notice_of(nested(&data, "notice")))
        })
    }
}
