use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::Value;

use crate::plan::{shift_plan_date, valid_plan_date};
use crate::port::{
    AppsPort, ExecutiveData, ExecutiveDowntimeItem, ExecutiveDowntimeQuery, ExecutiveFilters,
    ExecutiveLibrary, ExecutiveReport, ExecutiveSummary, ExecutiveWidget,
};
use crate::screens::{Row, View, fail_block, list_cleared, menu_stamp, showing_line, view};

const CSS: &str = include_str!("apps.css");

pub fn executive_row(summary: &ExecutiveSummary) -> Row {
    Row {
        id: summary.id.clone(),
        title: summary.title.clone(),
        sub: if summary.description.is_empty() {
            summary.theme.clone()
        } else {
            summary.description.clone()
        },
        meta: format!("{} widgets", summary.widgets),
    }
}

pub fn executive_rows(library: &ExecutiveLibrary) -> Vec<Row> {
    library.reports.iter().map(executive_row).collect()
}

pub fn executive_widget_sub(widget: &ExecutiveWidget) -> String {
    match &widget.breakdown {
        Some(breakdown) if !breakdown.is_empty() => format!("{} · {}", widget.metric, breakdown),
        _ => widget.metric.clone(),
    }
}

pub fn executive_widget_row(widget: &ExecutiveWidget) -> Row {
    Row {
        id: widget.id.clone(),
        title: widget.title.clone(),
        sub: executive_widget_sub(widget),
        meta: widget.kind.clone(),
    }
}

pub fn executive_draft(from: &str, to: &str, currency: &str) -> Result<ExecutiveFilters, String> {
    let from = from.trim();
    let to = to.trim();
    let currency = currency.trim();
    if !valid_plan_date(from) || !valid_plan_date(to) {
        return Err("Choose valid start and end dates.".to_owned());
    }
    if from > to {
        return Err("Start date must be on or before the end date.".to_owned());
    }
    let last = shift_plan_date(from, 366)
        .ok_or_else(|| "Choose valid start and end dates.".to_owned())?;
    if to > last.as_str() {
        return Err("Choose a date range of up to one year.".to_owned());
    }
    let currency_ok = currency.len() == 3
        && currency.bytes().all(|byte| byte.is_ascii_uppercase());
    if !currency_ok {
        return Err("Use a three-letter currency code such as THB.".to_owned());
    }
    Ok(ExecutiveFilters {
        from: from.to_owned(),
        to: to.to_owned(),
        currency: currency.to_owned(),
    })
}

pub fn executive_value_text(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

pub fn downtime_row(item: &ExecutiveDowntimeItem) -> Row {
    Row {
        id: item.id.clone(),
        title: item.title.clone(),
        sub: format!("{} \u{00b7} {} \u{00b7} {}", item.asset_code, item.asset_name, item.status),
        meta: item.status.clone(),
    }
}

fn downtime_record_ok(record_id: &str) -> bool {
    let record_id = record_id.trim();
    !record_id.is_empty()
        && record_id.chars().count() <= 320
        && !record_id
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn downtime_query_ok(text: &str) -> bool {
    text.trim().chars().count() <= 100 && !text.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DowntimeWant {
    filters: ExecutiveFilters,
    query: String,
}

type DowntimeOpenWant = (DowntimeWant, String);

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "app-head",
            p { class: "app-eyebrow", "Apps · {slug}" }
            h1 { class: "app-title", "{title}" }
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
pub fn ExecutiveList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut shown = use_signal(|| None::<(String, ExecutiveLibrary)>);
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
        let got = p.list_executive_reports().await;
        (stamp, got)
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        if shown.read().is_some() {
            shown.set(None);
        }
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let got = list.read().clone();
        match got {
            Some((stamp, Ok(library))) => {
                shown.set(Some((stamp, library)));
            }
            Some((_, Err(error))) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
            }
            _ => {}
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let current = key_stamp.read().clone();
    let shown_now = shown.read().clone();
    let got_list = list.read().clone();
    let fresh = match &shown_now {
        Some((stamp, library)) if *stamp == current => Some(library.clone()),
        _ => match &got_list {
            Some((stamp, Ok(library))) if *stamp == current => Some(library.clone()),
            _ => None,
        },
    };
    let fail = match &got_list {
        Some((stamp, Err(error))) if *stamp == current => Some(error.clone()),
        _ => None,
    };
    let denied = list_cleared(fail.as_ref());
    let reports_line = fresh
        .as_ref()
        .map(|library| {
            showing_line(
                library.reports.len(),
                Some(library.reports.len()),
                "report",
                "reports",
            )
        })
        .unwrap_or_default();
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Executive reports", &holding_slug)}
            section { class: "app-card", aria_label: "Executive reports",
                h2 { class: "app-h2", "Executive reports" }
                if let Some(library) = &fresh {
                    if !denied {
                        p { class: "app-muted", "{reports_line}" }
                        if library.can_create {
                            p { class: "app-muted", "You can create executive reports." }
                        }
                        if !library.eligible {
                            p { class: "app-muted", "Your current role cannot create executive reports." }
                        }
                        if library.reports.is_empty() {
                            p { class: "app-muted", "No reports yet." }
                        }
                        div { class: "app-rows",
                            for row in executive_rows(library) {
                                div { class: "app-row", key: "{row.id}",
                                    span {
                                        span { class: "app-row-title", "{row.title}" }
                                        span { class: "app-row-sub", "{row.sub}" }
                                    }
                                    span { class: "app-row-amount", "{row.meta}" }
                                }
                            }
                        }
                        if !library.access_setup.is_empty() {
                            p { class: "app-muted", "Access setup" }
                            div { class: "app-rows",
                                for item in library.access_setup.iter() {
                                    div { class: "app-row", key: "{item.id}",
                                        span {
                                            span { class: "app-row-title", "{item.name}" }
                                            span { class: "app-row-sub", "Level {item.level}" }
                                        }
                                        span { class: "app-row-amount", if item.ready { "Ready" } else { "Not ready" } }
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(error) = &fail {
                    {fail_block(error, retry)}
                } else if fresh.is_none() {
                    p { class: "app-muted", role: "status", "Loading\u{2026}" }
                }
            }
        }
    }
}

fn executive_detail(report: &ExecutiveReport) -> Element {
    let definition = &report.definition;
    rsx! {
        dl { class: "app-fields",
            div { class: "app-field", dt { "Title" } dd { "{definition.title}" } }
            div { class: "app-field", dt { "Description" } dd { "{definition.description}" } }
            div { class: "app-field", dt { "Theme" } dd { "{definition.theme}" } }
            div { class: "app-field", dt { "Accent" } dd { "{definition.accent}" } }
            div { class: "app-field", dt { "Density" } dd { "{definition.density}" } }
            div { class: "app-field", dt { "Navigation" } dd { "{definition.navigation}" } }
            div { class: "app-field", dt { "Version" } dd { "{report.version}" } }
            div { class: "app-field", dt { "Owner" } dd { if report.owner { "Yes" } else { "No" } } }
            div { class: "app-field", dt { "Can edit" } dd { if report.can_edit { "Yes" } else { "No" } } }
            div { class: "app-field", dt { "Can share" } dd { if report.can_share { "Yes" } else { "No" } } }
            div { class: "app-field", dt { "From" } dd { "{report.filters.from}" } }
            div { class: "app-field", dt { "To" } dd { "{report.filters.to}" } }
            div { class: "app-field", dt { "Currency" } dd { "{report.filters.currency}" } }
            if report.locked_filters {
                div { class: "app-field", dt { "Filters" } dd { "Locked by share" } }
            }
        }
        if !definition.widgets.is_empty() {
            p { class: "app-muted", "Widgets" }
            div { class: "app-rows",
                for widget in definition.widgets.iter() {
                    div { class: "app-row", key: "{widget.id}",
                        span {
                            span { class: "app-row-title", "{widget.title}" }
                            span { class: "app-row-sub", "{executive_widget_sub(widget)}" }
                        }
                        span { class: "app-row-amount", "{widget.kind}" }
                    }
                }
            }
        }
        if !report.shares.is_empty() {
            p { class: "app-muted", "Shares" }
            div { class: "app-rows",
                for share in report.shares.iter() {
                    div { class: "app-row", key: "{share.id}",
                        span {
                            span { class: "app-row-title", "{share.name}" }
                            span { class: "app-row-sub", "{share.role} · {share.mode}" }
                        }
                        span { class: "app-row-amount", "Version {share.version}" }
                    }
                }
            }
        }
        if !report.revisions.is_empty() {
            p { class: "app-muted", "Revisions" }
            div { class: "app-rows",
                for revision in report.revisions.iter() {
                    div { class: "app-row", key: "{revision.version}",
                        span {
                            span { class: "app-row-title", "Revision {revision.version}" }
                        }
                        span { class: "app-row-amount", "{revision.created_at}" }
                    }
                }
            }
        }
    }
}

type DataKey = (String, String, Option<ExecutiveFilters>);

#[allow(non_snake_case)]
pub fn ExecutiveDataSection(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    id: String,
    stored: ExecutiveFilters,
    locked: bool,
) -> Element {
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut draft_from = use_signal(|| stored.from.clone());
    let mut draft_to = use_signal(|| stored.to.clone());
    let mut draft_currency = use_signal(|| stored.currency.clone());
    let mut applied = use_signal(|| None::<ExecutiveFilters>);
    let mut shown = use_signal(|| None::<(DataKey, ExecutiveData)>);
    let mut validation = use_signal(String::new);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let want_id = id.clone();
    let data = use_resource(move || {
        let want_id = want_id.clone();
        async move {
            let p = live_port.read().clone();
            let key: DataKey = (key_stamp.read().clone(), want_id, applied.read().clone());
            let got = p.get_executive_data(&key.1, key.2.as_ref()).await;
            (key, got)
        }
    });
    let reset_from = stored.from.clone();
    let reset_to = stored.to.clone();
    let reset_currency = stored.currency.clone();
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        if shown.read().is_some() {
            shown.set(None);
        }
        if applied.read().is_some() {
            applied.set(None);
        }
        draft_from.set(reset_from.clone());
        draft_to.set(reset_to.clone());
        draft_currency.set(reset_currency.clone());
        validation.set(String::new());
        let mut next = data;
        next.restart();
    });
    use_effect(move || {
        let got = data.read().clone();
        match got {
            Some((key, Ok(loaded))) => {
                shown.set(Some((key, loaded)));
            }
            Some((_, Err(error))) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
            }
            _ => {}
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = data;
        r.restart();
    });
    let do_apply = Callback::new(move |_: ()| {
        match executive_draft(
            &draft_from.read(),
            &draft_to.read(),
            &draft_currency.read(),
        ) {
            Ok(filters) => {
                validation.set(String::new());
                applied.set(Some(filters));
                let mut r = data;
                r.restart();
            }
            Err(message) => {
                validation.set(message);
            }
        }
    });
    let clear_from = stored.from.clone();
    let clear_to = stored.to.clone();
    let clear_currency = stored.currency.clone();
    let do_clear = Callback::new(move |_: ()| {
        validation.set(String::new());
        applied.set(None);
        draft_from.set(clear_from.clone());
        draft_to.set(clear_to.clone());
        draft_currency.set(clear_currency.clone());
        let mut r = data;
        r.restart();
    });
    let current_key: DataKey = (
        key_stamp.read().clone(),
        id.clone(),
        applied.read().clone(),
    );
    let shown_now = shown.read().clone();
    let got_data = data.read().clone();
    let fresh = match &shown_now {
        Some((key, loaded)) if *key == current_key => Some(loaded.clone()),
        _ => match &got_data {
            Some((key, Ok(loaded))) if *key == current_key => Some(loaded.clone()),
            _ => None,
        },
    };
    let fail = match &got_data {
        Some((key, Err(error))) if *key == current_key => Some(error.clone()),
        _ => None,
    };
    let from_now = draft_from.read().clone();
    let to_now = draft_to.read().clone();
    let currency_now = draft_currency.read().clone();
    let validation_now = validation.read().clone();
    let from_id = format!("app-exec-from-{id}");
    let to_id = format!("app-exec-to-{id}");
    let currency_id = format!("app-exec-currency-{id}");
    rsx! {
        div { class: "app-exec-data",
            p { class: "app-muted", "Report data" }
            if locked {
                p { class: "app-muted", "Filters are locked by the share. The server applies the widest range inside the shared window." }
            }
            div { class: "app-form-field",
                label { r#for: "{from_id}", "From" }
                input {
                    id: "{from_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "2026-01-01",
                    value: "{from_now}",
                    oninput: move |evt| {
                        draft_from.set(evt.value());
                        validation.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{to_id}", "To" }
                input {
                    id: "{to_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "2026-12-31",
                    value: "{to_now}",
                    oninput: move |evt| {
                        draft_to.set(evt.value());
                        validation.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{currency_id}", "Currency" }
                input {
                    id: "{currency_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "THB",
                    value: "{currency_now}",
                    oninput: move |evt| {
                        draft_currency.set(evt.value());
                        validation.set(String::new());
                    },
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            button {
                class: "app-btn",
                onclick: move |_| do_apply.call(()),
                "Load data"
            }
            button {
                class: "app-btn app-btn-ghost",
                onclick: move |_| do_clear.call(()),
                "Use saved filters"
            }
            if let Some(error) = &fail {
                {fail_block(error, retry)}
            }
            if let Some(loaded) = &fresh {
                p { class: "app-muted", "Mode {loaded.mode} · Version {loaded.version}" }
                if loaded.metrics.is_empty() && loaded.comparisons.is_empty() && loaded.documents.is_empty() {
                    p { class: "app-muted", "No data for these filters." }
                }
                div { class: "app-rows",
                    for (name, value) in loaded.metrics.iter() {
                        div { class: "app-row", key: "metric-{name}",
                            span {
                                span { class: "app-row-title", "{name}" }
                                span { class: "app-row-sub", "{executive_value_text(value)}" }
                            }
                            span { class: "app-row-amount", "Metric" }
                        }
                    }
                    for (name, value) in loaded.comparisons.iter() {
                        div { class: "app-row", key: "comparison-{name}",
                            span {
                                span { class: "app-row-title", "{name}" }
                                span { class: "app-row-sub", "{executive_value_text(value)}" }
                            }
                            span { class: "app-row-amount", "Comparison" }
                        }
                    }
                    for (name, value) in loaded.documents.iter() {
                        div { class: "app-row", key: "document-{name}",
                            span {
                                span { class: "app-row-title", "{name}" }
                                span { class: "app-row-sub", "{executive_value_text(value)}" }
                            }
                            span { class: "app-row-amount", "Document" }
                        }
                    }
                }
            } else if fail.is_none() {
                p { class: "app-muted", role: "status", "Loading\u{2026}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExecutiveDowntimeEvidenceSection(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    id: String,
    stored: ExecutiveFilters,
) -> Element {
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut draft_from = use_signal(|| stored.from.clone());
    let mut draft_to = use_signal(|| stored.to.clone());
    let mut draft_currency = use_signal(|| stored.currency.clone());
    let mut search_text = use_signal(String::new);
    let mut record_text = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut submitted = use_signal(|| None::<DowntimeWant>);
    let mut pages = use_signal(|| 0_usize);
    let mut open_want = use_signal(|| None::<DowntimeOpenWant>);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let reset_from = stored.from.clone();
    let reset_to = stored.to.clone();
    let reset_currency = stored.currency.clone();
    let evidence_id = id.clone();
    let found = use_resource(move || {
        let p = live_port.read().clone();
        let want_id = evidence_id.clone();
        async move {
            let base = submitted.read().clone();
            let page_count = *pages.read();
            let Some(base) = base else {
                return Ok(None);
            };
            if page_count == 0 {
                return Ok(None);
            }
            let started = (base.clone(), page_count);
            let mut cursor: Option<String> = None;
            let mut items: Vec<ExecutiveDowntimeItem> = Vec::new();
            let mut more = false;
            for _ in 0..page_count {
                let query = ExecutiveDowntimeQuery {
                    filters: base.filters.clone(),
                    query: base.query.clone(),
                    cursor: cursor.take(),
                    limit: 25,
                };
                let page_result = p
                    .search_executive_downtime(&want_id, &query)
                    .await;
                let now = (submitted.read().clone(), *pages.read());
                if now.0.as_ref() != Some(&started.0) || now.1 != started.1 {
                    return Ok(None);
                }
                let page = page_result?;
                cursor = page.next_cursor.clone();
                more = page.has_more;
                items.extend(page.items);
                if !more {
                    break;
                }
            }
            Ok(Some((items, more)))
        }
    });
    let report_id = id.clone();
    let opened = use_resource(move || {
        let p = live_port.read().clone();
        let want_id = report_id.clone();
        async move {
            let want = open_want.read().clone();
            let Some((draft, record_id)) = want.clone() else {
                return Ok(None);
            };
            let result = p
                .read_executive_downtime(&want_id, &record_id, &draft.filters)
                .await;
            if open_want.read().clone() != want {
                return Ok(None);
            }
            result.map(Some)
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        draft_from.set(reset_from.clone());
        draft_to.set(reset_to.clone());
        draft_currency.set(reset_currency.clone());
        search_text.set(String::new());
        record_text.set(String::new());
        validation.set(String::new());
        submitted.set(None);
        pages.set(0);
        open_want.set(None);
        let mut next_found = found;
        next_found.restart();
        let mut next_opened = opened;
        next_opened.restart();
    });
    let retry_found = Callback::new(move |_: ()| {
        let mut r = found;
        r.restart();
    });
    let retry_opened = Callback::new(move |_: ()| {
        let mut r = opened;
        r.restart();
    });
    let from_now = draft_from.read().clone();
    let to_now = draft_to.read().clone();
    let currency_now = draft_currency.read().clone();
    let search_now = search_text.read().clone();
    let record_now = record_text.read().clone();
    let validation_now = validation.read().clone();
    let submitted_now = submitted.read().clone();
    let pages_now = *pages.read();
    let open_want_now = open_want.read().clone();
    let got_found = found.read();
    let got_opened = opened.read();
    let found_more = match view((*got_found).as_ref()) {
        View::Ready(Some((_, more))) => *more,
        _ => false,
    };
    let found_loading = matches!(view((*got_found).as_ref()), View::Wait);
    let draft_filters = executive_draft(&from_now, &to_now, &currency_now);
    let draft_ok = draft_filters.is_ok() && downtime_query_ok(&search_now);
    let open_ok = downtime_record_ok(&record_now);
    let from_id = format!("app-exec-downtime-from-{id}");
    let to_id = format!("app-exec-downtime-to-{id}");
    let currency_id = format!("app-exec-downtime-currency-{id}");
    let search_id = format!("app-exec-downtime-search-{id}");
    let record_id_field = format!("app-exec-downtime-record-{id}");
    rsx! {
        div { class: "app-exec-data",
            p { class: "app-muted", "Asset downtime evidence" }
            p { class: "app-muted", "Recorded downtime behind this report. Opening a record is recorded for this workspace." }
            div { class: "app-form-field",
                label { r#for: "{from_id}", "From" }
                input {
                    id: "{from_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "2026-01-01",
                    value: "{from_now}",
                    oninput: move |evt| {
                        draft_from.set(evt.value());
                        validation.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{to_id}", "To" }
                input {
                    id: "{to_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "2026-12-31",
                    value: "{to_now}",
                    oninput: move |evt| {
                        draft_to.set(evt.value());
                        validation.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{currency_id}", "Currency" }
                input {
                    id: "{currency_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "THB",
                    value: "{currency_now}",
                    oninput: move |evt| {
                        draft_currency.set(evt.value());
                        validation.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{search_id}", "Search downtime" }
                input {
                    id: "{search_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "Work order, asset or status (optional)",
                    value: "{search_now}",
                    oninput: move |evt| {
                        search_text.set(evt.value());
                        validation.set(String::new());
                    },
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            button {
                class: "app-btn",
                disabled: !draft_ok,
                onclick: move |_| {
                    let text_ok = downtime_query_ok(&search_text.read());
                    let text = search_text.read().trim().to_owned();
                    match executive_draft(
                        &draft_from.read(),
                        &draft_to.read(),
                        &draft_currency.read(),
                    ) {
                        Ok(filters) if text_ok => {
                            validation.set(String::new());
                            submitted.set(Some(DowntimeWant {
                                filters,
                                query: text,
                            }));
                            pages.set(1);
                            open_want.set(None);
                        }
                        Ok(_) => {
                            validation.set("Review the downtime search.".to_owned());
                        }
                        Err(message) => {
                            validation.set(message);
                        }
                    }
                },
                "Search downtime evidence"
            }
            if submitted_now.is_some() {
                match view((*got_found).as_ref()) {
                    View::Wait => rsx! { p { class: "app-muted", role: "status", "Loading\u{2026}" } },
                    View::Fail(error) => rsx! { {fail_block(error, retry_found)} },
                    View::Ready(Some((items, _))) => rsx! {
                        if items.is_empty() {
                            p { class: "app-muted", "No downtime records match these filters." }
                        } else {
                            div { class: "app-rows",
                                for item in items.iter() {
                                    {
                                        let row = downtime_row(item);
                                        let want = submitted_now.clone().map(|draft| (draft, item.id.clone()));
                                        let active = open_want_now == want;
                                        rsx! {
                                            button {
                                                key: "exec-downtime-{row.id}",
                                                class: if active { "app-row app-row-active" } else { "app-row" },
                                                aria_pressed: if active { "true" } else { "false" },
                                                disabled: want.is_none(),
                                                onclick: move |_| {
                                                    if let Some(next) = want.clone() {
                                                        record_text.set(next.1.clone());
                                                        open_want.set(Some(next));
                                                    }
                                                },
                                                span {
                                                    span { class: "app-row-title", "{row.title}" }
                                                    span { class: "app-row-sub", "{row.sub}" }
                                                }
                                                span { class: "app-row-amount", "{row.meta}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                    View::Ready(None) => rsx! { p { class: "app-muted", "Downtime evidence is not loaded yet." } },
                }
                button {
                    class: "app-btn app-btn-ghost",
                    disabled: found_loading || !found_more,
                    onclick: move |_| {
                        let mut count = pages;
                        count.set(pages_now + 1);
                    },
                    "Load more downtime evidence"
                }
            }
            div { class: "app-form-field",
                label { r#for: "{record_id_field}", "Downtime record id" }
                input {
                    id: "{record_id_field}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "Work order id from the downtime list",
                    value: "{record_now}",
                    oninput: move |evt| record_text.set(evt.value()),
                }
            }
            button {
                class: "app-btn",
                disabled: submitted_now.is_none() || !open_ok,
                onclick: move |_| {
                    let Some(draft) = submitted_now.clone() else {
                        return;
                    };
                    open_want.set(Some((draft, record_now.trim().to_owned())));
                },
                "Open downtime evidence"
            }
            if open_want_now.is_some() {
                match view((*got_opened).as_ref()) {
                    View::Wait => rsx! { p { class: "app-muted", role: "status", "Loading\u{2026}" } },
                    View::Fail(error) => rsx! { {fail_block(error, retry_opened)} },
                    View::Ready(Some(record)) => rsx! {
                        dl { class: "app-fields",
                            div { class: "app-field", dt { "Title" } dd { "{record.title}" } }
                            div { class: "app-field", dt { "Status" } dd { "{record.status}" } }
                            div { class: "app-field", dt { "Asset" } dd { "{record.asset_code} \u{00b7} {record.asset_name}" } }
                            div { class: "app-field", dt { "Downtime started" } dd { "{record.downtime_started_at}" } }
                            div { class: "app-field", dt { "Downtime ended" } dd { "{record.downtime_ended_at}" } }
                            div { class: "app-field", dt { "Duration (ms)" } dd { "{record.duration_ms}" } }
                            div { class: "app-field", dt { "Version" } dd { "{record.version}" } }
                        }
                        p { class: "app-muted",
                            a { href: "{record.href}", "{record.href}" }
                        }
                    },
                    View::Ready(None) => rsx! { p { class: "app-muted", "Downtime evidence is not loaded yet." } },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExecutiveRecord(port: Arc<dyn AppsPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_executive_report(&want).await }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let got = record.read();
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Executive report", &holding_slug)}
            section { class: "app-card", aria_label: "Executive report",
                h2 { class: "app-h2", "Report {id}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "app-muted", "Loading\u{2026}" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(report)) => rsx! {
                        {executive_detail(report)}
                        {ExecutiveDataSection(port.clone(), holding_slug.clone(), id.clone(), report.filters.clone(), report.locked_filters)}
                        {ExecutiveDowntimeEvidenceSection(port.clone(), holding_slug.clone(), id.clone(), report.filters.clone())}
                    },
                    View::Ready(None) => not_found("Report not found"),
                }
            }
        }
    }
}
