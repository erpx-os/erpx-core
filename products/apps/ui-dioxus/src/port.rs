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
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, AppsError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, AppsError> {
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

    fn check_record(&self, id: &str, missing: &str) -> Result<(), AppsError> {
        if id.is_empty() {
            return Err(AppsError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(AppsError::Invalid("holding slug is required".into()));
        }
        Ok(())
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
    fn into_error(self) -> AppsError {
        match self {
            FetchError::Transport(message) => AppsError::Unavailable(message),
            FetchError::Invalid(message) => AppsError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => AppsError::Unauthorized,
                404 => AppsError::NotFound,
                400 | 422 => AppsError::Invalid(message),
                _ => AppsError::Unavailable(message),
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
    root.get("error")?.get("code")?.as_str().map(str::to_owned)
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

fn id_of(row: &Value) -> Option<String> {
    let id = row.get("id")?.as_str()?;
    if id.is_empty() {
        None
    } else {
        Some(id.to_owned())
    }
}

fn req_str(row: &Value, key: &str) -> Option<String> {
    row.get(key)?.as_str().map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?.as_i64()
}

fn post_list_of(row: &Value) -> Option<Post> {
    Some(Post {
        id: id_of(row)?,
        kind: req_str(row, "kind")?,
        author_name: req_str(row, "authorName")?,
        body: req_str(row, "body")?,
        audience: req_str(row, "audience")?,
        comment_count: req_int(row, "commentCount")?,
        created_at: req_int(row, "createdAt")?,
    })
}

fn post_detail_of(row: &Value) -> Option<Post> {
    Some(Post {
        id: id_of(row)?,
        kind: req_str(row, "kind")?,
        author_name: req_str(row, "author_name")?,
        body: req_str(row, "body")?,
        audience: req_str(row, "audienceLabel")?,
        comment_count: req_int(row, "commentCount")?,
        created_at: req_int(row, "created_at")?,
    })
}

fn notice_list_of(row: &Value) -> Option<Notice> {
    Some(Notice {
        id: id_of(row)?,
        title: req_str(row, "title")?,
        body: String::new(),
        accepted: req_int(row, "accepted_count")?,
        delivered: req_int(row, "delivered_count")?,
        created_at: req_int(row, "created_at")?,
    })
}

fn notice_detail_of(row: &Value) -> Option<Notice> {
    Some(Notice {
        id: id_of(row)?,
        title: req_str(row, "title")?,
        body: req_str(row, "body")?,
        accepted: req_int(row, "acceptedCount")?,
        delivered: req_int(row, "completedCount")?,
        created_at: req_int(row, "created_at")?,
    })
}

fn data_of(body: &str) -> Result<Value, AppsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| AppsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| AppsError::Unavailable("missing data envelope".into()))
}

fn rows_of<'a>(data: &'a Value, label: &str) -> Result<&'a Vec<Value>, AppsError> {
    data.as_array()
        .ok_or_else(|| AppsError::Unavailable(format!("missing {label} list")))
}

fn cursor_of(data: &Value) -> Result<Option<String>, AppsError> {
    let next_cursor = match data.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            return Err(AppsError::Unavailable("malformed post cursor".into()));
        }
    };
    let has_more = match data.get("hasMore") {
        Some(Value::Bool(value)) => Some(*value),
        _ => {
            return Err(AppsError::Unavailable("malformed post page".into()));
        }
    };
    if next_cursor.as_deref() == Some("") {
        return Err(AppsError::Unavailable("malformed post cursor".into()));
    }
    if has_more != Some(next_cursor.is_some()) {
        return Err(AppsError::Unavailable("malformed post page".into()));
    }
    Ok(next_cursor)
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
            let rows = data
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing post items".into()))?;
            let items = rows
                .iter()
                .map(|row| {
                    post_list_of(row)
                        .ok_or_else(|| AppsError::Unavailable("malformed post row".into()))
                })
                .collect::<Result<Vec<Post>, AppsError>>()?;
            Ok(PostPage {
                items,
                next_cursor: cursor_of(&data)?,
            })
        })
    }

    fn get_post<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Post>> {
        Box::pin(async move {
            self.check_record(id, "post id is required")?;
            let suffix = format!("/posts/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["POST_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let post = post_detail_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed post".into()))?;
            if post.id != id {
                return Err(AppsError::Unavailable("post id mismatch".into()));
            }
            Ok(Some(post))
        })
    }

    fn list_notices<'a>(&'a self) -> Fut<'a, NoticePage> {
        Box::pin(async move {
            let reply = self.get("/inbox/notices")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "notices")?
                .iter()
                .map(|row| {
                    notice_list_of(row)
                        .ok_or_else(|| AppsError::Unavailable("malformed notice row".into()))
                })
                .collect::<Result<Vec<Notice>, AppsError>>()?;
            Ok(NoticePage { items })
        })
    }

    fn get_notice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Notice>> {
        Box::pin(async move {
            self.check_record(id, "notice id is required")?;
            let suffix = format!("/inbox/notices/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["NOTICE_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let notice = notice_detail_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed notice".into()))?;
            if notice.id != id {
                return Err(AppsError::Unavailable("notice id mismatch".into()));
            }
            Ok(Some(notice))
        })
    }
}
