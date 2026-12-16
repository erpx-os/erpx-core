use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Asset, AssetPage, AssetsError, AssetsPort, Work, WorkPage,
};

const CSS: &str = include_str!("assets.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a AssetsError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, AssetsError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn money(minor: i64, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &AssetsError) -> String {
    match error {
        AssetsError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        AssetsError::NotFound => "That record was not found.".to_owned(),
        AssetsError::Unavailable(message) => message.clone(),
        AssetsError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &AssetsError) -> bool {
    matches!(
        error,
        AssetsError::Unauthorized | AssetsError::Unavailable(_)
    )
}

pub fn asset_row(asset: &Asset) -> Row {
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.code, &asset.name]),
        sub: join_bits(&[&asset.category, &asset.state]),
        amount: money(asset.cost_minor, &asset.currency),
    }
}

pub fn work_row(work: &Work) -> Row {
    Row {
        id: work.id.clone(),
        title: work.title.clone(),
        sub: join_bits(&[&work.asset_code, &work.asset_name, &work.priority, &work.state]),
        amount: String::new(),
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

pub fn asset_rows(page: &AssetPage) -> Vec<Row> {
    page.items.iter().map(asset_row).collect()
}

pub fn work_rows(page: &WorkPage) -> Vec<Row> {
    page.items.iter().map(work_row).collect()
}

pub fn find_asset<'a>(page: &'a AssetPage, id: &str) -> Option<&'a Asset> {
    page.items.iter().find(|asset| asset.id == id)
}

pub fn find_work<'a>(page: &'a WorkPage, id: &str) -> Option<&'a Work> {
    page.items.iter().find(|work| work.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_asset(page: &AssetPage, id: &str) -> Pick {
    match find_asset(page, id) {
        Some(asset) => Pick::Show(asset.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_work(page: &WorkPage, id: &str) -> Pick {
    match find_work(page, id) {
        Some(work) => Pick::Show(work.id.clone()),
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
        div { class: "ast-head",
            p { class: "ast-eyebrow", "Assets · {slug}" }
            h1 { class: "ast-title", "{title}" }
        }
    }
}

fn fail_block(error: &AssetsError, retry: Callback<()>) -> Element {
    if *error == AssetsError::Unauthorized {
        rsx! {
            div { class: "ast-signin", role: "alert",
                p { class: "ast-signin-title", "Sign-in required" }
                p { class: "ast-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "ast-btn ast-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "ast-load-error",
                p { class: "ast-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn asset_detail(asset: &Asset) -> Element {
    rsx! {
        dl { class: "ast-fields",
            div { class: "ast-field", dt { "Code" } dd { "{asset.code}" } }
            div { class: "ast-field", dt { "Name" } dd { "{asset.name}" } }
            div { class: "ast-field", dt { "Category" } dd { "{asset.category}" } }
            div { class: "ast-field", dt { "Condition" } dd { "{asset.condition}" } }
            div { class: "ast-field", dt { "State" } dd { "{asset.state}" } }
            div { class: "ast-field", dt { "Placement" } dd { "{asset.placement}" } }
            div { class: "ast-field", dt { "Custodian" } dd { "{asset.custodian}" } }
            div { class: "ast-field", dt { "Cost" } dd { "{money(asset.cost_minor, &asset.currency)}" } }
        }
    }
}

fn work_detail(work: &Work) -> Element {
    let asset_label = join_bits(&[&work.asset_code, &work.asset_name]);
    rsx! {
        dl { class: "ast-fields",
            div { class: "ast-field", dt { "Title" } dd { "{work.title}" } }
            div { class: "ast-field", dt { "Asset" } dd { "{asset_label}" } }
            div { class: "ast-field", dt { "Priority" } dd { "{work.priority}" } }
            div { class: "ast-field", dt { "State" } dd { "{work.state}" } }
            div { class: "ast-field", dt { "Owner" } dd { "{work.owner}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetsHome(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let assets = use_resource(move || {
        let p = first.clone();
        async move { p.list_assets().await }
    });
    let second = port.clone();
    let work = use_resource(move || {
        let p = second.clone();
        async move { p.list_work().await }
    });
    let got_assets = assets.read();
    let (ast_value, ast_caption) = tile(view((*got_assets).as_ref()), |page: &AssetPage| {
        (page.items.len(), false)
    });
    let got_work = work.read();
    let (wrk_value, wrk_caption) = tile(view((*got_work).as_ref()), |page: &WorkPage| {
        (page.items.len(), false)
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Assets home", &holding_slug)}
            section { class: "ast-tiles", aria_label: "Assets summary",
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Register" }
                    span { class: "ast-tile-value", "{ast_value}" }
                    span { class: "ast-tile-caption", "{ast_caption}" }
                }
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Maintenance work" }
                    span { class: "ast-tile-value", "{wrk_value}" }
                    span { class: "ast-tile-caption", "{wrk_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "ast-empty",
            p { class: "ast-empty-title", "{title}" }
            p { class: "ast-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_assets().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_asset(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (asset_rows(page), None),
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
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Register", &holding_slug)}
            section { class: "ast-card", aria_label: "Register",
                h2 { class: "ast-h2", "Register" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No assets yet" }
                        p { class: "ast-muted", "Registered assets will appear here as soon as they arrive." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "ast-card", aria_label: "Asset record",
                    h2 { class: "ast-h2", "Asset {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(asset)) => asset_detail(asset),
                        View::Ready(None) => not_found("Asset not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetRecord(
    port: Arc<dyn AssetsPort>,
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
                p.get_asset(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Asset", &holding_slug)}
            section { class: "ast-card", aria_label: "Asset record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(asset)) => asset_detail(asset),
                    View::Ready(None) => not_found("Asset not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WorkList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_work().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_work(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (work_rows(page), None),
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
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Maintenance", &holding_slug)}
            section { class: "ast-card", aria_label: "Maintenance",
                h2 { class: "ast-h2", "Maintenance" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No work yet" }
                        p { class: "ast-muted", "Opened work orders will appear here as soon as they arrive." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "ast-card", aria_label: "Work record",
                    h2 { class: "ast-h2", "Work {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(work)) => work_detail(work),
                        View::Ready(None) => not_found("Work not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WorkRecord(
    port: Arc<dyn AssetsPort>,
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
                p.get_work(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Work", &holding_slug)}
            section { class: "ast-card", aria_label: "Work record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(work)) => work_detail(work),
                    View::Ready(None) => not_found("Work not found"),
                }
            }
        }
    }
}
