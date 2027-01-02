use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{ExecutiveBreakdown, ExecutiveEvidenceItem, ExecutiveEvidenceQuery, ExecutiveEvidenceRecord, ExecutiveEvidenceRow, ExecutiveMetric, ExecutiveQuery, ExecutiveReport, ExecutiveRow, ExecutiveSource, ServiceError, ServicePort};
use crate::shared::{CSS, Row, SvcPort, View, days_from_civil, digits, fail_block, fresh_or_none, head, join_bits, month_days, scope_key, selection_current, stamp_at, view};
use crate::issue::{intent_key};

pub fn executive_metric_of(wire: &str) -> Option<ExecutiveMetric> {
    ExecutiveMetric::ALL
        .into_iter()
        .find(|metric| metric.wire() == wire)
}

pub fn executive_breakdown_of(wire: &str) -> Option<ExecutiveBreakdown> {
    ExecutiveBreakdown::ALL
        .into_iter()
        .find(|breakdown| breakdown.wire() == wire)
}

pub fn executive_day_millis(text: &str) -> Option<i64> {
    let text = text.trim();
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = digits(&text[0..4])?;
    let month = digits(&text[5..7])?;
    let day = digits(&text[8..10])?;
    if !(1..=12).contains(&month) || day < 1 || day > month_days(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400_000)
}

pub fn executive_query_of(
    metric: ExecutiveMetric,
    breakdown: ExecutiveBreakdown,
    from_text: &str,
    to_text: &str,
    search: &str,
) -> Option<ExecutiveQuery> {
    let query = ExecutiveQuery {
        access_only: false,
        metric,
        breakdown,
        from_at: executive_day_millis(from_text)?,
        to_at: executive_day_millis(to_text)?,
        search: search.trim().to_owned(),
        before: None,
        evidence_limit: None,
    };
    query.validate().ok().map(|()| query)
}

pub fn executive_row(row: &ExecutiveRow) -> Row {
    let sub = match (&row.numerator, &row.denominator) {
        (Some(done), Some(total)) => format!("{done} of {total} completed"),
        _ => row.value.clone().unwrap_or_default(),
    };
    Row {
        id: row.label.clone(),
        title: row.label.clone(),
        sub,
        tag: String::new(),
    }
}

pub fn executive_source_row(source: &ExecutiveSource) -> Row {
    Row {
        id: source.id.clone(),
        title: source.id.clone(),
        sub: join_bits(&[&source.label, &source.status]),
        tag: source.version.to_string(),
    }
}

pub fn executive_evidence_row(row: &ExecutiveEvidenceRow) -> Row {
    Row {
        id: row.id.clone(),
        title: row.id.clone(),
        sub: join_bits(&[
            &row.status,
            &stamp_at(&row.scheduled_at),
            &stamp_at(&row.visit_completed_at),
        ]),
        tag: row.version.to_string(),
    }
}

pub fn executive_next_cursor(
    rows: &[ExecutiveEvidenceRow],
    limit: usize,
) -> Option<(i64, String)> {
    if limit == 0 || rows.len() <= limit {
        return None;
    }
    let last = &rows[limit - 1];
    last.scheduled_at.map(|at| (at, last.id.clone()))
}

pub fn executive_evidence_query_of(
    from_text: &str,
    to_text: &str,
    currency: &str,
    search: &str,
) -> Option<ExecutiveEvidenceQuery> {
    let query = ExecutiveEvidenceQuery {
        from: from_text.trim().to_owned(),
        to: to_text.trim().to_owned(),
        currency: currency.trim().to_owned(),
        search: search.trim().to_owned(),
        cursor: None,
        limit: 25,
    };
    query.validate().ok().map(|()| query)
}

pub fn executive_evidence_open_ok(record_id: &str) -> bool {
    let id = record_id.trim();
    !id.is_empty() && id.chars().count() <= 200 && !id.chars().any(char::is_control)
}

pub fn executive_evidence_open_want(
    submitted: &ExecutiveEvidenceQuery,
    record_id: &str,
) -> Option<(ExecutiveEvidenceQuery, String)> {
    let id = record_id.trim();
    if !executive_evidence_open_ok(id) {
        return None;
    }
    let mut query = submitted.clone();
    query.cursor = None;
    Some((query, id.to_owned()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceSearchDraft {
    pub query: ExecutiveEvidenceQuery,
    pub key: String,
}

pub fn executive_evidence_search_draft(
    query: ExecutiveEvidenceQuery,
    held: Option<&ExecutiveEvidenceSearchDraft>,
    minted: Option<String>,
) -> Option<ExecutiveEvidenceSearchDraft> {
    if let Some(held) = held {
        if held.query == query {
            return Some(held.clone());
        }
    }
    let key = minted?;
    if key.trim().is_empty() {
        return None;
    }
    Some(ExecutiveEvidenceSearchDraft { query, key })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveEvidenceOpenDraft {
    pub query: ExecutiveEvidenceQuery,
    pub id: String,
    pub key: String,
}

pub fn executive_evidence_open_draft(
    submitted: &ExecutiveEvidenceQuery,
    record_id: &str,
    held: Option<&ExecutiveEvidenceOpenDraft>,
    minted: Option<String>,
) -> Option<ExecutiveEvidenceOpenDraft> {
    let (query, id) = executive_evidence_open_want(submitted, record_id)?;
    if let Some(held) = held {
        if held.query == query && held.id == id {
            return Some(held.clone());
        }
    }
    let key = minted?;
    if key.trim().is_empty() {
        return None;
    }
    Some(ExecutiveEvidenceOpenDraft { query, id, key })
}

pub fn executive_evidence_item_row(item: &ExecutiveEvidenceItem) -> Row {
    Row {
        id: item.id.clone(),
        title: item.label.clone(),
        sub: join_bits(&[&item.status, &item.summary]),
        tag: item.version.to_string(),
    }
}

pub fn executive_evidence_record_row(record: &ExecutiveEvidenceRecord) -> Row {
    Row {
        id: record.id.clone(),
        title: record.id.clone(),
        sub: join_bits(&[
            &record.status,
            &stamp_at(&Some(record.scheduled_at)),
            &stamp_at(&record.visit_completed_at),
        ]),
        tag: record.version.to_string(),
    }
}

#[allow(non_snake_case)]
pub fn ExecutiveScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}executive", scope_key(&holding_slug, &port));
    rsx! {
        ExecutiveBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ExecutiveBodyView(port: SvcPort, holding_slug: String) -> Element {
    executive_body(port.0, holding_slug)
}

fn executive_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let mut metric_pick = use_signal(|| ExecutiveMetric::Open);
    let mut breakdown_pick = use_signal(|| ExecutiveBreakdown::Default);
    let mut from_text = use_signal(String::new);
    let mut to_text = use_signal(String::new);
    let mut search_text = use_signal(String::new);
    let mut submitted = use_signal(|| None::<ExecutiveQuery>);
    let mut evidence_pages = use_signal(|| 0_usize);
    let first = port.clone();
    let probe = use_resource(move || {
        let p = first.clone();
        async move { p.executive_report(&ExecutiveQuery::probe()).await }
    });
    let second = port.clone();
    let report = use_resource(move || {
        let p = second.clone();
        async move {
            let want = submitted.read().clone();
            let result = match want.as_ref() {
                Some(query) => p.executive_report(query).await.map(Some),
                None => Ok(None),
            };
            fresh_or_none(selection_current(&want, &*submitted.read()), result)
        }
    });
    let third = port.clone();
    let evidence = use_resource(move || {
        let p = third.clone();
        async move {
            let base = submitted.read().clone();
            let pages = *evidence_pages.read();
            let Some(base) = base else {
                return Ok(None);
            };
            if pages == 0 || base.metric != ExecutiveMetric::Completion {
                return Ok(None);
            }
            let limit = 25_usize;
            let mut cursor: Option<(i64, String)> = None;
            let mut rows: Vec<ExecutiveEvidenceRow> = Vec::new();
            let mut more = false;
            for _ in 0..pages {
                let mut query = base.clone();
                query.evidence_limit = Some(limit);
                query.before = cursor.take();
                let page_result = p.executive_report(&query).await;
                let now = (submitted.read().clone(), *evidence_pages.read());
                if !selection_current(&(Some(base.clone()), pages), &now) {
                    return Ok(None);
                }
                match page_result? {
                    ExecutiveReport::Evidence(page) => {
                        cursor = executive_next_cursor(&page, limit);
                        more = cursor.is_some();
                        rows.extend(page.into_iter().take(limit));
                        if !more {
                            break;
                        }
                    }
                    _ => {
                        return Err(ServiceError::Unavailable(
                            "Unexpected Field report response.".into(),
                        ))
                    }
                }
            }
            Ok(Some((rows, more)))
        }
    });
    let retry_probe = Callback::new(move |_: ()| {
        let mut r = probe;
        r.restart();
    });
    let retry_report = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let retry_evidence = Callback::new(move |_: ()| {
        let mut r = evidence;
        r.restart();
    });
    let got_probe = probe.read();
    let probe_denied = matches!(
        view((*got_probe).as_ref()),
        View::Ready(ExecutiveReport::Probe(false))
    );
    let metric_now = *metric_pick.read();
    let breakdown_now = *breakdown_pick.read();
    let from_now = from_text.read().clone();
    let to_now = to_text.read().clone();
    let search_now = search_text.read().clone();
    let draft = executive_query_of(metric_now, breakdown_now, &from_now, &to_now, &search_now);
    let submitted_now = submitted.read().clone();
    let pages_now = *evidence_pages.read();
    let got_report = report.read();
    let got_evidence = evidence.read();
    let evidence_more = match view((*got_evidence).as_ref()) {
        View::Ready(Some((_, more))) => *more,
        _ => false,
    };
    let evidence_loading = matches!(view((*got_evidence).as_ref()), View::Wait);
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Field reports", &holding_slug)}
            section { class: "svc-card", aria_label: "Report access",
                match view((*got_probe).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Checking report access…" } },
                    View::Fail(error) => fail_block(error, retry_probe),
                    View::Ready(ExecutiveReport::Probe(true)) => rsx! {
                        p { class: "svc-muted", "Field reports are included in this workspace." }
                    },
                    View::Ready(ExecutiveReport::Probe(false)) => rsx! {
                        p { class: "svc-muted", "Field reports are not included in this workspace package. Ask an administrator if you need access." }
                    },
                    View::Ready(_) => rsx! {
                        p { class: "svc-muted", "Unexpected Field report response." }
                    },
                }
            }
            section { class: "svc-card", aria_label: "Report filters",
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-exec-metric", "Report" }
                    select {
                        id: "svc-exec-metric",
                        class: "svc-input",
                        value: "{metric_now.wire()}",
                        disabled: probe_denied,
                        onchange: move |event| {
                            if let Some(metric) = executive_metric_of(&event.value()) {
                                metric_pick.set(metric);
                                if !metric.breakdowns().contains(&breakdown_pick.read().clone()) {
                                    breakdown_pick.set(ExecutiveBreakdown::Default);
                                }
                            }
                        },
                        for metric in ExecutiveMetric::ALL {
                            option { key: "{metric.wire()}", value: "{metric.wire()}", "{metric.label()}" }
                        }
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-exec-breakdown", "Breakdown" }
                    select {
                        id: "svc-exec-breakdown",
                        class: "svc-input",
                        value: "{breakdown_now.wire()}",
                        disabled: probe_denied,
                        onchange: move |event| {
                            if let Some(breakdown) = executive_breakdown_of(&event.value()) {
                                breakdown_pick.set(breakdown);
                            }
                        },
                        for breakdown in metric_now.breakdowns() {
                            option { key: "{breakdown.wire()}", value: "{breakdown.wire()}", "{breakdown.label()}" }
                        }
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-exec-from", "From date" }
                    input {
                        id: "svc-exec-from",
                        class: "svc-input",
                        r#type: "date",
                        value: "{from_now}",
                        disabled: probe_denied,
                        oninput: move |event| from_text.set(event.value()),
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-exec-to", "To date" }
                    input {
                        id: "svc-exec-to",
                        class: "svc-input",
                        r#type: "date",
                        value: "{to_now}",
                        disabled: probe_denied,
                        oninput: move |event| to_text.set(event.value()),
                    }
                }
                if metric_now == ExecutiveMetric::Completion {
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-exec-search", "Search orders" }
                        input {
                            id: "svc-exec-search",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Order id or status (optional)",
                            value: "{search_now}",
                            disabled: probe_denied,
                            oninput: move |event| search_text.set(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: probe_denied || draft.is_none(),
                        onclick: move |_| {
                            submitted.set(draft.clone());
                            evidence_pages.set(0);
                        },
                        "Run report"
                    }
                }
            }
            section { class: "svc-card", aria_label: "Report results",
                if submitted_now.is_none() {
                    p { class: "svc-muted", "Choose a report and date interval, then run the report." }
                } else {
                    match view((*got_report).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_report),
                        View::Ready(Some(ExecutiveReport::Aggregate { rows, sources })) => rsx! {
                            if rows.is_empty() {
                                div { class: "svc-empty",
                                    p { class: "svc-empty-title", "No orders in this report" }
                                    p { class: "svc-muted", "No orders match this report and date interval." }
                                }
                            } else {
                                div { class: "svc-rows",
                                    for row in rows.iter().map(executive_row) {
                                        div { key: "exec-row-{row.id}", class: "svc-row",
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                        }
                                    }
                                }
                            }
                            if !sources.is_empty() {
                                p { class: "svc-muted", "Orders in this report" }
                                div { class: "svc-rows",
                                    for row in sources.iter().map(executive_source_row) {
                                        div { key: "exec-source-{row.id}", class: "svc-row",
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                            span { class: "svc-row-tag", "{row.tag}" }
                                        }
                                    }
                                }
                            }
                        },
                        View::Ready(Some(_)) => rsx! {
                            p { class: "svc-muted", "Unexpected Field report response." }
                        },
                        View::Ready(None) => rsx! {
                            p { class: "svc-muted", "Choose a report and date interval, then run the report." }
                        },
                    }
                }
            }
            if submitted_now.as_ref().is_some_and(|query| query.metric == ExecutiveMetric::Completion) {
                section { class: "svc-card", aria_label: "Visit evidence",
                    p { class: "svc-muted", "Evidence orders behind the completion report." }
                    match view((*got_evidence).as_ref()) {
                        View::Wait if pages_now > 0 => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_evidence),
                        View::Ready(Some((rows, _))) => rsx! {
                            if rows.is_empty() {
                                div { class: "svc-empty",
                                    p { class: "svc-empty-title", "No evidence orders" }
                                    p { class: "svc-muted", "No scheduled visits match this report." }
                                }
                            } else {
                                div { class: "svc-rows",
                                    for row in rows.iter().map(executive_evidence_row) {
                                        div { key: "exec-evidence-{row.id}", class: "svc-row",
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                            span { class: "svc-row-tag", "{row.tag}" }
                                        }
                                    }
                                }
                            }
                        },
                        View::Ready(None) => rsx! { p { class: "svc-muted", "Evidence is not loaded yet." } },
                        View::Wait => rsx! { p { class: "svc-muted", "Evidence is not loaded yet." } },
                    }
                    div { class: "svc-actions",
                        button {
                            class: "svc-btn",
                            disabled: probe_denied || evidence_loading || (pages_now > 0 && !evidence_more),
                            onclick: move |_| {
                                let mut pages = evidence_pages;
                                pages.set(pages_now + 1);
                            },
                            if pages_now == 0 { "Show evidence" } else { "Load more evidence" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExecutiveEvidenceScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}executive-evidence", scope_key(&holding_slug, &port));
    rsx! {
        ExecutiveEvidenceBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ExecutiveEvidenceBodyView(port: SvcPort, holding_slug: String) -> Element {
    executive_evidence_body(port.0, holding_slug)
}

fn executive_evidence_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let mut from_text = use_signal(String::new);
    let mut to_text = use_signal(String::new);
    let mut currency_text = use_signal(|| "THB".to_owned());
    let mut search_text = use_signal(String::new);
    let mut submitted = use_signal(|| None::<ExecutiveEvidenceSearchDraft>);
    let mut pages = use_signal(|| 0_usize);
    let mut record_text = use_signal(String::new);
    let mut open_draft = use_signal(|| None::<ExecutiveEvidenceOpenDraft>);
    let mut search_key_error = use_signal(|| None::<String>);
    let mut open_key_error = use_signal(|| None::<String>);
    let first = port.clone();
    let found = use_resource(move || {
        let p = first.clone();
        async move {
            let base = submitted.read().clone();
            let page_count = *pages.read();
            let Some(base) = base else {
                return Ok(None);
            };
            if page_count == 0 {
                return Ok(None);
            }
            let started = (Some(base.clone()), page_count);
            let mut cursor: Option<String> = None;
            let mut items: Vec<ExecutiveEvidenceItem> = Vec::new();
            let mut more = false;
            for _ in 0..page_count {
                let mut query = base.query.clone();
                query.cursor = cursor.take();
                let page_result = p.executive_evidence_search(&query, &base.key).await;
                let now = (submitted.read().clone(), *pages.read());
                if !selection_current(&started, &now) {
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
    let second = port.clone();
    let opened = use_resource(move || {
        let p = second.clone();
        async move {
            let want = open_draft.read().clone();
            let result = match want.as_ref() {
                Some(draft) => p
                    .executive_evidence_open(&draft.query, &draft.id, &draft.key)
                    .await
                    .map(Some),
                None => Ok(None),
            };
            fresh_or_none(selection_current(&want, &*open_draft.read()), result)
        }
    });
    let retry_found = Callback::new(move |_: ()| {
        let mut r = found;
        r.restart();
    });
    let retry_opened = Callback::new(move |_: ()| {
        let mut r = opened;
        r.restart();
    });
    let from_now = from_text.read().clone();
    let to_now = to_text.read().clone();
    let currency_now = currency_text.read().clone();
    let search_now = search_text.read().clone();
    let draft =
        executive_evidence_query_of(&from_now, &to_now, &currency_now, &search_now);
    let submitted_now = submitted.read().clone();
    let pages_now = *pages.read();
    let record_now = record_text.read().clone();
    let open_draft_now = open_draft.read().clone();
    let open_want_now = open_draft_now
        .as_ref()
        .map(|draft| (draft.query.clone(), draft.id.clone()));
    let search_key_error_now = search_key_error.read().clone();
    let open_key_error_now = open_key_error.read().clone();
    let got_found = found.read();
    let got_opened = opened.read();
    let evidence_rows: Vec<(Row, Option<(ExecutiveEvidenceQuery, String)>)> =
        match view((*got_found).as_ref()) {
            View::Ready(Some((items, _))) => items
                .iter()
                .map(|item| {
                    (
                        executive_evidence_item_row(item),
                        submitted_now.as_ref().and_then(|draft| {
                            executive_evidence_open_want(&draft.query, &item.id)
                        }),
                    )
                })
                .collect(),
            _ => Vec::new(),
        };
    let found_more = match view((*got_found).as_ref()) {
        View::Ready(Some((_, more))) => *more,
        _ => false,
    };
    let found_loading = matches!(view((*got_found).as_ref()), View::Wait);
    let open_ok = executive_evidence_open_ok(&record_now);
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Field visit evidence", &holding_slug)}
            section { class: "svc-card", aria_label: "Evidence filters",
                p { class: "svc-muted", "Audited evidence orders behind the Field visit completion report. Opening a record is recorded for this workspace." }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-from", "From date" }
                    input {
                        id: "svc-evidence-from",
                        class: "svc-input",
                        r#type: "date",
                        value: "{from_now}",
                        oninput: move |event| from_text.set(event.value()),
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-to", "To date" }
                    input {
                        id: "svc-evidence-to",
                        class: "svc-input",
                        r#type: "date",
                        value: "{to_now}",
                        oninput: move |event| to_text.set(event.value()),
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-currency", "Currency" }
                    input {
                        id: "svc-evidence-currency",
                        class: "svc-input",
                        r#type: "text",
                        maxlength: "3",
                        placeholder: "THB",
                        value: "{currency_now}",
                        oninput: move |event| currency_text.set(event.value()),
                    }
                }
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-search", "Search orders" }
                    input {
                        id: "svc-evidence-search",
                        class: "svc-input",
                        r#type: "text",
                        placeholder: "Order id or status (optional)",
                        value: "{search_now}",
                        oninput: move |event| search_text.set(event.value()),
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: draft.is_none(),
                        onclick: move |_| {
                            let Some(query) = draft.clone() else {
                                return;
                            };
                            let held = submitted.read().clone();
                            match executive_evidence_search_draft(
                                query,
                                held.as_ref(),
                                intent_key(),
                            ) {
                                Some(next) => {
                                    search_key_error.set(None);
                                    submitted.set(Some(next));
                                    pages.set(1);
                                    open_draft.set(None);
                                    open_key_error.set(None);
                                }
                                None => {
                                    search_key_error.set(Some(
                                        "A secure submission key could not be created. Try again.".to_owned(),
                                    ));
                                }
                            }
                        },
                        "Search evidence"
                    }
                }
                if let Some(key_error) = search_key_error_now.as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
            }
            section { class: "svc-card", aria_label: "Evidence results",
                if submitted_now.is_none() {
                    p { class: "svc-muted", "Choose a date interval and currency, then search the evidence." }
                } else {
                    match view((*got_found).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_found),
                        View::Ready(Some((items, _))) => rsx! {
                            if items.is_empty() {
                                div { class: "svc-empty",
                                    p { class: "svc-empty-title", "No evidence orders" }
                                    p { class: "svc-muted", "No scheduled visits match these filters." }
                                }
                            } else {
                                div { class: "svc-rows",
                                    for (row, want) in evidence_rows.clone() {
                                        button {
                                            key: "evidence-row-{row.id}",
                                            class: if open_want_now.is_some() && open_want_now == want { "svc-row svc-row-active" } else { "svc-row" },
                                            aria_pressed: if open_want_now.is_some() && open_want_now == want { "true" } else { "false" },
                                            disabled: want.is_none(),
                                            onclick: move |_| {
                                                let Some((query, id)) = want.clone() else {
                                                    return;
                                                };
                                                let held = open_draft.read().clone();
                                                match executive_evidence_open_draft(
                                                    &query,
                                                    &id,
                                                    held.as_ref(),
                                                    intent_key(),
                                                ) {
                                                    Some(next) => {
                                                        record_text.set(next.id.clone());
                                                        open_key_error.set(None);
                                                        open_draft.set(Some(next));
                                                    }
                                                    None => {
                                                        open_key_error.set(Some(
                                                            "A secure submission key could not be created. Try again.".to_owned(),
                                                        ));
                                                    }
                                                }
                                            },
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                            span { class: "svc-row-tag", "{row.tag}" }
                                        }
                                    }
                                }
                            }
                        },
                        View::Ready(None) => rsx! { p { class: "svc-muted", "Evidence is not loaded yet." } },
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: submitted_now.is_none() || found_loading || !found_more,
                        onclick: move |_| {
                            let mut count = pages;
                            count.set(pages_now + 1);
                        },
                        "Load more evidence"
                    }
                }
            }
            section { class: "svc-card", aria_label: "Open evidence record",
                div { class: "svc-filter",
                    label { class: "svc-label", r#for: "svc-evidence-record", "Evidence order id" }
                    input {
                        id: "svc-evidence-record",
                        class: "svc-input",
                        r#type: "text",
                        placeholder: "Order id from the evidence list",
                        value: "{record_now}",
                        oninput: move |event| record_text.set(event.value()),
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: submitted_now.is_none() || !open_ok,
                        onclick: move |_| {
                            let Some(draft) = submitted_now.clone() else {
                                return;
                            };
                            let held = open_draft.read().clone();
                            match executive_evidence_open_draft(
                                &draft.query,
                                &record_now,
                                held.as_ref(),
                                intent_key(),
                            ) {
                                Some(next) => {
                                    record_text.set(next.id.clone());
                                    open_key_error.set(None);
                                    open_draft.set(Some(next));
                                }
                                None => {
                                    open_key_error.set(Some(
                                        "A secure submission key could not be created. Try again.".to_owned(),
                                    ));
                                }
                            }
                        },
                        "Open evidence"
                    }
                }
                if let Some(key_error) = open_key_error_now.as_deref() {
                    p { class: "svc-error", role: "alert", "{key_error}" }
                }
                if open_want_now.is_none() {
                    p { class: "svc-muted", "Open an evidence order to audit and view its record." }
                } else {
                    match view((*got_opened).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_opened),
                        View::Ready(Some(opened_record)) => rsx! {
                            {
                                let row = executive_evidence_record_row(&opened_record.record);
                                rsx! {
                                    div { class: "svc-rows",
                                        div { class: "svc-row",
                                            span { class: "svc-row-main",
                                                span { class: "svc-row-title", "{row.title}" }
                                                span { class: "svc-row-sub", "{row.sub}" }
                                            }
                                            span { class: "svc-row-tag", "{row.tag}" }
                                        }
                                    }
                                    p { class: "svc-muted",
                                        a { href: "{opened_record.record.href}", "{opened_record.record.href}" }
                                    }
                                }
                            }
                        },
                        View::Ready(None) => rsx! { p { class: "svc-muted", "Evidence is not loaded yet." } },
                    }
                }
            }
        }
    }
}
