use std::sync::{Arc};
use dioxus::prelude::*;
use crate::port::{AssignmentPage, CoursePage, EvidenceQuery, EvidenceRow, EvidenceSearchQuery, ExecutiveMetricKind, ExecutiveMetricQuery, LearnPort, MetricBreakdown};
use crate::assignments::{next_up, progress_bar, progress_of, progress_text, state_label};
use crate::courses::{CourseList};
use crate::metrics::{breakdown_label, can_read_evidence, effective_breakdown, evidence_has_more, evidence_line, evidence_lines, evidence_page_rows, metric_allowed, metric_breakdowns_for, metric_lines, metric_title, next_evidence_cursor, plan_evidence_detail, plan_evidence_search, plan_metric, purchases_state};
use crate::shared::{CSS, PACKAGE_TEXT, View, error_line, fail_block, head, join_bits, learn_scope, scoped_view, score_text, settle_scope, tile};

#[allow(non_snake_case)]
pub fn LearnIndex(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    CourseList(port, holding_slug, None)
}

#[allow(non_snake_case)]
pub fn LearnHome(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let mut scope_sig = use_signal(|| learn_scope(&port, &holding_slug, ""));
    let scope_now = learn_scope(&port, &holding_slug, "");
    let first = port.clone();
    let courses = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_courses().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut mine = use_signal(|| false);
    let second = port.clone();
    let assignments = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let flag = mine.read().clone();
            p.list_assignments_personal(flag).await
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut metric_from = use_signal(String::new);
    let mut metric_to = use_signal(String::new);
    let mut completions_plan = use_signal(|| None::<ExecutiveMetricQuery>);
    let mut overdue_plan = use_signal(|| None::<ExecutiveMetricQuery>);
    let mut metric_hint = use_signal(|| None::<String>);
    let mut completions_breakdown = use_signal(|| MetricBreakdown::Month);
    let mut overdue_breakdown = use_signal(|| MetricBreakdown::Default);
    let third = port.clone();
    let completions_read = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = completions_plan.read().clone();
            match current {
                Some(want) => p.get_executive_metric(&want).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fourth = port.clone();
    let overdue_read = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = overdue_plan.read().clone();
            match current {
                Some(want) => p.get_executive_metric(&want).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fifth = port.clone();
    let purchases = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_purchase_controls().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut evidence_kind = use_signal(|| ExecutiveMetricKind::Completions);
    let mut evidence_text = use_signal(String::new);
    let mut evidence_id = use_signal(String::new);
    let mut evidence_search_plan = use_signal(|| None::<EvidenceSearchQuery>);
    let mut evidence_detail_plan = use_signal(|| None::<EvidenceQuery>);
    let mut evidence_hint = use_signal(|| None::<String>);
    let sixth = port.clone();
    let evidence_search_read = use_resource(move || {
        let p = sixth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = evidence_search_plan.read().clone();
            match current {
                Some(want) => p.search_evidence(&want).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let seventh = port.clone();
    let evidence_detail_read = use_resource(move || {
        let p = seventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = evidence_detail_plan.read().clone();
            match current {
                Some(want) => p.get_evidence(&want).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        completions_plan.set(None);
        overdue_plan.set(None);
        metric_hint.set(None);
        evidence_search_plan.set(None);
        evidence_detail_plan.set(None);
        evidence_hint.set(None);
    }
    let got_courses = courses.read();
    let (course_value, course_caption) = tile(scoped_view((*got_courses).as_ref(), &scope_now), |page: &CoursePage| {
        page.items.len()
    });
    let got_assignments = assignments.read();
    let (assign_value, assign_caption) =
        tile(scoped_view((*got_assignments).as_ref(), &scope_now), |page: &AssignmentPage| {
            page.items.len()
        });
    let (progress, progress_error) = match scoped_view((*got_assignments).as_ref(), &scope_now) {
        View::Ready(page) => (Some(progress_of(&page.items)), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let (active_value, active_caption) = match &progress {
        Some(value) => (value.in_progress.to_string(), "In progress".to_owned()),
        None => match &progress_error {
            Some(error) => ("!".to_owned(), error_line(error)),
            None => ("…".to_owned(), "Loading".to_owned()),
        },
    };
    let (done_value, done_caption) = match &progress {
        Some(value) => (value.finished.to_string(), progress_text(value)),
        None => ("!".to_owned(), assign_caption.clone()),
    };
    let upcoming = match scoped_view((*got_assignments).as_ref(), &scope_now) {
        View::Ready(page) => next_up(&page.items),
        _ => Vec::new(),
    };
    let next_title = upcoming
        .first()
        .map(|item| item.course_title.clone())
        .unwrap_or_default();
    let next_sub = upcoming
        .first()
        .map(|item| {
            let state = state_label(&item.state);
            let due = if item.due_date.is_empty() {
                String::new()
            } else {
                format!("Due {}", item.due_date)
            };
            join_bits(&[&state, &item.learner_name, &due])
        })
        .unwrap_or_default();
    let next_score = upcoming
        .first()
        .map(|item| score_text(item.score_bps))
        .unwrap_or_default();
    let queued_text = format!(
        "+{} more waiting after this one.",
        upcoming.len().saturating_sub(1)
    );
    let is_mine = mine.read().clone();
    let scope_text = if is_mine { "My learning" } else { "All enrollments" };
    let toggle = Callback::new(move |_: ()| {
        let next = !mine.read().clone();
        mine.set(next);
        let mut r = assignments;
        r.restart();
    });
    let retry_assignments = Callback::new(move |_: ()| {
        let mut r = assignments;
        r.restart();
    });
    let retry_courses = Callback::new(move |_: ()| {
        let mut r = courses;
        r.restart();
    });
    let course_error = match scoped_view((*got_courses).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let metric_from_now = metric_from.read().clone();
    let metric_to_now = metric_to.read().clone();
    let metric_hint_now = metric_hint.read().clone();
    let got_completions = completions_read.read();
    let completions_page = match scoped_view((*got_completions).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let completions_error = match scoped_view((*got_completions).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let completions_loading =
        completions_plan.read().is_some() && completions_read.pending();
    let got_overdue = overdue_read.read();
    let overdue_page = match scoped_view((*got_overdue).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let overdue_error = match scoped_view((*got_overdue).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let overdue_loading = overdue_plan.read().is_some() && overdue_read.pending();
    let got_purchases = purchases.read();
    let (shown_purchases, purchases_ready) = purchases_state(scoped_view((*got_purchases).as_ref(), &scope_now));
    let purchases_error = match scoped_view((*got_purchases).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let retry_purchases = Callback::new(move |_: ()| {
        let mut r = purchases;
        r.restart();
    });
    let completions_allowed =
        metric_allowed(ExecutiveMetricKind::Completions, shown_purchases.as_ref());
    let overdue_allowed =
        metric_allowed(ExecutiveMetricKind::OverdueRequired, shown_purchases.as_ref());
    let completions_breakdown_now = effective_breakdown(
        ExecutiveMetricKind::Completions,
        completions_breakdown.read().clone(),
    );
    let overdue_breakdown_now = effective_breakdown(
        ExecutiveMetricKind::OverdueRequired,
        overdue_breakdown.read().clone(),
    );
    let completions_title = metric_title(
        ExecutiveMetricKind::Completions,
        completions_breakdown_now,
    );
    let overdue_title =
        metric_title(ExecutiveMetricKind::OverdueRequired, overdue_breakdown_now);
    let load_completions = {
        let from_now = metric_from_now.clone();
        let to_now = metric_to_now.clone();
        let breakdown_for_load = completions_breakdown_now;
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let mut plan_for_load = completions_plan;
        let mut hint_for_load = metric_hint;
        let read_for_load = completions_read;
        Callback::new(move |_: ()| {
            if !ready_for_load
                || !metric_allowed(
                    ExecutiveMetricKind::Completions,
                    purchases_for_load.as_ref(),
                )
            {
                hint_for_load.set(Some(PACKAGE_TEXT.to_owned()));
                return;
            }
            let Some(planned) = plan_metric(
                &plan_for_load.read().clone(),
                ExecutiveMetricKind::Completions,
                breakdown_for_load,
                &from_now,
                &to_now,
            ) else {
                hint_for_load.set(Some(
                    "Enter From and To dates (YYYY-MM-DD) with From before To.".to_owned(),
                ));
                return;
            };
            hint_for_load.set(None);
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let load_overdue = {
        let breakdown_for_load = overdue_breakdown_now;
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let mut plan_for_load = overdue_plan;
        let read_for_load = overdue_read;
        Callback::new(move |_: ()| {
            if !ready_for_load
                || !metric_allowed(
                    ExecutiveMetricKind::OverdueRequired,
                    purchases_for_load.as_ref(),
                )
            {
                return;
            }
            let Some(planned) = plan_metric(
                &plan_for_load.read().clone(),
                ExecutiveMetricKind::OverdueRequired,
                breakdown_for_load,
                "",
                "",
            ) else {
                return;
            };
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let evidence_kind_now = evidence_kind.read().clone();
    let evidence_allowed_now =
        purchases_ready && can_read_evidence(evidence_kind_now, shown_purchases.as_ref());
    let evidence_text_now = evidence_text.read().clone();
    let evidence_id_now = evidence_id.read().clone();
    let evidence_hint_now = evidence_hint.read().clone();
    let got_evidence_search = evidence_search_read.read();
    let evidence_search_matches_kind = evidence_search_plan
        .read()
        .as_ref()
        .is_some_and(|plan| plan.kind == evidence_kind_now);
    let evidence_rows_now: Vec<EvidenceRow> = if evidence_search_matches_kind {
        match scoped_view((*got_evidence_search).as_ref(), &scope_now) {
            View::Ready(Some(rows)) => evidence_page_rows(rows),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let evidence_search_loaded = evidence_search_matches_kind
        && matches!(scoped_view((*got_evidence_search).as_ref(), &scope_now), View::Ready(Some(_)));
    let evidence_search_error = if evidence_search_matches_kind {
        match scoped_view((*got_evidence_search).as_ref(), &scope_now) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let evidence_search_loading =
        evidence_search_plan.read().is_some() && evidence_search_read.pending();
    let evidence_has_more_now = evidence_search_matches_kind
        && match scoped_view((*got_evidence_search).as_ref(), &scope_now) {
            View::Ready(Some(rows)) => evidence_has_more(rows),
            _ => false,
        };
    let evidence_next_cursor = if evidence_has_more_now {
        next_evidence_cursor(evidence_kind_now, &evidence_rows_now)
    } else {
        None
    };
    let got_evidence_detail = evidence_detail_read.read();
    let evidence_detail_matches_kind = evidence_detail_plan
        .read()
        .as_ref()
        .is_some_and(|plan| plan.kind == evidence_kind_now);
    let evidence_detail_row: Option<EvidenceRow> = if evidence_detail_matches_kind {
        match scoped_view((*got_evidence_detail).as_ref(), &scope_now) {
            View::Ready(Some(Some(row))) => Some(row.clone()),
            _ => None,
        }
    } else {
        None
    };
    let evidence_detail_missing = evidence_detail_matches_kind
        && matches!(scoped_view((*got_evidence_detail).as_ref(), &scope_now), View::Ready(Some(None)));
    let evidence_detail_error = if evidence_detail_matches_kind {
        match scoped_view((*got_evidence_detail).as_ref(), &scope_now) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let evidence_detail_loading =
        evidence_detail_plan.read().is_some() && evidence_detail_read.pending();
    let load_evidence = {
        let kind_for_load = evidence_kind_now;
        let text_for_load = evidence_text_now.clone();
        let from_for_load = metric_from_now.clone();
        let to_for_load = metric_to_now.clone();
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let mut plan_for_load = evidence_search_plan;
        let mut hint_for_load = evidence_hint;
        let read_for_load = evidence_search_read;
        Callback::new(move |_: ()| {
            if !ready_for_load || !can_read_evidence(kind_for_load, purchases_for_load.as_ref()) {
                hint_for_load.set(Some(PACKAGE_TEXT.to_owned()));
                return;
            }
            let Some(planned) = plan_evidence_search(
                &plan_for_load.read().clone(),
                kind_for_load,
                purchases_for_load.as_ref(),
                &text_for_load,
                &from_for_load,
                &to_for_load,
                None,
            ) else {
                hint_for_load.set(Some(
                    if kind_for_load == ExecutiveMetricKind::Completions {
                        "Enter From and To dates (YYYY-MM-DD) with From before To, and keep the search to 100 characters."
                    } else {
                        "Keep the search to 100 characters."
                    }
                    .to_owned(),
                ));
                return;
            };
            hint_for_load.set(None);
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let load_more_evidence = {
        let kind_for_load = evidence_kind_now;
        let text_for_load = evidence_text_now.clone();
        let from_for_load = metric_from_now.clone();
        let to_for_load = metric_to_now.clone();
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let rows_for_load = evidence_rows_now.clone();
        let mut plan_for_load = evidence_search_plan;
        let mut hint_for_load = evidence_hint;
        let read_for_load = evidence_search_read;
        Callback::new(move |_: ()| {
            if !ready_for_load || !can_read_evidence(kind_for_load, purchases_for_load.as_ref()) {
                hint_for_load.set(Some(PACKAGE_TEXT.to_owned()));
                return;
            }
            let Some(cursor) = next_evidence_cursor(kind_for_load, &rows_for_load) else {
                return;
            };
            let Some(planned) = plan_evidence_search(
                &plan_for_load.read().clone(),
                kind_for_load,
                purchases_for_load.as_ref(),
                &text_for_load,
                &from_for_load,
                &to_for_load,
                Some(cursor),
            ) else {
                return;
            };
            hint_for_load.set(None);
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let load_evidence_detail = {
        let kind_for_load = evidence_kind_now;
        let id_for_load = evidence_id_now.clone();
        let from_for_load = metric_from_now.clone();
        let to_for_load = metric_to_now.clone();
        let purchases_for_load = shown_purchases.clone();
        let ready_for_load = purchases_ready;
        let mut plan_for_load = evidence_detail_plan;
        let mut hint_for_load = evidence_hint;
        let read_for_load = evidence_detail_read;
        Callback::new(move |_: ()| {
            if !ready_for_load || !can_read_evidence(kind_for_load, purchases_for_load.as_ref()) {
                hint_for_load.set(Some(PACKAGE_TEXT.to_owned()));
                return;
            }
            let Some(planned) = plan_evidence_detail(
                kind_for_load,
                purchases_for_load.as_ref(),
                &id_for_load,
                &from_for_load,
                &to_for_load,
            ) else {
                hint_for_load.set(Some(
                    if kind_for_load == ExecutiveMetricKind::Completions {
                        "Give one evidence id, and enter From and To dates (YYYY-MM-DD) with From before To."
                    } else {
                        "Give one evidence id."
                    }
                    .to_owned(),
                ));
                return;
            };
            hint_for_load.set(None);
            plan_for_load.set(Some(planned));
            let mut r = read_for_load;
            r.restart();
        })
    };
    let retry_evidence_search = Callback::new(move |_: ()| {
        let mut r = evidence_search_read;
        r.restart();
    });
    let retry_evidence_detail = Callback::new(move |_: ()| {
        let mut r = evidence_detail_read;
        r.restart();
    });
    let retry_completions = Callback::new(move |_: ()| {
        let mut r = completions_read;
        r.restart();
    });
    let retry_overdue = Callback::new(move |_: ()| {
        let mut r = overdue_read;
        r.restart();
    });
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Learn home", &holding_slug)}
            div { class: "lrn-controls",
                button {
                    class: if is_mine { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                    aria_pressed: if is_mine { "true" } else { "false" },
                    onclick: move |_| toggle.call(()),
                    "My learning only"
                }
                span { class: "lrn-muted", "{scope_text}" }
            }
            section { class: "lrn-tiles", aria_label: "Learn summary",
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "Courses" }
                    span { class: "lrn-tile-value", "{course_value}" }
                    span { class: "lrn-tile-caption", "{course_caption}" }
                }
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "Enrollments" }
                    span { class: "lrn-tile-value", "{assign_value}" }
                    span { class: "lrn-tile-caption", "{assign_caption}" }
                }
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "In progress" }
                    span { class: "lrn-tile-value", "{active_value}" }
                    span { class: "lrn-tile-caption", "{active_caption}" }
                }
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "Finished" }
                    span { class: "lrn-tile-value", "{done_value}" }
                    span { class: "lrn-tile-caption", "{done_caption}" }
                }
            }
            if let Some(value) = &progress {
                if value.total > 0 {
                    section { class: "lrn-card", aria_label: "Course progress",
                        h2 { class: "lrn-h2", "Course progress" }
                        {progress_bar(value)}
                    }
                }
            }
            if let Some(value) = &progress {
                if value.total > 0 {
                    section { class: "lrn-card", aria_label: "Next up",
                        h2 { class: "lrn-h2", "Next up" }
                        if upcoming.is_empty() {
                            if value.finished == value.total {
                                p { class: "lrn-muted", "All caught up — every enrollment shown here is finished." }
                            }
                            if value.finished != value.total {
                                p { class: "lrn-muted", "Nothing is waiting to start or finish right now." }
                            }
                        }
                        if !upcoming.is_empty() {
                            div { class: "lrn-rows",
                                div { class: "lrn-row lrn-row-static",
                                    span {
                                        span { class: "lrn-row-title", "{next_title}" }
                                        span { class: "lrn-row-sub", "{next_sub}" }
                                    }
                                    span { class: "lrn-row-amount", "{next_score}" }
                                }
                            }
                            if upcoming.len() > 1 {
                                p { class: "lrn-muted", "{queued_text}" }
                            }
                            p { class: "lrn-muted", "Viewing progress does not record anything. Record progress in Assignments when you start or finish a lesson." }
                        }
                    }
                }
            }
            if let Some(error) = &progress_error {
                section { class: "lrn-card", aria_label: "Course progress",
                    h2 { class: "lrn-h2", "Course progress" }
                    {fail_block(error, retry_assignments)}
                }
            }
            if let Some(error) = &course_error {
                section { class: "lrn-card", aria_label: "Courses",
                    h2 { class: "lrn-h2", "Courses" }
                    {fail_block(error, retry_courses)}
                }
            }
            section { class: "lrn-card", aria_label: "Learning activity",
                h2 { class: "lrn-h2", "Learning activity" }
                if let Some(error) = &purchases_error {
                    {fail_block(error, retry_purchases)}
                }
                p { class: "lrn-muted", "Completions and overdue required learning for this workspace, cut overall or by month, branch, department or status where available. Reading these figures records nothing." }
                h3 { class: "lrn-h3", "{completions_title}" }
                div { class: "lrn-controls", role: "group", aria_label: "Completions breakdown",
                    for breakdown in metric_breakdowns_for(ExecutiveMetricKind::Completions) {
                        button {
                            key: "{breakdown.wire()}",
                            class: if breakdown == completions_breakdown_now { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                            aria_pressed: if breakdown == completions_breakdown_now { "true" } else { "false" },
                            disabled: completions_loading || !purchases_ready || !completions_allowed,
                            onclick: move |_| completions_breakdown.set(breakdown),
                            "{breakdown_label(breakdown)}"
                        }
                    }
                }
                div { class: "lrn-form",
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-metric-from", "From" }
                        input {
                            id: "lrn-metric-from",
                            class: "lrn-input",
                            r#type: "text",
                            placeholder: "2026-01-01",
                            value: "{metric_from_now}",
                            oninput: move |event| metric_from.set(event.value()),
                        }
                    }
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-metric-to", "To" }
                        input {
                            id: "lrn-metric-to",
                            class: "lrn-input",
                            r#type: "text",
                            placeholder: "2026-04-01",
                            value: "{metric_to_now}",
                            oninput: move |event| metric_to.set(event.value()),
                        }
                    }
                }
                if let Some(hint) = &metric_hint_now {
                    p { class: "lrn-muted", role: "status", "{hint}" }
                }
                if purchases_ready && !completions_allowed {
                    p { class: "lrn-muted", role: "status", "{PACKAGE_TEXT}" }
                }
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: completions_loading || !purchases_ready || !completions_allowed,
                        onclick: move |_| load_completions.call(()),
                        if completions_loading { "Loading…" } else { "Load completions" }
                    }
                }
                if completions_loading {
                    p { class: "lrn-muted", role: "status", "Loading…" }
                }
                if let Some(error) = &completions_error {
                    {fail_block(error, retry_completions)}
                }
                if let Some(page) = &completions_page {
                    if page.rows.is_empty() {
                        p { class: "lrn-muted", "No completions in this range." }
                    }
                    for line in metric_lines(page) {
                        p { class: "lrn-muted", "{line}" }
                    }
                }
                h3 { class: "lrn-h3", "{overdue_title}" }
                div { class: "lrn-controls", role: "group", aria_label: "Overdue required learning breakdown",
                    for breakdown in metric_breakdowns_for(ExecutiveMetricKind::OverdueRequired) {
                        button {
                            key: "{breakdown.wire()}",
                            class: if breakdown == overdue_breakdown_now { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                            aria_pressed: if breakdown == overdue_breakdown_now { "true" } else { "false" },
                            disabled: overdue_loading || !purchases_ready || !overdue_allowed,
                            onclick: move |_| overdue_breakdown.set(breakdown),
                            "{breakdown_label(breakdown)}"
                        }
                    }
                }
                if purchases_ready && !overdue_allowed {
                    p { class: "lrn-muted", role: "status", "{PACKAGE_TEXT}" }
                }
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: overdue_loading || !purchases_ready || !overdue_allowed,
                        onclick: move |_| load_overdue.call(()),
                        if overdue_loading { "Loading…" } else { "Load overdue" }
                    }
                }
                if overdue_loading {
                    p { class: "lrn-muted", role: "status", "Loading…" }
                }
                if let Some(error) = &overdue_error {
                    {fail_block(error, retry_overdue)}
                }
                if let Some(page) = &overdue_page {
                    if page.rows.is_empty() {
                        p { class: "lrn-muted", "No overdue required learning." }
                    }
                    for line in metric_lines(page) {
                        p { class: "lrn-muted", "{line}" }
                    }
                }
                h3 { class: "lrn-h3", "Evidence drill-down" }
                p { class: "lrn-muted", "Open the underlying completion or overdue evidence behind the figures above. Completions evidence uses the From and To dates above. Reading evidence records nothing." }
                div { class: "lrn-controls", role: "group", aria_label: "Evidence kind",
                    button {
                        class: if evidence_kind_now == ExecutiveMetricKind::Completions { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                        aria_pressed: if evidence_kind_now == ExecutiveMetricKind::Completions { "true" } else { "false" },
                        disabled: evidence_search_loading || evidence_detail_loading || !purchases_ready,
                        onclick: move |_| evidence_kind.set(ExecutiveMetricKind::Completions),
                        "Completions"
                    }
                    button {
                        class: if evidence_kind_now == ExecutiveMetricKind::OverdueRequired { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                        aria_pressed: if evidence_kind_now == ExecutiveMetricKind::OverdueRequired { "true" } else { "false" },
                        disabled: evidence_search_loading || evidence_detail_loading || !purchases_ready,
                        onclick: move |_| evidence_kind.set(ExecutiveMetricKind::OverdueRequired),
                        "Overdue required learning"
                    }
                }
                div { class: "lrn-form",
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-evidence-query", "Search evidence" }
                        input {
                            id: "lrn-evidence-query",
                            class: "lrn-input",
                            r#type: "text",
                            placeholder: "Course title search",
                            value: "{evidence_text_now}",
                            oninput: move |event| evidence_text.set(event.value()),
                        }
                    }
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-evidence-id", "Evidence id" }
                        input {
                            id: "lrn-evidence-id",
                            class: "lrn-input",
                            r#type: "text",
                            placeholder: "Completion event or assignment id",
                            value: "{evidence_id_now}",
                            oninput: move |event| evidence_id.set(event.value()),
                        }
                    }
                }
                if let Some(hint) = &evidence_hint_now {
                    p { class: "lrn-muted", role: "status", "{hint}" }
                }
                if purchases_ready && !evidence_allowed_now {
                    p { class: "lrn-muted", role: "status", "{PACKAGE_TEXT}" }
                }
                div { class: "lrn-actions",
                    button {
                        class: "lrn-btn",
                        disabled: evidence_search_loading || !evidence_allowed_now,
                        onclick: move |_| load_evidence.call(()),
                        if evidence_search_loading { "Loading…" } else { "Load evidence" }
                    }
                    button {
                        class: "lrn-btn",
                        disabled: evidence_detail_loading || !evidence_allowed_now,
                        onclick: move |_| load_evidence_detail.call(()),
                        if evidence_detail_loading { "Loading…" } else { "View evidence" }
                    }
                    if evidence_next_cursor.is_some() {
                        button {
                            class: "lrn-btn",
                            disabled: evidence_search_loading || !evidence_allowed_now,
                            onclick: move |_| load_more_evidence.call(()),
                            "Load next page"
                        }
                    }
                }
                if evidence_search_loading || evidence_detail_loading {
                    p { class: "lrn-muted", role: "status", "Loading…" }
                }
                if let Some(error) = &evidence_search_error {
                    {fail_block(error, retry_evidence_search)}
                }
                if let Some(error) = &evidence_detail_error {
                    {fail_block(error, retry_evidence_detail)}
                }
                if evidence_search_loaded && evidence_rows_now.is_empty() {
                    p { class: "lrn-muted", "No matching evidence." }
                }
                for line in evidence_lines(&evidence_rows_now) {
                    p { class: "lrn-muted", "{line}" }
                }
                if evidence_detail_missing {
                    p { class: "lrn-muted", "No matching evidence for that id." }
                }
                if let Some(row) = &evidence_detail_row {
                    p { class: "lrn-muted", "{evidence_line(row)}" }
                }
            }
        }
    }
}
