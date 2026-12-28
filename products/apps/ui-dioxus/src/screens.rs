use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::Value;

use crate::calendar::Calendar;
use crate::compose::{
    PostCompose, PostDraftCompose, bump_shared_feed_revision, shared_feed_revision,
};
use crate::feed_actions::{
    CommentRecordActions, PostRecordActions, PostRevisionList, ReportForm, TopicFollowForm,
    shared_feed_action_revision,
};
use crate::port::{
    AppsError, AppsPort, CommentPage, InboxPerson, MenuFieldDef, MenuFieldKind, Notice,
    NoticeAudience, NoticePage, Notification, NotificationCategory, NotificationPage,
    NotificationView, Post, PostComment, PostPage, PublishedMenu, PublishedMenuPage,
    PublishedMenuSummary, SubmittedMenu,
};
use crate::staff::StaffTaskList;

const CSS: &str = include_str!("apps.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub meta: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a AppsError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, AppsError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &AppsError) -> String {
    match error {
        AppsError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        AppsError::NotFound => "That record was not found.".to_owned(),
        AppsError::Unavailable(message) => message.clone(),
        AppsError::Invalid(message) => message.clone(),
        AppsError::Conflict(message) => message.clone(),
        AppsError::Forbidden(message) => message.clone(),
        AppsError::BroadcastScope(message) => message.clone(),
    }
}

pub fn retryable(error: &AppsError) -> bool {
    matches!(
        error,
        AppsError::Unauthorized
            | AppsError::Forbidden(_)
            | AppsError::BroadcastScope(_)
            | AppsError::Unavailable(_)
    )
}

pub fn field_text(field: &MenuFieldDef) -> String {
    match &field.default {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) => value
            .as_i64()
            .map(|number| number.to_string())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn field_flag(field: &MenuFieldDef) -> bool {
    matches!(&field.default, Some(Value::Bool(value)) if *value)
}

pub fn kind_hint(kind: MenuFieldKind) -> &'static str {
    match kind {
        MenuFieldKind::Text => "Text",
        MenuFieldKind::Number => "Whole number",
        MenuFieldKind::Money => "Whole amount in minor units",
        MenuFieldKind::Boolean => "",
        MenuFieldKind::Date => "YYYY-MM-DD",
    }
}

fn valid_date_text(value: &str) -> bool {
    if !value.is_ascii() {
        return false;
    }
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = value[..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if year < 1 || !(1..=12).contains(&month) || day < 1 {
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
    day <= days
}

fn length_error(field: &MenuFieldDef, len: i64) -> Option<String> {
    if field.min_length.is_some_and(|min| len < min) {
        return Some(format!(
            "{} needs at least {} characters.",
            field.label,
            field.min_length.unwrap_or_default()
        ));
    }
    if field.max_length.is_some_and(|max| len > max) {
        return Some(format!(
            "{} allows at most {} characters.",
            field.label,
            field.max_length.unwrap_or_default()
        ));
    }
    None
}

pub fn parse_field(field: &MenuFieldDef, raw: &str) -> Result<Option<Value>, String> {
    match field.kind {
        MenuFieldKind::Text => {
            if raw.trim().is_empty() {
                return Ok(None);
            }
            if raw.chars().count() > 4000
                || raw.chars().any(|character| {
                    character.is_control() && character != '\n' && character != '\t'
                })
            {
                return Err(format!(
                    "{} has unsupported characters or is too long.",
                    field.label
                ));
            }
            if let Some(error) = length_error(field, raw.chars().count() as i64) {
                return Err(error);
            }
            Ok(Some(Value::String(raw.to_owned())))
        }
        MenuFieldKind::Date => {
            let text = raw.trim();
            if text.is_empty() {
                return Ok(None);
            }
            if !valid_date_text(text) {
                return Err(format!("{} needs a valid date as YYYY-MM-DD.", field.label));
            }
            if let Some(error) = length_error(field, text.chars().count() as i64) {
                return Err(error);
            }
            Ok(Some(Value::String(text.to_owned())))
        }
        MenuFieldKind::Number | MenuFieldKind::Money => {
            let text = raw.trim();
            if text.is_empty() {
                return Ok(None);
            }
            let digits = text.strip_prefix('-').unwrap_or(text);
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(format!("{} needs a whole number.", field.label));
            }
            let number: i64 = text
                .parse()
                .map_err(|_| format!("{} needs a whole number.", field.label))?;
            if field.min_value.is_some_and(|min| number < min) {
                return Err(format!(
                    "{} must be at least {}.",
                    field.label,
                    field.min_value.unwrap_or_default()
                ));
            }
            if field.max_value.is_some_and(|max| number > max) {
                return Err(format!(
                    "{} must be at most {}.",
                    field.label,
                    field.max_value.unwrap_or_default()
                ));
            }
            Ok(Some(Value::from(number)))
        }
        MenuFieldKind::Boolean => Err(format!("{} is a yes-or-no field.", field.label)),
    }
}

pub const FIELD_BLOCKED: &str =
    "This form includes a field that is not available for your account. Submission is blocked.";

pub const UNCERTAIN_LINE: &str = "Result unknown — this submission may already have been recorded. Try again resends exactly these entries under the same reference, so it cannot record a duplicate. Entries are locked until this resolves; another form cannot be opened until then.";

fn collect_values(
    menu: &PublishedMenu,
    texts: &BTreeMap<String, String>,
    flags: &BTreeMap<String, bool>,
) -> Result<BTreeMap<String, Value>, Vec<(String, String)>> {
    if menu.submit_blocked() {
        return Err(vec![(String::new(), FIELD_BLOCKED.to_owned())]);
    }
    let known: std::collections::BTreeSet<&str> = menu
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut errors: Vec<(String, String)> = Vec::new();
    for name in texts.keys() {
        if !known.contains(name.as_str()) {
            errors.push((name.clone(), format!("Unknown field {name}.")));
        }
    }
    for name in flags.keys() {
        if !known.contains(name.as_str()) {
            errors.push((name.clone(), format!("Unknown field {name}.")));
        }
    }
    let mut values: BTreeMap<String, Value> = BTreeMap::new();
    for field in menu.fields.iter().filter(|field| field.visible()) {
        if field.kind == MenuFieldKind::Boolean {
            let flag = flags
                .get(&field.name)
                .copied()
                .unwrap_or_else(|| field_flag(field));
            values.insert(field.name.clone(), Value::Bool(flag));
            continue;
        }
        let raw = texts
            .get(&field.name)
            .cloned()
            .unwrap_or_else(|| field_text(field));
        match parse_field(field, &raw) {
            Ok(Some(value)) => {
                values.insert(field.name.clone(), value);
            }
            Ok(None) => {
                if field.required {
                    errors.push((field.name.clone(), format!("{} is required.", field.label)));
                }
            }
            Err(error) => errors.push((field.name.clone(), error)),
        }
    }
    if errors.is_empty() {
        Ok(values)
    } else {
        Err(errors)
    }
}

pub fn build_values(
    menu: &PublishedMenu,
    texts: &BTreeMap<String, String>,
    flags: &BTreeMap<String, bool>,
) -> Result<BTreeMap<String, Value>, Vec<String>> {
    collect_values(menu, texts, flags).map_err(|errors| {
        errors
            .into_iter()
            .map(|(_, message)| message)
            .collect::<Vec<String>>()
    })
}

pub fn field_errors(
    menu: &PublishedMenu,
    texts: &BTreeMap<String, String>,
    flags: &BTreeMap<String, bool>,
) -> BTreeMap<String, String> {
    let visible: std::collections::BTreeSet<&str> = menu
        .visible_fields()
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    match collect_values(menu, texts, flags) {
        Ok(_) => BTreeMap::new(),
        Err(errors) => errors
            .into_iter()
            .filter(|(name, _)| visible.contains(name.as_str()))
            .collect(),
    }
}

pub fn post_row(post: &Post) -> Row {
    Row {
        id: post.id.clone(),
        title: post.author_name.clone(),
        sub: join_bits(&[&post.kind, &post.audience]),
        meta: format!("{} comments", post.comment_count),
    }
}

pub fn notice_row(notice: &Notice) -> Row {
    Row {
        id: notice.id.clone(),
        title: notice.title.clone(),
        sub: format!("{} accepted", notice.accepted),
        meta: format!("{} delivered", notice.delivered),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn post_rows(page: &PostPage) -> Vec<Row> {
    page.items.iter().map(post_row).collect()
}

pub fn join_posts(pages: Vec<PostPage>) -> PostPage {
    let mut items: Vec<Post> = Vec::new();
    let mut next_cursor: Option<String> = None;
    for page in pages {
        next_cursor = page.next_cursor;
        for post in page.items {
            if !items.iter().any(|seen| seen.id == post.id) {
                items.push(post);
            }
        }
    }
    PostPage { items, next_cursor }
}

pub fn posts_cursor(current: Option<&str>, page: &PostPage) -> Option<String> {
    page.next_cursor
        .clone()
        .filter(|cursor| !cursor.is_empty() && Some(cursor.as_str()) != current)
}

pub const COMMENT_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this comment may already have been posted. Try again resends exactly this text and reply target under the same reference, so it cannot post a duplicate. Posting is locked until this resolves; opening another post discards the held reference.";

pub fn comment_row(comment: &PostComment) -> Row {
    Row {
        id: comment.id.clone(),
        title: comment.author_name.clone(),
        sub: comment.body.clone(),
        meta: match &comment.parent_author_name {
            Some(parent) => format!("Reply to {parent}"),
            None => String::new(),
        },
    }
}

pub fn comment_rows(page: &CommentPage) -> Vec<Row> {
    page.items.iter().map(comment_row).collect()
}

pub fn join_comments(pages: Vec<CommentPage>) -> CommentPage {
    let mut items: Vec<PostComment> = Vec::new();
    let mut next_cursor: Option<String> = None;
    for page in pages {
        next_cursor = page.next_cursor;
        for comment in page.items {
            if !items.iter().any(|seen| seen.id == comment.id) {
                items.push(comment);
            }
        }
    }
    CommentPage { items, next_cursor }
}

pub fn comments_cursor(current: Option<&str>, page: &CommentPage) -> Option<String> {
    page.next_cursor
        .clone()
        .filter(|cursor| !cursor.is_empty() && Some(cursor.as_str()) != current)
}

pub type CommentKey = (String, String);

static COMMENT_REVISIONS: GlobalSignal<BTreeMap<CommentKey, u64>> =
    GlobalSignal::new(|| BTreeMap::<CommentKey, u64>::new());

pub fn revision_of(map: &BTreeMap<CommentKey, u64>, key: &CommentKey) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_revision(map: &mut BTreeMap<CommentKey, u64>, key: &CommentKey) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.clone(), next);
}

pub(crate) fn shared_revision(key: &CommentKey) -> u64 {
    let store = COMMENT_REVISIONS.read();
    revision_of(&store, key)
}

pub(crate) fn bump_shared_revision(key: &CommentKey) {
    let mut store = COMMENT_REVISIONS.write();
    bump_revision(&mut store, key);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentIntent {
    pub post_id: String,
    pub body: String,
    pub parent_comment_id: Option<String>,
}

pub fn same_comment_intent(
    held: &CommentIntent,
    post_id: &str,
    body: &str,
    parent_comment_id: Option<&str>,
) -> bool {
    held.post_id == post_id
        && held.body == body
        && held.parent_comment_id.as_deref() == parent_comment_id
}

pub fn comment_locked(
    held: Option<&CommentIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn reply_escape_clears(reply_set: bool, submitting: bool, locked: bool) -> bool {
    reply_set && !submitting && !locked
}

pub fn comment_draft(body: &str) -> Result<String, String> {
    let text = crate::compose::js_trim(body);
    if text.is_empty() {
        return Err("Write a comment first.".to_owned());
    }
    if text.chars().count() > 24_000 {
        return Err("Keep comments shorter than that.".to_owned());
    }
    Ok(text.to_owned())
}

pub fn notice_rows(page: &NoticePage) -> Vec<Row> {
    page.items.iter().map(notice_row).collect()
}

pub const ACTION_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this change may already have been recorded. Try again resends exactly this state under the same reference, so it cannot record a duplicate. Changes are locked until this resolves; opening another post discards the held reference.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostActionKind {
    Appreciate,
    Follow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostActionIntent {
    pub post_id: String,
    pub kind: PostActionKind,
    pub active: bool,
}

pub fn same_action_intent(
    held: &PostActionIntent,
    post_id: &str,
    kind: PostActionKind,
    active: bool,
) -> bool {
    held.post_id == post_id && held.kind == kind && held.active == active
}

pub fn action_locked(
    held: Option<&PostActionIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn count_after(count: i64, was: bool, active: bool) -> i64 {
    match (was, active) {
        (false, true) => count.saturating_add(1),
        (true, false) => (count - 1).max(0),
        _ => count.max(0),
    }
}

pub fn action_notice(kind: PostActionKind, active: bool) -> &'static str {
    match (kind, active) {
        (PostActionKind::Appreciate, true) => "Appreciation added.",
        (PostActionKind::Appreciate, false) => "Appreciation removed.",
        (PostActionKind::Follow, true) => "Following this post.",
        (PostActionKind::Follow, false) => "Unfollowed this post.",
    }
}

pub fn reaction_label(appreciated: bool) -> &'static str {
    if appreciated {
        "Appreciated"
    } else {
        "Appreciate"
    }
}

pub fn follow_label(followed: bool) -> &'static str {
    if followed {
        "Following"
    } else {
        "Follow"
    }
}

pub const NOTIFICATION_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this notification change may already have been recorded. Try again resends exactly this state under the same reference, so it cannot record a duplicate. Changes are locked until this resolves; changing the inbox filter or workspace scope discards the held reference.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationStateIntent {
    pub id: String,
    pub read: Option<bool>,
    pub archived: Option<bool>,
}

pub fn same_notification_intent(
    held: &NotificationStateIntent,
    id: &str,
    read: Option<bool>,
    archived: Option<bool>,
) -> bool {
    held.id == id && held.read == read && held.archived == archived
}

pub fn state_locked(
    held: Option<&NotificationStateIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn notification_state_line(read: Option<bool>, archived: Option<bool>) -> &'static str {
    match (read, archived) {
        (_, Some(true)) => "Notification archived.",
        (Some(true), _) => "Marked read.",
        (Some(false), None) => "Marked unread.",
        _ => "Notification updated.",
    }
}

pub fn notification_row(item: &Notification) -> Row {
    Row {
        id: item.id.clone(),
        title: item.message.clone(),
        sub: item.category.clone(),
        meta: if item.read_at.is_none() {
            "Unread".to_owned()
        } else {
            "Read".to_owned()
        },
    }
}

pub fn notification_rows(page: &NotificationPage) -> Vec<Row> {
    page.items.iter().map(notification_row).collect()
}

pub fn notification_link(item: &Notification, blocked: bool) -> Option<String> {
    if blocked {
        return None;
    }
    let href = item.href.as_deref()?;
    if href.is_empty() || href.len() > 500 || !href.starts_with('/') {
        return None;
    }
    if href.starts_with("//")
        || href.starts_with("/\\")
        || href.contains('\\')
        || href
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return None;
    }
    if let Some(tail) = href.get(1..4) {
        let tail = tail.to_ascii_lowercase();
        if tail == "%2f" || tail == "%5c" {
            return None;
        }
    }
    Some(href.to_owned())
}

pub fn join_notifications(pages: Vec<NotificationPage>) -> NotificationPage {
    let mut items: Vec<Notification> = Vec::new();
    let mut next_cursor: Option<String> = None;
    for page in pages {
        next_cursor = page.next_cursor;
        for item in page.items {
            if !items.iter().any(|seen| seen.id == item.id) {
                items.push(item);
            }
        }
    }
    NotificationPage { items, next_cursor }
}

pub fn notifications_cursor(
    current: Option<&str>,
    page: &NotificationPage,
) -> Option<String> {
    page.next_cursor
        .clone()
        .filter(|cursor| !cursor.is_empty() && Some(cursor.as_str()) != current)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Posts,
    Notices,
}

impl Scope {
    pub fn includes(&self, is_post: bool) -> bool {
        match self {
            Scope::All => true,
            Scope::Posts => is_post,
            Scope::Notices => !is_post,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    Post(String),
    Notice(String),
}

impl Launch {
    pub fn id(&self) -> &str {
        match self {
            Launch::Post(id) | Launch::Notice(id) => id,
        }
    }

    pub fn is_post(&self) -> bool {
        matches!(self, Launch::Post(_))
    }

    pub fn tag(&self) -> &'static str {
        if self.is_post() { "Post" } else { "Notice" }
    }

    pub fn key(&self) -> String {
        format!("{}-{}", self.tag(), self.id())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub row: Row,
    pub launch: Launch,
}

pub fn finds(row: &Row, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    [
        row.id.as_str(),
        row.title.as_str(),
        row.sub.as_str(),
        row.meta.as_str(),
    ]
    .iter()
    .any(|field| field.to_lowercase().contains(&needle))
}

pub fn filter_rows(rows: Vec<Row>, query: &str) -> Vec<Row> {
    rows.into_iter().filter(|row| finds(row, query)).collect()
}

pub fn showing_line(shown: usize, total: Option<usize>, one: &str, many: &str) -> String {
    match total {
        Some(total) if total != shown => {
            let noun = if total == 1 { one } else { many };
            format!("Showing {shown} of {total} {noun}")
        }
        _ => {
            let noun = if shown == 1 { one } else { many };
            format!("Showing {shown} {noun}")
        }
    }
}

pub fn discover(
    posts: Option<&PostPage>,
    notices: Option<&NoticePage>,
    query: &str,
    scope: Scope,
) -> Vec<Hit> {
    let mut hits = Vec::new();
    if scope.includes(true) {
        if let Some(page) = posts {
            for row in post_rows(page) {
                if finds(&row, query) {
                    hits.push(Hit {
                        launch: Launch::Post(row.id.clone()),
                        row,
                    });
                }
            }
        }
    }
    if scope.includes(false) {
        if let Some(page) = notices {
            for row in notice_rows(page) {
                if finds(&row, query) {
                    hits.push(Hit {
                        launch: Launch::Notice(row.id.clone()),
                        row,
                    });
                }
            }
        }
    }
    hits
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more { "More available" } else { "Loaded" };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "app-head",
            p { class: "app-eyebrow", "Apps · {slug}" }
            h1 { class: "app-title", "{title}" }
        }
    }
}

pub(crate) fn fail_block(error: &AppsError, retry: Callback<()>) -> Element {
    if *error == AppsError::Unauthorized {
        rsx! {
            div { class: "app-signin", role: "alert",
                p { class: "app-signin-title", "Sign-in required" }
                p { class: "app-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "app-btn app-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "app-load-error",
                p { class: "app-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn post_detail(post: &Post) -> Element {
    rsx! {
        dl { class: "app-fields",
            div { class: "app-field", dt { "Author" } dd { "{post.author_name}" } }
            div { class: "app-field", dt { "Kind" } dd { "{post.kind}" } }
            div { class: "app-field", dt { "Audience" } dd { "{post.audience}" } }
            div { class: "app-field", dt { "Body" } dd { "{post.body}" } }
            div { class: "app-field", dt { "Comments" } dd { "{post.comment_count}" } }
        }
    }
}

fn notice_detail(notice: &Notice) -> Element {
    rsx! {
        dl { class: "app-fields",
            div { class: "app-field", dt { "Title" } dd { "{notice.title}" } }
            div { class: "app-field", dt { "Body" } dd { "{notice.body}" } }
            div { class: "app-field", dt { "Accepted" } dd { "{notice.accepted}" } }
            div { class: "app-field", dt { "Delivered" } dd { "{notice.delivered}" } }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "app-empty",
            p { class: "app-empty-title", "{title}" }
            p { class: "app-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[derive(Clone)]
struct AppsPortRef(Arc<dyn AppsPort>);

impl PartialEq for AppsPortRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn HomeCompose(port: AppsPortRef, holding_slug: String) -> Element {
    PostCompose(port.0, holding_slug, "home")
}

#[component]
fn HomeDrafts(port: AppsPortRef, holding_slug: String) -> Element {
    PostDraftCompose(port.0, holding_slug, "home")
}

#[component]
fn HomeCalendar(port: AppsPortRef, holding_slug: String, offset_min: i32) -> Element {
    Calendar(port.0, holding_slug, offset_min)
}

#[component]
fn HomeMenu(port: AppsPortRef, holding_slug: String) -> Element {
    MenuForm(port.0, holding_slug)
}

#[component]
fn HomeNotes(port: AppsPortRef, holding_slug: String) -> Element {
    NotificationList(port.0, holding_slug)
}

#[component]
fn HomeStaff(port: AppsPortRef, holding_slug: String) -> Element {
    StaffTaskList(port.0, holding_slug, "all", String::new(), false)
}

#[component]
fn HomeComments(port: AppsPortRef, holding_slug: String, post_id: String) -> Element {
    PostComments(port.0, holding_slug, post_id, "home")
}

#[component]
fn HomePostActions(port: AppsPortRef, holding_slug: String, post: Post) -> Element {
    PostActions(port.0, holding_slug, post)
}

#[allow(non_snake_case)]
pub fn AppsHome(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut want_posts = use_signal(|| 1usize);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let posts: Resource<(String, Result<PostPage, AppsError>)> = use_resource(move || async move {
        let p = live_port.read().clone();
        let stamp = key_stamp.read().clone();
        let want = *want_posts.read();
        let mut got: Vec<PostPage> = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..want {
            match p.list_posts(cursor.as_deref()).await {
                Ok(page) => {
                    let next = posts_cursor(cursor.as_deref(), &page);
                    let done = next.is_none();
                    got.push(page);
                    cursor = next;
                    if done {
                        break;
                    }
                }
                Err(error) => return (stamp, Err(error)),
            }
        }
        let mut joined = join_posts(got);
        joined.next_cursor = cursor;
        (stamp, Ok(joined))
    });
    let mut shown_posts = use_signal(|| None::<(String, PostPage)>);
    use_effect(move || {
        let got = posts.read().clone();
        if let Some((stamp, Ok(page))) = got {
            if stamp == *key_stamp.read() {
                shown_posts.set(Some((stamp, page)));
            }
        }
    });
    let notices = use_resource(move || async move {
        let p = live_port.read().clone();
        let stamp = key_stamp.read().clone();
        let result = p.list_notices().await;
        (stamp, result)
    });
    let notice_stamp_home = menu_stamp(&holding_slug, &port.scope_stamp());
    let notice_stamp_home_key = notice_stamp_home.clone();
    let mut seen_notice_home = use_signal(move || shared_notice_revision(&notice_stamp_home));
    use_effect(move || {
        let current = shared_notice_revision(&notice_stamp_home_key);
        if *seen_notice_home.read() == current {
            return;
        }
        seen_notice_home.set(current);
        let mut next = notices;
        next.restart();
    });
    let mut query = use_signal(|| String::new());
    let mut scope = use_signal(|| Scope::All);
    let mut opened = use_signal(|| None::<Launch>);
    let feed_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut seen_feed = use_signal(move || shared_feed_revision(&feed_stamp));
    let feed_stamp_key = menu_stamp(&holding_slug, &port.scope_stamp());
    use_effect(move || {
        let current = shared_feed_revision(&feed_stamp_key);
        if *seen_feed.read() == current {
            return;
        }
        seen_feed.set(current);
        let mut next = posts;
        next.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        let got_posts = posts.read().clone();
        let got_notices = notices.read().clone();
        let post_error = match &got_posts {
            Some((stamp, Err(error))) if *stamp == current => Some(error.clone()),
            _ => None,
        };
        let notice_error = match &got_notices {
            Some((stamp, Err(error))) if *stamp == current => Some(error.clone()),
            _ => None,
        };
        if list_cleared(post_error.as_ref()) || list_cleared(notice_error.as_ref()) {
            if shown_posts.read().is_some() {
                shown_posts.set(None);
            }
            if opened.read().is_some() {
                opened.set(None);
            }
            if !query.read().is_empty() {
                query.set(String::new());
            }
            if *scope.read() != Scope::All {
                scope.set(Scope::All);
            }
        }
    });
    let post_record = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = (key_stamp.read().clone(), opened.read().clone());
        let result = match &key.1 {
            Some(Launch::Post(id)) => p.get_post(id).await,
            _ => Ok(None),
        };
        (key, result)
    });
    let notice_record = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = (key_stamp.read().clone(), opened.read().clone());
        let result = match &key.1 {
            Some(Launch::Notice(id)) => p.get_notice(id).await,
            _ => Ok(None),
        };
        (key, result)
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown_posts.set(None);
        opened.set(None);
        query.set(String::new());
        scope.set(Scope::All);
        want_posts.set(1);
        let mut next = posts;
        next.restart();
        let mut again = notices;
        again.restart();
        let mut rec = post_record;
        rec.restart();
        let mut rec_notice = notice_record;
        rec_notice.restart();
    });
    let got_posts = posts.read().clone();
    let posts_fresh: Option<Result<PostPage, AppsError>> = match &got_posts {
        Some((stamp, result)) if *stamp == current_stamp => Some(result.clone()),
        _ => None,
    };
    let post_error_now = match &posts_fresh {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let shown_posts_now = if list_cleared(post_error_now.as_ref()) {
        None
    } else {
        shown_posts
            .read()
            .clone()
            .and_then(|(stamp, page)| if stamp == current_stamp { Some(page) } else { None })
    };
    let (post_value, post_caption) = match &shown_posts_now {
        Some(page) => tile(View::Ready(page), |page: &PostPage| {
            (page.items.len(), page.next_cursor.is_some())
        }),
        None => tile(view(posts_fresh.as_ref()), |page: &PostPage| {
            (page.items.len(), page.next_cursor.is_some())
        }),
    };
    let posts_busy = posts_fresh.is_none();
    let posts_more = shown_posts_now
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let got_notices = notices.read().clone();
    let notices_fresh: Option<Result<NoticePage, AppsError>> = match &got_notices {
        Some((stamp, result)) if *stamp == current_stamp => Some(result.clone()),
        _ => None,
    };
    let (notice_value, notice_caption) =
        tile(view(notices_fresh.as_ref()), |page: &NoticePage| {
            (page.items.len(), false)
        });
    let post_page = shown_posts_now.as_ref().or(match &posts_fresh {
        Some(Ok(page)) => Some(page),
        _ => None,
    });
    let post_error = post_error_now.clone();
    let notice_page = match &notices_fresh {
        Some(Ok(page)) => Some(page),
        _ => None,
    };
    let notice_error = match &notices_fresh {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let waiting = (shown_posts_now.is_none() && posts_fresh.is_none()) || notices_fresh.is_none();
    let query_text = query.read().clone();
    let scope_now = *scope.read();
    let hits = discover(post_page, notice_page, &query_text, scope_now);
    let opened_now = opened.read().clone();
    let got_post_record = post_record.read().clone();
    let post_record_now: Option<Result<Option<Post>, AppsError>> = match &got_post_record {
        Some((key, result)) if *key == (current_stamp.clone(), opened_now.clone()) => {
            Some(result.clone())
        }
        _ => None,
    };
    let got_notice_record = notice_record.read().clone();
    let notice_record_now: Option<Result<Option<Notice>, AppsError>> = match &got_notice_record {
        Some((key, result)) if *key == (current_stamp.clone(), opened_now.clone()) => {
            Some(result.clone())
        }
        _ => None,
    };
    let retry_posts = Callback::new(move |_: ()| {
        let mut r = posts;
        r.restart();
    });
    let load_more_posts = Callback::new(move |_: ()| {
        let next = *want_posts.read() + 1;
        want_posts.set(next);
        let mut r = posts;
        r.restart();
    });
    let retry_notices = Callback::new(move |_: ()| {
        let mut r = notices;
        r.restart();
    });
    let retry_post_record = Callback::new(move |_: ()| {
        let mut r = post_record;
        r.restart();
    });
    let retry_notice_record = Callback::new(move |_: ()| {
        let mut r = notice_record;
        r.restart();
    });
    let clear_search = Callback::new(move |_: ()| {
        query.set(String::new());
        scope.set(Scope::All);
    });
    let detail_title = opened_now
        .as_ref()
        .map(|launch| format!("{} {}", launch.tag(), launch.id()))
        .unwrap_or_default();
    let detail = match &opened_now {
        Some(Launch::Post(_)) => match view(post_record_now.as_ref()) {
            View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry_post_record),
            View::Ready(Some(post)) => rsx! {
                { post_detail(post) }
                HomePostActions { port: AppsPortRef(port.clone()), holding_slug: holding_slug.clone(), post: post.clone() }
            },
            View::Ready(None) => not_found("Post not found"),
        },
        Some(Launch::Notice(_)) => match view(notice_record_now.as_ref()) {
            View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry_notice_record),
            View::Ready(Some(notice)) => notice_detail(notice),
            View::Ready(None) => not_found("Notice not found"),
        },
        None => rsx! { div {} },
    };
    let no_matches = !waiting
        && post_error.is_none()
        && notice_error.is_none()
        && hits.is_empty()
        && (!query_text.trim().is_empty() || scope_now != Scope::All);
    let no_records = !waiting
        && post_error.is_none()
        && notice_error.is_none()
        && hits.is_empty()
        && !no_matches;
    let scoped_total = (if scope_now.includes(true) {
        post_page.map(|page| page.items.len())
    } else {
        Some(0)
    })
    .zip(if scope_now.includes(false) {
        notice_page.map(|page| page.items.len())
    } else {
        Some(0)
    })
    .map(|(posts, notices)| posts + notices);
    let opened_post_id = match &opened_now {
        Some(Launch::Post(id)) => Some(id.clone()),
        _ => None,
    };
    let post_detail_ready = opened_post_id.is_some()
        && matches!(view(post_record_now.as_ref()), View::Ready(Some(_)));
    let status_text =
        if list_cleared(post_error.as_ref()) || list_cleared(notice_error.as_ref()) {
            String::new()
        } else if waiting {
            "Loading…".to_owned()
        } else if let Some(launch) = &opened_now {
            format!("Opened {} {}", launch.tag(), launch.id())
        } else {
            showing_line(hits.len(), scoped_total, "result", "results")
        };
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if query.read().is_empty() {
                        opened.set(None);
                    } else {
                        query.set(String::new());
                    }
                }
            },
            style { "{CSS}" }
            {head("Apps home", &holding_slug)}
            section { class: "app-tiles", aria_label: "Apps summary",
                div { class: "app-tile",
                    span { class: "app-tile-label", "Posts" }
                    span { class: "app-tile-value", "{post_value}" }
                    span { class: "app-tile-caption", "{post_caption}" }
                }
                div { class: "app-tile",
                    span { class: "app-tile-label", "Notices" }
                    span { class: "app-tile-value", "{notice_value}" }
                    span { class: "app-tile-caption", "{notice_caption}" }
                }
            }
            HomeCompose { port: AppsPortRef(port.clone()), holding_slug: holding_slug.clone() }
            HomeDrafts { port: AppsPortRef(port.clone()), holding_slug: holding_slug.clone() }
            HomeCalendar { port: AppsPortRef(port.clone()), holding_slug: holding_slug.clone(), offset_min: 0 }
            section { class: "app-card", aria_label: "Find and open",
                h2 { class: "app-h2", "Find and open" }
                div { class: "app-search",
                    label { r#for: "app-query", "Search loaded posts and notices" }
                    div { class: "app-search-row",
                        input {
                            id: "app-query",
                            class: "app-input",
                            r#type: "search",
                            placeholder: "Author, title, kind or reference",
                            value: "{query_text}",
                            oninput: move |evt| query.set(evt.value()),
                        }
                        if !query_text.trim().is_empty() {
                            button {
                                class: "app-btn app-btn-ghost",
                                onclick: move |_| query.set(String::new()),
                                "Clear search"
                            }
                        }
                    }
                }
                div { class: "app-scope-row", role: "group", aria_label: "Show",
                    for (label, value) in [("All", Scope::All), ("Posts", Scope::Posts), ("Notices", Scope::Notices)] {
                        button {
                            key: "{label}",
                            class: if scope_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                            aria_pressed: if scope_now == value { "true" } else { "false" },
                            onclick: move |_| scope.set(value),
                            "{label}"
                        }
                    }
                }
                p { class: "app-muted", role: "status", "{status_text}" }
                if let Some(error) = &post_error {
                    {fail_block(error, retry_posts)}
                }
                if let Some(error) = &notice_error {
                    {fail_block(error, retry_notices)}
                }
                if no_records {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No posts or notices yet" }
                        p { class: "app-muted", "Posts and notices will appear here as soon as they arrive." }
                    }
                }
                if no_matches {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No matches" }
                        p { class: "app-muted", "Try a different search, or view everything." }
                        button {
                            class: "app-btn app-btn-ghost",
                            onclick: move |_| clear_search.call(()),
                            "View everything"
                        }
                    }
                }
                div { class: "app-rows",
                    for hit in hits.clone() {
                        button {
                            key: "{hit.launch.key()}",
                            class: if opened_now.as_ref() == Some(&hit.launch) { "app-row app-row-active" } else { "app-row" },
                            aria_pressed: if opened_now.as_ref() == Some(&hit.launch) { "true" } else { "false" },
                            onclick: move |_| opened.set(Some(hit.launch.clone())),
                            span {
                                span { class: "app-tag", "{hit.launch.tag()}" }
                                span { class: "app-row-title", "{hit.row.title}" }
                                span { class: "app-row-sub", "{hit.row.sub}" }
                            }
                            span { class: "app-row-amount", "{hit.row.meta}" }
                        }
                    }
                }
                if posts_more && scope_now.includes(true) {
                    button {
                        class: "app-btn app-btn-ghost app-more",
                        disabled: posts_busy,
                        onclick: move |_| load_more_posts.call(()),
                        if posts_busy { "Loading…" }
                        if !posts_busy { "Load more posts" }
                    }
                }
            }
            HomeMenu { port: AppsPortRef(port.clone()), holding_slug: holding_slug.clone() }
            HomeNotes { port: AppsPortRef(port.clone()), holding_slug: holding_slug.clone() }
            HomeStaff { port: AppsPortRef(port.clone()), holding_slug: holding_slug.clone() }
            if opened_now.is_some() {
                section { class: "app-card", aria_label: "Opened record",
                    h2 { class: "app-h2", "{detail_title}" }
                    {detail}
                    if post_detail_ready {
                        if let Some(post_id) = &opened_post_id {
                            HomeComments { port: AppsPortRef(port.clone()), holding_slug: holding_slug.clone(), post_id: post_id.clone() }
                        }
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| opened.set(None),
                        "Close"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut want_posts = use_signal(|| 1usize);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let list: Resource<(String, Result<PostPage, AppsError>)> = use_resource(move || async move {
        let p = live_port.read().clone();
        let stamp = key_stamp.read().clone();
        let want = *want_posts.read();
        let mut got: Vec<PostPage> = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..want {
            match p.list_posts(cursor.as_deref()).await {
                Ok(page) => {
                    let next = posts_cursor(cursor.as_deref(), &page);
                    let done = next.is_none();
                    got.push(page);
                    cursor = next;
                    if done {
                        break;
                    }
                }
                Err(error) => return (stamp, Err(error)),
            }
        }
        let mut joined = join_posts(got);
        joined.next_cursor = cursor;
        (stamp, Ok(joined))
    });
    let mut shown_posts = use_signal(|| None::<(String, PostPage)>);
    use_effect(move || {
        let got = list.read().clone();
        if let Some((stamp, Ok(page))) = got {
            if stamp == *key_stamp.read() {
                shown_posts.set(Some((stamp, page)));
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(|| String::new());
    let feed_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut seen_feed = use_signal(move || shared_feed_revision(&feed_stamp));
    let feed_stamp_key = menu_stamp(&holding_slug, &port.scope_stamp());
    use_effect(move || {
        let current = shared_feed_revision(&feed_stamp_key);
        if *seen_feed.read() == current {
            return;
        }
        seen_feed.set(current);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        let got = list.read().clone();
        let error = match &got {
            Some((stamp, Err(error))) if *stamp == current => Some(error.clone()),
            _ => None,
        };
        if list_cleared(error.as_ref()) {
            if shown_posts.read().is_some() {
                shown_posts.set(None);
            }
            if picked.read().is_some() {
                picked.set(None);
            }
            if !query.read().is_empty() {
                query.set(String::new());
            }
        }
    });
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = (key_stamp.read().clone(), picked.read().clone());
        let result = match &key.1 {
            Some(id) => p.get_post(id).await,
            None => Ok(None),
        };
        (key, result)
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown_posts.set(None);
        picked.set(None);
        query.set(String::new());
        want_posts.set(1);
        let mut next = list;
        next.restart();
        let mut again = record;
        again.restart();
    });
    let got = list.read().clone();
    let list_fresh: Option<Result<PostPage, AppsError>> = match &got {
        Some((stamp, result)) if *stamp == current_stamp => Some(result.clone()),
        _ => None,
    };
    let list_error_now = match &list_fresh {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let shown_now = if list_cleared(list_error_now.as_ref()) {
        None
    } else {
        shown_posts
            .read()
            .clone()
            .and_then(|(stamp, page)| if stamp == current_stamp { Some(page) } else { None })
    };
    let (rows, list_error) = match &shown_now {
        Some(page) => (post_rows(page), list_error_now.clone()),
        None => match view(list_fresh.as_ref()) {
            View::Ready(page) => (post_rows(page), None),
            View::Fail(error) => (Vec::new(), Some(error.clone())),
            View::Wait => (Vec::new(), None),
        },
    };
    let waiting = shown_now.is_none() && list_fresh.is_none();
    let busy = list_fresh.is_none();
    let loaded_posts = shown_now.as_ref().map(|page| page.items.len()).unwrap_or(0);
    let posts_more = shown_now
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let want = picked.read().clone();
    let query_text = query.read().clone();
    let hits = filter_rows(rows.clone(), &query_text);
    let status_text = if list_cleared(list_error.as_ref()) {
        String::new()
    } else if waiting {
        "Loading…".to_owned()
    } else if let Some(id) = &want {
        format!(
            "Opened Post {id}. {}",
            showing_line(hits.len(), Some(loaded_posts), "post", "posts")
        )
    } else if shown_now.is_some() {
        showing_line(hits.len(), Some(loaded_posts), "post", "posts")
    } else {
        String::new()
    };
    let no_matches = shown_now.is_some()
        && !query_text.trim().is_empty()
        && hits.is_empty()
        && list_error.is_none();
    let got_record = record.read().clone();
    let record_now: Option<Result<Option<Post>, AppsError>> = match &got_record {
        Some((key, result)) if *key == (current_stamp.clone(), want.clone()) => {
            Some(result.clone())
        }
        _ => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let load_more_posts = Callback::new(move |_: ()| {
        let next = *want_posts.read() + 1;
        want_posts.set(next);
        let mut r = list;
        r.restart();
    });
    let clear_query = Callback::new(move |_: ()| {
        query.set(String::new());
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if query.read().is_empty() {
                        picked.set(None);
                    } else {
                        query.set(String::new());
                    }
                }
            },
            style { "{CSS}" }
            {head("Posts", &holding_slug)}
            if shown_now.is_some() {
                { PostCompose(port.clone(), holding_slug.clone(), "list") }
            }
            section { class: "app-card", aria_label: "Posts",
                h2 { class: "app-h2", "Posts" }
                if shown_now.is_some() {
                    div { class: "app-search",
                        label { r#for: "app-post-query", "Search loaded posts" }
                        div { class: "app-search-row",
                            input {
                                id: "app-post-query",
                                class: "app-input",
                                r#type: "search",
                                placeholder: "Author, kind, audience or reference",
                                value: "{query_text}",
                                oninput: move |evt| query.set(evt.value()),
                            }
                            if !query_text.trim().is_empty() {
                                button {
                                    class: "app-btn app-btn-ghost",
                                    onclick: move |_| query.set(String::new()),
                                    "Clear search"
                                }
                            }
                        }
                    }
                }
                p { class: "app-muted", role: "status", "{status_text}" }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if no_matches {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No matches" }
                        p { class: "app-muted", "Try a different search." }
                        button {
                            class: "app-btn app-btn-ghost",
                            onclick: move |_| clear_query.call(()),
                            "View all posts"
                        }
                    }
                }
                if !waiting && list_error.is_none() && rows.is_empty() && !no_matches {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No posts yet" }
                        p { class: "app-muted", "New posts will appear here as soon as they arrive." }
                    }
                }
                div { class: "app-rows",
                    for row in hits.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "app-row app-row-active" } else { "app-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "app-row-title", "{row.title}" }
                                span { class: "app-row-sub", "{row.sub}" }
                            }
                            span { class: "app-row-amount", "{row.meta}" }
                        }
                    }
                }
                if posts_more {
                    button {
                        class: "app-btn app-btn-ghost app-more",
                        disabled: busy,
                        onclick: move |_| load_more_posts.call(()),
                        if busy { "Loading…" }
                        if !busy { "Load more posts" }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "app-card", aria_label: "Post record",
                    h2 { class: "app-h2", "Post {id}" }
                    match view(record_now.as_ref()) {
                        View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(post)) => rsx! {
                            { post_detail(post) }
                            { PostActions(port.clone(), holding_slug.clone(), post.clone()) }
                        },
                        View::Ready(None) => not_found("Post not found"),
                    }
                    if matches!(view(record_now.as_ref()), View::Ready(Some(_))) {
                        { PostComments(port.clone(), holding_slug.clone(), id.clone(), "list") }
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| picked.set(None),
                        "Close"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostRecord(port: Arc<dyn AppsPort>, holding_slug: String, id: String) -> Element {
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut wanted = use_signal(|| Some(id.clone()));
    let mut key_sync = use_signal(|| (id.clone(), stamp_now.clone()));
    let mut applied = use_signal(|| (id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let current_key = (id.clone(), current_stamp.clone());
    if *key_sync.read() != current_key {
        key_sync.set(current_key.clone());
    }
    if wanted.read().as_ref() != Some(&id) {
        wanted.set(Some(id.clone()));
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = key_sync.read().clone();
        let result = match wanted.read().clone() {
            Some(want) => p.get_post(&want).await,
            None => Ok(None),
        };
        (key, result)
    });
    let rev_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let rev_key = format!("{rev_stamp}\u{1f}{id}");
    let mut seen_rev = use_signal(move || shared_feed_action_revision(&rev_key));
    let watch_key = format!("{}\u{1f}{}", menu_stamp(&holding_slug, &port.scope_stamp()), id);
    use_effect(move || {
        let current = shared_feed_action_revision(&watch_key);
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = record;
        next.restart();
    });
    use_effect(move || {
        let current = key_sync.read().clone();
        if *applied.read() == current {
            return;
        }
        applied.set(current);
        let mut next = record;
        next.restart();
    });
    let got = record.read().clone();
    let record_now: Option<Result<Option<Post>, AppsError>> = match &got {
        Some((key, result)) if *key == current_key => Some(result.clone()),
        _ => None,
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Post", &holding_slug)}
            section { class: "app-card", aria_label: "Post record",
                match view(record_now.as_ref()) {
                    View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(post)) => rsx! {
                        { post_detail(post) }
                        { PostActions(port.clone(), holding_slug.clone(), post.clone()) }
                        { PostRecordActions(port.clone(), holding_slug.clone(), post.clone()) }
                    },
                    View::Ready(None) => not_found("Post not found"),
                }
                if matches!(view(record_now.as_ref()), View::Ready(Some(_))) {
                    { PostComments(port.clone(), holding_slug.clone(), id.clone(), "record") }
                    { PostRevisionList(port.clone(), holding_slug.clone(), id.clone()) }
                    { ReportForm(port.clone(), holding_slug.clone(), id.clone(), "record") }
                    { TopicFollowForm(port.clone(), holding_slug.clone(), "record") }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostActions(port: Arc<dyn AppsPort>, holding_slug: String, post: Post) -> Element {
    let post_id = post.id.clone();
    let mut appreciated = use_signal(|| post.appreciated);
    let mut followed = use_signal(|| post.followed);
    let mut count = use_signal(|| post.appreciation_count);
    let mut intent = use_signal(|| None::<PostActionIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut status_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut seeded = use_signal(|| (post.id.clone(), stamp_now.clone()));
    let port_changed = !Arc::ptr_eq(&live_port.read(), &port);
    if port_changed {
        live_port.set(port.clone());
    }
    let current_seed = (post.id.clone(), menu_stamp(&holding_slug, &port.scope_stamp()));
    if *seeded.read() != current_seed {
        seeded.set(current_seed.clone());
        appreciated.set(post.appreciated);
        followed.set(post.followed);
        count.set(post.appreciation_count);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        status_line.set(String::new());
        latched.set(false);
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                let got = match want.kind {
                    PostActionKind::Appreciate => {
                        p.set_post_reaction(&want.post_id, want.active, &held)
                            .await
                    }
                    PostActionKind::Follow => {
                        p.set_post_follow(&want.post_id, want.active, &held)
                            .await
                    }
                };
                got.map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let got = apply.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                match want.kind {
                    PostActionKind::Appreciate => {
                        let was = *appreciated.read();
                        let next = count_after(*count.read(), was, want.active);
                        count.set(next);
                        appreciated.set(want.active);
                    }
                    PostActionKind::Follow => followed.set(want.active),
                }
                status_line.set(action_notice(want.kind, want.active).to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_feed_revision(&seeded.read().1.clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !status_line.read().is_empty() {
                status_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let apply_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(apply_error.as_ref());
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let saving_kind = intent_now.as_ref().map(|want| want.kind);
    let locked = action_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let appreciated_now = *appreciated.read();
    let followed_now = *followed.read();
    let count_now = *count.read();
    let validation_now = validation.read().clone();
    let status_now = status_line.read().clone();
    let scoped_now = port.in_scope();
    let toggle = {
        let locked_now = locked;
        let busy_now = submitting;
        let open_now = scoped_now;
        let post_id_now = post_id.clone();
        Callback::new(move |kind: PostActionKind| {
            if busy_now || !open_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            let was = match kind {
                PostActionKind::Appreciate => *appreciated.read(),
                PostActionKind::Follow => *followed.read(),
            };
            let active = !was;
            let same = matches!(intent.read().as_ref(), Some(want) if same_action_intent(want, &post_id_now, kind, active));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation.set(
                            "A secure change key could not be created. Try again.".to_owned(),
                        );
                        return;
                    }
                }
            }
            validation.set(String::new());
            status_line.set(String::new());
            intent.set(Some(PostActionIntent {
                post_id: post_id_now.clone(),
                kind,
                active,
            }));
            let mut next = apply;
            next.restart();
        })
    };
    let retry_apply = {
        let locked_now = locked;
        let open_now = scoped_now;
        Callback::new(move |_: ()| {
            if !open_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            if intent_now.is_none() {
                return;
            }
            if held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation.set(
                            "A secure change key could not be created. Try again.".to_owned(),
                        );
                        return;
                    }
                }
            }
            validation.set(String::new());
            let mut next = apply;
            next.restart();
        })
    };
    let is_forbidden = matches!(&apply_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let shown_status = if status_now.is_empty() {
        format!("{count_now} appreciations")
    } else {
        status_now
    };
    rsx! {
        div { class: "app-post-actions",
            div { class: "app-scope-row", role: "group", aria_label: "Post appreciation and following",
                button {
                    class: if appreciated_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                    aria_pressed: if appreciated_now { "true" } else { "false" },
                    disabled: submitting || locked || !scoped_now,
                    onclick: move |_| toggle.call(PostActionKind::Appreciate),
                    if submitting && saving_kind == Some(PostActionKind::Appreciate) { "Saving\u{2026}" }
                    if !(submitting && saving_kind == Some(PostActionKind::Appreciate)) { "{reaction_label(appreciated_now)}" }
                }
                button {
                    class: if followed_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                    aria_pressed: if followed_now { "true" } else { "false" },
                    disabled: submitting || locked || !scoped_now,
                    onclick: move |_| toggle.call(PostActionKind::Follow),
                    if submitting && saving_kind == Some(PostActionKind::Follow) { "Saving\u{2026}" }
                    if !(submitting && saving_kind == Some(PostActionKind::Follow)) { "{follow_label(followed_now)}" }
                }
            }
            p { class: "app-muted", role: "status", "{shown_status}" }
            if !scoped_now {
                p { class: "app-muted app-compose-hint", "Appreciating and following need a company, branch or department in your work context." }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{ACTION_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_apply.clone())}
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot change this post. Sign in with an account that has access, or try again later." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt changed nothing." }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostComments(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    post_id: String,
    surface: &'static str,
) -> Element {
    let mut want_pages = use_signal(|| 1usize);
    let mut shown = use_signal(|| None::<((String, String), CommentPage)>);
    let mut draft = use_signal(String::new);
    crate::compose::track_draft(move || !draft.read().is_empty());
    let mut intent = use_signal(|| None::<CommentIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut notice = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let mut seen_revision = use_signal(|| 0u64);
    let mut reply_target = use_signal(|| None::<(String, String)>);
    let mut edit_comment = use_signal(|| None::<PostComment>);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut wanted = use_signal(|| Some(post_id.clone()));
    let mut key_sync = use_signal(|| (post_id.clone(), stamp_now.clone()));
    let mut applied = use_signal(|| (post_id.clone(), stamp_now.clone()));
    let port_changed = !Arc::ptr_eq(&live_port.read(), &port);
    if port_changed {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let current_key = (post_id.clone(), current_stamp.clone());
    if *key_sync.read() != current_key {
        key_sync.set(current_key.clone());
    }
    if wanted.read().as_ref() != Some(&post_id) {
        wanted.set(Some(post_id.clone()));
    }
    let comments: Resource<((String, String), Result<CommentPage, AppsError>)> =
        use_resource(move || async move {
            let p = live_port.read().clone();
            let key = key_sync.read().clone();
            match wanted.read().clone() {
                Some(id) => {
                    let want = *want_pages.read();
                    let mut got: Vec<CommentPage> = Vec::new();
                    let mut cursor: Option<String> = None;
                    for _ in 0..want {
                        match p.list_post_comments(&id, cursor.as_deref()).await {
                            Ok(page) => {
                                let next = comments_cursor(cursor.as_deref(), &page);
                                let done = next.is_none();
                                got.push(page);
                                cursor = next;
                                if done {
                                    break;
                                }
                            }
                            Err(error) => return (key, Err(error)),
                        }
                    }
                    let mut joined = join_comments(got);
                    joined.next_cursor = cursor;
                    (key, Ok(joined))
                }
                None => (
                    key,
                    Ok(CommentPage {
                        items: Vec::new(),
                        next_cursor: None,
                    }),
                ),
            }
        });
    let publish = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                match want.parent_comment_id.as_deref() {
                    Some(parent) => {
                        p.publish_comment_reply(&want.post_id, parent, &want.body, &held)
                            .await
                    }
                    None => p.publish_comment(&want.post_id, &want.body, &held).await,
                }
                .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let got = comments.read().clone();
        if let Some((key, Ok(page))) = got {
            if key == *key_sync.read() && wanted.read().as_ref() == Some(&key.0) {
                shown.set(Some((key, page)));
            }
        }
    });
    use_effect(move || {
        let current = key_sync.read().clone();
        if *applied.read() == current {
            return;
        }
        applied.set(current.clone());
        if wanted.read().as_ref() != Some(&current.0) {
            wanted.set(Some(current.0.clone()));
        }
        want_pages.set(1);
        shown.set(None);
        draft.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        notice.set(String::new());
        latched.set(false);
        reply_target.set(None);
        edit_comment.set(None);
        seen_revision.set(shared_revision(&current));
        let mut next = comments;
        next.restart();
        let mut again = publish;
        again.restart();
    });
    use_effect(move || {
        let got = publish.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                if wanted.read().as_ref() == Some(&want.post_id) {
                    draft.set(String::new());
                    notice.set(
                        if want.parent_comment_id.is_some() {
                            "Reply posted.".to_owned()
                        } else {
                            "Comment posted.".to_owned()
                        },
                    );
                    reply_target.set(None);
                    let key = (want.post_id.clone(), key_sync.read().1.clone());
                    bump_shared_revision(&key);
                    seen_revision.set(shared_revision(&key));
                }
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let mut next = comments;
                next.restart();
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let key = key_sync.read().clone();
        let current = shared_revision(&key);
        if *seen_revision.read() == current {
            return;
        }
        seen_revision.set(current);
        let mut next = comments;
        next.restart();
    });
    use_effect(move || {
        let current = key_sync.read().clone();
        let got = comments.read().clone();
        let list_error = match &got {
            Some((key, Err(error))) if *key == current => Some(error.clone()),
            _ => None,
        };
        let got_publish = publish.read();
        let publish_error = match (*got_publish).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        let list_denied = list_cleared(list_error.as_ref());
        let denied = list_denied || browse_cleared(publish_error.as_ref());
        if denied {
            if shown.read().is_some() {
                shown.set(None);
            }
            if *want_pages.read() != 1 {
                want_pages.set(1);
            }
        }
        if list_denied && intent.read().is_some() {
            intent.set(None);
        }
        if denied {
            if !draft.read().is_empty() {
                draft.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !notice.read().is_empty() {
                notice.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
            if reply_target.read().is_some() {
                reply_target.set(None);
            }
            if edit_comment.read().is_some() {
                edit_comment.set(None);
            }
        }
    });
    let got_comments = comments.read().clone();
    let key_now = (post_id.clone(), current_stamp.clone());
    let comments_fresh: Option<Result<CommentPage, AppsError>> = match &got_comments {
        Some((key, result)) if *key == key_now => Some(result.clone()),
        _ => None,
    };
    let shown_page = shown
        .read()
        .clone()
        .and_then(|(key, page)| if key == key_now { Some(page) } else { None });
    let (mut rows, mut items_now, list_error, mut ready_for_post) = match &shown_page {
        Some(page) => (
            comment_rows(page),
            page.items.clone(),
            match &comments_fresh {
                Some(Err(error)) => Some(error.clone()),
                _ => None,
            },
            true,
        ),
        None => match view(comments_fresh.as_ref()) {
            View::Ready(page) => {
                if wanted.read().as_ref() == Some(&post_id) {
                    (comment_rows(page), page.items.clone(), None, true)
                } else {
                    (Vec::new(), Vec::new(), None, false)
                }
            }
            View::Fail(error) => (Vec::new(), Vec::new(), Some(error.clone()), false),
            View::Wait => (Vec::new(), Vec::new(), None, false),
        },
    };
    let busy = match &got_comments {
        Some((key, _)) => *key != key_now,
        None => true,
    };
    let waiting = shown_page.is_none() && busy;
    let loaded_comments = shown_page
        .as_ref()
        .map(|page| page.items.len())
        .unwrap_or(0);
    let comments_more = shown_page
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let got_publish = publish.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_publish).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = list_cleared(list_error.as_ref()) || browse_cleared(publish_error.as_ref());
    if denied {
        rows.clear();
        items_now.clear();
        ready_for_post = false;
    }
    let submitting = intent_now.is_some() && (*got_publish).is_none();
    let locked = comment_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let draft_now = draft.read().clone();
    let validation_now = validation.read().clone();
    let notice_now = notice.read().clone();
    let status_text = if denied {
        String::new()
    } else if waiting {
        "Loading\u{2026}".to_owned()
    } else if shown_page.is_some() {
        showing_line(rows.len(), Some(loaded_comments), "comment", "comments")
    } else {
        String::new()
    };
    let retry_comments = Callback::new(move |_: ()| {
        let mut r = comments;
        r.restart();
    });
    let load_more_comments = Callback::new(move |_: ()| {
        let next = *want_pages.read() + 1;
        want_pages.set(next);
        let mut r = comments;
        r.restart();
    });
    let scoped_now = port.in_scope();
    let do_publish = {
        let locked_now = locked;
        let busy_now = submitting;
        let open_now = scoped_now;
        let post_now = post_id.clone();
        Callback::new(move |_: ()| {
            if busy_now || !open_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = publish;
                next.restart();
                return;
            }
            match comment_draft(&draft.read()) {
                Err(message) => validation.set(message),
                Ok(body) => {
                    let parent_now =
                        reply_target.read().as_ref().map(|target| target.0.clone());
                    let same = matches!(intent.read().as_ref(), Some(want) if same_comment_intent(want, &post_now, &body, parent_now.as_deref()));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure posting key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    notice.set(String::new());
                    intent.set(Some(CommentIntent {
                        post_id: post_now.clone(),
                        body,
                        parent_comment_id: parent_now,
                    }));
                    let mut next = publish;
                    next.restart();
                }
            }
        })
    };
    let retry_publish = {
        let do_publish = do_publish.clone();
        let locked_now = locked;
        let open_now = scoped_now;
        Callback::new(move |_: ()| {
            if !open_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = publish;
                next.restart();
                return;
            }
            do_publish.call(());
        })
    };
    let reply_now = reply_target.read().clone();
    let reply_rows: Vec<(Row, String, String, bool, PostComment)> = rows
        .iter()
        .zip(items_now.iter())
        .map(|(row, item)| {
            (
                row.clone(),
                row.id.clone(),
                row.title.clone(),
                reply_now.as_ref().is_some_and(|target| target.0 == row.id),
                item.clone(),
            )
        })
        .collect();
    let pick_reply = {
        let locked_now = locked;
        let busy_now = submitting;
        let open_now = scoped_now;
        Callback::new(move |target: (String, String)| {
            if busy_now || locked_now || !open_now {
                return;
            }
            reply_target.set(Some(target));
            held_key.set(String::new());
            notice.set(String::new());
        })
    };
    let edit_now = edit_comment.read().clone();
    let pick_edit = {
        let locked_now = locked;
        let busy_now = submitting;
        let open_now = scoped_now;
        Callback::new(move |comment: PostComment| {
            if busy_now || locked_now || !open_now {
                return;
            }
            let selected = edit_comment
                .read()
                .as_ref()
                .is_some_and(|current| current.id == comment.id);
            if selected {
                edit_comment.set(None);
            } else {
                edit_comment.set(Some(comment));
            }
        })
    };
    let draft_id = format!("app-comment-{surface}-draft");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card app-comments", aria_label: "Comments",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape)
                    && reply_escape_clears(reply_target.read().is_some(), submitting, locked)
                {
                    reply_target.set(None);
                    held_key.set(String::new());
                    notice.set(String::new());
                }
            },
            h2 { class: "app-h2", "Comments" }
            p { class: "app-muted", role: "status", "{status_text}" }
            if let Some(error) = &list_error {
                {fail_block(error, retry_comments)}
            }
            if ready_for_post && list_error.is_none() && rows.is_empty() {
                div { class: "app-empty",
                    p { class: "app-empty-title", "No comments yet" }
                    p { class: "app-muted", "Be the first to comment on this post." }
                }
            }
            div { class: "app-rows",
                for (row, target_id, target_author, is_target, comment) in reply_rows {
                    {
                        let edit_selected = edit_now
                            .as_ref()
                            .is_some_and(|current| current.id == comment.id);
                        let edit_value = comment.clone();
                        let reply_author = target_author.clone();
                        rsx! {
                            div {
                                key: "{row.id}",
                                class: "app-row app-comment-row",
                                span {
                                    span { class: "app-row-title", "{row.title}" }
                                    span { class: "app-row-sub", "{row.sub}" }
                                }
                                if !row.meta.is_empty() {
                                    span { class: "app-row-amount", "{row.meta}" }
                                }
                                button {
                                    class: "app-btn app-btn-ghost app-reply-btn",
                                    aria_label: "Reply to {reply_author}",
                                    aria_pressed: if is_target { "true" } else { "false" },
                                    disabled: submitting || locked || !scoped_now,
                                    onclick: move |_| pick_reply.call((target_id.clone(), reply_author.clone())),
                                    "Reply"
                                }
                                button {
                                    class: "app-btn app-btn-ghost app-reply-btn",
                                    aria_label: "Edit comment by {target_author}",
                                    aria_pressed: if edit_selected { "true" } else { "false" },
                                    disabled: submitting || locked || !scoped_now,
                                    onclick: move |_| pick_edit.call(edit_value.clone()),
                                    "Edit comment"
                                }
                            }
                        }
                    }
                }
            }
            if let Some(comment) = &edit_now {
                { CommentRecordActions(port.clone(), holding_slug.clone(), post_id.clone(), comment.clone()) }
            }
            if comments_more && !denied {
                button {
                    class: "app-btn app-btn-ghost app-more",
                    disabled: busy,
                    onclick: move |_| load_more_comments.call(()),
                    if busy { "Loading\u{2026}" }
                    if !busy { "Load more comments" }
                }
            }
            if let Some((_, target_author)) = &reply_now {
                div { class: "app-reply-target", role: "status",
                    span { "Replying to {target_author}" }
                    button {
                        class: "app-btn app-btn-ghost app-reply-btn",
                        disabled: submitting || locked,
                        onclick: move |_| {
                            if submitting || locked {
                                return;
                            }
                            reply_target.set(None);
                            held_key.set(String::new());
                            notice.set(String::new());
                        },
                        "Cancel reply"
                    }
                }
            }
            if !scoped_now {
                p { class: "app-muted app-compose-hint", "Commenting needs a company, branch or department in your work context." }
            }
            div { class: "app-form-field",
                label { r#for: "{draft_id}", "Write a comment" }
                textarea {
                    id: "{draft_id}",
                    class: "app-input app-area",
                    rows: "3",
                    placeholder: "Write a comment",
                    value: "{draft_now}",
                    disabled: submitting || locked || !scoped_now,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        draft.set(evt.value());
                        held_key.set(String::new());
                        notice.set(String::new());
                    },
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !notice_now.is_empty() {
                p { class: "app-muted", role: "status", "{notice_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{COMMENT_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_publish.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this comment, so it was not posted. Correct the text above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot comment on this post. Sign in with an account that has access, or try again later." }
                }
            }
            button {
                class: "app-btn",
                disabled: submitting || !scoped_now,
                onclick: move |_| do_publish.call(()),
                if submitting { "Posting\u{2026}" }
                if !submitting && reply_now.is_some() { "Post reply" }
                if !submitting && reply_now.is_none() { "Post comment" }
            }
        }
    }
}

pub const NOTICE_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this notice may already have been sent. Try again resends exactly this title, body, audience or recipients under the same reference, so it cannot send a duplicate. Sending is locked until this resolves; changing workspace scope discards the held reference.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeIntent {
    pub title: String,
    pub body: String,
    pub audience: NoticeAudience,
    pub audience_id: String,
    pub recipients: Vec<String>,
}

pub fn same_notice_intent(
    held: &NoticeIntent,
    title: &str,
    body: &str,
    audience: NoticeAudience,
    audience_id: &str,
    recipients: &[String],
) -> bool {
    held.title == title
        && held.body == body
        && held.audience == audience
        && held.audience_id == audience_id
        && held.recipients.as_slice() == recipients
}

pub fn toggle_notice_recipient(picked: &[String], id: &str) -> Vec<String> {
    let mut next = picked.to_vec();
    if let Some(pos) = next.iter().position(|value| value == id) {
        next.remove(pos);
    } else {
        next.push(id.to_owned());
    }
    next
}

pub fn notice_locked(
    held: Option<&NoticeIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn notice_draft(title: &str, body: &str) -> Result<(String, String), String> {
    let title = crate::compose::js_trim(title);
    if title.is_empty() {
        return Err("Write a notice title first.".to_owned());
    }
    if title.encode_utf16().count() > 160 {
        return Err("Keep notice titles under 160 characters.".to_owned());
    }
    let body = crate::compose::js_trim(body);
    if body.is_empty() {
        return Err("Write a notice body first.".to_owned());
    }
    if body.encode_utf16().count() > 5000 {
        return Err("Keep notice bodies under 5,000 characters.".to_owned());
    }
    Ok((title.to_owned(), body.to_owned()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeErrorField {
    Title,
    Body,
    Form,
}

pub fn notice_error_field(message: &str) -> NoticeErrorField {
    match message {
        "Write a notice title first." | "Keep notice titles under 160 characters." => {
            NoticeErrorField::Title
        }
        "Write a notice body first." | "Keep notice bodies under 5,000 characters." => {
            NoticeErrorField::Body
        }
        _ => NoticeErrorField::Form,
    }
}

pub fn default_notice_audience(
    company: Option<&str>,
    branch: Option<&str>,
    department: Option<&str>,
) -> Option<NoticeAudience> {
    if company.is_some() {
        Some(NoticeAudience::Company)
    } else if branch.is_some() {
        Some(NoticeAudience::Branch)
    } else if department.is_some() {
        Some(NoticeAudience::Department)
    } else {
        None
    }
}

pub fn notice_audience_label(audience: NoticeAudience) -> &'static str {
    match audience {
        NoticeAudience::Company => "the whole company",
        NoticeAudience::Branch => "your branch",
        NoticeAudience::Department => "your department",
    }
}

static NOTICE_REVISIONS: GlobalSignal<BTreeMap<String, u64>> =
    GlobalSignal::new(|| BTreeMap::<String, u64>::new());

pub fn notice_revision_of(map: &BTreeMap<String, u64>, key: &str) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_notice_revision(map: &mut BTreeMap<String, u64>, key: &str) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.to_owned(), next);
}

fn shared_notice_revision(key: &str) -> u64 {
    let store = NOTICE_REVISIONS.read();
    notice_revision_of(&store, key)
}

fn bump_shared_notice_revision(key: &str) {
    let mut store = NOTICE_REVISIONS.write();
    bump_notice_revision(&mut store, key);
}

#[allow(non_snake_case)]
pub fn NoticeCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    surface: &'static str,
) -> Element {
    let mut title = use_signal(String::new);
    let mut body = use_signal(String::new);
    crate::compose::track_draft(move || !title.read().is_empty() || !body.read().is_empty());
    let mut intent = use_signal(|| None::<NoticeIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut sent_notice = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let mut picked_recipients = use_signal(Vec::<String>::new);
    let first_company = port.company_audience();
    let first_branch = port.branch_audience();
    let first_department = port.department_audience();
    let mut audience = use_signal(move || {
        default_notice_audience(
            first_company.as_deref(),
            first_branch.as_deref(),
            first_department.as_deref(),
        )
    });
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let port_changed = !Arc::ptr_eq(&live_port.read(), &port);
    if port_changed {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let publish = use_resource(move || async move {
        let p = live_port.peek().clone();
        let request = intent.peek().clone();
        match request {
            Some(want) => {
                let held = held_key.peek().clone();
                if want.recipients.is_empty() {
                    p.publish_notice(
                        &want.title,
                        &want.body,
                        want.audience,
                        &want.audience_id,
                        &held,
                    )
                    .await
                    .map(Some)
                } else {
                    p.publish_notice_to_recipients(
                        &want.title,
                        &want.body,
                        &want.recipients,
                        &held,
                    )
                    .await
                    .map(Some)
                }
            }
            None => Ok(None),
        }
    });
    let people = use_resource(move || async move {
        let p = live_port.peek().clone();
        p.list_inbox_people(None).await
    });
    let port_reset = port.clone();
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current.clone());
        title.set(String::new());
        body.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        sent_notice.set(String::new());
        latched.set(false);
        picked_recipients.set(Vec::new());
        audience.set(default_notice_audience(
            port_reset.company_audience().as_deref(),
            port_reset.branch_audience().as_deref(),
            port_reset.department_audience().as_deref(),
        ));
        let mut again_people = people;
        again_people.restart();
        let mut again = publish;
        again.restart();
    });
    use_effect(move || {
        let got = publish.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                title.set(String::new());
                body.set(String::new());
                sent_notice.set(if want.recipients.is_empty() {
                    format!(
                        "Notice sent to {}.",
                        notice_audience_label(want.audience)
                    )
                } else if receipt.recipient_count == 1 {
                    "Notice sent to 1 named recipient.".to_owned()
                } else {
                    format!(
                        "Notice sent to {} named recipients.",
                        receipt.recipient_count
                    )
                });
                intent.set(None);
                held_key.set(String::new());
                picked_recipients.set(Vec::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_notice_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = publish.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if intent.peek().is_some() {
                intent.set(None);
            }
            if !title.peek().is_empty() {
                title.set(String::new());
            }
            if !body.peek().is_empty() {
                body.set(String::new());
            }
            if !held_key.peek().is_empty() {
                held_key.set(String::new());
            }
            if !validation.peek().is_empty() {
                validation.set(String::new());
            }
            if !sent_notice.peek().is_empty() {
                sent_notice.set(String::new());
            }
            if *latched.peek() {
                latched.set(false);
            }
        }
    });
    let got_publish = publish.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_publish).as_ref(), &intent_now) {
        (Some(Err(error)), _) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(publish_error.as_ref());
    let submitting = intent_now.is_some() && (*got_publish).is_none();
    let locked = notice_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let company_now = port.company_audience();
    let branch_now = port.branch_audience();
    let department_now = port.department_audience();
    let audience_now = *audience.read();
    let title_now = title.read().clone();
    let body_now = body.read().clone();
    let validation_now = validation.read().clone();
    let sent_now = sent_notice.read().clone();
    let picked_now = picked_recipients.read().clone();
    let got_people = people.read();
    let people_now: Vec<InboxPerson> = match (*got_people).as_ref() {
        Some(Ok(rows)) => rows.clone(),
        _ => Vec::new(),
    };
    let do_publish = {
        let locked_now = locked;
        let busy_now = submitting;
        let company_scope = company_now.clone();
        let branch_scope = branch_now.clone();
        let department_scope = department_now.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = publish;
                next.restart();
                return;
            }
            match notice_draft(&title.read(), &body.read()) {
                Err(message) => validation.set(message),
                Ok((title_text, body_text)) => {
                    let picked_recipients_now = picked_recipients.read().clone();
                    let (kind, audience_id) = if !picked_recipients_now.is_empty() {
                        (NoticeAudience::Company, String::new())
                    } else if let Some(pair) = (match *audience.read() {
                        Some(NoticeAudience::Company) => company_scope
                            .clone()
                            .map(|id| (NoticeAudience::Company, id)),
                        Some(NoticeAudience::Branch) => {
                            branch_scope.clone().map(|id| (NoticeAudience::Branch, id))
                        }
                        Some(NoticeAudience::Department) => department_scope
                            .clone()
                            .map(|id| (NoticeAudience::Department, id)),
                        None => None,
                    }) {
                        pair
                    } else {
                        validation.set(
                            "Broadcast needs a company, branch or department in your work context."
                                .to_owned(),
                        );
                        return;
                    };
                    let same = matches!(intent.read().as_ref(), Some(want) if same_notice_intent(want, &title_text, &body_text, kind, &audience_id, &picked_recipients_now));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure sending key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    sent_notice.set(String::new());
                    intent.set(Some(NoticeIntent {
                        title: title_text,
                        body: body_text,
                        audience: kind,
                        audience_id,
                        recipients: picked_recipients_now,
                    }));
                    let mut next = publish;
                    next.restart();
                }
            }
        })
    };
    let retry_publish = {
        let do_publish = do_publish.clone();
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = publish;
                next.restart();
                return;
            }
            do_publish.call(());
        })
    };
    let title_id = format!("app-notice-{surface}-title");
    let body_id = format!("app-notice-{surface}-body");
    let title_error_id = format!("{title_id}-error");
    let body_error_id = format!("{body_id}-error");
    let notice_field = notice_error_field(&validation_now);
    let title_invalid = matches!(notice_field, NoticeErrorField::Title);
    let body_invalid = matches!(notice_field, NoticeErrorField::Body);
    let title_described = if title_invalid {
        title_error_id.clone()
    } else {
        String::new()
    };
    let body_described = if body_invalid {
        body_error_id.clone()
    } else {
        String::new()
    };
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "Send a notice",
            h2 { class: "app-h2", "Send a notice" }
            p { class: "app-muted", "Send to" }
            div { class: "app-scope-row", role: "group", aria_label: "Audience",
                for (label, value, available) in [
                    ("Whole company", NoticeAudience::Company, company_now.is_some()),
                    ("My branch", NoticeAudience::Branch, branch_now.is_some()),
                    ("My department", NoticeAudience::Department, department_now.is_some()),
                ] {
                    button {
                        key: "{label}",
                        class: if audience_now == Some(value) { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if audience_now == Some(value) { "true" } else { "false" },
                        disabled: submitting || locked || !available,
                        onclick: move |_| {
                            if submitting || locked || audience_now == Some(value) {
                                return;
                            }
                            audience.set(Some(value));
                            held_key.set(String::new());
                            sent_notice.set(String::new());
                        },
                        "{label}"
                    }
                }
            }
            if company_now.is_none() && branch_now.is_none() && department_now.is_none() {
                p { class: "app-muted app-compose-hint", "Broadcast needs a company, branch or department in your work context." }
            }
            if !people_now.is_empty() {
                div { class: "app-form-field",
                    p { class: "app-muted", "Named recipients" }
                    for person in people_now.iter() {
                        {
                            let recipient_id = person.id.clone();
                            rsx! {
                                label {
                                    key: "{person.id}",
                                    class: "app-check",
                                    input {
                                        id: format!("app-notice-{surface}-recipient-{recipient_id}"),
                                        r#type: "checkbox",
                                        checked: picked_now.iter().any(|id| id == &recipient_id),
                                        disabled: submitting || locked,
                                        onclick: move |_| {
                                            if submitting || locked {
                                                return;
                                            }
                                            let current = picked_recipients.peek().clone();
                                            picked_recipients.set(toggle_notice_recipient(
                                                &current,
                                                &recipient_id,
                                            ));
                                            held_key.set(String::new());
                                            sent_notice.set(String::new());
                                        },
                                    }
                                    if person.email.is_empty() {
                                        " {person.name}"
                                    } else {
                                        " {person.name} \u{00b7} {person.email}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "app-form-field",
                label { r#for: "{title_id}", "Notice title" }
                input {
                    id: "{title_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "Road closure",
                    value: "{title_now}",
                    disabled: submitting || locked,
                    aria_invalid: title_invalid,
                    aria_describedby: "{title_described}",
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        title.set(evt.value());
                        held_key.set(String::new());
                        validation.set(String::new());
                        sent_notice.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{body_id}", "Notice body" }
                textarea {
                    id: "{body_id}",
                    class: "app-input app-area",
                    rows: "3",
                    placeholder: "Share the details with your team",
                    value: "{body_now}",
                    disabled: submitting || locked,
                    aria_invalid: body_invalid,
                    aria_describedby: "{body_described}",
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        body.set(evt.value());
                        held_key.set(String::new());
                        validation.set(String::new());
                        sent_notice.set(String::new());
                    },
                }
            }
            if title_invalid {
                p { class: "app-error", role: "alert", id: "{title_error_id}", "{validation_now}" }
            }
            if body_invalid {
                p { class: "app-error", role: "alert", id: "{body_error_id}", "{validation_now}" }
            }
            if !validation_now.is_empty() && !title_invalid && !body_invalid {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !sent_now.is_empty() {
                p { class: "app-muted", role: "status", "{sent_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{NOTICE_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_publish.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this notice, so it was not sent. Correct the text above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot send to that audience. Choose another audience, or try again later." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not sent." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_publish.call(()),
                if submitting { "Sending\u{2026}" }
                if !submitting { "Send notice" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn NoticeList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let stamp = key_stamp.read().clone();
        let result = p.list_notices().await;
        (stamp, result)
    });
    let mut shown_notices = use_signal(|| None::<(String, NoticePage)>);
    use_effect(move || {
        let got = list.read().clone();
        if let Some((stamp, Ok(page))) = got {
            if stamp == *key_stamp.read() {
                shown_notices.set(Some((stamp, page)));
            }
        }
    });
    let notice_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let notice_stamp_key = notice_stamp.clone();
    let mut seen_notice_rev = use_signal(move || shared_notice_revision(&notice_stamp));
    use_effect(move || {
        let current = shared_notice_revision(&notice_stamp_key);
        if *seen_notice_rev.read() == current {
            return;
        }
        seen_notice_rev.set(current);
        let mut next = list;
        next.restart();
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(|| String::new());
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = (key_stamp.read().clone(), picked.read().clone());
        let result = match &key.1 {
            Some(id) => p.get_notice(id).await,
            None => Ok(None),
        };
        (key, result)
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown_notices.set(None);
        picked.set(None);
        query.set(String::new());
        let mut next = list;
        next.restart();
        let mut again = record;
        again.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        let got = list.read().clone();
        let error = match &got {
            Some((stamp, Err(error))) if *stamp == current => Some(error.clone()),
            _ => None,
        };
        if list_cleared(error.as_ref()) {
            if shown_notices.read().is_some() {
                shown_notices.set(None);
            }
            if picked.read().is_some() {
                picked.set(None);
            }
            if !query.read().is_empty() {
                query.set(String::new());
            }
        }
    });
    let got = list.read().clone();
    let list_fresh: Option<Result<NoticePage, AppsError>> = match &got {
        Some((stamp, result)) if *stamp == current_stamp => Some(result.clone()),
        _ => None,
    };
    let list_error_now = match &list_fresh {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let shown_now = if list_cleared(list_error_now.as_ref()) {
        None
    } else {
        shown_notices
            .read()
            .clone()
            .and_then(|(stamp, page)| if stamp == current_stamp { Some(page) } else { None })
    };
    let (rows, list_error) = match &shown_now {
        Some(page) => (notice_rows(page), list_error_now.clone()),
        None => match view(list_fresh.as_ref()) {
            View::Ready(page) => (notice_rows(page), None),
            View::Fail(error) => (Vec::new(), Some(error.clone())),
            View::Wait => (Vec::new(), None),
        },
    };
    let waiting = shown_now.is_none() && list_fresh.is_none();
    let want = if list_cleared(list_error.as_ref()) {
        None
    } else {
        picked.read().clone()
    };
    let ready = shown_now.is_some();
    let loaded_notices = rows.len();
    let query_text = query.read().clone();
    let hits = filter_rows(rows.clone(), &query_text);
    let status_text = if waiting {
        "Loading…".to_owned()
    } else if let Some(id) = &want {
        format!(
            "Opened Notice {id}. {}",
            showing_line(hits.len(), Some(loaded_notices), "notice", "notices")
        )
    } else if ready {
        showing_line(hits.len(), Some(loaded_notices), "notice", "notices")
    } else {
        String::new()
    };
    let no_matches =
        ready && !query_text.trim().is_empty() && hits.is_empty() && list_error.is_none();
    let got_record = record.read().clone();
    let picked_now = picked.read().clone();
    let record_now: Option<Result<Option<Notice>, AppsError>> = match &got_record {
        Some((key, result)) if *key == (current_stamp.clone(), picked_now.clone()) => {
            Some(result.clone())
        }
        _ => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let clear_query = Callback::new(move |_: ()| {
        query.set(String::new());
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if query.read().is_empty() {
                        picked.set(None);
                    } else {
                        query.set(String::new());
                    }
                }
            },
            style { "{CSS}" }
            {head("Notices", &holding_slug)}
            if notice_compose_ready(shown_now.is_some(), list_error.as_ref()) {
                { NoticeCompose(port.clone(), holding_slug.clone(), "list") }
            }
            section { class: "app-card", aria_label: "Notices",
                h2 { class: "app-h2", "Notices" }
                if ready {
                    div { class: "app-search",
                        label { r#for: "app-notice-query", "Search notices" }
                        div { class: "app-search-row",
                            input {
                                id: "app-notice-query",
                                class: "app-input",
                                r#type: "search",
                                placeholder: "Title or reference",
                                value: "{query_text}",
                                oninput: move |evt| query.set(evt.value()),
                            }
                            if !query_text.trim().is_empty() {
                                button {
                                    class: "app-btn app-btn-ghost",
                                    onclick: move |_| query.set(String::new()),
                                    "Clear search"
                                }
                            }
                        }
                    }
                }
                p { class: "app-muted", role: "status", "{status_text}" }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if no_matches {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No matches" }
                        p { class: "app-muted", "Try a different search." }
                        button {
                            class: "app-btn app-btn-ghost",
                            onclick: move |_| clear_query.call(()),
                            "View all notices"
                        }
                    }
                }
                if !waiting && list_error.is_none() && rows.is_empty() && !no_matches {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No notices yet" }
                        p { class: "app-muted", "New notices will appear here as soon as they arrive." }
                    }
                }
                div { class: "app-rows",
                    for row in hits.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "app-row app-row-active" } else { "app-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "app-row-title", "{row.title}" }
                                span { class: "app-row-sub", "{row.sub}" }
                            }
                            span { class: "app-row-amount", "{row.meta}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "app-card", aria_label: "Notice record",
                    h2 { class: "app-h2", "Notice {id}" }
                    match view(record_now.as_ref()) {
                        View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(notice)) => notice_detail(notice),
                        View::Ready(None) => not_found("Notice not found"),
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| picked.set(None),
                        "Close"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn NoticeRecord(port: Arc<dyn AppsPort>, holding_slug: String, id: String) -> Element {
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut wanted = use_signal(|| Some(id.clone()));
    let mut key_sync = use_signal(|| (id.clone(), stamp_now.clone()));
    let mut applied = use_signal(|| (id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let current_key = (id.clone(), current_stamp.clone());
    if *key_sync.read() != current_key {
        key_sync.set(current_key.clone());
    }
    if wanted.read().as_ref() != Some(&id) {
        wanted.set(Some(id.clone()));
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = key_sync.read().clone();
        let result = match wanted.read().clone() {
            Some(want) => p.get_notice(&want).await,
            None => Ok(None),
        };
        (key, result)
    });
    use_effect(move || {
        let current = key_sync.read().clone();
        if *applied.read() == current {
            return;
        }
        applied.set(current);
        let mut next = record;
        next.restart();
    });
    let got = record.read().clone();
    let record_now: Option<Result<Option<Notice>, AppsError>> = match &got {
        Some((key, result)) if *key == current_key => Some(result.clone()),
        _ => None,
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Notice", &holding_slug)}
            section { class: "app-card", aria_label: "Notice record",
                match view(record_now.as_ref()) {
                    View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(notice)) => notice_detail(notice),
                    View::Ready(None) => not_found("Notice not found"),
                }
            }
        }
    }
}

type NotifKey = (String, NotificationView, Option<NotificationCategory>, String);

#[allow(non_snake_case)]
pub fn NotificationList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut want_pages = use_signal(|| 1usize);
    let mut shown = use_signal(|| None::<(NotifKey, NotificationPage)>);
    let mut view_sel = use_signal(|| NotificationView::Unread);
    let mut category_sel = use_signal(|| None::<NotificationCategory>);
    let mut search_draft = use_signal(String::new);
    let mut search_applied = use_signal(String::new);
    let mut intent = use_signal(|| None::<NotificationStateIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut status_line = use_signal(String::new);
    let mut ack_item = use_signal(|| None::<Notification>);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let key: NotifKey = (
            key_stamp.read().clone(),
            *view_sel.read(),
            *category_sel.read(),
            search_applied.read().clone(),
        );
        let want = *want_pages.read();
        let mut got: Vec<NotificationPage> = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..want {
            match p.list_notifications(key.1, key.2, Some(&key.3), cursor.as_deref()).await {
                Ok(page) => {
                    let next = notifications_cursor(cursor.as_deref(), &page);
                    let done = next.is_none();
                    got.push(page);
                    cursor = next;
                    if done {
                        break;
                    }
                }
                Err(error) => return (key, Err(error)),
            }
        }
        let mut joined = join_notifications(got);
        joined.next_cursor = cursor;
        (key, Ok(joined))
    });
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.set_notification_state(&want.id, want.read, want.archived, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    let summary = use_resource(move || async move {
        let p = live_port.read().clone();
        let stamp = key_stamp.read().clone();
        (stamp, p.get_inbox_summary().await)
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown.set(None);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        status_line.set(String::new());
        ack_item.set(None);
        latched.set(false);
        want_pages.set(1);
        let mut next = list;
        next.restart();
        let mut again = apply;
        again.restart();
        let mut tally = summary;
        tally.restart();
    });
    use_effect(move || {
        let got = list.read().clone();
        let current: NotifKey = (
            key_stamp.read().clone(),
            *view_sel.read(),
            *category_sel.read(),
            search_applied.read().clone(),
        );
        match got {
            Some((key, Ok(page))) if key == current => {
                shown.set(Some((key, page)));
            }
            Some((key, Err(error))) if key == current && list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
                if intent.read().is_some() {
                    intent.set(None);
                }
                if *want_pages.read() != 1 {
                    want_pages.set(1);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = apply.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                let shown_now = shown.read().clone();
                if let Some((key, mut page)) = shown_now {
                    let drop_read = want.read == Some(true)
                        && *view_sel.read() == NotificationView::Unread;
                    if want.archived == Some(true) || drop_read {
                        if drop_read {
                            if let Some(done) =
                                page.items.iter().find(|item| item.id == want.id)
                            {
                                ack_item.set(Some(done.clone()));
                            }
                        }
                        page.items.retain(|item| item.id != want.id);
                    } else if let Some(item) =
                        page.items.iter_mut().find(|item| item.id == want.id)
                    {
                        if want.read.is_some() {
                            item.read_at = receipt.read_at;
                        }
                        if want.archived.is_some() {
                            item.archived_at = receipt.archived_at;
                        }
                    }
                    shown.set(Some((key, page)));
                }
                status_line.set(notification_state_line(want.read, want.archived).to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let mut tally = summary;
                tally.restart();
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !status_line.read().is_empty() {
                status_line.set(String::new());
            }
            if ack_item.read().is_some() {
                ack_item.set(None);
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let current_key: NotifKey = (
        key_stamp.read().clone(),
        *view_sel.read(),
        *category_sel.read(),
        search_applied.read().clone(),
    );
    let got_list = list.read().clone();
    let list_error = match &got_list {
        Some((key, Err(error))) if *key == current_key => Some(error.clone()),
        _ => None,
    };
    let busy = match &got_list {
        Some((key, _)) => *key != current_key,
        None => true,
    };
    let shown_page = shown
        .read()
        .clone()
        .and_then(|(key, page)| if key == current_key { Some(page) } else { None });
    let fresh_page = match &got_list {
        Some((key, Ok(page))) if *key == current_key => Some(page.clone()),
        _ => None,
    };
    let items_page = shown_page.or(fresh_page);
    let ready = items_page.is_some();
    let denied = list_cleared(list_error.as_ref());
    let loaded = items_page.as_ref().map(|page| page.items.len()).unwrap_or(0);
    let got_summary = summary.read();
    let summary_stamp = key_stamp.read().clone();
    let unread_now = match (*got_summary).as_ref() {
        Some((stamp, Ok(counts))) if *stamp == summary_stamp && !denied => Some(counts.unread),
        _ => None,
    };
    let items: Vec<Notification> = if denied {
        Vec::new()
    } else {
        items_page
            .as_ref()
            .map(|page| page.items.clone())
            .unwrap_or_default()
    };
    let waiting = !ready && busy && list_error.is_none();
    let status_text = if denied {
        String::new()
    } else if waiting {
        "Loading…".to_owned()
    } else if ready {
        showing_line(items.len(), Some(loaded), "notification", "notifications")
    } else {
        String::new()
    };
    let filters_active = !search_applied.read().trim().is_empty()
        || category_sel.read().is_some()
        || *view_sel.read() == NotificationView::All;
    let no_matches = ready && items.is_empty() && filters_active && list_error.is_none();
    let no_records = ready && items.is_empty() && !filters_active && list_error.is_none();
    let more = items_page
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let state_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = state_locked(
        intent_now.as_ref(),
        &held_key.read(),
        state_error.as_ref(),
        *latched.read(),
    );
    let scoped_now = port.in_scope();
    let view_now = *view_sel.read();
    let category_now = *category_sel.read();
    let draft_now = search_draft.read().clone();
    let applied_now = search_applied.read().clone();
    let validation_now = validation.read().clone();
    let status_now = status_line.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut next = list;
        next.restart();
        let mut tally = summary;
        tally.restart();
    });
    let load_more = Callback::new(move |_: ()| {
        let next = *want_pages.read() + 1;
        want_pages.set(next);
        let mut again = list;
        again.restart();
    });
    let reset_list = Callback::new(move |_: ()| {
        want_pages.set(1);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        status_line.set(String::new());
        ack_item.set(None);
        latched.set(false);
        shown.set(None);
        let mut next = list;
        next.restart();
        let mut again = apply;
        again.restart();
        let mut tally = summary;
        tally.restart();
    });
    let pick_view = {
        let reset_list = reset_list.clone();
        Callback::new(move |view: NotificationView| {
            if *view_sel.read() == view {
                return;
            }
            view_sel.set(view);
            reset_list.call(());
        })
    };
    let pick_category = {
        let reset_list = reset_list.clone();
        Callback::new(move |category: Option<NotificationCategory>| {
            if *category_sel.read() == category {
                return;
            }
            category_sel.set(category);
            reset_list.call(());
        })
    };
    let apply_search = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_applied.set(search_draft.read().clone());
            reset_list.call(());
        })
    };
    let clear_search = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_draft.set(String::new());
            search_applied.set(String::new());
            reset_list.call(());
        })
    };
    let clear_filters = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_draft.set(String::new());
            search_applied.set(String::new());
            category_sel.set(None);
            view_sel.set(NotificationView::Unread);
            reset_list.call(());
        })
    };
    let do_state = {
        let locked_now = locked;
        let busy_now = submitting;
        let open_now = scoped_now;
        Callback::new(move |(id, read, archived): (String, Option<bool>, Option<bool>)| {
            if busy_now || !open_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            let same = matches!(intent.read().as_ref(), Some(want) if same_notification_intent(want, &id, read, archived));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation.set(
                            "A secure change key could not be created. Try again.".to_owned(),
                        );
                        return;
                    }
                }
            }
            validation.set(String::new());
            status_line.set(String::new());
            ack_item.set(None);
            intent.set(Some(NotificationStateIntent { id, read, archived }));
            let mut next = apply;
            next.restart();
        })
    };
    let retry_state = {
        let locked_now = locked;
        let open_now = scoped_now;
        Callback::new(move |_: ()| {
            if !open_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            if intent_now.is_none() {
                return;
            }
            if held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation.set(
                            "A secure change key could not be created. Try again.".to_owned(),
                        );
                        return;
                    }
                }
            }
            validation.set(String::new());
            let mut next = apply;
            next.restart();
        })
    };
    let link_blocked = denied || submitting || locked;
    let row_data: Vec<(Row, String, String, bool, Option<String>)> = items
        .iter()
        .map(|item| {
            (
                notification_row(item),
                item.id.clone(),
                item.id.clone(),
                item.read_at.is_none(),
                notification_link(item, link_blocked),
            )
        })
        .collect();
    let ack_now = ack_item.read().clone();
    let ack_link = ack_now.as_ref().and_then(|done| {
        notification_link(done, denied).map(|href| (done.message.clone(), href))
    });
    let is_forbidden = matches!(&state_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card", aria_label: "Notifications",
            h2 { class: "app-h2", "Notifications" }
            if let Some(unread) = unread_now.filter(|count| *count > 0) {
                p { class: "app-muted", "{unread} unread" }
            }
            div { class: "app-scope-row", role: "group", aria_label: "Notification view",
                for (label, value) in [("Unread", NotificationView::Unread), ("All", NotificationView::All)] {
                    button {
                        key: "{label}",
                        class: if view_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if view_now == value { "true" } else { "false" },
                        disabled: submitting,
                        onclick: move |_| {
                            if !submitting {
                                pick_view.call(value);
                            }
                        },
                        "{label}"
                    }
                }
            }
            div { class: "app-scope-row", role: "group", aria_label: "Notification category",
                for (label, value) in [
                    ("All categories", None),
                    ("Work", Some(NotificationCategory::Work)),
                    ("Calendar", Some(NotificationCategory::Calendar)),
                    ("Mention", Some(NotificationCategory::Mention)),
                    ("Notice", Some(NotificationCategory::Notice)),
                    ("System", Some(NotificationCategory::System)),
                ] {
                    button {
                        key: "{label}",
                        class: if category_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if category_now == value { "true" } else { "false" },
                        disabled: submitting,
                        onclick: move |_| {
                            if !submitting {
                                pick_category.call(value);
                            }
                        },
                        "{label}"
                    }
                }
            }
            div { class: "app-search",
                label { r#for: "app-notif-search", "Search notifications" }
                div { class: "app-search-row",
                    input {
                        id: "app-notif-search",
                        class: "app-input",
                        r#type: "search",
                        placeholder: "Text in the notification",
                        value: "{draft_now}",
                        disabled: submitting,
                        oninput: move |evt| {
                            if !submitting {
                                search_draft.set(evt.value());
                            }
                        },
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        disabled: submitting,
                        onclick: move |_| apply_search.call(()),
                        "Search"
                    }
                    if !draft_now.trim().is_empty() || !applied_now.trim().is_empty() {
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: submitting,
                            onclick: move |_| clear_search.call(()),
                            "Clear search"
                        }
                    }
                }
            }
            p { class: "app-muted", role: "status", "{status_text}" }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if no_matches {
                div { class: "app-empty",
                    p { class: "app-empty-title", "No matches" }
                    p { class: "app-muted", "Try a different search or filter, or view everything." }
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| clear_filters.call(()),
                        "View everything"
                    }
                }
            }
            if no_records {
                div { class: "app-empty",
                    p { class: "app-empty-title", "No notifications" }
                    p { class: "app-muted", "Notifications will appear here as soon as they arrive." }
                }
            }
            div { class: "app-rows",
                for (row, read_id, archive_id, unread, link) in row_data {
                    div {
                        key: "{row.id}",
                        class: "app-row app-comment-row",
                        span {
                            span { class: "app-row-title", "{row.title}" }
                            span { class: "app-row-sub", "{row.sub}" }
                        }
                        span { class: "app-row-amount", "{row.meta}" }
                        if let Some(href) = &link {
                            a {
                                class: "app-btn app-btn-ghost app-reply-btn",
                                href: "{href}",
                                aria_label: "Open: {row.title}",
                                "Open"
                            }
                        }
                        if unread {
                            button {
                                class: "app-btn app-btn-ghost app-reply-btn",
                                aria_label: "Mark read: {row.title}",
                                disabled: submitting || locked || !scoped_now,
                                onclick: move |_| do_state.call((read_id.clone(), Some(true), None)),
                                "Mark read"
                            }
                        } else {
                            button {
                                class: "app-btn app-btn-ghost app-reply-btn",
                                aria_label: "Mark unread: {row.title}",
                                disabled: submitting || locked || !scoped_now,
                                onclick: move |_| do_state.call((read_id.clone(), Some(false), None)),
                                "Mark unread"
                            }
                        }
                        button {
                            class: "app-btn app-btn-ghost app-reply-btn",
                            aria_label: "Archive: {row.title}",
                            disabled: submitting || locked || !scoped_now,
                            onclick: move |_| do_state.call((archive_id.clone(), None, Some(true))),
                            "Archive"
                        }
                    }
                }
            }
            if more && !denied {
                button {
                    class: "app-btn app-btn-ghost app-more",
                    disabled: busy,
                    onclick: move |_| load_more.call(()),
                    if busy { "Loading…" }
                    if !busy { "Load more notifications" }
                }
            }
            if !scoped_now {
                p { class: "app-muted app-compose-hint", "Marking read or archiving needs a company, branch or department in your work context." }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !status_now.is_empty() {
                p { class: "app-muted", role: "status", "{status_now}" }
            }
            if let Some((done_title, done_href)) = &ack_link {
                a {
                    class: "app-btn app-btn-ghost app-reply-btn",
                    href: "{done_href}",
                    aria_label: "Open: {done_title}",
                    "Open"
                }
            }
            if let Some(error) = &state_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{NOTIFICATION_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_state.clone())}
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot change this notification. Sign in with an account that has access, or try again later." }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub id: String,
    pub title: String,
    pub version: i64,
    pub collection: String,
    pub scope: String,
}

pub fn menu_stamp(slug: &str, port_stamp: &str) -> String {
    let mut stamp = slug.to_owned();
    stamp.push('\u{1f}');
    stamp.push_str(port_stamp);
    stamp
}

pub type SchemaKey = (String, Option<String>);

pub fn schema_fresh<'a>(
    got: Option<&'a (SchemaKey, Result<Option<PublishedMenu>, AppsError>)>,
    current: &SchemaKey,
) -> Option<&'a Result<Option<PublishedMenu>, AppsError>> {
    match got {
        Some((key, result)) if key == current => Some(result),
        _ => None,
    }
}

pub fn menu_entry(menu: &PublishedMenu, scope: &str) -> MenuEntry {
    MenuEntry {
        id: menu.id.clone(),
        title: menu.title.clone(),
        version: menu.version,
        collection: menu.collection.clone(),
        scope: scope.to_owned(),
    }
}

pub fn menu_row(entry: &MenuEntry) -> Row {
    Row {
        id: entry.id.clone(),
        title: entry.title.clone(),
        sub: format!("version {} · {}", entry.version, entry.collection),
        meta: entry.id.clone(),
    }
}

pub fn seen_menus(list: Vec<MenuEntry>, entry: MenuEntry) -> Vec<MenuEntry> {
    let mut next: Vec<MenuEntry> = list
        .into_iter()
        .filter(|seen| seen.id != entry.id)
        .collect();
    next.insert(0, entry);
    next.truncate(50);
    next
}

pub fn menu_hits(list: &[MenuEntry], query: &str) -> Vec<MenuEntry> {
    list.iter()
        .filter(|entry| finds(&menu_row(entry), query))
        .cloned()
        .collect()
}

pub fn scoped_menus(list: &[MenuEntry], stamp: &str) -> Vec<MenuEntry> {
    list.iter()
        .filter(|entry| entry.scope == stamp)
        .cloned()
        .collect()
}

pub fn without_menu(list: Vec<MenuEntry>, id: &str) -> Vec<MenuEntry> {
    list.into_iter().filter(|entry| entry.id != id).collect()
}

pub fn restore_entry(list: &[MenuEntry], stamp: &str, id: &str) -> Option<MenuEntry> {
    list.iter()
        .find(|entry| entry.id == id && entry.scope == stamp)
        .cloned()
}

pub fn browse_cleared(error: Option<&AppsError>) -> bool {
    matches!(
        error,
        Some(
            AppsError::Unauthorized | AppsError::Forbidden(_) | AppsError::BroadcastScope(_)
        )
    )
}

pub fn list_cleared(error: Option<&AppsError>) -> bool {
    matches!(
        error,
        Some(
            AppsError::Unauthorized | AppsError::Forbidden(_) | AppsError::BroadcastScope(_)
        )
    )
}

pub fn notice_compose_ready(shown: bool, error: Option<&AppsError>) -> bool {
    shown && !list_cleared(error)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuChoice {
    pub id: String,
    pub title: String,
    pub version: i64,
    pub scope: String,
}

pub fn menu_choice(summary: &PublishedMenuSummary, scope: &str) -> MenuChoice {
    MenuChoice {
        id: summary.id.clone(),
        title: summary.title.clone(),
        version: summary.version,
        scope: scope.to_owned(),
    }
}

pub fn menu_choice_row(choice: &MenuChoice) -> Row {
    Row {
        id: choice.id.clone(),
        title: choice.title.clone(),
        sub: format!("version {}", choice.version),
        meta: choice.id.clone(),
    }
}

pub fn scoped_choices(list: &[MenuChoice], stamp: &str) -> Vec<MenuChoice> {
    list.iter()
        .filter(|choice| choice.scope == stamp)
        .cloned()
        .collect()
}

pub fn choice_hits(list: &[MenuChoice], query: &str) -> Vec<MenuChoice> {
    list.iter()
        .filter(|choice| finds(&menu_choice_row(choice), query))
        .cloned()
        .collect()
}

pub fn without_choice(list: Vec<MenuChoice>, id: &str) -> Vec<MenuChoice> {
    list.into_iter().filter(|choice| choice.id != id).collect()
}

pub fn choice_in_scope(list: &[MenuChoice], stamp: &str, id: &str) -> bool {
    list.iter()
        .any(|choice| choice.id == id && choice.scope == stamp)
}

pub fn choice_cleared(error: Option<&AppsError>) -> bool {
    matches!(
        error,
        Some(
            AppsError::Unauthorized
                | AppsError::Forbidden(_)
                | AppsError::BroadcastScope(_)
                | AppsError::NotFound
        )
    )
}

pub fn join_choice_pages(pages: Vec<PublishedMenuPage>) -> PublishedMenuPage {
    let mut items: Vec<PublishedMenuSummary> = Vec::new();
    let mut next_cursor: Option<String> = None;
    for page in pages {
        next_cursor = page.next_cursor;
        for summary in page.items {
            if !items.iter().any(|seen| seen.id == summary.id) {
                items.push(summary);
            }
        }
    }
    PublishedMenuPage { items, next_cursor }
}

pub fn choices_cursor(current: Option<&str>, page: &PublishedMenuPage) -> Option<String> {
    page.next_cursor
        .clone()
        .filter(|cursor| !cursor.is_empty() && Some(cursor.as_str()) != current)
}

fn menu_field_row(
    field: MenuFieldDef,
    texts_now: BTreeMap<String, String>,
    flags_now: BTreeMap<String, bool>,
    error: Option<String>,
    locked: bool,
    mut texts: Signal<BTreeMap<String, String>>,
    mut flags: Signal<BTreeMap<String, bool>>,
    mut held_key: Signal<String>,
    mut done: Signal<Option<SubmittedMenu>>,
) -> Element {
    let name = field.name.clone();
    let input_id = format!("menu-field-{name}");
    let error_id = format!("{input_id}-error");
    let described = if error.is_some() {
        error_id.clone()
    } else {
        String::new()
    };
    let error_node = error.as_ref().map(|message| {
        rsx! {
            p { class: "app-error", role: "alert", id: "{error_id}", "{message}" }
        }
    });
    let text_value = texts_now.get(&name).cloned().unwrap_or_default();
    if field.kind == MenuFieldKind::Boolean {
        let checked = flags_now
            .get(&name)
            .copied()
            .unwrap_or_else(|| field_flag(&field));
        return rsx! {
            div { class: "app-form-field", key: "{name}",
                label { class: "app-check",
                    input {
                        r#type: "checkbox",
                        checked: checked,
                        disabled: locked,
                        aria_invalid: error.is_some(),
                        aria_describedby: "{described}",
                        onchange: move |evt| {
                            if locked {
                                return;
                            }
                            let mut next = flags.read().clone();
                            next.insert(name.clone(), evt.value() == "true");
                            flags.set(next);
                            held_key.set(String::new());
                            done.set(None);
                        },
                    }
                    "{field.label}"
                    if field.required { " *" }
                }
                {error_node}
            }
        };
    }
    let label = rsx! {
        label { r#for: "{input_id}",
            "{field.label}"
            if field.required { " *" }
            span { class: "app-form-hint", " · {kind_hint(field.kind)}" }
        }
    };
    if field.kind == MenuFieldKind::Date {
        return rsx! {
            div { class: "app-form-field", key: "{name}",
                {label}
                input {
                    id: "{input_id}",
                    class: "app-input",
                    r#type: "date",
                    disabled: locked,
                    aria_invalid: error.is_some(),
                    aria_describedby: "{described}",
                    value: "{text_value}",
                    oninput: move |evt| {
                        if locked {
                            return;
                        }
                        let mut next = texts.read().clone();
                        next.insert(name.clone(), evt.value());
                        texts.set(next);
                        held_key.set(String::new());
                        done.set(None);
                    },
                }
                {error_node}
            }
        };
    }
    if field.kind == MenuFieldKind::Number || field.kind == MenuFieldKind::Money {
        return rsx! {
            div { class: "app-form-field", key: "{name}",
                {label}
                input {
                    id: "{input_id}",
                    class: "app-input",
                    r#type: "text",
                    inputmode: "numeric",
                    disabled: locked,
                    aria_invalid: error.is_some(),
                    aria_describedby: "{described}",
                    placeholder: "{kind_hint(field.kind)}",
                    value: "{text_value}",
                    oninput: move |evt| {
                        if locked {
                            return;
                        }
                        let mut next = texts.read().clone();
                        next.insert(name.clone(), evt.value());
                        texts.set(next);
                        held_key.set(String::new());
                        done.set(None);
                    },
                }
                {error_node}
            }
        };
    }
    rsx! {
        div { class: "app-form-field", key: "{name}",
            {label}
            input {
                id: "{input_id}",
                class: "app-input",
                r#type: "text",
                disabled: locked,
                aria_invalid: error.is_some(),
                aria_describedby: "{described}",
                value: "{text_value}",
                oninput: move |evt| {
                    if locked {
                        return;
                    }
                    let mut next = texts.read().clone();
                    next.insert(name.clone(), evt.value());
                    texts.set(next);
                    held_key.set(String::new());
                    done.set(None);
                },
            }
            {error_node}
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuIntent {
    pub menu_id: String,
    pub version: i64,
    pub values: BTreeMap<String, Value>,
}

pub fn same_menu_intent(
    held: &MenuIntent,
    menu_id: &str,
    version: i64,
    values: &BTreeMap<String, Value>,
) -> bool {
    held.menu_id == menu_id && held.version == version && held.values == *values
}

pub fn held_uncertain(
    held: Option<&MenuIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn menu_switch_blocked(
    submitting: bool,
    held: Option<&MenuIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    submitting || held_uncertain(held, key, error, latched)
}

pub fn latch_after(previous: bool, error: Option<&AppsError>, success: bool) -> bool {
    if success {
        return false;
    }
    match error {
        Some(AppsError::Unavailable(_)) => true,
        Some(
            AppsError::Invalid(_)
            | AppsError::Conflict(_)
            | AppsError::Forbidden(_)
            | AppsError::BroadcastScope(_)
            | AppsError::NotFound,
        ) => false,
        _ => previous,
    }
}

pub fn seed_preserves_held(
    held: Option<&MenuIntent>,
    key: &str,
    latched: bool,
    menu_id: &str,
    version: i64,
) -> bool {
    latched
        && !key.is_empty()
        && matches!(held, Some(want) if want.menu_id == menu_id && want.version == version)
}

pub fn menu_done_blocks_submit(done: Option<&SubmittedMenu>) -> bool {
    done.is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormFault {
    Denied,
    Unavailable,
    Offline,
}

fn offline_like(message: &str) -> bool {
    let lowered = message.to_ascii_lowercase();
    lowered.trim().is_empty()
        || [
            "offline",
            "browser request failed",
            "network",
            "connection",
            "timed out",
            "timeout",
            "unreachable",
            "dns",
            "could not resolve",
            "failed to connect",
        ]
        .iter()
        .any(|needle| lowered.contains(needle))
}

pub fn form_fault(error: &AppsError) -> Option<FormFault> {
    match error {
        AppsError::Unauthorized | AppsError::Forbidden(_) | AppsError::BroadcastScope(_) => {
            Some(FormFault::Denied)
        }
        AppsError::Unavailable(message) if offline_like(message) => Some(FormFault::Offline),
        AppsError::Unavailable(_) => Some(FormFault::Unavailable),
        _ => None,
    }
}

pub fn form_fault_line(error: &AppsError, submitting: bool) -> Option<&'static str> {
    match form_fault(error)? {
        FormFault::Denied if submitting => Some(
            "Access to submit this published form was denied with your current sign-in. Sign in with an account that has access, then try again.",
        ),
        FormFault::Denied => Some(
            "Access to this published form was denied with your current sign-in. Open it again with an account that has access.",
        ),
        FormFault::Unavailable if submitting => Some(
            "This published form is unavailable, so this submission did not complete. Try again later.",
        ),
        FormFault::Unavailable => Some(
            "This published form is unavailable right now, so nothing was loaded. Try again later.",
        ),
        FormFault::Offline if submitting => Some(
            "This submission did not complete as a connection problem — you may be offline. Reconnect, then try again under the same reference.",
        ),
        FormFault::Offline => Some(
            "This published form could not be reached — you may be offline. Reconnect, then try again.",
        ),
    }
}

#[allow(non_snake_case)]
pub fn MenuForm(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut menu_ref = use_signal(String::new);
    let mut wanted = use_signal(|| None::<String>);
    let mut texts = use_signal(BTreeMap::<String, String>::new);
    let mut flags = use_signal(BTreeMap::<String, bool>::new);
    let mut seeded = use_signal(|| None::<(String, i64)>);
    let mut intent = use_signal(|| None::<MenuIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(|| None::<Vec<(String, String)>>);
    let mut latched = use_signal(|| false);
    let mut done = use_signal(|| None::<SubmittedMenu>);
    let mut seen = use_signal(Vec::<MenuEntry>::new);
    let mut menu_query = use_signal(String::new);
    let mut want_pages = use_signal(|| 1usize);
    let mut found = use_signal(Vec::<MenuChoice>::new);
    let mut found_next = use_signal(|| None::<String>);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut wanted_stamp = use_signal(|| stamp_now);
    let port_changed = !Arc::ptr_eq(&live_port.read(), &port);
    if port_changed {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let stamp_changed = wanted_stamp.read().as_str() != current_stamp.as_str();
    if stamp_changed {
        wanted_stamp.set(current_stamp.clone());
    }
    let schema = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = (wanted_stamp.read().clone(), wanted.read().clone());
        let result = match &key.1 {
            Some(id) => p.get_published_menu(id).await,
            None => Ok(None),
        };
        (key, result)
    });
    let submit = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.submit_menu(&want.menu_id, want.version, &want.values, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    let choices = use_resource(move || async move {
        let p = live_port.read().clone();
        let stamp = wanted_stamp.read().clone();
        let want = *want_pages.read();
        let mut got: Vec<PublishedMenuPage> = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..want {
            match p.list_published_menus(cursor.as_deref()).await {
                Ok(page) => {
                    let next = choices_cursor(cursor.as_deref(), &page);
                    let done = next.is_none();
                    got.push(page);
                    cursor = next;
                    if done {
                        break;
                    }
                }
                Err(error) => return (stamp, Err(error)),
            }
        }
        let mut joined = join_choice_pages(got);
        joined.next_cursor = cursor;
        (stamp, Ok(joined))
    });
    use_effect(move || {
        let got = choices.read();
        let Some((stamp, result)) = (*got).as_ref() else {
            return;
        };
        if stamp.as_str() != wanted_stamp.read().as_str() {
            return;
        }
        match result {
            Ok(page) => {
                let next_found: Vec<MenuChoice> = page
                    .items
                    .iter()
                    .map(|summary| menu_choice(summary, stamp))
                    .collect();
                if *found.read() != next_found {
                    found.set(next_found);
                }
                if found_next.read().as_ref() != page.next_cursor.as_ref() {
                    found_next.set(page.next_cursor.clone());
                }
            }
            Err(error) if choice_cleared(Some(error)) => {
                if !found.read().is_empty() {
                    found.set(Vec::new());
                }
                if found_next.read().is_some() {
                    found_next.set(None);
                }
            }
            Err(_) => {}
        }
    });
    use_effect(move || {
        let got = schema.read();
        let current_key = (wanted_stamp.read().clone(), wanted.read().clone());
        if let Some(Ok(Some(menu))) = schema_fresh((*got).as_ref(), &current_key) {
            let current = seen.read().clone();
            let next_seen = seen_menus(current.clone(), menu_entry(menu, &wanted_stamp.read()));
            if next_seen != current {
                seen.set(next_seen);
            }
            let stamp = (menu.id.clone(), menu.version);
            if seeded.read().as_ref() != Some(&stamp) {
                seeded.set(Some(stamp));
                let held = intent.read().clone();
                let key = held_key.read().clone();
                if !seed_preserves_held(
                    held.as_ref(),
                    &key,
                    *latched.read(),
                    &menu.id,
                    menu.version,
                ) {
                    texts.set(
                        menu.visible_fields()
                            .into_iter()
                            .map(|field| (field.name.clone(), field_text(field)))
                            .collect(),
                    );
                    flags.set(
                        menu.visible_fields()
                            .into_iter()
                            .map(|field| (field.name.clone(), field_flag(field)))
                            .collect(),
                    );
                    intent.set(None);
                    held_key.set(String::new());
                    validation.set(None);
                    latched.set(false);
                    done.set(None);
                }
            }
        }
    });
    use_effect(move || {
        let got = submit.read();
        if intent.read().is_none() {
            return;
        }
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                done.set(Some(receipt.clone()));
                intent.set(None);
                held_key.set(String::new());
                validation.set(None);
                latched.set(false);
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let current = wanted_stamp.read().clone();
        if applied_stamp.read().as_str() == current.as_str() {
            return;
        }
        applied_stamp.set(current);
        seen.set(Vec::new());
        found.set(Vec::new());
        found_next.set(None);
        want_pages.set(1);
        menu_query.set(String::new());
        menu_ref.set(String::new());
        wanted.set(None);
        seeded.set(None);
        texts.set(BTreeMap::new());
        flags.set(BTreeMap::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(None);
        latched.set(false);
        done.set(None);
        let mut next = schema;
        next.restart();
        let mut again = submit;
        again.restart();
        let mut fresh = choices;
        fresh.restart();
    });
    use_effect(move || {
        let schema_got = schema.read();
        let submit_got = submit.read();
        let current_key = (wanted_stamp.read().clone(), wanted.read().clone());
        let schema_error = match schema_fresh((*schema_got).as_ref(), &current_key) {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        let submit_error_now = match ((*submit_got).as_ref(), intent.read().as_ref()) {
            (Some(Err(error)), Some(_)) => Some(error.clone()),
            _ => None,
        };
        if list_cleared(schema_error.as_ref()) || browse_cleared(submit_error_now.as_ref()) {
            if !seen.read().is_empty() {
                seen.set(Vec::new());
            }
            if !menu_query.read().is_empty() {
                menu_query.set(String::new());
            }
            if !texts.read().is_empty() {
                texts.set(BTreeMap::new());
            }
            if !flags.read().is_empty() {
                flags.set(BTreeMap::new());
            }
            if seeded.read().is_some() {
                seeded.set(None);
            }
        }
    });
    use_effect(move || {
        let got = schema.read();
        let Some(id) = wanted.read().clone() else {
            return;
        };
        let current_key = (wanted_stamp.read().clone(), Some(id.clone()));
        let gone = match schema_fresh((*got).as_ref(), &current_key) {
            Some(Ok(None)) => true,
            Some(Err(AppsError::NotFound)) => true,
            _ => false,
        };
        if gone {
            let current = seen.read().clone();
            let next_seen = without_menu(current.clone(), &id);
            if next_seen != current {
                seen.set(next_seen);
            }
            let current_found = found.read().clone();
            let next_found = without_choice(current_found.clone(), &id);
            if next_found != current_found {
                found.set(next_found);
            }
        }
    });
    let got_schema = schema.read();
    let current_schema_key = (current_stamp.clone(), wanted.read().clone());
    let schema_now = schema_fresh((*got_schema).as_ref(), &current_schema_key);
    let (menu_now, schema_error) = match schema_now {
        Some(Ok(found)) => (found.clone(), None),
        Some(Err(error)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let schema_waiting = wanted.read().is_some() && schema_now.is_none();
    let got_submit = submit.read();
    let submit_error = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let done_now = done.read().clone();
    let done_blocks = menu_done_blocks_submit(done_now.as_ref());
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let intent_now = intent.read().clone();
    let locked = held_uncertain(
        intent_now.as_ref(),
        &held_key.read(),
        submit_error.as_ref(),
        *latched.read(),
    );
    let nav_blocked = menu_switch_blocked(
        submitting,
        intent_now.as_ref(),
        &held_key.read(),
        submit_error.as_ref(),
        *latched.read(),
    );
    let input_locked = submitting || locked;
    let field_errs: BTreeMap<String, String> = validation
        .read()
        .as_ref()
        .map(|errors| {
            errors
                .iter()
                .filter(|(name, _)| !name.is_empty())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let field_rows: Vec<(MenuFieldDef, Option<String>)> = menu_now
        .as_ref()
        .map(|menu| {
            menu.visible_fields()
                .into_iter()
                .cloned()
                .map(|field| {
                    let field_error = field_errs.get(&field.name).cloned();
                    (field, field_error)
                })
                .collect()
        })
        .unwrap_or_default();
    let texts_now = texts.read().clone();
    let flags_now = flags.read().clone();
    let validation_now = validation.read().clone();
    let ref_now = menu_ref.read().clone();
    let stored_seen = seen.read().clone();
    let seen_now = scoped_menus(&stored_seen, &current_stamp);
    let menu_query_now = menu_query.read().clone();
    let wanted_now = wanted.read().clone();
    let hits_now = menu_hits(&seen_now, &menu_query_now);
    let catalog_now: Vec<(MenuEntry, String, String)> = hits_now
        .iter()
        .map(|entry| (entry.clone(), entry.id.clone(), entry.id.clone()))
        .collect();
    let got_choices = choices.read();
    let choice_error: Option<AppsError> = match (*got_choices).as_ref() {
        Some((stamp, Err(error))) if stamp.as_str() == current_stamp.as_str() => {
            Some(error.clone())
        }
        _ => None,
    };
    let choices_waiting = (*got_choices).is_none();
    let fresh_choices: Option<(Vec<MenuChoice>, Option<String>)> =
        match (*got_choices).as_ref() {
            Some((stamp, Ok(page))) if stamp.as_str() == current_stamp.as_str() => Some((
                page.items
                    .iter()
                    .map(|summary| menu_choice(summary, stamp))
                    .collect(),
                page.next_cursor.clone(),
            )),
            _ => None,
        };
    let stored_found = found.read().clone();
    let found_now = match &fresh_choices {
        Some((list, _)) => list.clone(),
        None if choice_cleared(choice_error.as_ref()) => Vec::new(),
        None => scoped_choices(&stored_found, &current_stamp),
    };
    let found_next_now = match &fresh_choices {
        Some((_, next)) => next.clone(),
        None if choice_cleared(choice_error.as_ref()) => None,
        None => found_next.read().clone(),
    };
    let found_hits_now = choice_hits(&found_now, &menu_query_now);
    let found_catalog_now: Vec<(MenuChoice, String)> = found_hits_now
        .iter()
        .map(|choice| (choice.clone(), choice.id.clone()))
        .collect();
    let menu_no_match = !menu_query_now.trim().is_empty()
        && (!seen_now.is_empty() || !found_now.is_empty())
        && hits_now.is_empty()
        && found_hits_now.is_empty();
    let open_menu = Callback::new(move |id: String| {
        let got = submit.read().clone();
        let held = intent.read().clone();
        let error = match (&got, &held) {
            (Some(Err(error)), Some(_)) => Some(error.clone()),
            _ => None,
        };
        let pending = held.is_some() && got.is_none();
        if menu_switch_blocked(
            pending,
            held.as_ref(),
            &held_key.read(),
            error.as_ref(),
            *latched.read(),
        ) {
            return;
        }
        validation.set(None);
        intent.set(None);
        held_key.set(String::new());
        latched.set(false);
        done.set(None);
        seeded.set(None);
        wanted.set(Some(id));
        let mut next = schema;
        next.restart();
    });
    let load_menu = {
        let open_menu = open_menu.clone();
        Callback::new(move |_: ()| {
            let id = menu_ref.read().trim().to_owned();
            if id.is_empty() {
                validation.set(Some(vec![(
                    String::new(),
                    "Enter a published form reference.".to_owned(),
                )]));
                return;
            }
            open_menu.call(id);
        })
    };
    let open_entry = {
        let open_menu = open_menu.clone();
        Callback::new(move |id: String| {
            let stamp = wanted_stamp.read().clone();
            let stored = seen.read().clone();
            if restore_entry(&stored, &stamp, &id).is_none() {
                return;
            }
            menu_ref.set(id.clone());
            open_menu.call(id);
        })
    };
    let refresh_choices = Callback::new(move |_: ()| {
        want_pages.set(1);
        found.set(Vec::new());
        found_next.set(None);
        let mut next = choices;
        next.restart();
    });
    let more_choices = {
        let next_now = found_next_now.clone();
        Callback::new(move |_: ()| {
            if next_now.is_none() && found_next.read().is_none() {
                return;
            }
            let want = *want_pages.read() + 1;
            want_pages.set(want);
            let mut next = choices;
            next.restart();
        })
    };
    let open_choice = {
        let open_menu = open_menu.clone();
        let effective_found = found_now.clone();
        Callback::new(move |id: String| {
            let stamp = wanted_stamp.read().clone();
            let stored = found.read().clone();
            if !choice_in_scope(&effective_found, &stamp, &id)
                && !choice_in_scope(&stored, &stamp, &id)
            {
                return;
            }
            menu_ref.set(id.clone());
            open_menu.call(id);
        })
    };
    let forget_menu = Callback::new(move |id: String| {
        let is_open = wanted.read().as_deref() == Some(id.as_str());
        if is_open {
            let got = submit.read().clone();
            let held = intent.read().clone();
            let error = match (&got, &held) {
                (Some(Err(error)), Some(_)) => Some(error.clone()),
                _ => None,
            };
            let pending = held.is_some() && got.is_none();
            if menu_switch_blocked(
                pending,
                held.as_ref(),
                &held_key.read(),
                error.as_ref(),
                *latched.read(),
            ) {
                return;
            }
        }
        let next_seen = without_menu(seen.read().clone(), &id);
        seen.set(next_seen);
        if is_open {
            wanted.set(None);
            seeded.set(None);
            intent.set(None);
            held_key.set(String::new());
            validation.set(None);
            latched.set(false);
            done.set(None);
        }
    });
    let reload_schema = Callback::new(move |_: ()| {
        let got = submit.read().clone();
        let held = intent.read().clone();
        let error = match (&got, &held) {
            (Some(Err(error)), Some(_)) => Some(error.clone()),
            _ => None,
        };
        let pending = held.is_some() && got.is_none();
        if menu_switch_blocked(
            pending,
            held.as_ref(),
            &held_key.read(),
            error.as_ref(),
            *latched.read(),
        ) {
            return;
        }
        validation.set(None);
        intent.set(None);
        held_key.set(String::new());
        latched.set(false);
        done.set(None);
        seeded.set(None);
        let mut next = schema;
        next.restart();
    });
    let do_submit = {
        let menu_for_submit = menu_now.clone();
        let locked_now = locked;
        let busy_now = submitting;
        let done_now = done_blocks;
        Callback::new(move |_: ()| {
            if busy_now || done_now {
                return;
            }
            if locked_now {
                validation.set(None);
                let mut next = submit;
                next.restart();
                return;
            }
            let Some(menu) = menu_for_submit.clone() else {
                return;
            };
            if menu.submit_blocked() {
                validation.set(Some(vec![(String::new(), FIELD_BLOCKED.to_owned())]));
                return;
            }
            match collect_values(&menu, &texts.read(), &flags.read()) {
                Ok(values) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_menu_intent(want, &menu.id, menu.version, &values));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(Some(vec![(
                                    String::new(),
                                    "A secure submission key could not be created. Try again."
                                        .to_owned(),
                                )]));
                                return;
                            }
                        }
                    }
                    validation.set(None);
                    intent.set(Some(MenuIntent {
                        menu_id: menu.id.clone(),
                        version: menu.version,
                        values,
                    }));
                    let mut next = submit;
                    next.restart();
                }
                Err(errors) => validation.set(Some(errors)),
            }
        })
    };
    let retry_submit = {
        let do_submit = do_submit.clone();
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(None);
                let mut next = submit;
                next.restart();
                return;
            }
            do_submit.call(());
        })
    };
    let refresh_top = refresh_choices.clone();
    let refresh_head = refresh_choices.clone();
    let is_conflict = matches!(&submit_error, Some(AppsError::Conflict(_)));
    let is_invalid = matches!(&submit_error, Some(AppsError::Invalid(_)));
    let schema_line = schema_error
        .as_ref()
        .and_then(|error| form_fault_line(error, false));
    let submit_line = submit_error
        .as_ref()
        .and_then(|error| form_fault_line(error, true));
    rsx! {
        section { class: "app-card", aria_label: "Published form",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) && !menu_query.read().is_empty() {
                    menu_query.set(String::new());
                }
            },
            style { "{CSS}" }
            {head("Published form", &holding_slug)}
            div { class: "app-search",
                label { r#for: "app-menu-ref", "Published form reference" }
                div { class: "app-search-row",
                    input {
                        id: "app-menu-ref",
                        class: "app-input",
                        r#type: "text",
                        placeholder: "Form reference",
                        value: "{ref_now}",
                        oninput: move |evt| menu_ref.set(evt.value()),
                    }
                    button {
                        class: "app-btn",
                        disabled: schema_waiting || ref_now.trim().is_empty() || nav_blocked,
                        onclick: move |_| load_menu.call(()),
                        if schema_waiting { "Loading…" }
                        if !schema_waiting { "Load published form" }
                    }
                }
                p { class: "app-muted", "Only the currently published version of a form can be loaded and submitted." }
            }
            if choices_waiting && found_now.is_empty() {
                p { class: "app-muted", role: "status", "Loading available forms…" }
            }
            if let Some(error) = &choice_error {
                if choice_cleared(Some(error)) {
                    {fail_block(error, refresh_choices.clone())}
                }
                if !choice_cleared(Some(error)) {
                    div { class: "app-search-row",
                        p { class: "app-muted", "Available forms are unavailable right now. You can still open a form by reference above." }
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: choices_waiting,
                            onclick: move |_| refresh_top.call(()),
                            "Refresh"
                        }
                    }
                }
            }
            if seen_now.is_empty() && found_now.is_empty() && !choices_waiting && choice_error.is_none() {
                p { class: "app-muted", "There is no published-form list to browse. Open a form by reference and it will stay here for this session." }
            }
            if !seen_now.is_empty() || !found_now.is_empty() {
                div { class: "app-search",
                    label { r#for: "app-menu-query", "Published forms" }
                    div { class: "app-search-row",
                        input {
                            id: "app-menu-query",
                            class: "app-input",
                            r#type: "search",
                            placeholder: "Title, collection or reference",
                            value: "{menu_query_now}",
                            oninput: move |evt| menu_query.set(evt.value()),
                        }
                        if !menu_query_now.trim().is_empty() {
                            button {
                                class: "app-btn app-btn-ghost",
                                onclick: move |_| menu_query.set(String::new()),
                                "Clear search"
                            }
                        }
                    }
                }
                if menu_no_match {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No matching forms" }
                        p { class: "app-muted", "Try a different search." }
                        button {
                            class: "app-btn app-btn-ghost",
                            onclick: move |_| menu_query.set(String::new()),
                            "View all forms"
                        }
                    }
                }
                if !found_now.is_empty() {
                    div { class: "app-search-row",
                        p { class: "app-muted", "Available forms" }
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: choices_waiting,
                            onclick: move |_| refresh_head.call(()),
                            if choices_waiting { "Loading…" }
                            if !choices_waiting { "Refresh" }
                        }
                    }
                    if !menu_query_now.trim().is_empty() {
                        p { class: "app-muted", role: "status", "{showing_line(found_hits_now.len(), Some(found_now.len()), \"form\", \"forms\")}" }
                    }
                    div { class: "app-rows",
                        for (choice, open_id) in found_catalog_now {
                            div { class: "app-menu-item", key: "{choice.id}",
                                button {
                                    class: if wanted_now.as_ref() == Some(&choice.id) { "app-row app-row-active" } else { "app-row" },
                                    aria_pressed: if wanted_now.as_ref() == Some(&choice.id) { "true" } else { "false" },
                                    disabled: nav_blocked,
                                    onclick: move |_| open_choice.call(open_id.clone()),
                                    span {
                                        span { class: "app-tag", "Form" }
                                        span { class: "app-row-title", "{choice.title}" }
                                        span { class: "app-row-sub", "version {choice.version}" }
                                    }
                                    span { class: "app-row-amount", "{choice.id}" }
                                }
                            }
                        }
                    }
                    if found_next_now.is_some() {
                        button {
                            class: "app-btn app-btn-ghost app-more",
                            disabled: choices_waiting,
                            onclick: move |_| more_choices.call(()),
                            if choices_waiting { "Loading…" }
                            if !choices_waiting { "Load more forms" }
                        }
                    }
                }
                if !seen_now.is_empty() {
                    p { class: "app-muted", role: "status", "{showing_line(hits_now.len(), Some(seen_now.len()), \"form\", \"forms\")}" }
                    div { class: "app-rows",
                        for (entry, open_id, forget_id) in catalog_now {
                            div { class: "app-menu-item", key: "{entry.id}",
                                button {
                                    class: if wanted_now.as_ref() == Some(&entry.id) { "app-row app-row-active" } else { "app-row" },
                                    aria_pressed: if wanted_now.as_ref() == Some(&entry.id) { "true" } else { "false" },
                                    disabled: nav_blocked,
                                    onclick: move |_| open_entry.call(open_id.clone()),
                                    span {
                                        span { class: "app-tag", "Form" }
                                        span { class: "app-row-title", "{entry.title}" }
                                        span { class: "app-row-sub", "version {entry.version} · {entry.collection}" }
                                    }
                                    span { class: "app-row-amount", "{entry.id}" }
                                }
                                button {
                                    class: "app-btn app-btn-ghost",
                                    aria_label: "Remove {entry.title}",
                                    disabled: nav_blocked && wanted_now.as_ref() == Some(&forget_id),
                                    onclick: move |_| forget_menu.call(forget_id.clone()),
                                    "Remove"
                                }
                            }
                        }
                    }
                }
            }
            if schema_waiting {
                p { class: "app-muted", role: "status", "Loading…" }
            }
            if let Some(error) = &schema_error {
                {fail_block(error, reload_schema.clone())}
                if let Some(line) = schema_line {
                    p { class: "app-muted", "{line}" }
                }
            }
            if wanted.read().is_some() && !schema_waiting && schema_error.is_none() && menu_now.is_none() {
                div { class: "app-empty",
                    p { class: "app-empty-title", "No published form" }
                    p { class: "app-muted", "No published form exists for that reference in this workspace. Check the reference, or sign in again if your session expired." }
                }
            }
            if let Some(menu) = &menu_now {
                h2 { class: "app-h2", "{menu.title} · version {menu.version}" }
                p { class: "app-muted", role: "status",
                    "Submitting writes to the {menu.collection} collection at version {menu.version}."
                }
                for (field, field_error) in field_rows {
                    {menu_field_row(field, texts_now.clone(), flags_now.clone(), field_error, input_locked, texts, flags, held_key, done)}
                }
                if menu.submit_blocked() {
                    p { class: "app-muted", role: "alert", "{FIELD_BLOCKED}" }
                }
                if let Some(errors) = &validation_now {
                    div { class: "app-form-errors", role: "alert",
                        for (name, error) in errors.clone() {
                            p { key: "{name}:{error}", class: "app-error", "{error}" }
                        }
                    }
                }
                if let Some(error) = &submit_error {
                    if locked {
                        p { class: "app-muted", role: "alert", "{UNCERTAIN_LINE}" }
                    }
                    {fail_block(error, retry_submit)}
                    if let Some(line) = submit_line {
                        p { class: "app-muted", "{line}" }
                    }
                    if is_invalid {
                        p { class: "app-muted", "The server rejected these entries, so this attempt was not recorded. Correct the fields above and submit again." }
                    }
                    if is_conflict {
                        p { class: "app-muted", "This form changed since it was loaded. Reload the published form, check your entries against the new version, and submit again. Your entries above are kept until you reload." }
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: nav_blocked,
                            onclick: move |_| reload_schema.call(()),
                            "Reload published form"
                        }
                    }
                }
                if let Some(submitted) = &done_now {
                    p { class: "app-muted", role: "status",
                        "Submitted against {submitted.collection} at version {submitted.version}. Change an entry to submit again."
                    }
                }
                button {
                    class: "app-btn",
                    disabled: submitting || menu.submit_blocked() || done_blocks,
                    onclick: move |_| do_submit.call(()),
                    if submitting { "Submitting…" }
                    if !submitting { "Submit form" }
                }
            }
        }
    }
}

#[cfg(test)]
mod menu_form_tests {
    use super::*;

    fn field(name: &str, kind: MenuFieldKind) -> MenuFieldDef {
        MenuFieldDef {
            name: name.to_owned(),
            label: name.to_owned(),
            kind,
            required: false,
            min_length: None,
            max_length: None,
            min_value: None,
            max_value: None,
            default: None,
            audience: Vec::new(),
        }
    }

    fn summary(id: &str, title: &str, version: i64) -> PublishedMenuSummary {
        PublishedMenuSummary {
            id: id.to_owned(),
            title: title.to_owned(),
            version,
        }
    }

    fn menu() -> PublishedMenu {
        let mut note = field("note", MenuFieldKind::Text);
        note.required = true;
        note.min_length = Some(2);
        note.max_length = Some(9);
        let mut hours = field("hours", MenuFieldKind::Number);
        hours.min_value = Some(0);
        hours.max_value = Some(24);
        hours.default = Some(Value::from(4));
        let mut amount = field("amount", MenuFieldKind::Money);
        amount.default = Some(Value::from(150));
        let mut reviewed = field("reviewed", MenuFieldKind::Boolean);
        reviewed.default = Some(Value::Bool(true));
        let mut starts = field("starts_on", MenuFieldKind::Date);
        starts.required = true;
        PublishedMenu {
            id: "shift-record".to_owned(),
            title: "Shift record".to_owned(),
            version: 2,
            collection: "ext_shift_records".to_owned(),
            fields: vec![note, hours, amount, reviewed, starts],
        }
    }

    #[test]
    fn typed_parsing_rejects_decimals_bounds_and_bad_dates() {
        let form = menu();
        let hours = &form.fields[1];
        assert_eq!(parse_field(hours, "7"), Ok(Some(Value::from(7))));
        assert!(parse_field(hours, "7.5").is_err());
        assert!(parse_field(hours, "1e3").is_err());
        assert!(parse_field(hours, "-1").is_err());
        assert!(parse_field(hours, "25").is_err());
        assert!(parse_field(hours, "99999999999999999999").is_err());
        assert_eq!(parse_field(hours, ""), Ok(None));
        let starts = &form.fields[4];
        assert_eq!(
            parse_field(starts, "2028-02-29"),
            Ok(Some(Value::String("2028-02-29".to_owned())))
        );
        assert!(parse_field(starts, "2027-02-29").is_err());
        assert!(parse_field(starts, "2028-13-01").is_err());
        assert!(parse_field(starts, "01/02/2028").is_err());
        let note = &form.fields[0];
        assert!(parse_field(note, &"\u{e9}".repeat(9)).is_ok());
    }

    #[test]
    fn build_omits_empty_optionals_and_keeps_typed_values() {
        let form = menu();
        let mut texts: BTreeMap<String, String> = BTreeMap::new();
        texts.insert("note".to_owned(), "night".to_owned());
        texts.insert("hours".to_owned(), String::new());
        texts.insert("amount".to_owned(), "250".to_owned());
        texts.insert("starts_on".to_owned(), "2028-03-01".to_owned());
        let mut flags: BTreeMap<String, bool> = BTreeMap::new();
        flags.insert("reviewed".to_owned(), false);
        let values = build_values(&form, &texts, &flags).expect("valid values");
        assert_eq!(values["note"], Value::String("night".to_owned()));
        assert_eq!(values["amount"], Value::from(250));
        assert_eq!(values["reviewed"], Value::Bool(false));
        assert!(!values.contains_key("hours"));
        assert_eq!(values.len(), 4);
    }

    #[test]
    fn build_requires_required_fields_and_applies_seeded_defaults() {
        let form = menu();
        let empty = BTreeMap::new();
        let no_flags: BTreeMap<String, bool> = BTreeMap::new();
        let errors = build_values(&form, &empty, &no_flags).expect_err("required missing");
        assert_eq!(errors.len(), 2);

        let seeded: BTreeMap<String, String> = form
            .fields
            .iter()
            .map(|field| (field.name.clone(), field_text(field)))
            .collect();
        let mut texts = seeded;
        texts.insert("note".to_owned(), "day".to_owned());
        texts.insert("starts_on".to_owned(), "2028-03-01".to_owned());
        let values = build_values(&form, &texts, &BTreeMap::new()).expect("seeded values");
        assert_eq!(values["hours"], Value::from(4));
        assert_eq!(values["amount"], Value::from(150));
        assert_eq!(values["reviewed"], Value::Bool(true));
    }

    #[test]
    fn gated_field_is_not_visible_and_blocks_build_without_leaking_label() {
        let mut form = menu();
        let mut gated = field("pay_band", MenuFieldKind::Money);
        gated.label = "Secret pay band".to_owned();
        gated.required = true;
        gated.audience = vec!["managers".to_owned()];
        form.fields.push(gated);
        assert_eq!(form.visible_fields().len(), 5);
        assert!(form.visible_fields().iter().all(|field| field.visible()));
        assert!(form.submit_blocked());
        let mut texts: BTreeMap<String, String> = BTreeMap::new();
        texts.insert("note".to_owned(), "night".to_owned());
        texts.insert("starts_on".to_owned(), "2028-03-01".to_owned());
        texts.insert("pay_band".to_owned(), "900".to_owned());
        let errors = build_values(&form, &texts, &BTreeMap::new()).expect_err("blocked");
        assert_eq!(errors, vec![FIELD_BLOCKED.to_owned()]);
        assert!(!errors[0].contains("Secret pay band"));
        assert!(!errors[0].contains("pay_band"));
    }

    #[test]
    fn ungated_menu_is_visible_and_not_blocked() {
        let form = menu();
        assert_eq!(form.visible_fields().len(), form.fields.len());
        assert!(!form.submit_blocked());
    }

    #[test]
    fn seen_menus_dedupes_by_id_and_searches_loaded_forms() {
        let form = menu();
        let first = seen_menus(Vec::new(), menu_entry(&form, "scope-a"));
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].scope, "scope-a");
        assert_eq!(menu_row(&first[0]).sub, "version 2 · ext_shift_records");
        assert_eq!(menu_row(&first[0]).meta, "shift-record");
        let mut newer = form.clone();
        newer.version = 3;
        let second = seen_menus(first, menu_entry(&newer, "scope-a"));
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].version, 3);
        let mut other = form.clone();
        other.id = "leave-record".to_owned();
        other.title = "Leave record".to_owned();
        let third = seen_menus(second, menu_entry(&other, "scope-a"));
        assert_eq!(third.len(), 2);
        assert_eq!(third[0].id, "leave-record");
        assert_eq!(menu_hits(&third, "Shift record").len(), 1);
        assert_eq!(menu_hits(&third, "leave-record").len(), 1);
        assert_eq!(menu_hits(&third, "").len(), 2);
        assert!(menu_hits(&third, "missing").is_empty());
    }

    #[test]
    fn scoped_browse_restore_and_forget_stay_in_scope() {
        let form = menu();
        let home = menu_entry(&form, "acme\u{1f}");
        let mut foreign = form.clone();
        foreign.id = "leave-record".to_owned();
        foreign.title = "Leave record".to_owned();
        let away = menu_entry(&foreign, "northstar\u{1f}");
        let list = seen_menus(vec![home.clone()], away.clone());
        assert_eq!(scoped_menus(&list, "acme\u{1f}"), vec![home.clone()]);
        assert_eq!(scoped_menus(&list, "northstar\u{1f}"), vec![away.clone()]);
        assert!(scoped_menus(&list, "other").is_empty());
        assert_eq!(
            restore_entry(&list, "acme\u{1f}", "shift-record"),
            Some(home.clone())
        );
        assert_eq!(restore_entry(&list, "acme\u{1f}", "leave-record"), None);
        assert_eq!(
            restore_entry(&list, "northstar\u{1f}", "shift-record"),
            None
        );
        assert_eq!(restore_entry(&list, "acme\u{1f}", "missing"), None);
        assert_eq!(without_menu(list.clone(), "shift-record"), vec![away]);
        assert_eq!(without_menu(list.clone(), "missing"), list);
    }

    #[test]
    fn stamp_and_browse_clear_matrix() {
        assert_eq!(menu_stamp("acme", ""), "acme\u{1f}");
        assert_ne!(menu_stamp("acme", "a"), menu_stamp("acme", "b"));
        assert_ne!(menu_stamp("acme", "a"), menu_stamp("northstar", "a"));
        assert!(browse_cleared(Some(&AppsError::Unauthorized)));
        assert!(browse_cleared(Some(&AppsError::Forbidden("x".to_owned()))));
        assert!(browse_cleared(Some(&AppsError::BroadcastScope("x".to_owned()))));
        assert!(list_cleared(Some(&AppsError::Unauthorized)));
        assert!(list_cleared(Some(&AppsError::Forbidden("x".to_owned()))));
        assert!(list_cleared(Some(&AppsError::BroadcastScope("x".to_owned()))));
        assert!(!list_cleared(Some(&AppsError::NotFound)));
        assert!(!list_cleared(Some(&AppsError::Unavailable("x".to_owned()))));
        assert!(!list_cleared(Some(&AppsError::Invalid("x".to_owned()))));
        assert!(!list_cleared(Some(&AppsError::Conflict("x".to_owned()))));
        assert!(!list_cleared(None));
        assert!(!browse_cleared(Some(&AppsError::NotFound)));
        assert!(!browse_cleared(Some(&AppsError::Unavailable(
            "x".to_owned()
        ))));
        assert!(!browse_cleared(Some(&AppsError::Invalid("x".to_owned()))));
        assert!(!browse_cleared(Some(&AppsError::Conflict("x".to_owned()))));
        assert!(!browse_cleared(None));
    }

    #[test]
    fn notice_compose_waits_for_load_and_hides_when_denied() {
        assert!(!notice_compose_ready(false, None));
        assert!(!notice_compose_ready(false, Some(&AppsError::Unavailable("x".to_owned()))));
        assert!(!notice_compose_ready(
            true,
            Some(&AppsError::Forbidden("x".to_owned()))
        ));
        assert!(!notice_compose_ready(
            true,
            Some(&AppsError::BroadcastScope("x".to_owned()))
        ));
        assert!(!notice_compose_ready(true, Some(&AppsError::Unauthorized)));
        assert!(notice_compose_ready(true, None));
        assert!(notice_compose_ready(
            true,
            Some(&AppsError::Unavailable("x".to_owned()))
        ));
        assert!(notice_compose_ready(true, Some(&AppsError::NotFound)));
    }

    #[test]
    fn stale_schema_completion_rejected_for_data_and_error() {
        let form = menu();
        let stamp = menu_stamp("acme", "actor-1\u{1f}company-1");
        let current: SchemaKey = (stamp.clone(), Some(form.id.clone()));
        let prior_stamp: SchemaKey = (
            menu_stamp("acme", "actor-0\u{1f}company-0"),
            Some(form.id.clone()),
        );
        let prior_id: SchemaKey = (stamp.clone(), Some("leave-record".to_owned()));
        let done: Result<Option<PublishedMenu>, AppsError> = Ok(Some(form.clone()));
        assert_eq!(
            schema_fresh(Some(&(current.clone(), done.clone())), &current),
            Some(&done)
        );
        assert_eq!(schema_fresh(Some(&(prior_stamp, done.clone())), &current), None);
        assert_eq!(schema_fresh(Some(&(prior_id, done)), &current), None);
        let failed: Result<Option<PublishedMenu>, AppsError> =
            Err(AppsError::Forbidden("no".to_owned()));
        let prior_stamp: SchemaKey = (
            menu_stamp("acme", "actor-0\u{1f}company-0"),
            Some(form.id.clone()),
        );
        assert_eq!(schema_fresh(Some(&(prior_stamp, failed.clone())), &current), None);
        assert_eq!(
            schema_fresh(Some(&(current.clone(), failed.clone())), &current),
            Some(&failed)
        );
        assert_eq!(schema_fresh(None, &current), None);
    }

    #[test]
    fn choice_pages_join_dedupe_and_stay_in_scope() {
        let first = PublishedMenuPage {
            items: vec![
                summary("shift-record", "Shift record", 2),
                summary("leave-record", "Leave record", 1),
            ],
            next_cursor: Some("cur-2".to_owned()),
        };
        assert_eq!(choices_cursor(None, &first), Some("cur-2".to_owned()));
        assert_eq!(choices_cursor(Some("cur-2"), &first), None);
        let second = PublishedMenuPage {
            items: vec![
                summary("leave-record", "Leave record", 1),
                summary("pay-record", "Pay record", 3),
            ],
            next_cursor: None,
        };
        assert_eq!(choices_cursor(Some("cur-2"), &second), None);
        let joined = join_choice_pages(vec![first, second]);
        assert_eq!(joined.items.len(), 3);
        assert_eq!(joined.items[0].id, "shift-record");
        assert_eq!(joined.items[2].id, "pay-record");
        assert_eq!(joined.next_cursor, None);
        let home = menu_choice(&joined.items[0], "acme\u{1f}");
        let away = menu_choice(
            &summary("leave-record", "Leave record", 1),
            "northstar\u{1f}",
        );
        let list = vec![home.clone(), away.clone()];
        assert_eq!(scoped_choices(&list, "acme\u{1f}"), vec![home.clone()]);
        assert!(choice_in_scope(&list, "acme\u{1f}", "shift-record"));
        assert!(!choice_in_scope(&list, "acme\u{1f}", "leave-record"));
        assert!(!choice_in_scope(&list, "northstar\u{1f}", "shift-record"));
        assert_eq!(menu_choice_row(&home).sub, "version 2");
        assert_eq!(menu_choice_row(&home).meta, "shift-record");
        assert_eq!(choice_hits(&list, "SHIFT").len(), 1);
        assert_eq!(without_choice(list.clone(), "shift-record"), vec![away]);
        assert_eq!(without_choice(list.clone(), "missing"), list);
        assert!(choice_cleared(Some(&AppsError::Unauthorized)));
        assert!(choice_cleared(Some(&AppsError::Forbidden("x".to_owned()))));
        assert!(choice_cleared(Some(&AppsError::NotFound)));
        assert!(!choice_cleared(Some(&AppsError::Unavailable(
            "x".to_owned()
        ))));
        assert!(!choice_cleared(None));
    }

    #[test]
    fn field_errors_attach_to_their_own_field() {
        let form = menu();
        let mut texts: BTreeMap<String, String> = BTreeMap::new();
        texts.insert("hours".to_owned(), "25".to_owned());
        texts.insert("starts_on".to_owned(), "2028-03-01".to_owned());
        let errors = field_errors(&form, &texts, &BTreeMap::new());
        assert_eq!(errors.len(), 2);
        assert_eq!(errors["note"], "note is required.");
        assert_eq!(errors["hours"], "hours must be at most 24.");
        let messages = build_values(&form, &texts, &BTreeMap::new()).expect_err("invalid");
        assert!(
            messages
                .iter()
                .any(|message| message == "note is required.")
        );
        assert!(
            messages
                .iter()
                .any(|message| message == "hours must be at most 24.")
        );
        let mut gated = menu();
        let mut secret = field("pay_band", MenuFieldKind::Money);
        secret.audience = vec!["managers".to_owned()];
        gated.fields.push(secret);
        assert!(field_errors(&gated, &texts, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn uncertain_held_locks_until_definite_outcome() {
        let held = MenuIntent {
            menu_id: "shift-record".to_owned(),
            version: 2,
            values: BTreeMap::new(),
        };
        let down = AppsError::Unavailable("lost response".to_owned());
        assert!(held_uncertain(
            Some(&held),
            "key-00000001",
            Some(&down),
            false
        ));
        assert!(!held_uncertain(
            Some(&held),
            "key-00000001",
            Some(&AppsError::Invalid("bad".to_owned())),
            false
        ));
        assert!(held_uncertain(
            Some(&held),
            "key-00000001",
            Some(&AppsError::Unauthorized),
            true
        ));
        assert!(!held_uncertain(None, "key-00000001", Some(&down), true));
        assert!(!held_uncertain(Some(&held), "", Some(&down), true));
        assert!(latch_after(false, Some(&down), false));
        assert!(!latch_after(
            true,
            Some(&AppsError::Invalid("bad".to_owned())),
            false
        ));
        assert!(!latch_after(
            true,
            Some(&AppsError::Conflict("moved".to_owned())),
            false
        ));
        assert!(latch_after(true, Some(&AppsError::Unauthorized), false));
        let mut latched_now = latch_after(false, Some(&down), false);
        assert!(latched_now);
        assert!(browse_cleared(Some(&AppsError::Unauthorized)));
        latched_now = latch_after(latched_now, Some(&AppsError::Unauthorized), false);
        assert!(latched_now);
        assert!(held_uncertain(
            Some(&held),
            "key-00000001",
            Some(&AppsError::Unauthorized),
            latched_now
        ));
        assert!(!latch_after(true, None, true));
        assert!(same_menu_intent(&held, "shift-record", 2, &BTreeMap::new()));
        assert!(!same_menu_intent(
            &held,
            "shift-record",
            3,
            &BTreeMap::new()
        ));
        let mut changed = BTreeMap::new();
        changed.insert("note".to_owned(), Value::String("day".to_owned()));
        assert!(!same_menu_intent(&held, "shift-record", 2, &changed));
    }

    #[test]
    fn denied_clear_changes_values_so_held_key_is_not_reused() {
        let mut form = menu();
        form.fields[0].required = false;
        form.fields[4].required = false;
        let mut texts: BTreeMap<String, String> = BTreeMap::new();
        texts.insert("note".to_owned(), "night".to_owned());
        texts.insert("starts_on".to_owned(), "2028-03-01".to_owned());
        let held_values = build_values(&form, &texts, &BTreeMap::new()).expect("held values");
        let held = MenuIntent {
            menu_id: form.id.clone(),
            version: form.version,
            values: held_values.clone(),
        };
        let cleared = build_values(&form, &BTreeMap::new(), &BTreeMap::new())
            .expect("cleared values");
        assert!(!same_menu_intent(
            &held,
            &form.id,
            form.version,
            &cleared
        ));
        let rebuilt = build_values(&form, &texts, &BTreeMap::new()).expect("rebuilt values");
        assert!(same_menu_intent(&held, &form.id, form.version, &rebuilt));
        assert!(!held_uncertain(
            Some(&held),
            "key-00000001",
            Some(&AppsError::Forbidden("denied".to_owned())),
            latch_after(true, Some(&AppsError::Forbidden("denied".to_owned())), false)
        ));
    }

    #[test]
    fn stylesheet_uses_ui_tokens_reduced_motion_and_44px_targets() {
        assert!(CSS.matches("var(--ui-").count() >= 10);
        assert!(CSS.contains("prefers-reduced-motion:reduce"));
        assert!(CSS.contains("min-height:44px"));
        assert!(CSS.contains(":focus-visible"));
        for hex in [
            "#17202b", "#62748a", "#1d5fb8", "#d8e0ea", "#e6ecf2", "#b9cbdf", "#b3261e",
            "#eef4fc",
        ] {
            assert_eq!(
                CSS.matches(hex).count(),
                CSS.matches(&format!(",{hex})")).count(),
                "raw hex {hex} outside a token fallback"
            );
        }
        assert_eq!(CSS.matches("#fff").count(), CSS.matches(",#fff)").count());
        for fallback in [
            "var(--ui-ink-strong,#182534)",
            "var(--ui-muted,#586577)",
            "var(--ui-line,#dce2e9)",
            "var(--ui-line-strong,#b9c4d1)",
            "var(--ui-brand,#2f69f5)",
            "var(--ui-brand-soft,#eaf0ff)",
            "var(--ui-red,#a43f39)",
        ] {
            assert!(CSS.contains(fallback), "{fallback}");
        }
        for stale in [
            "#17202b", "#62748a", "#d8e0ea", "#e6ecf2", "#b9cbdf", "#1d5fb8", "#eef4fc",
            "#b3261e", "#f7f9fb",
        ] {
            assert!(!CSS.contains(stale), "{stale}");
        }
    }

    #[test]
    fn form_fault_distinguishes_denied_unavailable_and_offline() {
        let denied = AppsError::Unauthorized;
        assert_eq!(form_fault(&denied), Some(FormFault::Denied));
        assert!(form_fault_line(&denied, false).unwrap().contains("denied"));
        assert!(form_fault_line(&denied, true).unwrap().contains("denied"));
        let unwired = AppsError::Unavailable("published menu discovery is unavailable".to_owned());
        assert_eq!(form_fault(&unwired), Some(FormFault::Unavailable));
        assert!(
            form_fault_line(&unwired, false)
                .unwrap()
                .contains("unavailable")
        );
        let unwired_submit =
            AppsError::Unavailable("published menu submission is unavailable".to_owned());
        assert_eq!(form_fault(&unwired_submit), Some(FormFault::Unavailable));
        let down = AppsError::Unavailable(
            "Supplementary menu form submission persistence is unavailable.".to_owned(),
        );
        assert_eq!(form_fault(&down), Some(FormFault::Unavailable));
        assert!(
            form_fault_line(&down, true)
                .unwrap()
                .contains("unavailable")
        );
        let offline =
            AppsError::Unavailable("browser request failed: network unavailable".to_owned());
        assert_eq!(form_fault(&offline), Some(FormFault::Offline));
        assert!(
            form_fault_line(&offline, false)
                .unwrap()
                .contains("offline")
        );
        assert!(form_fault_line(&offline, true).unwrap().contains("offline"));
        let curl_down = AppsError::Unavailable("curl: (7) Failed to connect to host".to_owned());
        assert_eq!(form_fault(&curl_down), Some(FormFault::Offline));
        let silent = AppsError::Unavailable(String::new());
        assert_eq!(form_fault(&silent), Some(FormFault::Offline));
        assert_eq!(form_fault(&AppsError::NotFound), None);
        assert_eq!(form_fault(&AppsError::Invalid("bad".to_owned())), None);
        assert_eq!(form_fault(&AppsError::Conflict("moved".to_owned())), None);
        let forbidden = AppsError::Forbidden("role denied".to_owned());
        assert_eq!(form_fault(&forbidden), Some(FormFault::Denied));
        let scope = AppsError::BroadcastScope("Choose an audience inside your current scope.".to_owned());
        assert_eq!(form_fault(&scope), Some(FormFault::Denied));
        assert!(form_fault_line(&forbidden, true).unwrap().contains("denied"));
        assert_ne!(
            form_fault_line(&denied, false),
            form_fault_line(&unwired, false)
        );
        assert_ne!(
            form_fault_line(&unwired, false),
            form_fault_line(&offline, false)
        );
        assert_ne!(
            form_fault_line(&offline, false),
            form_fault_line(&offline, true)
        );
    }

    #[test]
    fn menu_switch_blocked_while_pending_or_uncertain() {
        let held = MenuIntent {
            menu_id: "form-a".to_owned(),
            version: 1,
            values: BTreeMap::new(),
        };
        assert!(menu_switch_blocked(true, None, "", None, false));
        assert!(menu_switch_blocked(true, Some(&held), "key-1", None, false));
        let unknown = AppsError::Unavailable("timed out".to_owned());
        assert!(menu_switch_blocked(
            false,
            Some(&held),
            "key-1",
            Some(&unknown),
            false
        ));
        let rejected = AppsError::Invalid("bad entries".to_owned());
        assert!(menu_switch_blocked(
            false,
            Some(&held),
            "key-1",
            Some(&rejected),
            true
        ));
        assert!(!menu_switch_blocked(
            false,
            Some(&held),
            "key-1",
            Some(&rejected),
            false
        ));
        let conflict = AppsError::Conflict("version moved".to_owned());
        assert!(!menu_switch_blocked(
            false,
            Some(&held),
            "key-1",
            Some(&conflict),
            false
        ));
        assert!(!menu_switch_blocked(false, None, "", None, false));
        assert!(!menu_switch_blocked(false, Some(&held), "key-1", None, false));
        let denied_latched = latch_after(
            latch_after(false, Some(&unknown), false),
            Some(&AppsError::Unauthorized),
            false,
        );
        assert!(menu_switch_blocked(
            false,
            Some(&held),
            "key-1",
            Some(&AppsError::Unauthorized),
            denied_latched
        ));
    }

    #[test]
    fn seed_preserves_only_latched_matching_held_intent() {
        let held = MenuIntent {
            menu_id: "shift-record".to_owned(),
            version: 2,
            values: BTreeMap::new(),
        };
        let down = AppsError::Unavailable("lost response".to_owned());
        let mut latched_now = latch_after(false, Some(&down), false);
        assert!(latched_now);
        assert!(browse_cleared(Some(&AppsError::Unauthorized)));
        latched_now = latch_after(latched_now, Some(&AppsError::Unauthorized), false);
        assert!(latched_now);
        assert!(seed_preserves_held(
            Some(&held),
            "key-00000001",
            latched_now,
            "shift-record",
            2
        ));
        assert!(!seed_preserves_held(
            Some(&held),
            "key-00000001",
            latched_now,
            "shift-record",
            3
        ));
        assert!(!seed_preserves_held(
            Some(&held),
            "key-00000001",
            latched_now,
            "leave-record",
            2
        ));
        assert!(!seed_preserves_held(
            Some(&held),
            "key-00000001",
            false,
            "shift-record",
            2
        ));
        assert!(!seed_preserves_held(
            Some(&held),
            "",
            latched_now,
            "shift-record",
            2
        ));
        assert!(!seed_preserves_held(
            None,
            "key-00000001",
            latched_now,
            "shift-record",
            2
        ));
        let settled = latch_after(latched_now, None, true);
        assert!(!settled);
        assert!(!seed_preserves_held(
            Some(&held),
            "key-00000001",
            settled,
            "shift-record",
            2
        ));
    }

    #[test]
    fn settled_receipt_blocks_only_an_unchanged_resubmit() {
        let submitted = SubmittedMenu {
            menu_id: "shift-record".to_owned(),
            company_id: "acme".to_owned(),
            version: 2,
            collection: "ext_shift_records".to_owned(),
        };
        assert!(menu_done_blocks_submit(Some(&submitted)));
        assert!(!menu_done_blocks_submit(None));
    }
}

#[cfg(test)]
mod comment_tests {
    use super::*;

    fn comment(id: &str, author: &str, body: &str, parent: Option<&str>) -> PostComment {
        PostComment {
            id: id.to_owned(),
            post_id: "post-1".to_owned(),
            author_name: author.to_owned(),
            body: body.to_owned(),
            created_at: 10,
            parent_comment_id: parent.map(|_| "c1".to_owned()),
            parent_author_name: parent.map(str::to_owned),
        }
    }

    #[test]
    fn rows_carry_author_body_and_reply_parent() {
        let reply = comment("c2", "Bo", "Second", Some("Ada"));
        let row = comment_row(&reply);
        assert_eq!(row.title, "Bo");
        assert_eq!(row.sub, "Second");
        assert_eq!(row.meta, "Reply to Ada");
        assert_eq!(reply.parent_comment_id, Some("c1".to_owned()));
        let top = comment("c1", "Ada", "First", None);
        assert_eq!(comment_row(&top).meta, "");
        assert_eq!(top.parent_comment_id, None);
        assert!(finds(&comment_row(&reply), "ada"));
        assert!(finds(&comment_row(&reply), "second"));
    }

    #[test]
    fn join_dedupes_ancestors_across_pages_in_order() {
        let first = CommentPage {
            items: vec![
                comment("c3", "Cy", "Third", None),
                comment("c2", "Bo", "Second", Some("Ada")),
            ],
            next_cursor: Some("cur-1".to_owned()),
        };
        let second = CommentPage {
            items: vec![
                comment("c2", "Bo", "Second", Some("Ada")),
                comment("c1", "Ada", "First", None),
            ],
            next_cursor: None,
        };
        let joined = join_comments(vec![first, second]);
        let ids: Vec<&str> = joined.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["c3", "c2", "c1"]);
        assert_eq!(joined.next_cursor, None);
    }

    #[test]
    fn cursor_stops_on_empty_or_repeated_value() {
        let page = CommentPage {
            items: Vec::new(),
            next_cursor: Some("cur-1".to_owned()),
        };
        assert_eq!(comments_cursor(None, &page), Some("cur-1".to_owned()));
        assert_eq!(comments_cursor(Some("cur-1"), &page), None);
        let empty = CommentPage {
            items: Vec::new(),
            next_cursor: Some(String::new()),
        };
        assert_eq!(comments_cursor(None, &empty), None);
    }

    #[test]
    fn draft_trims_and_rejects_blank() {
        assert_eq!(comment_draft("  hello  "), Ok("hello".to_owned()));
        assert!(comment_draft("   ").is_err());
        assert!(comment_draft("").is_err());
    }

    #[test]
    fn locked_holds_only_uncertain_outcomes_with_the_same_key() {
        let held = CommentIntent {
            post_id: "post-1".to_owned(),
            body: "hello".to_owned(),
            parent_comment_id: None,
        };
        let down = AppsError::Unavailable("down".to_owned());
        assert!(comment_locked(Some(&held), "key-0001", Some(&down), false));
        assert!(comment_locked(Some(&held), "key-0001", None, true));
        assert!(!comment_locked(
            Some(&held),
            "key-0001",
            Some(&AppsError::Invalid("bad".to_owned())),
            false
        ));
        assert!(!comment_locked(Some(&held), "", Some(&down), true));
        assert!(!comment_locked(None, "key-0001", Some(&down), true));
        assert!(same_comment_intent(&held, "post-1", "hello", None));
        assert!(!same_comment_intent(&held, "post-2", "hello", None));
        assert!(!same_comment_intent(&held, "post-1", "changed", None));
        assert!(!same_comment_intent(&held, "post-1", "hello", Some("c1")));
        let held_reply = CommentIntent {
            post_id: "post-1".to_owned(),
            body: "hello".to_owned(),
            parent_comment_id: Some("c1".to_owned()),
        };
        assert!(same_comment_intent(&held_reply, "post-1", "hello", Some("c1")));
        assert!(!same_comment_intent(&held_reply, "post-1", "hello", None));
        assert!(!same_comment_intent(&held_reply, "post-1", "hello", Some("c2")));
    }

    #[test]
    fn revision_bumps_only_its_own_key() {
        let home: CommentKey = ("post-1".to_owned(), "acme\u{1f}a".to_owned());
        let list: CommentKey = ("post-1".to_owned(), "acme\u{1f}a".to_owned());
        let other: CommentKey = ("post-2".to_owned(), "acme\u{1f}a".to_owned());
        let mut map: BTreeMap<CommentKey, u64> = BTreeMap::new();
        assert_eq!(revision_of(&map, &home), 0);
        bump_revision(&mut map, &home);
        assert_eq!(revision_of(&map, &list), 1);
        assert_eq!(revision_of(&map, &other), 0);
        bump_revision(&mut map, &home);
        assert_eq!(revision_of(&map, &home), 2);
    }

    #[test]
    fn escape_clears_reply_only_when_idle() {
        assert!(reply_escape_clears(true, false, false));
        assert!(!reply_escape_clears(false, false, false));
        assert!(!reply_escape_clears(true, true, false));
        assert!(!reply_escape_clears(true, false, true));
        assert!(!reply_escape_clears(false, true, true));
    }

    fn notification(id: &str, category: &str, message: &str, read_at: Option<i64>) -> Notification {
        Notification {
            id: id.to_owned(),
            event_id: "e1".to_owned(),
            category: category.to_owned(),
            message: message.to_owned(),
            href: None,
            created_at: 10,
            read_at,
            archived_at: None,
            source_type: "task".to_owned(),
            source_id: "t1".to_owned(),
        }
    }

    #[test]
    fn notification_rows_carry_message_category_and_read_state() {
        let unread = notification("n2", "work", "Gate B closed", None);
        let row = notification_row(&unread);
        assert_eq!(row.id, "n2");
        assert_eq!(row.title, "Gate B closed");
        assert_eq!(row.sub, "work");
        assert_eq!(row.meta, "Unread");
        let read = notification("n1", "notice", "Road closure", Some(50));
        assert_eq!(notification_row(&read).meta, "Read");
        let page = NotificationPage {
            items: vec![unread, read],
            next_cursor: None,
        };
        assert_eq!(notification_rows(&page).len(), 2);
    }

    #[test]
    fn notification_link_accepts_local_paths_and_blocks_denied() {
        let mut item = notification("n1", "work", "Gate B closed", None);
        item.href = Some("/holdings/acme/home".to_owned());
        assert_eq!(
            notification_link(&item, false),
            Some("/holdings/acme/home".to_owned())
        );
        assert_eq!(notification_link(&item, true), None);
        item.href = Some("/staff-tasks/task-1?from=inbox#top".to_owned());
        assert_eq!(
            notification_link(&item, false),
            Some("/staff-tasks/task-1?from=inbox#top".to_owned())
        );
        item.href = None;
        assert_eq!(notification_link(&item, false), None);
        for blocked in [
            "",
            "https://evil.example/home",
            "//evil.example/home",
            "/\\evil.example",
            "javascript:alert(1)",
            "relative/path",
            "/has space",
            "/%2f%2fevil.example",
            "/%5Cevil.example",
        ] {
            item.href = Some(blocked.to_owned());
            assert_eq!(notification_link(&item, false), None, "{blocked:?}");
        }
        item.href = Some(format!("/{}", "a".repeat(500)));
        assert_eq!(notification_link(&item, false), None);
    }

    #[test]
    fn notification_join_dedupes_across_pages_and_cursor_stops() {
        let first = NotificationPage {
            items: vec![
                notification("n3", "work", "Third", None),
                notification("n2", "work", "Second", None),
            ],
            next_cursor: Some("100:n2".to_owned()),
        };
        let second = NotificationPage {
            items: vec![
                notification("n2", "work", "Second", None),
                notification("n1", "notice", "First", Some(40)),
            ],
            next_cursor: Some("100:n2".to_owned()),
        };
        assert_eq!(
            notifications_cursor(None, &first),
            Some("100:n2".to_owned())
        );
        assert_eq!(notifications_cursor(Some("100:n2"), &second), None);
        let joined = join_notifications(vec![first, second]);
        let ids: Vec<&str> = joined.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["n3", "n2", "n1"]);
        assert_eq!(joined.next_cursor, Some("100:n2".to_owned()));
        let empty = NotificationPage {
            items: Vec::new(),
            next_cursor: Some(String::new()),
        };
        assert_eq!(notifications_cursor(None, &empty), None);
    }

    #[test]
    fn notification_state_intent_locks_only_uncertain_outcomes() {
        let held = NotificationStateIntent {
            id: "n1".to_owned(),
            read: Some(true),
            archived: None,
        };
        assert!(same_notification_intent(&held, "n1", Some(true), None));
        assert!(!same_notification_intent(&held, "n1", Some(false), None));
        assert!(!same_notification_intent(&held, "n1", None, Some(true)));
        assert!(!same_notification_intent(&held, "n2", Some(true), None));
        let down = AppsError::Unavailable("down".to_owned());
        assert!(state_locked(Some(&held), "key-0001", Some(&down), false));
        assert!(state_locked(Some(&held), "key-0001", None, true));
        assert!(!state_locked(
            Some(&held),
            "key-0001",
            Some(&AppsError::Forbidden("no".to_owned())),
            false
        ));
        assert!(!state_locked(Some(&held), "", Some(&down), true));
        assert!(!state_locked(None, "key-0001", Some(&down), true));
        assert_eq!(notification_state_line(Some(true), None), "Marked read.");
        assert_eq!(
            notification_state_line(None, Some(true)),
            "Notification archived."
        );
        assert_eq!(notification_state_line(Some(false), None), "Marked unread.");
    }

    #[test]
    fn notice_error_field_maps_draft_messages_to_their_field() {
        assert_eq!(
            notice_error_field("Write a notice title first."),
            NoticeErrorField::Title
        );
        assert_eq!(
            notice_error_field("Keep notice titles under 160 characters."),
            NoticeErrorField::Title
        );
        assert_eq!(
            notice_error_field("Write a notice body first."),
            NoticeErrorField::Body
        );
        assert_eq!(
            notice_error_field("Keep notice bodies under 5,000 characters."),
            NoticeErrorField::Body
        );
        assert_eq!(
            notice_error_field(
                "Broadcast needs a company, branch or department in your work context."
            ),
            NoticeErrorField::Form
        );
        assert_eq!(notice_error_field(""), NoticeErrorField::Form);
        assert_eq!(
            notice_error_field(&notice_draft("", "body").unwrap_err()),
            NoticeErrorField::Title
        );
        assert_eq!(
            notice_error_field(&notice_draft("title", "").unwrap_err()),
            NoticeErrorField::Body
        );
    }

    #[test]
    fn notice_retry_on_cleared_fields_fails_draft_validation() {
        assert_eq!(
            notice_draft("", "").unwrap_err(),
            "Write a notice title first."
        );
        assert_eq!(
            notice_draft("  ", " \t").unwrap_err(),
            "Write a notice title first."
        );
        assert_eq!(
            notice_draft("Road closure", "").unwrap_err(),
            "Write a notice body first."
        );
        assert_eq!(
            notice_draft("Road closure", "Bridge closed.").unwrap(),
            (
                "Road closure".to_owned(),
                "Bridge closed.".to_owned()
            )
        );
    }
}
