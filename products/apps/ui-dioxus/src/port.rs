use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{cursor_suffix, error_code, error_message, escape, valid_command_key};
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
    pub appreciation_count: i64,
    pub appreciated: bool,
    pub followed: bool,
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
pub struct PostComment {
    pub id: String,
    pub post_id: String,
    pub author_name: String,
    pub body: String,
    pub created_at: i64,
    pub parent_comment_id: Option<String>,
    pub parent_author_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentPage {
    pub items: Vec<PostComment>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: String,
    pub event_id: String,
    pub category: String,
    pub message: String,
    pub href: Option<String>,
    pub created_at: i64,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
    pub source_type: String,
    pub source_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationPage {
    pub items: Vec<Notification>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationView {
    #[default]
    Unread,
    All,
}

impl NotificationView {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::All => "all",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationCategory {
    Work,
    Calendar,
    Mention,
    Notice,
    System,
}

impl NotificationCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Calendar => "calendar",
            Self::Mention => "mention",
            Self::Notice => "notice",
            Self::System => "system",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "work" => Some(Self::Work),
            "calendar" => Some(Self::Calendar),
            "mention" => Some(Self::Mention),
            "notice" => Some(Self::Notice),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationStateReceipt {
    pub id: String,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedComment {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostAudience {
    Holding,
    Branch,
}

impl PostAudience {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Holding => "holding",
            Self::Branch => "branch",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedPost {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAudience {
    Company,
    Branch,
    Department,
}

impl NoticeAudience {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Company => "company",
            Self::Branch => "branch",
            Self::Department => "department",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostStateReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedNotice {
    pub id: String,
    pub recipient_count: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuFieldKind {
    Text,
    Number,
    Money,
    Boolean,
    Date,
}

impl MenuFieldKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Money => "money",
            Self::Boolean => "boolean",
            Self::Date => "date",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "text" => Some(Self::Text),
            "number" => Some(Self::Number),
            "money" => Some(Self::Money),
            "boolean" => Some(Self::Boolean),
            "date" => Some(Self::Date),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuFieldDef {
    pub name: String,
    pub label: String,
    pub kind: MenuFieldKind,
    pub required: bool,
    pub min_length: Option<i64>,
    pub max_length: Option<i64>,
    pub min_value: Option<i64>,
    pub max_value: Option<i64>,
    pub default: Option<Value>,
    pub audience: Vec<String>,
}

impl MenuFieldDef {
    pub fn visible(&self) -> bool {
        self.audience.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishedMenu {
    pub id: String,
    pub title: String,
    pub version: i64,
    pub collection: String,
    pub fields: Vec<MenuFieldDef>,
}

impl PublishedMenu {
    pub fn visible_fields(&self) -> Vec<&MenuFieldDef> {
        self.fields.iter().filter(|field| field.visible()).collect()
    }

    pub fn submit_blocked(&self) -> bool {
        self.fields.iter().any(|field| !field.visible())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmittedMenu {
    pub menu_id: String,
    pub company_id: String,
    pub version: i64,
    pub collection: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedMenuSummary {
    pub id: String,
    pub title: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedMenuPage {
    pub items: Vec<PublishedMenuSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppsError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict(String),
    Forbidden(String),
}

impl fmt::Display for AppsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppsError::Unauthorized => write!(f, "unauthorized"),
            AppsError::NotFound => write!(f, "not found"),
            AppsError::Unavailable(message) => write!(f, "unavailable: {message}"),
            AppsError::Invalid(message) => write!(f, "invalid request: {message}"),
            AppsError::Conflict(message) => write!(f, "conflict: {message}"),
            AppsError::Forbidden(message) => write!(f, "forbidden: {message}"),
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

    fn get_published_menu<'a>(&'a self, menu_id: &'a str) -> Fut<'a, Option<PublishedMenu>>;

    fn list_published_menus<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, PublishedMenuPage>;

    fn submit_menu<'a>(
        &'a self,
        menu_id: &'a str,
        expected_version: i64,
        values: &'a BTreeMap<String, Value>,
        idempotency_key: &'a str,
    ) -> Fut<'a, SubmittedMenu>;

    fn list_post_comments<'a>(
        &'a self,
        post_id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, CommentPage>;

    fn publish_comment<'a>(
        &'a self,
        post_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment>;

    fn publish_comment_reply<'a>(
        &'a self,
        post_id: &'a str,
        parent_comment_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment>;

    fn publish_post<'a>(
        &'a self,
        body: &'a str,
        audience: PostAudience,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedPost>;

    fn set_post_reaction<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostStateReceipt>;

    fn set_post_follow<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostStateReceipt>;

    fn publish_notice<'a>(
        &'a self,
        title: &'a str,
        body: &'a str,
        audience: NoticeAudience,
        audience_id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedNotice>;

    fn list_notifications<'a>(
        &'a self,
        view: NotificationView,
        category: Option<NotificationCategory>,
        search: Option<&'a str>,
        cursor: Option<&'a str>,
    ) -> Fut<'a, NotificationPage>;

    fn set_notification_state<'a>(
        &'a self,
        id: &'a str,
        read: Option<bool>,
        archived: Option<bool>,
        idempotency_key: &'a str,
    ) -> Fut<'a, NotificationStateReceipt>;

    fn company_audience(&self) -> Option<String> {
        None
    }

    fn branch_audience(&self) -> Option<String> {
        None
    }

    fn department_audience(&self) -> Option<String> {
        None
    }

    fn list_milestones<'a>(
        &'a self,
        tag: Option<&'a str>,
    ) -> Fut<'a, crate::calendar::CalendarPage>;

    fn branch_scoped(&self) -> bool {
        false
    }

    fn in_scope(&self) -> bool {
        self.company_audience().is_some()
            || self.branch_audience().is_some()
            || self.department_audience().is_some()
    }

    fn scope_stamp(&self) -> String {
        String::new()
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
            out.push((CTX_HEADERS[2].to_owned(), context.revision().to_string()));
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

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, AppsError> {
        self.post_inner(suffix, body, key, false)
    }

    fn post_inner(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
        with_origin: bool,
    ) -> Result<TransportResponse, AppsError> {
        if self.slug.is_empty() {
            return Err(AppsError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
                && !(with_origin && name.eq_ignore_ascii_case("origin"))
        });
        if with_origin {
            if let Some(origin) = origin_of_base(&self.base) {
                headers.push(("origin".to_owned(), origin));
            }
        }
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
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
                status,
                code,
                message,
            } => match status {
                401 => AppsError::Unauthorized,
                403 if code.as_deref() == Some("AUDIENCE_FORBIDDEN") => {
                    AppsError::Forbidden(message)
                }
                403 => AppsError::Unauthorized,
                404 => AppsError::NotFound,
                409 | 429 => AppsError::Conflict(message),
                400 | 422 => AppsError::Invalid(message),
                _ => AppsError::Unavailable(message),
            },
        }
    }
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

fn req_bool(row: &Value, key: &str) -> Option<bool> {
    row.get(key)?.as_bool()
}

fn post_state_of(row: &Value) -> Option<(i64, bool, bool)> {
    let count = req_int(row, "appreciationCount")?;
    if count < 0 {
        return None;
    }
    Some((
        count,
        req_bool(row, "appreciated")?,
        req_bool(row, "followed")?,
    ))
}

fn post_list_of(row: &Value) -> Option<Post> {
    let (appreciation_count, appreciated, followed) = post_state_of(row)?;
    Some(Post {
        id: id_of(row)?,
        kind: req_str(row, "kind")?,
        author_name: req_str(row, "authorName")?,
        body: req_str(row, "body")?,
        audience: req_str(row, "audience")?,
        comment_count: req_int(row, "commentCount")?,
        appreciation_count,
        appreciated,
        followed,
        created_at: req_int(row, "createdAt")?,
    })
}

fn post_detail_of(row: &Value) -> Option<Post> {
    let (appreciation_count, appreciated, followed) = post_state_of(row)?;
    Some(Post {
        id: id_of(row)?,
        kind: req_str(row, "kind")?,
        author_name: req_str(row, "author_name")?,
        body: req_str(row, "body")?,
        audience: req_str(row, "audienceLabel")?,
        comment_count: req_int(row, "commentCount")?,
        appreciation_count,
        appreciated,
        followed,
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

fn key_ok(value: &str) -> bool {
    valid_command_key(value)
}

fn origin_of_base(base: &str) -> Option<String> {
    let (scheme, rest) = base.split_once("://")?;
    let mut scheme_chars = scheme.chars();
    if !scheme_chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic())
    {
        return None;
    }
    if !scheme
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

fn menu_id_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 180 && !value.chars().any(char::is_control)
}

fn check_menu_ref(slug: &str, menu_id: &str) -> Result<(), AppsError> {
    if !menu_id_ok(menu_id) {
        return Err(AppsError::Invalid("menu reference is required".into()));
    }
    if slug.is_empty() {
        return Err(AppsError::Invalid("holding slug is required".into()));
    }
    Ok(())
}

fn bounded_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

fn identifier_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 64
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn binding_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 80
        && value.as_bytes()[0].is_ascii_lowercase()
        && !matches!(value.chars().next_back(), Some('.' | '_' | '-'))
        && !value.contains("..")
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'_'
                || byte == b'.'
                || byte == b'-'
        })
        && value.split(['.', '_', '-']).next() != Some("core")
}

fn default_ok(kind: MenuFieldKind, value: &Value) -> bool {
    match kind {
        MenuFieldKind::Text | MenuFieldKind::Date => value.is_string(),
        MenuFieldKind::Number | MenuFieldKind::Money => value.as_i64().is_some(),
        MenuFieldKind::Boolean => value.is_boolean(),
    }
}

fn rule_of(row: &Value) -> Option<(Option<i64>, Option<i64>, Option<i64>, Option<i64>)> {
    let rule = match row.get("validation") {
        None | Some(Value::Null) => return Some((None, None, None, None)),
        Some(rule) => rule,
    };
    let object = rule.as_object()?;
    let read = |key: &str| -> Option<Option<i64>> {
        match object.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(Value::Number(number)) => number.as_i64().map(Some),
            Some(_) => None,
        }
    };
    let bounds = (
        read("minLength")?,
        read("maxLength")?,
        read("minValue")?,
        read("maxValue")?,
    );
    let negative = [bounds.0, bounds.1, bounds.2, bounds.3]
        .into_iter()
        .flatten()
        .any(|value| value < 0);
    let inverted = bounds.0.zip(bounds.1).is_some_and(|(min, max)| min > max)
        || bounds.2.zip(bounds.3).is_some_and(|(min, max)| min > max);
    if negative || inverted {
        return None;
    }
    Some(bounds)
}

fn menu_field_of(row: &Value) -> Option<MenuFieldDef> {
    let name = row.get("name")?.as_str()?;
    if !identifier_ok(name) {
        return None;
    }
    let label = row.get("label")?.as_str()?;
    if !bounded_text(label, 120) {
        return None;
    }
    let kind = MenuFieldKind::parse(row.get("kind")?.as_str()?)?;
    let required = match row.get("required") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return None,
    };
    let (min_length, max_length, min_value, max_value) = rule_of(row)?;
    let default = match row.get("default") {
        None | Some(Value::Null) => None,
        Some(value) => {
            if !default_ok(kind, value) {
                return None;
            }
            Some(value.clone())
        }
    };
    let mut audience: Vec<String> = Vec::new();
    if let Some(tags) = row.get("audience") {
        let tags = tags.as_array()?;
        if tags.len() > 8 {
            return None;
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for tag in tags {
            let tag = tag.as_str()?;
            if !bounded_text(tag, 64) || !seen.insert(tag) {
                return None;
            }
            audience.push(tag.to_owned());
        }
    }
    let extension = row.get("extensionField")?.as_str()?;
    if !binding_ok(extension) {
        return None;
    }
    Some(MenuFieldDef {
        name: name.to_owned(),
        label: label.to_owned(),
        kind,
        required,
        min_length,
        max_length,
        min_value,
        max_value,
        default,
        audience,
    })
}

fn published_of(row: &Value) -> Option<PublishedMenu> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let company_id = row.get("companyId")?.as_str()?;
    if !bounded_text(company_id, 180) {
        return None;
    }
    let title = row.get("title")?.as_str()?;
    if !bounded_text(title, 200) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    if row.get("state")?.as_str()? != "published" {
        return None;
    }
    let collection = row.get("storage")?.get("collection")?.as_str()?;
    if !binding_ok(collection) {
        return None;
    }
    let rows = row.get("fields")?.as_array()?;
    if rows.is_empty() || rows.len() > 100 {
        return None;
    }
    let mut fields: Vec<MenuFieldDef> = Vec::new();
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut extensions: BTreeSet<String> = BTreeSet::new();
    for field_row in rows {
        let field = menu_field_of(field_row)?;
        if !names.insert(field.name.clone()) {
            return None;
        }
        let extension = field_row.get("extensionField")?.as_str()?;
        if !extensions.insert(extension.to_owned()) {
            return None;
        }
        fields.push(field);
    }
    Some(PublishedMenu {
        id: id.to_owned(),
        title: title.to_owned(),
        version,
        collection: collection.to_owned(),
        fields,
    })
}

fn summary_of(row: &Value) -> Option<PublishedMenuSummary> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let title = row.get("title")?.as_str()?;
    if !bounded_text(title, 200) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    Some(PublishedMenuSummary {
        id: id.to_owned(),
        title: title.to_owned(),
        version,
    })
}

fn menu_cursor_of(data: &Value) -> Result<Option<String>, AppsError> {
    let next_cursor = match data.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            return Err(AppsError::Unavailable(
                "malformed published menu cursor".into(),
            ));
        }
    };
    if next_cursor.as_deref() == Some("") {
        return Err(AppsError::Unavailable(
            "malformed published menu cursor".into(),
        ));
    }
    if let Some(has_more) = data.get("hasMore") {
        let consistent = has_more.as_bool() == Some(next_cursor.is_some());
        if !consistent {
            return Err(AppsError::Unavailable(
                "malformed published menu page".into(),
            ));
        }
    }
    Ok(next_cursor)
}

fn submitted_of(row: &Value, menu_id: &str, version: i64) -> Option<SubmittedMenu> {
    let got_id = row.get("menuId")?.as_str()?;
    let company_id = row.get("companyId")?.as_str()?;
    let got_version = row.get("version")?.as_i64()?;
    let collection = row.get("collection")?.as_str()?;
    if got_id != menu_id
        || got_version != version
        || !bounded_text(company_id, 180)
        || !binding_ok(collection)
    {
        return None;
    }
    Some(SubmittedMenu {
        menu_id: got_id.to_owned(),
        company_id: company_id.to_owned(),
        version: got_version,
        collection: collection.to_owned(),
    })
}

fn comment_of(row: &Value) -> Option<PostComment> {
    let parent_id = match row.get("parent_comment_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if bounded_text(value, 180) => Some(value.clone()),
        Some(_) => return None,
    };
    let parent = match row.get("parent_author_name") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(_) => return None,
    };
    Some(PostComment {
        id: id_of(row)?,
        post_id: req_str(row, "post_id")?,
        author_name: req_str(row, "author_name")?,
        body: req_str(row, "body")?,
        created_at: req_int(row, "created_at")?,
        parent_comment_id: parent_id,
        parent_author_name: parent,
    })
}

fn comment_cursor_of(data: &Value) -> Result<Option<String>, AppsError> {
    let next_cursor = match data.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            return Err(AppsError::Unavailable("malformed comment cursor".into()));
        }
    };
    let has_more = match data.get("hasMore") {
        Some(Value::Bool(value)) => Some(*value),
        _ => {
            return Err(AppsError::Unavailable("malformed comment page".into()));
        }
    };
    if next_cursor.as_deref() == Some("") {
        return Err(AppsError::Unavailable("malformed comment cursor".into()));
    }
    if has_more != Some(next_cursor.is_some()) {
        return Err(AppsError::Unavailable("malformed comment page".into()));
    }
    Ok(next_cursor)
}

fn posted_comment_of(row: &Value) -> Option<PostedComment> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version < 1 || status != "published" {
        return None;
    }
    Some(PostedComment {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
    })
}

fn posted_post_of(row: &Value) -> Option<PostedPost> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version < 1 || status != "published" {
        return None;
    }
    Some(PostedPost {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
    })
}

fn post_state_receipt_of(
    row: &Value,
    post_id: &str,
    expected_status: &str,
) -> Option<PostStateReceipt> {
    let id = row.get("id")?.as_str()?;
    if id != post_id || !bounded_text(id, 180) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version < 1 || status != expected_status {
        return None;
    }
    Some(PostStateReceipt {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
    })
}

fn posted_notice_of(row: &Value) -> Option<PostedNotice> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let recipient_count = row.get("recipientCount")?.as_i64()?;
    if recipient_count < 0 {
        return None;
    }
    Some(PostedNotice {
        id: id.to_owned(),
        recipient_count,
    })
}

fn opt_ts_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Number(value)) => match value.as_i64() {
            Some(number) if number >= 0 => Some(Some(number)),
            _ => None,
        },
        Some(_) => None,
    }
}

fn notification_of(row: &Value) -> Option<Notification> {
    let category = req_str(row, "category")?;
    NotificationCategory::parse(&category)?;
    let created_at = req_int(row, "createdAt")?;
    if created_at < 0 {
        return None;
    }
    let href = match row.get("href") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return None,
    };
    Some(Notification {
        id: id_of(row)?,
        event_id: req_str(row, "eventId")?,
        category,
        message: req_str(row, "message")?,
        href,
        created_at,
        read_at: opt_ts_of(row, "readAt")?,
        archived_at: opt_ts_of(row, "archivedAt")?,
        source_type: req_str(row, "sourceType")?,
        source_id: req_str(row, "sourceId")?,
    })
}

fn notification_cursor_of(data: &Value) -> Result<Option<String>, AppsError> {
    let next_cursor = match data.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            return Err(AppsError::Unavailable(
                "malformed notification cursor".into(),
            ));
        }
    };
    let has_more = match data.get("hasMore") {
        Some(Value::Bool(value)) => Some(*value),
        _ => {
            return Err(AppsError::Unavailable("malformed notification page".into()));
        }
    };
    if next_cursor.as_deref() == Some("") {
        return Err(AppsError::Unavailable(
            "malformed notification cursor".into(),
        ));
    }
    if has_more != Some(next_cursor.is_some()) {
        return Err(AppsError::Unavailable("malformed notification page".into()));
    }
    Ok(next_cursor)
}

fn notification_state_of(row: &Value, id: &str) -> Option<NotificationStateReceipt> {
    let got = row.get("id")?.as_str()?;
    if got != id || !bounded_text(got, 180) {
        return None;
    }
    Some(NotificationStateReceipt {
        id: got.to_owned(),
        read_at: opt_ts_of(row, "readAt")?,
        archived_at: opt_ts_of(row, "archivedAt")?,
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

impl<T: Transport + Send + Sync> HttpAppsPort<T> {
    fn publish_comment_inner<'a>(
        &'a self,
        post_id: &'a str,
        parent_comment_id: Option<&'a str>,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment> {
        Box::pin(async move {
            self.check_record(post_id, "post id is required")?;
            let text = body.trim();
            if text.is_empty() {
                return Err(AppsError::Invalid("comment text is required".into()));
            }
            if text.chars().count() > 24_000 {
                return Err(AppsError::Invalid("comment text is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            if let Some(parent) = parent_comment_id {
                if !bounded_text(parent, 180) {
                    return Err(AppsError::Invalid("a valid parent comment is required".into()));
                }
            }
            let sent = match parent_comment_id {
                Some(parent) => {
                    serde_json::json!({ "body": text, "parentCommentId": parent }).to_string()
                }
                None => serde_json::json!({ "body": text }).to_string(),
            };
            let suffix = format!("/posts/{}/comments", escape(post_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            posted_comment_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed comment receipt".into()))
        })
    }

    fn set_post_state_inner<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
        segment: &'static str,
        on_status: &'static str,
        off_status: &'static str,
    ) -> Fut<'a, PostStateReceipt> {
        Box::pin(async move {
            self.check_record(post_id, "post id is required")?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "active": active }).to_string();
            let suffix = format!("/feed/{}/{segment}", escape(post_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            let expected = if active { on_status } else { off_status };
            post_state_receipt_of(&data, post_id, expected).ok_or_else(|| {
                AppsError::Unavailable("malformed post state receipt".into())
            })
        })
    }
}

impl<T: Transport + Send + Sync> AppsPort for HttpAppsPort<T> {
    fn scope_stamp(&self) -> String {
        match &self.context {
            Some(context) => format!(
                "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
                self.slug,
                context.company(),
                context.assignment(),
                context.revision(),
                context.assignment_version(),
                context.branch().unwrap_or_default(),
                context.department().unwrap_or_default()
            ),
            None => self.slug.clone(),
        }
    }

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

    fn list_post_comments<'a>(
        &'a self,
        post_id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, CommentPage> {
        Box::pin(async move {
            self.check_record(post_id, "post id is required")?;
            let suffix = format!(
                "/posts/{}/comments{}",
                escape(post_id),
                cursor_suffix(cursor)
            );
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing comment items".into()))?;
            let mut items = Vec::new();
            for row in rows {
                let comment = comment_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed comment row".into()))?;
                if comment.post_id != post_id {
                    return Err(AppsError::Unavailable("comment post id mismatch".into()));
                }
                items.push(comment);
            }
            Ok(CommentPage {
                items,
                next_cursor: comment_cursor_of(&data)?,
            })
        })
    }

    fn publish_comment<'a>(
        &'a self,
        post_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment> {
        self.publish_comment_inner(post_id, None, body, idempotency_key)
    }

    fn publish_comment_reply<'a>(
        &'a self,
        post_id: &'a str,
        parent_comment_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment> {
        self.publish_comment_inner(post_id, Some(parent_comment_id), body, idempotency_key)
    }

    fn publish_post<'a>(
        &'a self,
        body: &'a str,
        audience: PostAudience,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedPost> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let text = body.trim();
            if text.is_empty() {
                return Err(AppsError::Invalid("post text is required".into()));
            }
            if text.chars().count() > 3000 {
                return Err(AppsError::Invalid("post text is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent =
                serde_json::json!({ "body": text, "audience": audience.as_str() }).to_string();
            let reply = self.post_inner("/feed", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            posted_post_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed post receipt".into()))
        })
    }

    fn set_post_reaction<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostStateReceipt> {
        self.set_post_state_inner(
            post_id,
            active,
            idempotency_key,
            "reactions",
            "active",
            "inactive",
        )
    }

    fn set_post_follow<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostStateReceipt> {
        self.set_post_state_inner(
            post_id,
            active,
            idempotency_key,
            "follows",
            "followed",
            "unfollowed",
        )
    }

    fn publish_notice<'a>(
        &'a self,
        title: &'a str,
        body: &'a str,
        audience: NoticeAudience,
        audience_id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedNotice> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let title = title.trim();
            if title.is_empty() {
                return Err(AppsError::Invalid("notice title is required".into()));
            }
            if title.encode_utf16().count() > 160 {
                return Err(AppsError::Invalid("notice title is too long".into()));
            }
            let body = body.trim();
            if body.is_empty() {
                return Err(AppsError::Invalid("notice body is required".into()));
            }
            if body.encode_utf16().count() > 5000 {
                return Err(AppsError::Invalid("notice body is too long".into()));
            }
            if audience_id.is_empty() || audience_id.encode_utf16().count() > 160 {
                return Err(AppsError::Invalid("notice audience is required".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "title": title,
                "body": body,
                "audience": { "kind": audience.as_str(), "id": audience_id },
            })
            .to_string();
            let reply = self.post_inner("/inbox/notices", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            posted_notice_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed notice receipt".into()))
        })
    }

    fn list_notifications<'a>(
        &'a self,
        view: NotificationView,
        category: Option<NotificationCategory>,
        search: Option<&'a str>,
        cursor: Option<&'a str>,
    ) -> Fut<'a, NotificationPage> {
        Box::pin(async move {
            let trimmed = search.map(str::trim).filter(|value| !value.is_empty());
            if let Some(value) = trimmed {
                if value.chars().count() > 180 || value.chars().any(char::is_control) {
                    return Err(AppsError::Invalid("notification search is invalid".into()));
                }
            }
            let cursor = cursor.filter(|value| !value.is_empty());
            if let Some(value) = cursor {
                if value.len() > 4_224 || value.chars().any(char::is_control) {
                    return Err(AppsError::Invalid("notification cursor is invalid".into()));
                }
            }
            let mut suffix = format!(
                "/inbox/notifications?view={}&limit=100",
                view.as_str()
            );
            if let Some(category) = category {
                suffix.push_str("&category=");
                suffix.push_str(category.as_str());
            }
            if let Some(value) = trimmed {
                suffix.push_str("&search=");
                suffix.push_str(&escape(value));
            }
            if let Some(value) = cursor {
                suffix.push_str("&cursor=");
                suffix.push_str(&escape(value));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing notification items".into()))?;
            let mut seen = std::collections::BTreeSet::new();
            let mut items = Vec::new();
            for row in rows {
                let item = notification_of(row).ok_or_else(|| {
                    AppsError::Unavailable("malformed notification row".into())
                })?;
                if !seen.insert(item.id.clone()) {
                    return Err(AppsError::Unavailable("duplicate notification row".into()));
                }
                items.push(item);
            }
            Ok(NotificationPage {
                items,
                next_cursor: notification_cursor_of(&data)?,
            })
        })
    }

    fn set_notification_state<'a>(
        &'a self,
        id: &'a str,
        read: Option<bool>,
        archived: Option<bool>,
        idempotency_key: &'a str,
    ) -> Fut<'a, NotificationStateReceipt> {
        Box::pin(async move {
            self.check_record(id, "notification id is required")?;
            if !bounded_text(id, 180) {
                return Err(AppsError::Invalid(
                    "a valid notification is required".into(),
                ));
            }
            if read.is_none() && archived.is_none() {
                return Err(AppsError::Invalid("notification state is required".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let mut body = serde_json::Map::new();
            if let Some(value) = read {
                body.insert("read".to_owned(), Value::Bool(value));
            }
            if let Some(value) = archived {
                body.insert("archived".to_owned(), Value::Bool(value));
            }
            let sent = Value::Object(body).to_string();
            let suffix = format!("/inbox/notifications/{}/state", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            notification_state_of(&data, id)
                .ok_or_else(|| AppsError::Unavailable("malformed notification receipt".into()))
        })
    }

    fn company_audience(&self) -> Option<String> {
        let context = self.context.as_ref()?;
        if context.branch().is_some() || context.department().is_some() {
            return None;
        }
        Some(context.company().to_owned())
    }

    fn branch_audience(&self) -> Option<String> {
        let context = self.context.as_ref()?;
        if context.department().is_some() {
            return None;
        }
        context.branch().map(str::to_owned)
    }

    fn department_audience(&self) -> Option<String> {
        self.context
            .as_ref()
            .and_then(|context| context.department().map(str::to_owned))
    }

    fn list_milestones<'a>(
        &'a self,
        tag: Option<&'a str>,
    ) -> Fut<'a, crate::calendar::CalendarPage> {
        Box::pin(async move {
            crate::calendar::fetch_milestones(
                &self.transport,
                &self.base,
                &self.slug,
                &self.headers,
                self.context.as_ref(),
                tag,
            )
        })
    }

    fn branch_scoped(&self) -> bool {
        self.context
            .as_ref()
            .is_some_and(|context| context.branch().is_some())
    }

    fn get_published_menu<'a>(&'a self, menu_id: &'a str) -> Fut<'a, Option<PublishedMenu>> {
        Box::pin(async move {
            check_menu_ref(&self.slug, menu_id)?;
            let suffix = format!("/agent/supplementary-menus/{}/published", escape(menu_id));
            let Some(reply) = self.get_opt(&suffix, &["MENU_PUBLISHED_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let definition = data
                .get("definition")
                .ok_or_else(|| AppsError::Unavailable("missing published definition".into()))?;
            let menu = published_of(definition)
                .ok_or_else(|| AppsError::Unavailable("malformed published menu".into()))?;
            if menu.id != menu_id {
                return Err(AppsError::Unavailable("published menu id mismatch".into()));
            }
            Ok(Some(menu))
        })
    }

    fn list_published_menus<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, PublishedMenuPage> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let suffix = format!(
                "/agent/supplementary-menus/published{}",
                cursor_suffix(cursor)
            );
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing published menu items".into()))?;
            if rows.len() > 200 {
                return Err(AppsError::Unavailable(
                    "malformed published menu page".into(),
                ));
            }
            let mut items: Vec<PublishedMenuSummary> = Vec::new();
            let mut ids: BTreeSet<String> = BTreeSet::new();
            for row in rows {
                let summary = summary_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed published menu row".into()))?;
                if !ids.insert(summary.id.clone()) {
                    return Err(AppsError::Unavailable(
                        "malformed published menu row".into(),
                    ));
                }
                items.push(summary);
            }
            Ok(PublishedMenuPage {
                items,
                next_cursor: menu_cursor_of(&data)?,
            })
        })
    }

    fn submit_menu<'a>(
        &'a self,
        menu_id: &'a str,
        expected_version: i64,
        values: &'a BTreeMap<String, Value>,
        idempotency_key: &'a str,
    ) -> Fut<'a, SubmittedMenu> {
        Box::pin(async move {
            check_menu_ref(&self.slug, menu_id)?;
            if expected_version < 1 {
                return Err(AppsError::Invalid(
                    "published menu version is required".into(),
                ));
            }
            if values.len() > 100 {
                return Err(AppsError::Invalid("too many submitted fields".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid(
                    "a valid submission key is required".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "values": Value::Object(
                    values.iter().map(|(name, value)| (name.clone(), value.clone())).collect(),
                ),
            })
            .to_string();
            let suffix = format!("/agent/supplementary-menus/{}/submissions", escape(menu_id));
            let reply = self.post(&suffix, &body, idempotency_key)?;
            let data = data_of(&reply.body)?;
            submitted_of(&data, menu_id, expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed submission receipt".into()))
        })
    }
}

#[cfg(test)]
mod menu_tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct Stub {
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        replies: Arc<Mutex<VecDeque<TransportResponse>>>,
    }

    impl Stub {
        fn new(replies: Vec<TransportResponse>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            }
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.replies
                .lock()
                .expect("replies lock")
                .pop_front()
                .ok_or_else(|| "no stub reply".to_owned())
        }
    }

    impl Transport for Stub {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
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

    fn reply(status: u16, body: &str) -> TransportResponse {
        TransportResponse {
            status,
            body: body.to_owned(),
        }
    }

    fn definition(state: &str) -> String {
        format!(
            r#"{{"data":{{"definition":{{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"{state}","storage":{{"collection":"ext_shift_records"}},"fields":[{{"name":"note","label":"Note","kind":"text","required":true,"validation":{{"minLength":2,"maxLength":9}},"extensionField":"shift.note"}},{{"name":"hours","label":"Hours","kind":"number","required":false,"validation":{{"minValue":0}},"default":4,"extensionField":"shift.hours"}}]}}}}}}"#
        )
    }

    #[test]
    fn published_menu_parses_and_rejects_non_published_state() {
        let ok = Stub::new(vec![reply(200, &definition("published"))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], ok);
        let menu = run(port.get_published_menu("shift-record"))
            .expect("published menu")
            .expect("menu present");
        assert_eq!(menu.id, "shift-record");
        assert_eq!(menu.version, 2);
        assert_eq!(menu.collection, "ext_shift_records");
        assert_eq!(menu.fields.len(), 2);
        assert_eq!(menu.fields[0].kind, MenuFieldKind::Text);
        assert_eq!(menu.fields[0].min_length, Some(2));
        assert_eq!(menu.fields[1].default, Some(Value::from(4)));

        let draft = Stub::new(vec![reply(200, &definition("draft"))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], draft);
        assert_eq!(
            run(port.get_published_menu("shift-record")),
            Err(AppsError::Unavailable("malformed published menu".into()))
        );
    }

    #[test]
    fn scope_stamp_tracks_slug_and_context() {
        let plain = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        assert_eq!(plain.scope_stamp(), "acme");
        let other_slug = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "northstar",
            vec![],
            Stub::new(vec![]),
        );
        assert_eq!(other_slug.scope_stamp(), "northstar");
        let ctx = Context::new("company", "assign", 3, 1, None, None).expect("valid context");
        let with_ctx =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                .with_context(ctx);
        assert_ne!(with_ctx.scope_stamp(), plain.scope_stamp());
        let ctx2 = Context::new("company", "assign", 4, 1, None, None).expect("valid context");
        let newer = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
            .with_context(ctx2);
        assert_ne!(newer.scope_stamp(), with_ctx.scope_stamp());
    }

    #[test]
    fn published_menu_keeps_audience_and_marks_gated_fields_not_visible() {
        let body = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"published","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"},{"name":"pay_band","label":"Pay band","kind":"money","required":true,"audience":["managers"],"default":900,"extensionField":"shift.pay_band"}]}}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let menu = run(port.get_published_menu("shift-record"))
            .expect("published menu")
            .expect("menu present");
        assert!(menu.fields[0].audience.is_empty());
        assert!(menu.fields[0].visible());
        assert_eq!(menu.fields[1].audience, vec!["managers".to_owned()]);
        assert!(!menu.fields[1].visible());
        assert_eq!(menu.visible_fields().len(), 1);
        assert_eq!(menu.visible_fields()[0].name, "note");
        assert!(menu.submit_blocked());
    }

    #[test]
    fn published_not_found_is_none_and_bad_ref_is_invalid() {
        let stub = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"MENU_PUBLISHED_NOT_FOUND","message":"No published supplementary menu exists for this menu."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(run(port.get_published_menu("missing")), Ok(None));
        assert_eq!(
            run(port.get_published_menu("bad\nref")),
            Err(AppsError::Invalid("menu reference is required".into()))
        );
    }

    #[test]
    fn published_list_parses_items_cursor_and_url() {
        let first = r#"{"data":{"items":[{"id":"shift-record","title":"Shift record","version":2,"companyId":"hidden-company","fields":[{"name":"note"}]},{"id":"leave-record","title":"Leave record","version":1}],"nextCursor":"cur:2"}}"#;
        let second = r#"{"data":{"items":[],"nextCursor":null}}"#;
        let stub = Stub::new(vec![reply(200, first), reply(200, second)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_published_menus(Some("cur:1"))).expect("published list");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "shift-record");
        assert_eq!(page.items[0].title, "Shift record");
        assert_eq!(page.items[0].version, 2);
        assert_eq!(page.items[1].id, "leave-record");
        assert_eq!(page.next_cursor, Some("cur:2".to_owned()));
        let end = run(port.list_published_menus(None)).expect("published list end");
        assert!(end.items.is_empty());
        assert_eq!(end.next_cursor, None);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 2);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/published?cursor=cur%3A1"
        );
        assert_eq!(
            logged[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/published"
        );
    }

    #[test]
    fn published_list_rejects_bad_rows_cursors_dupes_and_maps_errors() {
        let bad_version = r#"{"data":{"items":[{"id":"shift-record","title":"Shift record","version":0}],"nextCursor":null}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, bad_version)]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable(
                "malformed published menu row".into()
            ))
        );
        let dupes = r#"{"data":{"items":[{"id":"shift-record","title":"Shift record","version":2},{"id":"shift-record","title":"Shift record","version":2}],"nextCursor":null}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, dupes)]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable(
                "malformed published menu row".into()
            ))
        );
        let bad_cursor = r#"{"data":{"items":[],"nextCursor":""}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, bad_cursor)]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable(
                "malformed published menu cursor".into()
            ))
        );
        let bad_page = r#"{"data":{"items":[],"nextCursor":null,"hasMore":true}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, bad_page)]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable(
                "malformed published menu page".into()
            ))
        );
        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHORIZED","message":"no"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unauthorized)
        );
        let gated = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], gated);
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::NotFound)
        );
        let slugless = Stub::new(vec![]);
        let calls = slugless.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "", vec![], slugless);
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Invalid("holding slug is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn submit_posts_typed_values_with_key_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"ok"},"extensionValues":{"shift.note":"ok"}}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let mut values = BTreeMap::new();
        values.insert("note".to_owned(), Value::String("ok".to_owned()));
        let done = run(port.submit_menu("shift-record", 2, &values, "key-00000001"))
            .expect("submission receipt");
        assert_eq!(done.version, 2);
        assert_eq!(done.collection, "ext_shift_records");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/shift-record/submissions"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["values"]["note"], "ok");
    }

    #[test]
    fn submit_maps_conflict_and_unavailable_without_success() {
        let conflict = Stub::new(vec![reply(
            409,
            r#"{"error":{"code":"MENU_SUBMISSION_VERSION_MISMATCH","message":"Submit only against the current published supplementary menu version."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], conflict);
        let values = BTreeMap::new();
        assert!(matches!(
            run(port.submit_menu("shift-record", 2, &values, "key-00000001")),
            Err(AppsError::Conflict(_))
        ));

        let down = Stub::new(vec![reply(
            503,
            r#"{"error":{"code":"MENU_SUBMISSION_PERSISTENCE_UNAVAILABLE","message":"Supplementary menu form submission persistence is unavailable."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], down);
        assert!(matches!(
            run(port.submit_menu("shift-record", 2, &values, "key-00000001")),
            Err(AppsError::Unavailable(_))
        ));

        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        assert_eq!(
            run(port.submit_menu("shift-record", 0, &values, "key-00000001")),
            Err(AppsError::Invalid(
                "published menu version is required".into()
            ))
        );
    }

    #[test]
    fn comments_page_parses_rows_cursor_and_parent() {
        let body = r#"{"data":{"items":[{"id":"c2","post_id":"post-1","body":"Second","author_id":"u2","author_name":"Bo","created_at":20,"author_kind":"person","parent_comment_id":"c1","parent_author_name":"Ada","mentions":[]},{"id":"c1","post_id":"post-1","body":"First","author_id":"u1","author_name":"Ada","created_at":10,"author_kind":"person","parent_comment_id":null,"parent_author_name":null,"mentions":[]}],"hasMore":true,"nextCursor":"10:c1"}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_post_comments("post-1", Some("30:c3"))).expect("comment page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].author_name, "Bo");
        assert_eq!(page.items[0].parent_author_name, Some("Ada".to_owned()));
        assert_eq!(page.items[0].parent_comment_id, Some("c1".to_owned()));
        assert_eq!(page.items[1].parent_author_name, None);
        assert_eq!(page.items[1].parent_comment_id, None);
        assert_eq!(page.next_cursor, Some("10:c1".to_owned()));
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1/comments?cursor=30%3Ac3"
        );
    }

    #[test]
    fn comments_reject_post_mismatch_and_bad_cursor() {
        let wrong = r#"{"data":{"items":[{"id":"c1","post_id":"other","body":"First","author_name":"Ada","created_at":10,"parent_author_name":null}],"hasMore":false,"nextCursor":null}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, wrong)]),
        );
        assert!(matches!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unavailable(_))
        ));
        let bad = r#"{"data":{"items":[],"hasMore":true,"nextCursor":null}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, bad)]),
        );
        assert!(matches!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unavailable(_))
        ));
    }

    #[test]
    fn publish_comment_posts_body_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"comment-key-00000001","version":1,"status":"published"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done = run(port.publish_comment("post-1", "  Hello there  ", "key-00000001"))
            .expect("posted comment");
        assert_eq!(done.id, "comment-key-00000001");
        assert_eq!(done.version, 1);
        assert_eq!(done.status, "published");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1/comments"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["body"], "Hello there");
        assert_eq!(body.get("parentCommentId"), None);
    }

    #[test]
    fn publish_post_posts_feed_body_audience_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done =
            run(port.publish_post("  Hello holding  ", PostAudience::Holding, "key-00000001"))
                .expect("posted post");
        assert_eq!(done.id, "post-1");
        assert_eq!(done.version, 1);
        assert_eq!(done.status, "published");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/feed"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["body"], "Hello holding");
        assert_eq!(body["audience"], "holding");
    }

    #[test]
    fn publish_post_rejects_blank_and_overlong_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_post("   ", PostAudience::Branch, "key-00000001")),
            Err(AppsError::Invalid("post text is required".into()))
        );
        let long = "x".repeat(3001);
        assert_eq!(
            run(port.publish_post(&long, PostAudience::Branch, "key-00000001")),
            Err(AppsError::Invalid("post text is too long".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn text_and_key_bounds_count_unicode_scalars() {
        assert!(bounded_text(&"\u{390}".repeat(120), 120));
        assert!(!bounded_text(&"\u{390}".repeat(121), 120));
        assert!(menu_id_ok(&"\u{390}".repeat(180)));
        assert!(!menu_id_ok(&"\u{390}".repeat(181)));
        assert!(key_ok("key-00000001"));
        assert!(key_ok("erpx-v1-abc"));
        assert!(key_ok(&"a".repeat(180)));
        assert!(!key_ok("short"));
        assert!(!key_ok("has space in key"));
        assert!(!key_ok(&"a".repeat(181)));
    }

    #[test]
    fn publish_post_counts_unicode_scalars() {
        let stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let thai = "\u{390}".repeat(3000);
        assert!(run(port.publish_post(&thai, PostAudience::Holding, "key-00000001")).is_ok());
        let emoji = "\u{1f600}".repeat(3001);
        assert_eq!(
            run(port.publish_post(&emoji, PostAudience::Holding, "key-00000001")),
            Err(AppsError::Invalid("post text is too long".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 1);
    }

    #[test]
    fn publish_post_maps_audience_forbidden_without_success() {
        let stub = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your current role cannot share with the whole company."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_post("Hello", PostAudience::Holding, "key-00000001")),
            Err(AppsError::Forbidden(
                "Your current role cannot share with the whole company.".into()
            ))
        );
    }

    #[test]
    fn publish_post_rejects_draft_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"post-1","version":1,"status":"draft"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_post("Hello", PostAudience::Branch, "key-00000001")),
            Err(AppsError::Unavailable("malformed post receipt".into()))
        );
    }

    #[test]
    fn list_milestones_reads_page_with_actual_context_headers() {
        let body = r#"{"data":{"milestones":[{"id":"m1","kind":"system","author_name":"Ada","body":"Ship it","audienceLabel":"Everyone in the company","commentCount":2,"created_at":1704153600000}],"sourceOnly":false}}"#;
        let stub = Stub::new(vec![reply(200, body), reply(200, body)]);
        let calls = stub.calls.clone();
        let ctx = Context::new("company", "assign", 3, 1, Some("branch-1".to_owned()), None)
            .expect("valid context");
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("cookie".to_owned(), "session=abc".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ],
            stub,
        )
        .with_context(ctx);
        let page = run(port.list_milestones(None)).expect("milestone page");
        assert_eq!(page.milestones.len(), 1);
        assert_eq!(page.milestones[0].id, "m1");
        assert_eq!(page.milestones[0].body, "Ship it");
        assert_eq!(page.milestones[0].comment_count, 2);
        assert_eq!(page.milestones[0].created_at, 1704153600000);
        assert!(!page.source_only);
        let tagged = run(port.list_milestones(Some("ops"))).expect("tagged page");
        assert_eq!(tagged.milestones.len(), 1);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 2);
        assert_eq!(logged[0].0, "GET");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/page?skipDay=1"
        );
        assert_eq!(
            logged[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/page?skipDay=1&tag=ops"
        );
        let companies: Vec<&str> = logged[0]
            .2
            .iter()
            .filter(|(name, _)| name == "x-erpx-context-company")
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(companies, vec!["company"]);
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "cookie" && value == "session=abc")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| {
                    name == "x-erpx-workspace-branch" && value == "branch-1"
                })
                .count(),
            1
        );
    }

    #[test]
    fn list_milestones_maps_unauthorized_without_success() {
        let stub = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHORIZED","message":"no"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_milestones(None)),
            Err(AppsError::Unauthorized)
        );
    }

    #[test]
    fn list_milestones_rejects_empty_slug_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "", vec![], stub);
        assert_eq!(
            run(port.list_milestones(None)),
            Err(AppsError::Invalid("holding slug is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn publish_reply_posts_parent_id_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"comment-key-00000002","version":1,"status":"published"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done = run(port.publish_comment_reply(
            "post-1",
            "c2",
            "  Replying here  ",
            "key-00000002",
        ))
        .expect("posted reply");
        assert_eq!(done.id, "comment-key-00000002");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1/comments"
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["body"], "Replying here");
        assert_eq!(body["parentCommentId"], "c2");
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000002")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
    }

    #[test]
    fn publish_reply_rejects_bad_parent_without_a_call() {
        for parent in ["", " ", "c\u{1}2"] {
            let stub = Stub::new(vec![]);
            let calls = stub.calls.clone();
            let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
            assert_eq!(
                run(port.publish_comment_reply("post-1", parent, "Reply", "key-00000003")),
                Err(AppsError::Invalid(
                    "a valid parent comment is required".into()
                ))
            );
            assert_eq!(calls.lock().expect("calls lock").len(), 0);
        }
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let long_parent = "x".repeat(181);
        assert!(matches!(
            run(port.publish_comment_reply(
                "post-1",
                &long_parent,
                "Reply",
                "key-00000003"
            )),
            Err(AppsError::Invalid(_))
        ));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn publish_comment_rejects_empty_text_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_comment("post-1", "   ", "key-00000001")),
            Err(AppsError::Invalid("comment text is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn comments_map_transport_denied_and_server_errors() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unavailable("no stub reply".into()))
        );
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "GET");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1/comments"
        );
        drop(logged);

        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unauthorized)
        );

        let missing = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], missing);
        assert_eq!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::NotFound)
        );

        let down = Stub::new(vec![reply(
            503,
            r#"{"error":{"code":"COLLABORATION_UNAVAILABLE","message":"The Collaboration service is unavailable."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], down);
        assert_eq!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unavailable(
                "The Collaboration service is unavailable.".into()
            ))
        );
    }

    #[test]
    fn menu_and_milestone_reads_map_transport_and_server_errors() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.get_published_menu("shift-record")),
            Err(AppsError::Unavailable("no stub reply".into()))
        );
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/shift-record/published"
        );
        drop(logged);

        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable("no stub reply".into()))
        );

        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![]),
        );
        assert_eq!(
            run(port.list_milestones(None)),
            Err(AppsError::Unavailable("no stub reply".into()))
        );

        let missing = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], missing);
        assert_eq!(run(port.list_milestones(None)), Err(AppsError::NotFound));

        let gated = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"No access"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], gated);
        assert_eq!(
            run(port.list_milestones(None)),
            Err(AppsError::Forbidden("No access".into()))
        );

        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(port.get_published_menu("shift-record")),
            Err(AppsError::Unauthorized)
        );
    }

    #[test]
    fn publish_notice_posts_title_body_audience_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"notice-1","recipientCount":42}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done = run(port.publish_notice(
            "  Road closure  ",
            "  Gate B closed  ",
            NoticeAudience::Branch,
            "branch-1",
            "key-00000001",
        ))
        .expect("posted notice");
        assert_eq!(done.id, "notice-1");
        assert_eq!(done.recipient_count, 42);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notices"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["title"], "Road closure");
        assert_eq!(body["body"], "Gate B closed");
        assert_eq!(body["audience"]["kind"], "branch");
        assert_eq!(body["audience"]["id"], "branch-1");
        assert_eq!(body.get("recipients"), None);
    }

    #[test]
    fn publish_notice_rejects_blank_overlong_and_bad_audience_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_notice(
                "   ",
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice title is required".into()))
        );
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "   ",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice body is required".into()))
        );
        let long_title = "x".repeat(161);
        assert_eq!(
            run(port.publish_notice(
                &long_title,
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice title is too long".into()))
        );
        let emoji_title = "\u{1f600}".repeat(81);
        assert_eq!(
            run(port.publish_notice(
                &emoji_title,
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice title is too long".into()))
        );
        let long_body = "x".repeat(5001);
        assert_eq!(
            run(port.publish_notice(
                "Title",
                &long_body,
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice body is too long".into()))
        );
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Branch,
                "",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice audience is required".into()))
        );
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Branch,
                "branch-1",
                "short"
            )),
            Err(AppsError::Invalid("a valid posting key is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn publish_notice_maps_rate_limit_and_validation_without_success() {
        let limited = Stub::new(vec![reply(
            429,
            r#"{"error":{"code":"NOTICE_RATE_LIMIT","message":"Too many notices. Wait a moment and try again."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], limited);
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Conflict(
                "Too many notices. Wait a moment and try again.".into()
            ))
        );

        let invalid = Stub::new(vec![reply(
            422,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Provide a notice title."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], invalid);
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("Provide a notice title.".into()))
        );
    }

    #[test]
    fn publish_notice_rejects_malformed_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"notice-1","recipientCount":-1}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Unavailable("malformed notice receipt".into()))
        );
    }

    #[test]
    fn set_reaction_posts_active_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![
            reply(
                200,
                r#"{"data":{"id":"post-1","version":3,"status":"active"}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"post-1","version":4,"status":"inactive"}}"#,
            ),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let on = run(port.set_post_reaction("post-1", true, "key-00000001"))
            .expect("reaction on");
        assert_eq!(on.id, "post-1");
        assert_eq!(on.version, 3);
        assert_eq!(on.status, "active");
        let off = run(port.set_post_reaction("post-1", false, "key-00000002"))
            .expect("reaction off");
        assert_eq!(off.status, "inactive");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 2);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post-1/reactions"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let on_body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(on_body["active"], true);
        let off_body: Value = serde_json::from_str(&logged[1].3).expect("json body");
        assert_eq!(off_body["active"], false);
    }

    #[test]
    fn set_follow_posts_active_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![
            reply(
                200,
                r#"{"data":{"id":"post-1","version":2,"status":"followed"}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"post-1","version":3,"status":"unfollowed"}}"#,
            ),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let on = run(port.set_post_follow("post-1", true, "key-00000001")).expect("follow on");
        assert_eq!(on.status, "followed");
        let off = run(port.set_post_follow("post-1", false, "key-00000002"))
            .expect("follow off");
        assert_eq!(off.status, "unfollowed");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 2);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post-1/follows"
        );
        let on_body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(on_body["active"], true);
        let off_body: Value = serde_json::from_str(&logged[1].3).expect("json body");
        assert_eq!(off_body["active"], false);
    }

    #[test]
    fn set_post_state_rejects_bad_refs_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(matches!(
            run(port.set_post_reaction("", true, "key-00000001")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.set_post_follow("post-1", true, "short")),
            Err(AppsError::Invalid(_))
        ));
        assert!(calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn set_post_state_maps_forbidden_and_malformed_receipts() {
        let denied = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(
                403,
                r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot change this post."}}"#,
            )]),
        );
        assert_eq!(
            run(denied.set_post_reaction("post-1", true, "key-00000001")),
            Err(AppsError::Forbidden(
                "Your role cannot change this post.".into()
            ))
        );
        let wrong_status = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(
                200,
                r#"{"data":{"id":"post-1","version":3,"status":"inactive"}}"#,
            )]),
        );
        assert!(matches!(
            run(wrong_status.set_post_reaction("post-1", true, "key-00000001")),
            Err(AppsError::Unavailable(_))
        ));
        let wrong_id = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(
                200,
                r#"{"data":{"id":"post-2","version":3,"status":"followed"}}"#,
            )]),
        );
        assert!(matches!(
            run(wrong_id.set_post_follow("post-1", true, "key-00000001")),
            Err(AppsError::Unavailable(_))
        ));
    }

    #[test]
    fn notice_audiences_follow_context_scope() {
        let plain = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        assert_eq!(plain.company_audience(), None);
        assert_eq!(plain.branch_audience(), None);
        assert_eq!(plain.department_audience(), None);

        let ctx = Context::new("company-1", "assign", 1, 1, None, None).expect("context");
        let company =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                .with_context(ctx);
        assert_eq!(company.company_audience(), Some("company-1".into()));
        assert_eq!(company.branch_audience(), None);
        assert_eq!(company.department_audience(), None);

        let ctx = Context::new(
            "company-1",
            "assign",
            1,
            1,
            Some("branch-1".into()),
            None,
        )
        .expect("context");
        let branch =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                .with_context(ctx);
        assert_eq!(branch.company_audience(), None);
        assert_eq!(branch.branch_audience(), Some("branch-1".into()));
        assert_eq!(branch.department_audience(), None);

        let ctx = Context::new(
            "company-1",
            "assign",
            1,
            1,
            Some("branch-1".into()),
            Some("dept-1".into()),
        )
        .expect("context");
        let dept = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
            .with_context(ctx);
        assert_eq!(dept.company_audience(), None);
        assert_eq!(dept.branch_audience(), None);
        assert_eq!(dept.department_audience(), Some("dept-1".into()));
    }

    #[test]
    fn notifications_page_parses_rows_cursor_and_request_shape() {
        let body = r#"{"data":{"items":[{"id":"n2","eventId":"e2","category":"work","message":"Gate B closed","href":null,"createdAt":200,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t2"},{"id":"n1","eventId":"e1","category":"notice","message":"Road closure","href":"/holdings/acme/home","createdAt":100,"readAt":150,"archivedAt":null,"sourceType":"notice","sourceId":"nt1"}],"hasMore":true,"nextCursor":"100:n1"}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_notifications(
            NotificationView::All,
            Some(NotificationCategory::Work),
            Some("  gate "),
            Some("200:n2"),
        ))
        .expect("notification page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "n2");
        assert_eq!(page.items[0].message, "Gate B closed");
        assert_eq!(page.items[0].href, None);
        assert_eq!(page.items[0].read_at, None);
        assert_eq!(page.items[0].archived_at, None);
        assert_eq!(page.items[1].read_at, Some(150));
        assert_eq!(page.items[1].href, Some("/holdings/acme/home".to_owned()));
        assert_eq!(page.next_cursor, Some("100:n1".to_owned()));
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notifications?view=all&limit=100&category=work&search=gate&cursor=200%3An2"
        );
    }

    #[test]
    fn notifications_reject_malformed_rows_cursors_and_dupes() {
        let cases = [
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"work","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"work","message":"Row","createdAt":1,"readAt":"soon","archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"work","message":"Row","createdAt":-1,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"other","message":"Row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"work","message":"Row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"},{"id":"n1","eventId":"e2","category":"work","message":"Again","createdAt":2,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[],"hasMore":true,"nextCursor":null}}"#,
            r#"{"data":{"items":[]}}"#,
        ];
        for body in cases {
            let port = HttpAppsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![],
                Stub::new(vec![reply(200, body)]),
            );
            assert!(matches!(
                run(port.list_notifications(NotificationView::Unread, None, None, None)),
                Err(AppsError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn notifications_map_errors_and_reject_bad_filters_without_a_call() {
        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in required."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(port.list_notifications(NotificationView::Unread, None, None, None)),
            Err(AppsError::Unauthorized)
        );
        let forbidden = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your current role cannot view these notifications."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], forbidden);
        assert_eq!(
            run(port.list_notifications(NotificationView::Unread, None, None, None)),
            Err(AppsError::Forbidden(
                "Your current role cannot view these notifications.".into()
            ))
        );
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_notifications(
                NotificationView::Unread,
                None,
                Some(&"x".repeat(181)),
                None
            )),
            Err(AppsError::Invalid("notification search is invalid".into()))
        );
        assert_eq!(
            run(port.list_notifications(
                NotificationView::Unread,
                None,
                Some("bad\u{1}term"),
                None
            )),
            Err(AppsError::Invalid("notification search is invalid".into()))
        );
        assert_eq!(
            run(port.list_notifications(
                NotificationView::Unread,
                None,
                None,
                Some(&"x".repeat(4_225))
            )),
            Err(AppsError::Invalid("notification cursor is invalid".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn notification_state_posts_read_archive_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"n1","readAt":111,"archivedAt":null}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.set_notification_state("n1", Some(true), None, "key-00000001"))
            .expect("read receipt");
        assert_eq!(receipt.id, "n1");
        assert_eq!(receipt.read_at, Some(111));
        assert_eq!(receipt.archived_at, None);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notifications/n1/state"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["read"], true);
        assert_eq!(body.get("archived"), None);
        drop(logged);

        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"n1","readAt":null,"archivedAt":222}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.set_notification_state("n1", None, Some(true), "key-00000001"))
            .expect("archive receipt");
        assert_eq!(receipt.read_at, None);
        assert_eq!(receipt.archived_at, Some(222));
        let logged = calls.lock().expect("calls lock");
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["archived"], true);
        assert_eq!(body.get("read"), None);
    }

    #[test]
    fn notification_state_rejects_empty_state_and_mismatched_receipt() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.set_notification_state("n1", None, None, "key-00000001")),
            Err(AppsError::Invalid("notification state is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);

        let wrong = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"n2","readAt":111,"archivedAt":null}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], wrong);
        assert_eq!(
            run(port.set_notification_state("n1", Some(true), None, "key-00000001")),
            Err(AppsError::Unavailable(
                "malformed notification receipt".into()
            ))
        );

        let forbidden = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot change this notification."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], forbidden);
        assert_eq!(
            run(port.set_notification_state("n1", Some(true), None, "key-00000001")),
            Err(AppsError::Forbidden(
                "Your role cannot change this notification.".into()
            ))
        );
    }
}
