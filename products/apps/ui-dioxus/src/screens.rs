use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AppsError, AppsPort, Notice, NoticePage, Post, PostPage,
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
    }
}

pub fn retryable(error: &AppsError) -> bool {
    matches!(
        error,
        AppsError::Unauthorized | AppsError::Unavailable(_)
    )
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

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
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
    let posts = use_resource(move || {
        let p = first.clone();
        async move { p.list_posts(None).await }
    });
    let second = port.clone();
    let notices = use_resource(move || {
        let p = second.clone();
        async move { p.list_notices().await }
    });
    let got_posts = posts.read();
    let (post_value, post_caption) = tile(view((*got_posts).as_ref()), |page: &PostPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_notices = notices.read();
    let (notice_value, notice_caption) =
        tile(view((*got_notices).as_ref()), |page: &NoticePage| {
            (page.items.len(), false)
        });
    rsx! {
        div { class: "app-root",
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
        }
    }
}

#[allow(non_snake_case)]
pub fn PostList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_posts(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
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
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (post_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Posts", &holding_slug)}
            section { class: "app-card", aria_label: "Posts",
                h2 { class: "app-h2", "Posts" }
                if waiting {
                    p { class: "app-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No posts yet" }
                        p { class: "app-muted", "New posts will appear here as soon as they arrive." }
                    }
                }
                div { class: "app-rows",
                    for row in rows.clone() {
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
                section { class: "app-card", aria_label: "Post record",
                    h2 { class: "app-h2", "Post {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "app-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(post)) => post_detail(post),
                        View::Ready(None) => not_found("Post not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostRecord(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_post(&want).await
            }
        }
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
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Notices", &holding_slug)}
            section { class: "app-card", aria_label: "Notices",
                h2 { class: "app-h2", "Notices" }
                if waiting {
                    p { class: "app-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No notices yet" }
                        p { class: "app-muted", "New notices will appear here as soon as they arrive." }
                    }
                }
                div { class: "app-rows",
                    for row in rows.clone() {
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
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn NoticeRecord(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_notice(&want).await
            }
        }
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
