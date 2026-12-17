use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::Value;

use crate::port::{
    AppsError, AppsPort, MenuFieldDef, MenuFieldKind, Notice, NoticePage, Post, PostPage,
    PublishedMenu,
};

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
    }
}

pub fn retryable(error: &AppsError) -> bool {
    matches!(error, AppsError::Unauthorized | AppsError::Unavailable(_))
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
            if raw.len() > 4000
                || raw.chars().any(|character| {
                    character.is_control() && character != '\n' && character != '\t'
                })
            {
                return Err(format!(
                    "{} has unsupported characters or is too long.",
                    field.label
                ));
            }
            if let Some(error) = length_error(field, raw.len() as i64) {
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
            if let Some(error) = length_error(field, text.len() as i64) {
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

pub fn build_values(
    menu: &PublishedMenu,
    texts: &BTreeMap<String, String>,
    flags: &BTreeMap<String, bool>,
) -> Result<BTreeMap<String, Value>, Vec<String>> {
    if menu.submit_blocked() {
        return Err(vec![FIELD_BLOCKED.to_owned()]);
    }
    let known: std::collections::BTreeSet<&str> = menu
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut errors: Vec<String> = Vec::new();
    for name in texts.keys() {
        if !known.contains(name.as_str()) {
            errors.push(format!("Unknown field {name}."));
        }
    }
    for name in flags.keys() {
        if !known.contains(name.as_str()) {
            errors.push(format!("Unknown field {name}."));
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
                    errors.push(format!("{} is required.", field.label));
                }
            }
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty() {
        Ok(values)
    } else {
        Err(errors)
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

pub fn notice_rows(page: &NoticePage) -> Vec<Row> {
    page.items.iter().map(notice_row).collect()
}

pub fn find_post<'a>(page: &'a PostPage, id: &str) -> Option<&'a Post> {
    page.items.iter().find(|post| post.id == id)
}

pub fn find_notice<'a>(page: &'a NoticePage, id: &str) -> Option<&'a Notice> {
    page.items.iter().find(|notice| notice.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_post(page: &PostPage, id: &str) -> Pick {
    match find_post(page, id) {
        Some(post) => Pick::Show(post.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_notice(page: &NoticePage, id: &str) -> Pick {
    match find_notice(page, id) {
        Some(notice) => Pick::Show(notice.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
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

fn fail_block(error: &AppsError, retry: Callback<()>) -> Element {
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

#[allow(non_snake_case)]
pub fn AppsHome(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let mut want_posts = use_signal(|| 1usize);
    let posts: Resource<Result<PostPage, AppsError>> = use_resource(move || {
        let p = first.clone();
        async move {
            let want = *want_posts.read();
            let mut got: Vec<PostPage> = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..want {
                let page = p.list_posts(cursor.as_deref()).await?;
                let next = posts_cursor(cursor.as_deref(), &page);
                let done = next.is_none();
                got.push(page);
                cursor = next;
                if done {
                    break;
                }
            }
            let mut joined = join_posts(got);
            joined.next_cursor = cursor;
            Ok(joined)
        }
    });
    let mut shown_posts = use_signal(|| None::<PostPage>);
    use_effect(move || {
        let got = posts.read();
        if let Some(Ok(page)) = &*got {
            shown_posts.set(Some(page.clone()));
        }
    });
    let second = port.clone();
    let notices = use_resource(move || {
        let p = second.clone();
        async move { p.list_notices().await }
    });
    let mut query = use_signal(|| String::new());
    let mut scope = use_signal(|| Scope::All);
    let mut opened = use_signal(|| None::<Launch>);
    let third = port.clone();
    let post_record = use_resource(move || {
        let p = third.clone();
        async move {
            match opened.read().clone() {
                Some(Launch::Post(id)) => p.get_post(&id).await,
                _ => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let notice_record = use_resource(move || {
        let p = fourth.clone();
        async move {
            match opened.read().clone() {
                Some(Launch::Notice(id)) => p.get_notice(&id).await,
                _ => Ok(None),
            }
        }
    });
    let got_posts = posts.read();
    let shown_posts_now = shown_posts.read().clone();
    let (post_value, post_caption) = match &shown_posts_now {
        Some(page) => tile(View::Ready(page), |page: &PostPage| {
            (page.items.len(), page.next_cursor.is_some())
        }),
        None => tile(view((*got_posts).as_ref()), |page: &PostPage| {
            (page.items.len(), page.next_cursor.is_some())
        }),
    };
    let posts_busy = (*got_posts).is_none();
    let posts_more = shown_posts_now
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let got_notices = notices.read();
    let (notice_value, notice_caption) =
        tile(view((*got_notices).as_ref()), |page: &NoticePage| {
            (page.items.len(), false)
        });
    let post_page = shown_posts_now.as_ref().or(match (*got_posts).as_ref() {
        Some(Ok(page)) => Some(page),
        _ => None,
    });
    let post_error = match (*got_posts).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let notice_page = match (*got_notices).as_ref() {
        Some(Ok(page)) => Some(page),
        _ => None,
    };
    let notice_error = match (*got_notices).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let waiting = (shown_posts_now.is_none() && (*got_posts).is_none()) || (*got_notices).is_none();
    let query_text = query.read().clone();
    let scope_now = *scope.read();
    let hits = discover(post_page, notice_page, &query_text, scope_now);
    let opened_now = opened.read().clone();
    let got_post_record = post_record.read();
    let got_notice_record = notice_record.read();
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
        Some(Launch::Post(_)) => match view((*got_post_record).as_ref()) {
            View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry_post_record),
            View::Ready(Some(post)) => post_detail(post),
            View::Ready(None) => not_found("Post not found"),
        },
        Some(Launch::Notice(_)) => match view((*got_notice_record).as_ref()) {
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
    let status_text = if waiting {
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
            if opened_now.is_some() {
                section { class: "app-card", aria_label: "Opened record",
                    h2 { class: "app-h2", "{detail_title}" }
                    {detail}
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| opened.set(None),
                        "Close"
                    }
                }
            }
            {MenuForm(port.clone(), holding_slug.clone())}
        }
    }
}

#[allow(non_snake_case)]
pub fn PostList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let mut want_posts = use_signal(|| 1usize);
    let list: Resource<Result<PostPage, AppsError>> = use_resource(move || {
        let p = first.clone();
        async move {
            let want = *want_posts.read();
            let mut got: Vec<PostPage> = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..want {
                let page = p.list_posts(cursor.as_deref()).await?;
                let next = posts_cursor(cursor.as_deref(), &page);
                let done = next.is_none();
                got.push(page);
                cursor = next;
                if done {
                    break;
                }
            }
            let mut joined = join_posts(got);
            joined.next_cursor = cursor;
            Ok(joined)
        }
    });
    let mut shown_posts = use_signal(|| None::<PostPage>);
    use_effect(move || {
        let got = list.read();
        if let Some(Ok(page)) = &*got {
            shown_posts.set(Some(page.clone()));
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(|| String::new());
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_post(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let shown_now = shown_posts.read().clone();
    let (rows, list_error) = match &shown_now {
        Some(page) => (
            post_rows(page),
            match (*got).as_ref() {
                Some(Err(error)) => Some(error.clone()),
                _ => None,
            },
        ),
        None => match view((*got).as_ref()) {
            View::Ready(page) => (post_rows(page), None),
            View::Fail(error) => (Vec::new(), Some(error.clone())),
            View::Wait => (Vec::new(), None),
        },
    };
    let waiting = shown_now.is_none() && (*got).is_none();
    let busy = (*got).is_none();
    let loaded_posts = shown_now.as_ref().map(|page| page.items.len()).unwrap_or(0);
    let posts_more = shown_now
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let want = picked.read().clone();
    let query_text = query.read().clone();
    let hits = filter_rows(rows.clone(), &query_text);
    let status_text = if waiting {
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
    let got_record = record.read();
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
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(post)) => post_detail(post),
                        View::Ready(None) => not_found("Post not found"),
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_post(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Post", &holding_slug)}
            section { class: "app-card", aria_label: "Post record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(post)) => post_detail(post),
                    View::Ready(None) => not_found("Post not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn NoticeList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_notices().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(|| String::new());
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_notice(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (notice_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let ready = matches!((*got).as_ref(), Some(Ok(_)));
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
    let got_record = record.read();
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
                    match view((*got_record).as_ref()) {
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_notice(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Notice", &holding_slug)}
            section { class: "app-card", aria_label: "Notice record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(notice)) => notice_detail(notice),
                    View::Ready(None) => not_found("Notice not found"),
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
}

pub fn menu_entry(menu: &PublishedMenu) -> MenuEntry {
    MenuEntry {
        id: menu.id.clone(),
        title: menu.title.clone(),
        version: menu.version,
        collection: menu.collection.clone(),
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

fn menu_field_row(
    field: MenuFieldDef,
    texts_now: BTreeMap<String, String>,
    flags_now: BTreeMap<String, bool>,
    mut texts: Signal<BTreeMap<String, String>>,
    mut flags: Signal<BTreeMap<String, bool>>,
    mut held_key: Signal<String>,
) -> Element {
    let name = field.name.clone();
    let input_id = format!("menu-field-{name}");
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
                        onchange: move |evt| {
                            let mut next = flags.read().clone();
                            next.insert(name.clone(), evt.value() == "true");
                            flags.set(next);
                            held_key.set(String::new());
                        },
                    }
                    "{field.label}"
                    if field.required { " *" }
                }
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
                    value: "{text_value}",
                    oninput: move |evt| {
                        let mut next = texts.read().clone();
                        next.insert(name.clone(), evt.value());
                        texts.set(next);
                        held_key.set(String::new());
                    },
                }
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
                    placeholder: "{kind_hint(field.kind)}",
                    value: "{text_value}",
                    oninput: move |evt| {
                        let mut next = texts.read().clone();
                        next.insert(name.clone(), evt.value());
                        texts.set(next);
                        held_key.set(String::new());
                    },
                }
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
                value: "{text_value}",
                oninput: move |evt| {
                    let mut next = texts.read().clone();
                    next.insert(name.clone(), evt.value());
                    texts.set(next);
                    held_key.set(String::new());
                },
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct MenuIntent {
    menu_id: String,
    version: i64,
    values: BTreeMap<String, Value>,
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
    let mut validation = use_signal(|| None::<Vec<String>>);
    let mut seen = use_signal(Vec::<MenuEntry>::new);
    let mut menu_query = use_signal(String::new);
    let first = port.clone();
    let schema = use_resource(move || {
        let p = first.clone();
        async move {
            match wanted.read().clone() {
                Some(id) => p.get_published_menu(&id).await,
                None => Ok(None),
            }
        }
    });
    let second = port.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        async move {
            match intent.read().clone() {
                Some(want) => {
                    let held = held_key.read().clone();
                    p.submit_menu(&want.menu_id, want.version, &want.values, &held)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let got = schema.read();
        if let Some(Ok(Some(menu))) = (*got).as_ref() {
            let current = seen.read().clone();
            let next_seen = seen_menus(current.clone(), menu_entry(menu));
            if next_seen != current {
                seen.set(next_seen);
            }
            let stamp = (menu.id.clone(), menu.version);
            if seeded.read().as_ref() != Some(&stamp) {
                seeded.set(Some(stamp));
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
            }
        }
    });
    let got_schema = schema.read();
    let (menu_now, schema_error) = match wanted.read().clone() {
        None => (None, None),
        Some(_) => match (*got_schema).as_ref() {
            Some(Ok(found)) => (found.clone(), None),
            Some(Err(error)) => (None, Some(error.clone())),
            None => (None, None),
        },
    };
    let schema_waiting = wanted.read().is_some() && (*got_schema).is_none();
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let texts_now = texts.read().clone();
    let flags_now = flags.read().clone();
    let validation_now = validation.read().clone();
    let ref_now = menu_ref.read().clone();
    let seen_now = seen.read().clone();
    let menu_query_now = menu_query.read().clone();
    let wanted_now = wanted.read().clone();
    let hits_now = menu_hits(&seen_now, &menu_query_now);
    let catalog_now: Vec<(MenuEntry, String, String)> = hits_now
        .iter()
        .map(|entry| (entry.clone(), entry.id.clone(), entry.id.clone()))
        .collect();
    let menu_no_match = !seen_now.is_empty()
        && !menu_query_now.trim().is_empty()
        && hits_now.is_empty();
    let open_menu = Callback::new(move |id: String| {
        validation.set(None);
        intent.set(None);
        held_key.set(String::new());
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
                validation.set(Some(vec!["Enter a published form reference.".to_owned()]));
                return;
            }
            open_menu.call(id);
        })
    };
    let open_entry = {
        let open_menu = open_menu.clone();
        Callback::new(move |id: String| {
            menu_ref.set(id.clone());
            open_menu.call(id);
        })
    };
    let forget_menu = Callback::new(move |id: String| {
        let next_seen: Vec<MenuEntry> = seen
            .read()
            .iter()
            .filter(|entry| entry.id != id)
            .cloned()
            .collect();
        seen.set(next_seen);
    });
    let reload_schema = Callback::new(move |_: ()| {
        validation.set(None);
        intent.set(None);
        held_key.set(String::new());
        seeded.set(None);
        let mut next = schema;
        next.restart();
    });
    let retry_submit = {
        let menu_for_retry = menu_now.clone();
        Callback::new(move |_: ()| {
            if menu_for_retry
                .as_ref()
                .is_some_and(|menu| menu.submit_blocked())
            {
                validation.set(Some(vec![FIELD_BLOCKED.to_owned()]));
                return;
            }
            validation.set(None);
            let mut next = submit;
            next.restart();
        })
    };
    let do_submit = {
        let menu_for_submit = menu_now.clone();
        Callback::new(move |_: ()| {
            let Some(menu) = menu_for_submit.clone() else {
                return;
            };
            if menu.submit_blocked() {
                validation.set(Some(vec![FIELD_BLOCKED.to_owned()]));
                return;
            }
            match build_values(&menu, &texts.read(), &flags.read()) {
                Ok(values) => {
                    if held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(Some(vec![
                                    "A secure submission key could not be created. Try again."
                                        .to_owned(),
                                ]));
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
    let is_conflict = matches!(&submit_error, Some(AppsError::Conflict(_)));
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
                        disabled: schema_waiting || ref_now.trim().is_empty(),
                        onclick: move |_| load_menu.call(()),
                        if schema_waiting { "Loading…" }
                        if !schema_waiting { "Load published form" }
                    }
                }
                p { class: "app-muted", "Only the currently published version of a form can be loaded and submitted." }
            }
            if seen_now.is_empty() {
                p { class: "app-muted", "There is no published-form list to browse. Open a form by reference and it will stay here for this session." }
            }
            if !seen_now.is_empty() {
                div { class: "app-search",
                    label { r#for: "app-menu-query", "Forms you opened" }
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
                p { class: "app-muted", role: "status", "{showing_line(hits_now.len(), Some(seen_now.len()), \"form\", \"forms\")}" }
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
                div { class: "app-rows",
                    for (entry, open_id, forget_id) in catalog_now {
                        div { class: "app-menu-item", key: "{entry.id}",
                            button {
                                class: if wanted_now.as_ref() == Some(&entry.id) { "app-row app-row-active" } else { "app-row" },
                                aria_pressed: if wanted_now.as_ref() == Some(&entry.id) { "true" } else { "false" },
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
                                onclick: move |_| forget_menu.call(forget_id.clone()),
                                "Remove"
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
                for field in menu.visible_fields().into_iter().cloned() {
                    {menu_field_row(field, texts_now.clone(), flags_now.clone(), texts, flags, held_key)}
                }
                if menu.submit_blocked() {
                    p { class: "app-muted", role: "alert", "{FIELD_BLOCKED}" }
                }
                if let Some(errors) = &validation_now {
                    div { class: "app-form-errors", role: "alert",
                        for error in errors.clone() {
                            p { key: "{error}", class: "app-error", "{error}" }
                        }
                    }
                }
                if let Some(error) = &submit_error {
                    {fail_block(error, retry_submit)}
                    if is_conflict {
                        p { class: "app-muted", "This form changed since it was loaded. Reload the published form, check your entries against the new version, and submit again. Your entries above are kept until you reload." }
                        button {
                            class: "app-btn app-btn-ghost",
                            onclick: move |_| reload_schema.call(()),
                            "Reload published form"
                        }
                    }
                }
                if let Some(done) = &receipt {
                    p { class: "app-muted", role: "status",
                        "Submitted against {done.collection} at version {done.version}."
                    }
                }
                button {
                    class: "app-btn",
                    disabled: submitting || menu.submit_blocked(),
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
        let first = seen_menus(Vec::new(), menu_entry(&form));
        assert_eq!(first.len(), 1);
        assert_eq!(menu_row(&first[0]).sub, "version 2 · ext_shift_records");
        assert_eq!(menu_row(&first[0]).meta, "shift-record");
        let mut newer = form.clone();
        newer.version = 3;
        let second = seen_menus(first, menu_entry(&newer));
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].version, 3);
        let mut other = form.clone();
        other.id = "leave-record".to_owned();
        other.title = "Leave record".to_owned();
        let third = seen_menus(second, menu_entry(&other));
        assert_eq!(third.len(), 2);
        assert_eq!(third[0].id, "leave-record");
        assert_eq!(menu_hits(&third, "SHIFT").len(), 1);
        assert_eq!(menu_hits(&third, "leave-record").len(), 1);
        assert_eq!(menu_hits(&third, "").len(), 2);
        assert!(menu_hits(&third, "missing").is_empty());
    }
}
