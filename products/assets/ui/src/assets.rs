use std::collections::{BTreeMap};

use std::sync::Arc;

use dioxus::prelude::*;

use crate::AssetsPort;

use crate::port::{Asset, AssetDetailView, AssetEvent, AssetPage, AssetWorkspaceView, AssetsError, LIST_PAGE_SIZE, NodeOption, WorkPage};

use crate::custody::{AssignCustodyPanel, ConditionCustodyPanel, LinkCustodyPanel, RegisterCustodyPanel, RetireCustodyPanel, custody_assets, custody_counts, custody_detail_view, custody_history_rows, custody_row, pending_retirement_request, retirement_history_rows};

use crate::docs::{DocPanel};

use crate::financial::{finance_asset_href};

use crate::shared::{AssignPort, CSS, Custody, Row, View, discard_clears, distinct_texts, drawer_dirty, error_line, fail_block, guard_close, has_next_page, head, home_entry_block, home_work_retry_visible, join_bits, kept_drawer_pick, money, next_shown, pct_decode, pick_after_detail, port_scope, record_heading, record_unavailable, record_unavailable_block, same_pick, scheduled_text, shown_count, tile, view};

use crate::work::{MaintenanceWorkPanel, SupportIssuePanel, maintenance_reference_row};

pub fn asset_row(asset: &Asset) -> Row {
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.code, &asset.name]),
        sub: join_bits(&[&asset.category, &asset.state]),
        amount: money(asset.cost_minor, &asset.currency),
    }
}

pub fn asset_rows(page: &AssetPage) -> Vec<Row> {
    page.items.iter().map(asset_row).collect()
}

pub fn asset_pick_after_detail(
    picked: &Option<String>,
    detail: Option<&Result<Option<AssetDetailView>, AssetsError>>,
) -> Option<String> {
    pick_after_detail(picked, detail)
}

pub fn selected_asset_detail<'a>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<AssetDetailView>, AssetsError>>,
) -> Option<&'a AssetDetailView> {
    let want = asset_pick_after_detail(picked, detail)?;
    match detail {
        Some(Ok(Some(view))) if view.asset.id == want => Some(view),
        _ => None,
    }
}

pub fn asset_page_rows(page: &AssetPage, filter: Custody, shown: usize) -> Vec<Row> {
    let all: Vec<Row> = custody_assets(page, filter)
        .iter()
        .map(|asset| asset_row(*asset))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn asset_matches(asset: &Asset, term: &str, category: &str, status: &str) -> bool {
    crate::port::asset_matches_query(
        asset,
        &crate::port::AssetQuery {
            term: term.to_owned(),
            category: category.to_owned(),
            status: status.to_owned(),
            unit: String::new(),
        },
    )
}

pub fn register_assets<'a>(
    page: &'a AssetPage,
    filter: Custody,
    term: &str,
    category: &str,
    status: &str,
) -> Vec<&'a Asset> {
    custody_assets(page, filter)
        .into_iter()
        .filter(|asset| asset_matches(asset, term, category, status))
        .collect()
}

pub fn register_categories(page: &AssetPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|asset| asset.category.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn register_statuses(page: &AssetPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|asset| asset.state.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn asset_page_rows_filtered(
    page: &AssetPage,
    filter: Custody,
    term: &str,
    category: &str,
    status: &str,
    shown: usize,
) -> Vec<Row> {
    let all: Vec<Row> = register_assets(page, filter, term, category, status)
        .iter()
        .map(|asset| asset_row(*asset))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn register_filter_from_query(query: &str) -> (crate::port::AssetQuery, String) {
    let mut term: Option<String> = None;
    let mut category: Option<String> = None;
    let mut status: Option<String> = None;
    let mut unit: Option<String> = None;
    let text = query.split('#').next().unwrap_or("");
    let text = text.strip_prefix('?').unwrap_or(text);
    for part in text.split('&') {
        if part.is_empty() {
            continue;
        }
        let (key, value) = match part.split_once('=') {
            Some((key, value)) => (key, value),
            None => (part, ""),
        };
        let slot = match pct_decode(key).as_str() {
            "q" => &mut term,
            "category" => &mut category,
            "status" => &mut status,
            "unit" => &mut unit,
            _ => continue,
        };
        if slot.is_none() {
            *slot = Some(pct_decode(value));
        }
    }
    let unit = unit.unwrap_or_default();
    (
        crate::port::AssetQuery {
            term: term.unwrap_or_default(),
            category: category.unwrap_or_default(),
            status: status.unwrap_or_default(),
            unit: unit.clone(),
        },
        unit,
    )
}

pub fn register_unit_known(unit: &str, nodes: &[NodeOption]) -> bool {
    let unit = unit.trim();
    unit.is_empty()
        || nodes.iter().any(|node| {
            node.id.trim() == unit
                && matches!(
                    node.kind.trim(),
                    "branch" | "headquarters" | "department"
                )
        })
}

pub fn register_unit_options(nodes: &[NodeOption]) -> Vec<NodeOption> {
    let mut out: Vec<NodeOption> = Vec::new();
    for node in nodes {
        let id = node.id.trim();
        if id.is_empty()
            || !matches!(
                node.kind.trim(),
                "branch" | "headquarters" | "department"
            )
        {
            continue;
        }
        if out.iter().any(|seen| seen.id.trim() == id) {
            continue;
        }
        out.push(NodeOption {
            id: id.to_owned(),
            kind: node.kind.trim().to_owned(),
            display_name: node.display_name.clone(),
            branch_id: node.branch_id.clone(),
        });
    }
    out
}

pub fn register_unit_label(node: &NodeOption) -> String {
    let name = node.display_name.trim();
    if name.is_empty() {
        node.id.trim().to_owned()
    } else {
        name.to_owned()
    }
}

pub fn register_workspace_categories(view: &AssetWorkspaceView) -> Vec<String> {
    register_categories(&AssetPage {
        items: view.items.clone(),
    })
}

pub fn register_workspace_statuses(view: &AssetWorkspaceView) -> Vec<String> {
    register_statuses(&AssetPage {
        items: view.items.clone(),
    })
}

pub fn register_facet_union(workspace_values: &[String], page_values: &[String]) -> Vec<String> {
    let mut out = workspace_values.to_vec();
    for value in page_values {
        if !out.contains(value) {
            out.push(value.clone());
        }
    }
    out
}

pub fn register_server_query(
    term: &str,
    category: &str,
    status: &str,
    unit: &str,
) -> crate::port::AssetQuery {
    crate::port::AssetQuery {
        term: term.to_owned(),
        category: category.to_owned(),
        status: status.to_owned(),
        unit: unit.trim().to_owned(),
    }
}

pub fn register_cleared_query() -> crate::port::AssetQuery {
    crate::port::AssetQuery::default()
}

pub fn asset_event_row(event: &AssetEvent) -> Row {
    let custodian = match event.custodian_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => format!("Custodian {id}"),
        _ => String::new(),
    };
    Row {
        id: event.id.clone(),
        title: format!("Version {} · {}", event.version, event.action),
        sub: join_bits(&[
            &event.reason,
            &event.condition,
            &event.lifecycle_status,
            event.placement.as_deref().unwrap_or(""),
            &custodian,
        ]),
        amount: String::new(),
    }
}

fn asset_detail_view(view: &AssetDetailView, holding_slug: &str) -> Element {
    let asset = &view.asset;
    let finance_href = view
        .linked_finance
        .as_ref()
        .and_then(|finance| finance_asset_href(holding_slug, &finance.id));
    let maintenance_rows: Vec<Row> = view
        .maintenance
        .iter()
        .map(maintenance_reference_row)
        .collect();
    let history_rows: Vec<Row> = view.history.iter().map(asset_event_row).collect();
    let custody_rows: Vec<Row> = custody_history_rows(view);
    let retirement_rows: Vec<Row> = retirement_history_rows(view);
    let pending_request = pending_retirement_request(view);
    let pending_by = pending_request
        .map(|event| event.actor_id.trim())
        .filter(|actor| !actor.is_empty())
        .unwrap_or("Not recorded");
    let pending_at = pending_request
        .filter(|event| event.created_at > 0)
        .map(|event| scheduled_text(Some(event.created_at)))
        .unwrap_or_else(|| "Not recorded".to_owned());
    let pending_reason = pending_request
        .map(|event| event.reason.trim())
        .filter(|reason| !reason.is_empty())
        .unwrap_or("Not recorded");
    let request_count = view
        .history
        .iter()
        .filter(|event| event.action == "retire-request")
        .count();
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Code" } dd { "{asset.code}" } }
                div { class: "ast-field", dt { "Name" } dd { "{asset.name}" } }
                div { class: "ast-field", dt { "Category" } dd { "{asset.category}" } }
                div { class: "ast-field", dt { "Condition" } dd { "{asset.condition}" } }
                div { class: "ast-field", dt { "Cost" } dd { "{money(asset.cost_minor, &asset.currency)}" } }
            }
            {custody_detail_view(view)}
            if let Some(finance) = &view.linked_finance {
                div { class: "ast-custody", aria_label: "Finance recognition",
                    h3 { class: "ast-h3", "Finance recognition" }
                    dl { class: "ast-fields",
                        div { class: "ast-field", dt { "Asset number" } dd {
                            if let Some(href) = &finance_href {
                                a { href: "{href}", "{finance.asset_number}" }
                            } else {
                                "{finance.asset_number}"
                            }
                        } }
                        div { class: "ast-field", dt { "Status" } dd { "{finance.status}" } }
                        div { class: "ast-field", dt { "Cost" } dd { "{money(finance.cost_minor, &finance.currency)}" } }
                        div { class: "ast-field", dt { "Accumulated depreciation" } dd { "{finance.accumulated_depreciation_minor.map(|value| money(value, &finance.currency)).unwrap_or_else(|| \"Not recorded\".to_owned())}" } }
                    }
                    p { class: "ast-muted", "Acquisition cost and depreciation are recorded in the linked Finance asset." }
                }
            }
            h3 { class: "ast-h3", "Custody history" }
            if custody_rows.is_empty() {
                p { class: "ast-muted", "No custody assignments yet." }
            }
            div { class: "ast-rows",
                for row in custody_rows {
                    div { key: "custody-event-{row.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            h3 { class: "ast-h3", "Maintenance history" }
            if maintenance_rows.is_empty() {
                p { class: "ast-muted", "No maintenance work." }
            }
            div { class: "ast-rows",
                for row in maintenance_rows {
                    div { key: "maintenance-{row.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            h3 { class: "ast-h3", "Immutable asset history" }
            if history_rows.is_empty() {
                p { class: "ast-muted", "No history yet." }
            }
            div { class: "ast-rows",
                for row in history_rows {
                    div { key: "asset-event-{row.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            if !retirement_rows.is_empty() {
                h3 { class: "ast-h3", "Retirement review" }
                if pending_request.is_some() {
                    dl { class: "ast-fields",
                        div { class: "ast-field", dt { "Requested by" } dd { "{pending_by}" } }
                        div { class: "ast-field", dt { "Requested at" } dd { "{pending_at}" } }
                        div { class: "ast-field", dt { "Reason" } dd { "{pending_reason}" } }
                        div { class: "ast-field", dt { "Requests" } dd { "{request_count}" } }
                    }
                }
                div { class: "ast-rows",
                    for row in retirement_rows {
                        div { key: "retirement-event-{row.id}", class: "ast-row",
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetsHome(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        AssetsHomeBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
        }
    }
}

#[component]
fn AssetsHomeBodyView(port: AssignPort, holding_slug: String) -> Element {
    AssetsHomeBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn AssetsHomeBody(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let assets = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_assets().await }
    });
    let work = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_work().await }
    });
    let workspace = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.get_workspace().await }
    });
    let register_port = port.clone();
    let detail_port = port.clone();
    let mut picked = use_signal(|| None::<String>);
    let mut dirty_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_close = use_signal(|| None::<Option<String>>);
    let board = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_asset_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut a = assets;
        a.restart();
        let mut w = work;
        w.restart();
        let mut s = workspace;
        s.restart();
        let mut b = board;
        b.restart();
    }
    let got_assets = assets.read();
    let (ast_value, ast_caption) = tile(view((*got_assets).as_ref()), |page: &AssetPage| {
        (page.items.len(), false)
    });
    let (cus_value, cus_caption) = match view((*got_assets).as_ref()) {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (_, unnamed_count) = custody_counts(page);
            (
                custody_counts(page).0.to_string(),
                format!("{unnamed_count} with no custodian named"),
            )
        }
    };
    let got_work = work.read();
    let (wrk_value, wrk_caption) = tile(view((*got_work).as_ref()), |page: &WorkPage| {
        (page.items.len(), false)
    });
    let work_retry_visible = home_work_retry_visible(&*got_work);
    let (named_rows, unnamed_rows, board_waiting, board_error) = match view((*got_assets).as_ref())
    {
        View::Ready(page) => (
            custody_assets(page, Custody::Named)
                .iter()
                .map(|asset| custody_row(*asset))
                .collect::<Vec<Row>>(),
            custody_assets(page, Custody::Unnamed)
                .iter()
                .map(|asset| custody_row(*asset))
                .collect::<Vec<Row>>(),
            false,
            None,
        ),
        View::Fail(error) => (Vec::new(), Vec::new(), false, Some(error.clone())),
        View::Wait => (Vec::new(), Vec::new(), true, None),
    };
    let got_board = board.read();
    let want = asset_pick_after_detail(&picked.read().clone(), (*got_board).as_ref());
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = board.read();
        let settled = asset_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut panels = dirty_panels;
            panels.write().clear();
            let mut pending = pending_close;
            pending.set(None);
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let retry_board = Callback::new(move |_: ()| {
        let mut r = board;
        r.restart();
    });
    let retry_assets = Callback::new(move |_: ()| {
        let mut r = assets;
        r.restart();
    });
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let retry_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
    });
    let refresh_home = Callback::new(move |_: ()| {
        let mut a = assets;
        a.restart();
        let mut b = board;
        b.restart();
        let mut w = work;
        w.restart();
        let mut s = workspace;
        s.restart();
    });
    let request_close = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&dirty_panels.read().clone()), target.clone())
        {
            pending_close.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_editing = Callback::new(move |_: ()| {
        pending_close.set(None);
    });
    let discard_close = Callback::new(move |_: ()| {
        let target = pending_close.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_close.set(None);
        if discard_clears(&current, &target) {
            dirty_panels.write().clear();
        }
    });
    let pending_now = pending_close.read().clone();
    if let Some(error) = home_entry_block(
        (*got_assets).as_ref(),
        (*got_work).as_ref(),
        (*got_workspace).as_ref(),
    ) {
        return rsx! {
            div { class: "ast-root",
                style { "{CSS}" }
                {head("Assets home", &holding_slug)}
                section { class: "ast-card", aria_label: "Assets home",
                    {fail_block(&error, refresh_home)}
                }
            }
        };
    }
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
                    span { class: "ast-tile-label", "Custody" }
                    span { class: "ast-tile-value", "{cus_value}" }
                    span { class: "ast-tile-caption", "{cus_caption}" }
                }
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Maintenance work" }
                    span { class: "ast-tile-value", "{wrk_value}" }
                    span { class: "ast-tile-caption", "{wrk_caption}" }
                    if work_retry_visible {
                        button {
                            class: "ast-btn ast-btn-ghost",
                            onclick: move |_| retry_work.call(()),
                            "Try again"
                        }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Custody board",
                h2 { class: "ast-h2", "Custody board" }
                if board_waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &board_error {
                    {fail_block(error, retry_assets)}
                }
                if !board_waiting && board_error.is_none() {
                    p { class: "ast-muted", "Assets with no custodian named need assignment follow-up. Open one to review its record and follow up custody. Your permission is checked again when an action is recorded." }
                    h3 { class: "ast-h3", "No custodian named" }
                    if unnamed_rows.is_empty() {
                        p { class: "ast-muted", "None — every listed asset names a custodian." }
                    }
                    div { class: "ast-rows",
                        for row in unnamed_rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| request_close.call(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    h3 { class: "ast-h3", "Custodian named" }
                    if named_rows.is_empty() {
                        p { class: "ast-muted", "None yet — no listed asset names a custodian." }
                    }
                    div { class: "ast-rows",
                        for row in named_rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| request_close.call(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    if *scope_denied.read() {
                        {record_unavailable_block()}
                    }
                    if let Some(target) = &pending_now {
                        div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                            p { class: "ast-muted",
                                if target.is_some() {
                                    "You have unsaved changes in this record. Leaving it will discard them."
                                } else {
                                    "You have unsaved changes in this record. Closing it will discard them."
                                }
                            }
                            div { class: "ast-form-actions",
                                button {
                                    class: "ast-btn",
                                    r#type: "button",
                                    onclick: move |_| keep_editing.call(()),
                                    "Keep editing"
                                }
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| discard_close.call(()),
                                    "Discard changes"
                                }
                            }
                        }
                    }
                    if let Some(_id) = &want {
                        match view((*got_board).as_ref()) {
                            View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                            View::Fail(error) => {
                                if record_unavailable(error) {
                                    record_unavailable_block()
                                } else {
                                    fail_block(error, retry_board)
                                }
                            },
                            View::Ready(Some(detail)) if selected_asset_detail(&want, (*got_board).as_ref()).is_some() => rsx! {
                                {asset_detail_view(detail, &holding_slug)}
                                SupportIssuePanel {
                                    key: "home-support-issue-{detail.asset.id}-v{detail.version}",
                                    port: AssignPort(detail_port.clone()),
                                    holding_slug: holding_slug.clone(),
                                    asset_id: detail.asset.id.clone(),
                                    version: detail.version,
                                }
                                AssignCustodyPanel {
                                    key: "home-assign-{detail.asset.id}",
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("assign") != Some(&value) {
                                            panels.write().insert("assign".to_owned(), value);
                                        }
                                    }),
                                }
                                ConditionCustodyPanel {
                                    key: "home-condition-{detail.asset.id}",
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("condition") != Some(&value) {
                                            panels.write().insert("condition".to_owned(), value);
                                        }
                                    }),
                                }
                                LinkCustodyPanel {
                                    key: "home-link-{detail.asset.id}",
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("link") != Some(&value) {
                                            panels.write().insert("link".to_owned(), value);
                                        }
                                    }),
                                }
                                RetireCustodyPanel {
                                    key: "home-retire-request-{detail.asset.id}",
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    approve: false,
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("retire-request") != Some(&value) {
                                            panels.write().insert("retire-request".to_owned(), value);
                                        }
                                    }),
                                }
                                if detail.asset.state == "retirement_pending" {
                                    RetireCustodyPanel {
                                        key: "home-retire-approve-{detail.asset.id}",
                                        port: AssignPort(detail_port.clone()),
                                        view: detail.clone(),
                                        approve: true,
                                        on_saved: refresh_home,
                                        on_dirty: Callback::new(move |value: bool| {
                                            let mut panels = dirty_panels;
                                            if panels.read().get("retire-approve") != Some(&value) {
                                                panels.write().insert("retire-approve".to_owned(), value);
                                            }
                                        }),
                                    }
                                }
                                MaintenanceWorkPanel {
                                    key: "home-maintenance-work-{detail.asset.id}",
                                    holding_slug: holding_slug.clone(),
                                    port: AssignPort(detail_port.clone()),
                                    view: detail.clone(),
                                    on_saved: refresh_home,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("maintenance") != Some(&value) {
                                            panels.write().insert("maintenance".to_owned(), value);
                                        }
                                    }),
                                }
                                DocPanel {
                                    key: "home-asset-docs-{detail.asset.id}-v{detail.version}",
                                    port: AssignPort(detail_port.clone()),
                                    target_type: "asset".to_owned(),
                                    target_id: detail.asset.id.clone(),
                                    version: detail.version,
                                    editable: detail.can_create && detail.register_settle_existing != Some(false),
                                    title: "Asset photos and documents".to_owned(),
                                    work: false,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("docs") != Some(&value) {
                                            panels.write().insert("docs".to_owned(), value);
                                        }
                                    }),
                                }
                            },
                            View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                            View::Ready(None) => record_unavailable_block(),
                        }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Register asset",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        RegisterCustodyPanel {
                            port: AssignPort(register_port.clone()),
                            view: workspace.clone(),
                            prefix: "home",
                            on_saved: refresh_home,
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    AssetListInitial(port, holding_slug, String::new())
}

pub fn AssetListInitial(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    initial_query: String,
) -> Element {
    let scope = port_scope(&holding_slug, &port, &format!("initial:{initial_query}"));
    let (initial, initial_unit) = register_filter_from_query(&initial_query);
    rsx! {
        AssetListBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            initial,
            initial_unit,
        }
    }
}

#[component]
fn AssetListBodyView(
    port: AssignPort,
    holding_slug: String,
    initial: crate::port::AssetQuery,
    initial_unit: String,
) -> Element {
    AssetListBody(port.0, holding_slug, initial, initial_unit)
}

#[allow(non_snake_case)]
fn AssetListBody(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    initial: crate::port::AssetQuery,
    initial_unit: String,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut term = use_signal(|| initial.term.clone());
    let mut category = use_signal(|| initial.category.clone());
    let mut status = use_signal(|| initial.status.clone());
    let mut unit = use_signal(|| initial_unit.clone());
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let term_now = term.read().clone();
            let category_now = category.read().clone();
            let status_now = status.read().clone();
            let unit_now = unit.read().clone();
            let query = register_server_query(&term_now, &category_now, &status_now, &unit_now);
            p.list_assets_filtered(&query).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut dirty_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_close = use_signal(|| None::<Option<String>>);
    let mut filter = use_signal(|| Custody::All);
    let mut shown = use_signal(|| LIST_PAGE_SIZE);
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_asset_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let assign_port = port.clone();
    let workspace = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.get_workspace().await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    }
    let got = list.read();
    let want_filter = *filter.read();
    let shown_now = *shown.read();
    let term_now = term.read().clone();
    let category_now = category.read().clone();
    let status_now = status.read().clone();
    let unit_now = unit.read().clone();
    let got_workspace = workspace.read();
    let (workspace_categories, workspace_statuses, unit_options) =
        match view((*got_workspace).as_ref()) {
            View::Ready(ws) => (
                register_workspace_categories(ws),
                register_workspace_statuses(ws),
                register_unit_options(&ws.nodes),
            ),
            _ => (Vec::new(), Vec::new(), Vec::new()),
        };
    let (rows, filtered_total, list_error, counts, categories, statuses) =
        match view((*got).as_ref()) {
            View::Ready(page) => (
                asset_page_rows_filtered(
                    page,
                    want_filter,
                    &term_now,
                    &category_now,
                    &status_now,
                    shown_now,
                ),
                register_assets(page, want_filter, &term_now, &category_now, &status_now).len(),
                None,
                (page.items.len(), custody_counts(page)),
                register_facet_union(&workspace_categories, &register_categories(page)),
                register_facet_union(&workspace_statuses, &register_statuses(page)),
            ),
            View::Fail(error) => (
                Vec::new(),
                0,
                Some(error.clone()),
                (0, (0, 0)),
                workspace_categories,
                workspace_statuses,
            ),
            View::Wait => (Vec::new(), 0, None, (0, (0, 0)), Vec::new(), Vec::new()),
        };
    let visible = shown_count(filtered_total, shown_now);
    let (total, (named_count, unnamed_count)) = counts;
    let query_active = !term_now.trim().is_empty()
        || !category_now.trim().is_empty()
        || !status_now.trim().is_empty()
        || !unit_now.trim().is_empty();
    let waiting = (*got).is_none();
    let ready = matches!(view((*got).as_ref()), View::Ready(_));
    let got_record = record.read();
    let picked_now = picked.read().clone();
    let detail_confirms = match (*got_record).as_ref() {
        Some(Ok(Some(detail))) => picked_now.as_ref() == Some(&detail.asset.id),
        _ => false,
    };
    let want = asset_pick_after_detail(
        &kept_drawer_pick(
            &picked_now,
            &rows,
            ready,
            drawer_dirty(&dirty_panels.read().clone()),
            detail_confirms,
        ),
        (*got_record).as_ref(),
    );
    let heading = record_heading(
        "Asset",
        want.as_deref().unwrap_or_default(),
        selected_asset_detail(&want, (*got_record).as_ref()).is_some(),
    );
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = record.read();
        let settled = asset_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut panels = dirty_panels;
            panels.write().clear();
            let mut pending = pending_close;
            pending.set(None);
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_register = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    });
    let request_close = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&dirty_panels.read().clone()), target.clone())
        {
            pending_close.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_editing = Callback::new(move |_: ()| {
        pending_close.set(None);
    });
    let discard_close = Callback::new(move |_: ()| {
        let target = pending_close.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_close.set(None);
        if discard_clears(&current, &target) {
            dirty_panels.write().clear();
        }
    });
    let pending_now = pending_close.read().clone();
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
                if !waiting && list_error.is_none() {
                    div { class: "ast-chips", aria_label: "Custody filter",
                        button {
                            class: if want_filter == Custody::All { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::All { "true" } else { "false" },
                            onclick: move |_| {
                                filter.set(Custody::All);
                                shown.set(LIST_PAGE_SIZE);
                            },
                            "All · {total}"
                        }
                        button {
                            class: if want_filter == Custody::Named { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::Named { "true" } else { "false" },
                            onclick: move |_| {
                                filter.set(Custody::Named);
                                shown.set(LIST_PAGE_SIZE);
                            },
                            "Custodian named · {named_count}"
                        }
                        button {
                            class: if want_filter == Custody::Unnamed { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::Unnamed { "true" } else { "false" },
                            onclick: move |_| {
                                filter.set(Custody::Unnamed);
                                shown.set(LIST_PAGE_SIZE);
                            },
                            "No custodian named · {unnamed_count}"
                        }
                    }
                }
                if !waiting && (total > 0 || query_active) {
                    label { class: "ast-form-label", r#for: "ast-register-search",
                        "Search register"
                        input {
                            id: "ast-register-search",
                            class: "ast-input",
                            value: "{term_now}",
                            oninput: move |event| {
                                term.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-register-category",
                        "Category"
                        select {
                            id: "ast-register-category",
                            class: "ast-input",
                            value: "{category_now}",
                            onchange: move |event| {
                                category.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All categories" }
                            if !category_now.is_empty() && !categories.contains(&category_now) {
                                option { value: "{category_now}", "{category_now}" }
                            }
                            for option in categories.clone() {
                                option { key: "cat-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-register-status",
                        "Status"
                        select {
                            id: "ast-register-status",
                            class: "ast-input",
                            value: "{status_now}",
                            onchange: move |event| {
                                status.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All statuses" }
                            if !status_now.is_empty() && !statuses.contains(&status_now) {
                                option { value: "{status_now}", "{status_now}" }
                            }
                            for option in statuses.clone() {
                                option { key: "sts-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-register-unit",
                        "Organization"
                        select {
                            id: "ast-register-unit",
                            class: "ast-input",
                            value: "{unit_now}",
                            onchange: move |event| {
                                unit.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All organizations" }
                            if !unit_now.is_empty()
                                && !unit_options.iter().any(|node| node.id == unit_now)
                            {
                                option { value: "{unit_now}", "{unit_now}" }
                            }
                            for node in unit_options.clone() {
                                option { key: "unit-{node.id}", value: "{node.id}", "{register_unit_label(&node)}" }
                            }
                        }
                    }
                    if query_active {
                        button {
                            class: "ast-btn ast-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                let cleared = register_cleared_query();
                                term.set(cleared.term);
                                category.set(cleared.category);
                                status.set(cleared.status);
                                unit.set(cleared.unit);
                                shown.set(LIST_PAGE_SIZE);
                            },
                            "Clear filters"
                        }
                    }
                }
                if !waiting && list_error.is_none() && total == 0 && !query_active {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No assets yet" }
                        p { class: "ast-muted", "Registered assets will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && (total > 0 || query_active) && filtered_total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No assets match these filters" }
                        p { class: "ast-muted", "Try another search or filter." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| request_close.call(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && has_next_page(filtered_total, shown_now) {
                    div { class: "ast-more",
                        button {
                            class: "ast-btn ast-btn-ghost",
                            onclick: move |_| {
                                let next = next_shown(filtered_total, *shown.read());
                                shown.set(next);
                            },
                            "Load next page"
                        }
                        p { class: "ast-muted", "Showing {visible} of {filtered_total}" }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Register asset",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        RegisterCustodyPanel {
                            port: AssignPort(assign_port.clone()),
                            view: workspace.clone(),
                            prefix: "list",
                            on_saved: refresh_register,
                        }
                    },
                }
            }
            if *scope_denied.read() {
                {record_unavailable_block()}
            }
            if let Some(_id) = &want {
                section { class: "ast-card", aria_label: "Asset record",
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| request_close.call(None),
                            "Clear"
                        }
                    }
                    if let Some(target) = &pending_now {
                        div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                            p { class: "ast-muted",
                                if target.is_some() {
                                    "You have unsaved changes in this record. Leaving it will discard them. Your filters stay as they are."
                                } else {
                                    "You have unsaved changes in this record. Closing it will discard them. Your filters stay as they are."
                                }
                            }
                            div { class: "ast-form-actions",
                                button {
                                    class: "ast-btn",
                                    r#type: "button",
                                    onclick: move |_| keep_editing.call(()),
                                    "Keep editing"
                                }
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| discard_close.call(()),
                                    "Discard changes"
                                }
                            }
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                fail_block(error, retry_record)
                            }
                        },
                        View::Ready(Some(detail)) if selected_asset_detail(&want, (*got_record).as_ref()).is_some() => rsx! {
                            {asset_detail_view(detail, &holding_slug)}
                            AssignCustodyPanel {
                                key: "assign-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("assign") != Some(&value) {
                                        panels.write().insert("assign".to_owned(), value);
                                    }
                                }),
                            }
                            ConditionCustodyPanel {
                                key: "condition-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("condition") != Some(&value) {
                                        panels.write().insert("condition".to_owned(), value);
                                    }
                                }),
                            }
                            LinkCustodyPanel {
                                key: "link-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("link") != Some(&value) {
                                        panels.write().insert("link".to_owned(), value);
                                    }
                                }),
                            }
                            RetireCustodyPanel {
                                key: "retire-request-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                approve: false,
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("retire-request") != Some(&value) {
                                        panels.write().insert("retire-request".to_owned(), value);
                                    }
                                }),
                            }
                            if detail.asset.state == "retirement_pending" {
                                RetireCustodyPanel {
                                    key: "retire-approve-{detail.asset.id}",
                                    port: AssignPort(assign_port.clone()),
                                    view: detail.clone(),
                                    approve: true,
                                    on_saved: refresh_record,
                                    on_dirty: Callback::new(move |value: bool| {
                                        let mut panels = dirty_panels;
                                        if panels.read().get("retire-approve") != Some(&value) {
                                            panels.write().insert("retire-approve".to_owned(), value);
                                        }
                                    }),
                                }
                            }
                            MaintenanceWorkPanel {
                                key: "maintenance-work-{detail.asset.id}",
                                holding_slug: holding_slug.clone(),
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("maintenance") != Some(&value) {
                                        panels.write().insert("maintenance".to_owned(), value);
                                    }
                                }),
                            }
                            DocPanel {
                                key: "asset-docs-{detail.asset.id}-v{detail.version}",
                                port: AssignPort(assign_port.clone()),
                                target_type: "asset".to_owned(),
                                target_id: detail.asset.id.clone(),
                                version: detail.version,
                                editable: detail.can_create && detail.register_settle_existing != Some(false),
                                title: "Asset photos and documents".to_owned(),
                                work: false,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("docs") != Some(&value) {
                                        panels.write().insert("docs".to_owned(), value);
                                    }
                                }),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => record_unavailable_block(),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetRecord(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        AssetRecordBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            id,
        }
    }
}

#[component]
fn AssetRecordBodyView(port: AssignPort, holding_slug: String, id: String) -> Element {
    AssetRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn AssetRecordBody(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = id.clone();
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_asset_detail(&want).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut r = record;
        r.restart();
    }
    let assign_port = port.clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let heading = record_heading(
        "Asset",
        &id,
        selected_asset_detail(&Some(id.clone()), (*got).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Asset", &holding_slug)}
            section { class: "ast-card", aria_label: "Asset record",
                h2 { class: "ast-h2", "{heading}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            fail_block(error, retry)
                        }
                    },
                    View::Ready(Some(detail)) if selected_asset_detail(&Some(id.clone()), (*got).as_ref()).is_some() => rsx! {
                        {asset_detail_view(detail, &holding_slug)}
                        SupportIssuePanel {
                            key: "support-issue-{detail.asset.id}-v{detail.version}",
                            port: AssignPort(assign_port.clone()),
                            holding_slug: holding_slug.clone(),
                            asset_id: detail.asset.id.clone(),
                            version: detail.version,
                        }
                        AssignCustodyPanel {
                            key: "assign-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        ConditionCustodyPanel {
                            key: "condition-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        LinkCustodyPanel {
                            key: "link-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        RetireCustodyPanel {
                            key: "retire-request-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            approve: false,
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        if detail.asset.state == "retirement_pending" {
                            RetireCustodyPanel {
                                key: "retire-approve-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                approve: true,
                                on_saved: refresh_record,
                                on_dirty: Callback::new(|_: bool| {}),
                            }
                        }
                        MaintenanceWorkPanel {
                            key: "maintenance-work-{detail.asset.id}",
                            holding_slug: holding_slug.clone(),
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        DocPanel {
                            key: "asset-docs-{detail.asset.id}-v{detail.version}",
                            port: AssignPort(assign_port.clone()),
                            target_type: "asset".to_owned(),
                            target_id: detail.asset.id.clone(),
                            version: detail.version,
                            editable: detail.can_create && detail.register_settle_existing != Some(false),
                            title: "Asset photos and documents".to_owned(),
                            work: false,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                    },
                    View::Ready(Some(_)) => record_unavailable_block(),
                    View::Ready(None) => rsx! {
                        div { class: "ast-empty", role: "status",
                            p { class: "ast-empty-title", "Asset not found in this workspace" }
                            p { class: "ast-muted", "It may belong to another workspace, or it may no longer exist." }
                        }
                    },
                }
            }
        }
    }
}
