use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    ManufacturingError, ManufacturingPort, Scenario, ScenarioPage, Spec, SpecPage,
};

const CSS: &str = include_str!("manufacturing.css");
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
    Fail(&'a ManufacturingError),
    Ready(&'a T),
}

pub fn view<'a, T>(
    value: Option<&'a Result<T, ManufacturingError>>,
) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn qty(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let abs = milli.unsigned_abs();
    let whole = grouped(abs / 1000);
    format!("{sign}{whole}.{:03}", abs % 1000)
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

pub fn error_line(error: &ManufacturingError) -> String {
    match error {
        ManufacturingError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ManufacturingError::NotFound => "That record was not found.".to_owned(),
        ManufacturingError::Unavailable(message) => message.clone(),
        ManufacturingError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &ManufacturingError) -> bool {
    matches!(
        error,
        ManufacturingError::Unauthorized | ManufacturingError::Unavailable(_)
    )
}

pub fn spec_row(spec: &Spec) -> Row {
    Row {
        id: spec.id.clone(),
        title: if spec.name.trim().is_empty() {
            spec.id.clone()
        } else {
            spec.name.clone()
        },
        sub: join_bits(&[&spec.mode, &spec.state]),
        amount: qty(spec.batch_quantity_milli),
    }
}

pub fn scenario_row(scenario: &Scenario) -> Row {
    Row {
        id: scenario.id.clone(),
        title: scenario.id.clone(),
        sub: join_bits(&[&scenario.state, &scenario.due_date]),
        amount: qty(scenario.demand_quantity_milli),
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

pub fn spec_rows(page: &SpecPage) -> Vec<Row> {
    page.items.iter().map(spec_row).collect()
}

pub fn scenario_rows(page: &ScenarioPage) -> Vec<Row> {
    page.items.iter().map(scenario_row).collect()
}

pub fn find_spec<'a>(page: &'a SpecPage, id: &str) -> Option<&'a Spec> {
    page.items.iter().find(|spec| spec.id == id)
}

pub fn find_scenario<'a>(page: &'a ScenarioPage, id: &str) -> Option<&'a Scenario> {
    page.items.iter().find(|scenario| scenario.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_spec(page: &SpecPage, id: &str) -> Pick {
    match find_spec(page, id) {
        Some(spec) => Pick::Show(spec.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_scenario(page: &ScenarioPage, id: &str) -> Pick {
    match find_scenario(page, id) {
        Some(scenario) => Pick::Show(scenario.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "Loaded".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "mfg-head",
            p { class: "mfg-eyebrow", "Manufacturing · {slug}" }
            h1 { class: "mfg-title", "{title}" }
        }
    }
}

fn fail_block(error: &ManufacturingError, retry: Callback<()>) -> Element {
    if *error == ManufacturingError::Unauthorized {
        rsx! {
            div { class: "mfg-signin", role: "alert",
                p { class: "mfg-signin-title", "Sign-in required" }
                p { class: "mfg-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "mfg-btn mfg-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "mfg-load-error",
                p { class: "mfg-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "mfg-btn mfg-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn spec_detail(spec: &Spec) -> Element {
    let yield_text = format!("{} bps", spec.expected_yield_bps);
    rsx! {
        dl { class: "mfg-fields",
            div { class: "mfg-field", dt { "Name" } dd { "{spec.name}" } }
            div { class: "mfg-field", dt { "Mode" } dd { "{spec.mode}" } }
            div { class: "mfg-field", dt { "Output product" } dd { "{spec.output_product_id}" } }
            div { class: "mfg-field", dt { "Batch quantity" } dd { "{qty(spec.batch_quantity_milli)}" } }
            div { class: "mfg-field", dt { "Expected yield" } dd { "{yield_text}" } }
            div { class: "mfg-field", dt { "State" } dd { "{spec.state}" } }
            div { class: "mfg-field", dt { "Version" } dd { "{spec.version}" } }
            div { class: "mfg-field", dt { "Lines" } dd { "{spec.line_count}" } }
            div { class: "mfg-field", dt { "Operations" } dd { "{spec.operation_count}" } }
        }
    }
}

fn scenario_detail(scenario: &Scenario) -> Element {
    let spec_text = format!("{} · v{}", scenario.specification_id, scenario.specification_version);
    rsx! {
        dl { class: "mfg-fields",
            div { class: "mfg-field", dt { "Specification" } dd { "{spec_text}" } }
            div { class: "mfg-field", dt { "Demand quantity" } dd { "{qty(scenario.demand_quantity_milli)}" } }
            div { class: "mfg-field", dt { "Due date" } dd { "{scenario.due_date}" } }
            div { class: "mfg-field", dt { "Capacity minutes" } dd { "{scenario.capacity_minutes}" } }
            div { class: "mfg-field", dt { "State" } dd { "{scenario.state}" } }
            div { class: "mfg-field", dt { "Version" } dd { "{scenario.version}" } }
            div { class: "mfg-field", dt { "Shortages" } dd { "{scenario.shortage_count}" } }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "mfg-empty",
            p { class: "mfg-empty-title", "{title}" }
            p { class: "mfg-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn ManufacturingHome(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let specs = use_resource(move || {
        let p = first.clone();
        async move { p.list_specs().await }
    });
    let second = port.clone();
    let scenarios = use_resource(move || {
        let p = second.clone();
        async move { p.list_scenarios().await }
    });
    let got_specs = specs.read();
    let (spec_value, spec_caption) = tile(view((*got_specs).as_ref()), |page: &SpecPage| {
        page.items.len()
    });
    let got_scenarios = scenarios.read();
    let (scenario_value, scenario_caption) =
        tile(view((*got_scenarios).as_ref()), |page: &ScenarioPage| {
            page.items.len()
        });
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Manufacturing home", &holding_slug)}
            section { class: "mfg-tiles", aria_label: "Manufacturing summary",
                div { class: "mfg-tile",
                    span { class: "mfg-tile-label", "Specifications" }
                    span { class: "mfg-tile-value", "{spec_value}" }
                    span { class: "mfg-tile-caption", "{spec_caption}" }
                }
                div { class: "mfg-tile",
                    span { class: "mfg-tile-label", "Planning scenarios" }
                    span { class: "mfg-tile-value", "{scenario_value}" }
                    span { class: "mfg-tile-caption", "{scenario_caption}" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SpecList(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_specs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_spec(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (spec_rows(page), None),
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
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Specifications", &holding_slug)}
            section { class: "mfg-card", aria_label: "Specifications",
                h2 { class: "mfg-h2", "Specifications" }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "mfg-empty",
                        p { class: "mfg-empty-title", "No specifications yet" }
                        p { class: "mfg-muted", "New specifications will appear here as soon as they arrive." }
                    }
                }
                div { class: "mfg-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "mfg-row mfg-row-active" } else { "mfg-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "mfg-row-title", "{row.title}" }
                                span { class: "mfg-row-sub", "{row.sub}" }
                            }
                            span { class: "mfg-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "mfg-card", aria_label: "Specification record",
                    h2 { class: "mfg-h2", "Specification {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(spec)) => spec_detail(spec),
                        View::Ready(None) => not_found("Specification not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SpecRecord(
    port: Arc<dyn ManufacturingPort>,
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
                p.get_spec(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Specification", &holding_slug)}
            section { class: "mfg-card", aria_label: "Specification record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "mfg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(spec)) => spec_detail(spec),
                    View::Ready(None) => not_found("Specification not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ScenarioList(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_scenarios().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_scenario(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (scenario_rows(page), None),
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
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Planning scenarios", &holding_slug)}
            section { class: "mfg-card", aria_label: "Planning scenarios",
                h2 { class: "mfg-h2", "Planning scenarios" }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "mfg-empty",
                        p { class: "mfg-empty-title", "No planning scenarios yet" }
                        p { class: "mfg-muted", "New planning scenarios will appear here as soon as they arrive." }
                    }
                }
                div { class: "mfg-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "mfg-row mfg-row-active" } else { "mfg-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "mfg-row-title", "{row.title}" }
                                span { class: "mfg-row-sub", "{row.sub}" }
                            }
                            span { class: "mfg-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "mfg-card", aria_label: "Planning scenario record",
                    h2 { class: "mfg-h2", "Planning scenario {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(scenario)) => scenario_detail(scenario),
                        View::Ready(None) => not_found("Planning scenario not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ScenarioRecord(
    port: Arc<dyn ManufacturingPort>,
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
                p.get_scenario(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Planning scenario", &holding_slug)}
            section { class: "mfg-card", aria_label: "Planning scenario record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "mfg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(scenario)) => scenario_detail(scenario),
                    View::Ready(None) => not_found("Planning scenario not found"),
                }
            }
        }
    }
}
