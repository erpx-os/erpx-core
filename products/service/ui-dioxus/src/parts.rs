use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{InitialCountWorkspace, PartsAccount, PartsChart, PartsMapping, PartsPrerequisites, PartsReceipt, PartsSetup, PrereqAccountReceipt, PrereqChartReceipt, PrereqPeriod, PrereqPeriodReceipt, PrereqRate, PrereqRateReceipt, SalesIdentity, ServiceError, ServicePort};
use crate::shared::{Row, SvcPort, View, error_line, fail_block, job_reload, retryable, scope_key, view};
use crate::initial::{stock_product_open, stock_warehouse_open};
use crate::issue::{intent_key};

pub const PARTS_ROLES: [(&str, &str, &str); 9] = [
    ("Receivables", "asset", "receivable"),
    ("Payables", "liability", "payable"),
    ("Revenue", "revenue", "none"),
    ("Inventory", "asset", "none"),
    ("Receipt clearing", "liability", "none"),
    ("Cost of goods sold", "expense", "none"),
    ("Input tax", "asset", "none"),
    ("Output tax", "liability", "none"),
    ("Bank", "asset", "bank"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupDraft {
    pub expected_version: i64,
    pub context_key: String,
    pub mapping: PartsMapping,
    pub reason: String,
    pub sales_defaults: Option<SalesIdentity>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingDraft {
    pub expected_version: i64,
    pub context_key: String,
    pub reason: String,
    pub key: String,
}

pub fn parts_replay_held(
    held: Option<&PartsWant>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    let held_key = match held {
        Some(PartsWant::Configure(draft)) => Some(draft.context_key.as_str()),
        Some(PartsWant::Confirm(draft)) => Some(draft.context_key.as_str()),
        None => None,
    };
    held_key.is_some_and(|held| held == context_key) && error.is_some_and(retryable)
}

pub fn account_choices(
    setup: &PartsSetup,
    chart_id: &str,
    currency: &str,
    category: &str,
    control_kind: &str,
) -> Vec<PartsAccount> {
    let wanted = currency.trim().to_uppercase();
    let base = setup
        .charts
        .iter()
        .find(|chart| chart.id == chart_id)
        .map(|chart| chart.base_currency.as_str());
    setup
        .accounts
        .iter()
        .filter(|account| account.chart_id == chart_id)
        .filter(|account| account.category == category)
        .filter(|account| account.control_kind == control_kind)
        .filter(|account| account.currency == wanted || Some(account.currency.as_str()) == base)
        .cloned()
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn parts_draft_ok(
    setup: &PartsSetup,
    chart_id: &str,
    currency: &str,
    accounts: &[String],
    reason: &str,
) -> bool {
    if accounts.len() != 9
        || !setup.charts.iter().any(|chart| chart.id == chart_id)
        || !(3..=1000).contains(&reason.trim().encode_utf16().count())
    {
        return false;
    }
    let wanted = currency.trim().to_uppercase();
    if wanted.len() != 3 || !wanted.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return false;
    }
    accounts.iter().enumerate().all(|(index, picked)| {
        let (_, category, control) = PARTS_ROLES[index];
        account_choices(setup, chart_id, &wanted, category, control)
            .iter()
            .any(|account| &account.id == picked)
    })
}

pub fn existing_draft_ok(reason: &str) -> bool {
    (3..=1000).contains(&reason.trim().encode_utf16().count())
}

pub fn parts_configure_open(setup: &PartsSetup) -> bool {
    setup.available
        && setup.can_configure
        && setup.configured == Some(false)
        && setup
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn parts_confirm_open(setup: &PartsSetup) -> bool {
    setup.available
        && setup.can_confirm_existing
        && setup.configured == Some(true)
        && !setup.source_ready
        && setup
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn parts_account_label(setup: &PartsSetup, id: &str) -> String {
    setup
        .accounts
        .iter()
        .find(|account| account.id == id)
        .map(|account| account.name.clone())
        .unwrap_or_else(|| id.to_owned())
}

pub fn parts_unavailable_text(reason: Option<&str>) -> &'static str {
    match reason {
        Some("schema-required") => {
            "Service parts preparation is not ready. Contact your administrator to finish setup."
        }
        Some("invalid-existing-mapping") => {
            "The existing mapping needs owner review. This page cannot rebind saved accounts."
        }
        Some("history-requires-review") => {
            "Existing history requires owner review before initial mapping."
        }
        Some("sales-defaults-required") => {
            "The current approved Sales defaults need owner review before an initial parts mapping can be created."
        }
        Some("purchase-required") => {
            "Service parts preparation needs an active Service and Finance purchase for this company."
        }
        _ => "Ask a current Company Finance administrator to prepare Service parts.",
    }
}

pub fn prereq_unavailable_text(reason: Option<&str>) -> &'static str {
    match reason {
        Some("authority-required") => {
            "Finance references require current Company Finance authority; rate confirmation uses its original approver. Stock roles continue without reading Finance references."
        }
        _ => parts_unavailable_text(reason),
    }
}

pub fn parts_existing_pending(setup: &PartsSetup) -> bool {
    setup.configured == Some(true) && !setup.source_ready
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqChartDraft {
    pub context_key: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: Option<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqAccountDraft {
    pub context_key: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub parent_id: Option<String>,
    pub currency: Option<String>,
    pub is_control: bool,
    pub control_kind: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqPeriodDraft {
    pub context_key: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrereqRateDraft {
    pub context_key: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: Option<String>,
    pub key: String,
}

pub fn prereq_chart_open(prereqs: &PartsPrerequisites) -> bool {
    prereqs.available
        && prereqs.can_create_chart
        && prereqs
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn prereq_account_open(prereqs: &PartsPrerequisites) -> bool {
    prereqs.available
        && prereqs.can_create_account
        && prereqs
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn prereq_period_open(prereqs: &PartsPrerequisites) -> bool {
    prereqs.available
        && prereqs.can_create_period
        && prereqs
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn prereq_rate_open(prereqs: &PartsPrerequisites) -> bool {
    prereqs.available
        && prereqs.can_confirm_rate
        && prereqs
            .context_key
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

pub fn settings_read_only(
    prereqs: &PartsPrerequisites,
    setup: &PartsSetup,
    workspace: &InitialCountWorkspace,
) -> bool {
    !prereq_chart_open(prereqs)
        && !prereq_account_open(prereqs)
        && !prereq_period_open(prereqs)
        && !prereq_rate_open(prereqs)
        && !parts_configure_open(setup)
        && !parts_confirm_open(setup)
        && !stock_warehouse_open(workspace)
        && !stock_product_open(workspace)
}

fn prereq_currency_ok(value: &str) -> bool {
    let upper = value.to_uppercase();
    upper.len() == 3 && upper.bytes().all(|byte| byte.is_ascii_uppercase())
}

pub fn prereq_chart_ok(name: &str, base_currency: &str, accounting_basis: &str) -> bool {
    (1..=160).contains(&name.trim().chars().count())
        && base_currency.encode_utf16().count() == 3
        && prereq_currency_ok(base_currency)
        && accounting_basis.trim().chars().count() <= 40
}

#[allow(clippy::too_many_arguments)]
pub fn prereq_account_ok(
    prereqs: &PartsPrerequisites,
    chart_id: &str,
    code: &str,
    name: &str,
    category: &str,
    parent_id: &str,
    currency: &str,
    control_kind: &str,
) -> bool {
    prereqs.charts.iter().any(|chart| chart.id == chart_id)
        && (1..=40).contains(&code.trim().chars().count())
        && (1..=160).contains(&name.trim().chars().count())
        && matches!(
            category,
            "asset" | "liability" | "equity" | "revenue" | "expense" | "other_income"
                | "other_expense"
        )
        && parent_id.trim().chars().count() <= 128
        && (currency.trim().is_empty()
            || (currency.encode_utf16().count() == 3 && prereq_currency_ok(currency)))
        && matches!(control_kind, "none" | "receivable" | "payable" | "bank")
}

pub fn prereq_account_is_control(control_kind: &str) -> bool {
    control_kind.trim() != "none"
}

pub fn prereq_period_ok(name: &str, start_date: &str, end_date: &str) -> bool {
    (1..=100).contains(&name.trim().chars().count())
        && crate::port::count_date_ok(start_date)
        && crate::port::count_date_ok(end_date)
        && end_date >= start_date
}

fn prereq_rate_value_ok(value: &str) -> bool {
    if value.is_empty() || value.len() > 39 {
        return false;
    }
    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if parts.next().is_some()
        || whole.is_empty()
        || whole.len() > 20
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    if fraction.is_some_and(|frac| {
        frac.is_empty() || frac.len() > 18 || !frac.bytes().all(|byte| byte.is_ascii_digit())
    }) {
        return false;
    }
    value.bytes().any(|byte| (b'1'..=b'9').contains(&byte))
}

pub fn prereq_rate_ok(
    currency: &str,
    effective_date: &str,
    currency_per_usd: &str,
    note: &str,
) -> bool {
    currency.len() == 3
        && currency != "USD"
        && currency.bytes().all(|byte| byte.is_ascii_uppercase())
        && crate::port::count_date_ok(effective_date)
        && prereq_rate_value_ok(currency_per_usd)
        && note.trim().chars().count() <= 500
}

pub fn prereq_chart_replay_held(
    held: Option<&PrereqChartDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn prereq_account_replay_held(
    held: Option<&PrereqAccountDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn prereq_period_replay_held(
    held: Option<&PrereqPeriodDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn prereq_rate_replay_held(
    held: Option<&PrereqRateDraft>,
    context_key: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.context_key == context_key) && error.is_some_and(retryable)
}

pub fn prereq_chart_row(chart: &crate::port::PartsChart) -> Row {
    Row {
        id: chart.id.clone(),
        title: chart.name.clone(),
        sub: chart.base_currency.clone(),
        tag: String::new(),
    }
}

pub fn prereq_account_row(account: &PartsAccount) -> Row {
    Row {
        id: account.id.clone(),
        title: account.name.clone(),
        sub: format!(
            "{} · {} · {} · {}",
            account.code, account.category, account.currency, account.control_kind
        ),
        tag: account.chart_id.clone(),
    }
}

pub fn prereq_period_row(period: &PrereqPeriod) -> Row {
    Row {
        id: period.id.clone(),
        title: period.name.clone(),
        sub: format!("{} to {}", period.start_date, period.end_date),
        tag: format!("{} · v{}", period.state, period.version),
    }
}

pub fn prereq_rate_row(rate: &PrereqRate) -> Row {
    Row {
        id: rate.id.clone(),
        title: rate.currency.clone(),
        sub: format!(
            "{} per USD · {}",
            rate.currency_per_usd, rate.effective_date
        ),
        tag: rate.confirmed_at.to_string(),
    }
}

pub struct PartsHandlers {
    pub chart: Callback<String>,
    pub currency: Callback<String>,
    pub account: Callback<(usize, String)>,
    pub reason: Callback<String>,
    pub existing_reason: Callback<String>,
    pub submit: Callback<()>,
    pub submit_existing: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_setup: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn parts_setup_view(
    setup_view: View<PartsSetup>,
    chart: &str,
    currency: &str,
    accounts: &[String],
    reason: &str,
    existing_reason: &str,
    saving: bool,
    locked: bool,
    saved: Option<&PartsReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: PartsHandlers,
) -> Element {
    let (approved_block, mapping_block, role_choices) = match &setup_view {
        View::Ready(current) => {
            let approved = match &current.approved_sales_defaults {
                Some(defaults) if current.available && current.configured != Some(true) => {
                    let chart_name = current
                        .charts
                        .iter()
                        .find(|row| row.id == defaults.chart_id)
                        .map(|row| row.name.clone())
                        .unwrap_or_else(|| defaults.chart_id.clone());
                    let tax = defaults
                        .tax_account_id
                        .as_deref()
                        .map(|id| parts_account_label(current, id))
                        .unwrap_or_else(|| "No VAT in the approved defaults".to_owned());
                    rsx! {
                        div { class: "svc-notice",
                            p { class: "svc-notice-title", "Independently approved Sales defaults" }
                            p { class: "svc-muted", "{defaults.id} · version {defaults.version}" }
                            p { class: "svc-muted", "{chart_name} · {defaults.currency}" }
                            p { class: "svc-muted", "Receivables: {parts_account_label(current, &defaults.receivable_account_id)}" }
                            p { class: "svc-muted", "Revenue: {parts_account_label(current, &defaults.revenue_account_id)}" }
                            p { class: "svc-muted", "Sales VAT: {tax}" }
                        }
                    }
                }
                _ => rsx! {},
            };
            let mapping = match &current.configuration {
                Some(saved_mapping) if current.available => {
                    let ids = saved_mapping.account_ids();
                    rsx! {
                        div { class: "svc-notice",
                            p { class: "svc-notice-title", "Saved mapping · read-only" }
                            p { class: "svc-muted", "{saved_mapping.currency}" }
                            for (index, role) in PARTS_ROLES.iter().enumerate() {
                                p { key: "{role.0}", class: "svc-muted", "{role.0}: {parts_account_label(current, ids[index])}" }
                            }
                        }
                    }
                }
                _ => rsx! {},
            };
            let choices = PARTS_ROLES
                .iter()
                .enumerate()
                .map(|(index, role)| {
                    (
                        index,
                        role.0,
                        account_choices(current, chart, currency, role.1, role.2),
                    )
                })
                .collect::<Vec<_>>();
            (approved, mapping, choices)
        }
        _ => (rsx! {}, rsx! {}, Vec::new()),
    };
    rsx! {
        section { class: "svc-card", aria_label: "Service parts accounts",
            h2 { class: "svc-h2", "Service parts accounts" }
            p { class: "svc-muted", "Prepare Service parts accounts before the first parts reservation. This uses the original Company Finance permissions." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · {done.id}" }
                    p { class: "svc-muted", "Refresh to reload the saved mapping." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh parts setup" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            {approved_block}
            {mapping_block}
            match setup_view {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(setup_error) => fail_block(setup_error, h.retry_setup),
                View::Ready(setup) => {
                    if !setup.available {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{parts_unavailable_text(setup.unavailable_reason.as_deref())}" }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This parts setup has been saved. Refresh to reload the saved mapping." } }
                    } else if parts_configure_open(setup) {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-parts-chart", "Actual chart" }
                                    select {
                                        id: "svc-parts-chart",
                                        class: "svc-input",
                                        value: "{chart}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.chart.call(event.value()),
                                        option { value: "", "Choose an actual chart" }
                                        for row in setup.charts.clone() {
                                            option { key: "{row.id}", value: "{row.id}", "{row.name} · {row.base_currency}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-parts-currency", "Document currency" }
                                    input {
                                        id: "svc-parts-currency",
                                        class: "svc-input",
                                        r#type: "text",
                                        maxlength: "3",
                                        placeholder: "THB",
                                        value: "{currency}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.currency.call(event.value()),
                                    }
                                }
                                for (index, label, choices) in role_choices.clone() {
                                    div { key: "{label}", class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-parts-account-{index}", "{label}" }
                                        select {
                                            id: "svc-parts-account-{index}",
                                            class: "svc-input",
                                            value: "{accounts.get(index).cloned().unwrap_or_default()}",
                                            disabled: saving || locked,
                                            onchange: move |event| h.account.call((index, event.value())),
                                            option { value: "", "Choose an actual account" }
                                            for account in choices {
                                                option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name}" }
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-parts-reason", "Reviewed reason" }
                                    input {
                                        id: "svc-parts-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Reviewed reason",
                                        value: "{reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || (!locked && !parts_draft_ok(setup, chart, currency, accounts, reason)),
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Save parts mapping" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    } else if parts_confirm_open(setup) {
                        rsx! {
                            p { class: "svc-muted", "An existing mapping is present. Review the saved mapping above, then explicitly confirm it for Service parts. No replacement mapping is created." }
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-parts-existing-reason", "Reviewed reason" }
                                    input {
                                        id: "svc-parts-existing-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Reviewed reason",
                                        value: "{existing_reason}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.existing_reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || (!locked && !existing_draft_ok(existing_reason)),
                                    onclick: move |_| h.submit_existing.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Confirm existing mapping" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    } else if setup.configuration.is_some() {
                        rsx! {
                            if let Some(unavailable) = setup.unavailable_reason.as_deref() {
                                div { class: "svc-notice",
                                    p { class: "svc-muted", "{parts_unavailable_text(Some(unavailable))}" }
                                }
                            }
                            if parts_existing_pending(setup) {
                                div { class: "svc-notice",
                                    p { class: "svc-muted", "An existing mapping is present. Review and explicitly confirm it for Service parts; no replacement mapping is created." }
                                }
                            }
                            p { class: "svc-muted", "This mapping is read-only. Refresh to reload parts setup." }
                        }
                    } else {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{parts_unavailable_text(setup.unavailable_reason.as_deref())}" }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh parts setup" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PartsWant {
    Configure(SetupDraft),
    Confirm(ExistingDraft),
}

#[allow(non_snake_case)]
pub fn PartsSetupScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}parts-setup", scope_key(&holding_slug, &port));
    rsx! {
        PartsSetupBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
pub(crate) fn PartsSetupBodyView(port: SvcPort, holding_slug: String) -> Element {
    parts_setup_body(port.0, holding_slug)
}

fn parts_setup_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let setup = use_resource(move || {
        let p = first.clone();
        async move { p.get_parts_setup().await }
    });
    let mut chart_pick = use_signal(String::new);
    let mut currency_text = use_signal(String::new);
    let mut account_picks = use_signal(|| vec![String::new(); 9]);
    let mut reason_text = use_signal(String::new);
    let mut existing_reason_text = use_signal(String::new);
    let mut parts_draft = use_signal(|| None::<PartsWant>);
    let mut parts_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let saved = use_resource(move || {
        let p = second.clone();
        async move {
            let current = parts_draft.read().clone();
            match current {
                Some(PartsWant::Configure(want)) => p
                    .configure_parts_setup(
                        want.expected_version,
                        &want.context_key,
                        &want.mapping,
                        &want.reason,
                        want.sales_defaults.as_ref(),
                        &want.key,
                    )
                    .await
                    .map(Some),
                Some(PartsWant::Confirm(want)) => p
                    .confirm_parts_setup(
                        want.expected_version,
                        &want.context_key,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_setup = setup.read();
    let setup_view = view((*got_setup).as_ref());
    let ready_configure = match &setup_view {
        View::Ready(current) if parts_configure_open(current) => Some((*current).clone()),
        _ => None,
    };
    let ready_confirm = match &setup_view {
        View::Ready(current) if parts_confirm_open(current) => Some((*current).clone()),
        _ => None,
    };
    let parts_locked_now = {
        let got = saved.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = parts_draft.read().clone();
        let context_key = match &setup_view {
            View::Ready(current) => current.context_key.clone().unwrap_or_default(),
            _ => String::new(),
        };
        parts_replay_held(held.as_ref(), &context_key, error.as_ref())
    };
    let chart_now = {
        let held = chart_pick.read().clone();
        match &setup_view {
            View::Ready(current) if current.charts.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .charts
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let retry_setup = Callback::new(move |_: ()| {
        let mut r = setup;
        r.restart();
    });
    let retry_saved = Callback::new(move |_: ()| {
        let mut r = saved;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = setup;
        r.restart();
        parts_draft.set(None);
        parts_key_error.set(None);
        chart_pick.set(String::new());
        currency_text.set(String::new());
        account_picks.set(vec![String::new(); 9]);
        reason_text.set(String::new());
        existing_reason_text.set(String::new());
    });
    let handlers = PartsHandlers {
        chart: Callback::new(move |value: String| {
            chart_pick.set(value);
            account_picks.set(vec![String::new(); 9]);
        }),
        currency: Callback::new(move |value: String| {
            currency_text.set(value.to_uppercase());
        }),
        account: Callback::new(move |(index, value): (usize, String)| {
            let mut next = account_picks.read().clone();
            if index < next.len() {
                next[index] = value;
                account_picks.set(next);
            }
        }),
        reason: Callback::new(move |value: String| reason_text.set(value)),
        existing_reason: Callback::new(move |value: String| {
            existing_reason_text.set(value)
        }),
        submit: {
            let current_setup = ready_configure.clone();
            let chart_now = chart_now.clone();
            let replay_for_submit = parts_locked_now;
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    parts_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if parts_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(current) = current_setup.clone() else {
                    return;
                };
                let currency = currency_text.read().clone();
                let accounts = account_picks.read().clone();
                let reason = reason_text.read().clone();
                if !parts_draft_ok(&current, &chart_now, &currency, &accounts, &reason) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    parts_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                parts_key_error.set(None);
                let mut mapping = PartsMapping {
                    chart_id: chart_now.clone(),
                    currency: currency.trim().to_owned(),
                    receivable_account_id: String::new(),
                    payable_account_id: String::new(),
                    revenue_account_id: String::new(),
                    inventory_account_id: String::new(),
                    clearing_account_id: String::new(),
                    cogs_account_id: String::new(),
                    input_tax_account_id: String::new(),
                    output_tax_account_id: String::new(),
                    cash_account_id: String::new(),
                };
                for (index, picked) in accounts.iter().enumerate() {
                    mapping.set_account(index, picked);
                }
                parts_draft.set(Some(PartsWant::Configure(SetupDraft {
                    expected_version: 0,
                    context_key,
                    mapping,
                    reason: reason.trim().to_owned(),
                    sales_defaults: current.expected_sales_defaults.clone(),
                    key,
                })));
            })
        },
        submit_existing: {
            let current_setup = ready_confirm.clone();
            let replay_for_submit = parts_locked_now;
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    parts_key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                if parts_draft.read().is_some() && saved_for_submit.pending() {
                    return;
                }
                let Some(current) = current_setup.clone() else {
                    return;
                };
                let reason = existing_reason_text.read().clone();
                if !existing_draft_ok(&reason) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    parts_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                parts_key_error.set(None);
                parts_draft.set(Some(PartsWant::Confirm(ExistingDraft {
                    expected_version: 0,
                    context_key,
                    reason: reason.trim().to_owned(),
                    key,
                })));
            })
        },
        refresh,
        retry: retry_saved,
        retry_setup,
        dismiss: Callback::new(move |_: ()| {
            parts_draft.set(None);
            parts_key_error.set(None);
        }),
    };
    let got_saved = saved.read();
    let (saving, done, save_error) = match (*got_saved).as_ref() {
        Some(Ok(Some(receipt))) => (false, Some(receipt.clone()), None),
        Some(Ok(None)) => (parts_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (parts_draft.read().is_some(), None, None),
    };
    let _ = holding_slug;
    rsx! {
        {parts_setup_view(
            setup_view,
            &chart_now,
            &currency_text.read().clone(),
            &account_picks.read().clone(),
            &reason_text.read().clone(),
            &existing_reason_text.read().clone(),
            saving,
            parts_locked_now,
            done.as_ref(),
            save_error.as_ref(),
            parts_key_error.read().as_deref(),
            handlers,
        )}
    }
}

pub struct PrereqHandlers {
    pub chart_name: Callback<String>,
    pub chart_currency: Callback<String>,
    pub chart_basis: Callback<String>,
    pub submit_chart: Callback<()>,
    pub acct_chart: Callback<String>,
    pub acct_code: Callback<String>,
    pub acct_name: Callback<String>,
    pub acct_category: Callback<String>,
    pub acct_parent: Callback<String>,
    pub acct_currency: Callback<String>,
    pub acct_control_kind: Callback<String>,
    pub submit_account: Callback<()>,
    pub period_name: Callback<String>,
    pub period_start: Callback<String>,
    pub period_end: Callback<String>,
    pub submit_period: Callback<()>,
    pub rate_currency: Callback<String>,
    pub rate_date: Callback<String>,
    pub rate_value: Callback<String>,
    pub rate_note: Callback<String>,
    pub submit_rate: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_setup: Callback<()>,
    pub dismiss: Callback<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PrereqForm {
    chart_name: String,
    chart_currency: String,
    chart_basis: String,
    acct_chart: String,
    acct_code: String,
    acct_name: String,
    acct_category: String,
    acct_parent: String,
    acct_currency: String,
    acct_control_kind: String,
    period_name: String,
    period_start: String,
    period_end: String,
    rate_currency: String,
    rate_date: String,
    rate_value: String,
    rate_note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PrereqWant {
    Chart(PrereqChartDraft),
    Account(PrereqAccountDraft),
    Period(PrereqPeriodDraft),
    Rate(PrereqRateDraft),
}

pub fn prereq_replay_locks(
    want: Option<&PrereqWant>,
    context_key: &str,
    error: Option<&ServiceError>,
    charts: &[PartsChart],
) -> [bool; 4] {
    let mut locks = [false; 4];
    match want {
        Some(PrereqWant::Chart(draft)) => {
            locks[0] = prereq_chart_replay_held(Some(draft), context_key, error);
        }
        Some(PrereqWant::Account(draft)) => {
            locks[1] = prereq_account_replay_held(Some(draft), context_key, error)
                && charts.iter().any(|chart| chart.id == draft.chart_id);
        }
        Some(PrereqWant::Period(draft)) => {
            locks[2] = prereq_period_replay_held(Some(draft), context_key, error);
        }
        Some(PrereqWant::Rate(draft)) => {
            locks[3] = prereq_rate_replay_held(Some(draft), context_key, error);
        }
        None => {}
    }
    locks
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PrereqSaved {
    Chart(PrereqChartReceipt),
    Account(PrereqAccountReceipt),
    Period(PrereqPeriodReceipt),
    Rate(PrereqRateReceipt),
}

impl PrereqSaved {
    fn line(&self) -> String {
        match self {
            PrereqSaved::Chart(done) => format!(
                "Chart saved · {} · {} · {}",
                done.name, done.base_currency, done.accounting_basis
            ),
            PrereqSaved::Account(done) => format!(
                "Account saved · {} {} · {}",
                done.code, done.name, done.currency
            ),
            PrereqSaved::Period(done) => format!(
                "Period saved · {} · {} to {}",
                done.name, done.start_date, done.end_date
            ),
            PrereqSaved::Rate(done) => format!(
                "Rate confirmed · {} · {} per USD · {}",
                done.currency, done.currency_per_usd, done.effective_date
            ),
        }
    }
}

fn prereq_lists(prereqs: &PartsPrerequisites) -> Element {
    if !prereqs.available {
        return rsx! {};
    }
    rsx! {
        div { class: "svc-notice",
            p { class: "svc-notice-title", "Charts, accounts, periods and rates" }
            if prereqs.charts.is_empty() {
                p { class: "svc-muted", "No chart yet." }
            }
            for chart in prereqs.charts.clone() {
                p { key: "chart-{chart.id}", class: "svc-muted", "{chart.name} · {chart.base_currency}" }
            }
            if prereqs.accounts.is_empty() {
                p { class: "svc-muted", "No account yet." }
            }
            for account in prereqs.accounts.clone() {
                p { key: "account-{account.id}", class: "svc-muted", "{account.code} · {account.name} · {account.category} · {account.currency} · {account.control_kind}" }
            }
            if prereqs.periods.is_empty() {
                p { class: "svc-muted", "No period yet." }
            }
            for period in prereqs.periods.clone() {
                p { key: "period-{period.id}", class: "svc-muted", "{period.name} · {period.start_date} to {period.end_date} · {period.state}" }
            }
            if prereqs.rates.is_empty() {
                p { class: "svc-muted", "No confirmed rate yet." }
            }
            for rate in prereqs.rates.clone() {
                p { key: "rate-{rate.id}", class: "svc-muted", "{rate.currency} · {rate.currency_per_usd} per USD · {rate.effective_date}" }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn prereq_view(
    setup_view: View<PartsPrerequisites>,
    form: &PrereqForm,
    saving: bool,
    locked: [bool; 4],
    saved: Option<&PrereqSaved>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: PrereqHandlers,
) -> Element {
    rsx! {
        section { class: "svc-card", aria_label: "Service parts prerequisites",
            h2 { class: "svc-h2", "Service parts prerequisites" }
            p { class: "svc-muted", "Create the chart, accounts, posting period and exchange rate that Service parts setup needs. This uses the original Company Finance permissions." }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.line()}" }
                    p { class: "svc-muted", "Refresh to reload the saved prerequisites." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh prerequisites" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match setup_view {
                View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                View::Fail(setup_error) => fail_block(setup_error, h.retry_setup),
                View::Ready(prereqs) => {
                    rsx! {
                        {prereq_lists(prereqs)}
                        if !prereqs.available {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "{prereq_unavailable_text(prereqs.unavailable_reason.as_deref())}" }
                            }
                        } else if saved.is_some() {
                            p { class: "svc-muted", "This prerequisite has been saved. Refresh to reload prerequisites." }
                        } else {
                            if prereq_chart_open(prereqs) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-chart-name", "Chart name" }
                                        input {
                                            id: "svc-prereq-chart-name",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Main Chart",
                                            value: "{form.chart_name}",
                                            disabled: saving || locked[0],
                                            oninput: move |event| h.chart_name.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-chart-currency", "Base currency" }
                                        input {
                                            id: "svc-prereq-chart-currency",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "3",
                                            placeholder: "THB",
                                            value: "{form.chart_currency}",
                                            disabled: saving || locked[0],
                                            oninput: move |event| h.chart_currency.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-chart-basis", "Accounting basis (optional)" }
                                        input {
                                            id: "svc-prereq-chart-basis",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "IFRS",
                                            value: "{form.chart_basis}",
                                            disabled: saving || locked[0],
                                            oninput: move |event| h.chart_basis.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked[0] && !prereq_chart_ok(&form.chart_name, &form.chart_currency, &form.chart_basis)),
                                        onclick: move |_| h.submit_chart.call(()),
                                        if saving { "Saving…" } else if locked[0] { "Try again" } else { "Create chart" }
                                    }
                                }
                            }
                            if prereq_account_open(prereqs) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-chart", "Chart" }
                                        select {
                                            id: "svc-prereq-account-chart",
                                            class: "svc-input",
                                            value: "{form.acct_chart}",
                                            disabled: saving || locked[1],
                                            onchange: move |event| h.acct_chart.call(event.value()),
                                            option { value: "", "Choose a chart" }
                                            for chart in prereqs.charts.clone() {
                                                option { key: "{chart.id}", value: "{chart.id}", "{chart.name} · {chart.base_currency}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-code", "Account code" }
                                        input {
                                            id: "svc-prereq-account-code",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "1100",
                                            value: "{form.acct_code}",
                                            disabled: saving || locked[1],
                                            oninput: move |event| h.acct_code.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-name", "Account name" }
                                        input {
                                            id: "svc-prereq-account-name",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "Receivables",
                                            value: "{form.acct_name}",
                                            disabled: saving || locked[1],
                                            oninput: move |event| h.acct_name.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-category", "Category" }
                                        select {
                                            id: "svc-prereq-account-category",
                                            class: "svc-input",
                                            value: "{form.acct_category}",
                                            disabled: saving || locked[1],
                                            onchange: move |event| h.acct_category.call(event.value()),
                                            option { value: "", "Choose a category" }
                                            for category in ["asset", "liability", "equity", "revenue", "expense", "other_income", "other_expense"] {
                                                option { key: "{category}", value: "{category}", "{category}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-parent", "Parent account id (optional)" }
                                        input {
                                            id: "svc-prereq-account-parent",
                                            class: "svc-input",
                                            r#type: "text",
                                            value: "{form.acct_parent}",
                                            disabled: saving || locked[1],
                                            oninput: move |event| h.acct_parent.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-currency", "Currency (optional)" }
                                        input {
                                            id: "svc-prereq-account-currency",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "3",
                                            placeholder: "Chart currency",
                                            value: "{form.acct_currency}",
                                            disabled: saving || locked[1],
                                            oninput: move |event| h.acct_currency.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-account-kind", "Control kind" }
                                        select {
                                            id: "svc-prereq-account-kind",
                                            class: "svc-input",
                                            value: "{form.acct_control_kind}",
                                            disabled: saving || locked[1],
                                            onchange: move |event| h.acct_control_kind.call(event.value()),
                                            option { value: "", "Choose a control role" }
                                            for kind in ["none", "receivable", "payable", "bank"] {
                                                option { key: "{kind}", value: "{kind}", "{kind}" }
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked[1] && !prereq_account_ok(prereqs, &form.acct_chart, &form.acct_code, &form.acct_name, &form.acct_category, &form.acct_parent, &form.acct_currency, &form.acct_control_kind)),
                                        onclick: move |_| h.submit_account.call(()),
                                        if saving { "Saving…" } else if locked[1] { "Try again" } else { "Create account" }
                                    }
                                }
                            }
                            if prereq_period_open(prereqs) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-period-name", "Period name" }
                                        input {
                                            id: "svc-prereq-period-name",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "2026-01",
                                            value: "{form.period_name}",
                                            disabled: saving || locked[2],
                                            oninput: move |event| h.period_name.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-period-start", "Start date" }
                                        input {
                                            id: "svc-prereq-period-start",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "10",
                                            placeholder: "2026-01-01",
                                            value: "{form.period_start}",
                                            disabled: saving || locked[2],
                                            oninput: move |event| h.period_start.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-period-end", "End date" }
                                        input {
                                            id: "svc-prereq-period-end",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "10",
                                            placeholder: "2026-01-31",
                                            value: "{form.period_end}",
                                            disabled: saving || locked[2],
                                            oninput: move |event| h.period_end.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked[2] && !prereq_period_ok(&form.period_name, &form.period_start, &form.period_end)),
                                        onclick: move |_| h.submit_period.call(()),
                                        if saving { "Saving…" } else if locked[2] { "Try again" } else { "Create period" }
                                    }
                                }
                            }
                            if prereq_rate_open(prereqs) {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-rate-currency", "Currency" }
                                        input {
                                            id: "svc-prereq-rate-currency",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "3",
                                            placeholder: "THB",
                                            value: "{form.rate_currency}",
                                            disabled: saving || locked[3],
                                            oninput: move |event| h.rate_currency.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-rate-date", "Effective date" }
                                        input {
                                            id: "svc-prereq-rate-date",
                                            class: "svc-input",
                                            r#type: "text",
                                            maxlength: "10",
                                            placeholder: "2026-01-01",
                                            value: "{form.rate_date}",
                                            disabled: saving || locked[3],
                                            oninput: move |event| h.rate_date.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-rate-value", "Currency per USD" }
                                        input {
                                            id: "svc-prereq-rate-value",
                                            class: "svc-input",
                                            r#type: "text",
                                            placeholder: "35.5",
                                            value: "{form.rate_value}",
                                            disabled: saving || locked[3],
                                            oninput: move |event| h.rate_value.call(event.value()),
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-prereq-rate-note", "Note (optional)" }
                                        input {
                                            id: "svc-prereq-rate-note",
                                            class: "svc-input",
                                            r#type: "text",
                                            value: "{form.rate_note}",
                                            disabled: saving || locked[3],
                                            oninput: move |event| h.rate_note.call(event.value()),
                                        }
                                    }
                                }
                                div { class: "svc-actions",
                                    button {
                                        class: "svc-btn",
                                        disabled: saving || (!locked[3] && !prereq_rate_ok(&form.rate_currency, &form.rate_date, &form.rate_value, &form.rate_note)),
                                        onclick: move |_| h.submit_rate.call(()),
                                        if saving { "Saving…" } else if locked[3] { "Try again" } else { "Confirm rate" }
                                    }
                                }
                            }
                            if !prereq_chart_open(prereqs)
                                && !prereq_account_open(prereqs)
                                && !prereq_period_open(prereqs)
                                && !prereq_rate_open(prereqs)
                            {
                                div { class: "svc-notice",
                                    p { class: "svc-notice-title", "View only" }
                                    p { class: "svc-muted", "{prereq_unavailable_text(prereqs.unavailable_reason.as_deref())}" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if job_reload(error) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh prerequisites" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PartsPrerequisitesScreen(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}parts-prereqs", scope_key(&holding_slug, &port));
    rsx! {
        PartsPrerequisitesBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
pub(crate) fn PartsPrerequisitesBodyView(port: SvcPort, holding_slug: String) -> Element {
    parts_prerequisites_body(port.0, holding_slug)
}

fn parts_prerequisites_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let prereqs = use_resource(move || {
        let p = first.clone();
        async move { p.get_parts_prerequisites().await }
    });
    let mut chart_name = use_signal(String::new);
    let mut chart_currency = use_signal(String::new);
    let mut chart_basis = use_signal(String::new);
    let mut acct_chart_pick = use_signal(String::new);
    let mut acct_code = use_signal(String::new);
    let mut acct_name = use_signal(String::new);
    let mut acct_category = use_signal(String::new);
    let mut acct_parent = use_signal(String::new);
    let mut acct_currency = use_signal(String::new);
    let mut acct_control_kind = use_signal(String::new);
    let mut period_name = use_signal(String::new);
    let mut period_start = use_signal(String::new);
    let mut period_end = use_signal(String::new);
    let mut rate_currency = use_signal(String::new);
    let mut rate_date = use_signal(String::new);
    let mut rate_value = use_signal(String::new);
    let mut rate_note = use_signal(String::new);
    let mut want_draft = use_signal(|| None::<PrereqWant>);
    let mut key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let saved = use_resource(move || {
        let p = second.clone();
        async move {
            match want_draft.read().clone() {
                Some(PrereqWant::Chart(want)) => p
                    .create_parts_chart(
                        &want.context_key,
                        &want.name,
                        &want.base_currency,
                        want.accounting_basis.as_deref(),
                        &want.key,
                    )
                    .await
                    .map(|done| Some(PrereqSaved::Chart(done))),
                Some(PrereqWant::Account(want)) => p
                    .create_parts_account(
                        &want.context_key,
                        &want.chart_id,
                        &want.code,
                        &want.name,
                        &want.category,
                        want.parent_id.as_deref(),
                        want.currency.as_deref(),
                        want.is_control,
                        Some(&want.control_kind),
                        &want.key,
                    )
                    .await
                    .map(|done| Some(PrereqSaved::Account(done))),
                Some(PrereqWant::Period(want)) => p
                    .create_parts_period(
                        &want.context_key,
                        &want.name,
                        &want.start_date,
                        &want.end_date,
                        &want.key,
                    )
                    .await
                    .map(|done| Some(PrereqSaved::Period(done))),
                Some(PrereqWant::Rate(want)) => p
                    .confirm_parts_rate(
                        &want.context_key,
                        &want.currency,
                        &want.effective_date,
                        &want.currency_per_usd,
                        want.note.as_deref(),
                        &want.key,
                    )
                    .await
                    .map(|done| Some(PrereqSaved::Rate(done))),
                None => Ok(None),
            }
        }
    });
    let got_prereqs = prereqs.read();
    let setup_view = view((*got_prereqs).as_ref());
    let ready = match &setup_view {
        View::Ready(current) => Some((*current).clone()),
        _ => None,
    };
    let acct_chart_now = {
        let held = acct_chart_pick.read().clone();
        match &setup_view {
            View::Ready(current) if current.charts.iter().any(|row| row.id == held) => held,
            View::Ready(current) => current
                .charts
                .first()
                .map(|row| row.id.clone())
                .unwrap_or_default(),
            _ => held,
        }
    };
    let prereq_locks = {
        let got = saved.read();
        let error = match view((*got).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        };
        let held = want_draft.read().clone();
        let context_key = ready
            .as_ref()
            .and_then(|row| row.context_key.clone())
            .unwrap_or_default();
        let charts = ready
            .as_ref()
            .map(|row| row.charts.clone())
            .unwrap_or_default();
        prereq_replay_locks(held.as_ref(), &context_key, error.as_ref(), &charts)
    };
    let retry_setup = Callback::new(move |_: ()| {
        let mut r = prereqs;
        r.restart();
    });
    let retry_saved = Callback::new(move |_: ()| {
        let mut r = saved;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = prereqs;
        r.restart();
        want_draft.set(None);
        key_error.set(None);
        chart_name.set(String::new());
        chart_currency.set(String::new());
        chart_basis.set(String::new());
        acct_chart_pick.set(String::new());
        acct_code.set(String::new());
        acct_name.set(String::new());
        acct_category.set(String::new());
        acct_parent.set(String::new());
        acct_currency.set(String::new());
        acct_control_kind.set(String::new());
        period_name.set(String::new());
        period_start.set(String::new());
        period_end.set(String::new());
        rate_currency.set(String::new());
        rate_date.set(String::new());
        rate_value.set(String::new());
        rate_note.set(String::new());
    });
    let key_fail = Callback::new(move |_: ()| {
        key_error.set(Some(
            "A secure submission key could not be created. Try again.".to_owned(),
        ));
    });
    let handlers = PrereqHandlers {
        chart_name: Callback::new(move |value: String| chart_name.set(value)),
        chart_currency: Callback::new(move |value: String| {
            chart_currency.set(value.to_uppercase())
        }),
        chart_basis: Callback::new(move |value: String| chart_basis.set(value)),
        submit_chart: {
            let current = ready.clone();
            let replay_for_submit = prereq_locks[0];
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current.clone().filter(|row| prereq_chart_open(row)) else {
                    return;
                };
                let name = chart_name.read().clone();
                let currency = chart_currency.read().clone();
                let basis = chart_basis.read().clone();
                if !prereq_chart_ok(&name, &currency, &basis) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    key_fail.call(());
                    return;
                };
                key_error.set(None);
                want_draft.set(Some(PrereqWant::Chart(PrereqChartDraft {
                    context_key,
                    name: name.trim().to_owned(),
                    base_currency: currency.trim().to_uppercase(),
                    accounting_basis: if basis.trim().is_empty() {
                        None
                    } else {
                        Some(basis.trim().to_owned())
                    },
                    key,
                })));
            })
        },
        acct_chart: Callback::new(move |value: String| acct_chart_pick.set(value)),
        acct_code: Callback::new(move |value: String| acct_code.set(value)),
        acct_name: Callback::new(move |value: String| acct_name.set(value)),
        acct_category: Callback::new(move |value: String| acct_category.set(value)),
        acct_parent: Callback::new(move |value: String| acct_parent.set(value)),
        acct_currency: Callback::new(move |value: String| {
            acct_currency.set(value.to_uppercase())
        }),
        acct_control_kind: Callback::new(move |value: String| acct_control_kind.set(value)),
        submit_account: {
            let current = ready.clone();
            let chart_now = acct_chart_now.clone();
            let replay_for_submit = prereq_locks[1];
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current.clone().filter(|row| prereq_account_open(row)) else {
                    return;
                };
                let code = acct_code.read().clone();
                let name = acct_name.read().clone();
                let category = acct_category.read().clone();
                let parent = acct_parent.read().clone();
                let currency = acct_currency.read().clone();
                let kind = acct_control_kind.read().clone();
                if !prereq_account_ok(
                    &current, &chart_now, &code, &name, &category, &parent, &currency, &kind,
                ) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    key_fail.call(());
                    return;
                };
                key_error.set(None);
                want_draft.set(Some(PrereqWant::Account(PrereqAccountDraft {
                    context_key,
                    chart_id: chart_now.clone(),
                    code: code.trim().to_owned(),
                    name: name.trim().to_owned(),
                    category,
                    parent_id: if parent.trim().is_empty() {
                        None
                    } else {
                        Some(parent.trim().to_owned())
                    },
                    currency: if currency.trim().is_empty() {
                        None
                    } else {
                        Some(currency.trim().to_uppercase())
                    },
                    is_control: prereq_account_is_control(&kind),
                    control_kind: kind,
                    key,
                })));
            })
        },
        period_name: Callback::new(move |value: String| period_name.set(value)),
        period_start: Callback::new(move |value: String| period_start.set(value)),
        period_end: Callback::new(move |value: String| period_end.set(value)),
        submit_period: {
            let current = ready.clone();
            let replay_for_submit = prereq_locks[2];
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current.clone().filter(|row| prereq_period_open(row)) else {
                    return;
                };
                let name = period_name.read().clone();
                let start = period_start.read().clone();
                let end = period_end.read().clone();
                if !prereq_period_ok(&name, &start, &end) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    key_fail.call(());
                    return;
                };
                key_error.set(None);
                want_draft.set(Some(PrereqWant::Period(PrereqPeriodDraft {
                    context_key,
                    name: name.trim().to_owned(),
                    start_date: start,
                    end_date: end,
                    key,
                })));
            })
        },
        rate_currency: Callback::new(move |value: String| {
            rate_currency.set(value.to_uppercase())
        }),
        rate_date: Callback::new(move |value: String| rate_date.set(value)),
        rate_value: Callback::new(move |value: String| rate_value.set(value)),
        rate_note: Callback::new(move |value: String| rate_note.set(value)),
        submit_rate: {
            let current = ready.clone();
            let replay_for_submit = prereq_locks[3];
            let saved_for_submit = saved;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    key_error.set(None);
                    let mut r = saved_for_submit;
                    r.restart();
                    return;
                }
                let Some(current) = current.clone().filter(|row| prereq_rate_open(row)) else {
                    return;
                };
                let currency = rate_currency.read().clone();
                let date = rate_date.read().clone();
                let value = rate_value.read().clone();
                let note = rate_note.read().clone();
                if !prereq_rate_ok(&currency, &date, &value, &note) {
                    return;
                }
                let Some(context_key) = current.context_key.clone() else {
                    return;
                };
                let Some(key) = intent_key() else {
                    key_fail.call(());
                    return;
                };
                key_error.set(None);
                want_draft.set(Some(PrereqWant::Rate(PrereqRateDraft {
                    context_key,
                    currency,
                    effective_date: date,
                    currency_per_usd: value,
                    note: if note.trim().is_empty() {
                        None
                    } else {
                        Some(note.trim().to_owned())
                    },
                    key,
                })));
            })
        },
        refresh,
        retry: retry_saved,
        retry_setup,
        dismiss: Callback::new(move |_: ()| {
            want_draft.set(None);
            key_error.set(None);
        }),
    };
    let got_saved = saved.read();
    let (saving, done, save_error) = match (*got_saved).as_ref() {
        Some(Ok(Some(receipt))) => (false, Some(receipt.clone()), None),
        Some(Ok(None)) => (want_draft.read().is_some(), None, None),
        Some(Err(error)) => (false, None, Some(error.clone())),
        None => (want_draft.read().is_some(), None, None),
    };
    let _ = holding_slug;
    let form = PrereqForm {
        chart_name: chart_name.read().clone(),
        chart_currency: chart_currency.read().clone(),
        chart_basis: chart_basis.read().clone(),
        acct_chart: acct_chart_now,
        acct_code: acct_code.read().clone(),
        acct_name: acct_name.read().clone(),
        acct_category: acct_category.read().clone(),
        acct_parent: acct_parent.read().clone(),
        acct_currency: acct_currency.read().clone(),
        acct_control_kind: acct_control_kind.read().clone(),
        period_name: period_name.read().clone(),
        period_start: period_start.read().clone(),
        period_end: period_end.read().clone(),
        rate_currency: rate_currency.read().clone(),
        rate_date: rate_date.read().clone(),
        rate_value: rate_value.read().clone(),
        rate_note: rate_note.read().clone(),
    };
    rsx! {
        {prereq_view(
            setup_view,
            &form,
            saving,
            prereq_locks,
            done.as_ref(),
            save_error.as_ref(),
            key_error.read().as_deref(),
            handlers,
        )}
    }
}
